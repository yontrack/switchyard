//! Boards (`commands.md` section 4.2, `schema.md` `boards`).

use rusqlite::{Connection, OptionalExtension, Row, params};
use switchyard_model::Board;
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::{Result, StoreError};
use crate::ordering::{Scope, place, renumber};
use crate::util::to_u32;

const BOARD_SELECT: &str = "SELECT b.id, b.name, b.position, b.archived_at, b.created_at, \
     b.updated_at, \
     (SELECT COUNT(*) FROM cards c WHERE c.board_id = b.id AND c.archived_at IS NULL), \
     b.claude_profile_id \
     FROM boards b";

fn board_from_row(row: &Row<'_>) -> rusqlite::Result<Result<Board>> {
    let position: i64 = row.get(2)?;
    let count: i64 = row.get(6)?;
    let build = || -> Result<Board> {
        Ok(Board {
            id: row.get(0)?,
            name: row.get(1)?,
            position: to_u32(position)?,
            archived_at: row.get(3)?,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
            card_count: to_u32(count)?,
            repositories: Vec::new(),
            claude_profile_id: row.get(7)?,
        })
    };
    Ok(build())
}

/// Fills `repositories` of every board with one query.
fn attach_repositories(conn: &Connection, boards: &mut [Board]) -> Result<()> {
    if boards.is_empty() {
        return Ok(());
    }
    let mut all = crate::board_repositories::all_repositories(conn)?;
    for board in boards {
        board.repositories = all.remove(&board.id).unwrap_or_default();
    }
    Ok(())
}

pub(crate) fn load_board(conn: &Connection, id: &str) -> Result<Option<Board>> {
    let sql = format!("{BOARD_SELECT} WHERE b.id = ?1");
    let board = conn
        .query_row(&sql, params![id], board_from_row)
        .optional()?
        .transpose()?;
    match board {
        Some(mut board) => {
            board.repositories = crate::board_repositories::repositories_of(conn, id)?;
            Ok(Some(board))
        }
        None => Ok(None),
    }
}

fn require_board(conn: &Connection, id: &str) -> Result<Board> {
    load_board(conn, id)?.ok_or(StoreError::NotFound("board"))
}

fn active_boards(conn: &Connection) -> Result<Vec<Board>> {
    let sql = format!("{BOARD_SELECT} WHERE b.archived_at IS NULL ORDER BY b.position, b.id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], board_from_row)?;
    let mut boards = rows.map(|r| r?).collect::<Result<Vec<Board>>>()?;
    attach_repositories(conn, &mut boards)?;
    Ok(boards)
}

impl Store {
    /// A new board, appended last, with no columns.
    pub fn board_create(&mut self, id: &str, name: &str, now: EpochMs) -> Result<Board> {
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
        let board = require_board(&tx, id)?;
        tx.commit()?;
        Ok(board)
    }

    pub fn board_get(&self, id: &str) -> Result<Option<Board>> {
        load_board(&self.conn, id)
    }

    /// By position; with `include_archived`, archived boards follow, by position then ID.
    pub fn boards_list(&self, include_archived: bool) -> Result<Vec<Board>> {
        let mut boards = active_boards(&self.conn)?;
        if include_archived {
            let sql =
                format!("{BOARD_SELECT} WHERE b.archived_at IS NOT NULL ORDER BY b.position, b.id");
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map([], board_from_row)?;
            let mut archived = Vec::new();
            for row in rows {
                archived.push(row??);
            }
            attach_repositories(&self.conn, &mut archived)?;
            boards.extend(archived);
        }
        Ok(boards)
    }

    pub fn board_rename(&mut self, id: &str, name: &str, now: EpochMs) -> Result<Board> {
        let changed = self.conn.execute(
            "UPDATE boards SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, name, now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("board"));
        }
        require_board(&self.conn, id)
    }

    /// Moves an active board to `to_index` among the active boards (above the count = last).
    /// Returns the active boards in their new order.
    pub fn board_reorder(&mut self, id: &str, to_index: u32, now: EpochMs) -> Result<Vec<Board>> {
        let tx = self.conn.transaction()?;
        let board = require_board(&tx, id)?;
        if board.archived_at.is_some() {
            return Err(StoreError::NotFound("board"));
        }
        place(&tx, Scope::Boards, id, Some(to_index))?;
        tx.execute(
            "UPDATE boards SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let boards = active_boards(&tx)?;
        tx.commit()?;
        Ok(boards)
    }

    /// Sets `archived_at`; the remaining boards are renumbered. Archiving an archived board
    /// changes nothing. Whether a card on it has a live process (`sessionActive`) is the
    /// core's check, from the live state.
    pub fn board_archive(&mut self, id: &str, now: EpochMs) -> Result<Board> {
        let tx = self.conn.transaction()?;
        require_board(&tx, id)?;
        tx.execute(
            "UPDATE boards SET archived_at = ?2, updated_at = ?2 WHERE id = ?1 \
             AND archived_at IS NULL",
            params![id, now],
        )?;
        renumber(&tx, Scope::Boards)?;
        let board = require_board(&tx, id)?;
        tx.commit()?;
        Ok(board)
    }

    /// Clears `archived_at` and appends the board last. A board that is not archived is
    /// returned unchanged.
    pub fn board_unarchive(&mut self, id: &str, now: EpochMs) -> Result<Board> {
        let tx = self.conn.transaction()?;
        let board = require_board(&tx, id)?;
        if board.archived_at.is_some() {
            tx.execute(
                "UPDATE boards SET archived_at = NULL, updated_at = ?2, position = ?3 WHERE id = ?1",
                params![id, now, i64::MAX],
            )?;
            place(&tx, Scope::Boards, id, None)?;
        }
        let board = require_board(&tx, id)?;
        tx.commit()?;
        Ok(board)
    }

    /// Sets the board's Claude profile; `None` follows the app default. The core checks the ID
    /// first (`commands.md` section 4.14).
    pub fn board_set_claude_profile(
        &mut self,
        id: &str,
        profile_id: Option<&str>,
        now: EpochMs,
    ) -> Result<Board> {
        let changed = self.conn.execute(
            "UPDATE boards SET claude_profile_id = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, profile_id, now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("board"));
        }
        require_board(&self.conn, id)
    }

    /// IDs of the non-archived cards on a board (for the `sessionActive` check when archiving).
    pub fn board_active_card_ids(&self, board_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM cards WHERE board_id = ?1 AND archived_at IS NULL ORDER BY id",
        )?;
        let rows = stmt.query_map(params![board_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }
}
