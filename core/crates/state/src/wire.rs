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
    /// Switchyard caused the end: an app quit (T28e) or a process found gone after a crash (T29).
    Stopped,
}

/// The five fixed columns of a space (`commands.md` section 3), in display order. Not used by
/// the machine; defined here so the core and the UI share one mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StateGroup {
    Draft,
    Working,
    NeedsMe,
    Stopped,
    Ended,
}

impl StateGroup {
    /// The five groups in column order.
    pub const ALL: [StateGroup; 5] = [
        Self::Draft,
        Self::Working,
        Self::NeedsMe,
        Self::Stopped,
        Self::Ended,
    ];
}

impl SessionState {
    /// Every state, in declaration order.
    pub const ALL: [SessionState; 9] = [
        Self::Draft,
        Self::Starting,
        Self::Running,
        Self::NeedsPermission,
        Self::WaitingForMe,
        Self::Stuck,
        Self::Failed,
        Self::Ended,
        Self::Stopped,
    ];

    /// The column of a space this state belongs to (`commands.md` section 3, state groups).
    pub fn group(self) -> StateGroup {
        match self {
            Self::Draft => StateGroup::Draft,
            Self::Starting | Self::Running => StateGroup::Working,
            Self::NeedsPermission | Self::WaitingForMe | Self::Stuck | Self::Failed => {
                StateGroup::NeedsMe
            }
            Self::Stopped => StateGroup::Stopped,
            Self::Ended => StateGroup::Ended,
        }
    }

    /// `ended`, `stopped`, `failed`: inactive after a launch.
    pub fn is_exited(self) -> bool {
        matches!(self, Self::Ended | Self::Stopped | Self::Failed)
    }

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

    /// `draft`, `ended`, `stopped`, `failed`.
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
    /// True when the launch produced session evidence (a signal: hook, status line or
    /// transcript) before it exited, when no hook was ever expected (activity-only agent), or
    /// when the card had already left `starting`. False for a launch that exited while still
    /// starting with no evidence, typically a refused trust dialog.
    /// Statuses persisted before this field existed read as true (the safe reading: no card
    /// that did real work is explained as "never started").
    #[serde(default = "default_reached")]
    pub reached_session_start: bool,
    pub at: EpochMs,
}

fn default_reached() -> bool {
    true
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
    /// Background tasks (subagents, workflows, shells) still running after the main agent
    /// stopped; 0 outside `running`.
    /// Statuses persisted before this field existed read as 0.
    #[serde(default)]
    pub background_tasks: u32,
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
    /// A repository source of the instructions could not be fetched at launch
    /// (`commands.md` section 4.15). `fetched_at` is the cached copy used, `None` when there
    /// was none and the source was skipped. `level` is `global` or `board`.
    InstructionsStale {
        level: String,
        url: String,
        fetched_at: Option<EpochMs>,
        error: String,
    },
    /// Remote Control is requested but not connected (`commands.md` section 4.7, "Remote
    /// Control"). Raised by the core, never by the machine.
    RemoteControlInactive,
}

/// The input alphabet, E1 to E25 (`state-machine.md` section 4). Optional fields (`string?`)
/// are absent on the wire when `None`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// `backgroundTasks`: background subagents and workflows still in flight when the main
    /// agent stopped (`Stop` payload `background_tasks`). Absent on the wire when 0.
    TurnStopped {
        #[serde(default, skip_serializing_if = "is_zero")]
        background_tasks: u32,
    },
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

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Free text from the CLI (a denial reason, an error, a session end reason) shown as its length.
struct Len(usize);

impl std::fmt::Debug for Len {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{} bytes>", self.0)
    }
}

// Written by hand: the events are logged by name, never with the CLI's free text.
impl std::fmt::Debug for MachineEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use MachineEvent as E;
        match self {
            E::Launched {
                resume,
                initial_prompt,
                hooks_expected,
            } => f
                .debug_struct("Launched")
                .field("resume", resume)
                .field("initial_prompt", initial_prompt)
                .field("hooks_expected", hooks_expected)
                .finish(),
            E::SessionStarted { source } => f
                .debug_struct("SessionStarted")
                .field("source", source)
                .finish(),
            E::PromptSubmitted { subagent } => f
                .debug_struct("PromptSubmitted")
                .field("subagent", subagent)
                .finish(),
            E::ToolStarted {
                tool_use_id,
                tool_name,
                subagent,
            } => f
                .debug_struct("ToolStarted")
                .field("tool_use_id", tool_use_id)
                .field("tool_name", tool_name)
                .field("subagent", subagent)
                .finish(),
            E::ToolSucceeded {
                tool_use_id,
                subagent,
            } => f
                .debug_struct("ToolSucceeded")
                .field("tool_use_id", tool_use_id)
                .field("subagent", subagent)
                .finish(),
            E::ToolFailed {
                tool_use_id,
                is_interrupt,
                subagent,
            } => f
                .debug_struct("ToolFailed")
                .field("tool_use_id", tool_use_id)
                .field("is_interrupt", is_interrupt)
                .field("subagent", subagent)
                .finish(),
            E::ToolBatchFinished {
                rejected_calls,
                subagent,
            } => f
                .debug_struct("ToolBatchFinished")
                .field("rejected_calls", rejected_calls)
                .field("subagent", subagent)
                .finish(),
            E::PermissionRequested {
                tool_name,
                subagent,
            } => f
                .debug_struct("PermissionRequested")
                .field("tool_name", tool_name)
                .field("subagent", subagent)
                .finish(),
            E::PermissionDenied {
                tool_name,
                tool_use_id,
                reason,
                subagent,
            } => f
                .debug_struct("PermissionDenied")
                .field("tool_name", tool_name)
                .field("tool_use_id", tool_use_id)
                .field("reason", &reason.as_ref().map(|r| Len(r.len())))
                .field("subagent", subagent)
                .finish(),
            E::TurnStopped { background_tasks } => f
                .debug_struct("TurnStopped")
                .field("background_tasks", background_tasks)
                .finish(),
            E::TurnFailed { error } => f
                .debug_struct("TurnFailed")
                .field("error", &Len(error.len()))
                .finish(),
            E::IdlePrompt => f.write_str("IdlePrompt"),
            E::QuotaAutoResumed => f.write_str("QuotaAutoResumed"),
            E::SessionEnded { reason } => f
                .debug_struct("SessionEnded")
                .field("reason", &Len(reason.len()))
                .finish(),
            E::OtherHook { name, subagent } => f
                .debug_struct("OtherHook")
                .field("name", name)
                .field("subagent", subagent)
                .finish(),
            E::StatusLine => f.write_str("StatusLine"),
            E::TranscriptRejected { before_run } => f
                .debug_struct("TranscriptRejected")
                .field("before_run", before_run)
                .finish(),
            E::TranscriptInterrupted {
                has_interrupted_message_id,
            } => f
                .debug_struct("TranscriptInterrupted")
                .field("has_interrupted_message_id", has_interrupted_message_id)
                .finish(),
            E::TerminalBusy => f.write_str("TerminalBusy"),
            E::TerminalQuiet => f.write_str("TerminalQuiet"),
            E::StopRequested { by } => f.debug_struct("StopRequested").field("by", by).finish(),
            E::ProcessExited { code, signal } => f
                .debug_struct("ProcessExited")
                .field("code", code)
                .field("signal", signal)
                .finish(),
            E::ProcessLost => f.write_str("ProcessLost"),
            E::TimerFired { timer, generation } => f
                .debug_struct("TimerFired")
                .field("timer", timer)
                .field("generation", generation)
                .finish(),
            E::TranscriptActivity => f.write_str("TranscriptActivity"),
        }
    }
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
    fn machine_event_debug_never_shows_free_text() {
        let marker = format!("MARK-{}", std::process::id());
        let events = [
            MachineEvent::PermissionDenied {
                tool_name: "Bash".into(),
                tool_use_id: None,
                reason: Some(marker.clone()),
                subagent: false,
            },
            MachineEvent::TurnFailed {
                error: marker.clone(),
            },
            MachineEvent::SessionEnded {
                reason: marker.clone(),
            },
        ];
        for event in events {
            let text = format!("{event:?}");
            assert!(!text.contains(&marker), "{text}");
        }
        assert!(
            format!("{:?}", MachineEvent::TurnFailed { error: "x".into() })
                .starts_with("TurnFailed")
        );
    }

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
            background_tasks: 0,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["state"], "needsPermission");
        assert_eq!(v["toolInFlight"], serde_json::Value::Null);
        assert_eq!(v["stuckReason"], serde_json::json!({"kind":"rateLimit"}));
    }
}
