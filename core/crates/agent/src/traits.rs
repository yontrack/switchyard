//! The adapter traits (`adapter.md` section 3).

use switchyard_model::{AdapterCapabilities, AgentKind};
use switchyard_state::EpochMs;

use crate::types::{
    AdapterError, AdapterOutput, AgentProbe, DeliveryContext, LaunchRequest, LaunchSpec,
    OneShotSpec, ProbeContext, RelayRegistration, TitleRequest,
};

pub trait AgentAdapter: Send + Sync + 'static {
    fn kind(&self) -> AgentKind;
    fn display_name(&self) -> &'static str;
    fn capabilities(&self) -> AdapterCapabilities;
    /// Locate the program and read its version. May cache by (path, mtime). Blocking, 5 s at most.
    fn probe(&self, ctx: &ProbeContext) -> AgentProbe;
    /// Write per-launch files into `relay.runtime_dir` and return the spec. No process is started.
    /// `relay` is `None` for adapters without the `hooks` capability.
    fn build_launch(
        &self,
        req: &LaunchRequest,
        relay: Option<&RelayRegistration>,
        probe: &AgentProbe,
    ) -> Result<LaunchSpec, AdapterError>;
    /// Create the parser and tailer for one launch, after a successful spawn.
    fn open_session(&self, req: &LaunchRequest, spec: &LaunchSpec) -> Box<dyn AgentSession>;
    /// Remove `files_written` and the runtime dir. Idempotent.
    fn cleanup(&self, spec: &LaunchSpec) -> Result<(), AdapterError>;
    /// A one-shot run that writes a short card title for `req.text` (`adapter.md` section 5.10).
    /// `None`: this adapter cannot. No process is started. Default: `None`.
    fn build_title_run(
        &self,
        _req: &TitleRequest,
        _probe: &AgentProbe,
    ) -> Option<Result<OneShotSpec, AdapterError>> {
        None
    }
    /// The title from the run's standard output, cleaned. `None`: nothing usable.
    fn parse_title(&self, _stdout: &[u8]) -> Option<String> {
        None
    }
}

pub trait AgentSession: Send {
    fn on_hook(&mut self, body: &[u8], ctx: &DeliveryContext, at: EpochMs) -> Vec<AdapterOutput>;
    fn on_status_line(
        &mut self,
        body: &[u8],
        ctx: &DeliveryContext,
        at: EpochMs,
    ) -> Vec<AdapterOutput>;
    fn on_pty_output(&mut self, len: usize, at: EpochMs);
    fn on_pty_input(&mut self, at: EpochMs);
    /// Called by the core every 200 ms. Tails the transcript and runs the activity detector.
    fn poll(&mut self, at: EpochMs) -> Vec<AdapterOutput>;
}
