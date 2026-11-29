//! Worktrees (`commands.md` section 4.9, `schema.md` `worktrees`).
//!
//! A `worktrees` row is never deleted by the app: a removed one keeps its `path` reserved
//! under `UNIQUE`. Recreating a removed worktree revives the same row
//! ([`Store::worktree_revive`]).

use rusqlite::{OptionalExtension, Row, params};
use switchyard_model::WorktreeInfo;
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::{Result, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWorktree {
    pub id: String,
    /// The repository root.
    pub repo_path: String,
    /// The worktree folder under `<data dir>/worktrees/`.
    pub path: String,
    pub branch: String,
    /// The resolved commit SHA at creation.
    pub base_ref: String,
    pub created_by_card_id: Option<String>,
    pub created_at: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeRow {
    pub id: String,
    pub repo_path: String,
    pub path: String,
    pub branch: String,
    pub base_ref: String,
    pub created_by_card_id: Option<String>,
    pub created_at: EpochMs,
    pub removed_at: Option<EpochMs>,
}

impl WorktreeRow {
    /// The wire type. `exists` is read from the file system by the core at query time.
    pub fn into_info(self, exists: bool) -> WorktreeInfo {
        WorktreeInfo {
            id: self.id,
            repo_path: self.repo_path,
            path: self.path,
            branch: self.branch,
            base_ref: self.base_ref,
            created_by_card_id: self.created_by_card_id,
            created_at: self.created_at,
            removed_at: self.removed_at,
            exists,
        }
    }
}

/// Filter of [`Store::worktrees_list`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorktreeQuery<'a> {
    pub repo_path: Option<&'a str>,
    /// Design choice (`commands.md` section 4.9, `worktree_list`): the contract does not say
    /// what `cardId` selects. Conservative reading: the worktrees the card created, plus
    /// those its directories point at.
    pub card_id: Option<&'a str>,
    pub include_removed: bool,
}

const WT_SELECT: &str = "SELECT id, repo_path, path, branch, base_ref, created_by_card_id, \
     created_at, removed_at FROM worktrees";

fn worktree_from_row(row: &Row<'_>) -> rusqlite::Result<WorktreeRow> {
    Ok(WorktreeRow {
        id: row.get(0)?,
        repo_path: row.get(1)?,
        path: row.get(2)?,
        branch: row.get(3)?,
        base_ref: row.get(4)?,
        created_by_card_id: row.get(5)?,
        created_at: row.get(6)?,
        removed_at: row.get(7)?,
    })
}

impl Store {
    /// The database refuses a second row with the same `path` (removed rows included).
    pub fn worktree_insert(&mut self, new: &NewWorktree) -> Result<WorktreeRow> {
        self.conn.execute(
            "INSERT INTO worktrees (id, repo_path, path, branch, base_ref, created_by_card_id, \
             created_at, removed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                new.id,
                new.repo_path,
                new.path,
                new.branch,
                new.base_ref,
                new.created_by_card_id,
                new.created_at
            ],
        )?;
        self.worktree_get(&new.id)?
            .ok_or(StoreError::NotFound("worktree"))
    }

    pub fn worktree_get(&self, id: &str) -> Result<Option<WorktreeRow>> {
        let sql = format!("{WT_SELECT} WHERE id = ?1");
        Ok(self
            .conn
            .query_row(&sql, params![id], worktree_from_row)
            .optional()?)
    }

    /// Exact string match on the stored path. Removed rows are found too: they keep their
    /// path reserved.
    pub fn worktree_by_path(&self, path: &str) -> Result<Option<WorktreeRow>> {
        let sql = format!("{WT_SELECT} WHERE path = ?1");
        Ok(self
            .conn
            .query_row(&sql, params![path], worktree_from_row)
            .optional()?)
    }

    /// True when a row (removed or not) holds this folder: the `taken` callback of
    /// `worktree_path()` (`adapter.md` section 8).
    pub fn worktree_path_taken(&self, path: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM worktrees WHERE path = ?1)",
            params![path],
            |r| r.get(0),
        )?)
    }

    /// By creation time, then ID.
    pub fn worktrees_list(&self, query: WorktreeQuery<'_>) -> Result<Vec<WorktreeRow>> {
        let sql = format!(
            "{WT_SELECT} WHERE (?1 IS NULL OR repo_path = ?1) \
             AND (?2 = 1 OR removed_at IS NULL) \
             AND (?3 IS NULL OR created_by_card_id = ?3 OR id IN \
                  (SELECT worktree_id FROM card_directories WHERE card_id = ?3 \
                   AND worktree_id IS NOT NULL)) \
             ORDER BY created_at, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params![
                query.repo_path,
                i64::from(query.include_removed),
                query.card_id
            ],
            worktree_from_row,
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Sets `removed_at`. Returns false (and changes nothing) when it was already set.
    pub fn worktree_mark_removed(&mut self, id: &str, at: EpochMs) -> Result<bool> {
        if self.worktree_get(id)?.is_none() {
            return Err(StoreError::NotFound("worktree"));
        }
        let changed = self.conn.execute(
            "UPDATE worktrees SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL",
            params![id, at],
        )?;
        Ok(changed > 0)
    }

    /// Recreation at the same path (`schema.md` section 4): exactly
    /// `UPDATE worktrees SET removed_at = NULL WHERE id = :id`, nothing else. No row is
    /// inserted; the ID, path, branch, repo path, creation time, creating card and base ref
    /// are untouched, and neither `card_directories.worktree_id` nor
    /// `session_directories.worktree_id` is rewritten. Refused when the row is not removed.
    pub fn worktree_revive(&mut self, id: &str) -> Result<WorktreeRow> {
        let row = self
            .worktree_get(id)?
            .ok_or(StoreError::NotFound("worktree"))?;
        if row.removed_at.is_none() {
            return Err(StoreError::Invalid("the worktree is not removed".into()));
        }
        self.conn.execute(
            "UPDATE worktrees SET removed_at = NULL WHERE id = ?1",
            params![id],
        )?;
        self.worktree_get(id)?
            .ok_or(StoreError::NotFound("worktree"))
    }

    /// The cards that use this worktree: as one of their directories, or as a directory of
    /// their current session (`worktreeInUse`, `commands.md` section 4.9 step 3). Distinct,
    /// by ID. Whether any of them has a live process is the core's question.
    pub fn worktree_users(&self, id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT card_id FROM card_directories WHERE worktree_id = ?1 \
             UNION \
             SELECT k.id FROM session_directories sd \
               JOIN cards k ON k.current_session_id = sd.session_id \
             WHERE sd.worktree_id = ?1 \
             ORDER BY 1",
        )?;
        let rows = stmt.query_map(params![id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }
}
