//! Starting, resuming, stopping and quitting sessions (`commands.md` sections 4.1 and 4.7).

use crate::remote_control::remote_control_name;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use switchyard_agent::{
    AdapterError, AgentAdapter, AgentProbe, LaunchKind as AdapterLaunchKind, LaunchRequest,
    ProbeContext, RelayRegistration, SettingsLookup,
};
use switchyard_model::{
    AgentKind, CoreError, DirectoryMode, DirectoryRole, ErrorCode, ErrorDetails, LaunchRecordKind,
    SessionResumeRequest, SessionStartRequest, SessionStartResult,
};
use switchyard_platform::process::terminate;
use switchyard_platform::pty::{PtySize, PtySpawnSpec};
use switchyard_state::{CardNotice, SessionMachine, SessionState, StopRequester};
use switchyard_store::{
    CardRow, DirectoryRow, NewLaunch, NewSession, NewSessionDirectory, SessionRow,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::{oneshot, watch};

use super::io::{OutputBudget, PtyWriter, pump_output};
use super::task::{TaskInit, run};
use super::{SessionHandle, SessionMsg};
use crate::assemble::follows_board;
use crate::commands::common::valid_branch_name;
use crate::config::AgentPolicy;
use crate::error::{err, internal, invalid, not_found};
use crate::inner::{CachedProbe, Inner, ProbeKey, lock, machine_config, new_id, random_hex};
use crate::instructions::LaunchInstructionsPlan;

/// `session_stop` waits this long for the task to take the stop before it stops the process
/// itself.
const STOP_REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// The whole of `app_quit`'s stop (`commands.md` section 4.1).
const QUIT_TIMEOUT: Duration = Duration::from_secs(6);
/// How long a start waits for the task to take over the new process.
const READY_TIMEOUT: Duration = Duration::from_secs(10);

/// A start that has been accepted: the card counts as live from here, so a second start, a
/// delete or a worktree removal is refused while the first one runs its steps. Dropped without
/// [`Reservation::commit`], the entry goes away.
pub(crate) struct Reservation {
    inner: Arc<Inner>,
    card_id: String,
    handle: Arc<SessionHandle>,
    rx: Option<UnboundedReceiver<SessionMsg>>,
    done_tx: Option<watch::Sender<bool>>,
    /// The task owns the entry now and removes it itself when the session ends.
    committed: bool,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if !self.committed {
            self.inner
                .remove_session(&self.card_id, &self.handle.launch_id);
        }
    }
}

impl Inner {
    /// `invalidState` if the card already has a session entry.
    pub(crate) fn reserve(self: &Arc<Self>, card_id: &str) -> Result<Reservation, CoreError> {
        let (tx, rx) = unbounded_channel();
        let (done_tx, done_rx) = watch::channel(false);
        let handle = Arc::new(SessionHandle {
            launch_id: new_id(),
            tx,
            done: done_rx,
            join: std::sync::Mutex::new(None),
            pty: std::sync::OnceLock::new(),
            writer: std::sync::OnceLock::new(),
            input_seen: std::sync::atomic::AtomicBool::new(false),
            output: Arc::new(OutputBudget::default()),
        });
        {
            let mut sessions = lock(&self.sessions);
            if sessions.contains_key(card_id) {
                return Err(err(
                    ErrorCode::InvalidState,
                    "the card already has a live process",
                ));
            }
            sessions.insert(card_id.to_string(), Arc::clone(&handle));
        }
        Ok(Reservation {
            inner: Arc::clone(self),
            card_id: card_id.to_string(),
            handle,
            rx: Some(rx),
            done_tx: Some(done_tx),
            committed: false,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LaunchKind {
    Fresh,
    Resume,
}

/// The attached files of a launch.
#[derive(Default)]
struct LaunchAttachments {
    paths: Vec<PathBuf>,
    dir: Option<PathBuf>,
}

/// What a launch needs, after the request has been validated.
struct LaunchPlan {
    card: CardRow,
    kind: LaunchKind,
    adapter: Arc<dyn AgentAdapter>,
    probe: AgentProbe,
    /// `Some` for a new session record (first start or restart).
    new_session: Option<NewSession>,
    session_id: String,
    cli_session_id: Option<String>,
    cwd: PathBuf,
    additional_dirs: Vec<PathBuf>,
    model: Option<String>,
    permission_mode: Option<switchyard_model::PermissionMode>,
    prompt: Option<String>,
    /// The card's attachments folder, for an agent with the `attachments` capability and a
    /// card that has attachments (`commands.md` section 4.13).
    attachments_dir: Option<PathBuf>,
    /// The profile directory recorded on the session (`commands.md` section 4.14).
    claude_config_dir: Option<PathBuf>,
    /// The composed instructions, their launch record and notices (`commands.md` section 4.15).
    instructions: LaunchInstructionsPlan,
    size: PtySize,
}

/// The prompt a launch passes: `None` when it is empty after `trim`, the rule the adapter
/// applies to the command line (`agent/src/claude/argv.rs`). `initialPrompt` of the `launched`
/// event is derived from the result, so the machine never expects a turn that was not asked for.
pub(crate) fn effective_prompt(prompt: &str) -> Option<String> {
    (!prompt.trim().is_empty()).then(|| prompt.to_string())
}

fn check_size(cols: u32, rows: u32) -> Result<PtySize, CoreError> {
    let valid = |v: u32| (1..=1000).contains(&v);
    if !valid(cols) {
        return Err(invalid("cols", "must be between 1 and 1000"));
    }
    if !valid(rows) {
        return Err(invalid("rows", "must be between 1 and 1000"));
    }
    Ok(PtySize {
        cols: u16::try_from(cols).unwrap_or(1000),
        rows: u16::try_from(rows).unwrap_or(1000),
    })
}

pub(crate) fn pty_size(cols: u32, rows: u32) -> Result<PtySize, CoreError> {
    check_size(cols, rows)
}

fn adapter_error(error: AdapterError) -> CoreError {
    match error {
        AdapterError::NotFound | AdapterError::NotAllowed | AdapterError::VersionProbeFailed(_) => {
            err(
                ErrorCode::AgentUnavailable,
                "the agent program is not available",
            )
        }
        AdapterError::PromptTooLong { limit, actual } => CoreError {
            code: ErrorCode::PromptTooLong,
            message: "the draft prompt is too long for the command line".to_string(),
            details: Some(Box::new(ErrorDetails::Limit {
                limit: limit as u64,
                actual: actual as u64,
            })),
        },
        AdapterError::InvalidRequest(_) => {
            err(ErrorCode::InvalidArgument, "the launch request is invalid")
        }
        AdapterError::Io(e) => err(
            ErrorCode::SpawnFailed,
            format!("the launch files could not be written: {}", e.kind()),
        ),
    }
}

impl Inner {
    // ---- probing ------------------------------------------------------------------------

    fn probe_context(&self, kind: AgentKind, generic_program: Option<PathBuf>) -> ProbeContext {
        let settings = self.settings_now();
        let (allow_path_lookup, allowed_program) = match &self.policy {
            AgentPolicy::Production => (true, None),
            AgentPolicy::TestOnly { fake_cli } => (
                false,
                Some(std::fs::canonicalize(fake_cli).unwrap_or_else(|_| fake_cli.clone())),
            ),
        };
        ProbeContext {
            path_env: self.path_env.clone(),
            base_env: switchyard_platform::env::child_env(&self.parent_env, &self.path_env),
            override_program: match kind {
                AgentKind::ClaudeCode => settings.claude_path.map(PathBuf::from),
                AgentKind::Generic => generic_program,
            },
            allow_path_lookup,
            allowed_program,
        }
    }

    /// Probes an agent. Blocking (up to 5 s for `--version`), so it runs off the runtime.
    pub(crate) async fn probe_agent(
        self: &Arc<Self>,
        kind: AgentKind,
        generic_program: Option<PathBuf>,
    ) -> AgentProbe {
        let ctx = self.probe_context(kind, generic_program);
        let key = ProbeKey {
            kind,
            configured: ctx.override_program.clone(),
        };
        let adapter = Arc::clone(self.adapter(kind));
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            // A probe runs `--version`: once per program for the run, while the file is
            // unchanged. The key holds what the settings or the card point at, so changing
            // `claudePath` (or the generic command) probes again; the file's modification time
            // and size catch an upgrade in place. A probe that found no program or no
            // readable version is not kept: the user may install or fix it.
            if let Some(hit) = lock(&this.probe_cache).get(&key)
                && fingerprint(hit.probe.program.as_deref()) == hit.fingerprint
                && hit.fingerprint.is_some()
            {
                return hit.probe.clone();
            }
            let probe = adapter.probe(&ctx);
            let keep = probe.program.is_some()
                && (probe.version.is_some() || probe.tested_range.is_none());
            if keep {
                let fingerprint = fingerprint(probe.program.as_deref());
                lock(&this.probe_cache).insert(
                    key,
                    CachedProbe {
                        probe: probe.clone(),
                        fingerprint,
                    },
                );
            }
            probe
        })
        .await
        .unwrap_or(AgentProbe {
            program: None,
            version: None,
            version_tested: false,
            tested_range: None,
        })
    }

    // ---- start and resume ---------------------------------------------------------------

    /// The attachments a launch of `card` hands to the agent: nothing unless the adapter has
    /// the capability and the card has attachments.
    fn attachments_for_launch(
        &self,
        card: &CardRow,
        capable: bool,
    ) -> Result<LaunchAttachments, CoreError> {
        if !capable || card.attachment_count == 0 {
            return Ok(LaunchAttachments::default());
        }
        let dtos = self.card_attachments(&card.id)?;
        let dir = self
            .data
            .card_attachments_dir(&card.id)
            .map_err(|_| internal("the attachments folder of the card cannot be named"))?;
        Ok(LaunchAttachments {
            paths: dtos.into_iter().map(|a| PathBuf::from(a.path)).collect(),
            dir: Some(dir),
        })
    }

    fn load_card(&self, card_id: &str) -> Result<CardRow, CoreError> {
        let card = self
            .db(|s| s.card_get(card_id))?
            .ok_or_else(|| not_found("card"))?;
        if card.archived_at.is_some() {
            return Err(not_found("card"));
        }
        Ok(card)
    }

    fn live_state(&self, card: &CardRow) -> SessionState {
        self.hub
            .read_card(&card.id)
            .map_or(card.status.state, |l| l.status.state)
    }

    pub(crate) async fn session_start_impl(
        self: &Arc<Self>,
        req: SessionStartRequest,
    ) -> Result<SessionStartResult, CoreError> {
        let size = check_size(req.cols, req.rows)?;
        let card = self.load_card(&req.card_id)?;
        let state = self.live_state(&card);
        if self.is_live(&card.id) || state.is_live() {
            return Err(err(
                ErrorCode::InvalidState,
                "the card already has a live process",
            ));
        }
        // From here the card counts as live: a second `session_start` of it gets
        // `invalidState` instead of running the steps below at the same time.
        let reservation = self.reserve(&card.id)?;
        if state != SessionState::Draft && !self.flags_for(&card.id, state).1 {
            return Err(err(ErrorCode::InvalidState, "the card cannot be started"));
        }
        // (1) the card: generic command, a primary directory, directories on disk.
        if card.agent == AgentKind::Generic
            && card.generic_command.as_ref().is_none_or(|c| c.is_empty())
        {
            return Err(invalid("genericCommand", "a generic card needs a command"));
        }
        // A draft that follows its board has its directories computed from it.
        let dirs = self.card_directory_rows(&card)?;
        if !dirs.iter().any(|d| d.role == DirectoryRole::Primary) {
            return Err(invalid("directories", "noPrimaryDirectory"));
        }
        if follows_board(&card) {
            for branch in dirs.iter().filter_map(|d| d.branch_name.as_deref()) {
                if !valid_branch_name(branch) {
                    return Err(invalid("branchName", "not a valid git branch name"));
                }
            }
        }
        self.check_directories_exist(&dirs)?;
        // The profile of the board, recorded on the new session. Generic ignores profiles.
        let claude_config_dir = match card.agent {
            AgentKind::ClaudeCode => self.resolve_profile_dir(&card.board_id)?,
            AgentKind::Generic => None,
        };
        if let Some(dir) = &claude_config_dir {
            self.check_profile_dir(dir)?;
        }
        // (2) probe, before anything is created.
        let generic_program = card
            .generic_command
            .as_ref()
            .and_then(|c| c.first())
            .map(PathBuf::from);
        let probe = self.probe_agent(card.agent, generic_program).await;
        if probe.program.is_none() {
            return Err(err(
                ErrorCode::AgentUnavailable,
                "the agent program was not found",
            ));
        }
        // (2b) the instructions of a Claude Code card: fetched, composed, refused when too large,
        // before a worktree is created or anything is spawned (`commands.md` section 4.15).
        let instructions = match card.agent {
            AgentKind::ClaudeCode => self.instructions_for_launch(&card).await?,
            AgentKind::Generic => LaunchInstructionsPlan::default(),
        };
        // (3) the directories of a card that follows its board are stored with their branches
        // made free, then pending worktrees are created, or recreated at their old path.
        let this = Arc::clone(self);
        let card_for_dirs = card.clone();
        tokio::task::spawn_blocking(move || {
            if follows_board(&card_for_dirs) {
                this.materialise_board_directories(&card_for_dirs)?;
            }
            this.ensure_worktrees_for_start(&card_for_dirs.id)
        })
        .await
        .map_err(|_| crate::error::internal("worktree task failed"))??;
        // (4) the launch request, from a fresh read of the directories.
        let dirs = self.db(|s| s.card_directories(&card.id))?;
        let worktrees = self.worktree_map()?;
        let effective: Vec<(DirectoryRow, String)> = dirs
            .into_iter()
            .map(|d| {
                let path = crate::assemble::effective_path(&d, &worktrees);
                (d, path)
            })
            .collect();
        self.check_effective_exist(&effective)?;
        let session_id = new_id();
        let cli_session_id =
            (card.agent == AgentKind::ClaudeCode).then(|| uuid::Uuid::new_v4().to_string());
        let new_session = NewSession {
            id: session_id.clone(),
            card_id: card.id.clone(),
            agent: card.agent,
            cli_session_id: cli_session_id.clone(),
            model_requested: card.model.clone(),
            permission_mode_requested: card.permission_mode,
            created_at: self.now(),
            claude_config_dir: claude_config_dir.clone(),
            directories: effective
                .iter()
                .map(|(d, path)| NewSessionDirectory {
                    role: d.role,
                    position: d.position,
                    requested_path: d.path.clone(),
                    effective_path: path.clone(),
                    worktree_id: d.worktree_id.clone(),
                })
                .collect(),
        };
        let cwd = effective
            .iter()
            .find(|(d, _)| d.role == DirectoryRole::Primary)
            .map(|(_, p)| PathBuf::from(p))
            .unwrap_or_default();
        let additional_dirs = effective
            .iter()
            .filter(|(d, _)| d.role == DirectoryRole::Additional)
            .map(|(_, p)| PathBuf::from(p))
            .collect();
        let capabilities = self.adapter(card.agent).capabilities();
        let attachments = self.attachments_for_launch(&card, capabilities.attachments)?;
        let prompt = capabilities
            .initial_prompt
            // A fresh launch of an imported card gives the agent its issue (`commands.md`
            // section 4.12), then the attached files (section 4.13); a resume never does.
            .then(|| {
                effective_prompt(&crate::attachments::with_block(
                    &crate::github::fresh_launch_prompt(card.issue.as_ref(), &card.draft_prompt),
                    &attachments.paths,
                ))
            })
            .flatten();
        let plan = LaunchPlan {
            adapter: Arc::clone(self.adapter(card.agent)),
            kind: LaunchKind::Fresh,
            probe,
            new_session: Some(new_session),
            session_id,
            cli_session_id,
            cwd,
            additional_dirs,
            model: card.model.clone(),
            permission_mode: card.permission_mode,
            prompt,
            attachments_dir: attachments.dir,
            claude_config_dir: claude_config_dir.map(PathBuf::from),
            instructions,
            size,
            card,
        };
        self.launch(plan, reservation).await
    }

    pub(crate) async fn session_resume_impl(
        self: &Arc<Self>,
        req: SessionResumeRequest,
    ) -> Result<SessionStartResult, CoreError> {
        let size = check_size(req.cols, req.rows)?;
        let card = self.load_card(&req.card_id)?;
        let state = self.live_state(&card);
        if self.is_live(&card.id) || !matches!(state, SessionState::Ended | SessionState::Failed) {
            return Err(err(
                ErrorCode::InvalidState,
                "the card is not ended or failed",
            ));
        }
        let reservation = self.reserve(&card.id)?;
        if !self.flags_for(&card.id, state).0 {
            return Err(err(
                ErrorCode::NotResumable,
                "the session cannot be resumed",
            ));
        }
        let session: SessionRow = self
            .db(|s| match &card.current_session_id {
                Some(id) => s.session_get(id),
                None => Ok(None),
            })?
            .ok_or_else(|| err(ErrorCode::NotResumable, "the card has no session"))?;
        let resume_dirs = self.db(|s| s.session_resume_directories(&session.id))?;
        for dir in &resume_dirs {
            if !Path::new(&dir.path).is_dir() {
                return Err(err(
                    ErrorCode::DirectoryNotFound,
                    "a directory of the session no longer exists",
                ));
            }
        }
        if let Some(dir) = &session.claude_config_dir {
            self.check_profile_dir(dir)?;
        }
        let probe = self.probe_agent(card.agent, None).await;
        if probe.program.is_none() {
            return Err(err(
                ErrorCode::AgentUnavailable,
                "the agent program was not found",
            ));
        }
        // Composed again from the current instructions (`commands.md` section 4.15).
        let instructions = match card.agent {
            AgentKind::ClaudeCode => self.instructions_for_launch(&card).await?,
            AgentKind::Generic => LaunchInstructionsPlan::default(),
        };
        let cwd = resume_dirs
            .iter()
            .find(|d| d.role == DirectoryRole::Primary)
            .map(|d| PathBuf::from(&d.path))
            .unwrap_or_default();
        let additional_dirs = resume_dirs
            .iter()
            .filter(|d| d.role == DirectoryRole::Additional)
            .map(|d| PathBuf::from(&d.path))
            .collect();
        // `--model` only when the card has one; the mode: the card's, else the one observed.
        let permission_mode = card.permission_mode.or(session.permission_mode_observed);
        let attachments_dir = self
            .attachments_for_launch(&card, self.adapter(card.agent).capabilities().attachments)?
            .dir;
        let plan = LaunchPlan {
            adapter: Arc::clone(self.adapter(card.agent)),
            kind: LaunchKind::Resume,
            probe,
            new_session: None,
            session_id: session.id.clone(),
            cli_session_id: session.cli_session_id.clone(),
            cwd,
            additional_dirs,
            model: card.model.clone(),
            permission_mode,
            prompt: req.prompt.as_deref().and_then(effective_prompt),
            attachments_dir,
            claude_config_dir: session.claude_config_dir.clone().map(PathBuf::from),
            instructions,
            size,
            card,
        };
        self.launch(plan, reservation).await
    }

    fn check_directories_exist(&self, dirs: &[DirectoryRow]) -> Result<(), CoreError> {
        for dir in dirs {
            // A worktree directory is checked by its own path once it exists; before that, the
            // repository the user chose must exist.
            if !Path::new(&dir.path).is_dir() {
                return Err(err(
                    ErrorCode::DirectoryNotFound,
                    "a directory of the card does not exist",
                ));
            }
        }
        Ok(())
    }

    fn check_effective_exist(&self, dirs: &[(DirectoryRow, String)]) -> Result<(), CoreError> {
        for (_, path) in dirs {
            if !Path::new(path).is_dir() {
                return Err(err(
                    ErrorCode::DirectoryNotFound,
                    "a directory of the card does not exist",
                ));
            }
        }
        Ok(())
    }

    /// Steps 3 to 6 of `session_start`, and the same without step 3 for a resume.
    async fn launch(
        self: &Arc<Self>,
        plan: LaunchPlan,
        mut reservation: Reservation,
    ) -> Result<SessionStartResult, CoreError> {
        let card_id = plan.card.id.clone();
        let handle = Arc::clone(&reservation.handle);
        let launch_id = handle.launch_id.clone();
        let (Some(rx), Some(done_tx)) = (reservation.rx.take(), reservation.done_tx.take()) else {
            return Err(internal("the launch was already taken over"));
        };
        // Run on a task of its own, so a panic in a step (the adapter's launch code, say)
        // comes back as an error here and the reservation is released below.
        let this = Arc::clone(self);
        let tx = handle.tx.clone();
        let (launch, handle_for_task) = (launch_id.clone(), Arc::clone(&handle));
        let worker = tokio::spawn(async move {
            this.launch_registered(&plan, &launch, tx, rx, done_tx, &handle_for_task)
                .await
        });
        let result = match worker.await {
            Ok(result) => result,
            Err(_) => Err(internal("the launch failed")),
        };
        if result.is_err() {
            // A process that was already spawned must not outlive the failed start.
            if let Some(pty) = handle.pty.get() {
                let pty = Arc::clone(pty);
                let _ =
                    tokio::task::spawn_blocking(move || terminate(&pty, Duration::from_secs(1)))
                        .await;
            }
            self.remove_session(&card_id, &launch_id);
            self.registry.unregister(&card_id, &launch_id);
            let _ = std::fs::remove_dir_all(self.data.runtime_dir(&launch_id));
        }
        reservation.committed = result.is_ok();
        result
    }

    async fn launch_registered(
        self: &Arc<Self>,
        plan: &LaunchPlan,
        launch_id: &str,
        tx: tokio::sync::mpsc::UnboundedSender<SessionMsg>,
        rx: tokio::sync::mpsc::UnboundedReceiver<SessionMsg>,
        done_tx: watch::Sender<bool>,
        handle: &Arc<SessionHandle>,
    ) -> Result<SessionStartResult, CoreError> {
        let card_id = &plan.card.id;
        let capabilities = plan.adapter.capabilities();
        let hooks = capabilities.hooks;

        // The token and the runtime directory exist only for adapters with hooks.
        let registration = if hooks {
            if !self.relay_program.is_file() {
                return Err(err(
                    ErrorCode::SpawnFailed,
                    "the hook relay program is missing",
                ));
            }
            let token = random_hex(32)?;
            self.registry.register(card_id, launch_id, &token);
            let runtime_dir = self.data.create_runtime_dir(launch_id).map_err(|_| {
                err(
                    ErrorCode::SpawnFailed,
                    "the runtime directory could not be created",
                )
            })?;
            Some(RelayRegistration {
                endpoint: self.relay.local_addr(),
                token,
                relay_program: self.relay_program.clone(),
                runtime_dir,
            })
        } else {
            None
        };

        let project_root = self
            .worktrees
            .inspect(&plan.cwd)
            .ok()
            .and_then(|info| info.main_root.or(info.git_root));
        let request = LaunchRequest {
            card_id: card_id.clone(),
            card_title: plan.card.title.clone(),
            session_id: plan.session_id.clone(),
            launch_id: launch_id.to_string(),
            cli_session_id: plan
                .cli_session_id
                .as_deref()
                .and_then(|s| uuid::Uuid::parse_str(s).ok()),
            kind: match plan.kind {
                LaunchKind::Fresh => AdapterLaunchKind::Fresh {
                    prompt: plan.prompt.clone(),
                },
                LaunchKind::Resume => AdapterLaunchKind::Resume {
                    prompt: plan.prompt.clone(),
                },
            },
            cwd: plan.cwd.clone(),
            additional_dirs: plan.additional_dirs.clone(),
            attachments_dir: plan.attachments_dir.clone(),
            model: plan.model.clone(),
            permission_mode: plan.permission_mode,
            generic_command: plan.card.generic_command.clone(),
            size: plan.size,
            base_env: switchyard_platform::env::child_env(&self.parent_env, &self.path_env),
            settings_lookup: SettingsLookup {
                home_dir: self.home_dir.clone(),
                managed_settings_dir: self.managed_settings_dir.clone(),
                project_root,
            },
            claude_config_dir: plan.claude_config_dir.clone(),
            instructions: plan.instructions.text.clone(),
            remote_control_name: (capabilities.remote_control && plan.card.remote_control)
                .then(|| remote_control_name(&plan.card.title, card_id)),
        };

        // (4) build the launch spec.
        let spec = plan
            .adapter
            .build_launch(&request, registration.as_ref(), &plan.probe)
            .map_err(adapter_error)?;

        // (5) spawn.
        let spawn_spec = PtySpawnSpec {
            program: spec.program.clone(),
            args: spec.args.clone(),
            env: spec.env.clone(),
            cwd: spec.cwd.clone(),
            size: plan.size,
        };
        let pty =
            match tokio::task::spawn_blocking(move || switchyard_platform::pty::spawn(spawn_spec))
                .await
            {
                Ok(Ok(pty)) => Arc::new(pty),
                Ok(Err(e)) => {
                    let _ = plan.adapter.cleanup(&spec);
                    return Err(spawn_error(&e));
                }
                Err(_) => {
                    let _ = plan.adapter.cleanup(&spec);
                    return Err(err(
                        ErrorCode::SpawnFailed,
                        "the process could not be started",
                    ));
                }
            };

        // The rows exist from here on; a failure to write them stops the process again.
        let spawned_at = self.now();
        let persisted = self.db(|s| {
            if let Some(new) = &plan.new_session {
                s.session_create(new)?;
            }
            s.launch_insert(&NewLaunch {
                id: launch_id.to_string(),
                session_id: plan.session_id.clone(),
                kind: match plan.kind {
                    LaunchKind::Fresh => LaunchRecordKind::Fresh,
                    LaunchKind::Resume => LaunchRecordKind::Resume,
                },
                spawned_at,
                cli_version: plan.probe.version.clone(),
                instructions: plan.instructions.record.clone(),
            })?;
            Ok(())
        });
        if let Err(e) = persisted {
            let doomed = Arc::clone(&pty);
            let _ = tokio::task::spawn_blocking(move || terminate(&doomed, Duration::from_secs(1)))
                .await;
            let _ = plan.adapter.cleanup(&spec);
            return Err(e);
        }

        let processed = {
            let mut map = lock(&self.processed);
            let counter = map.entry(card_id.clone()).or_default();
            counter.store(0, Ordering::SeqCst);
            Arc::clone(counter)
        };
        lock(&self.meta).remove(card_id);
        // Remote Control is not active at a spawn; the grace period of the notice starts now
        // when the switch is on.
        self.hub.publish(|p| {
            let since = p
                .live(card_id)
                .is_some_and(|l| l.remote_control.requested && capabilities.remote_control)
                .then_some(spawned_at);
            p.reset_remote_control(card_id, spawned_at, since);
        });

        // The process can now be stopped without the task (`session_stop`, `app_quit`).
        let _ = handle.pty.set(Arc::clone(&pty));
        match PtyWriter::spawn(Arc::clone(&pty)) {
            Ok(writer) => {
                let _ = handle.writer.set(writer);
            }
            Err(_) => {
                let doomed = Arc::clone(&pty);
                let _ =
                    tokio::task::spawn_blocking(move || terminate(&doomed, Duration::from_secs(1)))
                        .await;
                let _ = plan.adapter.cleanup(&spec);
                return Err(err(
                    ErrorCode::SpawnFailed,
                    "the input thread could not be started",
                ));
            }
        }
        let session = plan.adapter.open_session(&request, &spec);
        spawn_pty_threads(&pty, &tx, &handle.output);

        let machine = lock(&self.machines).remove(card_id).unwrap_or_else(|| {
            let status = self
                .hub
                .read_card(card_id)
                .map_or_else(|| plan.card.status.clone(), |l| l.status);
            SessionMachine::restore(&status, machine_config(&self.settings_now()))
        });

        let (ready_tx, ready_rx) = oneshot::channel();
        let init = TaskInit {
            inner: Arc::clone(self),
            card_id: card_id.clone(),
            session_id: plan.session_id.clone(),
            launch_id: launch_id.to_string(),
            cli_session_id: plan.cli_session_id.clone(),
            machine,
            adapter: Arc::clone(&plan.adapter),
            session,
            spec,
            pty,
            size: plan.size,
            resume: plan.kind == LaunchKind::Resume,
            initial_prompt: plan.prompt.is_some(),
            hooks_expected: hooks,
            tx,
            handle: Arc::clone(handle),
            done: done_tx,
            processed,
            ready: ready_tx,
            spawned_at,
        };
        let join = tokio::spawn(run(init, rx));
        *lock(&handle.join) = Some(join);
        let status = match tokio::time::timeout(READY_TIMEOUT, ready_rx).await {
            Ok(Ok(status)) => status,
            Ok(Err(_)) => {
                return Err(internal("the session task ended while starting"));
            }
            Err(_) => {
                return Err(internal("the session task did not start in time"));
            }
        };

        // Core notices: an untested CLI version, then the shared working directory rule.
        let mut warnings: Vec<CardNotice> = Vec::new();
        // Also when the version could not be parsed (`adapter.md` section 5.2): `found` is
        // then "unknown". An adapter without a tested range (Generic) never raises it.
        if let Some(range) = &plan.probe.tested_range
            && !plan.probe.version_tested
        {
            warnings.push(CardNotice::CliVersionUntested {
                found: plan
                    .probe
                    .version
                    .clone()
                    .unwrap_or_else(|| "unknown".to_string()),
                tested_range: range.clone(),
            });
        }
        // A stale or unreadable instructions source (`commands.md` section 4.15): replaced by
        // each launch of the card.
        warnings.extend(plan.instructions.notices.iter().cloned());
        let at = self.now();
        let launch_notices = warnings.clone();
        self.hub.publish(|p| {
            p.edit_core_notices(card_id, at, |list| {
                list.retain(|n| {
                    !matches!(
                        n,
                        CardNotice::CliVersionUntested { .. }
                            | CardNotice::InstructionsStale { .. }
                    )
                });
                list.extend(launch_notices);
            });
        });
        self.recompute_shared_directories();
        if let Some(live) = self.hub.read_card(card_id) {
            warnings.extend(
                live.core_notices
                    .into_iter()
                    .filter(|n| matches!(n, CardNotice::SharedWorkingDirectory { .. })),
            );
        }
        Ok(SessionStartResult {
            session_id: plan.session_id.clone(),
            launch_id: launch_id.to_string(),
            status,
            warnings,
        })
    }

    /// `(resumable, restartable)` of a card in `state`, from the database.
    pub(crate) fn flags_for(&self, card_id: &str, state: SessionState) -> (bool, bool) {
        self.db(|s| match s.card_get(card_id)? {
            Some(row) => crate::assemble::resume_flags(s, &row, state),
            None => Ok((false, false)),
        })
        .unwrap_or((false, false))
    }

    // ---- stop, quit ---------------------------------------------------------------------

    /// `session_stop`. The task takes the stop (the machine step, then the platform's stop
    /// sequence). If it does not answer, the process is stopped from here: a stop must work
    /// when the task is stuck.
    pub(crate) async fn stop_impl(
        &self,
        card_id: &str,
        by: StopRequester,
    ) -> Result<(), CoreError> {
        let handle = lock(&self.sessions)
            .get(card_id)
            .cloned()
            .ok_or_else(|| err(ErrorCode::SessionNotLive, "the card has no live process"))?;
        if handle.pty.get().is_none() {
            return Err(err(
                ErrorCode::InvalidState,
                "the process is still starting",
            ));
        }
        if !ask_to_stop(&handle, by, STOP_REPLY_TIMEOUT).await {
            force_terminate(&handle, Duration::from_secs(2)).await;
        }
        Ok(())
    }

    /// Feeds `stopRequested{appQuit}` to every live session and waits for them, 6 s in total
    /// (`commands.md` section 4.1). A task that does not answer gets its process stopped
    /// directly, and a process that outlives its grace is killed before the 6 s are over.
    pub(crate) async fn stop_all(&self, by: StopRequester) {
        let handles: Vec<Arc<SessionHandle>> = lock(&self.sessions).values().cloned().collect();
        let deadline = tokio::time::Instant::now() + QUIT_TIMEOUT;
        let mut set = tokio::task::JoinSet::new();
        for handle in handles {
            set.spawn(stop_and_wait(handle, by, deadline));
        }
        while set.join_next().await.is_some() {}
    }

    pub(crate) fn session_handle(&self, card_id: &str) -> Result<Arc<SessionHandle>, CoreError> {
        lock(&self.sessions)
            .get(card_id)
            .cloned()
            .ok_or_else(|| err(ErrorCode::SessionNotLive, "the card has no live process"))
    }

    // ---- shared working directories -----------------------------------------------------

    /// `events.md` section 3, "Shared working directory rule": two live cards that share an
    /// in-place directory both get the notice; it disappears when the overlap ends.
    pub(crate) fn recompute_shared_directories(&self) {
        let live = self.live_card_ids();
        let mut by_path: HashMap<PathBuf, Vec<(String, String)>> = HashMap::new();
        if let Ok(all) = self.db(|s| s.all_card_directories()) {
            for card_id in &live {
                for dir in all.get(card_id).map(Vec::as_slice).unwrap_or_default() {
                    if dir.mode != DirectoryMode::InPlace {
                        continue;
                    }
                    let key =
                        switchyard_platform::paths::canonical_for_compare(Path::new(&dir.path))
                            .unwrap_or_else(|_| PathBuf::from(&dir.path));
                    let entry = by_path.entry(key).or_default();
                    if !entry.iter().any(|(c, _)| c == card_id) {
                        entry.push((card_id.clone(), dir.path.clone()));
                    }
                }
            }
        }
        let mut wanted: HashMap<String, Vec<CardNotice>> = HashMap::new();
        let mut paths: Vec<_> = by_path.into_iter().collect();
        paths.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, cards) in paths.into_iter().filter(|(_, c)| c.len() >= 2) {
            for (card_id, shown_path) in &cards {
                let mut others: Vec<String> = cards
                    .iter()
                    .filter(|(c, _)| c != card_id)
                    .map(|(c, _)| c.clone())
                    .collect();
                others.sort();
                wanted.entry(card_id.clone()).or_default().push(
                    CardNotice::SharedWorkingDirectory {
                        path: shown_path.clone(),
                        other_card_ids: others,
                    },
                );
            }
        }
        let (_, records) = self.hub.read_all();
        let at = self.now();
        self.hub.publish(|p| {
            for (card_id, live) in &records {
                let has = live
                    .core_notices
                    .iter()
                    .any(|n| matches!(n, CardNotice::SharedWorkingDirectory { .. }));
                let new = wanted.remove(card_id).unwrap_or_default();
                if !has && new.is_empty() {
                    continue;
                }
                p.edit_core_notices(card_id, at, |list| {
                    list.retain(|n| !matches!(n, CardNotice::SharedWorkingDirectory { .. }));
                    list.extend(new);
                });
            }
        });
    }
}

/// Modification time and size of the program file.
fn fingerprint(program: Option<&Path>) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(program?).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn spawn_error(error: &switchyard_platform::PlatformError) -> CoreError {
    use switchyard_platform::PlatformError as P;
    match error {
        P::DirectoryNotFound => err(
            ErrorCode::DirectoryNotFound,
            "the working directory does not exist",
        ),
        P::ProgramNotFound => err(
            ErrorCode::AgentUnavailable,
            "the agent program was not found",
        ),
        _ => err(ErrorCode::SpawnFailed, "the process could not be started"),
    }
}

/// Sends the stop to the task and waits for it to take it, at most `wait`.
async fn ask_to_stop(handle: &SessionHandle, by: StopRequester, wait: Duration) -> bool {
    let (reply, answer) = oneshot::channel();
    if handle.tx.send(SessionMsg::Stop { by, reply }).is_err() {
        return false;
    }
    matches!(tokio::time::timeout(wait, answer).await, Ok(Ok(())))
}

/// Stops the process group from here, whatever the task is doing. SIGTERM, then SIGKILL after
/// `grace`; bounded, and the card's exit is recorded by the task if it ever recovers.
async fn force_terminate(handle: &SessionHandle, grace: Duration) {
    let Some(pty) = handle.pty.get() else {
        return;
    };
    let pty = Arc::clone(pty);
    let stopping = tokio::task::spawn_blocking(move || terminate(&pty, grace));
    let _ = tokio::time::timeout(grace + Duration::from_secs(6), stopping).await;
}

/// One session of `stop_all`: ask, fall back to a direct stop, wait for the task to record
/// the exit, and kill at once what is still running when the time is nearly up.
async fn stop_and_wait(
    handle: Arc<SessionHandle>,
    by: StopRequester,
    deadline: tokio::time::Instant,
) {
    let wait =
        STOP_REPLY_TIMEOUT.min(deadline.saturating_duration_since(tokio::time::Instant::now()));
    if !ask_to_stop(&handle, by, wait).await {
        force_terminate(&handle, Duration::from_secs(1)).await;
    }
    let mut done = handle.done.clone();
    let soft = deadline - Duration::from_millis(500);
    if tokio::time::timeout_at(soft, done.wait_for(|d| *d))
        .await
        .is_err()
    {
        force_terminate(&handle, Duration::ZERO).await;
        let _ = tokio::time::timeout_at(deadline, done.wait_for(|d| *d)).await;
    }
}

/// The reader thread (it waits when the task is a megabyte behind, so output never piles up
/// without bound) and the reaper thread.
fn spawn_pty_threads(
    pty: &Arc<switchyard_platform::pty::PtySession>,
    tx: &tokio::sync::mpsc::UnboundedSender<SessionMsg>,
    budget: &Arc<OutputBudget>,
) {
    if let Some(reader) = pty.take_reader() {
        let tx = tx.clone();
        let budget = Arc::clone(budget);
        let _ = std::thread::Builder::new()
            .name("pty-reader".into())
            .spawn(move || {
                pump_output(
                    reader,
                    &budget,
                    |bytes| tx.send(SessionMsg::Pty(bytes)).is_ok(),
                    || tx.is_closed(),
                );
                let _ = tx.send(SessionMsg::PtyEof);
            });
    }
    let pty = Arc::clone(pty);
    let tx = tx.clone();
    let _ = std::thread::Builder::new()
        .name("pty-reaper".into())
        .spawn(move || {
            let info = pty.wait();
            let _ = tx.send(SessionMsg::ChildExited(info));
        });
}
