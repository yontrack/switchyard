//! Card directories (`commands.md` section 4.4 directory rules, `schema.md` `card_directories`).

use std::collections::HashMap;

use rusqlite::{OptionalExtension, Row, params};
use switchyard_model::{DirectoryMode, DirectoryRole};

use crate::Store;
use crate::error::{Result, StoreError};
use crate::util::{enum_from, enum_str, to_u32};

/// Input of [`Store::card_directories_replace`]. The position is assigned from the order:
/// the primary is 0, the additional ones count from 0 in the order given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDirectory {
    pub id: String,
    pub role: DirectoryRole,
    /// What the user chose.
    pub path: String,
    pub mode: DirectoryMode,
    /// Required for `newWorktree`, forbidden for `inPlace` (CHECK).
    pub branch_name: Option<String>,
    pub base_ref: Option<String>,
    /// The board repository it comes from (`None` for explicit directories).
    pub board_repository_id: Option<String>,
    /// Kept across a rewrite of a board-following card's directories (a worktree created by a
    /// failed start).
    pub worktree_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryRow {
    pub id: String,
    pub card_id: String,
    pub role: DirectoryRole,
    pub position: u32,
    pub path: String,
    pub mode: DirectoryMode,
    pub branch_name: Option<String>,
    pub base_ref: Option<String>,
    /// Set once the worktree is created; never rewritten by a recreation.
    pub worktree_id: Option<String>,
    pub board_repository_id: Option<String>,
}

const DIR_SELECT: &str = "SELECT id, card_id, role, position, path, mode, branch_name, base_ref, \
     worktree_id, board_repository_id FROM card_directories";

/// Primary first, then the additional ones in order.
const DIR_ORDER: &str = "ORDER BY CASE role WHEN 'primary' THEN 0 ELSE 1 END, position, id";

fn directory_from_row(row: &Row<'_>) -> rusqlite::Result<Result<DirectoryRow>> {
    let role: String = row.get(2)?;
    let position: i64 = row.get(3)?;
    let mode: String = row.get(5)?;
    let build = || -> Result<DirectoryRow> {
        Ok(DirectoryRow {
            id: row.get(0)?,
            card_id: row.get(1)?,
            role: enum_from(&role)?,
            position: to_u32(position)?,
            path: row.get(4)?,
            mode: enum_from(&mode)?,
            branch_name: row.get(6)?,
            base_ref: row.get(7)?,
            worktree_id: row.get(8)?,
            board_repository_id: row.get(9)?,
        })
    };
    Ok(build())
}

/// Replaces a card's directories inside the caller's transaction.
pub(crate) fn replace_directories(
    tx: &rusqlite::Transaction<'_>,
    card_id: &str,
    directories: &[NewDirectory],
) -> Result<Vec<DirectoryRow>> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM cards WHERE id = ?1)",
        params![card_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(StoreError::NotFound("card"));
    }
    tx.execute(
        "DELETE FROM card_directories WHERE card_id = ?1",
        params![card_id],
    )?;
    let mut additional = 0i64;
    for dir in directories {
        let position = match dir.role {
            DirectoryRole::Primary => 0,
            DirectoryRole::Additional => {
                additional += 1;
                additional - 1
            }
        };
        tx.execute(
            "INSERT INTO card_directories (id, card_id, role, position, path, mode, \
             branch_name, base_ref, worktree_id, board_repository_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                dir.id,
                card_id,
                enum_str(&dir.role),
                position,
                dir.path,
                enum_str(&dir.mode),
                dir.branch_name,
                dir.base_ref,
                dir.worktree_id,
                dir.board_repository_id,
            ],
        )?;
    }
    directories_of(tx, card_id)
}

impl Store {
    /// Replaces all of a card's directories. The database allows one primary at most
    /// (unique partial index) and refuses `branch_name` on an `inPlace` directory and a
    /// `newWorktree` one without it. Whether the card may still change its directories
    /// (no session yet) is the core's check.
    pub fn card_directories_replace(
        &mut self,
        card_id: &str,
        directories: &[NewDirectory],
    ) -> Result<Vec<DirectoryRow>> {
        let tx = self.conn.transaction()?;
        let rows = replace_directories(&tx, card_id, directories)?;
        tx.commit()?;
        Ok(rows)
    }

    /// [`Store::card_directories_replace`] for a card that uses explicit directories from now on
    /// (`commands.md` section 4.4): it stops following its board and its selection is dropped.
    pub fn card_set_explicit_directories(
        &mut self,
        card_id: &str,
        directories: &[NewDirectory],
    ) -> Result<Vec<DirectoryRow>> {
        let tx = self.conn.transaction()?;
        let rows = replace_directories(&tx, card_id, directories)?;
        tx.execute(
            "UPDATE cards SET uses_board_repositories = 0 WHERE id = ?1",
            params![card_id],
        )?;
        tx.execute(
            "DELETE FROM card_repositories WHERE card_id = ?1",
            params![card_id],
        )?;
        tx.commit()?;
        Ok(rows)
    }

    pub fn card_directories(&self, card_id: &str) -> Result<Vec<DirectoryRow>> {
        directories_of(&self.conn, card_id)
    }

    /// Every card's directories, for assembling card lists without a query per card.
    pub fn all_card_directories(&self) -> Result<HashMap<String, Vec<DirectoryRow>>> {
        let sql = format!("{DIR_SELECT} {DIR_ORDER}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], directory_from_row)?;
        let mut map: HashMap<String, Vec<DirectoryRow>> = HashMap::new();
        for row in rows {
            let dir = row??;
            map.entry(dir.card_id.clone()).or_default().push(dir);
        }
        Ok(map)
    }

    pub fn card_directory_get(&self, id: &str) -> Result<Option<DirectoryRow>> {
        let sql = format!("{DIR_SELECT} WHERE id = ?1");
        self.conn
            .query_row(&sql, params![id], directory_from_row)
            .optional()?
            .transpose()
    }

    /// Records the worktree created for a `newWorktree` directory (or clears it).
    pub fn card_directory_set_worktree(
        &mut self,
        id: &str,
        worktree_id: Option<&str>,
    ) -> Result<DirectoryRow> {
        let changed = self.conn.execute(
            "UPDATE card_directories SET worktree_id = ?2 WHERE id = ?1",
            params![id, worktree_id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("directory"));
        }
        self.card_directory_get(id)?
            .ok_or(StoreError::NotFound("directory"))
    }
}

fn directories_of(conn: &rusqlite::Connection, card_id: &str) -> Result<Vec<DirectoryRow>> {
    let sql = format!("{DIR_SELECT} WHERE card_id = ?1 {DIR_ORDER}");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![card_id], directory_from_row)?;
    rows.map(|r| r?).collect()
}
