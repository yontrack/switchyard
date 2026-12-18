//! `AppCoreConfig` and `AgentPolicy` (`commands.md` section 5).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use crate::clock::ClockSource;
use crate::events::{Dialogs, EventSink, PowerControl, SystemNotifier};
use crate::github::GitHubOps;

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
    /// `commands.md` section 4.12. `None`: the core's own `gh` runner under
    /// [`AgentPolicy::Production`]; under [`AgentPolicy::TestOnly`], every GitHub call fails
    /// with `githubUnavailable`/`ghNotFound`, so a test never runs the real `gh`. Tests pass a
    /// fake.
    pub github: Option<Arc<dyn GitHubOps>>,
    /// `Settings.keepAwake` (issue #11). `None`: the platform's idle-sleep assertion
    /// ([`crate::SystemPower`]) under [`AgentPolicy::Production`]; under
    /// [`AgentPolicy::TestOnly`], nothing, so a test never keeps the computer awake.
    pub power: Option<Arc<dyn PowerControl>>,
    /// `commands.md` section 4.20, test mode only: the shell program of a card's shell under
    /// [`AgentPolicy::TestOnly`] (`None`: `/bin/sh`). Ignored under [`AgentPolicy::Production`].
    pub shell_program: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPolicy {
    /// `claudePath` or `claude` on the PATH; Generic commands resolved on the PATH.
    Production,
    /// Every agent program must canonicalise to `fake_cli`.
    TestOnly { fake_cli: PathBuf },
}
