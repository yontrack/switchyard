//! The Claude Code adapter (`adapter.md` sections 4 to 6).
//!
//! Everything specific to the `claude` CLI lives here and behind [`AgentAdapter`]:
//! the per-launch settings file, the argument vector, hook, status line and transcript
//! parsing, and the version range. Tested CLI points: 2.1.273 and 2.1.326.

mod argv;
mod hooks;
mod remote_control;
mod session;
mod settings;
mod statusline;
mod title;
mod transcript;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use switchyard_model::{AdapterCapabilities, AgentKind};

use crate::platform_ops::{PlatformOps, SystemPlatform};
use crate::traits::{AgentAdapter, AgentSession};
use crate::types::{
    AdapterError, AgentProbe, LaunchKind, LaunchRequest, LaunchSpec, OneShotSpec, ProbeContext,
    RelayRegistration, TitleRequest,
};

pub use argv::{ArgvInput, NAME_TITLE_CHARS, build_args, session_name};
pub use hooks::{parse_permission_mode, permission_mode_arg};
pub use remote_control::{remote_control_connect_input, remote_control_panel_input};
pub use session::ClaudeSession;
pub use settings::{
    CHAIN_FILE, HOOK_TIMEOUT_SECS, INSTRUCTIONS_FILE, REGISTERED_EVENTS, SETTINGS_FILE,
    SettingsParams, StatusLineSource, TOKEN_FILE, UserStatusLine, chain_file_text,
    find_user_status_line, hook_url, settings_text, settings_value, statusline_url,
};
pub use title::{TITLE_MAX_CHARS, TITLE_PROMPT, TITLE_TIMEOUT};
pub use transcript::{
    ACTIVITY_MIN_GAP_MS, MAX_LINE_BYTES, UNAVAILABLE_AFTER_MS, parse_transcript_line,
};

/// The tested CLI range, inclusive (`README.md` section 1).
pub const TESTED_RANGE: &str = "2.1.273 – 2.1.326";
const TESTED_MIN: (u32, u32, u32) = (2, 1, 273);
const TESTED_MAX: (u32, u32, u32) = (2, 1, 326);

/// Parse `claude --version` output: `^(\d+)\.(\d+)\.(\d+) \(Claude Code\)`.
pub fn parse_version(output: &str) -> Option<(u32, u32, u32)> {
    let line = output.trim_start();
    let (version, rest) = line.split_once(' ')?;
    if !rest.starts_with("(Claude Code)") {
        return None;
    }
    let mut parts = version.split('.');
    let mut next = || -> Option<u32> {
        let p = parts.next()?;
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    let v = (next()?, next()?, next()?);
    parts.next().is_none().then_some(v)
}

/// Is the version inside [`TESTED_RANGE`]?
pub fn version_is_tested(version: (u32, u32, u32)) -> bool {
    TESTED_MIN <= version && version <= TESTED_MAX
}

pub struct ClaudeCodeAdapter {
    ops: Arc<dyn PlatformOps>,
}

impl Default for ClaudeCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl ClaudeCodeAdapter {
    /// Uses `switchyard-platform` for files, quoting, `--version` and PATH lookup.
    pub fn new() -> Self {
        Self::with_platform(Arc::new(SystemPlatform))
    }

    pub fn with_platform(ops: Arc<dyn PlatformOps>) -> Self {
        Self { ops }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn path_str(p: &Path) -> Result<&str, AdapterError> {
    p.to_str()
        .ok_or_else(|| AdapterError::InvalidRequest("a path is not valid UTF-8".into()))
}

impl AgentAdapter for ClaudeCodeAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::ClaudeCode
    }

    fn display_name(&self) -> &'static str {
        "Claude Code"
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            hooks: true,
            resume: true,
            model_selection: true,
            permission_modes: true,
            additional_dirs: true,
            initial_prompt: true,
            cost: true,
            transcript: true,
            attachments: true,
            remote_control: true,
        }
    }

    fn probe(&self, ctx: &ProbeContext) -> AgentProbe {
        let candidate = match &ctx.override_program {
            Some(p) => Some(p.clone()),
            None if ctx.allow_path_lookup => self.ops.resolve_program("claude", &ctx.path_env),
            None => None,
        };
        let program = candidate
            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()))
            .filter(|p| {
                ctx.allowed_program
                    .as_deref()
                    .is_none_or(|a| same_file(p, a))
            });
        let Some(program) = program else {
            return AgentProbe {
                program: None,
                version: None,
                version_tested: false,
                tested_range: Some(TESTED_RANGE.to_owned()),
            };
        };
        let mut env = ctx.base_env.clone();
        if !env.iter().any(|(k, _)| k == "PATH") {
            env.push((OsString::from("PATH"), ctx.path_env.clone()));
        }
        let parsed = self
            .ops
            .run_version(&program, &env)
            .and_then(|out| parse_version(&out));
        AgentProbe {
            program: Some(program),
            version: parsed.map(|(a, b, c)| format!("{a}.{b}.{c}")),
            version_tested: parsed.is_some_and(version_is_tested),
            tested_range: Some(TESTED_RANGE.to_owned()),
        }
    }

    fn build_launch(
        &self,
        req: &LaunchRequest,
        relay: Option<&RelayRegistration>,
        probe: &AgentProbe,
    ) -> Result<LaunchSpec, AdapterError> {
        let relay = relay.ok_or_else(|| {
            AdapterError::InvalidRequest(
                "the Claude Code adapter needs a relay registration".into(),
            )
        })?;
        let program: PathBuf = probe.program.clone().ok_or(AdapterError::NotFound)?;
        let session_id = req.cli_session_id.ok_or_else(|| {
            AdapterError::InvalidRequest("a Claude launch needs a CLI session ID".into())
        })?;
        let (resume, prompt) = match &req.kind {
            LaunchKind::Fresh { prompt } => (false, prompt.as_deref()),
            LaunchKind::Resume { prompt } => (true, prompt.as_deref()),
        };

        let dir = &relay.runtime_dir;
        let settings_file = dir.join(SETTINGS_FILE);
        let token_file = dir.join(TOKEN_FILE);
        let chain_file = dir.join(CHAIN_FILE);
        let mut files_written = Vec::new();

        std::fs::metadata(dir)?;
        self.ops
            .write_private_file(&token_file, relay.token.as_bytes())?;
        files_written.push(token_file.clone());

        let chain_command = find_user_status_line(
            &req.settings_lookup,
            &req.cwd,
            req.claude_config_dir.as_deref(),
        )
        .and_then(|s| s.command);
        if let Some(command) = &chain_command {
            self.ops
                .write_private_file(&chain_file, chain_file_text(command).as_bytes())?;
            files_written.push(chain_file.clone());
        }

        let params = SettingsParams {
            relay_program: path_str(&relay.relay_program)?,
            endpoint: relay.endpoint,
            card_id: &req.card_id,
            token_file: path_str(&token_file)?,
            chain_file: chain_command
                .is_some()
                .then(|| path_str(&chain_file))
                .transpose()?,
        };
        let text = settings_text(&params, self.ops.as_ref());
        self.ops
            .write_private_file(&settings_file, text.as_bytes())?;
        files_written.push(settings_file.clone());

        // The composed instructions, in a private file of the runtime directory (never the
        // worktree, `~/.claude` or a settings file). The text is never logged.
        let instructions_file = dir.join(INSTRUCTIONS_FILE);
        if let Some(text) = req.instructions.as_deref().filter(|t| !t.is_empty()) {
            self.ops
                .write_private_file(&instructions_file, text.as_bytes())?;
            files_written.push(instructions_file.clone());
        }

        let add_dirs: Vec<PathBuf> = req
            .additional_dirs
            .iter()
            .chain(req.attachments_dir.iter())
            .cloned()
            .collect();
        let args = build_args(&ArgvInput {
            settings_file: &settings_file,
            session_id,
            resume,
            model: req.model.as_deref(),
            permission_mode: req.permission_mode,
            instructions_file: req
                .instructions
                .as_deref()
                .is_some_and(|t| !t.is_empty())
                .then_some(instructions_file.as_path()),
            remote_control_name: req.remote_control_name.as_deref(),
            add_dirs: &add_dirs,
            card_title: &req.card_title,
            prompt,
        });
        self.ops
            .check_command_line(&program, &args)
            .map_err(|e| AdapterError::PromptTooLong {
                limit: e.limit,
                actual: e.actual,
            })?;

        let mut env = crate::launch_env(&req.base_env, &req.card_id);
        if let Some(dir) = &req.claude_config_dir {
            env.retain(|(k, _)| k != "CLAUDE_CONFIG_DIR");
            env.push(("CLAUDE_CONFIG_DIR".into(), dir.as_os_str().to_owned()));
        }
        Ok(LaunchSpec {
            program,
            args,
            env,
            cwd: req.cwd.clone(),
            files_written,
        })
    }

    fn open_session(&self, req: &LaunchRequest, _spec: &LaunchSpec) -> Box<dyn AgentSession> {
        Box::new(ClaudeSession::new(req.cli_session_id))
    }

    fn cleanup(&self, spec: &LaunchSpec) -> Result<(), AdapterError> {
        crate::remove_launch_files(spec)
    }

    fn build_title_run(
        &self,
        req: &TitleRequest,
        probe: &AgentProbe,
    ) -> Option<Result<OneShotSpec, AdapterError>> {
        title::build(req, probe)
    }

    fn parse_title(&self, stdout: &[u8]) -> Option<String> {
        title::parse(stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing() {
        assert_eq!(parse_version("2.1.326 (Claude Code)\n"), Some((2, 1, 326)));
        assert_eq!(parse_version("  2.1.273 (Claude Code)"), Some((2, 1, 273)));
        assert_eq!(parse_version("2.1.326"), None);
        assert_eq!(parse_version("2.1 (Claude Code)"), None);
        assert_eq!(parse_version("2.1.3.4 (Claude Code)"), None);
        assert_eq!(parse_version("a.b.c (Claude Code)"), None);
        assert_eq!(parse_version("2.1.326 (Other)"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn tested_range_is_inclusive() {
        assert!(version_is_tested((2, 1, 273)));
        assert!(version_is_tested((2, 1, 300)));
        assert!(version_is_tested((2, 1, 326)));
        assert!(!version_is_tested((2, 1, 272)));
        assert!(!version_is_tested((2, 1, 327)));
        assert!(!version_is_tested((2, 2, 0)));
        assert!(!version_is_tested((1, 9, 999)));
        assert!(!version_is_tested((3, 0, 0)));
    }
}
