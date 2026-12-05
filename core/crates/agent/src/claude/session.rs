//! `ClaudeSession`: the parser state of one launch (`adapter.md` sections 3, 5.5 to 5.7).
//!
//! Created after a successful spawn. It opens no file and starts nothing until `poll`
//! (the replay tests rely on it). It never stores or logs a raw payload.

use std::collections::HashSet;
use std::path::PathBuf;

use switchyard_model::PermissionMode;
use switchyard_state::{EpochMs, MachineEvent};
use uuid::Uuid;

use super::hooks::{ParsedHook, map_event, parse_hook};
use super::statusline::parse_status_line;
use super::transcript::{Tailer, empty_update};
use crate::activity::{ActivityDetector, ActivityEdge};
use crate::traits::AgentSession;
use crate::types::{AdapterOutput, DeliveryContext, MetadataSource, SessionEvidence};

pub struct ClaudeSession {
    cli_session_id: Option<Uuid>,
    seen_tools: HashSet<String>,
    evidence_session_start: bool,
    evidence_hook: bool,
    evidence_status_line: bool,
    tailer: Option<Tailer>,
    detector: ActivityDetector,
    pending_edges: Vec<ActivityEdge>,
    last_permission_mode: Option<PermissionMode>,
    /// The status line or `SessionStart` has named the model (README erratum 17).
    model_given: bool,
    /// The last `RemoteControl { active }` emitted in this launch (`adapter.md` section 5.9).
    last_remote_control: Option<bool>,
    dropped: u64,
}

impl ClaudeSession {
    pub fn new(cli_session_id: Option<Uuid>) -> Self {
        Self {
            cli_session_id,
            seen_tools: HashSet::new(),
            evidence_session_start: false,
            evidence_hook: false,
            evidence_status_line: false,
            tailer: None,
            detector: ActivityDetector::new(),
            pending_edges: Vec::new(),
            last_permission_mode: None,
            model_given: false,
            last_remote_control: None,
            dropped: 0,
        }
    }

    /// Bodies refused because they were unparsable or belonged to another CLI session.
    pub fn dropped_count(&self) -> u64 {
        self.dropped
    }

    /// The CLI session ID this session currently follows (it changes on `/clear`, D).
    pub fn cli_session_id(&self) -> Option<Uuid> {
        self.cli_session_id
    }

    fn start_tailer(&mut self, path: Option<&str>, at: EpochMs) {
        if self.tailer.is_some() {
            return;
        }
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            return;
        };
        let path = PathBuf::from(path);
        // The transcript is a JSON lines file; anything else is not ours to read.
        if path.extension().is_some_and(|e| e == "jsonl") {
            self.tailer = Some(Tailer::new(path, at));
        }
    }

    fn matches_launch(&self, body_id: Option<Uuid>) -> bool {
        match (self.cli_session_id, body_id) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        }
    }

    /// Emit `RemoteControl` for an accepted body when the relay's flag is known and is the
    /// first one or differs from the last emitted.
    fn note_remote_control(&mut self, ctx: &DeliveryContext, out: &mut Vec<AdapterOutput>) {
        if let Some(active) = ctx
            .remote_control
            .filter(|a| self.last_remote_control != Some(*a))
        {
            self.last_remote_control = Some(active);
            out.push(AdapterOutput::RemoteControl { active });
        }
    }

    fn hook_outputs(
        &mut self,
        p: ParsedHook,
        ctx: &DeliveryContext,
        at: EpochMs,
    ) -> Vec<AdapterOutput> {
        let mut out = Vec::new();
        let body_id = p
            .session_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        if !self.matches_launch(body_id) {
            let adopt = p.event_name == "SessionStart"
                && matches!(p.source.as_deref(), Some("clear" | "resume" | "fork"));
            match (adopt, body_id) {
                (true, Some(new_id)) => {
                    self.cli_session_id = Some(new_id);
                    out.push(AdapterOutput::CliSessionIdChanged { new_id });
                }
                _ => {
                    self.dropped += 1;
                    return out;
                }
            }
        }
        if p.event_name != "SessionEnd" {
            self.start_tailer(p.transcript_path.as_deref(), at);
        }

        out.push(AdapterOutput::Machine(map_event(&p, &mut self.seen_tools)));

        let same_session = body_id.is_some() && body_id == self.cli_session_id;
        if p.event_name == "SessionStart" {
            if !self.evidence_session_start {
                self.evidence_session_start = true;
                out.push(AdapterOutput::Evidence(SessionEvidence::SessionStart));
            }
        } else if p.event_name != "SessionEnd" && same_session && !self.evidence_hook {
            self.evidence_hook = true;
            out.push(AdapterOutput::Evidence(SessionEvidence::Hook));
        }

        let mode_changed =
            p.permission_mode.is_some() && p.permission_mode != self.last_permission_mode;
        if p.model.is_some() || mode_changed {
            let mut m = empty_update(MetadataSource::Hook);
            if p.event_name == "SessionStart" {
                self.model_given |= p.model.is_some();
                m.model = p.model;
            }
            if mode_changed {
                self.last_permission_mode = p.permission_mode;
                m.observed_permission_mode = p.permission_mode;
            }
            if m.model.is_some() || m.observed_permission_mode.is_some() {
                out.push(AdapterOutput::Metadata(m));
            }
        }
        self.note_remote_control(ctx, &mut out);
        out
    }
}

/// Contracts README erratum 17: the model of the status line and `SessionStart` wins. The
/// model ID in transcript `assistant` records only fills the card's model when neither has
/// given one, so once one has, the model is removed from transcript updates (and an update
/// that carried nothing else is dropped).
fn drop_transcript_models(out: &mut Vec<AdapterOutput>) {
    out.retain_mut(|o| match o {
        AdapterOutput::Metadata(m)
            if m.source == MetadataSource::TranscriptUsage && m.model.is_some() =>
        {
            m.model = None;
            m.tokens.is_some() || m.cost_usd.is_some()
        }
        _ => true,
    });
}

impl AgentSession for ClaudeSession {
    fn on_hook(&mut self, body: &[u8], ctx: &DeliveryContext, at: EpochMs) -> Vec<AdapterOutput> {
        match parse_hook(body) {
            Some(p) => self.hook_outputs(p, ctx, at),
            None => {
                self.dropped += 1;
                Vec::new()
            }
        }
    }

    fn on_status_line(
        &mut self,
        body: &[u8],
        ctx: &DeliveryContext,
        at: EpochMs,
    ) -> Vec<AdapterOutput> {
        let Some(p) = parse_status_line(body) else {
            self.dropped += 1;
            return Vec::new();
        };
        let body_id = p
            .session_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        // `adapter.md` section 5.7: the body must carry this launch's `session_id`. A body
        // without one is not evidence that the session exists.
        let same = match (self.cli_session_id, body_id) {
            (_, None) => false,
            (Some(a), Some(b)) => a == b,
            (None, Some(_)) => true,
        };
        if !same {
            self.dropped += 1;
            return Vec::new();
        }
        self.start_tailer(p.transcript_path.as_deref(), at);
        let mut out = vec![AdapterOutput::Machine(MachineEvent::StatusLine)];
        if !self.evidence_status_line {
            self.evidence_status_line = true;
            out.push(AdapterOutput::Evidence(SessionEvidence::StatusLine));
        }
        self.model_given |= p.update.model.is_some();
        out.push(AdapterOutput::Metadata(p.update));
        self.note_remote_control(ctx, &mut out);
        out
    }

    fn on_pty_output(&mut self, len: usize, at: EpochMs) {
        if let Some(edge) = self.detector.on_output(len, at) {
            self.pending_edges.push(edge);
        }
    }

    fn on_pty_input(&mut self, at: EpochMs) {
        self.detector.on_input(at);
    }

    fn poll(&mut self, at: EpochMs) -> Vec<AdapterOutput> {
        let mut out = Vec::new();
        if let Some(t) = self.tailer.as_mut() {
            t.poll(at, &mut out);
        }
        if self.model_given {
            drop_transcript_models(&mut out);
        }
        if let Some(edge) = self.detector.poll(at) {
            self.pending_edges.push(edge);
        }
        out.extend(self.pending_edges.drain(..).map(|e| {
            AdapterOutput::Machine(match e {
                ActivityEdge::Busy => MachineEvent::TerminalBusy,
                ActivityEdge::Quiet => MachineEvent::TerminalQuiet,
            })
        }));
        out
    }
}
