//! Card DTOs: `CardSummary` and `CardDetail` from the database rows, the live records of the
//! hub and the session evidence (`commands.md` sections 3 and 4.7, `events.md` section 2).
//!
//! Every read that returns a card starts with [`Inner::read_ctx`]: the current `seq` and a copy
//! of the live records, in one critical section of the hub. The database is read afterwards.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use switchyard_model::{
    AgentKind, CardDetail, CardDirectory, CardSummary, CoreError, DirectoryRole, ExitOutcome,
    LaunchRecordKind, WorktreeInfo,
};
use switchyard_state::{SessionState, SessionStatus};
use switchyard_store::{CardRow, DirectoryRow, Store, WorktreeRow};

use std::sync::Arc;

use crate::hub::Live;
use crate::inner::{Inner, lock};

/// How long a repository lookup stays cached.
const REPO_CACHE_TTL: Duration = Duration::from_secs(60);

pub(crate) struct ReadCtx {
    pub seq: u64,
    pub live: HashMap<String, Live>,
}

/// Everything the database says about a set of cards, read under one store lock.
struct Gathered {
    tags: HashMap<String, Vec<String>>,
    dirs: HashMap<String, Vec<DirectoryRow>>,
    costs: HashMap<String, switchyard_store::CardCost>,
    worktrees: HashMap<String, WorktreeRow>,
    flags: HashMap<String, (bool, bool)>,
}

/// `(resumable, restartable)` of a card (`commands.md` section 4.7).
pub(crate) fn resume_flags(
    store: &Store,
    row: &CardRow,
    state: SessionState,
) -> switchyard_store::Result<(bool, bool)> {
    if state.is_live() || state == SessionState::Draft {
        return Ok((false, false));
    }
    let Some(session_id) = &row.current_session_id else {
        return Ok((false, true));
    };
    let Some(session) = store.session_get(session_id)? else {
        return Ok((false, true));
    };
    if session.agent == AgentKind::Generic {
        return Ok((false, true));
    }
    let evidence = session.cli_session_id.is_some() && session.cli_session_confirmed_by.is_some();
    if !evidence {
        return Ok((false, true));
    }
    let resolves = store
        .session_resume_directories(session_id)?
        .iter()
        .all(|d| d.resolves);
    if !resolves {
        return Ok((false, true));
    }
    // Resumable. Restartable only when the last launch was a resume that the CLI refused:
    // it ended `failed` without a `sessionStarted`.
    let launches = store.launches(session_id)?;
    let refused = launches.last().is_some_and(|l| {
        l.record.kind == LaunchRecordKind::Resume
            && l.outcome == Some(ExitOutcome::Failed)
            && l.record.session_start_at.is_none()
    });
    Ok((true, refused))
}

pub(crate) fn effective_path(
    dir: &DirectoryRow,
    worktrees: &HashMap<String, WorktreeRow>,
) -> String {
    dir.worktree_id
        .as_ref()
        .and_then(|id| worktrees.get(id))
        .map_or_else(|| dir.path.clone(), |w| w.path.clone())
}

impl Inner {
    /// [`Inner::read_ctx`] after the repository lookups of every card directory were done on
    /// a blocking thread: `git` never runs on a runtime thread for the reads that call this.
    /// (A lookup that expires between the warm-up and the read still runs inline, once.)
    pub async fn read_ctx_warm(self: &Arc<Self>) -> ReadCtx {
        let this = Arc::clone(self);
        let _ = tokio::task::spawn_blocking(move || this.warm_repo_cache()).await;
        self.read_ctx()
    }

    fn warm_repo_cache(&self) {
        let Ok(all) = self.db(|s| s.all_card_directories()) else {
            return;
        };
        for dir in all.values().flatten() {
            if dir.worktree_id.is_none() {
                let _ = self.repository_of(&dir.path);
            }
        }
    }

    pub fn read_ctx(&self) -> ReadCtx {
        let (seq, live) = self.hub.read_all();
        ReadCtx { seq, live }
    }

    /// The repository root of a directory, cached for a minute. A directory outside a
    /// repository, or a failed lookup, stands for itself (`CardSummary.repositoryPaths`:
    /// "repo roots or dirs of all card directories").
    pub fn repository_of(&self, path: &str) -> String {
        {
            let cache = lock(&self.repo_cache);
            if let Some((at, found)) = cache.get(path)
                && at.elapsed() < REPO_CACHE_TTL
            {
                return found.clone().unwrap_or_else(|| path.to_string());
            }
        }
        let found = self
            .worktrees
            .inspect(Path::new(path))
            .ok()
            .and_then(|info| info.main_root.or(info.git_root))
            .map(|p| p.to_string_lossy().into_owned());
        lock(&self.repo_cache).insert(path.to_string(), (Instant::now(), found.clone()));
        found.unwrap_or_else(|| path.to_string())
    }

    fn gather(&self, rows: &[CardRow], ctx: &ReadCtx) -> Result<Gathered, CoreError> {
        self.db(|s| {
            let worktrees = s
                .worktrees_list(switchyard_store::WorktreeQuery {
                    include_removed: true,
                    ..Default::default()
                })?
                .into_iter()
                .map(|w| (w.id.clone(), w))
                .collect();
            let mut flags = HashMap::new();
            for row in rows {
                let state = ctx
                    .live
                    .get(&row.id)
                    .map_or(row.status.state, |l| l.status.state);
                flags.insert(row.id.clone(), resume_flags(s, row, state)?);
            }
            Ok(Gathered {
                tags: s.all_card_tag_ids()?,
                dirs: s.all_card_directories()?,
                costs: s.all_card_costs()?,
                worktrees,
                flags,
            })
        })
    }

    pub fn summaries(
        &self,
        ctx: &ReadCtx,
        rows: Vec<CardRow>,
    ) -> Result<Vec<CardSummary>, CoreError> {
        let gathered = self.gather(&rows, ctx)?;
        Ok(rows
            .into_iter()
            .map(|row| self.summary_from(ctx, &gathered, row))
            .collect())
    }

    fn summary_from(&self, ctx: &ReadCtx, g: &Gathered, row: CardRow) -> CardSummary {
        let dirs = g.dirs.get(&row.id).map(Vec::as_slice).unwrap_or_default();
        let live = ctx.live.get(&row.id);
        let status: SessionStatus = live.map_or_else(|| row.status.clone(), |l| l.status.clone());
        let notices = live.map(Live::merged_notices).unwrap_or_default();
        let primary_path = dirs
            .iter()
            .find(|d| d.role == DirectoryRole::Primary)
            .map(|d| effective_path(d, &g.worktrees));
        let mut repository_paths: Vec<String> = Vec::new();
        for dir in dirs {
            let repo = match dir.worktree_id.as_ref().and_then(|id| g.worktrees.get(id)) {
                Some(w) => w.repo_path.clone(),
                None => self.repository_of(&dir.path),
            };
            if !repository_paths.contains(&repo) {
                repository_paths.push(repo);
            }
        }
        let (resumable, restartable) = g.flags.get(&row.id).copied().unwrap_or((false, false));
        CardSummary {
            tag_ids: g.tags.get(&row.id).cloned().unwrap_or_default(),
            agent: row.agent,
            model: row.model,
            resolved_model: row.resolved_model,
            status,
            notices,
            session_started_at: row.session_started_at,
            primary_path,
            repository_paths,
            cost_usd: g.costs.get(&row.id).map(|c| c.usd),
            has_session: row.has_session,
            resumable,
            restartable,
            live_seq: live.map_or(0, |l| l.live_seq),
            archived_at: row.archived_at,
            updated_at: row.updated_at,
            id: row.id,
            board_id: row.board_id,
            column_id: row.column_id,
            position: row.position,
            title: row.title,
            color: row.color,
        }
    }

    pub fn detail_of(&self, id: &str) -> Result<CardDetail, CoreError> {
        let ctx = self.read_ctx();
        let row = self
            .db(|s| s.card_get(id))?
            .ok_or_else(|| crate::error::not_found("card"))?;
        self.detail_from(&ctx, row)
    }

    pub fn detail_from(&self, ctx: &ReadCtx, row: CardRow) -> Result<CardDetail, CoreError> {
        let draft_prompt = row.draft_prompt.clone();
        let permission_mode = row.permission_mode;
        let generic_command = row.generic_command.clone();
        let created_at = row.created_at;
        let card_id = row.id.clone();
        let gathered = self.gather(std::slice::from_ref(&row), ctx)?;
        let summary = self.summary_from(ctx, &gathered, row);
        let directories = gathered
            .dirs
            .get(&card_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|d| directory_dto(d, &gathered.worktrees))
            .collect();
        Ok(CardDetail {
            summary,
            draft_prompt,
            permission_mode,
            generic_command,
            directories,
            created_at,
        })
    }

    /// The directories of a card as DTOs, read fresh.
    pub fn directories_of(&self, card_id: &str) -> Result<Vec<CardDirectory>, CoreError> {
        self.db(|s| {
            let worktrees: HashMap<String, WorktreeRow> = s
                .worktrees_list(switchyard_store::WorktreeQuery {
                    include_removed: true,
                    ..Default::default()
                })?
                .into_iter()
                .map(|w| (w.id.clone(), w))
                .collect();
            Ok(s.card_directories(card_id)?
                .iter()
                .map(|d| directory_dto(d, &worktrees))
                .collect())
        })
    }
}

pub(crate) fn directory_dto(
    dir: &DirectoryRow,
    worktrees: &HashMap<String, WorktreeRow>,
) -> CardDirectory {
    let worktree: Option<WorktreeInfo> = dir
        .worktree_id
        .as_ref()
        .and_then(|id| worktrees.get(id))
        .map(|w| w.clone().into_info(Path::new(&w.path).exists()));
    CardDirectory {
        id: dir.id.clone(),
        role: dir.role,
        position: dir.position,
        path: dir.path.clone(),
        mode: dir.mode,
        branch_name: dir.branch_name.clone(),
        base_ref: dir.base_ref.clone(),
        effective_path: effective_path(dir, worktrees),
        worktree,
    }
}

/// Card order in a view (`commands.md` section 3): `needsPermission`, `stuck`, `failed`,
/// `waitingForMe`, `running`, `starting`, `ended`, `draft`; then `status.since` descending.
pub(crate) fn view_rank(state: SessionState) -> u8 {
    match state {
        SessionState::NeedsPermission => 0,
        SessionState::Stuck => 1,
        SessionState::Failed => 2,
        SessionState::WaitingForMe => 3,
        SessionState::Running => 4,
        SessionState::Starting => 5,
        SessionState::Ended => 6,
        SessionState::Draft => 7,
    }
}

pub(crate) fn sort_view_order(cards: &mut [CardSummary]) {
    cards.sort_by(|a, b| {
        view_rank(a.status.state)
            .cmp(&view_rank(b.status.state))
            .then(b.status.since.cmp(&a.status.since))
            .then(a.id.cmp(&b.id))
    });
}
