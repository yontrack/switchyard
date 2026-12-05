//! The last fetch outcome per instruction source (`commands.md` section 4.15, `schema.md`
//! section 3e, `instruction_fetches`).
//!
//! `ref` is the empty string for the remote's default branch. A failure keeps the previous
//! commit and success time, so the cached copy that is still used stays described.

use rusqlite::{OptionalExtension, Row, params};
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::Result;

/// One row of `instruction_fetches`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstructionFetchRow {
    pub url: String,
    /// `''` for the remote's default branch.
    pub r#ref: String,
    pub commit_sha: Option<String>,
    /// The last success.
    pub fetched_at: Option<EpochMs>,
    pub attempted_at: EpochMs,
    /// The last attempt's error; `None` when it succeeded.
    pub error: Option<String>,
}

const SELECT: &str =
    "SELECT url, ref, commit_sha, fetched_at, attempted_at, error FROM instruction_fetches";

fn from_row(row: &Row<'_>) -> rusqlite::Result<InstructionFetchRow> {
    Ok(InstructionFetchRow {
        url: row.get(0)?,
        r#ref: row.get(1)?,
        commit_sha: row.get(2)?,
        fetched_at: row.get(3)?,
        attempted_at: row.get(4)?,
        error: row.get(5)?,
    })
}

impl Store {
    pub fn instruction_fetch_get(
        &self,
        url: &str,
        r#ref: &str,
    ) -> Result<Option<InstructionFetchRow>> {
        let sql = format!("{SELECT} WHERE url = ?1 AND ref = ?2");
        Ok(self
            .conn
            .query_row(&sql, params![url, r#ref], from_row)
            .optional()?)
    }

    pub fn instruction_fetches_list(&self) -> Result<Vec<InstructionFetchRow>> {
        let sql = format!("{SELECT} ORDER BY url, ref");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], from_row)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// A successful fetch: the commit, the time, no error.
    pub fn instruction_fetch_succeeded(
        &mut self,
        url: &str,
        r#ref: &str,
        commit: &str,
        now: EpochMs,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO instruction_fetches (url, ref, commit_sha, fetched_at, attempted_at, error) \
             VALUES (?1, ?2, ?3, ?4, ?4, NULL) \
             ON CONFLICT(url, ref) DO UPDATE SET commit_sha = excluded.commit_sha, \
             fetched_at = excluded.fetched_at, attempted_at = excluded.attempted_at, error = NULL",
            params![url, r#ref, commit, now],
        )?;
        Ok(())
    }

    /// A failed fetch: the error and the attempt time; the previous commit and success time stay.
    pub fn instruction_fetch_failed(
        &mut self,
        url: &str,
        r#ref: &str,
        error: &str,
        now: EpochMs,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO instruction_fetches (url, ref, commit_sha, fetched_at, attempted_at, error) \
             VALUES (?1, ?2, NULL, NULL, ?3, ?4) \
             ON CONFLICT(url, ref) DO UPDATE SET attempted_at = excluded.attempted_at, \
             error = excluded.error",
            params![url, r#ref, now, error],
        )?;
        Ok(())
    }

    /// Every row of `url` (the cache repository was deleted).
    pub fn instruction_fetches_delete_url(&mut self, url: &str) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM instruction_fetches WHERE url = ?1",
            params![url],
        )?)
    }
}
