//! Dense positions (`schema.md` section 4).
//!
//! Only three kinds of rows are positioned (issue #26; space notes 2026-12-17): boards
//! globally, board repositories per board, and space notes per board. `position` is a dense integer from 0 among the non-archived siblings. Every
//! function here works inside the caller's transaction and leaves the scope dense and
//! tie-free. Archived boards keep their last position and are not numbered. Cards are not
//! positioned: they are ordered by `created_at`, then `id`.

use rusqlite::{Connection, params};

use crate::error::Result;

/// A set of siblings that is numbered together.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Scope<'a> {
    Boards,
    BoardRepositories {
        board_id: &'a str,
    },
    /// The notes of one space, archived or not (`schema.md` section 4).
    BoardNotes {
        board_id: &'a str,
    },
}

impl Scope<'_> {
    fn select_sql(&self) -> &'static str {
        match self {
            Scope::Boards => {
                "SELECT id FROM boards WHERE archived_at IS NULL ORDER BY position, id"
            }
            Scope::BoardRepositories { .. } => {
                "SELECT id FROM board_repositories WHERE board_id = ?1 ORDER BY position, id"
            }
            Scope::BoardNotes { .. } => {
                "SELECT id FROM board_notes WHERE board_id = ?1 ORDER BY position, id"
            }
        }
    }

    fn update_sql(&self) -> &'static str {
        match self {
            Scope::Boards => "UPDATE boards SET position = ?1 WHERE id = ?2 AND position <> ?1",
            Scope::BoardRepositories { .. } => {
                "UPDATE board_repositories SET position = ?1 WHERE id = ?2 AND position <> ?1"
            }
            Scope::BoardNotes { .. } => {
                "UPDATE board_notes SET position = ?1 WHERE id = ?2 AND position <> ?1"
            }
        }
    }

    fn key(&self) -> Option<&str> {
        match self {
            Scope::Boards => None,
            Scope::BoardRepositories { board_id } | Scope::BoardNotes { board_id } => {
                Some(board_id)
            }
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

/// Closes the gaps after a row left the scope (archived, deleted).
pub(crate) fn renumber(conn: &Connection, scope: Scope<'_>) -> Result<()> {
    let ids = sibling_ids(conn, scope)?;
    write_order(conn, scope, &ids)
}

/// Puts `id` at `to_index` among its (non-archived) siblings; `None` or a value above the
/// count means last. `id` may already be in the scope (a reorder) or just have joined it (an
/// unarchive): it is taken out of the order first and inserted at the index. Returns the
/// final index.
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
