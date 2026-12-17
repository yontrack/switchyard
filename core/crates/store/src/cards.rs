//! Cards and their tags (`commands.md` section 4.4, `schema.md` `cards`, `card_tags`).
//!
//! The card state columns (`state`, `state_since`, `status_json`) are written only through
//! [`Store::card_write_status`], from state machine output (`schema.md` section 4).

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Row, params};
use switchyard_model::{AgentKind, CardIssue, CardPatch, ModelInfo, PermissionMode};
use switchyard_state::{EpochMs, SessionStatus};

use crate::Store;
use crate::error::{Result, StoreError};
use crate::util::{enum_from, enum_str, json_text, opt_enum_from, opt_enum_str, to_u32};

/// The card order (`commands.md` section 3): creation time, oldest first, then ID.
pub(crate) const CARD_ORDER: &str = "k.created_at, k.id";

/// The most recent flag messages kept (`commands.md` section 4.16).
pub const FLAG_MESSAGES_MAX: usize = 10;

/// A card as stored, with the few values derived from its current session. Live status,
/// notices, resumability, cost and the rest of `CardSummary` are assembled by the core.
#[derive(Clone, PartialEq)]
pub struct CardRow {
    pub id: String,
    pub board_id: String,
    pub title: String,
    pub draft_prompt: String,
    pub color: Option<String>,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub generic_command: Option<Vec<String>>,
    /// As persisted at the last write, for the next start-up (`SessionMachine::restore`).
    pub status: SessionStatus,
    pub current_session_id: Option<String>,
    pub archived_at: Option<EpochMs>,
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
    /// The card has at least one session record (`card_delete` asks for confirmation).
    pub has_session: bool,
    /// `model_id` and `model_display_name` of the current session: `resolvedModel`.
    pub resolved_model: Option<ModelInfo>,
    /// The first launch of the current session: `sessionStartedAt`.
    pub session_started_at: Option<EpochMs>,
    /// The card follows its board's repositories (`commands.md` section 4.4); `false` for
    /// explicit directories.
    pub uses_board_repositories: bool,
    /// The GitHub issue the card was imported from (`schema.md` section 3b); `None` for cards
    /// created by hand.
    pub issue: Option<CardIssue>,
    /// How many attachments the card has (`schema.md` section 3c).
    pub attachment_count: u32,
    /// The Remote Control switch (`schema.md` section 3f); never set for a generic card.
    pub remote_control: bool,
    /// `commands.md` section 4.16 (`schema.md` section 3g).
    pub flagged: bool,
    /// `None` when not flagged or flagged without a message. User text: never logged.
    pub flag_message: Option<String>,
    /// How many notes the card has (`schema.md` section 3i), archived cards included.
    pub note_count: u32,
    /// `commands.md` section 4.18 (`schema.md` section 3j).
    pub favourite: bool,
}

// Written by hand: the title, the draft prompt, the generic command and the flag message are
// user content.
impl std::fmt::Debug for CardRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardRow")
            .field("id", &self.id)
            .field("board_id", &self.board_id)
            .field("flagged", &self.flagged)
            .field("favourite", &self.favourite)
            .field("title_len", &self.title.len())
            .field("draft_prompt_len", &self.draft_prompt.len())
            .field("agent", &self.agent)
            .field("state", &self.status.state)
            .field("current_session_id", &self.current_session_id)
            .finish_non_exhaustive()
    }
}

/// Input of [`Store::card_create`].
#[derive(Clone, PartialEq)]
pub struct NewCard {
    pub id: String,
    pub board_id: String,
    pub title: String,
    pub draft_prompt: String,
    pub color: Option<String>,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    /// Required (non-empty) for `generic`; the database refuses a generic card without one.
    pub generic_command: Option<Vec<String>>,
    /// The initial `draft` status.
    pub status: SessionStatus,
    /// Never `true` for a generic card (`StoreError::Invalid`).
    pub remote_control: bool,
    pub now: EpochMs,
}

impl std::fmt::Debug for NewCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewCard")
            .field("id", &self.id)
            .field("board_id", &self.board_id)
            .field("title_len", &self.title.len())
            .field("draft_prompt_len", &self.draft_prompt.len())
            .field("agent", &self.agent)
            .finish_non_exhaustive()
    }
}

/// Which cards [`Store::cards_list`] returns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardQuery<'a> {
    pub board_id: Option<&'a str>,
    /// Archived cards, and the cards of archived boards, are left out unless this is set.
    pub include_archived: bool,
}

const CARD_SELECT: &str = "SELECT k.id, k.board_id, k.flagged, k.flag_message, k.title, \
     k.draft_prompt, k.color, k.agent, k.model, k.permission_mode, k.generic_command, \
     k.status_json, k.current_session_id, k.archived_at, k.created_at, k.updated_at, \
     EXISTS (SELECT 1 FROM sessions s WHERE s.card_id = k.id), \
     (SELECT s.model_id FROM sessions s WHERE s.id = k.current_session_id), \
     (SELECT s.model_display_name FROM sessions s WHERE s.id = k.current_session_id), \
     (SELECT MIN(l.spawned_at) FROM session_launches l WHERE l.session_id = k.current_session_id), \
     k.uses_board_repositories, k.issue_repo, k.issue_number, k.issue_url, \
     (SELECT COUNT(*) FROM card_attachments a WHERE a.card_id = k.id), \
     k.remote_control, \
     (SELECT COUNT(*) FROM card_notes n WHERE n.card_id = k.id), \
     k.favourite \
     FROM cards k";

fn card_from_row(row: &Row<'_>) -> rusqlite::Result<Result<CardRow>> {
    let agent: String = row.get(7)?;
    let permission_mode: Option<String> = row.get(9)?;
    let generic_command: Option<String> = row.get(10)?;
    let status_json: String = row.get(11)?;
    let model_id: Option<String> = row.get(17)?;
    let model_name: Option<String> = row.get(18)?;
    let issue_repo: Option<String> = row.get(21)?;
    let issue_number: Option<i64> = row.get(22)?;
    let issue_url: Option<String> = row.get(23)?;
    let attachment_count: i64 = row.get(24)?;
    let note_count: i64 = row.get(26)?;
    let build = || -> Result<CardRow> {
        Ok(CardRow {
            id: row.get(0)?,
            board_id: row.get(1)?,
            flagged: row.get(2)?,
            flag_message: row.get(3)?,
            title: row.get(4)?,
            draft_prompt: row.get(5)?,
            color: row.get(6)?,
            agent: enum_from(&agent)?,
            model: row.get(8)?,
            permission_mode: opt_enum_from(permission_mode)?,
            generic_command: generic_command
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
            status: serde_json::from_str(&status_json)?,
            current_session_id: row.get(12)?,
            archived_at: row.get(13)?,
            created_at: row.get(14)?,
            updated_at: row.get(15)?,
            has_session: row.get(16)?,
            resolved_model: model_id.map(|id| ModelInfo {
                id,
                display_name: model_name,
            }),
            session_started_at: row.get(19)?,
            uses_board_repositories: row.get(20)?,
            issue: match (issue_repo, issue_number, issue_url) {
                (Some(repo), Some(number), Some(url)) => Some(CardIssue {
                    repo,
                    number: u64::try_from(number)
                        .map_err(|_| StoreError::Corrupt("issue number out of range".into()))?,
                    url,
                }),
                (None, None, None) => None,
                _ => return Err(StoreError::Corrupt("partial card issue".into())),
            },
            attachment_count: to_u32(attachment_count)?,
            remote_control: row.get(25)?,
            note_count: to_u32(note_count)?,
            favourite: row.get(27)?,
        })
    };
    Ok(build())
}

pub(crate) fn load_card(conn: &Connection, id: &str) -> Result<Option<CardRow>> {
    let sql = format!("{CARD_SELECT} WHERE k.id = ?1");
    conn.query_row(&sql, params![id], card_from_row)
        .optional()?
        .transpose()
}

pub(crate) fn require_card(conn: &Connection, id: &str) -> Result<CardRow> {
    load_card(conn, id)?.ok_or(StoreError::NotFound("card"))
}

/// An active card, or `NotFound` (an archived card is "not found" for operations that need
/// an active one).
fn require_active_card(conn: &Connection, id: &str) -> Result<CardRow> {
    let card = require_card(conn, id)?;
    if card.archived_at.is_some() {
        return Err(StoreError::NotFound("card"));
    }
    Ok(card)
}

fn touch(conn: &Connection, id: &str, now: EpochMs) -> Result<()> {
    conn.execute(
        "UPDATE cards SET updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    Ok(())
}

/// The insert of a card, inside the caller's transaction. The board must exist and not be
/// archived (`NotFound("board")`). The card takes its place in card order from `now` and its
/// ID (`commands.md` section 3).
pub(crate) fn insert_card(tx: &rusqlite::Transaction<'_>, new: &NewCard) -> Result<CardRow> {
    if !board_is_active(tx, &new.board_id)? {
        return Err(StoreError::NotFound("board"));
    }
    let generic_command = new.generic_command.as_ref().map(json_text).transpose()?;
    if new.remote_control && new.agent == AgentKind::Generic {
        return Err(StoreError::Invalid(
            "a generic card cannot use Remote Control".into(),
        ));
    }
    tx.execute(
        "INSERT INTO cards (id, board_id, title, draft_prompt, color, \
         agent, model, permission_mode, generic_command, state, state_since, status_json, \
         current_session_id, archived_at, created_at, updated_at, remote_control) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL, NULL, ?13, ?13, ?14)",
        params![
            new.id,
            new.board_id,
            new.title,
            new.draft_prompt,
            new.color,
            enum_str(&new.agent),
            new.model,
            opt_enum_str(&new.permission_mode),
            generic_command,
            enum_str(&new.status.state),
            new.status.since,
            json_text(&new.status)?,
            new.now,
            i64::from(new.remote_control),
        ],
    )?;
    require_card(tx, &new.id)
}

pub(crate) fn board_is_active(conn: &Connection, board_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM boards WHERE id = ?1 AND archived_at IS NULL)",
        params![board_id],
        |r| r.get(0),
    )?)
}

/// Trims a flag message; empty after trim is no message (`commands.md` section 4.16).
pub fn normalize_flag_message(message: Option<&str>) -> Option<String> {
    message
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
}

/// Puts `message` at the top of the recent flag messages and keeps the 10 most recent.
fn record_flag_message(conn: &Connection, message: &str, now: EpochMs) -> Result<()> {
    // Strictly above every stored use, so reuse moves to the top even when two uses share a
    // millisecond or the wall clock went backwards.
    let newest: Option<i64> =
        conn.query_row("SELECT MAX(last_used_at) FROM flag_messages", [], |r| {
            r.get(0)
        })?;
    let stamp = newest.map_or(now, |n| now.max(n.saturating_add(1)));
    conn.execute(
        "INSERT INTO flag_messages (message, last_used_at) VALUES (?1, ?2) \
         ON CONFLICT(message) DO UPDATE SET last_used_at = excluded.last_used_at",
        params![message, stamp],
    )?;
    // Ties on `last_used_at` (two flags in one millisecond) keep the one just used.
    conn.execute(
        "DELETE FROM flag_messages WHERE message NOT IN (SELECT message FROM flag_messages \
         ORDER BY (message = ?1) DESC, last_used_at DESC, message ASC LIMIT ?2)",
        params![message, crate::util::to_i64(FLAG_MESSAGES_MAX)],
    )?;
    Ok(())
}

fn flag_messages(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT message FROM flag_messages ORDER BY last_used_at DESC, message ASC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![crate::util::to_i64(FLAG_MESSAGES_MAX)], |r| {
        r.get::<_, String>(0)
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn set_card_tags(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    tag_ids: &[String],
    now: EpochMs,
) -> Result<CardRow> {
    require_card(tx, id)?;
    tx.execute("DELETE FROM card_tags WHERE card_id = ?1", params![id])?;
    for tag_id in tag_ids {
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM tags WHERE id = ?1)",
            params![tag_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound("tag"));
        }
        tx.execute(
            "INSERT OR IGNORE INTO card_tags (card_id, tag_id) VALUES (?1, ?2)",
            params![id, tag_id],
        )?;
    }
    touch(tx, id, now)?;
    require_card(tx, id)
}

impl Store {
    /// Inserts a draft card on an active board. It is last in card order when its ID is the
    /// newest (`commands.md` section 1, monotonic UUID v7).
    pub fn card_create(&mut self, new: &NewCard) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        let card = insert_card(&tx, new)?;
        tx.commit()?;
        Ok(card)
    }

    /// [`Store::card_create`] with its tags and directories in one transaction: the card exists
    /// with all of them or not at all.
    pub fn card_create_full(
        &mut self,
        new: &NewCard,
        tag_ids: &[String],
        directories: &[crate::NewDirectory],
    ) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        insert_card(&tx, new)?;
        if !tag_ids.is_empty() {
            set_card_tags(&tx, &new.id, tag_ids, new.now)?;
        }
        if !directories.is_empty() {
            crate::directories::replace_directories(&tx, &new.id, directories)?;
        }
        let card = require_card(&tx, &new.id)?;
        tx.commit()?;
        Ok(card)
    }

    /// [`Store::card_create`] with its tags and its selection of board repositories, which
    /// makes the card follow its board, in one transaction. Every repository must be on the
    /// card's board (`NotFound("repository")`).
    pub fn card_create_following(
        &mut self,
        new: &NewCard,
        tag_ids: &[String],
        repository_ids: &[String],
    ) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        insert_card(&tx, new)?;
        if !tag_ids.is_empty() {
            set_card_tags(&tx, &new.id, tag_ids, new.now)?;
        }
        tx.execute(
            "UPDATE cards SET uses_board_repositories = 1 WHERE id = ?1",
            params![new.id],
        )?;
        crate::board_repositories::write_selection(&tx, &new.id, &new.board_id, repository_ids)?;
        let card = require_card(&tx, &new.id)?;
        tx.commit()?;
        Ok(card)
    }

    pub fn card_get(&self, id: &str) -> Result<Option<CardRow>> {
        load_card(&self.conn, id)
    }

    /// Cards in card order: `created_at`, then `id` (`commands.md` section 3), across boards.
    pub fn cards_list(&self, query: CardQuery<'_>) -> Result<Vec<CardRow>> {
        let sql = format!(
            "{CARD_SELECT} JOIN boards b ON b.id = k.board_id \
             WHERE (?1 IS NULL OR k.board_id = ?1) \
             AND (?2 = 1 OR (k.archived_at IS NULL AND b.archived_at IS NULL)) \
             ORDER BY {CARD_ORDER}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params![query.board_id, i64::from(query.include_archived)],
            card_from_row,
        )?;
        rows.map(|r| r?).collect()
    }

    /// Applies the fields present in `patch` (title, draft prompt, agent, generic command,
    /// model, permission mode). Whether the card's state allows each change
    /// (`invalidState`, `sessionActive`) is the core's decision. The database still refuses a
    /// generic card without a command.
    pub fn card_apply_patch(
        &mut self,
        id: &str,
        patch: &CardPatch,
        now: EpochMs,
    ) -> Result<CardRow> {
        use rusqlite::types::Value;
        let tx = self.conn.transaction()?;
        require_card(&tx, id)?;
        // One statement, so the CHECK constraints see the final row (agent and command can
        // change together).
        let mut sets: Vec<&'static str> = Vec::new();
        let mut values: Vec<Value> = Vec::new();
        let text = |s: &str| Value::Text(s.to_string());
        let nullable = |s: Option<String>| s.map_or(Value::Null, Value::Text);
        if let Some(title) = &patch.title {
            sets.push("title = ?");
            values.push(text(title));
        }
        if let Some(prompt) = &patch.draft_prompt {
            sets.push("draft_prompt = ?");
            values.push(text(prompt));
        }
        if let Some(agent) = &patch.agent {
            sets.push("agent = ?");
            values.push(Value::Text(enum_str(agent)));
        }
        if let Some(command) = &patch.generic_command {
            sets.push("generic_command = ?");
            values.push(nullable(command.as_ref().map(json_text).transpose()?));
        }
        if let Some(model) = &patch.model {
            sets.push("model = ?");
            values.push(nullable(model.clone()));
        }
        if let Some(mode) = &patch.permission_mode {
            sets.push("permission_mode = ?");
            values.push(nullable(opt_enum_str(mode)));
        }
        if let Some(on) = patch.remote_control {
            sets.push("remote_control = ?");
            values.push(Value::Integer(i64::from(on)));
        }
        // Changing the agent to generic clears the switch (`commands.md` section 4.4), unless
        // the same patch sets it, which the final check below refuses.
        if patch.agent == Some(AgentKind::Generic) && patch.remote_control.is_none() {
            sets.push("remote_control = 0");
        }
        sets.push("updated_at = ?");
        values.push(Value::Integer(now));
        values.push(text(id));
        let sql = format!("UPDATE cards SET {} WHERE id = ?", sets.join(", "));
        tx.execute(&sql, rusqlite::params_from_iter(values))?;
        let card = require_card(&tx, id)?;
        if card.remote_control && card.agent == AgentKind::Generic {
            return Err(StoreError::Invalid(
                "a generic card cannot use Remote Control".into(),
            ));
        }
        tx.commit()?;
        Ok(card)
    }

    /// `null` clears the colour.
    pub fn card_set_color(
        &mut self,
        id: &str,
        color: Option<&str>,
        now: EpochMs,
    ) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        require_card(&tx, id)?;
        tx.execute(
            "UPDATE cards SET color = ?2 WHERE id = ?1",
            params![id, color],
        )?;
        touch(&tx, id, now)?;
        let card = require_card(&tx, id)?;
        tx.commit()?;
        Ok(card)
    }

    /// Moves an active card to another active board (`commands.md` section 4.4). The card
    /// keeps its session, tags, colour, flag and `created_at`, so it takes its creation-time
    /// place there. The same board changes nothing. An archived card or board is `NotFound`.
    pub fn card_move(&mut self, id: &str, to_board_id: &str, now: EpochMs) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        let card = require_active_card(&tx, id)?;
        if !board_is_active(&tx, to_board_id)? {
            return Err(StoreError::NotFound("board"));
        }
        if card.board_id == to_board_id {
            return Ok(card);
        }
        tx.execute(
            "UPDATE cards SET board_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, to_board_id, now],
        )?;
        // A card that follows its board and has no session takes the new board's primary
        // repository: the old selection names repositories of another board.
        if card.uses_board_repositories && !card.has_session {
            crate::board_repositories::reset_selection_to_primary(&tx, id, to_board_id)?;
        }
        let card = require_card(&tx, id)?;
        tx.commit()?;
        Ok(card)
    }

    /// Sets `archived_at`. The `sessionActive` check (a live process) is the core's.
    /// Archiving an archived card changes nothing.
    pub fn card_archive(&mut self, id: &str, now: EpochMs) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        require_card(&tx, id)?;
        tx.execute(
            "UPDATE cards SET archived_at = ?2, updated_at = ?2 WHERE id = ?1 \
             AND archived_at IS NULL",
            params![id, now],
        )?;
        let card = require_card(&tx, id)?;
        tx.commit()?;
        Ok(card)
    }

    /// Archives every card of `ids` in one transaction, or none: an ID that names no card is
    /// `NotFound("card")` and nothing changes. A card already archived is left as it is.
    /// Duplicates count once. Returns the cards in card order. The `sessionActive` check is
    /// the core's, before this call (`commands.md` section 4.4).
    pub fn cards_archive(&mut self, ids: &[String], now: EpochMs) -> Result<Vec<CardRow>> {
        let tx = self.conn.transaction()?;
        let mut cards = Vec::with_capacity(ids.len());
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            if !seen.insert(id.as_str()) {
                continue;
            }
            require_card(&tx, id)?;
            tx.execute(
                "UPDATE cards SET archived_at = ?2, updated_at = ?2 WHERE id = ?1 \
                 AND archived_at IS NULL",
                params![id, now],
            )?;
            cards.push(require_card(&tx, id)?);
        }
        tx.commit()?;
        cards.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        Ok(cards)
    }

    /// Clears `archived_at`; the card is back in its creation-time place. A card that is not
    /// archived is returned unchanged. Whether its board is archived (`invalidState`) is the
    /// core's check.
    pub fn card_unarchive(&mut self, id: &str, now: EpochMs) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        let card = require_card(&tx, id)?;
        if card.archived_at.is_none() {
            return Ok(card);
        }
        tx.execute(
            "UPDATE cards SET archived_at = NULL, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let card = require_card(&tx, id)?;
        tx.commit()?;
        Ok(card)
    }

    /// Deletes the card, its tag links, sessions, launches, events and cost snapshots, its
    /// directories and session directories. Worktrees are never removed: their
    /// `created_by_card_id` becomes NULL.
    pub fn card_delete(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        require_card(&tx, id)?;
        tx.execute("DELETE FROM cards WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// Sets or clears the card's flag (`commands.md` section 4.16), on any card, archived or
    /// not, in any state. `message` is the trimmed message or `None`; it must be at most 200
    /// characters (the core checks first; the database refuses it too). With `flagged` false
    /// both columns are cleared. A message set with `flagged` true is recorded in the recent
    /// messages in the same transaction. Touches `updated_at` and nothing else on the card.
    /// Returns the card and whether the recent list changed.
    pub fn card_set_flag(
        &mut self,
        id: &str,
        flagged: bool,
        message: Option<&str>,
        now: EpochMs,
    ) -> Result<(CardRow, bool)> {
        let tx = self.conn.transaction()?;
        require_card(&tx, id)?;
        let message = if flagged { message } else { None };
        tx.execute(
            "UPDATE cards SET flagged = ?2, flag_message = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, flagged, message, now],
        )?;
        let mut list_changed = false;
        if let Some(message) = message {
            let before = flag_messages(&tx)?;
            record_flag_message(&tx, message, now)?;
            list_changed = flag_messages(&tx)? != before;
        }
        let card = require_card(&tx, id)?;
        tx.commit()?;
        Ok((card, list_changed))
    }

    /// Sets or clears the card's favourite mark (`commands.md` section 4.18), on any card,
    /// archived or not, in any state. Touches `updated_at` and nothing else on the card.
    pub fn card_set_favourite(
        &mut self,
        id: &str,
        favourite: bool,
        now: EpochMs,
    ) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        require_card(&tx, id)?;
        tx.execute(
            "UPDATE cards SET favourite = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, favourite, now],
        )?;
        let card = require_card(&tx, id)?;
        tx.commit()?;
        Ok(card)
    }

    /// The recent flag messages, most recent first, at most 10 (`schema.md` section 3g).
    pub fn flag_messages_list(&self) -> Result<Vec<String>> {
        flag_messages(&self.conn)
    }

    /// Removes `message` (already trimmed) from the recent flag messages. One not in the list
    /// changes nothing. Returns the list after the removal and whether it changed.
    pub fn flag_message_remove(&mut self, message: &str) -> Result<(Vec<String>, bool)> {
        let changed = self.conn.execute(
            "DELETE FROM flag_messages WHERE message = ?1",
            params![message],
        )?;
        Ok((flag_messages(&self.conn)?, changed > 0))
    }

    /// Replaces the card's tags. Every tag must exist ([`StoreError::NotFound`]); duplicates
    /// are collapsed.
    pub fn card_set_tags(&mut self, id: &str, tag_ids: &[String], now: EpochMs) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        let card = set_card_tags(&tx, id, tag_ids, now)?;
        tx.commit()?;
        Ok(card)
    }

    /// The card's tag IDs, by tag name ignoring case.
    pub fn card_tag_ids(&self, id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT ct.tag_id FROM card_tags ct JOIN tags t ON t.id = ct.tag_id \
             WHERE ct.card_id = ?1 ORDER BY t.name COLLATE NOCASE, t.id",
        )?;
        let rows = stmt.query_map(params![id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Every card's tag IDs, for assembling card lists without one query per card.
    pub fn all_card_tag_ids(&self) -> Result<HashMap<String, Vec<String>>> {
        let mut stmt = self.conn.prepare(
            "SELECT ct.card_id, ct.tag_id FROM card_tags ct JOIN tags t ON t.id = ct.tag_id \
             ORDER BY t.name COLLATE NOCASE, t.id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for row in rows {
            let (card_id, tag_id) = row?;
            map.entry(card_id).or_default().push(tag_id);
        }
        Ok(map)
    }

    /// Persists the machine output for display after a restart: `state`, `state_since` and
    /// `status_json` (`schema.md` section 4). Does not change `updated_at`.
    pub fn card_write_status(&mut self, id: &str, status: &SessionStatus) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE cards SET state = ?2, state_since = ?3, status_json = ?4 WHERE id = ?1",
            params![
                id,
                enum_str(&status.state),
                status.since,
                json_text(status)?
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("card"));
        }
        Ok(())
    }

    /// Points the card at its current session (or none).
    pub fn card_set_current_session(&mut self, id: &str, session_id: Option<&str>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE cards SET current_session_id = ?2 WHERE id = ?1",
            params![id, session_id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("card"));
        }
        Ok(())
    }

    /// The card has at least one session record.
    pub fn card_has_session(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sessions WHERE card_id = ?1)",
            params![id],
            |r| r.get(0),
        )?)
    }
}
