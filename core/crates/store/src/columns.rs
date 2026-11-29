//! Columns (`commands.md` section 4.3, `schema.md` `columns`).

use rusqlite::{Connection, OptionalExtension, Row, params};
use switchyard_model::Column;
use switchyard_state::EpochMs;

use crate::Store;
use crate::boards::load_board;
use crate::error::{Result, StoreError};
use crate::ordering::{Scope, place, renumber};
use crate::util::to_u32;

const COLUMN_SELECT: &str = "SELECT c.id, c.board_id, c.name, c.position, c.archived_at, \
     (SELECT COUNT(*) FROM cards k WHERE k.column_id = c.id AND k.archived_at IS NULL) \
     FROM columns c";

fn column_from_row(row: &Row<'_>) -> rusqlite::Result<Result<Column>> {
    let position: i64 = row.get(3)?;
    let count: i64 = row.get(5)?;
    let build = || -> Result<Column> {
        Ok(Column {
            id: row.get(0)?,
            board_id: row.get(1)?,
            name: row.get(2)?,
            position: to_u32(position)?,
            archived_at: row.get(4)?,
            card_count: to_u32(count)?,
        })
    };
    Ok(build())
}

pub(crate) fn load_column(conn: &Connection, id: &str) -> Result<Option<Column>> {
    let sql = format!("{COLUMN_SELECT} WHERE c.id = ?1");
    conn.query_row(&sql, params![id], column_from_row)
        .optional()?
        .transpose()
}

fn require_column(conn: &Connection, id: &str) -> Result<Column> {
    load_column(conn, id)?.ok_or(StoreError::NotFound("column"))
}

fn active_columns(conn: &Connection, board_id: &str) -> Result<Vec<Column>> {
    let sql = format!(
        "{COLUMN_SELECT} WHERE c.board_id = ?1 AND c.archived_at IS NULL ORDER BY c.position, c.id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![board_id], column_from_row)?;
    rows.map(|r| r?).collect()
}

pub(crate) fn first_active(conn: &Connection, board_id: &str) -> Result<Option<Column>> {
    Ok(active_columns(conn, board_id)?.into_iter().next())
}

impl Store {
    /// A new column on `board_id` at `to_index` (absent or above the count = last).
    pub fn column_create(
        &mut self,
        board_id: &str,
        id: &str,
        name: &str,
        to_index: Option<u32>,
        now: EpochMs,
    ) -> Result<Column> {
        let tx = self.conn.transaction()?;
        if load_board(&tx, board_id)?.is_none() {
            return Err(StoreError::NotFound("board"));
        }
        tx.execute(
            "INSERT INTO columns (id, board_id, name, position, archived_at, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?5)",
            params![id, board_id, name, i64::MAX, now],
        )?;
        place(&tx, Scope::Columns { board_id }, id, to_index)?;
        let column = require_column(&tx, id)?;
        tx.commit()?;
        Ok(column)
    }

    pub fn column_get(&self, id: &str) -> Result<Option<Column>> {
        load_column(&self.conn, id)
    }

    /// The board's columns by position; archived ones follow when `include_archived`.
    /// The board's active columns by position, then, with `include_archived`, its archived
    /// ones, newest archive first.
    pub fn columns_list(&self, board_id: &str, include_archived: bool) -> Result<Vec<Column>> {
        let mut columns = active_columns(&self.conn, board_id)?;
        if include_archived {
            let sql = format!(
                "{COLUMN_SELECT} WHERE c.board_id = ?1 AND c.archived_at IS NOT NULL \
                 ORDER BY c.archived_at DESC, c.id"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params![board_id], column_from_row)?;
            for row in rows {
                columns.push(row??);
            }
        }
        Ok(columns)
    }

    /// The first active column of a board (where an unarchived card goes by default).
    pub fn first_active_column(&self, board_id: &str) -> Result<Option<Column>> {
        first_active(&self.conn, board_id)
    }

    pub fn column_rename(&mut self, id: &str, name: &str, now: EpochMs) -> Result<Column> {
        let changed = self.conn.execute(
            "UPDATE columns SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, name, now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("column"));
        }
        require_column(&self.conn, id)
    }

    /// Moves an active column; returns the board's active columns in the new order.
    pub fn column_reorder(&mut self, id: &str, to_index: u32, now: EpochMs) -> Result<Vec<Column>> {
        let tx = self.conn.transaction()?;
        let column = require_column(&tx, id)?;
        if column.archived_at.is_some() {
            return Err(StoreError::NotFound("column"));
        }
        place(
            &tx,
            Scope::Columns {
                board_id: &column.board_id,
            },
            id,
            Some(to_index),
        )?;
        tx.execute(
            "UPDATE columns SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let columns = active_columns(&tx, &column.board_id)?;
        tx.commit()?;
        Ok(columns)
    }

    /// Sets `archived_at` and renumbers the board's remaining columns. Refused with
    /// [`StoreError::ColumnNotEmpty`] while the column holds non-archived cards.
    pub fn column_archive(&mut self, id: &str, now: EpochMs) -> Result<Column> {
        let tx = self.conn.transaction()?;
        let column = require_column(&tx, id)?;
        if column.card_count > 0 {
            return Err(StoreError::ColumnNotEmpty);
        }
        tx.execute(
            "UPDATE columns SET archived_at = ?2, updated_at = ?2 WHERE id = ?1 \
             AND archived_at IS NULL",
            params![id, now],
        )?;
        renumber(
            &tx,
            Scope::Columns {
                board_id: &column.board_id,
            },
        )?;
        let column = require_column(&tx, id)?;
        tx.commit()?;
        Ok(column)
    }

    /// Clears `archived_at` and appends the column last on its board.
    pub fn column_unarchive(&mut self, id: &str, now: EpochMs) -> Result<Column> {
        let tx = self.conn.transaction()?;
        let column = require_column(&tx, id)?;
        if column.archived_at.is_some() {
            tx.execute(
                "UPDATE columns SET archived_at = NULL, updated_at = ?2, position = ?3 WHERE id = ?1",
                params![id, now, i64::MAX],
            )?;
            place(
                &tx,
                Scope::Columns {
                    board_id: &column.board_id,
                },
                id,
                None,
            )?;
        }
        let column = require_column(&tx, id)?;
        tx.commit()?;
        Ok(column)
    }
}
