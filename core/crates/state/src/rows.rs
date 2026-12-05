//! The transition table of `state-machine.md` section 5.3, one `Row` per contract ID.
//!
//! Lookup order (section 5.1): `GLOBAL_ROWS` first, then `STATE_ROWS` top to bottom, which
//! is the document order of sections 5.3.2 to 5.3.7. The first row whose state, mode and
//! guard match is applied.

use crate::machine::Effect;
use crate::session::{
    ACTIVITY_NOTIFY_MIN_RUN_MS, PLACEHOLDER_TOOL_USE_ID, STATUS_LINE_GUARD_MS, SessionMachine,
};
use crate::wire::{
    CardNotice, EpochMs, ExitSummary, MachineEvent as E, NotificationKind as N, SessionState as S,
    SignalMode, StopRequester, StuckReason, TimerKind,
};

/// What a row sees besides the machine.
pub(crate) struct Ctx<'a> {
    pub at: EpochMs,
    pub event: &'a E,
    /// For `timerFired`: the slot was armed with this generation before bookkeeping (section 1).
    pub fire_current: bool,
}

/// Per-step scratch: effects collected so far and the notification a row asks for.
#[derive(Default)]
pub(crate) struct Scratch {
    pub effects: Vec<Effect>,
    pub notify: Option<N>,
}

/// What the engine does after a row's `apply`.
pub(crate) enum Flow {
    /// The state is unchanged.
    Stay,
    /// The state becomes this one.
    Go(S),
    /// **running→**: set the state to running, then scan the state tables again.
    RunningThen,
    /// T33: scan the state tables again with the current state (mode already hooks).
    Rescan,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Any,
    Hooks,
    Activity,
}

type Guard = fn(&SessionMachine, &Ctx) -> bool;
type Apply = fn(&mut SessionMachine, &Ctx, &mut Scratch) -> Flow;

pub(crate) struct Row {
    pub id: &'static str,
    states: &'static [S],
    mode: Mode,
    guard: Guard,
    apply: Apply,
}

impl Row {
    fn applies(&self, m: &SessionMachine, c: &Ctx) -> bool {
        self.states.contains(&m.state)
            && match self.mode {
                Mode::Any => true,
                Mode::Hooks => m.mode == SignalMode::Hooks,
                Mode::Activity => m.mode == SignalMode::Activity,
            }
            && (self.guard)(m, c)
    }
}

// ----- event groups (section 4) -----

/// HOOK = E2 to E15.
pub(crate) fn is_hook(e: &E) -> bool {
    matches!(
        e,
        E::SessionStarted { .. }
            | E::PromptSubmitted { .. }
            | E::ToolStarted { .. }
            | E::ToolSucceeded { .. }
            | E::ToolFailed { .. }
            | E::ToolBatchFinished { .. }
            | E::PermissionRequested { .. }
            | E::PermissionDenied { .. }
            | E::TurnStopped { .. }
            | E::TurnFailed { .. }
            | E::IdlePrompt
            | E::QuotaAutoResumed
            | E::SessionEnded { .. }
            | E::OtherHook { .. }
    )
}

fn is_tool(e: &E) -> bool {
    matches!(
        e,
        E::ToolStarted { .. }
            | E::ToolSucceeded { .. }
            | E::ToolFailed { .. }
            | E::ToolBatchFinished { .. }
    )
}

fn is_transcript(e: &E) -> bool {
    matches!(
        e,
        E::TranscriptRejected { .. } | E::TranscriptInterrupted { .. }
    )
}

/// SIGNAL = HOOK, `statusLine`, TRANSCRIPT, `transcriptActivity`.
pub(crate) fn is_signal(e: &E) -> bool {
    is_hook(e) || matches!(e, E::StatusLine | E::TranscriptActivity) || is_transcript(e)
}

/// `Some(flag)` for events that carry `subagent`; `None` for the others.
fn subagent_of(e: &E) -> Option<bool> {
    match e {
        E::PromptSubmitted { subagent }
        | E::ToolStarted { subagent, .. }
        | E::ToolSucceeded { subagent, .. }
        | E::ToolFailed { subagent, .. }
        | E::ToolBatchFinished { subagent, .. }
        | E::PermissionRequested { subagent, .. }
        | E::PermissionDenied { subagent, .. }
        | E::OtherHook { subagent, .. } => Some(*subagent),
        _ => None,
    }
}

/// **Main**: `subagent == false`, or the event has no `subagent` field.
fn is_main(e: &E) -> bool {
    !subagent_of(e).unwrap_or(false)
}

fn is_subagent(e: &E) -> bool {
    subagent_of(e).unwrap_or(false)
}

fn tool_use_id(e: &E) -> Option<&str> {
    match e {
        E::ToolStarted { tool_use_id, .. }
        | E::ToolSucceeded { tool_use_id, .. }
        | E::ToolFailed { tool_use_id, .. }
        | E::PermissionDenied { tool_use_id, .. } => tool_use_id.as_deref(),
        _ => None,
    }
}

fn stuck_is(m: &SessionMachine, f: fn(&StuckReason) -> bool) -> bool {
    m.stuck.as_ref().is_some_and(f)
}

fn reason_repeated(r: &StuckReason) -> bool {
    matches!(r, StuckReason::RepeatedToolFailures { .. })
}

fn reason_rate_limit(r: &StuckReason) -> bool {
    matches!(r, StuckReason::RateLimit)
}

fn reason_silence_or_tool(r: &StuckReason) -> bool {
    matches!(
        r,
        StuckReason::Silence { .. } | StuckReason::ToolTimeout { .. }
    )
}

fn reason_silence(r: &StuckReason) -> bool {
    matches!(r, StuckReason::Silence { .. })
}

// ----- shared row bodies -----

/// T10 and T45. A main turn re-reads the background tasks at its own `turnStopped`.
fn prompt_started(m: &mut SessionMachine) {
    m.failures = 0;
    m.background_tasks = 0;
    m.rm_turn_notices();
}

/// `backgroundTasks` of a `turnStopped`; 0 for any other event.
fn background_tasks(c: &Ctx) -> u32 {
    match c.event {
        E::TurnStopped { background_tasks } => *background_tasks,
        _ => 0,
    }
}

/// `turnStopped` with background tasks still in flight (T17b, T39c; T39b, T47c, T51f lead to T17b).
fn stopped_with_background(c: &Ctx) -> bool {
    background_tasks(c) > 0
}

/// `turnStopped` with no background task in flight (T17, T39, T47, T51).
fn stopped_alone(c: &Ctx) -> bool {
    matches!(c.event, E::TurnStopped { .. }) && !stopped_with_background(c)
}

/// T13 and T13c: a failed tool call that counts.
fn count_failure(m: &mut SessionMachine, c: &Ctx) {
    m.remove_in_flight(tool_use_id(c.event), c.at);
    m.failures = m.failures.saturating_add(1);
}

fn failures_with_rejected(m: &SessionMachine, c: &Ctx) -> u64 {
    match c.event {
        E::ToolBatchFinished { rejected_calls, .. } => {
            u64::from(m.failures) + u64::from(*rejected_calls)
        }
        _ => 0,
    }
}

/// T14: the batch finished.
fn finish_batch(m: &mut SessionMachine, c: &Ctx) {
    if let E::ToolBatchFinished { rejected_calls, .. } = c.event {
        m.in_flight.clear();
        m.in_flight_since = None;
        m.tool_progress_at = None;
        m.failures = m.failures.saturating_add(*rejected_calls);
    }
}

/// T15, T40, T46 and T51b.
fn permission_request(m: &mut SessionMachine, c: &Ctx, sc: &mut Scratch) -> Flow {
    if let E::PermissionRequested {
        tool_name,
        subagent,
    } = c.event
    {
        m.enter_permission(c.at, tool_name, *subagent);
    }
    sc.notify = Some(N::NeedsPermission);
    Flow::Go(S::NeedsPermission)
}

/// `clear; N(waitingForMe)` (T17, T20, T21, T34 minus clear, T36, T39, T51, T51c).
fn to_waiting(m: &mut SessionMachine, sc: &mut Scratch) -> Flow {
    m.clear();
    sc.notify = Some(N::WaitingForMe);
    Flow::Go(S::WaitingForMe)
}

fn to_stuck(m: &mut SessionMachine, reason: StuckReason, sc: &mut Scratch) -> Flow {
    m.stuck = Some(reason);
    sc.notify = Some(N::Stuck);
    Flow::Go(S::Stuck)
}

/// The exit record of T28, T28a to T28e and T29.
fn record_exit(m: &mut SessionMachine, code: Option<i32>, signal: Option<i32>, at: EpochMs) {
    m.exit = Some(ExitSummary {
        code,
        signal,
        stop_requested_by: m.stop_requested,
        session_end_reason: m.session_end_reason.clone(),
        reached_session_start: m.last_signal_at.is_some()
            || !m.hooks_expected
            || m.state != S::Starting,
        at,
    });
}

fn end_process(m: &mut SessionMachine, c: &Ctx) {
    m.clear();
    m.rm_start();
    if let E::ProcessExited { code, signal } = c.event {
        record_exit(m, *code, *signal, c.at);
    }
}

fn process_exited(c: &Ctx) -> Option<(Option<i32>, Option<i32>)> {
    match c.event {
        E::ProcessExited { code, signal } => Some((*code, *signal)),
        _ => None,
    }
}

fn fired(c: &Ctx, kind: TimerKind) -> bool {
    matches!(c.event, E::TimerFired { timer, .. } if *timer == kind)
}

// ----- the tables -----

const LIVE: &[S] = &[
    S::Starting,
    S::Running,
    S::NeedsPermission,
    S::WaitingForMe,
    S::Stuck,
];
const ALL_STATES: &[S] = &[
    S::Draft,
    S::Starting,
    S::Running,
    S::NeedsPermission,
    S::WaitingForMe,
    S::Stuck,
    S::Failed,
    S::Ended,
    S::Stopped,
];
const INACTIVE: &[S] = &[S::Draft, S::Failed, S::Ended, S::Stopped];
const EXITED: &[S] = &[S::Ended, S::Stopped, S::Failed];
const ST_RW_STUCK: &[S] = &[S::Running, S::WaitingForMe, S::Stuck];
const ST_RW: &[S] = &[S::Running, S::WaitingForMe];
const ST_SRW: &[S] = &[S::Starting, S::Running, S::WaitingForMe];
const ST_LIVE_NOT_STARTING: &[S] = &[S::Running, S::NeedsPermission, S::WaitingForMe, S::Stuck];

macro_rules! row {
    ($id:literal, $states:expr, $mode:expr, $guard:expr, $apply:expr) => {
        Row {
            id: $id,
            states: $states,
            mode: $mode,
            guard: $guard,
            apply: $apply,
        }
    };
}

/// Section 5.3.1, looked up first.
pub(crate) static GLOBAL_ROWS: &[Row] = &[
    row!(
        "T29",
        LIVE,
        Mode::Any,
        |_, c| matches!(c.event, E::ProcessLost),
        |m, c, _| {
            m.clear();
            m.rm_start();
            if m.session_end_reason.is_none() {
                m.session_end_reason = Some("appExited".to_owned());
            }
            record_exit(m, None, None, c.at);
            m.restored = false;
            Flow::Go(S::Stopped)
        }
    ),
    row!(
        "T29b",
        LIVE,
        Mode::Any,
        |m, c| m.restored && !matches!(c.event, E::ProcessLost),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T54",
        ALL_STATES,
        Mode::Any,
        |_, c| matches!(c.event, E::TimerFired { .. }) && !c.fire_current,
        |_, _, _| Flow::Stay
    ),
    row!(
        "T53",
        INACTIVE,
        Mode::Any,
        |_, c| !matches!(c.event, E::Launched { .. }),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T55",
        LIVE,
        Mode::Any,
        |_, c| matches!(c.event, E::Launched { .. }),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T27",
        LIVE,
        Mode::Any,
        |_, c| matches!(c.event, E::StopRequested { .. }),
        |m, c, _| {
            if let E::StopRequested { by } = c.event {
                // A user's Stop stays the cause when the app quits before the exit.
                if m.stop_requested != Some(StopRequester::User) {
                    m.stop_requested = Some(*by);
                }
            }
            Flow::Stay
        }
    ),
    row!(
        "T28",
        LIVE,
        Mode::Any,
        |m, c| process_exited(c).is_some() && m.stop_requested == Some(StopRequester::User),
        |m, c, _| {
            end_process(m, c);
            Flow::Go(S::Ended)
        }
    ),
    row!(
        "T28e",
        LIVE,
        Mode::Any,
        |m, c| process_exited(c).is_some() && m.stop_requested == Some(StopRequester::AppQuit),
        |m, c, _| {
            end_process(m, c);
            Flow::Go(S::Stopped)
        }
    ),
    row!(
        "T28a",
        LIVE,
        Mode::Any,
        |m, c| matches!(process_exited(c), Some((_, Some(_)))) && m.stop_requested.is_none(),
        |m, c, sc| {
            end_process(m, c);
            sc.notify = Some(N::Failed);
            Flow::Go(S::Failed)
        }
    ),
    row!(
        "T28b",
        LIVE,
        Mode::Any,
        |m, c| matches!(process_exited(c), Some((Some(0), None))) && m.stop_requested.is_none(),
        |m, c, _| {
            end_process(m, c);
            Flow::Go(S::Ended)
        }
    ),
    row!(
        "T28c",
        LIVE,
        Mode::Any,
        |m, c| matches!(process_exited(c), Some((Some(code), None)) if code != 0)
            && m.stop_requested.is_none(),
        |m, c, sc| {
            end_process(m, c);
            sc.notify = Some(N::Failed);
            Flow::Go(S::Failed)
        }
    ),
    row!(
        "T28d",
        LIVE,
        Mode::Any,
        |m, c| matches!(process_exited(c), Some((None, None))) && m.stop_requested.is_none(),
        |m, c, sc| {
            end_process(m, c);
            sc.notify = Some(N::Failed);
            Flow::Go(S::Failed)
        }
    ),
    row!(
        "T08",
        &[S::Starting],
        Mode::Any,
        |_, c| matches!(c.event, E::SessionEnded { .. }),
        |m, c, _| {
            if let E::SessionEnded { reason } = c.event {
                m.session_end_reason = Some(reason.clone());
            }
            Flow::Stay
        }
    ),
    row!(
        "T26",
        ST_LIVE_NOT_STARTING,
        Mode::Any,
        |_, c| matches!(c.event, E::SessionEnded { .. }),
        |m, c, _| {
            if let E::SessionEnded { reason } = c.event {
                m.session_end_reason = Some(reason.clone());
            }
            Flow::Stay
        }
    ),
    row!(
        "T33",
        ST_SRW,
        Mode::Activity,
        |m, c| is_hook(c.event) && !matches!(c.event, E::SessionEnded { .. }) && m.hooks_expected,
        |m, c, _| {
            m.mode = SignalMode::Hooks;
            m.rm_start();
            if matches!(c.event, E::SessionStarted { .. }) {
                m.session_started = true;
                Flow::Go(if m.initial_prompt {
                    S::Running
                } else {
                    S::WaitingForMe
                })
            } else {
                Flow::Rescan
            }
        }
    ),
    row!(
        "T33b",
        ST_SRW,
        Mode::Activity,
        |m, c| is_hook(c.event) && !matches!(c.event, E::SessionEnded { .. }) && !m.hooks_expected,
        |_, _, _| Flow::Stay
    ),
];

/// Sections 5.3.2 to 5.3.7 in document order.
pub(crate) static STATE_ROWS: &[Row] = &[
    // ----- 5.3.2 Draft, Ended, Stopped, Failed -----
    row!(
        "T01",
        &[S::Draft],
        Mode::Any,
        |_, c| matches!(
            c.event,
            E::Launched {
                hooks_expected: true,
                ..
            }
        ),
        |m, c, sc| {
            launch_hooks(m, c, sc);
            Flow::Go(S::Starting)
        }
    ),
    row!(
        "T01b",
        &[S::Draft],
        Mode::Any,
        |_, c| matches!(
            c.event,
            E::Launched {
                hooks_expected: false,
                ..
            }
        ),
        |m, c, _| {
            launch_activity(m, c);
            Flow::Go(S::Starting)
        }
    ),
    row!(
        "T52",
        EXITED,
        Mode::Any,
        |_, c| matches!(
            c.event,
            E::Launched {
                hooks_expected: true,
                ..
            }
        ),
        |m, c, sc| {
            m.reset_for_relaunch(c.at);
            launch_hooks(m, c, sc);
            Flow::Go(S::Starting)
        }
    ),
    row!(
        "T52b",
        EXITED,
        Mode::Any,
        |_, c| matches!(
            c.event,
            E::Launched {
                hooks_expected: false,
                ..
            }
        ),
        |m, c, _| {
            m.reset_for_relaunch(c.at);
            launch_activity(m, c);
            Flow::Go(S::Starting)
        }
    ),
    // ----- 5.3.3 Starting -----
    row!(
        "T02",
        &[S::Starting],
        Mode::Hooks,
        |m, c| matches!(c.event, E::SessionStarted { .. }) && m.initial_prompt,
        |m, _, _| {
            m.session_started = true;
            m.rm_start();
            Flow::Go(S::Running)
        }
    ),
    row!(
        "T03",
        &[S::Starting],
        Mode::Hooks,
        |m, c| matches!(c.event, E::SessionStarted { .. }) && !m.initial_prompt,
        |m, _, _| {
            m.session_started = true;
            m.rm_start();
            Flow::Go(S::WaitingForMe)
        }
    ),
    row!(
        "T04",
        &[S::Starting],
        Mode::Hooks,
        |_, c| (matches!(
            c.event,
            E::PromptSubmitted { .. }
                | E::PermissionDenied { .. }
                | E::TurnStopped { .. }
                | E::TurnFailed { .. }
                | E::IdlePrompt
        ) || is_tool(c.event))
            && is_main(c.event),
        |m, _, _| {
            m.rm_start();
            Flow::RunningThen
        }
    ),
    row!(
        "T04b",
        &[S::Starting],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionRequested { .. }),
        |m, _, _| {
            m.rm_start();
            Flow::RunningThen
        }
    ),
    row!(
        "T05",
        &[S::Starting],
        Mode::Hooks,
        |_, c| fired(c, TimerKind::StartupNotice),
        |m, _, sc| {
            m.add_notice(CardNotice::AnswerPromptInTerminal);
            sc.notify = Some(N::AnswerPrompt);
            Flow::Stay
        }
    ),
    row!(
        "T06",
        &[S::Starting],
        Mode::Hooks,
        |m, c| fired(c, TimerKind::Degraded) && !m.terminal_busy,
        |m, _, _| {
            m.mode = SignalMode::Activity;
            m.add_notice(CardNotice::DegradedMode);
            Flow::Go(S::WaitingForMe)
        }
    ),
    row!(
        "T06b",
        &[S::Starting],
        Mode::Hooks,
        |m, c| fired(c, TimerKind::Degraded) && m.terminal_busy,
        |m, c, _| {
            m.mode = SignalMode::Activity;
            m.add_notice(CardNotice::DegradedMode);
            m.running_since = Some(c.at);
            Flow::Go(S::Running)
        }
    ),
    row!(
        "T07",
        &[S::Starting],
        Mode::Activity,
        |_, c| matches!(c.event, E::TerminalBusy),
        |m, c, _| {
            m.running_since = Some(c.at);
            Flow::Go(S::Running)
        }
    ),
    // ----- 5.3.4 Running -----
    row!(
        "T10",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PromptSubmitted { .. }) && is_main(c.event),
        |m, _, _| {
            prompt_started(m);
            Flow::Stay
        }
    ),
    row!(
        "T11",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::ToolStarted { .. }) && is_main(c.event),
        |m, c, _| {
            push_tool(m, c);
            Flow::Stay
        }
    ),
    row!(
        "T12",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::ToolSucceeded { .. }) && is_main(c.event),
        |m, c, _| {
            m.remove_in_flight(tool_use_id(c.event), c.at);
            m.failures = 0;
            Flow::Stay
        }
    ),
    row!(
        "T13",
        &[S::Running],
        Mode::Hooks,
        |m, c| matches!(
            c.event,
            E::ToolFailed {
                is_interrupt: false,
                ..
            }
        ) && is_main(c.event)
            && u64::from(m.failures) + 1 < u64::from(m.config.failure_threshold),
        |m, c, _| {
            count_failure(m, c);
            Flow::Stay
        }
    ),
    row!(
        "T13c",
        &[S::Running],
        Mode::Hooks,
        |m, c| matches!(
            c.event,
            E::ToolFailed {
                is_interrupt: false,
                ..
            }
        ) && is_main(c.event)
            && u64::from(m.failures) + 1 >= u64::from(m.config.failure_threshold),
        |m, c, sc| {
            count_failure(m, c);
            let count = m.failures;
            to_stuck(m, StuckReason::RepeatedToolFailures { count }, sc)
        }
    ),
    row!(
        "T13b",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(
            c.event,
            E::ToolFailed {
                is_interrupt: true,
                ..
            }
        ) && is_main(c.event),
        |m, c, _| {
            m.remove_in_flight(tool_use_id(c.event), c.at);
            Flow::Stay
        }
    ),
    row!(
        "T14",
        &[S::Running],
        Mode::Hooks,
        |m, c| matches!(c.event, E::ToolBatchFinished { .. })
            && is_main(c.event)
            && failures_with_rejected(m, c) < u64::from(m.config.failure_threshold),
        |m, c, _| {
            finish_batch(m, c);
            Flow::Stay
        }
    ),
    row!(
        "T14c",
        &[S::Running],
        Mode::Hooks,
        |m, c| matches!(c.event, E::ToolBatchFinished { .. })
            && is_main(c.event)
            && failures_with_rejected(m, c) >= u64::from(m.config.failure_threshold),
        |m, c, sc| {
            finish_batch(m, c);
            let count = m.failures;
            to_stuck(m, StuckReason::RepeatedToolFailures { count }, sc)
        }
    ),
    row!(
        "T15",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionRequested { .. }),
        |m, c, sc| permission_request(m, c, sc)
    ),
    row!(
        "T16",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionDenied { .. }) && is_main(c.event),
        |m, c, _| {
            m.remove_in_flight(tool_use_id(c.event), c.at);
            if let E::PermissionDenied {
                tool_name, reason, ..
            } = c.event
            {
                m.add_notice(CardNotice::PermissionDenied {
                    tool_name: tool_name.clone(),
                    reason: reason.clone(),
                    at: c.at,
                });
            }
            Flow::Stay
        }
    ),
    row!(
        "T17",
        &[S::Running],
        Mode::Hooks,
        |_, c| stopped_alone(c),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T17b",
        &[S::Running],
        Mode::Hooks,
        |_, c| stopped_with_background(c),
        |m, c, _| {
            m.clear();
            m.background_tasks = background_tasks(c);
            Flow::Stay
        }
    ),
    row!(
        "T18",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::TurnFailed { error } if error == "rate_limit"),
        |m, _, sc| {
            m.clear();
            to_stuck(m, StuckReason::RateLimit, sc)
        }
    ),
    row!(
        "T19",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::TurnFailed { error } if error != "rate_limit"),
        |m, c, sc| {
            m.clear();
            if let E::TurnFailed { error } = c.event {
                m.add_notice(CardNotice::TurnError {
                    error: error.clone(),
                    at: c.at,
                });
            }
            sc.notify = Some(N::WaitingForMe);
            Flow::Go(S::WaitingForMe)
        }
    ),
    row!(
        "T20",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::IdlePrompt),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T21",
        &[S::Running],
        Mode::Hooks,
        |_, c| is_transcript(c.event),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T22",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(
            c.event,
            E::StatusLine | E::TranscriptActivity | E::QuotaAutoResumed
        ),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T23",
        &[S::Running],
        Mode::Hooks,
        |_, c| (matches!(
            c.event,
            E::PromptSubmitted { .. } | E::PermissionDenied { .. }
        ) || is_tool(c.event))
            && is_subagent(c.event),
        |m, c, _| {
            subagent_progress(m, c);
            Flow::Stay
        }
    ),
    row!(
        "T23b",
        &[S::Running],
        Mode::Hooks,
        |_, c| matches!(c.event, E::OtherHook { .. }),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T32",
        ST_RW_STUCK,
        Mode::Hooks,
        |_, c| matches!(c.event, E::SessionStarted { source } if source == "clear"),
        |m, _, _| {
            m.clear();
            m.rm_turn_notices();
            Flow::Go(S::WaitingForMe)
        }
    ),
    row!(
        "T32b",
        ST_RW,
        Mode::Hooks,
        |_, c| matches!(c.event, E::SessionStarted { source } if source != "clear"),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T24",
        &[S::Running],
        Mode::Hooks,
        |_, c| fired(c, TimerKind::Silence),
        |m, _, sc| {
            let since = m.last_signal_at;
            to_stuck(m, StuckReason::Silence { since }, sc)
        }
    ),
    row!(
        "T25",
        &[S::Running],
        Mode::Hooks,
        |_, c| fired(c, TimerKind::ToolTimeout),
        |m, c, sc| {
            let tool_name = m.in_flight.last().map(|t| t.tool_name.clone());
            let since = m.in_flight_since.unwrap_or(c.at);
            to_stuck(m, StuckReason::ToolTimeout { tool_name, since }, sc)
        }
    ),
    row!(
        "T30",
        &[S::Running],
        Mode::Activity,
        |_, c| matches!(c.event, E::TerminalQuiet),
        |m, c, sc| {
            if m.running_since
                .is_some_and(|r| c.at - r >= ACTIVITY_NOTIFY_MIN_RUN_MS)
            {
                sc.notify = Some(N::WaitingForMe);
            }
            Flow::Go(S::WaitingForMe)
        }
    ),
    row!(
        "T34",
        &[S::Running],
        Mode::Activity,
        |_, c| is_transcript(c.event),
        |_, _, sc| {
            sc.notify = Some(N::WaitingForMe);
            Flow::Go(S::WaitingForMe)
        }
    ),
    // ----- 5.3.5 Needs permission -----
    row!(
        "T35",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| matches!(c.event, E::StatusLine)
            && m.permission_at
                .is_none_or(|p| c.at - p >= STATUS_LINE_GUARD_MS),
        |m, c, _| {
            if m.in_flight.is_empty() {
                m.in_flight.push(crate::machine::InFlight {
                    tool_use_id: Some(PLACEHOLDER_TOOL_USE_ID.to_owned()),
                    tool_name: m.permission_tool.clone().unwrap_or_default(),
                });
            }
            m.in_flight_since = Some(c.at);
            m.tool_progress_at = Some(c.at);
            Flow::Go(S::Running)
        }
    ),
    row!(
        "T35b",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| matches!(c.event, E::StatusLine)
            && m.permission_at
                .is_some_and(|p| c.at - p < STATUS_LINE_GUARD_MS),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T36",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| is_transcript(c.event),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T37",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| matches!(
            c.event,
            E::ToolSucceeded { .. } | E::ToolFailed { .. } | E::ToolBatchFinished { .. }
        ) && is_subagent(c.event) == m.permission_subagent,
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T38",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| matches!(c.event, E::ToolStarted { .. })
            && is_subagent(c.event) == m.permission_subagent,
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T39",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| stopped_alone(c),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T39b",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| stopped_with_background(c) && !m.permission_subagent,
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T39c",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| stopped_with_background(c) && m.permission_subagent,
        |m, c, _| {
            // A background agent's dialog is still on screen: the main Stop does not answer it.
            m.background_tasks = background_tasks(c);
            Flow::Stay
        }
    ),
    row!(
        "T40",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionRequested { .. }),
        |m, c, sc| permission_request(m, c, sc)
    ),
    row!(
        "T41",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionDenied { .. }) && is_main(c.event),
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T42",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PromptSubmitted { .. }) && is_main(c.event),
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T43",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| matches!(c.event, E::TurnFailed { .. }),
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T44",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| matches!(
            c.event,
            E::OtherHook { .. }
                | E::IdlePrompt
                | E::QuotaAutoResumed
                | E::SessionStarted { .. }
                | E::TranscriptActivity
        ),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T44b",
        &[S::NeedsPermission],
        Mode::Hooks,
        |m, c| is_tool(c.event) && is_subagent(c.event) != m.permission_subagent,
        |_, _, _| Flow::Stay
    ),
    row!(
        "T44c",
        &[S::NeedsPermission],
        Mode::Hooks,
        |_, c| matches!(
            c.event,
            E::PromptSubmitted { .. } | E::PermissionDenied { .. }
        ) && is_subagent(c.event),
        |_, _, _| Flow::Stay
    ),
    // ----- 5.3.6 Waiting for me -----
    row!(
        "T45",
        &[S::WaitingForMe],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PromptSubmitted { .. }) && is_main(c.event),
        |m, _, _| {
            prompt_started(m);
            Flow::Go(S::Running)
        }
    ),
    row!(
        "T46",
        &[S::WaitingForMe],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionRequested { .. }),
        |m, c, sc| permission_request(m, c, sc)
    ),
    row!(
        "T47",
        &[S::WaitingForMe],
        Mode::Hooks,
        |_, c| matches!(
            c.event,
            E::IdlePrompt
                | E::StatusLine
                | E::PermissionDenied { .. }
                | E::TurnFailed { .. }
                | E::QuotaAutoResumed
                | E::OtherHook { .. }
                | E::TranscriptActivity
        ) || stopped_alone(c)
            || is_tool(c.event)
            || is_transcript(c.event),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T47c",
        &[S::WaitingForMe],
        Mode::Hooks,
        |_, c| stopped_with_background(c),
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T47b",
        &[S::WaitingForMe],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PromptSubmitted { .. }) && is_subagent(c.event),
        |_, _, _| Flow::Stay
    ),
    row!(
        "T31",
        &[S::WaitingForMe],
        Mode::Activity,
        |_, c| matches!(c.event, E::TerminalBusy),
        |m, c, _| {
            m.running_since = Some(c.at);
            Flow::Go(S::Running)
        }
    ),
    // ----- 5.3.7 Stuck -----
    row!(
        "T51",
        &[S::Stuck],
        Mode::Hooks,
        |_, c| stopped_alone(c) || matches!(c.event, E::IdlePrompt),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T51f",
        &[S::Stuck],
        Mode::Hooks,
        |_, c| stopped_with_background(c),
        |_, _, _| Flow::RunningThen
    ),
    row!(
        "T51b",
        &[S::Stuck],
        Mode::Hooks,
        |_, c| matches!(c.event, E::PermissionRequested { .. }),
        |m, c, sc| {
            m.stuck = None;
            permission_request(m, c, sc)
        }
    ),
    row!(
        "T51c",
        &[S::Stuck],
        Mode::Hooks,
        |_, c| is_transcript(c.event),
        |m, _, sc| to_waiting(m, sc)
    ),
    row!(
        "T51e",
        &[S::Stuck],
        Mode::Hooks,
        |_, c| matches!(c.event, E::TurnFailed { .. }),
        |m, _, _| {
            m.stuck = None;
            Flow::RunningThen
        }
    ),
    row!(
        "T49",
        &[S::Stuck],
        Mode::Hooks,
        |m, c| matches!(
            c.event,
            E::ToolStarted { .. } | E::ToolFailed { .. } | E::ToolBatchFinished { .. }
        ) && is_main(c.event)
            && stuck_is(m, reason_repeated),
        |m, c, _| {
            match c.event {
                E::ToolStarted { .. } => push_tool(m, c),
                E::ToolFailed { is_interrupt, .. } => {
                    if *is_interrupt {
                        m.remove_in_flight(tool_use_id(c.event), c.at);
                    } else {
                        count_failure(m, c);
                    }
                }
                _ => finish_batch(m, c),
            }
            m.stuck = Some(StuckReason::RepeatedToolFailures { count: m.failures });
            Flow::Stay
        }
    ),
    row!(
        "T49b",
        &[S::Stuck],
        Mode::Hooks,
        |m, c| matches!(c.event, E::ToolSucceeded { .. } | E::PromptSubmitted { .. })
            && is_main(c.event)
            && stuck_is(m, reason_repeated),
        |m, _, _| {
            m.stuck = None;
            m.failures = 0;
            Flow::RunningThen
        }
    ),
    row!(
        "T50",
        &[S::Stuck],
        Mode::Hooks,
        |m, c| (matches!(c.event, E::PromptSubmitted { .. } | E::QuotaAutoResumed)
            || is_tool(c.event))
            && is_main(c.event)
            && stuck_is(m, reason_rate_limit),
        |m, _, _| {
            m.stuck = None;
            Flow::RunningThen
        }
    ),
    row!(
        "T48",
        &[S::Stuck],
        Mode::Hooks,
        |m, c| (matches!(
            c.event,
            E::PromptSubmitted { .. }
                | E::PermissionDenied { .. }
                | E::SessionStarted { .. }
                | E::QuotaAutoResumed
        ) || is_tool(c.event))
            && is_main(c.event)
            && stuck_is(m, reason_silence_or_tool),
        |m, _, _| {
            m.stuck = None;
            Flow::RunningThen
        }
    ),
    row!(
        "T48b",
        &[S::Stuck],
        Mode::Hooks,
        |m, c| stuck_is(m, reason_silence_or_tool)
            && (matches!(c.event, E::OtherHook { .. })
                || ((matches!(
                    c.event,
                    E::PromptSubmitted { .. } | E::PermissionDenied { .. }
                ) || is_tool(c.event))
                    && is_subagent(c.event))),
        |m, c, _| {
            m.stuck = None;
            subagent_progress(m, c);
            Flow::Go(S::Running)
        }
    ),
    row!(
        "T48c",
        &[S::Stuck],
        Mode::Hooks,
        |m, c| matches!(c.event, E::StatusLine | E::TranscriptActivity)
            && stuck_is(m, reason_silence),
        |m, _, _| {
            m.stuck = None;
            Flow::Go(S::Running)
        }
    ),
];

/// T01, T52 after the reset.
fn launch_hooks(m: &mut SessionMachine, c: &Ctx, sc: &mut Scratch) {
    if let E::Launched { initial_prompt, .. } = c.event {
        m.initial_prompt = *initial_prompt;
    }
    m.mode = SignalMode::Hooks;
    m.hooks_expected = true;
    m.start_timer(TimerKind::StartupNotice, m.config.startup_notice_ms, sc);
    m.start_timer(TimerKind::Degraded, m.config.degraded_after_ms, sc);
}

/// T01b, T52b after the reset.
fn launch_activity(m: &mut SessionMachine, c: &Ctx) {
    if let E::Launched { initial_prompt, .. } = c.event {
        m.initial_prompt = *initial_prompt;
    }
    m.mode = SignalMode::Activity;
    m.hooks_expected = false;
}

/// T11 and the `toolStarted` part of T49.
fn push_tool(m: &mut SessionMachine, c: &Ctx) {
    if let E::ToolStarted {
        tool_use_id,
        tool_name,
        ..
    } = c.event
    {
        m.push_in_flight(tool_use_id.clone(), tool_name.clone(), c.at);
    }
}

/// T23 and T48b: subagent work inside an in-flight tool is progress.
fn subagent_progress(m: &mut SessionMachine, c: &Ctx) {
    if !m.in_flight.is_empty() {
        m.tool_progress_at = Some(c.at);
    }
}

fn find(rows: &'static [Row], m: &SessionMachine, c: &Ctx) -> Option<&'static Row> {
    rows.iter().find(|r| r.applies(m, c))
}

/// Section 5.1 step 2: the global rows, then the state rows; running→ and T33 re-scans.
/// Returns `(row, via)`, or `None` for D0.
pub(crate) fn dispatch(
    m: &mut SessionMachine,
    c: &Ctx,
    sc: &mut Scratch,
) -> Option<(&'static str, Option<&'static str>)> {
    let first = find(GLOBAL_ROWS, m, c).or_else(|| find(STATE_ROWS, m, c))?;
    let mut current = first;
    // A running→ chain is at most two rows in the contract; the bound keeps `step` total.
    for _ in 0..4 {
        match (current.apply)(m, c, sc) {
            Flow::Stay => break,
            Flow::Go(s) => {
                m.set_state(s, c.at);
                break;
            }
            flow @ (Flow::RunningThen | Flow::Rescan) => {
                if matches!(flow, Flow::RunningThen) {
                    m.set_state(S::Running, c.at);
                }
                match find(STATE_ROWS, m, c) {
                    Some(next) => current = next,
                    None => break,
                }
            }
        }
    }
    let via = (current.id != first.id).then_some(first.id);
    Some((current.id, via))
}

/// Every row ID the machine implements, in lookup order.
pub fn implemented_row_ids() -> Vec<&'static str> {
    GLOBAL_ROWS
        .iter()
        .chain(STATE_ROWS.iter())
        .map(|r| r.id)
        .collect()
}
