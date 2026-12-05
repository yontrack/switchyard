//! Claude profiles (`commands.md` section 4.14, `schema.md` section 3d).

use rusqlite::{Connection, OptionalExtension, Row, params};
use switchyard_model::ClaudeProfile;
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::{Result, StoreError};

const PROFILE_SELECT: &str =
    "SELECT id, name, config_dir, created_at, updated_at FROM claude_profiles";

fn profile_from_row(row: &Row<'_>) -> rusqlite::Result<ClaudeProfile> {
    Ok(ClaudeProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        config_dir: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

fn load(conn: &Connection, id: &str) -> Result<Option<ClaudeProfile>> {
    let sql = format!("{PROFILE_SELECT} WHERE id = ?1");
    Ok(conn
        .query_row(&sql, params![id], profile_from_row)
        .optional()?)
}

/// Why a profile write failed.
#[derive(Debug)]
pub enum ClaudeProfileError {
    /// Another profile has this name, ignoring case.
    DuplicateName,
    Store(StoreError),
}

impl From<StoreError> for ClaudeProfileError {
    fn from(e: StoreError) -> Self {
        ClaudeProfileError::Store(e)
    }
}

impl From<rusqlite::Error> for ClaudeProfileError {
    fn from(e: rusqlite::Error) -> Self {
        ClaudeProfileError::Store(e.into())
    }
}

/// A unique-index violation on the name is a duplicate; any other failure is the store's.
fn map_write(e: rusqlite::Error) -> ClaudeProfileError {
    match StoreError::from(e) {
        StoreError::Constraint(m) if m.contains("claude_profiles") => {
            ClaudeProfileError::DuplicateName
        }
        other => ClaudeProfileError::Store(other),
    }
}

impl Store {
    /// By `lower(name)`, then ID.
    pub fn claude_profiles_list(&self) -> Result<Vec<ClaudeProfile>> {
        let sql = format!("{PROFILE_SELECT} ORDER BY lower(trim(name)), id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], profile_from_row)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn claude_profile_get(&self, id: &str) -> Result<Option<ClaudeProfile>> {
        load(&self.conn, id)
    }

    /// The profile whose directory is `config_dir`, if any (to name it in an error).
    pub fn claude_profile_by_dir(&self, config_dir: &str) -> Result<Option<ClaudeProfile>> {
        let sql = format!("{PROFILE_SELECT} WHERE config_dir = ?1 ORDER BY lower(name) LIMIT 1");
        Ok(self
            .conn
            .query_row(&sql, params![config_dir], profile_from_row)
            .optional()?)
    }

    pub fn claude_profile_create(
        &mut self,
        id: &str,
        name: &str,
        config_dir: &str,
        now: EpochMs,
    ) -> std::result::Result<ClaudeProfile, ClaudeProfileError> {
        self.conn
            .execute(
                "INSERT INTO claude_profiles (id, name, config_dir, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![id, name, config_dir, now],
            )
            .map_err(map_write)?;
        Ok(load(&self.conn, id)?.ok_or(StoreError::NotFound("claude profile"))?)
    }

    pub fn claude_profile_update(
        &mut self,
        id: &str,
        name: Option<&str>,
        config_dir: Option<&str>,
        now: EpochMs,
    ) -> std::result::Result<ClaudeProfile, ClaudeProfileError> {
        let current = load(&self.conn, id)?.ok_or(StoreError::NotFound("claude profile"))?;
        self.conn
            .execute(
                "UPDATE claude_profiles SET name = ?2, config_dir = ?3, updated_at = ?4 \
                 WHERE id = ?1",
                params![
                    id,
                    name.unwrap_or(&current.name),
                    config_dir.unwrap_or(&current.config_dir),
                    now
                ],
            )
            .map_err(map_write)?;
        Ok(load(&self.conn, id)?.ok_or(StoreError::NotFound("claude profile"))?)
    }

    /// Whether any board, archived ones included, names the profile.
    pub fn claude_profile_used_by_board(&self, id: &str) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM boards WHERE claude_profile_id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// Deletes the row. The core has checked that nothing names it.
    pub fn claude_profile_delete(&mut self, id: &str) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM claude_profiles WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(StoreError::NotFound("claude profile"));
        }
        Ok(())
    }
}
