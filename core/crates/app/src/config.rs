//! `AppCoreConfig` and `AgentPolicy` (`commands.md` section 5).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use crate::clock::ClockSource;
use crate::events::{Dialogs, EventSink, SystemNotifier};

pub struct AppCoreConfig {
    /// Always explicit.
    pub data_dir: PathBuf,
    /// Absolute path of `switchyard-relay`.
    pub relay_program: PathBuf,
    /// What the child environment allowlist filters.
    pub parent_env: Vec<(OsString, OsString)>,
    /// `Some`: used instead of the login-shell PATH.
    pub path_override: Option<OsString>,
    pub home_dir: PathBuf,
    pub managed_settings_dir: Option<PathBuf>,
    pub agent_policy: AgentPolicy,
    pub clock: ClockSource,
    pub events: Arc<dyn EventSink>,
    pub notifier: Arc<dyn SystemNotifier>,
    pub dialogs: Arc<dyn Dialogs>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPolicy {
    /// `claudePath` or `claude` on the PATH; Generic commands resolved on the PATH.
    Production,
    /// Every agent program must canonicalise to `fake_cli`.
    TestOnly { fake_cli: PathBuf },
}
