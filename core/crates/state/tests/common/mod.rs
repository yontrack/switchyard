//! Shared test rig for the independent state-machine suites.
//!
//! Everything here is derived from `docs/contracts/state-machine.md`, never from the
//! implementation. The rig wraps a `SessionMachine`, mirrors the timer slots from the
//! effects it returns (section 1: generation rules), and after **every** step, including
//! the setup steps of a table case and every step of a random sequence, checks the
//! contract's universal statements: the global rows of 5.3.1, bookkeeping B1, the timer
//! rule TM, the notification rule N, the disposition rule and the derived status.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::sync::OnceLock;

pub use switchyard_state::MachineEvent as E;
#[allow(unused_imports)]
pub use switchyard_state::{
    CardNotice, Disposition, Effect, ExitSummary, MachineConfig, MachineInput, NotificationKind,
    SessionMachine, SessionState, SessionStatus, SignalMode, StepOutput, StopRequester,
    StuckReason, TimerKind,
};

pub use NotificationKind as NK;
pub use SessionState as S;

pub const SQ: TimerKind = TimerKind::StartupNotice;
pub const DG: TimerKind = TimerKind::Degraded;
pub const SL: TimerKind = TimerKind::Silence;
pub const TT: TimerKind = TimerKind::ToolTimeout;

pub fn cfg() -> MachineConfig {
    // The defaults of `state-machine.md` section 3 (settings defaults of commands.md).
    MachineConfig {
        silence_ms: 300_000,
        tool_timeout_ms: 900_000,
        failure_threshold: 5,
        startup_notice_ms: 10_000,
        degraded_after_ms: 60_000,
    }
}

// ---- contract row list -------------------------------------------------------------------

/// Every row ID defined in `state-machine.md` section 5.3 (lines that start with `| T`).
pub fn contract_rows() -> &'static BTreeSet<String> {
    static ROWS: OnceLock<BTreeSet<String>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/contracts/state-machine.md");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        text.lines()
            .filter(|l| l.starts_with("| T"))
            .filter_map(|l| l.split('|').nth(1))
            .map(|c| c.trim().to_string())
            .collect()
    })
}

/// The `running→` rows of section 5.3 (their `row` is the second row, they appear as `via`).
pub const RUNNING_ARROW_ROWS: &[&str] = &[
    "T04", "T04b", "T37", "T38", "T39b", "T41", "T42", "T43", "T47c", "T48", "T49b", "T50", "T51e",
    "T51f",
];

/// Section 6, item 1: the rows that may request a notification, and the kind they request.
pub fn notify_kind_of_row(row: &str) -> Option<NotificationKind> {
    Some(match row {
        "T05" => NK::AnswerPrompt,
        "T13c" | "T14c" | "T18" | "T24" | "T25" => NK::Stuck,
        "T15" | "T40" | "T46" | "T51b" => NK::NeedsPermission,
        "T17" | "T19" | "T20" | "T21" | "T30" | "T34" | "T36" | "T39" | "T51" | "T51c" => {
            NK::WaitingForMe
        }
        "T28a" | "T28c" | "T28d" => NK::Failed,
        _ => return None,
    })
}

// ---- inputs ------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum In {
    Ev(E),
    /// A timer fire with the generation the rig last saw a `StartTimer` carry.
    Fire(TimerKind),
    /// A fire with the generation before the current one (stale).
    FireOld(TimerKind),
    /// A fire with a generation that was never issued.
    FireFuture(TimerKind),
}

#[derive(Clone, Debug)]
pub struct Step {
    pub at: i64,
    pub i: In,
}

pub fn ev(at: i64, e: E) -> Step {
    Step { at, i: In::Ev(e) }
}
pub fn fire(at: i64, k: TimerKind) -> Step {
    Step { at, i: In::Fire(k) }
}
pub fn fire_old(at: i64, k: TimerKind) -> Step {
    Step {
        at,
        i: In::FireOld(k),
    }
}
pub fn fire_future(at: i64, k: TimerKind) -> Step {
    Step {
        at,
        i: In::FireFuture(k),
    }
}

pub fn launched(resume: bool, initial_prompt: bool, hooks_expected: bool) -> E {
    E::Launched {
        resume,
        initial_prompt,
        hooks_expected,
    }
}
pub fn ss(source: &str) -> E {
    E::SessionStarted {
        source: source.into(),
    }
}
pub fn prompt() -> E {
    E::PromptSubmitted { subagent: false }
}
pub fn prompt_sub() -> E {
    E::PromptSubmitted { subagent: true }
}
pub fn tool(id: &str, name: &str) -> E {
    E::ToolStarted {
        tool_use_id: Some(id.into()),
        tool_name: name.into(),
        subagent: false,
    }
}
pub fn tool_sub(id: &str, name: &str) -> E {
    E::ToolStarted {
        tool_use_id: Some(id.into()),
        tool_name: name.into(),
        subagent: true,
    }
}
pub fn ok(id: &str) -> E {
    E::ToolSucceeded {
        tool_use_id: Some(id.into()),
        subagent: false,
    }
}
pub fn ok_anon() -> E {
    E::ToolSucceeded {
        tool_use_id: None,
        subagent: false,
    }
}
pub fn ok_sub() -> E {
    E::ToolSucceeded {
        tool_use_id: None,
        subagent: true,
    }
}
pub fn fail(id: Option<&str>) -> E {
    E::ToolFailed {
        tool_use_id: id.map(Into::into),
        is_interrupt: false,
        subagent: false,
    }
}
pub fn fail_int(id: Option<&str>) -> E {
    E::ToolFailed {
        tool_use_id: id.map(Into::into),
        is_interrupt: true,
        subagent: false,
    }
}
pub fn fail_sub() -> E {
    E::ToolFailed {
        tool_use_id: None,
        is_interrupt: false,
        subagent: true,
    }
}
pub fn batch(rejected: u32) -> E {
    E::ToolBatchFinished {
        rejected_calls: rejected,
        subagent: false,
    }
}
pub fn batch_sub(rejected: u32) -> E {
    E::ToolBatchFinished {
        rejected_calls: rejected,
        subagent: true,
    }
}
pub fn perm(tool_name: &str) -> E {
    E::PermissionRequested {
        tool_name: tool_name.into(),
        subagent: false,
    }
}
pub fn perm_sub(tool_name: &str) -> E {
    E::PermissionRequested {
        tool_name: tool_name.into(),
        subagent: true,
    }
}
pub fn denied(tool_name: &str, reason: Option<&str>) -> E {
    E::PermissionDenied {
        tool_name: tool_name.into(),
        tool_use_id: None,
        reason: reason.map(Into::into),
        subagent: false,
    }
}
pub fn denied_sub(tool_name: &str) -> E {
    E::PermissionDenied {
        tool_name: tool_name.into(),
        tool_use_id: None,
        reason: None,
        subagent: true,
    }
}
pub fn turn_stopped() -> E {
    E::TurnStopped {
        background_tasks: 0,
    }
}
/// `turnStopped` with background tasks still in flight (issue #25).
pub fn turn_stopped_with(background_tasks: u32) -> E {
    E::TurnStopped { background_tasks }
}
pub fn turn_failed(error: &str) -> E {
    E::TurnFailed {
        error: error.into(),
    }
}
pub fn idle() -> E {
    E::IdlePrompt
}
pub fn quota() -> E {
    E::QuotaAutoResumed
}
pub fn session_ended(reason: &str) -> E {
    E::SessionEnded {
        reason: reason.into(),
    }
}
pub fn other(name: &str) -> E {
    E::OtherHook {
        name: name.into(),
        subagent: false,
    }
}
pub fn other_sub(name: &str) -> E {
    E::OtherHook {
        name: name.into(),
        subagent: true,
    }
}
pub fn status_line() -> E {
    E::StatusLine
}
pub fn t_rejected(before_run: Option<bool>) -> E {
    E::TranscriptRejected { before_run }
}
pub fn t_interrupted(has_id: bool) -> E {
    E::TranscriptInterrupted {
        has_interrupted_message_id: has_id,
    }
}
pub fn t_activity() -> E {
    E::TranscriptActivity
}
pub fn busy() -> E {
    E::TerminalBusy
}
pub fn quiet() -> E {
    E::TerminalQuiet
}
pub fn stop_req(by: StopRequester) -> E {
    E::StopRequested { by }
}
pub fn exited(code: Option<i32>, signal: Option<i32>) -> E {
    E::ProcessExited { code, signal }
}
pub fn lost() -> E {
    E::ProcessLost
}

/// SIGNAL of section 4: HOOK (E2 to E15), `statusLine`, TRANSCRIPT, `transcriptActivity`.
pub fn is_signal(e: &E) -> bool {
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
            | E::StatusLine
            | E::TranscriptRejected { .. }
            | E::TranscriptInterrupted { .. }
            | E::TranscriptActivity
    )
}

fn is_live(s: SessionState) -> bool {
    matches!(
        s,
        S::Starting | S::Running | S::NeedsPermission | S::WaitingForMe | S::Stuck
    )
}

fn idx(k: TimerKind) -> usize {
    match k {
        TimerKind::StartupNotice => 0,
        TimerKind::Degraded => 1,
        TimerKind::Silence => 2,
        TimerKind::ToolTimeout => 3,
    }
}

// ---- effects as the contract names them --------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx {
    Start(TimerKind, u64),
    Cancel(TimerKind),
    Notify(NotificationKind),
}

pub fn fx_of(e: &Effect) -> Fx {
    match *e {
        Effect::StartTimer {
            timer, after_ms, ..
        } => Fx::Start(timer, after_ms),
        Effect::CancelTimer { timer, .. } => Fx::Cancel(timer),
        Effect::Notify { kind } => Fx::Notify(kind),
    }
}

pub fn notify_of(out: &StepOutput) -> Option<NotificationKind> {
    out.effects.iter().find_map(|e| match e {
        Effect::Notify { kind } => Some(*kind),
        _ => None,
    })
}

// ---- the rig -----------------------------------------------------------------------------

pub struct Rig {
    pub m: SessionMachine,
    pub cfg: MachineConfig,
    armed: [bool; 4],
    gens: [u64; 4],
    restored: bool,
    running_since: Option<i64>,
    stop_requested: Option<StopRequester>,
    session_end_reason: Option<String>,
    hooks_expected: bool,
    pub rows_seen: BTreeSet<String>,
    pub steps: u64,
    /// Every input fed, with the serialised `StepOutput` it produced (determinism checks).
    pub log: Vec<(MachineInput, String)>,
    /// Documented findings the rig tolerated (their table cases name them).
    pub findings: BTreeSet<&'static str>,
}

impl Rig {
    pub fn new(cfg: MachineConfig) -> Self {
        Self::wrap(SessionMachine::new_draft(0, cfg), cfg, false)
    }

    /// A machine rebuilt with `restore` from a persisted status.
    pub fn restored(status: &SessionStatus, cfg: MachineConfig) -> Self {
        let m = SessionMachine::restore(status, cfg);
        let mut r = Self::wrap(m, cfg, is_live(status.state));
        r.stop_requested = status.stop_requested_by;
        // `restore` expects hooks exactly when the persisted mode is hooks.
        r.hooks_expected = status.mode == SignalMode::Hooks;
        r
    }

    fn wrap(m: SessionMachine, cfg: MachineConfig, restored: bool) -> Self {
        Self {
            m,
            cfg,
            armed: [false; 4],
            gens: [0; 4],
            restored,
            running_since: None,
            stop_requested: None,
            session_end_reason: None,
            hooks_expected: true,
            rows_seen: BTreeSet::new(),
            steps: 0,
            log: Vec::new(),
            findings: BTreeSet::new(),
        }
    }

    pub fn status(&self) -> SessionStatus {
        self.m.status()
    }

    pub fn set_config(&mut self, c: MachineConfig) {
        self.cfg = c;
        self.m.set_config(c);
    }

    pub fn run(&mut self, steps: &[Step]) {
        for s in steps {
            self.input(s.at, &s.i);
        }
    }

    pub fn timer_generation(&self, k: TimerKind) -> u64 {
        self.gens[idx(k)]
    }

    pub fn timer_armed(&self, k: TimerKind) -> bool {
        self.armed[idx(k)]
    }

    pub fn input(&mut self, at: i64, i: &In) -> StepOutput {
        let event = match i {
            In::Ev(e) => e.clone(),
            In::Fire(k) => E::TimerFired {
                timer: *k,
                generation: self.gens[idx(*k)],
            },
            In::FireOld(k) => E::TimerFired {
                timer: *k,
                generation: self.gens[idx(*k)].wrapping_sub(1),
            },
            In::FireFuture(k) => E::TimerFired {
                timer: *k,
                generation: self.gens[idx(*k)] + 1,
            },
        };
        self.step_event(at, event)
    }

    pub fn ev(&mut self, at: i64, e: E) -> StepOutput {
        self.step_event(at, e)
    }

    fn step_event(&mut self, at: i64, event: E) -> StepOutput {
        self.steps += 1;
        let before = self.m.status();
        let notices_before = self.m.notices();
        let restored_before = self.restored;
        let live_before = is_live(before.state);
        let ctx = format!(
            "step #{} at={at} {event:?} from {:?}",
            self.steps, before.state
        );
        let bad = |msg: String| {
            panic!("{ctx}: {msg}");
        };

        // Section 1: a fire is current only if its slot is armed and the generation matches.
        let mut armed = self.armed;
        let current = match &event {
            E::TimerFired { timer, generation } => {
                self.armed[idx(*timer)] && self.gens[idx(*timer)] == *generation
            }
            _ => false,
        };
        // B3 (only for a live machine that is not restored).
        if let (true, E::TimerFired { timer, .. }) =
            (current && live_before && !restored_before, &event)
        {
            armed[idx(*timer)] = false;
        }
        let armed_after_b3 = armed;

        let out = self.m.step(MachineInput {
            at,
            event: event.clone(),
        });
        let after = self.m.status();
        let notices_after = self.m.notices();
        self.log.push((
            MachineInput {
                at,
                event: event.clone(),
            },
            serde_json::to_string(&out).expect("StepOutput serialises"),
        ));

        // ---- StepOutput is consistent with the machine ---------------------------------
        if out.previous != before.state {
            bad(format!("previous {:?} != {:?}", out.previous, before.state));
        }
        if out.status != after {
            bad("StepOutput.status differs from status()".into());
        }
        let strip = |s: &SessionStatus| SessionStatus {
            last_signal_at: None,
            ..s.clone()
        };
        let changed = strip(&before) != strip(&after);
        if out.changed != changed {
            bad(format!(
                "changed={} but status {}",
                out.changed,
                if changed { "changed" } else { "did not change" }
            ));
        }
        let signal_changed = before.last_signal_at != after.last_signal_at;
        if out.signal_changed != signal_changed {
            bad(format!(
                "signal_changed={} but lastSignalAt {:?} -> {:?}",
                out.signal_changed, before.last_signal_at, after.last_signal_at
            ));
        }
        if out.notices_changed != (notices_before != notices_after) {
            bad(format!(
                "notices_changed={} but notices {:?} -> {:?}",
                out.notices_changed, notices_before, notices_after
            ));
        }
        // `since` changes only when `state` changes (section 7).
        if after.state != before.state {
            if after.since != at {
                bad(format!("state changed but since={} != at", after.since));
            }
        } else if after.since != before.since {
            if out.via.is_some() && before.state == S::Stuck && after.state == S::Stuck {
                // Finding F-STATE-1 (a stuck card that goes stuck again through a running-arrow row
                // moves `since`), asserted by the table cases, not here.
                self.findings.insert("F-STATE-1");
            } else {
                bad("since changed without a state change".into());
            }
        }

        // ---- effects: order, shape ------------------------------------------------------
        let n_notify = out
            .effects
            .iter()
            .filter(|e| matches!(e, Effect::Notify { .. }))
            .count();
        if n_notify > 1 {
            bad("more than one Notify".into());
        }
        if n_notify == 1 && !matches!(out.effects.last(), Some(Effect::Notify { .. })) {
            bad("Notify is not the last effect".into());
        }
        let timer_idx: Vec<usize> = out
            .effects
            .iter()
            .filter_map(|e| match e {
                Effect::StartTimer { timer, .. } | Effect::CancelTimer { timer, .. } => {
                    Some(idx(*timer))
                }
                Effect::Notify { .. } => None,
            })
            .collect();
        if timer_idx.windows(2).any(|w| w[0] >= w[1]) {
            bad(format!(
                "timer effects not one per kind in TimerKind order: {:?}",
                out.effects
            ));
        }

        // ---- mirror of the timer slots (section 1) ----------------------------------------
        let mut started: [bool; 4] = [false; 4];
        let mut cancelled: [bool; 4] = [false; 4];
        let mut armed_now = armed_after_b3;
        let mut gen_now = self.gens;
        for e in &out.effects {
            match *e {
                Effect::StartTimer {
                    timer,
                    generation,
                    after_ms,
                } => {
                    let k = idx(timer);
                    gen_now[k] += 1;
                    if generation != gen_now[k] {
                        bad(format!(
                            "StartTimer {timer:?} carries generation {generation}, the slot is at {}",
                            gen_now[k]
                        ));
                    }
                    let want = match timer {
                        TimerKind::StartupNotice => self.cfg.startup_notice_ms,
                        TimerKind::Degraded => self.cfg.degraded_after_ms,
                        TimerKind::Silence => self.cfg.silence_ms,
                        TimerKind::ToolTimeout => self.cfg.tool_timeout_ms,
                    };
                    if after_ms != want {
                        bad(format!(
                            "StartTimer {timer:?} after_ms {after_ms}, the setting says {want}"
                        ));
                    }
                    armed_now[k] = true;
                    started[k] = true;
                }
                Effect::CancelTimer { timer, generation } => {
                    let k = idx(timer);
                    if !armed_now[k] {
                        bad(format!("CancelTimer {timer:?} while the slot is not armed"));
                    }
                    gen_now[k] += 1;
                    if generation != gen_now[k] {
                        bad(format!(
                            "CancelTimer {timer:?} carries generation {generation}, the slot is at {} after the increment (errata 15)",
                            gen_now[k]
                        ));
                    }
                    armed_now[k] = false;
                    cancelled[k] = true;
                }
                Effect::Notify { .. } => {}
            }
        }

        // A restored live machine runs no timer rule and reports no effect (errata 15, T29b).
        if restored_before && !out.effects.is_empty() {
            bad(format!(
                "a restored machine returned effects {:?}",
                out.effects
            ));
        }

        // ---- timer rule TM (section 5.1 item 4) ------------------------------------------
        if !restored_before {
            let hooks = after.mode == SignalMode::Hooks;
            let running = after.state == S::Running;
            let in_flight = after.tool_in_flight.is_some();
            let signal = is_signal(&event);
            // StartupNotice, Degraded: only a launch starts them; armed only while starting in hooks mode.
            for k in [idx(SQ), idx(DG)] {
                if started[k] && !matches!(event, E::Launched { .. }) {
                    bad(format!(
                        "timer slot {k} started by a row other than T01/T52"
                    ));
                }
                if armed_now[k] && !(after.state == S::Starting && hooks) {
                    bad(format!(
                        "timer slot {k} still armed in {:?} / {:?}",
                        after.state, after.mode
                    ));
                }
            }
            let silence_must = running && hooks && !in_flight;
            let k = idx(SL);
            if silence_must {
                let expect_start = !armed_after_b3[k] || signal;
                if expect_start != started[k] {
                    bad(format!(
                        "Silence must be armed: expected StartTimer={expect_start} (was armed {}, signal {signal}), got {}",
                        armed_after_b3[k], started[k]
                    ));
                }
            } else if armed_after_b3[k] != cancelled[k] || started[k] {
                bad(format!(
                    "Silence must not be armed: was armed {}, cancelled {}, started {}",
                    armed_after_b3[k], cancelled[k], started[k]
                ));
            }
            let tool_must = running && hooks && in_flight;
            let k = idx(TT);
            if tool_must {
                if !armed_after_b3[k] && !started[k] {
                    bad("ToolTimeout must be armed and was not started".into());
                }
                if cancelled[k] {
                    bad("ToolTimeout cancelled while it must be armed".into());
                }
            } else if armed_after_b3[k] != cancelled[k] || started[k] {
                bad(format!(
                    "ToolTimeout must not be armed: was armed {}, cancelled {}, started {}",
                    armed_after_b3[k], cancelled[k], started[k]
                ));
            }
            // End state of the mirror equals the rule.
            if armed_now[idx(SL)] != silence_must || armed_now[idx(TT)] != tool_must {
                bad("armed slots do not match the TM rule after the step".into());
            }
        }
        self.armed = armed_now;
        self.gens = gen_now;

        // ---- row, disposition, global rows ------------------------------------------------
        if let Some(r) = out.row {
            if !contract_rows().contains(r) {
                bad(format!("row {r} is not defined in the contract"));
            }
            self.rows_seen.insert(r.to_string());
        }
        if let Some(v) = out.via {
            if v != "T33" && !RUNNING_ARROW_ROWS.contains(&v) {
                bad(format!("via {v} is neither T33 nor a running-arrow row"));
            }
            if out.row.is_none() {
                bad("via without row".into());
            }
            self.rows_seen.insert(v.to_string());
        }
        let expected_disp = match out.row {
            Some("T54") => Disposition::Stale,
            None | Some("T29b") | Some("T33b") | Some("T53") | Some("T55") => Disposition::Ignored,
            _ => Disposition::Applied,
        };
        if out.disposition != expected_disp {
            bad(format!(
                "disposition {:?}, section 5.1 item 6 gives {expected_disp:?} for row {:?}",
                out.disposition, out.row
            ));
        }
        if out.row.is_none()
            && (changed
                || notices_before != notices_after
                || !out
                    .effects
                    .iter()
                    .all(|e| !matches!(e, Effect::Notify { .. })))
        {
            bad("D0 changed state or notified".into());
        }

        let is_launch = matches!(event, E::Launched { .. });
        let is_fire = matches!(event, E::TimerFired { .. });
        // Global rows, in the order of table 5.3.1.
        let expected_row: Option<&str> = if live_before && restored_before {
            Some(if matches!(event, E::ProcessLost) {
                "T29"
            } else {
                "T29b"
            })
        } else if live_before && matches!(event, E::ProcessLost) {
            Some("T29")
        } else if is_fire && !current {
            Some("T54")
        } else if !live_before && !is_launch {
            Some("T53")
        } else if live_before && is_launch {
            Some("T55")
        } else if live_before && matches!(event, E::StopRequested { .. }) {
            Some("T27")
        } else if live_before {
            match &event {
                E::ProcessExited { code, signal } => {
                    Some(if self.stop_requested == Some(StopRequester::User) {
                        "T28"
                    } else if self.stop_requested == Some(StopRequester::AppQuit) {
                        "T28e"
                    } else if signal.is_some() {
                        "T28a"
                    } else if *code == Some(0) {
                        "T28b"
                    } else if code.is_some() {
                        "T28c"
                    } else {
                        "T28d"
                    })
                }
                E::SessionEnded { .. } => Some(if before.state == S::Starting {
                    "T08"
                } else {
                    "T26"
                }),
                _ => None,
            }
        } else {
            match &event {
                E::Launched { hooks_expected, .. } => {
                    let fresh = before.state == S::Draft;
                    Some(match (fresh, *hooks_expected) {
                        (true, true) => "T01",
                        (true, false) => "T01b",
                        (false, true) => "T52",
                        (false, false) => "T52b",
                    })
                }
                _ => None,
            }
        };
        if let Some(want) = expected_row
            && out.row != Some(want)
        {
            bad(format!(
                "global-row order of 5.3.1 gives {want}, machine reports {:?}",
                out.row
            ));
        }
        // State results of the global rows.
        match expected_row {
            Some("T29b") | Some("T54") | Some("T53") | Some("T55") | Some("T27") | Some("T08")
            | Some("T26") => {
                if after.state != before.state {
                    bad(format!(
                        "{} must leave the state unchanged",
                        expected_row.unwrap()
                    ));
                }
            }
            Some("T28") | Some("T28b") => {
                if after.state != S::Ended {
                    bad("expected ended".into());
                }
            }
            Some("T29") | Some("T28e") => {
                if after.state != S::Stopped {
                    bad("expected stopped".into());
                }
            }
            Some("T28a") | Some("T28c") | Some("T28d") => {
                if after.state != S::Failed {
                    bad("expected failed".into());
                }
            }
            Some("T01") | Some("T01b") | Some("T52") | Some("T52b") => {
                if after.state != S::Starting {
                    bad("expected starting".into());
                }
                let hooks_expected = matches!(
                    event,
                    E::Launched {
                        hooks_expected: true,
                        ..
                    }
                );
                let want_mode = if hooks_expected {
                    SignalMode::Hooks
                } else {
                    SignalMode::Activity
                };
                if after.mode != want_mode {
                    bad(format!(
                        "mode {:?} after a launch with hooksExpected={hooks_expected}",
                        after.mode
                    ));
                }
                if !hooks_expected && !out.effects.is_empty() {
                    bad("T01b/T52b start no timer".into());
                }
                if hooks_expected
                    && !(out
                        .effects
                        .iter()
                        .filter(|e| {
                            matches!(
                                e,
                                Effect::StartTimer {
                                    timer: TimerKind::StartupNotice | TimerKind::Degraded,
                                    ..
                                }
                            )
                        })
                        .count()
                        == 2)
                {
                    bad("T01/T52 start StartupNotice and Degraded".into());
                }
                if let E::Launched { hooks_expected, .. } = &event {
                    self.hooks_expected = *hooks_expected;
                }
            }
            _ => {}
        }
        // Exit summary of the global exit rows.
        if let (Some(r), Some(exit)) = (expected_row, after.exit.as_ref()) {
            match (r, &event) {
                (
                    "T28" | "T28a" | "T28b" | "T28c" | "T28d" | "T28e",
                    E::ProcessExited { code, signal },
                ) => {
                    let want = ExitSummary {
                        code: *code,
                        signal: *signal,
                        stop_requested_by: self.stop_requested,
                        session_end_reason: self.session_end_reason.clone(),
                        reached_session_start: after.last_signal_at.is_some()
                            || !self.hooks_expected
                            || before.state != SessionState::Starting,
                        at,
                    };
                    if *exit != want {
                        bad(format!("exit {exit:?}, contract gives {want:?}"));
                    }
                }
                ("T29", _) => {
                    let want = ExitSummary {
                        code: None,
                        signal: None,
                        stop_requested_by: self.stop_requested,
                        session_end_reason: Some(
                            self.session_end_reason
                                .clone()
                                .unwrap_or_else(|| "appExited".into()),
                        ),
                        reached_session_start: after.last_signal_at.is_some()
                            || !self.hooks_expected
                            || before.state != SessionState::Starting,
                        at,
                    };
                    if *exit != want {
                        bad(format!("T29 exit {exit:?}, contract gives {want:?}"));
                    }
                }
                _ => {}
            }
        }
        if matches!(
            expected_row,
            Some("T28" | "T28a" | "T28b" | "T28c" | "T28d" | "T28e" | "T29")
        ) {
            if !notices_after.iter().all(|n| {
                !matches!(
                    n,
                    CardNotice::AnswerPromptInTerminal | CardNotice::DegradedMode
                )
            }) {
                bad("rmStart must remove the start-up notices on exit".into());
            }
            if after.tool_in_flight.is_some() || after.stuck_reason.is_some() {
                bad("clear must empty toolInFlight and stuck on exit".into());
            }
        }

        // ---- bookkeeping B1 ---------------------------------------------------------------
        let want_signal = if is_launch && !live_before {
            None
        } else if live_before && !restored_before && is_signal(&event) {
            Some(at)
        } else {
            before.last_signal_at
        };
        if after.last_signal_at != want_signal {
            bad(format!(
                "lastSignalAt {:?}, rule B1 gives {want_signal:?}",
                after.last_signal_at
            ));
        }

        // ---- notification rule N ----------------------------------------------------------
        if out.row == Some("T30") {
            // running_since is tracked below, from the rows that enter running in activity mode.
        }
        let want_notify = out.row.and_then(|r| {
            let kind = notify_kind_of_row(r)?;
            if r == "T30" {
                let since = self.running_since.unwrap_or(i64::MIN / 2);
                if at - since < 30_000 {
                    return None;
                }
            }
            if before.state == after.state && r != "T05" && r != "T40" {
                return None;
            }
            Some(kind)
        });
        if notify_of(&out) != want_notify {
            bad(format!(
                "Notify {:?}, rule N gives {want_notify:?} (row {:?} via {:?})",
                notify_of(&out),
                out.row,
                out.via
            ));
        }

        // ---- derived status (section 7) ----------------------------------------------------
        if after.stuck_reason.is_some() != (after.state == S::Stuck) {
            bad(format!(
                "stuckReason {:?} in state {:?}",
                after.stuck_reason, after.state
            ));
        }
        if after.tool_in_flight.is_some() && !is_live(after.state) {
            bad("toolInFlight outside a live state".into());
        }
        if matches!(after.state, S::NeedsPermission | S::Stuck) && after.mode != SignalMode::Hooks {
            bad("needsPermission and stuck occur only in hooks mode".into());
        }
        let exit_expected = matches!(after.state, S::Ended | S::Stopped | S::Failed);
        if after.exit.is_some() != exit_expected {
            bad(format!(
                "exit {:?} in state {:?} (errata 12)",
                after.exit.is_some(),
                after.state
            ));
        }
        let notice_kinds: Vec<u8> = notices_after
            .iter()
            .map(|n| match n {
                CardNotice::AnswerPromptInTerminal => 0,
                CardNotice::DegradedMode => 1,
                CardNotice::PermissionDenied { .. } => 2,
                CardNotice::TurnError { .. } => 3,
                _ => 9,
            })
            .collect();
        if notice_kinds.windows(2).any(|w| w[0] >= w[1]) || notice_kinds.contains(&9) {
            bad(format!(
                "notices out of the order of section 7 or not machine-owned: {notices_after:?}"
            ));
        }
        if after.state == S::Starting
            && before.state == S::Starting
            && !matches!(event, E::Launched { .. })
        {
            // nothing extra
        }

        // ---- trackers for the next step ---------------------------------------------------
        if after.state == S::Running
            && after.mode == SignalMode::Activity
            && before.state != S::Running
        {
            self.running_since = Some(at);
        }
        match expected_row {
            Some("T27") => {
                // A user's Stop is never replaced by an app quit.
                if let E::StopRequested { by } = &event
                    && self.stop_requested != Some(StopRequester::User)
                {
                    self.stop_requested = Some(*by);
                }
            }
            Some("T08") | Some("T26") => {
                if let E::SessionEnded { reason } = &event {
                    self.session_end_reason = Some(reason.clone());
                }
            }
            Some("T52") | Some("T52b") => {
                self.stop_requested = None;
                self.session_end_reason = None;
            }
            _ => {}
        }
        if matches!(expected_row, Some("T29")) {
            self.restored = false;
        }
        out
    }
}

// ---- setups: states reached only through events ------------------------------------------

pub fn concat(parts: &[Vec<Step>]) -> Vec<Step> {
    parts.iter().flatten().cloned().collect()
}

/// Hooks launch, `Starting`, with or without an initial prompt.
pub fn starting(initial_prompt: bool) -> Vec<Step> {
    vec![ev(0, launched(false, initial_prompt, true))]
}
/// Generic-style launch: no hooks, activity mode, `Starting`.
pub fn starting_activity() -> Vec<Step> {
    vec![ev(0, launched(false, true, false))]
}
/// `Running` since 100, `lastSignalAt` 100, Silence armed.
pub fn running() -> Vec<Step> {
    concat(&[starting(true), vec![ev(100, ss("startup"))]])
}
/// Running with tool `a` (Bash) in flight since 200.
pub fn running_tool() -> Vec<Step> {
    concat(&[running(), vec![ev(200, tool("a", "Bash"))]])
}
/// Running with tool `a` (Bash) since 200 and tool `b` (Read) started at 300.
pub fn running_two_tools() -> Vec<Step> {
    concat(&[running_tool(), vec![ev(300, tool("b", "Read"))]])
}
/// `WaitingForMe` since 100, no initial prompt.
pub fn waiting() -> Vec<Step> {
    concat(&[starting(false), vec![ev(100, ss("startup"))]])
}
/// `NeedsPermission` since 300 (request for Bash by the main agent), no tool in flight.
pub fn needs_permission() -> Vec<Step> {
    concat(&[running(), vec![ev(300, perm("Bash"))]])
}
/// `NeedsPermission` since 300 with tool `a` in flight since 200.
pub fn needs_permission_tool() -> Vec<Step> {
    concat(&[running_tool(), vec![ev(300, perm("Bash"))]])
}
/// `NeedsPermission`, request raised by a subagent.
pub fn needs_permission_sub() -> Vec<Step> {
    concat(&[running(), vec![ev(300, perm_sub("Bash"))]])
}
/// `Stuck(silence)`: the Silence timer fired 300 000 ms after the signal at 100.
pub fn stuck_silence() -> Vec<Step> {
    concat(&[running(), vec![fire(300_100, SL)]])
}
/// `Stuck(toolTimeout)` for tool `a` (Bash) started at 200.
pub fn stuck_tool_timeout() -> Vec<Step> {
    concat(&[running_tool(), vec![fire(900_200, TT)]])
}
/// `Stuck(repeatedToolFailures{count: 5})` after five failed tools, default threshold 5.
pub fn stuck_failures() -> Vec<Step> {
    let mut v = running();
    for i in 0..5 {
        v.push(ev(200 + i, fail(None)));
    }
    v
}
/// `Stuck(rateLimit)`.
pub fn stuck_rate_limit() -> Vec<Step> {
    concat(&[running(), vec![ev(200, turn_failed("rate_limit"))]])
}
/// Degraded: Starting, the degraded timer fires with the terminal quiet: `WaitingForMe`, activity.
pub fn degraded_waiting() -> Vec<Step> {
    concat(&[starting(true), vec![fire(60_000, DG)]])
}
/// Degraded with the terminal busy: `Running`, activity, `running_since` 60 000.
pub fn degraded_running() -> Vec<Step> {
    concat(&[starting(true), vec![ev(10, busy()), fire(60_000, DG)]])
}
/// Activity mode, `Running` since 1000 (T07).
pub fn activity_running() -> Vec<Step> {
    concat(&[starting_activity(), vec![ev(1000, busy())]])
}
/// Activity mode, `WaitingForMe` since 2000 (T30 without notification).
pub fn activity_waiting() -> Vec<Step> {
    concat(&[activity_running(), vec![ev(2000, quiet())]])
}
/// Hooks launch ended by an app stop: `Ended`, exit code 0.
pub fn ended_by_stop() -> Vec<Step> {
    concat(&[
        running(),
        vec![
            ev(500, stop_req(StopRequester::User)),
            ev(600, exited(Some(0), None)),
        ],
    ])
}
/// Hooks launch ended by an app quit: `Stopped` (T28e), exit code 143.
pub fn stopped_by_quit() -> Vec<Step> {
    concat(&[
        running(),
        vec![
            ev(500, stop_req(StopRequester::AppQuit)),
            ev(600, exited(Some(143), None)),
        ],
    ])
}
/// `Failed` after exit code 1 from `Running`.
pub fn failed_code1() -> Vec<Step> {
    concat(&[running(), vec![ev(600, exited(Some(1), None))]])
}
