//! GitHub issues imported as cards (`commands.md` section 4.12, `schema.md` section 3b): the
//! batch import, the "already on the board" query and the template history.
//!
//! The issue columns of `cards` are written only here, by [`Store::issues_import`], all three
//! together, and never changed afterwards.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use switchyard_model::CardIssue;
use switchyard_state::EpochMs;

use crate::Store;
use crate::cards::{CardRow, NewCard, insert_card, require_card};
use crate::error::Result;

/// The `settings` key of the template history (`schema.md` section 3b). Not a `Settings`
/// field: `settings_get` ignores it.
pub const ISSUE_TEMPLATES_KEY: &str = "issueImportTemplates";
/// The history keeps the last 20 distinct templates.
pub const ISSUE_TEMPLATES_MAX: usize = 20;

/// One card to create for one issue.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedIssue {
    /// A draft; its `board_id` is replaced by the import's.
    pub card: NewCard,
    pub issue: CardIssue,
}

/// Input of [`Store::issues_import`].
#[derive(Debug, Clone, PartialEq)]
pub struct IssueImport {
    pub board_id: String,
    /// The board repository the issues come from: the only one each card checks.
    pub repository_id: String,
    /// In the order the cards are created.
    pub cards: Vec<ImportedIssue>,
    /// Recorded in the history, even when every issue is skipped.
    pub template: String,
    pub now: EpochMs,
}

/// What [`Store::issues_import`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueImportOutcome {
    /// Created, in request order.
    pub created: Vec<CardRow>,
    /// Issue numbers already on the board (or earlier in the same batch), in request order.
    pub skipped: Vec<u64>,
}

fn number_sql(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// A card of `board_id`, archived included, has the issue (`repo` compared case-insensitively,
/// as the unique index `cards_issue` does).
pub(crate) fn has_issue(
    conn: &Connection,
    board_id: &str,
    repo: &str,
    number: u64,
) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM cards WHERE board_id = ?1 AND lower(issue_repo) = lower(?2) \
         AND issue_number = ?3)",
        params![board_id, repo, number_sql(number)],
        |r| r.get(0),
    )?)
}

fn read_templates(conn: &Connection) -> Result<Vec<String>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = ?1",
            params![ISSUE_TEMPLATES_KEY],
            |r| r.get(0),
        )
        .optional()?;
    // The history is a convenience: a value that no longer parses starts it again rather than
    // failing the import.
    Ok(raw
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .unwrap_or_default())
}

/// Moves `template` to the front of the history, keeping the last 20 distinct ones.
fn record_template(tx: &Transaction<'_>, template: &str, now: EpochMs) -> Result<()> {
    let mut templates = read_templates(tx)?;
    templates.retain(|t| t != template);
    templates.insert(0, template.to_string());
    templates.truncate(ISSUE_TEMPLATES_MAX);
    tx.execute(
        "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3) \
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, \
         updated_at = excluded.updated_at",
        params![ISSUE_TEMPLATES_KEY, serde_json::to_string(&templates)?, now],
    )?;
    Ok(())
}

impl Store {
    /// Creates one draft card per issue that is not already on the board, in order (so they
    /// follow each other in card order), each checking only `repository_id` (the card follows
    /// its board) and carrying its issue. Records the template in the history, even when every
    /// issue is skipped. One transaction: all of it or nothing.
    ///
    /// The board must exist and not be archived (`NotFound("board")`) and the repository must
    /// be on it (`NotFound("repository")`); the unique index `cards_issue` backs the
    /// duplicate check.
    pub fn issues_import(&mut self, import: &IssueImport) -> Result<IssueImportOutcome> {
        let tx = self.conn.transaction()?;
        let board_active: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM boards WHERE id = ?1 AND archived_at IS NULL)",
            params![import.board_id],
            |r| r.get(0),
        )?;
        if !board_active {
            return Err(crate::error::StoreError::NotFound("board"));
        }
        let mut created_ids: Vec<String> = Vec::new();
        let mut skipped = Vec::new();
        for item in &import.cards {
            if has_issue(&tx, &import.board_id, &item.issue.repo, item.issue.number)? {
                skipped.push(item.issue.number);
                continue;
            }
            let mut card = item.card.clone();
            card.board_id.clone_from(&import.board_id);
            insert_card(&tx, &card)?;
            tx.execute(
                "UPDATE cards SET issue_repo = ?2, issue_number = ?3, issue_url = ?4, \
                 uses_board_repositories = 1 WHERE id = ?1",
                params![
                    card.id,
                    item.issue.repo,
                    number_sql(item.issue.number),
                    item.issue.url
                ],
            )?;
            crate::board_repositories::write_selection(
                &tx,
                &card.id,
                &import.board_id,
                std::slice::from_ref(&import.repository_id),
            )?;
            created_ids.push(card.id);
        }
        // Checked even when every issue was skipped: a repository of another board is refused.
        let on_board: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM board_repositories WHERE id = ?1 AND board_id = ?2)",
            params![import.repository_id, import.board_id],
            |r| r.get(0),
        )?;
        if !on_board {
            return Err(crate::error::StoreError::NotFound("repository"));
        }
        record_template(&tx, &import.template, import.now)?;
        let created = created_ids
            .iter()
            .map(|id| require_card(&tx, id))
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(IssueImportOutcome { created, skipped })
    }

    /// A card of the board, archived included, has the issue (`repo` compared
    /// case-insensitively).
    pub fn board_has_issue(&self, board_id: &str, repo: &str, number: u64) -> Result<bool> {
        has_issue(&self.conn, board_id, repo, number)
    }

    /// The numbers of the issues of `repo` (compared case-insensitively) that cards of the
    /// board, archived included, have.
    pub fn board_issue_numbers(&self, board_id: &str, repo: &str) -> Result<HashSet<u64>> {
        let mut stmt = self.conn.prepare(
            "SELECT issue_number FROM cards WHERE board_id = ?1 \
             AND lower(issue_repo) = lower(?2) AND issue_number IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![board_id, repo], |r| r.get::<_, i64>(0))?;
        let mut numbers = HashSet::new();
        for row in rows {
            if let Ok(n) = u64::try_from(row?) {
                numbers.insert(n);
            }
        }
        Ok(numbers)
    }

    /// The template history, most recent first; empty before the first import.
    pub fn issue_templates(&self) -> Result<Vec<String>> {
        read_templates(&self.conn)
    }
}
