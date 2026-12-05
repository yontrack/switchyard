//! Sessions, their directory snapshot and launches (`commands.md` section 4.7,
//! `schema.md` `sessions`, `session_directories`, `session_launches`).
//!
//! Nothing here accepts launch argv, environment, terminal bytes or credentials
//! (`schema.md` section 5).

use rusqlite::{Connection, OptionalExtension, Row, params};
use switchyard_model::{
    AgentKind, DirectoryRole, EvidenceKind, ExitOutcome, LaunchInstructions, LaunchRecord,
    LaunchRecordKind, ModelInfo, PermissionMode, SessionRecord,
};
use switchyard_state::{EpochMs, ExitSummary};

use crate::Store;
use crate::error::{Result, StoreError};
use crate::util::{enum_from, enum_str, opt_enum_from, opt_enum_str, to_u32};

/// Input of [`Store::session_create`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSession {
    pub id: String,
    pub card_id: String,
    pub agent: AgentKind,
    /// The UUID passed with `--session-id`; `None` for Generic.
    pub cli_session_id: Option<String>,
    pub model_requested: Option<String>,
    pub permission_mode_requested: Option<PermissionMode>,
    pub created_at: EpochMs,
    /// The profile directory recorded at creation (`schema.md` 3d); `None`: none.
    pub claude_config_dir: Option<String>,
    /// The snapshot of the card's directories at first launch.
    pub directories: Vec<NewSessionDirectory>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSessionDirectory {
    pub role: DirectoryRole,
    pub position: u32,
    pub requested_path: String,
    /// The cwd or `--add-dir` value passed at first launch (history). Never rewritten.
    pub effective_path: String,
    /// The resume path source (`schema.md` section 4).
    pub worktree_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub id: String,
    pub card_id: String,
    pub agent: AgentKind,
    pub cli_session_id: Option<String>,
    pub model_requested: Option<String>,
    /// The last model seen from the CLI.
    pub model: Option<ModelInfo>,
    pub permission_mode_requested: Option<PermissionMode>,
    /// The last `permission_mode` seen in a payload; `manual` is stored as `default`.
    pub permission_mode_observed: Option<PermissionMode>,
    pub cli_version: Option<String>,
    pub cli_session_confirmed_by: Option<EvidenceKind>,
    pub created_at: EpochMs,
    pub ended_at: Option<EpochMs>,
    /// Recorded once, at creation.
    pub claude_config_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDirectoryRow {
    pub role: DirectoryRole,
    pub position: u32,
    pub requested_path: String,
    pub effective_path: String,
    pub worktree_id: Option<String>,
}

/// One directory of a session as a resume must pass it (`commands.md` section 4.7, "Directory
/// resolution for a resume").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeDirectory {
    pub role: DirectoryRole,
    pub position: u32,
    /// The `path` of the `worktrees` row when the directory has one (even a removed one, whose
    /// folder is where it will be recreated), else `effective_path`.
    pub path: String,
    pub worktree_id: Option<String>,
    /// False when the worktree row is removed: it does not resolve until recreated, and the
    /// card is restart-only meanwhile.
    pub resolves: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLaunch {
    pub id: String,
    pub session_id: String,
    pub kind: LaunchRecordKind,
    pub spawned_at: EpochMs,
    pub cli_version: Option<String>,
    /// What the launch passed as instructions (`schema.md` section 3e); never the text.
    pub instructions: Option<LaunchInstructions>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRow {
    pub session_id: String,
    /// `ended` or `failed`, set with the exit.
    pub outcome: Option<ExitOutcome>,
    pub record: LaunchRecord,
}

const SESSION_SELECT: &str = "SELECT id, card_id, agent, cli_session_id, model_requested, \
     model_id, model_display_name, permission_mode_requested, permission_mode_observed, \
     cli_version, cli_session_confirmed_by, created_at, ended_at, claude_config_dir FROM sessions";

fn session_from_row(row: &Row<'_>) -> rusqlite::Result<Result<SessionRow>> {
    let agent: String = row.get(2)?;
    let model_id: Option<String> = row.get(5)?;
    let model_name: Option<String> = row.get(6)?;
    let requested: Option<String> = row.get(7)?;
    let observed: Option<String> = row.get(8)?;
    let confirmed: Option<String> = row.get(10)?;
    let build = || -> Result<SessionRow> {
        Ok(SessionRow {
            id: row.get(0)?,
            card_id: row.get(1)?,
            agent: enum_from(&agent)?,
            cli_session_id: row.get(3)?,
            model_requested: row.get(4)?,
            model: model_id.map(|id| ModelInfo {
                id,
                display_name: model_name,
            }),
            permission_mode_requested: opt_enum_from(requested)?,
            permission_mode_observed: opt_enum_from(observed)?,
            cli_version: row.get(9)?,
            cli_session_confirmed_by: opt_enum_from(confirmed)?,
            created_at: row.get(11)?,
            ended_at: row.get(12)?,
            claude_config_dir: row.get(13)?,
        })
    };
    Ok(build())
}

fn load_session(conn: &Connection, id: &str) -> Result<Option<SessionRow>> {
    let sql = format!("{SESSION_SELECT} WHERE id = ?1");
    conn.query_row(&sql, params![id], session_from_row)
        .optional()?
        .transpose()
}

const LAUNCH_SELECT: &str = "SELECT id, session_id, kind, spawned_at, session_start_at, \
     exited_at, exit_code, exit_signal, stop_requested_by, session_end_reason, outcome, \
     degraded, cli_version, instructions FROM session_launches";

fn launch_from_row(row: &Row<'_>) -> rusqlite::Result<Result<LaunchRow>> {
    let kind: String = row.get(2)?;
    let exited_at: Option<EpochMs> = row.get(5)?;
    let stop: Option<String> = row.get(8)?;
    let outcome: Option<String> = row.get(10)?;
    let instructions: Option<String> = row.get(13)?;
    let build = || -> Result<LaunchRow> {
        let exit = match exited_at {
            Some(at) => Some(ExitSummary {
                code: row.get(6)?,
                signal: row.get(7)?,
                stop_requested_by: opt_enum_from(stop)?,
                session_end_reason: row.get(9)?,
                // The launch row keeps only its `SessionStart` time (no migration for this):
                // history entries read "reached" from that. The card's own status carries the
                // machine's fuller evidence rule and is the authority for the card face.
                reached_session_start: row.get::<_, Option<EpochMs>>(4)?.is_some(),
                at,
            }),
            None => None,
        };
        Ok(LaunchRow {
            session_id: row.get(1)?,
            outcome: opt_enum_from(outcome)?,
            record: LaunchRecord {
                id: row.get(0)?,
                kind: enum_from(&kind)?,
                spawned_at: row.get(3)?,
                session_start_at: row.get(4)?,
                exited_at,
                exit,
                degraded: row.get(11)?,
                cli_version: row.get(12)?,
                instructions: instructions.map(|j| serde_json::from_str(&j)).transpose()?,
            },
        })
    };
    Ok(build())
}

fn launches_of(conn: &Connection, session_id: &str) -> Result<Vec<LaunchRow>> {
    let sql = format!("{LAUNCH_SELECT} WHERE session_id = ?1 ORDER BY spawned_at, rowid");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![session_id], launch_from_row)?;
    rows.map(|r| r?).collect()
}

impl Store {
    /// Inserts the session and its directory snapshot and makes it the card's current session,
    /// in one transaction. A restart creates a new record; the earlier one stays in the history.
    pub fn session_create(&mut self, new: &NewSession) -> Result<SessionRow> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO sessions (id, card_id, agent, cli_session_id, model_requested, \
             permission_mode_requested, created_at, claude_config_dir) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                new.id,
                new.card_id,
                enum_str(&new.agent),
                new.cli_session_id,
                new.model_requested,
                opt_enum_str(&new.permission_mode_requested),
                new.created_at,
                new.claude_config_dir
            ],
        )?;
        for dir in &new.directories {
            tx.execute(
                "INSERT INTO session_directories (session_id, role, position, requested_path, \
                 effective_path, worktree_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    new.id,
                    enum_str(&dir.role),
                    dir.position,
                    dir.requested_path,
                    dir.effective_path,
                    dir.worktree_id
                ],
            )?;
        }
        let changed = tx.execute(
            "UPDATE cards SET current_session_id = ?2 WHERE id = ?1",
            params![new.card_id, new.id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("card"));
        }
        let row = load_session(&tx, &new.id)?.ok_or(StoreError::NotFound("session"))?;
        tx.commit()?;
        Ok(row)
    }

    pub fn session_get(&self, id: &str) -> Result<Option<SessionRow>> {
        load_session(&self.conn, id)
    }

    /// The card's current session, if any.
    pub fn session_current(&self, card_id: &str) -> Result<Option<SessionRow>> {
        let sql = format!(
            "{SESSION_SELECT} WHERE id = (SELECT current_session_id FROM cards WHERE id = ?1)"
        );
        self.conn
            .query_row(&sql, params![card_id], session_from_row)
            .optional()?
            .transpose()
    }

    /// Newest first.
    pub fn sessions_for_card(&self, card_id: &str) -> Result<Vec<SessionRow>> {
        let sql =
            format!("{SESSION_SELECT} WHERE card_id = ?1 ORDER BY created_at DESC, rowid DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![card_id], session_from_row)?;
        rows.map(|r| r?).collect()
    }

    /// `session_history`: the card's sessions, newest first, each with its launches in order.
    pub fn session_history(&self, card_id: &str) -> Result<Vec<SessionRecord>> {
        let mut out = Vec::new();
        for session in self.sessions_for_card(card_id)? {
            let launches = launches_of(&self.conn, &session.id)?
                .into_iter()
                .map(|l| l.record)
                .collect();
            out.push(SessionRecord {
                id: session.id,
                card_id: session.card_id,
                agent: session.agent,
                cli_session_id: session.cli_session_id,
                cli_session_confirmed_by: session.cli_session_confirmed_by,
                created_at: session.created_at,
                ended_at: session.ended_at,
                claude_config_dir: session.claude_config_dir,
                launches,
            });
        }
        Ok(out)
    }

    /// The directory snapshot of a session: primary first, then the additional ones in order.
    pub fn session_directories(&self, session_id: &str) -> Result<Vec<SessionDirectoryRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT role, position, requested_path, effective_path, worktree_id \
             FROM session_directories WHERE session_id = ?1 \
             ORDER BY CASE role WHEN 'primary' THEN 0 ELSE 1 END, position",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            let role: String = row.get(0)?;
            let position: i64 = row.get(1)?;
            Ok((role, position, row.get(2)?, row.get(3)?, row.get(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (role, position, requested_path, effective_path, worktree_id) = row?;
            out.push(SessionDirectoryRow {
                role: enum_from(&role)?,
                position: to_u32(position)?,
                requested_path,
                effective_path,
                worktree_id,
            });
        }
        Ok(out)
    }

    /// The directories a resume passes (`commands.md` section 4.7): a row with a worktree
    /// resolves to the `path` of its `worktrees` row if `removed_at` is NULL; an in-place row
    /// to its `effective_path`. A removed worktree does not resolve.
    pub fn session_resume_directories(&self, session_id: &str) -> Result<Vec<ResumeDirectory>> {
        let mut stmt = self.conn.prepare(
            "SELECT sd.role, sd.position, sd.effective_path, sd.worktree_id, w.path, w.removed_at \
             FROM session_directories sd LEFT JOIN worktrees w ON w.id = sd.worktree_id \
             WHERE sd.session_id = ?1 \
             ORDER BY CASE sd.role WHEN 'primary' THEN 0 ELSE 1 END, sd.position",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            let role: String = row.get(0)?;
            let position: i64 = row.get(1)?;
            let effective: String = row.get(2)?;
            let worktree_id: Option<String> = row.get(3)?;
            let worktree_path: Option<String> = row.get(4)?;
            let removed_at: Option<EpochMs> = row.get(5)?;
            Ok((
                role,
                position,
                effective,
                worktree_id,
                worktree_path,
                removed_at,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (role, position, effective, worktree_id, worktree_path, removed_at) = row?;
            let (path, resolves) = match worktree_path {
                Some(path) => (path, removed_at.is_none()),
                None => (effective, true),
            };
            out.push(ResumeDirectory {
                role: enum_from(&role)?,
                position: to_u32(position)?,
                path,
                worktree_id,
                resolves,
            });
        }
        Ok(out)
    }

    /// Records the model last seen from the CLI.
    pub fn session_set_model(&mut self, id: &str, model: &ModelInfo) -> Result<()> {
        self.session_update(
            "UPDATE sessions SET model_id = ?2, model_display_name = ?3 WHERE id = ?1",
            params![id, model.id, model.display_name],
        )
    }

    /// The last `permission_mode` seen in a payload (`manual` stored as `default`).
    pub fn session_set_permission_observed(
        &mut self,
        id: &str,
        mode: PermissionMode,
    ) -> Result<()> {
        self.session_update(
            "UPDATE sessions SET permission_mode_observed = ?2 WHERE id = ?1",
            params![id, enum_str(&mode)],
        )
    }

    pub fn session_set_cli_version(&mut self, id: &str, version: &str) -> Result<()> {
        self.session_update(
            "UPDATE sessions SET cli_version = ?2 WHERE id = ?1",
            params![id, version],
        )
    }

    /// Records the first session evidence (`cli_session_confirmed_by`). Later evidence does not
    /// replace it. Returns true when this call set it.
    pub fn session_confirm(&mut self, id: &str, by: EvidenceKind) -> Result<bool> {
        if load_session(&self.conn, id)?.is_none() {
            return Err(StoreError::NotFound("session"));
        }
        let changed = self.conn.execute(
            "UPDATE sessions SET cli_session_confirmed_by = ?2 \
             WHERE id = ?1 AND cli_session_confirmed_by IS NULL",
            params![id, enum_str(&by)],
        )?;
        Ok(changed > 0)
    }

    /// The CLI changed the session's ID inside the process (`/clear`, an in-session resume;
    /// `adapter.md` section 2, `CliSessionIdChanged`): later resumes use the new one.
    pub fn session_set_cli_session_id(&mut self, id: &str, cli_session_id: &str) -> Result<()> {
        self.session_update(
            "UPDATE sessions SET cli_session_id = ?2 WHERE id = ?1",
            params![id, cli_session_id],
        )
    }

    pub fn session_set_ended(&mut self, id: &str, at: EpochMs) -> Result<()> {
        self.session_update(
            "UPDATE sessions SET ended_at = ?2 WHERE id = ?1",
            params![id, at],
        )
    }

    fn session_update(&mut self, sql: &str, params: impl rusqlite::Params) -> Result<()> {
        let changed = self.conn.execute(sql, params)?;
        if changed == 0 {
            return Err(StoreError::NotFound("session"));
        }
        Ok(())
    }

    // ---- launches ---------------------------------------------------------------------

    pub fn launch_insert(&mut self, new: &NewLaunch) -> Result<LaunchRow> {
        self.conn.execute(
            "INSERT INTO session_launches (id, session_id, kind, spawned_at, cli_version, \
             instructions) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                new.id,
                new.session_id,
                enum_str(&new.kind),
                new.spawned_at,
                new.cli_version,
                new.instructions
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?
            ],
        )?;
        self.launch_get(&new.id)?
            .ok_or(StoreError::NotFound("launch"))
    }

    pub fn launch_get(&self, id: &str) -> Result<Option<LaunchRow>> {
        let sql = format!("{LAUNCH_SELECT} WHERE id = ?1");
        self.conn
            .query_row(&sql, params![id], launch_from_row)
            .optional()?
            .transpose()
    }

    /// A session's launches in spawn order.
    pub fn launches(&self, session_id: &str) -> Result<Vec<LaunchRow>> {
        launches_of(&self.conn, session_id)
    }

    /// The first `SessionStart` of the launch. Later calls keep the first time.
    pub fn launch_set_session_start(&mut self, id: &str, at: EpochMs) -> Result<()> {
        self.launch_update(
            id,
            "UPDATE session_launches SET session_start_at = ?2 \
             WHERE id = ?1 AND session_start_at IS NULL",
            params![id, at],
        )
    }

    /// The launch ran in degraded mode (state T06).
    pub fn launch_set_degraded(&mut self, id: &str) -> Result<()> {
        self.launch_update(
            id,
            "UPDATE session_launches SET degraded = 1 WHERE id = ?1",
            params![id],
        )
    }

    pub fn launch_set_cli_version(&mut self, id: &str, version: &str) -> Result<()> {
        self.launch_update(
            id,
            "UPDATE session_launches SET cli_version = ?2 WHERE id = ?1",
            params![id, version],
        )
    }

    /// Records the exit: `exited_at` is `exit.at`.
    pub fn launch_finish(
        &mut self,
        id: &str,
        exit: &ExitSummary,
        outcome: ExitOutcome,
    ) -> Result<()> {
        self.launch_update(
            id,
            "UPDATE session_launches SET exited_at = ?2, exit_code = ?3, exit_signal = ?4, \
             stop_requested_by = ?5, session_end_reason = ?6, outcome = ?7 WHERE id = ?1",
            params![
                id,
                exit.at,
                exit.code,
                exit.signal,
                opt_enum_str(&exit.stop_requested_by),
                exit.session_end_reason,
                enum_str(&outcome)
            ],
        )
    }

    /// Runs a guarded update on one launch. An unknown launch is `NotFound`; a guard that
    /// leaves the row alone (first value wins) is not an error.
    fn launch_update(&mut self, id: &str, sql: &str, params: impl rusqlite::Params) -> Result<()> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM session_launches WHERE id = ?1)",
            params![id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound("launch"));
        }
        self.conn.execute(sql, params)?;
        Ok(())
    }
}
