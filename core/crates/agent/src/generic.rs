//! The Generic terminal adapter (`adapter.md` section 7.2): any command in a pseudo-terminal,
//! with state taken from process exit and terminal activity only. No hooks, no files, no
//! token, no draft prompt on argv.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use switchyard_model::{AdapterCapabilities, AgentKind};
use switchyard_state::{EpochMs, MachineEvent};

use crate::activity::{ActivityDetector, ActivityEdge};
use crate::platform_ops::{PlatformOps, SystemPlatform};
use crate::traits::{AgentAdapter, AgentSession};
use crate::types::{
    AdapterError, AdapterOutput, AgentProbe, DeliveryContext, LaunchRequest, LaunchSpec,
    ProbeContext, RelayRegistration,
};

pub struct GenericAdapter {
    ops: Arc<dyn PlatformOps>,
}

impl Default for GenericAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl GenericAdapter {
    pub fn new() -> Self {
        Self::with_platform(Arc::new(SystemPlatform))
    }

    pub fn with_platform(ops: Arc<dyn PlatformOps>) -> Self {
        Self { ops }
    }
}

fn has_separator(p: &std::path::Path) -> bool {
    p.to_string_lossy().contains(['/', '\\'])
}

impl AgentAdapter for GenericAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Generic
    }

    fn display_name(&self) -> &'static str {
        "Generic terminal"
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            hooks: false,
            resume: false,
            model_selection: false,
            permission_modes: false,
            additional_dirs: false,
            initial_prompt: false,
            cost: false,
            transcript: false,
            attachments: false,
            remote_control: false,
        }
    }

    /// `ctx.override_program` is the resolved `genericCommand[0]`. A bare name is looked up
    /// on `ctx.path_env` when `allow_path_lookup`; a path with a separator is used as is.
    /// `allowed_program`, when set, refuses any other program. There is no version.
    fn probe(&self, ctx: &ProbeContext) -> AgentProbe {
        let candidate: Option<PathBuf> = ctx.override_program.as_ref().and_then(|p| {
            if has_separator(p) {
                Some(p.clone())
            } else if ctx.allow_path_lookup {
                self.ops
                    .resolve_program(&p.to_string_lossy(), &ctx.path_env)
            } else {
                None
            }
        });
        let program = candidate
            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()))
            .filter(|p| {
                ctx.allowed_program.as_deref().is_none_or(|a| {
                    match (std::fs::canonicalize(p), std::fs::canonicalize(a)) {
                        (Ok(x), Ok(y)) => x == y,
                        _ => p == a,
                    }
                })
            });
        AgentProbe {
            program,
            version: None,
            // No version to be untested about, so no `cliVersionUntested` notice.
            version_tested: true,
            tested_range: None,
        }
    }

    fn build_launch(
        &self,
        req: &LaunchRequest,
        _relay: Option<&RelayRegistration>,
        probe: &AgentProbe,
    ) -> Result<LaunchSpec, AdapterError> {
        let command = req
            .generic_command
            .as_ref()
            .filter(|c| !c.is_empty())
            .ok_or_else(|| AdapterError::InvalidRequest("no generic command".into()))?;
        let program = probe.program.clone().ok_or(AdapterError::NotFound)?;
        let args: Vec<OsString> = command.iter().skip(1).map(OsString::from).collect();
        self.ops
            .check_command_line(&program, &args)
            .map_err(|e| AdapterError::PromptTooLong {
                limit: e.limit,
                actual: e.actual,
            })?;
        Ok(LaunchSpec {
            program,
            args,
            env: crate::launch_env(&req.base_env, &req.card_id),
            cwd: req.cwd.clone(),
            files_written: Vec::new(),
        })
    }

    fn open_session(&self, _req: &LaunchRequest, _spec: &LaunchSpec) -> Box<dyn AgentSession> {
        Box::new(GenericSession::default())
    }

    fn cleanup(&self, spec: &LaunchSpec) -> Result<(), AdapterError> {
        crate::remove_launch_files(spec)
    }
}

/// Hooks and status lines return nothing; `poll` returns only detector edges.
#[derive(Default)]
pub struct GenericSession {
    detector: ActivityDetector,
    pending: Vec<ActivityEdge>,
}

impl AgentSession for GenericSession {
    fn on_hook(
        &mut self,
        _body: &[u8],
        _ctx: &DeliveryContext,
        _at: EpochMs,
    ) -> Vec<AdapterOutput> {
        Vec::new()
    }

    fn on_status_line(
        &mut self,
        _body: &[u8],
        _ctx: &DeliveryContext,
        _at: EpochMs,
    ) -> Vec<AdapterOutput> {
        Vec::new()
    }

    fn on_pty_output(&mut self, len: usize, at: EpochMs) {
        if let Some(e) = self.detector.on_output(len, at) {
            self.pending.push(e);
        }
    }

    fn on_pty_input(&mut self, at: EpochMs) {
        self.detector.on_input(at);
    }

    fn poll(&mut self, at: EpochMs) -> Vec<AdapterOutput> {
        if let Some(e) = self.detector.poll(at) {
            self.pending.push(e);
        }
        self.pending
            .drain(..)
            .map(|e| {
                AdapterOutput::Machine(match e {
                    ActivityEdge::Busy => MachineEvent::TerminalBusy,
                    ActivityEdge::Quiet => MachineEvent::TerminalQuiet,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TitleRequest;

    #[test]
    fn generic_has_no_title_run() {
        let g = GenericAdapter::new();
        let req = TitleRequest {
            text: "x".into(),
            cwd: PathBuf::from("/t"),
            base_env: Vec::new(),
            claude_config_dir: None,
        };
        let probe = AgentProbe {
            program: Some(PathBuf::from("/bin/sh")),
            version: None,
            version_tested: false,
            tested_range: None,
        };
        assert!(g.build_title_run(&req, &probe).is_none());
        assert!(g.parse_title(b"A title").is_none());
    }
}
