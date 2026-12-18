//! The shared state of an `AppCore`.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use switchyard_agent::{AgentAdapter, RelayServer, TokenRegistry};
use switchyard_model::{AgentKind, CoreError, DataChange, DataChangeOp, DataEntity, Settings};
use switchyard_platform::paths::DataDir;
use switchyard_state::{EpochMs, MachineConfig, SessionMachine};
use switchyard_store::Store;
use switchyard_worktree::WorktreeOps;
use tokio::task::JoinHandle;

use crate::clock::ClockSource;
use crate::config::AgentPolicy;
use crate::events::{Dialogs, SystemNotifier};
use crate::hub::Hub;
use crate::session::Sessions;

/// A worktree confirmation token (`commands.md` section 4.9): single use, in memory, bound to
/// the worktree and the step, valid for 5 minutes. A `worktrees_remove` token (issue #17) is
/// bound to its scope instead (`scope` set, `worktree_id` empty).
pub(crate) struct ConfirmToken {
    pub worktree_id: String,
    pub scope: Option<String>,
    /// A second-step `worktrees_remove` token: the dirty worktrees its prompt listed, the only
    /// ones it may force.
    pub dirty_ids: Vec<String>,
    pub dirty_step: bool,
    pub expires_at: EpochMs,
}

/// The most recent system notification shown while the window was unfocused
/// (`sy:focus-card` heuristic, `events.md` section 3).
#[derive(Default)]
pub(crate) struct FocusState {
    pub last: Option<(String, EpochMs)>,
}

pub(crate) struct Inner {
    pub data: DataDir,
    pub relay_program: PathBuf,
    pub parent_env: Vec<(OsString, OsString)>,
    /// The PATH children get: the override, or the login shell's, captured once at open.
    pub path_env: OsString,
    pub home_dir: PathBuf,
    pub managed_settings_dir: Option<PathBuf>,
    pub policy: AgentPolicy,
    pub clock: ClockSource,
    pub store: Mutex<Store>,
    pub hub: Hub,
    pub notifier: Arc<dyn SystemNotifier>,
    pub dialogs: Arc<dyn Dialogs>,
    /// The `gh` calls of `commands.md` section 4.12.
    pub github: Arc<dyn crate::github::GitHubOps>,
    /// `owner/name` of each repository folder `gh` resolved, by path (`commands.md` section
    /// 4.12): refreshed by `github_repositories_list`, filled on a miss by the other calls.
    pub github_repos: Mutex<HashMap<PathBuf, String>>,
    pub claude: Arc<dyn AgentAdapter>,
    pub generic: Arc<dyn AgentAdapter>,
    pub worktrees: Arc<dyn WorktreeOps>,
    /// The git cache of instruction sources (`commands.md` section 4.15); `Err` holds the
    /// message every fetch records when `git` was not found.
    pub instruction_cache: Result<switchyard_instructions::cache::GitCache, String>,
    pub registry: Arc<TokenRegistry>,
    pub relay: RelayServer,
    pub sessions: Arc<Sessions>,
    /// The cards' shells (`commands.md` section 4.20); not sessions.
    pub shells: crate::shell::Shells,
    /// `AppCoreConfig.shell_program`.
    pub shell_program: Option<PathBuf>,
    /// The machine of every card that has no live session task (a task owns its own).
    pub machines: Mutex<HashMap<String, SessionMachine>>,
    pub settings: Mutex<Settings>,
    pub timers: Arc<crate::timers::Timers>,
    /// attachment ID to card ID.
    pub attachments: Mutex<HashMap<String, String>>,
    /// Serialises changes to a card's attachment folder (`commands.md` section 4.13).
    pub attachment_lock: Mutex<()>,
    pub confirm_tokens: Mutex<HashMap<String, ConfirmToken>>,
    /// Bodies delivered and handled for the card's current launch.
    pub processed: Mutex<HashMap<String, Arc<AtomicU64>>>,
    /// The last metadata of each card's current session, for `session_metadata` (card ID to
    /// session ID and state).
    pub meta: Mutex<HashMap<String, (String, crate::session::meta::MetaState)>>,
    pub focus: Mutex<FocusState>,
    pub window_focused: AtomicBool,
    pub repo_cache: Mutex<HashMap<String, (Instant, Option<String>)>>,
    /// Worktree operations in progress, by `dir:<directory id>` or `wt:<worktree id>`: the
    /// second caller of a conflicting operation is refused cleanly (see [`Inner::busy_guard`]).
    pub busy: Mutex<HashSet<String>>,
    /// `--version` probes by agent and configured program, valid while the program file is
    /// unchanged (see `probe_agent`).
    pub probe_cache: Mutex<HashMap<ProbeKey, CachedProbe>>,
    /// Space notes being started (`commands.md` section 4.19), by note ID. In memory only: a
    /// quit or crash forgets it and the note stays.
    pub starting_notes: Mutex<HashSet<String>>,
    /// The one-shot title runs in flight, killed when the app quits (`app_quit`).
    pub title_runs: Arc<switchyard_platform::process::RunningGroups>,
    /// Test seam: replaces the title run's 30 s timeout (`AppCore::set_title_timeout_for_test`).
    pub title_timeout_override: Mutex<Option<std::time::Duration>>,
    #[cfg(feature = "test-clock")]
    pub faults: Mutex<HashMap<String, crate::core::TestFault>>,
    pub emitter: Mutex<Option<JoinHandle<()>>>,
    pub shutting_down: AtomicBool,
}

/// What a probe depends on besides the program file: the agent and the program the settings
/// or the card point at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ProbeKey {
    pub kind: AgentKind,
    pub configured: Option<PathBuf>,
}

/// A successful probe and the file it was made on.
pub(crate) struct CachedProbe {
    pub probe: switchyard_agent::AgentProbe,
    pub fingerprint: Option<(std::time::SystemTime, u64)>,
}

/// Holds an entry of [`Inner::busy`] until dropped.
pub(crate) struct BusyGuard<'a> {
    inner: &'a Inner,
    key: String,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        lock(&self.inner.busy).remove(&self.key);
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub(crate) fn machine_config(settings: &Settings) -> MachineConfig {
    MachineConfig {
        silence_ms: u64::from(settings.stuck_silence_minutes) * 60_000,
        tool_timeout_ms: u64::from(settings.tool_timeout_minutes) * 60_000,
        failure_threshold: settings.tool_failure_threshold,
        startup_notice_ms: u64::from(settings.startup_notice_seconds) * 1_000,
        degraded_after_ms: u64::from(settings.degraded_after_seconds) * 1_000,
    }
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// `bytes` random bytes as lowercase hex.
pub(crate) fn random_hex(bytes: usize) -> Result<String, CoreError> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf)
        .map_err(|_| crate::error::internal("the system random number generator is unavailable"))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) fn change(entity: DataEntity, ids: &[&str], op: DataChangeOp) -> DataChange {
    DataChange {
        entity,
        ids: ids.iter().map(|s| (*s).to_string()).collect(),
        op,
    }
}

impl Inner {
    pub fn now(&self) -> EpochMs {
        self.clock.now_ms()
    }

    /// Runs `f` on the store under its mutex. Never held across an `.await`.
    pub fn db<T>(
        &self,
        f: impl FnOnce(&mut Store) -> switchyard_store::Result<T>,
    ) -> Result<T, CoreError> {
        let mut store = lock(&self.store);
        f(&mut store).map_err(CoreError::from)
    }

    pub fn adapter(&self, kind: AgentKind) -> &Arc<dyn AgentAdapter> {
        match kind {
            AgentKind::ClaudeCode => &self.claude,
            AgentKind::Generic => &self.generic,
        }
    }

    pub fn settings_now(&self) -> Settings {
        lock(&self.settings).clone()
    }

    /// Marks `key` busy, or `None` if it already is.
    pub fn busy_guard(&self, key: String) -> Option<BusyGuard<'_>> {
        lock(&self.busy)
            .insert(key.clone())
            .then_some(BusyGuard { inner: self, key })
    }

    pub fn is_busy(&self, key: &str) -> bool {
        lock(&self.busy).contains(key)
    }

    /// Removes the card's session entry if it is still the one of `launch_id`.
    pub fn remove_session(&self, card_id: &str, launch_id: &str) {
        let mut sessions = lock(&self.sessions);
        if sessions
            .get(card_id)
            .is_some_and(|h| h.launch_id == launch_id)
        {
            sessions.remove(card_id);
        }
    }

    pub fn is_live(&self, card_id: &str) -> bool {
        lock(&self.sessions).contains_key(card_id)
    }

    pub fn live_card_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = lock(&self.sessions).keys().cloned().collect();
        ids.sort();
        ids
    }

    pub fn data_changed(&self, changes: Vec<DataChange>) {
        self.hub.data_changed(changes);
    }
}
