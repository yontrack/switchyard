//! Dense positions (`schema.md` section 4).
//!
//! `position` is a dense integer from 0 among the non-archived siblings: boards globally,
//! columns per board, cards per column, views globally. Every function here works inside the
//! caller's transaction and leaves the scope dense and tie-free. Archived rows keep their
//! last position and are not numbered.

use rusqlite::{Connection, params};

use crate::error::Result;

/// A set of siblings that is numbered together.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Scope<'a> {
    Boards,
    Columns { board_id: &'a str },
    Cards { column_id: &'a str },
    Views,
    BoardRepositories { board_id: &'a str },
}

impl Scope<'_> {
    fn select_sql(&self) -> &'static str {
        match self {
            Scope::Boards => {
                "SELECT id FROM boards WHERE archived_at IS NULL ORDER BY position, id"
            }
            Scope::Columns { .. } => {
                "SELECT id FROM columns WHERE board_id = ?1 AND archived_at IS NULL \
                 ORDER BY position, id"
            }
            Scope::Cards { .. } => {
                "SELECT id FROM cards WHERE column_id = ?1 AND archived_at IS NULL \
                 ORDER BY position, id"
            }
            Scope::Views => "SELECT id FROM views ORDER BY position, id",
            Scope::BoardRepositories { .. } => {
                "SELECT id FROM board_repositories WHERE board_id = ?1 ORDER BY position, id"
            }
        }
    }

    fn update_sql(&self) -> &'static str {
        match self {
            Scope::Boards => "UPDATE boards SET position = ?1 WHERE id = ?2 AND position <> ?1",
            Scope::Columns { .. } => {
                "UPDATE columns SET position = ?1 WHERE id = ?2 AND position <> ?1"
            }
            Scope::Cards { .. } => {
                "UPDATE cards SET position = ?1 WHERE id = ?2 AND position <> ?1"
            }
            Scope::Views => "UPDATE views SET position = ?1 WHERE id = ?2 AND position <> ?1",
            Scope::BoardRepositories { .. } => {
                "UPDATE board_repositories SET position = ?1 WHERE id = ?2 AND position <> ?1"
            }
        }
    }

    fn key(&self) -> Option<&str> {
        match self {
            Scope::Boards | Scope::Views => None,
            Scope::Columns { board_id } => Some(board_id),
            Scope::Cards { column_id } => Some(column_id),
            Scope::BoardRepositories { board_id } => Some(board_id),
        }
    }
}

/// The IDs of the numbered siblings, in position order.
pub(crate) fn sibling_ids(conn: &Connection, scope: Scope<'_>) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(scope.select_sql())?;
    let mut ids = Vec::new();
    let mut rows = match scope.key() {
        Some(key) => stmt.query(params![key])?,
        None => stmt.query([])?,
    };
    while let Some(row) = rows.next()? {
        ids.push(row.get::<_, String>(0)?);
    }
    Ok(ids)
}

/// Writes `ids` as positions 0, 1, 2, ... (only the rows whose position changes).
pub(crate) fn write_order(conn: &Connection, scope: Scope<'_>, ids: &[String]) -> Result<()> {
    let mut stmt = conn.prepare_cached(scope.update_sql())?;
    for (index, id) in ids.iter().enumerate() {
        stmt.execute(params![crate::util::to_i64(index), id])?;
    }
    Ok(())
}

/// Closes the gaps after a row left the scope (archived, moved away, deleted).
pub(crate) fn renumber(conn: &Connection, scope: Scope<'_>) -> Result<()> {
    let ids = sibling_ids(conn, scope)?;
    write_order(conn, scope, &ids)
}

/// Puts `id` at `to_index` among its (non-archived) siblings; `None` or a value above the
/// count means last. `id` may already be in the scope (a reorder) or just have joined it (an
/// unarchive, a move): it is taken out of the order first and inserted at the index.
/// Returns the final index.
pub(crate) fn place(
    conn: &Connection,
    scope: Scope<'_>,
    id: &str,
    to_index: Option<u32>,
) -> Result<usize> {
    let mut ids = sibling_ids(conn, scope)?;
    ids.retain(|other| other != id);
    let index = match to_index {
        Some(i) => (i as usize).min(ids.len()),
        None => ids.len(),
    };
    ids.insert(index, id.to_string());
    write_order(conn, scope, &ids)?;
    Ok(index)
}
