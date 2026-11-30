//! Board repositories and the card selection (`commands.md` section 4.2 and 4.4,
//! `schema.md` section 3a).
//!
//! Positions are dense from 0 per board. At most one repository per board is primary (the
//! unique partial index); the store moves the flag before it sets it elsewhere.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use switchyard_model::{Board, BoardRepository, BoardRepositoryPatch};
use switchyard_state::EpochMs;

use crate::Store;
use crate::boards::load_board;
use crate::error::{Result, StoreError};
use crate::ordering::{Scope, place, renumber};
use crate::util::to_u32;

/// Input of [`Store::board_repository_add`] and [`Store::board_create_with_repositories`]. The
/// caller validated and normalised every field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBoardRepository {
    pub id: String,
    /// The repository top level.
    pub path: String,
    pub display_name: Option<String>,
    pub base_ref: Option<String>,
    pub branch_prefix: String,
    /// Moves the flag to this repository.
    pub primary: bool,
}

const REPO_SELECT: &str = "SELECT id, board_id, position, path, display_name, base_ref, \
     branch_prefix, is_primary FROM board_repositories";

fn repo_from_row(row: &Row<'_>) -> rusqlite::Result<Result<BoardRepository>> {
    let position: i64 = row.get(2)?;
    let primary: bool = row.get(7)?;
    let build = || -> Result<BoardRepository> {
        Ok(BoardRepository {
            id: row.get(0)?,
            board_id: row.get(1)?,
            position: to_u32(position)?,
            path: row.get(3)?,
            display_name: row.get(4)?,
            base_ref: row.get(5)?,
            branch_prefix: row.get(6)?,
            primary,
        })
    };
    Ok(build())
}

pub(crate) fn repositories_of(conn: &Connection, board_id: &str) -> Result<Vec<BoardRepository>> {
    let sql = format!("{REPO_SELECT} WHERE board_id = ?1 ORDER BY position, id");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(params![board_id], repo_from_row)?;
    rows.map(|r| r?).collect()
}

/// Every board's repositories, grouped, in position order.
pub(crate) fn all_repositories(conn: &Connection) -> Result<HashMap<String, Vec<BoardRepository>>> {
    let sql = format!("{REPO_SELECT} ORDER BY board_id, position, id");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], repo_from_row)?;
    let mut map: HashMap<String, Vec<BoardRepository>> = HashMap::new();
    for row in rows {
        let repo = row??;
        map.entry(repo.board_id.clone()).or_default().push(repo);
    }
    Ok(map)
}

fn load_repo(conn: &Connection, id: &str) -> Result<Option<BoardRepository>> {
    let sql = format!("{REPO_SELECT} WHERE id = ?1");
    conn.query_row(&sql, params![id], repo_from_row)
        .optional()?
        .transpose()
}

fn require_repo(conn: &Connection, id: &str) -> Result<BoardRepository> {
    load_repo(conn, id)?.ok_or(StoreError::NotFound("repository"))
}

fn require_board(conn: &Connection, id: &str) -> Result<Board> {
    load_board(conn, id)?.ok_or(StoreError::NotFound("board"))
}

pub(crate) fn insert_repository(
    tx: &Transaction<'_>,
    board_id: &str,
    new: &NewBoardRepository,
    now: EpochMs,
) -> Result<()> {
    if new.primary {
        tx.execute(
            "UPDATE board_repositories SET is_primary = 0, updated_at = ?2 \
             WHERE board_id = ?1 AND is_primary = 1",
            params![board_id, now],
        )?;
    }
    tx.execute(
        "INSERT INTO board_repositories (id, board_id, position, path, display_name, base_ref, \
         branch_prefix, is_primary, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            new.id,
            board_id,
            i64::MAX,
            new.path,
            new.display_name,
            new.base_ref,
            new.branch_prefix,
            i64::from(new.primary),
            now,
        ],
    )?;
    place(tx, Scope::BoardRepositories { board_id }, &new.id, None)?;
    Ok(())
}

fn touch_board(conn: &Connection, board_id: &str, now: EpochMs) -> Result<()> {
    conn.execute(
        "UPDATE boards SET updated_at = ?2 WHERE id = ?1",
        params![board_id, now],
    )?;
    Ok(())
}

/// Replaces the card's selection (inside the caller's transaction). Every repository must be
/// on the card's board.
pub(crate) fn write_selection(
    tx: &Transaction<'_>,
    card_id: &str,
    board_id: &str,
    repository_ids: &[String],
) -> Result<()> {
    tx.execute(
        "DELETE FROM card_repositories WHERE card_id = ?1",
        params![card_id],
    )?;
    for id in repository_ids {
        let on_board: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM board_repositories WHERE id = ?1 AND board_id = ?2)",
            params![id, board_id],
            |r| r.get(0),
        )?;
        if !on_board {
            return Err(StoreError::NotFound("repository"));
        }
        tx.execute(
            "INSERT OR IGNORE INTO card_repositories (card_id, board_repository_id) \
             VALUES (?1, ?2)",
            params![card_id, id],
        )?;
    }
    Ok(())
}

/// The selection of a card that follows a board and has no session, moved to a new board: the
/// new board's primary repository, if any (`commands.md` section 4.4).
pub(crate) fn reset_selection_to_primary(
    tx: &Transaction<'_>,
    card_id: &str,
    board_id: &str,
) -> Result<()> {
    let primary: Option<String> = tx
        .query_row(
            "SELECT id FROM board_repositories WHERE board_id = ?1 AND is_primary = 1",
            params![board_id],
            |r| r.get(0),
        )
        .optional()?;
    write_selection(tx, card_id, board_id, primary.as_slice())
}

impl Store {
    /// A new board with its repositories, in the order given, in one transaction.
    pub fn board_create_with_repositories(
        &mut self,
        id: &str,
        name: &str,
        repositories: &[NewBoardRepository],
        now: EpochMs,
    ) -> Result<Board> {
        let tx = self.conn.transaction()?;
        let position: i64 = tx.query_row(
            "SELECT COUNT(*) FROM boards WHERE archived_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO boards (id, name, position, archived_at, created_at, updated_at) \
             VALUES (?1, ?2, ?3, NULL, ?4, ?4)",
            params![id, name, position, now],
        )?;
        for repository in repositories {
            insert_repository(&tx, id, repository, now)?;
        }
        let board = require_board(&tx, id)?;
        tx.commit()?;
        Ok(board)
    }

    pub fn board_repository_get(&self, id: &str) -> Result<Option<BoardRepository>> {
        load_repo(&self.conn, id)
    }

    /// Appends a repository to the board; `primary` moves the flag to it. Returns the board.
    pub fn board_repository_add(
        &mut self,
        board_id: &str,
        new: &NewBoardRepository,
        now: EpochMs,
    ) -> Result<Board> {
        let tx = self.conn.transaction()?;
        require_board(&tx, board_id)?;
        insert_repository(&tx, board_id, new, now)?;
        touch_board(&tx, board_id, now)?;
        let board = require_board(&tx, board_id)?;
        tx.commit()?;
        Ok(board)
    }

    /// Applies the fields present in `patch`. The caller normalised them.
    pub fn board_repository_update(
        &mut self,
        id: &str,
        patch: &BoardRepositoryPatch,
        now: EpochMs,
    ) -> Result<Board> {
        let tx = self.conn.transaction()?;
        let repo = require_repo(&tx, id)?;
        let display_name = match &patch.display_name {
            Some(value) => value.clone(),
            None => repo.display_name.clone(),
        };
        let base_ref = match &patch.base_ref {
            Some(value) => value.clone(),
            None => repo.base_ref.clone(),
        };
        let branch_prefix = patch
            .branch_prefix
            .clone()
            .unwrap_or_else(|| repo.branch_prefix.clone());
        tx.execute(
            "UPDATE board_repositories SET display_name = ?2, base_ref = ?3, branch_prefix = ?4, \
             updated_at = ?5 WHERE id = ?1",
            params![id, display_name, base_ref, branch_prefix, now],
        )?;
        touch_board(&tx, &repo.board_id, now)?;
        let board = require_board(&tx, &repo.board_id)?;
        tx.commit()?;
        Ok(board)
    }

    /// Deletes the repository and renumbers the rest. Its `card_repositories` rows go with it
    /// and stored directories keep their path with a null `board_repository_id` (the schema's
    /// cascade and `ON DELETE SET NULL`). Returns the board, and the IDs of the cards that
    /// had it selected.
    pub fn board_repository_remove(
        &mut self,
        id: &str,
        now: EpochMs,
    ) -> Result<(Board, Vec<String>)> {
        let tx = self.conn.transaction()?;
        let repo = require_repo(&tx, id)?;
        let cards = {
            let mut stmt = tx.prepare(
                "SELECT card_id FROM card_repositories WHERE board_repository_id = ?1 \
                 ORDER BY card_id",
            )?;
            let rows = stmt.query_map(params![id], |r| r.get::<_, String>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        tx.execute("DELETE FROM board_repositories WHERE id = ?1", params![id])?;
        renumber(
            &tx,
            Scope::BoardRepositories {
                board_id: &repo.board_id,
            },
        )?;
        touch_board(&tx, &repo.board_id, now)?;
        let board = require_board(&tx, &repo.board_id)?;
        tx.commit()?;
        Ok((board, cards))
    }

    /// Moves the repository to `to_index` (above the count = last).
    pub fn board_repository_reorder(
        &mut self,
        id: &str,
        to_index: u32,
        now: EpochMs,
    ) -> Result<Board> {
        let tx = self.conn.transaction()?;
        let repo = require_repo(&tx, id)?;
        place(
            &tx,
            Scope::BoardRepositories {
                board_id: &repo.board_id,
            },
            id,
            Some(to_index),
        )?;
        touch_board(&tx, &repo.board_id, now)?;
        let board = require_board(&tx, &repo.board_id)?;
        tx.commit()?;
        Ok(board)
    }

    /// Moves the primary flag to `repository_id`, or clears it (`None`). The repository must
    /// be on the board (`NotFound("repository")`).
    pub fn board_repository_set_primary(
        &mut self,
        board_id: &str,
        repository_id: Option<&str>,
        now: EpochMs,
    ) -> Result<Board> {
        let tx = self.conn.transaction()?;
        require_board(&tx, board_id)?;
        if let Some(id) = repository_id {
            let repo = require_repo(&tx, id)?;
            if repo.board_id != board_id {
                return Err(StoreError::NotFound("repository"));
            }
        }
        tx.execute(
            "UPDATE board_repositories SET is_primary = 0, updated_at = ?2 \
             WHERE board_id = ?1 AND is_primary = 1",
            params![board_id, now],
        )?;
        if let Some(id) = repository_id {
            tx.execute(
                "UPDATE board_repositories SET is_primary = 1, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
        touch_board(&tx, board_id, now)?;
        let board = require_board(&tx, board_id)?;
        tx.commit()?;
        Ok(board)
    }

    /// The IDs of the board's non-archived cards that follow the board and have no session:
    /// the cards whose computed directories a change to the board's repositories reaches.
    pub fn board_following_draft_card_ids(&self, board_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT k.id FROM cards k WHERE k.board_id = ?1 AND k.archived_at IS NULL \
             AND k.uses_board_repositories = 1 \
             AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.card_id = k.id) ORDER BY k.id",
        )?;
        let rows = stmt.query_map(params![board_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// The repository IDs a card has selected, in board order.
    pub fn card_repository_ids(&self, card_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT cr.board_repository_id FROM card_repositories cr \
             JOIN board_repositories r ON r.id = cr.board_repository_id \
             WHERE cr.card_id = ?1 ORDER BY r.position, r.id",
        )?;
        let rows = stmt.query_map(params![card_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Every card's selection, for assembling card lists without a query per card.
    pub fn all_card_repository_ids(&self) -> Result<HashMap<String, Vec<String>>> {
        let mut stmt = self.conn.prepare(
            "SELECT cr.card_id, cr.board_repository_id FROM card_repositories cr \
             JOIN board_repositories r ON r.id = cr.board_repository_id \
             ORDER BY cr.card_id, r.position, r.id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for row in rows {
            let (card, repo) = row?;
            map.entry(card).or_default().push(repo);
        }
        Ok(map)
    }

    /// Makes the card follow its board with `repository_ids` checked. A card that used explicit
    /// directories loses them (their rows are deleted); one that already followed keeps the
    /// rows that hold a worktree, which the resolution reuses. Every ID must be on the card's
    /// board (`NotFound("repository")`).
    pub fn card_set_repositories(
        &mut self,
        card_id: &str,
        repository_ids: &[String],
        now: EpochMs,
    ) -> Result<crate::CardRow> {
        let tx = self.conn.transaction()?;
        let card = crate::cards::require_card(&tx, card_id)?;
        write_selection(&tx, card_id, &card.board_id, repository_ids)?;
        if !card.uses_board_repositories {
            tx.execute(
                "DELETE FROM card_directories WHERE card_id = ?1",
                params![card_id],
            )?;
            tx.execute(
                "UPDATE cards SET uses_board_repositories = 1 WHERE id = ?1",
                params![card_id],
            )?;
        }
        tx.execute(
            "UPDATE cards SET updated_at = ?2 WHERE id = ?1",
            params![card_id, now],
        )?;
        let card = crate::cards::require_card(&tx, card_id)?;
        tx.commit()?;
        Ok(card)
    }
}
