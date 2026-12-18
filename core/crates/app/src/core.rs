//! `AppCore` (`commands.md` section 5): opening, restoring, quitting and the test seams.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
#[cfg(feature = "test-clock")]
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use switchyard_agent::{
    AgentAdapter, ClaudeCodeAdapter, Delivery, DeliverySink, GenericAdapter, RelayServer,
    TokenRegistry,
};
use switchyard_model::{
    CardStatusEvent, CauseSource, CoreError, ErrorCode, ExitOutcome, FocusCardEvent, FocusReason,
    QuitRequestedEvent, SessionExitedEvent, StatusCause,
};
use switchyard_platform::paths::{DataDir, ensure_private_file};
use switchyard_state::{EpochMs, MachineEvent, MachineEventType, MachineInput, SessionMachine};
use switchyard_store::{NewSessionEvent, Store};
use switchyard_worktree::{GitWorktreeOps, WorktreeOps};

#[cfg(feature = "test-clock")]
use crate::clock::ClockSource;
use crate::config::AppCoreConfig;
use crate::error::{err, internal};
use crate::events::CoreEvent;
use crate::hub::{Hub, Live};
use crate::inner::{FocusState, Inner, lock, machine_config};
use crate::session::{SessionMsg, Sessions};
use crate::timers::Timers;

#[cfg(feature = "test-clock")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeliveryCounts {
    /// Bodies accepted for the card's current launch whose handling has finished, including
    /// bodies the adapter dropped and inputs the machine ignored. Reset when a launch spawns.
    pub processed: u64,
    /// Requests to this card's routes answered 401 since `open`. Never reset.
    pub rejected: u64,
}

/// The collaborators `AppCore::open` takes from the environment: the adapters and the git
/// layer. `AppCore::open` uses the real ones; tests and integration pass others.
///
/// `worktrees: None` builds `GitWorktreeOps` from the config's `parent_env` and the PATH
/// resolved at open (errata 25).
pub struct AppDeps {
    pub claude: Arc<dyn AgentAdapter>,
    pub generic: Arc<dyn AgentAdapter>,
    pub worktrees: Option<Arc<dyn WorktreeOps>>,
}

impl Default for AppDeps {
    fn default() -> Self {
        AppDeps {
            claude: Arc::new(ClaudeCodeAdapter::new()),
            generic: Arc::new(GenericAdapter::new()),
            worktrees: None,
        }
    }
}

pub struct AppCore {
    pub(crate) inner: Arc<Inner>,
    #[cfg(feature = "test-clock")]
    driver: Option<Arc<dyn crate::clock::ClockDriver>>,
    /// Held for the life of the core, not of `inner` (which session tasks can outlive): the
    /// lock is released when the `AppCore` is dropped, so a relaunch can take it at once.
    _instance_lock: switchyard_platform::lock::InstanceLock,
}

/// A failure injected into a live session task, to test that the core contains it
/// (`AppCore::inject_fault_for_test`).
#[cfg(feature = "test-clock")]
pub enum TestFault {
    /// The next launch of the card panics before the machine learns about the process.
    PanicBeforeReady,
    /// The first message the card's task handles panics.
    PanicInHandler,
    /// The terminal emulator of the card's next launch panics once.
    PanicInScreen,
    /// The first message the card's task handles blocks the task until the sender of this
    /// receiver sends or is dropped (a stuck task).
    Stall(std::sync::mpsc::Receiver<()>),
}

#[cfg(feature = "test-clock")]
struct Driver(Weak<Inner>);

#[cfg(feature = "test-clock")]
impl crate::clock::ClockDriver for Driver {
    fn poll_all(&self) -> crate::clock::BoxFuture<'_, ()> {
        Box::pin(async move {
            let Some(inner) = self.0.upgrade() else {
                return;
            };
            for card_id in inner.live_card_ids() {
                let handle = lock(&inner.sessions).get(&card_id).cloned();
                if let Some(handle) = handle {
                    let (ack, done) = tokio::sync::oneshot::channel();
                    if handle.tx.send(SessionMsg::Poll { ack }).is_ok() {
                        let _ = tokio::time::timeout(crate::session::REPLY_TIMEOUT, done).await;
                    }
                }
            }
        })
    }

    fn fire_due(&self) -> crate::clock::BoxFuture<'_, usize> {
        Box::pin(async move {
            let Some(inner) = self.0.upgrade() else {
                return 0;
            };
            let mut fired = 0;
            for due in inner.timers.take_due() {
                let (ack, done) = tokio::sync::oneshot::channel();
                let sent = due.tx.send(SessionMsg::Timer {
                    timer: due.timer,
                    generation: due.generation,
                    ack: Some(ack),
                });
                if sent.is_ok() {
                    let _ = tokio::time::timeout(crate::session::REPLY_TIMEOUT, done).await;
                    fired += 1;
                }
            }
            fired
        })
    }
}

impl AppCore {
    /// Opens or migrates the database in `data_dir`, starts the hook server, restores every
    /// card and feeds `processLost` to each live one (T29).
    pub async fn open(config: AppCoreConfig) -> Result<AppCore, CoreError> {
        Self::open_with(config, AppDeps::default()).await
    }

    /// [`AppCore::open`] with the adapters and the git layer given.
    pub async fn open_with(config: AppCoreConfig, deps: AppDeps) -> Result<AppCore, CoreError> {
        let AppCoreConfig {
            data_dir,
            relay_program,
            parent_env,
            path_override,
            home_dir,
            managed_settings_dir,
            agent_policy,
            clock,
            events,
            notifier,
            dialogs,
            github,
            power,
            shell_program,
        } = config;

        // The data directory, the database file (0600 before the store opens it, errata 19)
        // and the leftovers of a crash.
        let data = DataDir::resolve(Some(data_dir))
            .map_err(|_| err(ErrorCode::Storage, "the data directory is not usable"))?;
        data.create_all().map_err(|_| {
            err(
                ErrorCode::Storage,
                "the data directory could not be created",
            )
        })?;
        // One instance per data directory, before anything is read or deleted: a second one
        // would feed `processLost` to this one's live cards and remove their runtime
        // directories.
        let instance_lock =
            switchyard_platform::lock::lock_instance(data.root()).map_err(|e| match e {
                switchyard_platform::PlatformError::AlreadyRunning => err(
                    ErrorCode::Storage,
                    "another Switchyard instance is already using this data directory",
                ),
                _ => err(ErrorCode::Storage, "the data directory could not be locked"),
            })?;
        let db_file = data.db_file();
        ensure_private_file(&db_file)
            .map_err(|_| err(ErrorCode::Storage, "the database file could not be created"))?;
        let store = {
            let path = db_file.clone();
            // A pending migration backs the database up first, made private through the
            // platform module; a failed backup is `storage` with no migration run
            // (`schema.md` section 1).
            tokio::task::spawn_blocking(move || {
                Store::open_with(&path, &|file| {
                    ensure_private_file(file).map_err(|e| match e {
                        switchyard_platform::PlatformError::Io(io) => io,
                        other => std::io::Error::other(other.to_string()),
                    })
                })
            })
            .await
            .map_err(|_| internal("opening the database failed"))??
        };
        let _ = data.remove_stale_runtime_dirs();
        // Attachment folders of deleted cards, and files no row names (section 4.13).
        crate::attachments::clean_up(&data, &store.attachments_all_names().unwrap_or_default());
        let settings = store.settings_get()?;

        // The PATH children get: the override, or the login shell's, captured once.
        let path_env = match path_override {
            Some(path) => path,
            None => {
                let home = home_dir.clone();
                tokio::task::spawn_blocking(move || switchyard_platform::env::login_path(&home))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default()
            }
        };

        // The git layer. Without `git` on the PATH the core still opens; each worktree command
        // then fails with `gitFailed`.
        let worktrees: Arc<dyn WorktreeOps> = match deps.worktrees {
            Some(ops) => ops,
            None => match GitWorktreeOps::new(&parent_env, &path_env) {
                Ok(ops) => Arc::new(ops),
                Err(_) => Arc::new(GitWorktreeOps::with_program(
                    PathBuf::from("git"),
                    switchyard_platform::env::child_env(&parent_env, &path_env),
                )),
            },
        };

        // The git cache of instruction sources: its own `git` and environment, kept apart from
        // the worktree layer, which never talks to a remote.
        let instruction_cache = switchyard_instructions::cache::GitCache::new(
            &parent_env,
            &path_env,
            data.instruction_sources_dir(),
        );

        // GitHub through `gh` (`commands.md` section 4.12). A test core never runs the real one.
        let github: Arc<dyn crate::github::GitHubOps> = match github {
            Some(ops) => ops,
            None => match &agent_policy {
                crate::config::AgentPolicy::Production => {
                    Arc::new(crate::github::GhRunner::new(&parent_env, &path_env))
                }
                crate::config::AgentPolicy::TestOnly { .. } => Arc::new(crate::github::NoGitHub),
            },
        };

        // The emitter task: pops events in `seq` order and calls the sink outside the hub lock.
        let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel::<CoreEvent>();
        let emitter = tokio::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                events.emit(event);
            }
        });
        // `Settings.keepAwake` (issue #11). A test core never holds a real assertion.
        let power: Arc<dyn crate::events::PowerControl> = match power {
            Some(control) => control,
            None => match &agent_policy {
                crate::config::AgentPolicy::Production => {
                    Arc::new(crate::awake::SystemPower::default())
                }
                crate::config::AgentPolicy::TestOnly { .. } => Arc::new(crate::awake::NoPower),
            },
        };
        let hub = Hub::new(event_tx, power, settings.keep_awake);

        // The hook server: one per `AppCore`. Deliveries go to the card's session task.
        let sessions: Arc<Sessions> = Arc::new(Mutex::new(HashMap::new()));
        let registry = Arc::new(TokenRegistry::new());
        let sink_sessions = Arc::clone(&sessions);
        let sink: DeliverySink = Arc::new(move |delivery: Delivery| {
            let handle = lock(&sink_sessions).get(&delivery.card_id).cloned();
            if let Some(handle) = handle
                && handle.launch_id == delivery.launch_id
            {
                let _ = handle.tx.send(SessionMsg::Delivery(delivery));
            }
        });
        let clock_for_relay = clock.clone();
        let relay = RelayServer::start(
            Arc::clone(&registry),
            sink,
            Arc::new(move || clock_for_relay.now_ms()),
        )
        .map_err(|_| internal("the hook server could not start"))?;

        let timers = Timers::new(clock.clone());
        let inner = Arc::new(Inner {
            data,
            relay_program,
            parent_env,
            path_env,
            home_dir,
            managed_settings_dir,
            policy: agent_policy,
            clock,
            store: Mutex::new(store),
            hub,
            notifier,
            dialogs,
            github,
            github_repos: Mutex::new(HashMap::new()),
            claude: deps.claude,
            generic: deps.generic,
            worktrees,
            instruction_cache,
            registry,
            relay,
            sessions,
            shells: crate::shell::Shells::default(),
            shell_program,
            machines: Mutex::new(HashMap::new()),
            settings: Mutex::new(settings),
            timers,
            attachments: Mutex::new(HashMap::new()),
            attachment_lock: Mutex::new(()),
            confirm_tokens: Mutex::new(HashMap::new()),
            processed: Mutex::new(HashMap::new()),
            meta: Mutex::new(HashMap::new()),
            focus: Mutex::new(FocusState::default()),
            window_focused: AtomicBool::new(true),
            repo_cache: Mutex::new(HashMap::new()),
            busy: Mutex::new(HashSet::new()),
            probe_cache: Mutex::new(HashMap::new()),
            starting_notes: Mutex::new(HashSet::new()),
            title_runs: Arc::default(),
            title_timeout_override: Mutex::new(None),
            #[cfg(feature = "test-clock")]
            faults: Mutex::new(HashMap::new()),
            emitter: Mutex::new(Some(emitter)),
            shutting_down: AtomicBool::new(false),
        });
        inner.restore_cards()?;
        // Cache repositories no board or global level uses any more (`commands.md` 4.15).
        {
            let for_gc = Arc::clone(&inner);
            // In the background: a failure only logs and never delays the core.
            drop(tokio::task::spawn_blocking(move || {
                for_gc.gc_instruction_cache()
            }));
        }

        #[cfg(feature = "test-clock")]
        let driver: Option<Arc<dyn crate::clock::ClockDriver>> =
            if let ClockSource::Test(test_clock) = &inner.clock {
                let driver: Arc<dyn crate::clock::ClockDriver> =
                    Arc::new(Driver(Arc::downgrade(&inner)));
                test_clock.attach(Arc::clone(&driver));
                Some(driver)
            } else {
                None
            };
        Ok(AppCore {
            inner,
            #[cfg(feature = "test-clock")]
            driver,
            _instance_lock: instance_lock,
        })
    }

    /// How many sessions are live now (a synchronous read).
    pub fn live_session_count(&self) -> usize {
        self.inner.live_card_ids().len()
    }

    /// What a quit would interrupt, for the quit gate (a synchronous read): the live sessions
    /// plus the busy shells (`commands.md` section 4.20) of cards with no live session.
    pub fn quit_blocker_count(&self) -> usize {
        let live = self.inner.live_card_ids();
        let busy = self.inner.busy_shell_card_ids();
        live.len() + busy.iter().filter(|id| !live.contains(id)).count()
    }

    /// The window close or Cmd-Q path (`commands.md` section 4.1): `true` with no live session
    /// and no busy shell (the idle shells are closed, then the wrapper exits); otherwise
    /// `sy:quit-requested` is emitted and `false` returned.
    pub async fn request_quit(&self) -> bool {
        let ids = self.inner.live_card_ids();
        let busy = self.inner.busy_shell_card_ids();
        if ids.is_empty() && busy.is_empty() {
            self.inner.close_all_shells().await;
            return true;
        }
        let count = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        self.inner.hub.publish(|p| {
            p.emit(|seq| {
                CoreEvent::QuitRequested(QuitRequestedEvent {
                    seq,
                    live_session_count: count,
                    card_ids: ids,
                    busy_shell_card_ids: busy,
                })
            });
        });
        false
    }

    /// Window focus changes, for `sy:focus-card` (`events.md` section 3): when the window gains
    /// focus within 60 s of a system notification shown while it was unfocused, the card of
    /// the most recent one is focused, once.
    pub fn window_focus_changed(&self, focused: bool) {
        self.inner.window_focused.store(focused, Ordering::SeqCst);
        if !focused {
            return;
        }
        let last = lock(&self.inner.focus).last.take();
        let now = self.inner.now();
        if let Some((card_id, shown_at)) = last
            && now - shown_at < 60_000
        {
            self.inner.hub.publish(|p| {
                p.emit(|seq| {
                    CoreEvent::FocusCard(FocusCardEvent {
                        seq,
                        card_id,
                        reason: FocusReason::NotificationActivated,
                        at: now,
                    })
                });
            });
        }
    }

    /// Stops processing, persists nothing more, terminates every child and waits for them.
    /// Simulates a crash for the T29 relaunch test.
    #[cfg(feature = "test-clock")]
    pub async fn crash_for_test(self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
        self.inner.timers.cancel_all();
        let handles: Vec<_> = lock(&self.inner.sessions).values().cloned().collect();
        for handle in handles {
            let (ack, done) = tokio::sync::oneshot::channel();
            if handle.tx.send(SessionMsg::Abort { ack }).is_ok() {
                let _ = tokio::time::timeout(crate::session::REPLY_TIMEOUT * 2, done).await;
            }
            // A task that did not answer (stuck, or gone) still must not leave a process.
            if let Some(pty) = handle.pty.get() {
                let pty = Arc::clone(pty);
                let _ = tokio::task::spawn_blocking(move || {
                    switchyard_platform::process::terminate(&pty, std::time::Duration::ZERO)
                })
                .await;
            }
        }
        lock(&self.inner.sessions).clear();
        self.inner.close_all_shells().await;
        if let Some(emitter) = lock(&self.inner.emitter).take() {
            emitter.abort();
        }
    }

    /// Replaces the 30 s timeout of the one-shot title run (`commands.md` section 4.19), so a
    /// test can exercise the timeout without waiting (additive test seam).
    #[cfg(feature = "test-clock")]
    pub fn set_title_timeout_for_test(&self, timeout: std::time::Duration) {
        *lock(&self.inner.title_timeout_override) = Some(timeout);
    }

    /// Arms a failure for the card's session task (additive test seam; see [`TestFault`]).
    #[cfg(feature = "test-clock")]
    pub fn inject_fault_for_test(&self, card_id: &str, fault: TestFault) {
        lock(&self.inner.faults).insert(card_id.to_string(), fault);
    }

    /// Relay deliveries for this card, for the end-to-end harness (`fake-cli.md` section 7).
    #[cfg(feature = "test-clock")]
    pub fn delivery_counts_for_test(&self, card_id: &str) -> DeliveryCounts {
        let processed = lock(&self.inner.processed)
            .get(card_id)
            .map_or(0, |c| c.load(Ordering::SeqCst));
        DeliveryCounts {
            processed,
            rejected: self.inner.relay.counts_for(card_id).rejected,
        }
    }
}

impl Drop for AppCore {
    fn drop(&mut self) {
        #[cfg(feature = "test-clock")]
        if let (ClockSource::Test(clock), Some(driver)) = (&self.inner.clock, &self.driver) {
            clock.detach(driver);
        }
        let inner = &self.inner;
        inner.shutting_down.store(true, Ordering::SeqCst);
        inner.timers.cancel_all();
        if let Some(emitter) = lock(&inner.emitter).take() {
            emitter.abort();
        }
        // Children must not outlive the core: ask every session task to terminate its process.
        let handles: Vec<_> = lock(&inner.sessions).values().cloned().collect();
        for handle in handles {
            let (ack, _done) = tokio::sync::oneshot::channel();
            let _ = handle.tx.send(SessionMsg::Abort { ack });
        }
    }
}

/// A card whose process did not survive the app: what its `processLost` step produced.
struct Lost {
    card_id: String,
    session_id: Option<String>,
    launch_id: Option<String>,
    out: switchyard_state::StepOutput,
    at: EpochMs,
}

impl Inner {
    /// Restores every card's machine from its persisted status; a card that was live gets
    /// `processLost` (T29): the process did not survive the app.
    fn restore_cards(&self) -> Result<(), CoreError> {
        let config = machine_config(&self.settings_now());
        let rows = self.db(|s| {
            s.cards_list(switchyard_store::CardQuery {
                board_id: None,
                include_archived: true,
            })
        })?;
        let mut lost: Vec<Lost> = Vec::new();
        for row in rows {
            let mut machine = SessionMachine::restore(&row.status, config);
            if row.status.state.is_live() {
                let one = self.process_lost(&row, &mut machine)?;
                self.hub.insert(
                    &row.id,
                    Live::new(one.out.status.clone(), row.remote_control),
                );
                lost.push(one);
            } else {
                self.hub
                    .insert(&row.id, Live::new(row.status.clone(), row.remote_control));
            }
            lock(&self.machines).insert(row.id.clone(), machine);
        }
        for one in lost {
            self.publish_lost(one);
        }
        Ok(())
    }

    /// Feeds `processLost` to a card whose process is gone, and persists the result.
    fn process_lost(
        &self,
        row: &switchyard_store::CardRow,
        machine: &mut SessionMachine,
    ) -> Result<Lost, CoreError> {
        let at = self.now();
        let out = machine.step(MachineInput {
            at,
            event: MachineEvent::ProcessLost,
        });
        let launch_id = self.db(|s| match &row.current_session_id {
            Some(id) => Ok(s.launches(id)?.last().map(|l| l.record.id.clone())),
            None => Ok(None),
        })?;
        self.db(|s| {
            s.in_transaction(|s| {
                if let (Some(session_id), Some(launch_id)) = (&row.current_session_id, &launch_id) {
                    s.session_event_insert(&NewSessionEvent {
                        session_id,
                        launch_id,
                        at,
                        source: CauseSource::Process,
                        event: &MachineEvent::ProcessLost,
                        disposition: out.disposition,
                        state_before: out.previous,
                        state_after: out.status.state,
                        row_id: out.row,
                    })?;
                    if let Some(exit) = &out.status.exit {
                        s.launch_finish(launch_id, exit, ExitOutcome::of_state(out.status.state))?;
                    }
                    s.session_set_ended(session_id, at)?;
                }
                s.card_write_status(&row.id, &out.status)
            })
        })?;
        Ok(Lost {
            card_id: row.id.clone(),
            session_id: row.current_session_id.clone(),
            launch_id,
            out,
            at,
        })
    }

    /// The events of a lost card: the status change and the exit, as for any other exit.
    fn publish_lost(&self, lost: Lost) {
        let Lost {
            card_id,
            session_id,
            launch_id,
            out,
            at,
        } = lost;
        let (session_id, launch_id) = (
            session_id.unwrap_or_default(),
            launch_id.unwrap_or_default(),
        );
        let flags = self.flags_for(&card_id, out.status.state);
        self.hub.publish(|p| {
            if let Some(live) = p.live(&card_id) {
                live.status = out.status.clone();
            }
            let seq = p.emit(|seq| {
                CoreEvent::CardStatus(CardStatusEvent {
                    seq,
                    card_id: card_id.clone(),
                    session_id: session_id.clone(),
                    launch_id: launch_id.clone(),
                    previous_state: out.previous,
                    status: out.status.clone(),
                    cause: StatusCause {
                        event: MachineEventType::ProcessLost,
                        source: CauseSource::Process,
                    },
                    at,
                })
            });
            p.touch(&card_id, seq);
            p.reset_remote_control(&card_id, at, None);
            if let Some(exit) = out.status.exit.clone() {
                p.emit(|seq| {
                    CoreEvent::SessionExited(SessionExitedEvent {
                        seq,
                        card_id: card_id.clone(),
                        session_id: session_id.clone(),
                        launch_id: launch_id.clone(),
                        outcome: ExitOutcome::of_state(out.status.state),
                        exit,
                        resumable: flags.0,
                        restartable: flags.1,
                    })
                });
            }
        });
    }

    /// The last resort of a failed session task: the card's process is gone and its machine
    /// with it, so the card gets `processLost` from its last known status, if it was live.
    pub(crate) fn lose_card(&self, card_id: &str) {
        let Ok(Some(row)) = self.db(|s| s.card_get(card_id)) else {
            return;
        };
        let status = self
            .hub
            .read_card(card_id)
            .map_or_else(|| row.status.clone(), |live| live.status);
        if !status.state.is_live() {
            return;
        }
        let mut machine = SessionMachine::restore(&status, machine_config(&self.settings_now()));
        if let Ok(lost) = self.process_lost(&row, &mut machine) {
            lock(&self.machines).insert(card_id.to_string(), machine);
            self.publish_lost(lost);
        }
    }
}
