//! The agent crate's own data types (`adapter.md` section 2). Never on the wire.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;

use serde::Serialize;
use switchyard_model::{ModelInfo, PermissionMode, TokenCounts};
use switchyard_state::MachineEvent;
use uuid::Uuid;

#[derive(Clone)]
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

// Written by hand: `base_env` holds environment values.
impl std::fmt::Debug for ProbeContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProbeContext")
            .field("path_env_len", &self.path_env.len())
            .field("base_env", &self.base_env.len())
            .field("override_program", &self.override_program)
            .field("allow_path_lookup", &self.allow_path_lookup)
            .field("allowed_program", &self.allowed_program)
            .finish()
    }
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

#[derive(Clone, PartialEq, Eq)]
pub enum LaunchKind {
    Fresh { prompt: Option<String> },
    Resume { prompt: Option<String> },
}

// Written by hand: the prompt is user content. Its length only.
impl std::fmt::Debug for LaunchKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (name, prompt) = match self {
            LaunchKind::Fresh { prompt } => ("Fresh", prompt),
            LaunchKind::Resume { prompt } => ("Resume", prompt),
        };
        f.debug_struct(name)
            .field("prompt_len", &prompt.as_ref().map(String::len))
            .finish()
    }
}

#[derive(Clone)]
pub struct LaunchRequest {
    pub card_id: String,
    pub card_title: String,
    pub session_id: String,
    pub launch_id: String,
    pub cli_session_id: Option<Uuid>,
    pub kind: LaunchKind,
    pub cwd: PathBuf,
    pub additional_dirs: Vec<PathBuf>,
    /// The card attachments folder, passed after `additional_dirs` when set (adapter.md §2).
    pub attachments_dir: Option<PathBuf>,
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    /// `Some` iff the card's Remote Control switch is on (`adapter.md` section 5.9).
    pub remote_control_name: Option<String>,
    pub generic_command: Option<Vec<String>>,
    pub size: PtySize,
    pub base_env: Vec<(OsString, OsString)>,
    pub settings_lookup: SettingsLookup,
    /// Claude profile: `CLAUDE_CONFIG_DIR` for the child, and where status line chaining reads
    /// the user settings (adapter.md §2, §5.7 step 4). The Generic adapter ignores it.
    pub claude_config_dir: Option<PathBuf>,
    /// The composed instructions (`commands.md` section 4.15), never empty when `Some`. Passed
    /// with `--append-system-prompt-file`; `None`: no flag. The Generic adapter ignores it. The
    /// text is never printed by `Debug`.
    pub instructions: Option<String>,
}

// Written by hand: the title, the generic command and the environment are user content.
impl std::fmt::Debug for LaunchRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchRequest")
            .field("card_id", &self.card_id)
            .field("session_id", &self.session_id)
            .field("launch_id", &self.launch_id)
            .field("kind", &self.kind)
            .field("card_title_len", &self.card_title.len())
            .field("cwd", &self.cwd)
            .field("additional_dirs", &self.additional_dirs.len())
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("remote_control", &self.remote_control_name.is_some())
            .field(
                "generic_command_args",
                &self.generic_command.as_ref().map(Vec::len),
            )
            .field("size", &self.size)
            .field("base_env", &self.base_env.len())
            .field(
                "instructions_len",
                &self.instructions.as_ref().map(String::len),
            )
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct SettingsLookup {
    pub home_dir: PathBuf,
    pub managed_settings_dir: Option<PathBuf>,
    pub project_root: Option<PathBuf>,
}

#[derive(Clone)]
pub struct RelayRegistration {
    pub endpoint: SocketAddr,
    pub token: String,
    pub relay_program: PathBuf,
    pub runtime_dir: PathBuf,
}

// Written by hand: the token authorises the hook endpoint and must never be printed.
impl std::fmt::Debug for RelayRegistration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayRegistration")
            .field("endpoint", &self.endpoint)
            .field("token", &"<redacted>")
            .field("relay_program", &self.relay_program)
            .field("runtime_dir", &self.runtime_dir)
            .finish()
    }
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

/// Input of a one-shot title run (`adapter.md` section 5.10). The text is never logged.
#[derive(Clone)]
pub struct TitleRequest {
    pub text: String,
    pub cwd: PathBuf,
    pub base_env: Vec<(OsString, OsString)>,
    pub claude_config_dir: Option<PathBuf>,
}

// Debug is written by hand so the note's text can never reach a log.
impl std::fmt::Debug for TitleRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TitleRequest")
            .field("text", &self.text.len())
            .field("cwd", &self.cwd)
            .field("env", &self.base_env.len())
            .finish_non_exhaustive()
    }
}

/// A plain child process: no PTY, no relay, no runtime dir. `args`, `env` and `stdin` are
/// never logged.
#[derive(Clone)]
pub struct OneShotSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub cwd: PathBuf,
    pub stdin: Vec<u8>,
    pub timeout: std::time::Duration,
}

impl std::fmt::Debug for OneShotSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OneShotSpec")
            .field("program", &self.program)
            .field("args", &self.args.len())
            .field("env", &self.env.len())
            .field("cwd", &self.cwd)
            .field("stdin", &self.stdin.len())
            .field("timeout", &self.timeout)
            .finish()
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

/// What the relay said about a delivery besides its body (`adapter.md` section 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeliveryContext {
    /// Header `X-Switchyard-Remote-Control`: `1` or `0`. `None` when absent or malformed.
    pub remote_control: Option<bool>,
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
    CliSessionIdChanged {
        new_id: Uuid,
    },
    Evidence(SessionEvidence),
    Notice(AdapterNotice),
    /// Remote Control connected or not, as last seen by a hook or status line (section 5.9).
    RemoteControl {
        active: bool,
    },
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A marker that no real value has, built at run time.
    fn marker() -> String {
        format!("MARK-{}", Uuid::new_v4().simple())
    }

    #[test]
    fn debug_output_never_shows_secrets_or_content() {
        let secret = marker();
        let registration = RelayRegistration {
            endpoint: "127.0.0.1:1".parse().unwrap(),
            token: secret.clone(),
            relay_program: PathBuf::from("/relay"),
            runtime_dir: PathBuf::from("/run"),
        };
        let ctx = ProbeContext {
            path_env: OsString::from(&secret),
            base_env: vec![(OsString::from("K"), OsString::from(&secret))],
            override_program: None,
            allow_path_lookup: true,
            allowed_program: None,
        };
        let request = LaunchRequest {
            card_id: "c".into(),
            card_title: secret.clone(),
            session_id: "s".into(),
            launch_id: "l".into(),
            cli_session_id: None,
            kind: LaunchKind::Fresh {
                prompt: Some(secret.clone()),
            },
            cwd: PathBuf::from("/w"),
            additional_dirs: vec![],
            attachments_dir: None,
            model: None,
            permission_mode: None,
            remote_control_name: Some(secret.clone()),
            generic_command: Some(vec![secret.clone()]),
            size: PtySize { cols: 80, rows: 24 },
            base_env: vec![(OsString::from("K"), OsString::from(&secret))],
            settings_lookup: SettingsLookup {
                home_dir: PathBuf::from("/h"),
                managed_settings_dir: None,
                project_root: None,
            },
            claude_config_dir: None,
            instructions: Some(secret.clone()),
        };
        let resume = LaunchKind::Resume {
            prompt: Some(secret.clone()),
        };
        for text in [
            format!("{registration:?}"),
            format!("{ctx:?}"),
            format!("{request:?}"),
            format!("{resume:?}"),
        ] {
            assert!(!text.contains(&secret), "{text}");
        }
    }
}
