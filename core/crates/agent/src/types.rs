//! The agent crate's own data types (`adapter.md` section 2). Never on the wire.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;

use serde::Serialize;
use switchyard_model::{ModelInfo, PermissionMode, TokenCounts};
use switchyard_state::MachineEvent;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ProbeContext {
    pub path_env: OsString,
    /// The allowlisted base environment (`platform::env::child_env`, the same as
    /// `LaunchRequest::base_env`). The `--version` probe runs with it (errata 27); `PATH`
    /// alone may not start a child on every platform. `path_env` is added if it lacks `PATH`.
    pub base_env: Vec<(OsString, OsString)>,
    pub override_program: Option<PathBuf>,
    pub allow_path_lookup: bool,
    pub allowed_program: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProbe {
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    pub version_tested: bool,
    pub tested_range: Option<String>,
}

/// Defined once, in `switchyard-platform` (contracts README section 10, erratum 3).
pub use switchyard_platform::pty::PtySize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchKind {
    Fresh { prompt: Option<String> },
    Resume { prompt: Option<String> },
}

#[derive(Debug, Clone)]
pub struct LaunchRequest {
    pub card_id: String,
    pub card_title: String,
    pub session_id: String,
    pub launch_id: String,
    pub cli_session_id: Option<Uuid>,
    pub kind: LaunchKind,
    pub cwd: PathBuf,
    pub additional_dirs: Vec<PathBuf>,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub generic_command: Option<Vec<String>>,
    pub size: PtySize,
    pub base_env: Vec<(OsString, OsString)>,
    pub settings_lookup: SettingsLookup,
}

#[derive(Debug, Clone)]
pub struct SettingsLookup {
    pub home_dir: PathBuf,
    pub managed_settings_dir: Option<PathBuf>,
    pub project_root: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct RelayRegistration {
    pub endpoint: SocketAddr,
    pub token: String,
    pub relay_program: PathBuf,
    pub runtime_dir: PathBuf,
}

/// `args` and `env` are never logged.
#[derive(Clone)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub cwd: PathBuf,
    pub files_written: Vec<PathBuf>,
}

// Debug is written by hand so argv and environment values can never reach a log.
impl std::fmt::Debug for LaunchSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchSpec")
            .field("program", &self.program)
            .field("args", &self.args.len())
            .field("env", &self.env.len())
            .field("cwd", &self.cwd)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataSource {
    StatusLine,
    TranscriptCostState,
    TranscriptUsage,
    Hook,
}

impl MetadataSource {
    /// Model precedence (contracts README, erratum 17). The model of the status line and of
    /// `SessionStart` (source `Hook`) always replaces the card's model. The model of a
    /// transcript `assistant` record (source `TranscriptUsage`) is a fallback: the core
    /// applies it only when the card has no model yet.
    pub fn model_is_authoritative(self) -> bool {
        matches!(self, MetadataSource::StatusLine | MetadataSource::Hook)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetadataUpdate {
    pub source: MetadataSource,
    pub model: Option<ModelInfo>,
    pub cost_usd: Option<f64>,
    pub cost_final: bool,
    pub cost_incomplete: Option<bool>,
    pub tokens: Option<TokenCounts>,
    pub total_duration_ms: Option<u64>,
    pub api_duration_ms: Option<u64>,
    pub context_window_size: Option<u64>,
    pub context_used_percentage: Option<f64>,
    pub rate_limit_five_hour_pct: Option<f64>,
    pub rate_limit_seven_day_pct: Option<f64>,
    pub cli_version: Option<String>,
    pub observed_permission_mode: Option<PermissionMode>,
}

impl MetadataUpdate {
    /// The model to replace the card's with, if this update carries an authoritative one.
    pub fn authoritative_model(&self) -> Option<&ModelInfo> {
        self.model
            .as_ref()
            .filter(|_| self.source.model_is_authoritative())
    }

    /// The model to use only if the card has none, if this update carries a fallback one.
    pub fn fallback_model(&self) -> Option<&ModelInfo> {
        self.model
            .as_ref()
            .filter(|_| !self.source.model_is_authoritative())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvidence {
    SessionStart,
    Hook,
    StatusLine,
    Transcript,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AdapterOutput {
    Machine(MachineEvent),
    Metadata(MetadataUpdate),
    CliSessionIdChanged { new_id: Uuid },
    Evidence(SessionEvidence),
    Notice(AdapterNotice),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AdapterNotice {
    TranscriptUnavailable,
    TranscriptAvailable,
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("program not found")]
    NotFound,
    #[error("program refused by the agent policy")]
    NotAllowed,
    #[error("version probe failed: {0}")]
    VersionProbeFailed(String),
    #[error("invalid launch request: {0}")]
    InvalidRequest(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("prompt too long: limit {limit}, actual {actual}")]
    PromptTooLong { limit: usize, actual: usize },
}
