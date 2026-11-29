//! State wire types (`state-machine.md` section 3 and 4; TypeScript in `commands.md` section 3).

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC.
pub type EpochMs = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionState {
    Draft,
    Starting,
    Running,
    NeedsPermission,
    WaitingForMe,
    Stuck,
    Failed,
    Ended,
}

impl SessionState {
    /// `starting`, `running`, `needsPermission`, `waitingForMe`, `stuck`.
    pub fn is_live(self) -> bool {
        matches!(
            self,
            Self::Starting
                | Self::Running
                | Self::NeedsPermission
                | Self::WaitingForMe
                | Self::Stuck
        )
    }

    /// `draft`, `ended`, `failed`.
    pub fn is_inactive(self) -> bool {
        !self.is_live()
    }
}

impl TimerKind {
    /// The four kinds in `TimerKind` order (state-machine.md section 3).
    pub const ALL: [TimerKind; 4] = [
        Self::StartupNotice,
        Self::Degraded,
        Self::Silence,
        Self::ToolTimeout,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationKind {
    NeedsPermission,
    WaitingForMe,
    Stuck,
    Failed,
    AnswerPrompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopRequester {
    User,
    AppQuit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignalMode {
    Hooks,
    Activity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimerKind {
    StartupNotice,
    Degraded,
    Silence,
    ToolTimeout,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StuckReason {
    Silence {
        since: Option<EpochMs>,
    },
    ToolTimeout {
        tool_name: Option<String>,
        since: EpochMs,
    },
    RepeatedToolFailures {
        count: u32,
    },
    RateLimit,
}

/// `SessionStatus.toolInFlight` (`commands.md` section 1, inline types).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInFlight {
    pub tool_name: Option<String>,
    pub since: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitSummary {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub stop_requested_by: Option<StopRequester>,
    pub session_end_reason: Option<String>,
    pub at: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatus {
    pub state: SessionState,
    pub since: EpochMs,
    pub tool_in_flight: Option<ToolInFlight>,
    pub stuck_reason: Option<StuckReason>,
    pub mode: SignalMode,
    pub last_signal_at: Option<EpochMs>,
    pub stop_requested_by: Option<StopRequester>,
    pub exit: Option<ExitSummary>,
}

/// Card IDs are plain strings here: `switchyard-state` cannot depend on `switchyard-model`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CardNotice {
    AnswerPromptInTerminal,
    DegradedMode,
    PermissionDenied {
        tool_name: String,
        reason: Option<String>,
        at: EpochMs,
    },
    TurnError {
        error: String,
        at: EpochMs,
    },
    SharedWorkingDirectory {
        path: String,
        other_card_ids: Vec<String>,
    },
    CliVersionUntested {
        found: String,
        tested_range: String,
    },
    TranscriptUnavailable,
}

/// The input alphabet, E1 to E25 (`state-machine.md` section 4). Optional fields (`string?`)
/// are absent on the wire when `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MachineEvent {
    Launched {
        resume: bool,
        initial_prompt: bool,
        hooks_expected: bool,
    },
    SessionStarted {
        source: String,
    },
    PromptSubmitted {
        subagent: bool,
    },
    ToolStarted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
        tool_name: String,
        subagent: bool,
    },
    ToolSucceeded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
        subagent: bool,
    },
    ToolFailed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
        is_interrupt: bool,
        subagent: bool,
    },
    ToolBatchFinished {
        rejected_calls: u32,
        subagent: bool,
    },
    PermissionRequested {
        tool_name: String,
        subagent: bool,
    },
    PermissionDenied {
        tool_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        subagent: bool,
    },
    TurnStopped,
    TurnFailed {
        error: String,
    },
    IdlePrompt,
    QuotaAutoResumed,
    SessionEnded {
        reason: String,
    },
    OtherHook {
        name: String,
        subagent: bool,
    },
    StatusLine,
    TranscriptRejected {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_run: Option<bool>,
    },
    TranscriptInterrupted {
        has_interrupted_message_id: bool,
    },
    TerminalBusy,
    TerminalQuiet,
    StopRequested {
        by: StopRequester,
    },
    ProcessExited {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signal: Option<i32>,
    },
    ProcessLost,
    TimerFired {
        timer: TimerKind,
        generation: u64,
    },
    TranscriptActivity,
}

/// The names of the alphabet (`events.md` section 3), without the fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MachineEventType {
    Launched,
    SessionStarted,
    PromptSubmitted,
    ToolStarted,
    ToolSucceeded,
    ToolFailed,
    ToolBatchFinished,
    PermissionRequested,
    PermissionDenied,
    TurnStopped,
    TurnFailed,
    IdlePrompt,
    QuotaAutoResumed,
    SessionEnded,
    OtherHook,
    StatusLine,
    TranscriptRejected,
    TranscriptInterrupted,
    TerminalBusy,
    TerminalQuiet,
    StopRequested,
    ProcessExited,
    ProcessLost,
    TimerFired,
    TranscriptActivity,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_wire_form_is_tagged_camel_case() {
        let e = MachineEvent::ToolStarted {
            tool_use_id: None,
            tool_name: "Bash".into(),
            subagent: false,
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"type":"toolStarted","toolName":"Bash","subagent":false})
        );
        assert_eq!(serde_json::from_value::<MachineEvent>(v).unwrap(), e);
    }

    #[test]
    fn status_serialises_nulls() {
        let s = SessionStatus {
            state: SessionState::NeedsPermission,
            since: 1,
            tool_in_flight: None,
            stuck_reason: Some(StuckReason::RateLimit),
            mode: SignalMode::Hooks,
            last_signal_at: None,
            stop_requested_by: None,
            exit: None,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["state"], "needsPermission");
        assert_eq!(v["toolInFlight"], serde_json::Value::Null);
        assert_eq!(v["stuckReason"], serde_json::json!({"kind":"rateLimit"}));
    }
}
