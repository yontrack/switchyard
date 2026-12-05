//! `SessionMachine`: the evaluation engine (`state-machine.md` sections 1, 3, 5.1, 6, 7).
//!
//! The rows themselves live in `rows.rs`, one per contract ID. This file owns the order in
//! which they are tried, the bookkeeping before them, the timer rule TM and the notification
//! rule N after them. Nothing here reads a clock, a file or a socket.

use crate::machine::{
    Disposition, Effect, InFlight, MachineConfig, MachineInput, StepOutput, TimerSlot,
};
use crate::rows::{self, Ctx, Scratch};
use crate::wire::{
    CardNotice, EpochMs, ExitSummary, MachineEvent, SessionState, SessionStatus, SignalMode,
    StopRequester, StuckReason, TimerKind, ToolInFlight,
};

/// A status line payload this soon after a permission request is not an approval (T35, T35b).
pub const STATUS_LINE_GUARD_MS: i64 = 50;
/// Activity mode notifies Waiting for me only after a run this long (T30).
pub const ACTIVITY_NOTIFY_MIN_RUN_MS: i64 = 30_000;
/// `toolUseId` of the placeholder entry T35 inserts.
pub const PLACEHOLDER_TOOL_USE_ID: &str = "permission-approved";

/// The pure per-session state machine. See the contract for every field.
#[derive(Debug, Clone)]
pub struct SessionMachine {
    pub(crate) state: SessionState,
    pub(crate) since: EpochMs,
    pub(crate) mode: SignalMode,
    pub(crate) restored: bool,
    pub(crate) hooks_expected: bool,
    pub(crate) initial_prompt: bool,
    pub(crate) session_started: bool,
    pub(crate) in_flight: Vec<InFlight>,
    pub(crate) in_flight_since: Option<EpochMs>,
    pub(crate) tool_progress_at: Option<EpochMs>,
    pub(crate) permission_at: Option<EpochMs>,
    pub(crate) permission_subagent: bool,
    pub(crate) permission_tool: Option<String>,
    pub(crate) failures: u32,
    pub(crate) stuck: Option<StuckReason>,
    pub(crate) stop_requested: Option<StopRequester>,
    pub(crate) session_end_reason: Option<String>,
    pub(crate) last_signal_at: Option<EpochMs>,
    pub(crate) running_since: Option<EpochMs>,
    pub(crate) terminal_busy: bool,
    pub(crate) timers: [TimerSlot; 4],
    pub(crate) notices: Vec<CardNotice>,
    pub(crate) exit: Option<ExitSummary>,
    pub(crate) background_agents: u32,
    pub(crate) config: MachineConfig,
}

fn notice_rank(n: &CardNotice) -> u8 {
    match n {
        CardNotice::AnswerPromptInTerminal => 0,
        CardNotice::DegradedMode => 1,
        CardNotice::PermissionDenied { .. } => 2,
        CardNotice::TurnError { .. } => 3,
        // Not machine-owned; never stored here.
        _ => 9,
    }
}

impl SessionMachine {
    /// A new card: state draft, mode Hooks, every other field empty.
    pub fn new_draft(since: EpochMs, config: MachineConfig) -> Self {
        Self {
            state: SessionState::Draft,
            since,
            mode: SignalMode::Hooks,
            restored: false,
            hooks_expected: false,
            initial_prompt: false,
            session_started: false,
            in_flight: Vec::new(),
            in_flight_since: None,
            tool_progress_at: None,
            permission_at: None,
            permission_subagent: false,
            permission_tool: None,
            failures: 0,
            stuck: None,
            stop_requested: None,
            session_end_reason: None,
            last_signal_at: None,
            running_since: None,
            terminal_busy: false,
            timers: [TimerSlot::default(); 4],
            notices: Vec::new(),
            exit: None,
            background_agents: 0,
            config,
        }
    }

    /// Rebuild from the persisted status after an app start. Accepts every state.
    ///
    /// Inactive: behaves like a machine that reached this status. Live: sets `restored`; the
    /// core must feed `processLost` (T29) next. Context that `SessionStatus` does not carry
    /// (in-flight tools, timers, failures, notices) starts empty.
    pub fn restore(status: &SessionStatus, config: MachineConfig) -> Self {
        let mut m = Self::new_draft(status.since, config);
        m.state = status.state;
        m.mode = status.mode;
        m.hooks_expected = status.mode == SignalMode::Hooks;
        m.stuck = status.stuck_reason.clone();
        m.last_signal_at = status.last_signal_at;
        m.stop_requested = status.stop_requested_by;
        m.session_end_reason = status
            .exit
            .as_ref()
            .and_then(|e| e.session_end_reason.clone());
        m.exit = status.exit.clone();
        m.background_agents = status.background_agents;
        m.restored = status.state.is_live();
        m
    }

    /// Affects timers started afterwards.
    pub fn set_config(&mut self, config: MachineConfig) {
        self.config = config;
    }

    /// The wire status (`commands.md` section 3).
    pub fn status(&self) -> SessionStatus {
        SessionStatus {
            state: self.state,
            since: self.since,
            tool_in_flight: self.in_flight.last().map(|t| ToolInFlight {
                tool_name: Some(t.tool_name.clone()),
                since: self.in_flight_since.unwrap_or(self.since),
            }),
            stuck_reason: self.stuck.clone(),
            mode: self.mode,
            last_signal_at: self.last_signal_at,
            stop_requested_by: self.stop_requested,
            exit: self.exit.clone(),
            background_agents: if self.state == SessionState::Running {
                self.background_agents
            } else {
                0
            },
        }
    }

    /// Machine-owned notices, in the order of section 7.
    pub fn notices(&self) -> Vec<CardNotice> {
        self.notices.clone()
    }

    // ----- helpers used by the rows -----

    pub(crate) fn set_state(&mut self, new: SessionState, at: EpochMs) {
        if new != self.state {
            self.state = new;
            self.since = at;
        }
    }

    /// **clear** (section 5.2).
    pub(crate) fn clear(&mut self) {
        self.in_flight.clear();
        self.in_flight_since = None;
        self.tool_progress_at = None;
        self.failures = 0;
        self.stuck = None;
        self.background_agents = 0;
    }

    pub(crate) fn add_notice(&mut self, notice: CardNotice) {
        let rank = notice_rank(&notice);
        self.notices.retain(|n| notice_rank(n) != rank);
        self.notices.push(notice);
        self.notices.sort_by_key(notice_rank);
    }

    pub(crate) fn remove_notice_rank(&mut self, rank: u8) {
        self.notices.retain(|n| notice_rank(n) != rank);
    }

    /// **rmStart**.
    pub(crate) fn rm_start(&mut self) {
        self.remove_notice_rank(0);
        self.remove_notice_rank(1);
    }

    /// −`permissionDenied`, −`turnError`.
    pub(crate) fn rm_turn_notices(&mut self) {
        self.remove_notice_rank(2);
        self.remove_notice_rank(3);
    }

    /// **remove id** (section 5.2).
    pub(crate) fn remove_in_flight(&mut self, id: Option<&str>, at: EpochMs) {
        if self.in_flight.is_empty() {
            return;
        }
        let by_id = id.and_then(|id| {
            self.in_flight
                .iter()
                .position(|t| t.tool_use_id.as_deref() == Some(id))
        });
        let idx = by_id.or_else(|| {
            self.in_flight
                .iter()
                .position(|t| t.tool_use_id.as_deref() == Some(PLACEHOLDER_TOOL_USE_ID))
        });
        self.in_flight.remove(idx.unwrap_or(0));
        if self.in_flight.is_empty() {
            self.in_flight_since = None;
            self.tool_progress_at = None;
        } else {
            self.tool_progress_at = Some(at);
        }
    }

    pub(crate) fn push_in_flight(&mut self, id: Option<String>, name: String, at: EpochMs) {
        if self.in_flight.is_empty() {
            self.in_flight_since = Some(at);
        }
        self.in_flight.push(InFlight {
            tool_use_id: id,
            tool_name: name,
        });
        self.tool_progress_at = Some(at);
    }

    /// The `permission_*` context of T15, T40, T46 and T51b.
    pub(crate) fn enter_permission(&mut self, at: EpochMs, tool: &str, subagent: bool) {
        self.permission_at = Some(at);
        self.permission_subagent = subagent;
        self.permission_tool = Some(tool.to_owned());
    }

    /// A reset for T52 and T52b: every field except `config` and the timer generations.
    pub(crate) fn reset_for_relaunch(&mut self, at: EpochMs) {
        let mut fresh = Self::new_draft(at, self.config);
        for (slot, old) in fresh.timers.iter_mut().zip(self.timers.iter()) {
            slot.generation = old.generation;
        }
        *self = fresh;
    }

    pub(crate) fn start_timer(&mut self, kind: TimerKind, after_ms: u64, sc: &mut Scratch) {
        let slot = &mut self.timers[kind.index()];
        slot.generation += 1;
        slot.armed = true;
        sc.effects.push(Effect::StartTimer {
            timer: kind,
            generation: slot.generation,
            after_ms,
        });
    }

    pub(crate) fn cancel_timer(&mut self, kind: TimerKind, sc: &mut Scratch) {
        let slot = &mut self.timers[kind.index()];
        slot.generation += 1;
        slot.armed = false;
        // `CancelTimer` carries the slot's new generation (after the increment); see contract
        // errata 15.
        sc.effects.push(Effect::CancelTimer {
            timer: kind,
            generation: slot.generation,
        });
    }

    // ----- the step -----

    /// Apply one input. Total: every (state, mode, event) has exactly one result.
    pub fn step(&mut self, input: MachineInput) -> StepOutput {
        let MachineInput { at, event } = input;
        let prev_status = self.status();
        let prev_state = self.state;
        let prev_since = self.since;
        let prev_notices = self.notices.clone();
        let prev_progress = self.tool_progress_at;
        let prev_signal = self.last_signal_at;

        // Currentness is decided before B3 clears the slot's `armed` flag.
        let fire_current = match &event {
            MachineEvent::TimerFired { timer, generation } => {
                let slot = self.timers[timer.index()];
                slot.armed && slot.generation == *generation
            }
            _ => false,
        };

        // 1. Bookkeeping.
        if self.state.is_live() && !self.restored {
            if rows::is_signal(&event) {
                self.last_signal_at = Some(at);
            }
            match &event {
                MachineEvent::TerminalBusy => self.terminal_busy = true,
                MachineEvent::TerminalQuiet => self.terminal_busy = false,
                MachineEvent::TimerFired { timer, .. } if fire_current => {
                    self.timers[timer.index()].armed = false;
                }
                _ => {}
            }
        }

        // 2. Rows, 3. D0.
        let ctx = Ctx {
            at,
            event: &event,
            fire_current,
        };
        let mut sc = Scratch::default();
        let found = rows::dispatch(self, &ctx, &mut sc);
        let (row, via) = match found {
            Some((row, via)) => (Some(row), via),
            None => (None, None),
        };

        // A running-arrow row that ends in the starting state keeps `since` (errata 23).
        if self.state == prev_state {
            self.since = prev_since;
        }

        // 4. Timer rule TM. A restored machine only waits for `processLost`.
        if !self.restored {
            self.apply_timer_rule(&event, prev_progress, &mut sc);
        }
        // Timer effects in TimerKind order.
        let mut effects = std::mem::take(&mut sc.effects);
        effects.sort_by_key(|e| match e {
            Effect::StartTimer { timer, .. } | Effect::CancelTimer { timer, .. } => timer.index(),
            Effect::Notify { .. } => usize::MAX,
        });

        // 5. Notification rule N.
        if let Some(kind) = sc.notify {
            let exempt = matches!(row, Some("T05") | Some("T40"));
            if self.state != prev_state || exempt {
                effects.push(Effect::Notify { kind });
            }
        }

        // 6. Disposition.
        let disposition = match row {
            Some("T54") => Disposition::Stale,
            None | Some("T29b") | Some("T33b") | Some("T53") | Some("T55") => Disposition::Ignored,
            Some(_) => Disposition::Applied,
        };

        let status = self.status();
        let mut a = prev_status;
        let mut b = status.clone();
        a.last_signal_at = None;
        b.last_signal_at = None;
        StepOutput {
            changed: a != b,
            signal_changed: self.last_signal_at != prev_signal,
            previous: prev_state,
            status,
            notices_changed: self.notices != prev_notices,
            effects,
            disposition,
            row,
            via,
        }
    }

    fn apply_timer_rule(
        &mut self,
        event: &MachineEvent,
        prev_progress: Option<EpochMs>,
        sc: &mut Scratch,
    ) {
        let hooks_starting = self.state == SessionState::Starting && self.mode == SignalMode::Hooks;
        for kind in [TimerKind::StartupNotice, TimerKind::Degraded] {
            if self.timers[kind.index()].armed && !hooks_starting {
                self.cancel_timer(kind, sc);
            }
        }
        let running_hooks = self.state == SessionState::Running && self.mode == SignalMode::Hooks;

        let silence_wanted = running_hooks && self.in_flight.is_empty();
        let armed = self.timers[TimerKind::Silence.index()].armed;
        if silence_wanted {
            if !armed || rows::is_signal(event) {
                self.start_timer(TimerKind::Silence, self.config.silence_ms, sc);
            }
        } else if armed {
            self.cancel_timer(TimerKind::Silence, sc);
        }

        let tool_wanted = running_hooks && !self.in_flight.is_empty();
        let armed = self.timers[TimerKind::ToolTimeout.index()].armed;
        if tool_wanted {
            if !armed || self.tool_progress_at != prev_progress {
                self.start_timer(TimerKind::ToolTimeout, self.config.tool_timeout_ms, sc);
            }
        } else if armed {
            self.cancel_timer(TimerKind::ToolTimeout, sc);
        }
    }
}
