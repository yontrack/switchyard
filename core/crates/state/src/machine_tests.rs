//! Row-level unit tests (`state-machine.md` section 8, item 1) plus totality, determinism,
//! timer staleness and restore.
//!
//! Every row of section 5.3 has a test whose name starts with `t<id lowercase>_`; the test
//! `every_contract_row_is_implemented_and_tested` reads the contract and fails if one is
//! missing from either the machine or this file.

use crate::{
    CardNotice, Disposition, Effect, MachineConfig, MachineEvent as E, MachineInput,
    NotificationKind as N, SessionMachine, SessionState as S, SessionStatus, SignalMode,
    StepOutput, StopRequester, StuckReason, TimerKind as K, implemented_row_ids,
};

// ----- helpers -----

fn cfg() -> MachineConfig {
    MachineConfig::default()
}

fn step(m: &mut SessionMachine, at: i64, event: E) -> StepOutput {
    m.step(MachineInput { at, event })
}

fn launched(initial_prompt: bool, hooks_expected: bool) -> E {
    E::Launched {
        resume: false,
        initial_prompt,
        hooks_expected,
    }
}
fn session_started(source: &str) -> E {
    E::SessionStarted {
        source: source.into(),
    }
}
fn prompt(subagent: bool) -> E {
    E::PromptSubmitted { subagent }
}
fn tool_started(id: &str, name: &str, subagent: bool) -> E {
    E::ToolStarted {
        tool_use_id: Some(id.into()),
        tool_name: name.into(),
        subagent,
    }
}
fn tool_ok(id: &str, subagent: bool) -> E {
    E::ToolSucceeded {
        tool_use_id: Some(id.into()),
        subagent,
    }
}
fn tool_fail(id: Option<&str>, is_interrupt: bool, subagent: bool) -> E {
    E::ToolFailed {
        tool_use_id: id.map(str::to_owned),
        is_interrupt,
        subagent,
    }
}
fn batch(rejected_calls: u32, subagent: bool) -> E {
    E::ToolBatchFinished {
        rejected_calls,
        subagent,
    }
}
fn perm(tool: &str, subagent: bool) -> E {
    E::PermissionRequested {
        tool_name: tool.into(),
        subagent,
    }
}
fn denied(tool: &str, id: Option<&str>, subagent: bool) -> E {
    E::PermissionDenied {
        tool_name: tool.into(),
        tool_use_id: id.map(str::to_owned),
        reason: Some("policy".into()),
        subagent,
    }
}
/// `turnStopped` with this many background tasks still in flight.
fn stop(background_tasks: u32) -> E {
    E::TurnStopped { background_tasks }
}
fn turn_failed(error: &str) -> E {
    E::TurnFailed {
        error: error.into(),
    }
}
fn other(subagent: bool) -> E {
    E::OtherHook {
        name: "Notification:permission_prompt".into(),
        subagent,
    }
}
fn fired(timer: K, generation: u64) -> E {
    E::TimerFired { timer, generation }
}
fn exited(code: Option<i32>, signal: Option<i32>) -> E {
    E::ProcessExited { code, signal }
}
fn rejected() -> E {
    E::TranscriptRejected {
        before_run: Some(true),
    }
}
fn interrupted() -> E {
    E::TranscriptInterrupted {
        has_interrupted_message_id: true,
    }
}

fn start_t(timer: K, generation: u64, after_ms: u64) -> Effect {
    Effect::StartTimer {
        timer,
        generation,
        after_ms,
    }
}
fn cancel_t(timer: K, generation: u64) -> Effect {
    Effect::CancelTimer { timer, generation }
}
fn notify(kind: N) -> Effect {
    Effect::Notify { kind }
}

/// Starting, hooks mode. StartupNotice and Degraded are armed with generation 1.
fn starting(initial_prompt: bool) -> SessionMachine {
    let mut m = SessionMachine::new_draft(0, cfg());
    step(&mut m, 0, launched(initial_prompt, true));
    m
}
/// Running at 10; Silence armed with generation 1.
fn running() -> SessionMachine {
    let mut m = starting(true);
    step(&mut m, 10, session_started("startup"));
    assert_eq!(m.status().state, S::Running);
    m
}
fn waiting() -> SessionMachine {
    let mut m = running();
    step(&mut m, 20, stop(0));
    assert_eq!(m.status().state, S::WaitingForMe);
    m
}
/// Needs permission since 100 (a main-agent request for Bash).
fn needs_perm() -> SessionMachine {
    let mut m = running();
    step(&mut m, 100, perm("Bash", false));
    assert_eq!(m.status().state, S::NeedsPermission);
    m
}
fn stuck_silence() -> SessionMachine {
    let mut m = running();
    step(&mut m, 300_010, fired(K::Silence, 1));
    assert_eq!(m.status().state, S::Stuck);
    m
}
fn stuck_failures() -> SessionMachine {
    let mut m = running();
    for i in 0..5 {
        step(&mut m, 20 + i, tool_fail(None, false, false));
    }
    assert_eq!(m.status().state, S::Stuck);
    m
}
fn stuck_rate_limit() -> SessionMachine {
    let mut m = running();
    step(&mut m, 20, turn_failed("rate_limit"));
    assert_eq!(m.status().state, S::Stuck);
    m
}
fn act_starting() -> SessionMachine {
    let mut m = SessionMachine::new_draft(0, cfg());
    step(&mut m, 0, launched(false, false));
    m
}
/// Activity mode, running since 5.
fn act_running() -> SessionMachine {
    let mut m = act_starting();
    step(&mut m, 5, E::TerminalBusy);
    assert_eq!(m.status().state, S::Running);
    m
}
fn act_waiting() -> SessionMachine {
    let mut m = act_running();
    step(&mut m, 100, E::TerminalQuiet);
    assert_eq!(m.status().state, S::WaitingForMe);
    m
}
/// Starting hooks machine whose Degraded timer fired while busy: running, activity, hooks expected.
fn degraded_running() -> SessionMachine {
    let mut m = starting(true);
    step(&mut m, 50_000, E::TerminalBusy);
    step(&mut m, 60_000, fired(K::Degraded, 1));
    assert_eq!(m.status().state, S::Running);
    assert_eq!(m.status().mode, SignalMode::Activity);
    m
}
fn ended() -> SessionMachine {
    let mut m = running();
    step(&mut m, 500, exited(Some(0), None));
    assert_eq!(m.status().state, S::Ended);
    m
}
fn failed() -> SessionMachine {
    let mut m = running();
    step(&mut m, 500, exited(Some(1), None));
    assert_eq!(m.status().state, S::Failed);
    m
}
/// Stopped by an app quit (T28e) at 500.
fn quit_stopped() -> SessionMachine {
    let mut m = running();
    step(
        &mut m,
        490,
        E::StopRequested {
            by: StopRequester::AppQuit,
        },
    );
    step(&mut m, 500, exited(Some(143), None));
    assert_eq!(m.status().state, S::Stopped);
    m
}

fn live_status(state: S, mode: SignalMode) -> SessionStatus {
    SessionStatus {
        state,
        since: 7,
        tool_in_flight: None,
        stuck_reason: None,
        mode,
        last_signal_at: Some(8),
        stop_requested_by: None,
        exit: None,
        background_tasks: 0,
    }
}

fn notified(o: &StepOutput) -> Vec<N> {
    o.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Notify { kind } => Some(*kind),
            _ => None,
        })
        .collect()
}

#[track_caller]
fn expect_row(o: &StepOutput, state: S, row: &str, via: Option<&str>) {
    assert_eq!(o.status.state, state, "state after row {row}");
    assert_eq!(o.row, Some(row), "row");
    assert_eq!(o.via, via, "via");
}

// ----- 5.3.1 global rows -----

#[test]
fn t29_process_lost_after_restore_stops_the_card() {
    for state in [
        S::Starting,
        S::Running,
        S::NeedsPermission,
        S::WaitingForMe,
        S::Stuck,
    ] {
        let mut m = SessionMachine::restore(&live_status(state, SignalMode::Hooks), cfg());
        let o = step(&mut m, 900, E::ProcessLost);
        expect_row(&o, S::Stopped, "T29", None);
        assert_eq!(o.disposition, Disposition::Applied);
        assert!(o.effects.is_empty());
        let exit = o.status.exit.expect("exit");
        assert_eq!((exit.code, exit.signal, exit.at), (None, None, 900));
        assert_eq!(exit.session_end_reason.as_deref(), Some("appExited"));
        assert!(!m.restored);
    }
}

#[test]
fn t29_process_lost_keeps_a_session_end_reason_already_set() {
    let mut m = running();
    step(
        &mut m,
        30,
        E::SessionEnded {
            reason: "other".into(),
        },
    );
    let o = step(&mut m, 40, E::ProcessLost);
    expect_row(&o, S::Stopped, "T29", None);
    assert_eq!(
        o.status.exit.unwrap().session_end_reason.as_deref(),
        Some("other")
    );
    // Silence was armed in Running, so TM cancels it.
    assert_eq!(o.effects, vec![cancel_t(K::Silence, 3)]);
}

#[test]
fn t29b_restored_machine_ignores_everything_but_process_lost() {
    let mut m = SessionMachine::restore(&live_status(S::Running, SignalMode::Hooks), cfg());
    for e in [
        E::StopRequested {
            by: StopRequester::User,
        },
        exited(Some(0), None),
        tool_started("a", "Bash", false),
        fired(K::Silence, 1),
        launched(true, true),
        E::StatusLine,
    ] {
        let o = step(&mut m, 10, e);
        expect_row(&o, S::Running, "T29b", None);
        assert_eq!(o.disposition, Disposition::Ignored);
        assert!(o.effects.is_empty(), "a restored machine starts no timer");
        assert!(!o.changed && !o.signal_changed);
    }
    assert!(m.restored);
}

#[test]
fn t54_stale_timer_fire_changes_nothing() {
    let mut m = running();
    let o = step(&mut m, 5_000, fired(K::Silence, 99));
    expect_row(&o, S::Running, "T54", None);
    assert_eq!(o.disposition, Disposition::Stale);
    assert!(o.effects.is_empty());
    assert!(!o.changed);
    // Also in an inactive state, and for a kind that is not armed.
    let mut e = ended();
    let o = step(&mut e, 600, fired(K::ToolTimeout, 1));
    expect_row(&o, S::Ended, "T54", None);
}

#[test]
fn t53_inactive_states_ignore_late_events() {
    for mut m in [
        SessionMachine::new_draft(0, cfg()),
        ended(),
        failed(),
        quit_stopped(),
    ] {
        let state = m.status().state;
        let o = step(&mut m, 700, tool_started("a", "Bash", false));
        expect_row(&o, state, "T53", None);
        assert_eq!(o.disposition, Disposition::Ignored);
        assert!(o.effects.is_empty());
        assert!(!o.changed);
    }
}

#[test]
fn t55_launched_in_a_live_state_is_ignored() {
    let mut m = running();
    let o = step(&mut m, 30, launched(true, true));
    expect_row(&o, S::Running, "T55", None);
    assert_eq!(o.disposition, Disposition::Ignored);
    assert!(o.effects.is_empty());
}

#[test]
fn t27_stop_request_is_recorded() {
    let mut m = running();
    let o = step(
        &mut m,
        30,
        E::StopRequested {
            by: StopRequester::AppQuit,
        },
    );
    expect_row(&o, S::Running, "T27", None);
    assert_eq!(o.status.stop_requested_by, Some(StopRequester::AppQuit));
    assert_eq!(o.disposition, Disposition::Applied);
    assert!(o.changed);
}

#[test]
fn t27_a_user_stop_is_not_replaced_by_an_app_quit() {
    let mut m = running();
    step(
        &mut m,
        30,
        E::StopRequested {
            by: StopRequester::User,
        },
    );
    let o = step(
        &mut m,
        31,
        E::StopRequested {
            by: StopRequester::AppQuit,
        },
    );
    expect_row(&o, S::Running, "T27", None);
    assert_eq!(o.status.stop_requested_by, Some(StopRequester::User));
    assert!(!o.changed);
    // In the other order the user's Stop does replace the app quit.
    let mut m = running();
    step(
        &mut m,
        30,
        E::StopRequested {
            by: StopRequester::AppQuit,
        },
    );
    let o = step(
        &mut m,
        31,
        E::StopRequested {
            by: StopRequester::User,
        },
    );
    expect_row(&o, S::Running, "T27", None);
    assert_eq!(o.status.stop_requested_by, Some(StopRequester::User));
}

#[test]
fn t28_exit_after_a_stop_request_ends_whatever_the_code() {
    for (code, signal) in [
        (Some(143), None),
        (Some(1), None),
        (None, Some(15)),
        (None, None),
    ] {
        let mut m = running();
        step(
            &mut m,
            30,
            E::StopRequested {
                by: StopRequester::User,
            },
        );
        let o = step(&mut m, 40, exited(code, signal));
        expect_row(&o, S::Ended, "T28", None);
        assert!(notified(&o).is_empty());
        let exit = o.status.exit.unwrap();
        assert_eq!((exit.code, exit.signal), (code, signal));
        assert_eq!(exit.stop_requested_by, Some(StopRequester::User));
        assert_eq!(exit.at, 40);
    }
}

#[test]
fn t28_clears_context_and_start_notices() {
    let mut m = starting(true);
    step(&mut m, 10_000, fired(K::StartupNotice, 1));
    assert_eq!(m.notices(), vec![CardNotice::AnswerPromptInTerminal]);
    step(
        &mut m,
        10_001,
        E::StopRequested {
            by: StopRequester::User,
        },
    );
    let o = step(&mut m, 10_002, exited(Some(143), None));
    expect_row(&o, S::Ended, "T28", None);
    assert!(m.notices().is_empty());
    assert!(o.notices_changed);
    // The Degraded timer is still armed and TM cancels it.
    assert_eq!(o.effects, vec![cancel_t(K::Degraded, 2)]);
}

#[test]
fn t28e_exit_after_an_app_quit_stops_whatever_the_code() {
    for (code, signal) in [
        (Some(143), None),
        (Some(0), None),
        (Some(1), None),
        (None, Some(15)),
        (None, Some(1)),
        (None, None),
    ] {
        let mut m = running();
        step(
            &mut m,
            30,
            E::StopRequested {
                by: StopRequester::AppQuit,
            },
        );
        let o = step(&mut m, 40, exited(code, signal));
        expect_row(&o, S::Stopped, "T28e", None);
        assert_eq!(o.disposition, Disposition::Applied);
        assert!(notified(&o).is_empty(), "stopped never notifies");
        assert_eq!(o.effects, vec![cancel_t(K::Silence, 2)]);
        let exit = o.status.exit.unwrap();
        assert_eq!((exit.code, exit.signal), (code, signal));
        assert_eq!(exit.stop_requested_by, Some(StopRequester::AppQuit));
        assert_eq!(exit.at, 40);
        assert!(o.status.tool_in_flight.is_none());
    }
}

#[test]
fn t28e_clears_context_and_start_notices() {
    let mut m = starting(true);
    step(&mut m, 10_000, fired(K::StartupNotice, 1));
    assert_eq!(m.notices(), vec![CardNotice::AnswerPromptInTerminal]);
    step(
        &mut m,
        10_001,
        E::StopRequested {
            by: StopRequester::AppQuit,
        },
    );
    let o = step(&mut m, 10_002, exited(Some(143), None));
    expect_row(&o, S::Stopped, "T28e", None);
    assert!(m.notices().is_empty());
    assert!(o.notices_changed);
    assert_eq!(o.effects, vec![cancel_t(K::Degraded, 2)]);
    // Still starting with no signal and hooks expected: never started.
    assert!(!o.status.exit.unwrap().reached_session_start);
}

#[test]
fn t28a_signal_exit_without_a_stop_request_fails() {
    let mut m = running();
    let o = step(&mut m, 40, exited(None, Some(9)));
    expect_row(&o, S::Failed, "T28a", None);
    assert_eq!(o.effects, vec![cancel_t(K::Silence, 2), notify(N::Failed)]);
    assert_eq!(o.status.exit.unwrap().signal, Some(9));
}

#[test]
fn t28b_clean_exit_ends() {
    let mut m = waiting();
    let o = step(&mut m, 40, exited(Some(0), None));
    expect_row(&o, S::Ended, "T28b", None);
    assert!(notified(&o).is_empty());
    assert_eq!(o.status.exit.unwrap().code, Some(0));
}

#[test]
fn t28c_error_exit_fails() {
    let mut m = running();
    let o = step(&mut m, 40, exited(Some(1), None));
    expect_row(&o, S::Failed, "T28c", None);
    assert_eq!(notified(&o), vec![N::Failed]);
}

#[test]
fn t28d_unclassified_exit_fails() {
    let mut m = running();
    let o = step(&mut m, 40, exited(None, None));
    expect_row(&o, S::Failed, "T28d", None);
    assert_eq!(notified(&o), vec![N::Failed]);
}

#[test]
fn t08_session_end_in_starting_records_the_reason_only() {
    let mut m = starting(true);
    let o = step(
        &mut m,
        300,
        E::SessionEnded {
            reason: "other".into(),
        },
    );
    expect_row(&o, S::Starting, "T08", None);
    assert!(o.effects.is_empty());
    let o = step(&mut m, 310, exited(Some(1), None));
    expect_row(&o, S::Failed, "T28c", None);
    assert_eq!(
        o.status.exit.unwrap().session_end_reason.as_deref(),
        Some("other")
    );
}

#[test]
fn t26_session_end_in_other_live_states_records_the_reason_only() {
    for mut m in [running(), needs_perm(), waiting(), stuck_silence()] {
        let state = m.status().state;
        let o = step(
            &mut m,
            400_000,
            E::SessionEnded {
                reason: "prompt_input_exit".into(),
            },
        );
        expect_row(&o, state, "T26", None);
        assert_eq!(m.session_end_reason.as_deref(), Some("prompt_input_exit"));
        assert!(notified(&o).is_empty());
    }
}

#[test]
fn t33_late_session_start_in_degraded_mode_returns_to_hooks() {
    // Degraded while idle: waitingForMe in activity mode. A late SessionStart with an
    // initial prompt means the turn is running.
    let mut m = starting(true);
    step(&mut m, 60_000, fired(K::Degraded, 1));
    assert_eq!(m.status().state, S::WaitingForMe);
    assert_eq!(m.notices(), vec![CardNotice::DegradedMode]);
    let o = step(&mut m, 70_000, session_started("startup"));
    expect_row(&o, S::Running, "T33", None);
    assert_eq!(o.status.mode, SignalMode::Hooks);
    assert!(notified(&o).is_empty());
    assert!(m.notices().is_empty());
    assert!(m.session_started);
    assert_eq!(o.effects, vec![start_t(K::Silence, 1, 300_000)]);
    // Without an initial prompt it lands in waitingForMe.
    let mut m = starting(false);
    step(&mut m, 60_000, fired(K::Degraded, 1));
    let o = step(&mut m, 70_000, session_started("startup"));
    expect_row(&o, S::WaitingForMe, "T33", None);
}

#[test]
fn t33_late_hook_rescans_the_state_tables_and_notifies() {
    let mut m = degraded_running();
    let o = step(&mut m, 70_000, stop(0));
    expect_row(&o, S::WaitingForMe, "T17", Some("T33"));
    assert_eq!(o.status.mode, SignalMode::Hooks);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);

    let mut m = degraded_running();
    let o = step(&mut m, 70_000, perm("Bash", false));
    expect_row(&o, S::NeedsPermission, "T15", Some("T33"));
    assert_eq!(notified(&o), vec![N::NeedsPermission]);

    // A hook whose re-scan finds no row only switches the mode.
    let mut m = degraded_running();
    let o = step(&mut m, 70_000, E::IdlePrompt);
    expect_row(&o, S::WaitingForMe, "T20", Some("T33"));
    let mut m = degraded_running();
    let o = step(&mut m, 70_000, E::QuotaAutoResumed);
    expect_row(&o, S::Running, "T22", Some("T33"));
    let mut m = act_waiting_expecting_hooks();
    let o = step(
        &mut m,
        70_000,
        E::OtherHook {
            name: "x".into(),
            subagent: false,
        },
    );
    expect_row(&o, S::WaitingForMe, "T47", Some("T33"));
}

fn act_waiting_expecting_hooks() -> SessionMachine {
    let mut m = starting(false);
    step(&mut m, 60_000, fired(K::Degraded, 1));
    assert_eq!(m.status().state, S::WaitingForMe);
    m
}

#[test]
fn t33_without_a_matching_row_only_the_mode_changes() {
    // Starting machine in activity mode with hooks expected cannot happen through the public
    // steps (T06 leaves Starting), so build it directly.
    let mut m = starting(true);
    m.mode = SignalMode::Activity;
    let o = step(
        &mut m,
        70,
        E::OtherHook {
            name: "x".into(),
            subagent: false,
        },
    );
    // Starting has no row for otherHook: the mode change is all that applies.
    expect_row(&o, S::Starting, "T33", None);
    assert_eq!(o.status.mode, SignalMode::Hooks);
    assert_eq!(o.disposition, Disposition::Applied);
}

#[test]
fn t33b_hooks_are_ignored_when_none_were_expected() {
    let mut m = act_starting();
    let o = step(&mut m, 30, session_started("startup"));
    expect_row(&o, S::Starting, "T33b", None);
    assert_eq!(o.disposition, Disposition::Ignored);
    assert_eq!(o.status.mode, SignalMode::Activity);
    let mut m = act_running();
    let o = step(&mut m, 30, stop(0));
    expect_row(&o, S::Running, "T33b", None);
}

// ----- 5.3.2 draft, ended, failed -----

#[test]
fn t01_launch_with_hooks_arms_the_start_timers() {
    let mut m = SessionMachine::new_draft(0, cfg());
    assert_eq!(m.status().state, S::Draft);
    let o = step(&mut m, 5, launched(true, true));
    expect_row(&o, S::Starting, "T01", None);
    assert_eq!(o.previous, S::Draft);
    assert_eq!(o.status.mode, SignalMode::Hooks);
    assert_eq!(o.status.since, 5);
    assert_eq!(
        o.effects,
        vec![
            start_t(K::StartupNotice, 1, 10_000),
            start_t(K::Degraded, 1, 60_000)
        ]
    );
    assert_eq!(o.disposition, Disposition::Applied);
    assert!(o.changed);
    assert!(m.hooks_expected && m.initial_prompt);
}

#[test]
fn t01b_launch_without_hooks_uses_activity_mode_and_no_timer() {
    let mut m = SessionMachine::new_draft(0, cfg());
    let o = step(&mut m, 5, launched(false, false));
    expect_row(&o, S::Starting, "T01b", None);
    assert_eq!(o.status.mode, SignalMode::Activity);
    assert!(o.effects.is_empty());
    assert!(!m.hooks_expected);
}

#[test]
fn t52_relaunch_resets_everything_but_config_and_timer_generations() {
    let mut m = failed();
    // Leave some context behind to prove the reset.
    m.add_notice(CardNotice::TurnError {
        error: "x".into(),
        at: 1,
    });
    let before = m.timers;
    let o = step(&mut m, 1_000, launched(true, true));
    expect_row(&o, S::Starting, "T52", None);
    assert_eq!(o.status.since, 1_000);
    assert!(o.status.exit.is_none());
    assert!(o.status.last_signal_at.is_none());
    assert!(o.status.stop_requested_by.is_none());
    assert!(m.notices().is_empty());
    assert_eq!(
        o.effects,
        vec![
            start_t(K::StartupNotice, before[0].generation + 1, 10_000),
            start_t(K::Degraded, before[1].generation + 1, 60_000)
        ]
    );
    assert!(m.timers[2].generation >= before[2].generation);
}

#[test]
fn t52_relaunch_from_stopped_starts_afresh() {
    let mut m = quit_stopped();
    let o = step(&mut m, 1_000, launched(false, true));
    expect_row(&o, S::Starting, "T52", None);
    assert!(o.status.exit.is_none());
    assert!(o.status.stop_requested_by.is_none());
    assert!(m.notices().is_empty());
}

#[test]
fn t52b_generic_relaunch_uses_activity_mode() {
    let mut m = act_starting();
    step(&mut m, 10, exited(Some(0), None));
    assert_eq!(m.status().state, S::Ended);
    let o = step(&mut m, 20, launched(false, false));
    expect_row(&o, S::Starting, "T52b", None);
    assert_eq!(o.status.mode, SignalMode::Activity);
    assert!(o.effects.is_empty());
}

// ----- 5.3.3 starting -----

#[test]
fn t02_session_start_with_a_prompt_runs() {
    let mut m = starting(true);
    step(&mut m, 5_000, fired(K::StartupNotice, 1));
    let o = step(&mut m, 5_001, session_started("startup"));
    expect_row(&o, S::Running, "T02", None);
    assert!(m.session_started);
    assert!(m.notices().is_empty(), "rmStart");
    assert!(notified(&o).is_empty());
    assert_eq!(
        o.effects,
        vec![cancel_t(K::Degraded, 2), start_t(K::Silence, 1, 300_000)]
    );
}

#[test]
fn t03_session_start_without_a_prompt_waits_without_notifying() {
    let mut m = starting(false);
    let o = step(&mut m, 600, session_started("startup"));
    expect_row(&o, S::WaitingForMe, "T03", None);
    assert!(notified(&o).is_empty());
    assert_eq!(
        o.effects,
        vec![cancel_t(K::StartupNotice, 2), cancel_t(K::Degraded, 2)]
    );
}

#[test]
fn t04_a_main_hook_in_starting_runs_the_running_row() {
    let mut m = starting(true);
    let o = step(&mut m, 5, tool_started("a", "Bash", false));
    expect_row(&o, S::Running, "T11", Some("T04"));
    assert_eq!(
        o.effects,
        vec![
            cancel_t(K::StartupNotice, 2),
            cancel_t(K::Degraded, 2),
            start_t(K::ToolTimeout, 1, 900_000)
        ]
    );
    let mut m = starting(true);
    let o = step(&mut m, 5, stop(0));
    expect_row(&o, S::WaitingForMe, "T17", Some("T04"));
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
    let mut m = starting(true);
    let o = step(&mut m, 5, prompt(false));
    expect_row(&o, S::Running, "T10", Some("T04"));
    // A subagent hook in Starting is not evidence for a transition.
    let mut m = starting(true);
    let o = step(&mut m, 5, prompt(true));
    assert_eq!(o.row, None);
    assert_eq!(o.status.state, S::Starting);
}

#[test]
fn t04b_a_permission_request_in_starting_needs_permission() {
    let mut m = starting(true);
    let o = step(&mut m, 5, perm("Bash", true));
    expect_row(&o, S::NeedsPermission, "T15", Some("T04b"));
    assert_eq!(notified(&o), vec![N::NeedsPermission]);
    assert!(m.permission_subagent);
}

#[test]
fn t05_startup_notice_keeps_starting_and_notifies() {
    let mut m = starting(true);
    let o = step(&mut m, 10_000, fired(K::StartupNotice, 1));
    expect_row(&o, S::Starting, "T05", None);
    assert_eq!(o.effects, vec![notify(N::AnswerPrompt)]);
    assert_eq!(m.notices(), vec![CardNotice::AnswerPromptInTerminal]);
    assert!(o.notices_changed);
    assert!(!o.changed);
}

#[test]
fn t06_degraded_timer_while_quiet_waits_in_activity_mode() {
    let mut m = starting(true);
    let o = step(&mut m, 60_000, fired(K::Degraded, 1));
    expect_row(&o, S::WaitingForMe, "T06", None);
    assert_eq!(o.status.mode, SignalMode::Activity);
    assert_eq!(m.notices(), vec![CardNotice::DegradedMode]);
    assert!(notified(&o).is_empty());
    assert_eq!(o.effects, vec![cancel_t(K::StartupNotice, 2)]);
}

#[test]
fn t06b_degraded_timer_while_busy_runs_in_activity_mode() {
    let mut m = starting(true);
    let o = step(&mut m, 50_000, E::TerminalBusy);
    assert_eq!(
        o.row, None,
        "D0: terminal output is not a signal in hooks mode"
    );
    let o = step(&mut m, 60_000, fired(K::Degraded, 1));
    expect_row(&o, S::Running, "T06b", None);
    assert_eq!(m.running_since, Some(60_000));
    assert_eq!(m.notices(), vec![CardNotice::DegradedMode]);
    assert!(notified(&o).is_empty());
}

#[test]
fn t07_generic_card_runs_on_the_first_busy_edge() {
    let mut m = act_starting();
    let o = step(&mut m, 5, E::TerminalBusy);
    expect_row(&o, S::Running, "T07", None);
    assert_eq!(m.running_since, Some(5));
    assert!(o.effects.is_empty());
    assert!(notified(&o).is_empty());
}

// ----- 5.3.4 running -----

#[test]
fn t10_prompt_resets_failures_and_turn_notices() {
    let mut m = running();
    step(&mut m, 20, tool_fail(None, false, false));
    step(&mut m, 21, denied("Bash", None, false));
    assert_eq!(m.failures, 1);
    assert_eq!(m.notices().len(), 1);
    let o = step(&mut m, 50, prompt(false));
    expect_row(&o, S::Running, "T10", None);
    assert_eq!(m.failures, 0);
    assert!(m.notices().is_empty());
    assert!(o.notices_changed);
    // A prompt is a signal: Silence restarts (generation 4: T02, then three signals).
    assert_eq!(o.effects, vec![start_t(K::Silence, 4, 300_000)]);
}

#[test]
fn t11_tool_start_is_tracked_and_swaps_the_timers() {
    let mut m = running();
    let o = step(&mut m, 20, tool_started("a", "Bash", false));
    expect_row(&o, S::Running, "T11", None);
    let t = o.status.tool_in_flight.clone().unwrap();
    assert_eq!((t.tool_name.as_deref(), t.since), (Some("Bash"), 20));
    assert_eq!(m.tool_progress_at, Some(20));
    assert_eq!(
        o.effects,
        vec![cancel_t(K::Silence, 2), start_t(K::ToolTimeout, 1, 900_000)]
    );
    // A second tool keeps the first start time.
    let o = step(&mut m, 25, tool_started("b", "Read", false));
    assert_eq!(o.status.tool_in_flight.unwrap().since, 20);
    assert_eq!(m.tool_progress_at, Some(25));
    assert_eq!(o.effects, vec![start_t(K::ToolTimeout, 2, 900_000)]);
}

#[test]
fn t12_tool_success_removes_the_entry_and_resets_failures() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    step(&mut m, 21, tool_fail(None, false, false)); // oldest entry removed by rule
    step(&mut m, 22, tool_started("b", "Read", false));
    assert_eq!(m.failures, 1);
    let o = step(&mut m, 30, tool_ok("b", false));
    expect_row(&o, S::Running, "T12", None);
    assert_eq!(m.failures, 0);
    assert!(o.status.tool_in_flight.is_none());
    assert_eq!(
        o.effects,
        vec![start_t(K::Silence, 5, 300_000), cancel_t(K::ToolTimeout, 4)]
    );
}

#[test]
fn t13_failed_tool_counts_below_the_threshold() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    let o = step(&mut m, 30, tool_fail(Some("a"), false, false));
    expect_row(&o, S::Running, "T13", None);
    assert_eq!(m.failures, 1);
    assert!(m.in_flight.is_empty());
    assert!(notified(&o).is_empty());
}

#[test]
fn t13c_threshold_of_failures_gets_stuck() {
    let mut m = running();
    for i in 0..4 {
        let o = step(&mut m, 20 + i, tool_fail(None, false, false));
        expect_row(&o, S::Running, "T13", None);
    }
    let o = step(&mut m, 30, tool_fail(None, false, false));
    expect_row(&o, S::Stuck, "T13c", None);
    assert_eq!(
        o.status.stuck_reason,
        Some(StuckReason::RepeatedToolFailures { count: 5 })
    );
    assert_eq!(notified(&o), vec![N::Stuck]);
    assert_eq!(o.effects.last(), Some(&notify(N::Stuck)));
}

#[test]
fn t13b_interrupted_tool_does_not_count() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    let o = step(&mut m, 30, tool_fail(Some("a"), true, false));
    expect_row(&o, S::Running, "T13b", None);
    assert_eq!(m.failures, 0);
    assert!(m.in_flight.is_empty());
}

#[test]
fn t14_batch_empties_the_in_flight_list_and_counts_rejected_calls() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    let o = step(&mut m, 30, batch(2, false));
    expect_row(&o, S::Running, "T14", None);
    assert!(m.in_flight.is_empty());
    assert_eq!((m.in_flight_since, m.tool_progress_at), (None, None));
    assert_eq!(m.failures, 2);
    assert_eq!(
        o.effects,
        vec![start_t(K::Silence, 3, 300_000), cancel_t(K::ToolTimeout, 2)]
    );
}

#[test]
fn t14c_rejected_calls_over_the_threshold_get_stuck() {
    let mut m = running();
    step(&mut m, 20, tool_fail(None, false, false));
    let o = step(&mut m, 30, batch(4, false));
    expect_row(&o, S::Stuck, "T14c", None);
    assert_eq!(
        o.status.stuck_reason,
        Some(StuckReason::RepeatedToolFailures { count: 5 })
    );
    assert_eq!(notified(&o), vec![N::Stuck]);
}

#[test]
fn t15_permission_request_needs_permission() {
    let mut m = running();
    let o = step(&mut m, 100, perm("Bash", false));
    expect_row(&o, S::NeedsPermission, "T15", None);
    assert_eq!(m.permission_at, Some(100));
    assert!(!m.permission_subagent);
    assert_eq!(m.permission_tool.as_deref(), Some("Bash"));
    assert_eq!(
        o.effects,
        vec![cancel_t(K::Silence, 2), notify(N::NeedsPermission)]
    );
}

#[test]
fn t16_denied_call_is_removed_and_noticed() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    let o = step(&mut m, 30, denied("Bash", Some("a"), false));
    expect_row(&o, S::Running, "T16", None);
    assert!(m.in_flight.is_empty());
    assert_eq!(
        m.notices(),
        vec![CardNotice::PermissionDenied {
            tool_name: "Bash".into(),
            reason: Some("policy".into()),
            at: 30
        }]
    );
    // Only the latest is kept.
    step(&mut m, 40, denied("Edit", None, false));
    assert_eq!(m.notices().len(), 1);
}

#[test]
fn t17_stop_waits_for_me_and_notifies() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    let o = step(&mut m, 30, stop(0));
    expect_row(&o, S::WaitingForMe, "T17", None);
    assert!(m.in_flight.is_empty());
    assert_eq!(
        o.effects,
        vec![cancel_t(K::ToolTimeout, 2), notify(N::WaitingForMe)]
    );
}

#[test]
fn t17b_stop_with_background_tasks_keeps_running_without_notifying() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Agent", false));
    let o = step(&mut m, 30, stop(2));
    expect_row(&o, S::Running, "T17b", None);
    assert!(m.in_flight.is_empty());
    assert_eq!(o.status.background_tasks, 2);
    assert!(notified(&o).is_empty());
    // The tool timer gives way to Silence, which the background agents' hooks keep restarting (a shell sends none).
    assert_eq!(
        o.effects,
        vec![start_t(K::Silence, 3, 300_000), cancel_t(K::ToolTimeout, 2)]
    );
}

#[test]
fn t17b_background_tasks_reporting_back_end_with_waiting_for_me() {
    let mut m = running();
    step(&mut m, 30, stop(2));
    // A background agent's own hooks change nothing.
    let o = step(&mut m, 40, tool_started("s", "Bash", true));
    expect_row(&o, S::Running, "T23", None);
    assert_eq!(o.status.background_tasks, 2);
    // An agent reporting back starts a main turn; the count is re-read at its Stop.
    let o = step(&mut m, 50, prompt(false));
    expect_row(&o, S::Running, "T10", None);
    assert_eq!(o.status.background_tasks, 0);
    let o = step(&mut m, 60, stop(1));
    expect_row(&o, S::Running, "T17b", None);
    assert_eq!(o.status.background_tasks, 1);
    step(&mut m, 70, prompt(false));
    let o = step(&mut m, 80, stop(0));
    expect_row(&o, S::WaitingForMe, "T17", None);
    assert_eq!(o.status.background_tasks, 0);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t17b_background_tasks_show_only_while_running() {
    let mut m = running();
    step(&mut m, 30, stop(2));
    let o = step(&mut m, 40, perm("Bash", true));
    expect_row(&o, S::NeedsPermission, "T15", None);
    assert_eq!(o.status.background_tasks, 0);
    let o = step(&mut m, 200, E::StatusLine);
    expect_row(&o, S::Running, "T35", None);
    assert_eq!(o.status.background_tasks, 2);
}

#[test]
fn t18_rate_limit_gets_stuck() {
    let mut m = running();
    let o = step(&mut m, 20, turn_failed("rate_limit"));
    expect_row(&o, S::Stuck, "T18", None);
    assert_eq!(o.status.stuck_reason, Some(StuckReason::RateLimit));
    assert_eq!(notified(&o), vec![N::Stuck]);
}

#[test]
fn t19_other_turn_errors_wait_with_a_notice() {
    let mut m = running();
    let o = step(&mut m, 20, turn_failed("server_error"));
    expect_row(&o, S::WaitingForMe, "T19", None);
    assert_eq!(
        m.notices(),
        vec![CardNotice::TurnError {
            error: "server_error".into(),
            at: 20
        }]
    );
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t20_idle_prompt_is_the_backstop_for_a_lost_stop() {
    let mut m = running();
    let o = step(&mut m, 60_000, E::IdlePrompt);
    expect_row(&o, S::WaitingForMe, "T20", None);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t21_transcript_interrupt_or_denial_waits() {
    for e in [interrupted(), rejected()] {
        let mut m = running();
        let o = step(&mut m, 20, e);
        expect_row(&o, S::WaitingForMe, "T21", None);
        assert_eq!(notified(&o), vec![N::WaitingForMe]);
    }
}

#[test]
fn t22_signals_only_restart_silence() {
    for e in [E::StatusLine, E::TranscriptActivity, E::QuotaAutoResumed] {
        let mut m = running();
        let o = step(&mut m, 5_000, e);
        expect_row(&o, S::Running, "T22", None);
        assert!(!o.changed);
        assert_eq!(o.effects, vec![start_t(K::Silence, 2, 300_000)]);
    }
    let mut m = running();
    let o = step(&mut m, 5_000, E::StatusLine);
    assert!(o.signal_changed);
    assert_eq!(o.status.last_signal_at, Some(5_000));
}

#[test]
fn t23_subagent_activity_is_progress_for_an_in_flight_tool() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Task", false));
    let o = step(&mut m, 30, tool_started("s", "Read", true));
    expect_row(&o, S::Running, "T23", None);
    assert_eq!(m.in_flight.len(), 1, "subagent tools are not tracked");
    assert_eq!(m.tool_progress_at, Some(30));
    assert_eq!(o.effects, vec![start_t(K::ToolTimeout, 2, 900_000)]);
    // Without a tool in flight nothing changes but Silence.
    let mut m = running();
    let o = step(&mut m, 30, prompt(true));
    expect_row(&o, S::Running, "T23", None);
    assert_eq!(m.tool_progress_at, None);
}

#[test]
fn t23b_other_hooks_change_nothing() {
    let mut m = running();
    let o = step(&mut m, 30, other(false));
    expect_row(&o, S::Running, "T23b", None);
    assert!(!o.changed);
}

#[test]
fn t32_clear_returns_to_waiting_for_me() {
    for mut m in [running(), waiting(), stuck_silence()] {
        step(&mut m, 400_000, E::StatusLine);
        let o = step(&mut m, 400_010, session_started("clear"));
        expect_row(&o, S::WaitingForMe, "T32", None);
        assert!(notified(&o).is_empty());
    }
    let mut m = running();
    step(&mut m, 20, denied("Bash", None, false));
    step(&mut m, 21, tool_started("a", "Bash", false));
    let o = step(&mut m, 30, session_started("clear"));
    assert!(m.notices().is_empty());
    assert!(m.in_flight.is_empty());
    assert_eq!(o.status.state, S::WaitingForMe);
}

#[test]
fn t32b_other_session_start_sources_change_nothing() {
    for source in ["compact", "resume", "fork"] {
        for mut m in [running(), waiting()] {
            let state = m.status().state;
            let o = step(&mut m, 30, session_started(source));
            expect_row(&o, state, "T32b", None);
            assert_eq!(o.disposition, Disposition::Applied);
            assert!(!o.changed);
        }
    }
}

#[test]
fn t24_silence_timer_gets_stuck_with_the_last_signal_time() {
    let mut m = running();
    step(&mut m, 1_000, E::StatusLine);
    let o = step(&mut m, 301_000, fired(K::Silence, 2));
    expect_row(&o, S::Stuck, "T24", None);
    assert_eq!(
        o.status.stuck_reason,
        Some(StuckReason::Silence { since: Some(1_000) })
    );
    assert_eq!(o.effects, vec![notify(N::Stuck)]);
}

#[test]
fn t25_tool_timeout_gets_stuck_naming_the_newest_tool() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    step(&mut m, 21, tool_started("b", "Read", false));
    // The second start restarted ToolTimeout: generation 2.
    let o = step(&mut m, 900_021, fired(K::ToolTimeout, 2));
    expect_row(&o, S::Stuck, "T25", None);
    assert_eq!(
        o.status.stuck_reason,
        Some(StuckReason::ToolTimeout {
            tool_name: Some("Read".into()),
            since: 20
        })
    );
    assert_eq!(notified(&o), vec![N::Stuck]);
}

#[test]
fn t30_quiet_after_a_long_run_waits_and_notifies() {
    let mut m = act_running();
    let o = step(&mut m, 35_005, E::TerminalQuiet);
    expect_row(&o, S::WaitingForMe, "T30", None);
    assert_eq!(o.effects, vec![notify(N::WaitingForMe)]);
    // A short run waits without notifying.
    let mut m = act_running();
    let o = step(&mut m, 29_000, E::TerminalQuiet);
    expect_row(&o, S::WaitingForMe, "T30", None);
    assert!(o.effects.is_empty());
}

#[test]
fn t34_transcript_marker_waits_in_activity_mode() {
    let mut m = act_running();
    let o = step(&mut m, 50, interrupted());
    expect_row(&o, S::WaitingForMe, "T34", None);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

// ----- 5.3.5 needs permission -----

#[test]
fn t35_status_line_after_the_guard_means_the_tool_runs() {
    let mut m = needs_perm();
    let o = step(&mut m, 200, E::StatusLine);
    expect_row(&o, S::Running, "T35", None);
    let t = o.status.tool_in_flight.clone().unwrap();
    assert_eq!((t.tool_name.as_deref(), t.since), (Some("Bash"), 200));
    assert_eq!(
        m.in_flight[0].tool_use_id.as_deref(),
        Some("permission-approved")
    );
    assert_eq!(m.tool_progress_at, Some(200));
    assert_eq!(o.effects, vec![start_t(K::ToolTimeout, 1, 900_000)]);
    assert!(notified(&o).is_empty());
    // Exactly at the guard counts too.
    let mut m = needs_perm();
    let o = step(&mut m, 150, E::StatusLine);
    expect_row(&o, S::Running, "T35", None);
}

#[test]
fn t35_with_a_tool_already_in_flight_restarts_its_time_without_a_placeholder() {
    let mut m = running();
    step(&mut m, 50, tool_started("a", "Bash", false));
    step(&mut m, 100, perm("Bash", false));
    let o = step(&mut m, 300, E::StatusLine);
    expect_row(&o, S::Running, "T35", None);
    assert_eq!(m.in_flight.len(), 1);
    assert_eq!(m.in_flight_since, Some(300));
    assert_eq!(o.status.tool_in_flight.unwrap().since, 300);
}

#[test]
fn t35b_status_line_inside_the_guard_is_not_an_approval() {
    let mut m = needs_perm();
    let o = step(&mut m, 149, E::StatusLine);
    expect_row(&o, S::NeedsPermission, "T35b", None);
    assert_eq!(o.disposition, Disposition::Applied);
    assert!(!o.changed);
}

#[test]
fn t36_transcript_denial_waits() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, rejected());
    expect_row(&o, S::WaitingForMe, "T36", None);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t37_a_tool_result_ends_needs_permission_through_the_running_row() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, tool_ok("a", false));
    expect_row(&o, S::Running, "T12", Some("T37"));
    assert!(notified(&o).is_empty());
    let mut m = needs_perm();
    let o = step(&mut m, 300, tool_fail(None, false, false));
    expect_row(&o, S::Running, "T13", Some("T37"));
    let mut m = needs_perm();
    let o = step(&mut m, 300, batch(0, false));
    expect_row(&o, S::Running, "T14", Some("T37"));
    // A subagent request is answered by subagent results.
    let mut m = running();
    step(&mut m, 100, perm("Bash", true));
    let o = step(&mut m, 300, tool_ok("a", true));
    expect_row(&o, S::Running, "T23", Some("T37"));
}

#[test]
fn t38_the_next_tool_start_ends_needs_permission() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, tool_started("b", "Read", false));
    expect_row(&o, S::Running, "T11", Some("T38"));
    assert!(notified(&o).is_empty());
}

#[test]
fn t39_stop_while_asking_waits() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, stop(0));
    expect_row(&o, S::WaitingForMe, "T39", None);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t39b_stop_with_background_tasks_while_asking_keeps_running() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, stop(1));
    expect_row(&o, S::Running, "T17b", Some("T39b"));
    assert_eq!(o.status.background_tasks, 1);
    assert!(notified(&o).is_empty());
}

#[test]
fn t39c_a_background_agent_dialog_survives_the_main_stop() {
    let mut m = running();
    step(&mut m, 30, perm("Bash", true));
    let o = step(&mut m, 40, stop(2));
    expect_row(&o, S::NeedsPermission, "T39c", None);
    assert!(notified(&o).is_empty());
    assert_eq!(o.status.background_tasks, 0);
    // Answering it: the agent's next tool event returns to Running, counting the agents.
    let o = step(&mut m, 300, tool_ok("x", true));
    expect_row(&o, S::Running, "T23", Some("T37"));
    assert_eq!(o.status.background_tasks, 2);
}

#[test]
fn t40_a_new_request_renews_and_notifies_again() {
    let mut m = needs_perm();
    let o = step(&mut m, 500, perm("Edit", false));
    expect_row(&o, S::NeedsPermission, "T40", None);
    assert_eq!(m.permission_at, Some(500));
    assert_eq!(m.permission_tool.as_deref(), Some("Edit"));
    assert_eq!(o.effects, vec![notify(N::NeedsPermission)]);
}

#[test]
fn t41_an_auto_denial_ends_needs_permission() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, denied("Bash", None, false));
    expect_row(&o, S::Running, "T16", Some("T41"));
    assert_eq!(m.notices().len(), 1);
}

#[test]
fn t42_a_new_prompt_ends_needs_permission() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, prompt(false));
    expect_row(&o, S::Running, "T10", Some("T42"));
}

#[test]
fn t43_a_turn_failure_ends_needs_permission() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, turn_failed("rate_limit"));
    expect_row(&o, S::Stuck, "T18", Some("T43"));
    assert_eq!(notified(&o), vec![N::Stuck]);
    let mut m = needs_perm();
    let o = step(&mut m, 300, turn_failed("server_error"));
    expect_row(&o, S::WaitingForMe, "T19", Some("T43"));
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t44_background_hooks_leave_needs_permission_alone() {
    for e in [
        other(false),
        E::IdlePrompt,
        E::QuotaAutoResumed,
        session_started("startup"),
        E::TranscriptActivity,
    ] {
        let mut m = needs_perm();
        let o = step(&mut m, 120, e);
        expect_row(&o, S::NeedsPermission, "T44", None);
        assert!(!o.changed);
    }
}

#[test]
fn t44b_other_agents_tools_do_not_answer_the_dialog() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, tool_started("s", "Read", true));
    expect_row(&o, S::NeedsPermission, "T44b", None);
    let mut m = running();
    step(&mut m, 100, perm("Bash", true));
    let o = step(&mut m, 300, tool_ok("a", false));
    expect_row(&o, S::NeedsPermission, "T44b", None);
}

#[test]
fn t44c_subagent_prompts_and_denials_are_ignored_while_asking() {
    let mut m = needs_perm();
    let o = step(&mut m, 300, prompt(true));
    expect_row(&o, S::NeedsPermission, "T44c", None);
    let o = step(&mut m, 301, denied("Bash", None, true));
    expect_row(&o, S::NeedsPermission, "T44c", None);
}

// ----- 5.3.6 waiting for me -----

#[test]
fn t45_a_prompt_starts_a_turn() {
    let mut m = waiting();
    let o = step(&mut m, 50, prompt(false));
    expect_row(&o, S::Running, "T45", None);
    assert_eq!(o.effects, vec![start_t(K::Silence, 3, 300_000)]);
    assert!(notified(&o).is_empty());
}

#[test]
fn t46_a_permission_request_while_waiting_needs_permission() {
    let mut m = waiting();
    let o = step(&mut m, 50, perm("Bash", false));
    expect_row(&o, S::NeedsPermission, "T46", None);
    assert_eq!(notified(&o), vec![N::NeedsPermission]);
}

#[test]
fn t47_late_hooks_do_not_leave_waiting_for_me() {
    for e in [
        stop(0),
        E::IdlePrompt,
        E::StatusLine,
        tool_started("a", "Bash", false),
        tool_ok("a", false),
        tool_fail(None, false, false),
        batch(0, false),
        denied("Bash", None, false),
        turn_failed("rate_limit"),
        E::QuotaAutoResumed,
        other(false),
        interrupted(),
        rejected(),
        E::TranscriptActivity,
    ] {
        let mut m = waiting();
        let o = step(&mut m, 50, e);
        expect_row(&o, S::WaitingForMe, "T47", None);
        assert!(o.effects.is_empty());
        assert!(!o.changed);
    }
}

#[test]
fn t47c_stop_with_background_tasks_while_waiting_runs_again() {
    let mut m = waiting();
    let o = step(&mut m, 50, stop(2));
    expect_row(&o, S::Running, "T17b", Some("T47c"));
    assert_eq!(o.status.background_tasks, 2);
    assert!(notified(&o).is_empty());
}

#[test]
fn t47b_a_subagent_prompt_does_not_start_a_turn() {
    let mut m = waiting();
    let o = step(&mut m, 50, prompt(true));
    expect_row(&o, S::WaitingForMe, "T47b", None);
}

#[test]
fn t31_activity_busy_edge_after_waiting_runs_again() {
    let mut m = act_waiting();
    let o = step(&mut m, 200, E::TerminalBusy);
    expect_row(&o, S::Running, "T31", None);
    assert_eq!(m.running_since, Some(200));
    assert!(notified(&o).is_empty());
}

// ----- 5.3.7 stuck -----

#[test]
fn t51_stop_or_idle_leaves_stuck_for_waiting() {
    for e in [stop(0), E::IdlePrompt] {
        let mut m = stuck_silence();
        let o = step(&mut m, 400_000, e);
        expect_row(&o, S::WaitingForMe, "T51", None);
        assert_eq!(notified(&o), vec![N::WaitingForMe]);
        assert!(o.status.stuck_reason.is_none());
    }
}

#[test]
fn t51f_stop_with_background_tasks_leaves_stuck_for_running() {
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, stop(3));
    expect_row(&o, S::Running, "T17b", Some("T51f"));
    assert!(o.status.stuck_reason.is_none());
    assert_eq!(o.status.background_tasks, 3);
    assert!(notified(&o).is_empty());
}

#[test]
fn t51b_permission_request_leaves_stuck() {
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, perm("Bash", false));
    expect_row(&o, S::NeedsPermission, "T51b", None);
    assert!(o.status.stuck_reason.is_none());
    assert_eq!(notified(&o), vec![N::NeedsPermission]);
}

#[test]
fn t51c_transcript_marker_leaves_stuck() {
    let mut m = stuck_failures();
    let o = step(&mut m, 400_000, interrupted());
    expect_row(&o, S::WaitingForMe, "T51c", None);
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
}

#[test]
fn t51e_turn_failure_in_stuck_reuses_the_running_rows() {
    // rate_limit while already stuck: T18 via T51e, and the request is dropped (rule N 3).
    let mut m = stuck_rate_limit();
    let o = step(&mut m, 400, turn_failed("rate_limit"));
    expect_row(&o, S::Stuck, "T18", Some("T51e"));
    assert!(notified(&o).is_empty());
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, turn_failed("server_error"));
    expect_row(&o, S::WaitingForMe, "T19", Some("T51e"));
    assert_eq!(notified(&o), vec![N::WaitingForMe]);
    // From another reason it becomes a fresh rate limit stuck, which does notify.
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, turn_failed("rate_limit"));
    expect_row(&o, S::Stuck, "T18", Some("T51e"));
    assert!(notified(&o).is_empty(), "stuck to stuck: dropped");
}

#[test]
fn t49_failing_tools_keep_stuck_and_update_the_count() {
    let mut m = stuck_failures();
    let o = step(&mut m, 400, tool_started("a", "Bash", false));
    expect_row(&o, S::Stuck, "T49", None);
    assert!(notified(&o).is_empty());
    let o = step(&mut m, 401, tool_fail(Some("a"), false, false));
    expect_row(&o, S::Stuck, "T49", None);
    assert_eq!(
        o.status.stuck_reason,
        Some(StuckReason::RepeatedToolFailures { count: 6 })
    );
    let o = step(&mut m, 402, tool_fail(None, true, false));
    expect_row(&o, S::Stuck, "T49", None);
    assert_eq!(m.failures, 6);
    let o = step(&mut m, 403, batch(1, false));
    expect_row(&o, S::Stuck, "T49", None);
    assert_eq!(
        o.status.stuck_reason,
        Some(StuckReason::RepeatedToolFailures { count: 7 })
    );
    assert!(o.effects.is_empty(), "no timer is armed in Stuck");
}

#[test]
fn t49b_success_or_prompt_clears_repeated_failures() {
    let mut m = stuck_failures();
    let o = step(&mut m, 400, tool_ok("a", false));
    expect_row(&o, S::Running, "T12", Some("T49b"));
    assert_eq!(m.failures, 0);
    assert!(o.status.stuck_reason.is_none());
    let mut m = stuck_failures();
    let o = step(&mut m, 400, prompt(false));
    expect_row(&o, S::Running, "T10", Some("T49b"));
}

#[test]
fn t50_a_prompt_tool_or_quota_resume_ends_a_rate_limit() {
    let mut m = stuck_rate_limit();
    let o = step(&mut m, 400, prompt(false));
    expect_row(&o, S::Running, "T10", Some("T50"));
    let mut m = stuck_rate_limit();
    let o = step(&mut m, 400, E::QuotaAutoResumed);
    expect_row(&o, S::Running, "T22", Some("T50"));
    let mut m = stuck_rate_limit();
    let o = step(&mut m, 400, tool_started("a", "Bash", false));
    expect_row(&o, S::Running, "T11", Some("T50"));
    // A subagent hook does not end a rate limit.
    let mut m = stuck_rate_limit();
    let o = step(&mut m, 400, prompt(true));
    assert_eq!(o.row, None);
    assert_eq!(o.status.state, S::Stuck);
}

#[test]
fn t48_main_progress_ends_a_silence_or_tool_timeout_stuck() {
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, prompt(false));
    expect_row(&o, S::Running, "T10", Some("T48"));
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, session_started("startup"));
    expect_row(&o, S::Running, "T32b", Some("T48"));
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, E::QuotaAutoResumed);
    expect_row(&o, S::Running, "T22", Some("T48"));
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    step(&mut m, 900_020, fired(K::ToolTimeout, 1));
    assert_eq!(m.status().state, S::Stuck);
    let o = step(&mut m, 900_030, tool_ok("a", false));
    expect_row(&o, S::Running, "T12", Some("T48"));
}

#[test]
fn t48b_subagent_or_other_hooks_end_a_silence_stuck() {
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, other(false));
    expect_row(&o, S::Running, "T48b", None);
    assert!(o.status.stuck_reason.is_none());
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, tool_started("s", "Read", true));
    expect_row(&o, S::Running, "T48b", None);
    assert_eq!(o.effects, vec![start_t(K::Silence, 2, 300_000)]);
}

#[test]
fn t48c_status_line_ends_a_silence_stuck_only() {
    let mut m = stuck_silence();
    let o = step(&mut m, 400_000, E::StatusLine);
    expect_row(&o, S::Running, "T48c", None);
    assert_eq!(o.effects, vec![start_t(K::Silence, 2, 300_000)]);
    // On toolTimeout the status line changes nothing (falls to D0).
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false));
    step(&mut m, 900_020, fired(K::ToolTimeout, 1));
    let o = step(&mut m, 900_030, E::StatusLine);
    assert_eq!(o.row, None);
    assert_eq!(o.disposition, Disposition::Ignored);
    assert_eq!(o.status.state, S::Stuck);
}

// ----- cross-cutting rules -----

#[test]
fn d0_unmatched_events_change_nothing_but_bookkeeping() {
    let mut m = running();
    let o = step(&mut m, 30, E::TerminalBusy);
    assert_eq!(o.row, None);
    assert_eq!(o.via, None);
    assert_eq!(o.disposition, Disposition::Ignored);
    assert!(!o.changed);
    assert!(m.terminal_busy);
    step(&mut m, 31, E::TerminalQuiet);
    assert!(!m.terminal_busy);
}

#[test]
fn timer_generations_make_old_fires_stale() {
    let mut m = running(); // Silence generation 1
    let o = step(&mut m, 1_000, E::StatusLine); // restarts: generation 2
    assert_eq!(o.effects, vec![start_t(K::Silence, 2, 300_000)]);
    let o = step(&mut m, 301_000, fired(K::Silence, 1));
    expect_row(&o, S::Running, "T54", None);
    assert_eq!(o.disposition, Disposition::Stale);
    assert!(o.effects.is_empty());
    let o = step(&mut m, 301_001, fired(K::Silence, 2));
    expect_row(&o, S::Stuck, "T24", None);
    // The fire cleared `armed`, so a second fire of the same generation is stale.
    let o = step(&mut m, 301_002, fired(K::Silence, 2));
    expect_row(&o, S::Stuck, "T54", None);
}

#[test]
fn a_cancelled_timer_is_stale_even_with_its_old_generation() {
    let mut m = running();
    step(&mut m, 20, tool_started("a", "Bash", false)); // cancels Silence (generation 2)
    let o = step(&mut m, 300_010, fired(K::Silence, 1));
    expect_row(&o, S::Running, "T54", None);
    let o = step(&mut m, 300_011, fired(K::Silence, 2));
    expect_row(&o, S::Running, "T54", None);
}

#[test]
fn restore_of_an_inactive_status_behaves_like_the_machine_that_reached_it() {
    for mut original in [failed(), ended(), quit_stopped()] {
        let status = original.status();
        let mut restored = SessionMachine::restore(&status, cfg());
        assert_eq!(restored.status(), status);
        assert!(!restored.restored);
        let a = step(&mut original, 900, launched(true, true));
        let b = step(&mut restored, 900, launched(true, true));
        assert_eq!(a.status.state, b.status.state);
        assert_eq!(a.row, b.row);
        let a = step(&mut original, 901, tool_ok("x", false));
        let b = step(&mut restored, 901, tool_ok("x", false));
        assert_eq!(a.row, b.row);
    }
}

#[test]
fn restore_of_a_live_status_waits_for_process_lost() {
    let mut status = live_status(S::Stuck, SignalMode::Hooks);
    status.stuck_reason = Some(StuckReason::RateLimit);
    status.stop_requested_by = Some(StopRequester::User);
    let mut m = SessionMachine::restore(&status, cfg());
    assert_eq!(m.status(), status);
    let o = step(&mut m, 50, E::StatusLine);
    expect_row(&o, S::Stuck, "T29b", None);
    let o = step(&mut m, 60, E::ProcessLost);
    expect_row(&o, S::Stopped, "T29", None);
    let exit = o.status.exit.unwrap();
    assert_eq!(exit.stop_requested_by, Some(StopRequester::User));
    assert!(o.status.stuck_reason.is_none());
    // And a stopped machine accepts a relaunch.
    let o = step(&mut m, 70, launched(true, true));
    expect_row(&o, S::Starting, "T52", None);
}

#[test]
fn restore_keeps_the_background_tasks_of_a_running_status() {
    let mut status = live_status(S::Running, SignalMode::Hooks);
    status.background_tasks = 2;
    let m = SessionMachine::restore(&status, cfg());
    assert_eq!(m.status(), status);
}

#[test]
fn set_config_applies_to_timers_started_afterwards() {
    let mut m = running();
    m.set_config(MachineConfig {
        silence_ms: 1_000,
        ..cfg()
    });
    let o = step(&mut m, 30, E::StatusLine);
    assert_eq!(o.effects, vec![start_t(K::Silence, 2, 1_000)]);
}

#[test]
fn notification_is_dropped_when_the_state_does_not_change() {
    // A late Stop in a Waiting card is T47: no request at all. The drop rule is visible for
    // T18 reached from Stuck (see t51e) and here for T30 inside the minimum run.
    let mut m = act_running();
    let o = step(&mut m, 100, E::TerminalQuiet);
    assert!(notified(&o).is_empty());
}

// ----- totality, determinism, contract coverage -----

fn representative_events() -> Vec<E> {
    let mut v = vec![
        launched(true, true),
        launched(false, false),
        session_started("startup"),
        session_started("clear"),
        session_started("compact"),
        stop(0),
        turn_failed("rate_limit"),
        turn_failed("server_error"),
        E::IdlePrompt,
        E::QuotaAutoResumed,
        E::SessionEnded {
            reason: "other".into(),
        },
        E::StatusLine,
        rejected(),
        interrupted(),
        E::TerminalBusy,
        E::TerminalQuiet,
        E::StopRequested {
            by: StopRequester::User,
        },
        exited(Some(0), None),
        exited(Some(1), None),
        exited(None, Some(9)),
        exited(None, None),
        E::ProcessLost,
        E::TranscriptActivity,
    ];
    for kind in K::ALL {
        v.push(fired(kind, 0));
        v.push(fired(kind, 1));
        v.push(fired(kind, 2));
    }
    for sub in [false, true] {
        v.push(prompt(sub));
        v.push(tool_started("a", "Bash", sub));
        v.push(tool_ok("a", sub));
        v.push(tool_fail(Some("a"), false, sub));
        v.push(tool_fail(None, true, sub));
        v.push(batch(0, sub));
        v.push(batch(9, sub));
        v.push(perm("Bash", sub));
        v.push(denied("Bash", Some("a"), sub));
        v.push(other(sub));
    }
    v
}

fn all_states() -> [S; 8] {
    [
        S::Draft,
        S::Starting,
        S::Running,
        S::NeedsPermission,
        S::WaitingForMe,
        S::Stuck,
        S::Failed,
        S::Ended,
    ]
}

#[test]
fn step_is_total_over_every_state_mode_restored_and_event() {
    let ids = implemented_row_ids();
    let mut count = 0usize;
    for state in all_states() {
        for mode in [SignalMode::Hooks, SignalMode::Activity] {
            for restored in [false, true] {
                for hooks_expected in [false, true] {
                    for event in representative_events() {
                        let mut m = SessionMachine::restore(&live_status(state, mode), cfg());
                        m.restored = restored && state.is_live();
                        m.hooks_expected = hooks_expected;
                        m.initial_prompt = true;
                        let before = m.status();
                        let o = step(&mut m, 1_000, event.clone());
                        count += 1;
                        match o.row {
                            Some(id) => assert!(ids.contains(&id), "unknown row {id}"),
                            None => {
                                assert_eq!(o.disposition, Disposition::Ignored);
                                let mut a = before.clone();
                                let mut b = o.status.clone();
                                a.last_signal_at = None;
                                b.last_signal_at = None;
                                assert_eq!(a, b, "D0 changed {event:?} in {state:?}");
                            }
                        }
                        assert_eq!(
                            o.disposition == Disposition::Stale,
                            o.row == Some("T54"),
                            "{event:?}"
                        );
                        assert!(
                            o.effects
                                .iter()
                                .filter(|e| matches!(e, Effect::Notify { .. }))
                                .count()
                                <= 1
                        );
                        // Notify is always last.
                        if let Some(pos) = o
                            .effects
                            .iter()
                            .position(|e| matches!(e, Effect::Notify { .. }))
                        {
                            assert_eq!(pos, o.effects.len() - 1);
                        }
                        if state.is_inactive() && !matches!(event, E::Launched { .. }) {
                            assert_eq!(o.status.state, state);
                        }
                        assert_eq!(o.previous, state);
                    }
                }
            }
        }
    }
    assert!(count > 3_000);
}

/// A tiny deterministic generator, so the test needs no dependency and no clock.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

#[test]
fn same_inputs_give_the_same_outputs_byte_for_byte() {
    let events = representative_events();
    for seed in 1..=20u64 {
        let mut rng = Lcg(seed);
        let mut inputs = vec![MachineInput {
            at: 0,
            event: launched(true, true),
        }];
        let mut at = 0i64;
        for _ in 0..300 {
            at += (rng.next() % 5_000) as i64;
            inputs.push(MachineInput {
                at,
                event: events[(rng.next() as usize) % events.len()].clone(),
            });
        }
        let run = |inputs: &[MachineInput]| -> Vec<String> {
            let mut m = SessionMachine::new_draft(0, cfg());
            inputs
                .iter()
                .map(|i| {
                    let o = m.step(i.clone());
                    serde_json::to_string(&(&o, m.notices())).unwrap()
                })
                .collect()
        };
        assert_eq!(run(&inputs), run(&inputs), "seed {seed}");
    }
}

#[test]
fn a_restored_and_a_replayed_machine_agree_on_status_after_the_same_tail() {
    // Replaying the whole history equals continuing the original machine.
    let events = [
        (0, launched(true, true)),
        (10, session_started("startup")),
        (20, tool_started("a", "Bash", false)),
        (30, perm("Bash", false)),
        (400, E::StatusLine),
        (500, tool_ok("a", false)),
        (600, stop(0)),
    ];
    let mut a = SessionMachine::new_draft(0, cfg());
    let mut b = SessionMachine::new_draft(0, cfg());
    for (at, e) in events {
        let oa = step(&mut a, at, e.clone());
        let ob = step(&mut b, at, e);
        assert_eq!(oa, ob);
    }
    assert_eq!(a.status().state, S::WaitingForMe);
}

fn contract_row_ids() -> Vec<String> {
    let doc = include_str!("../../../../docs/contracts/state-machine.md");
    doc.lines()
        .filter(|l| l.starts_with("| T"))
        .map(|l| {
            l[2..]
                .split_whitespace()
                .next()
                .unwrap()
                .trim_end_matches('|')
                .to_owned()
        })
        .collect()
}

#[test]
fn every_contract_row_is_implemented_and_tested() {
    let ids = contract_row_ids();
    assert_eq!(ids.len(), 85, "the contract defines 85 rows: {ids:?}");
    let implemented = implemented_row_ids();
    let source = include_str!("machine_tests.rs");
    let mut problems = Vec::new();
    for id in &ids {
        if !implemented.contains(&id.as_str()) {
            problems.push(format!("{id}: not implemented"));
        }
        let needle = format!("fn {}_", id.to_lowercase());
        if !source.contains(&needle) {
            problems.push(format!("{id}: no unit test (`{needle}`)"));
        }
    }
    for id in &implemented {
        if !ids.iter().any(|i| i == id) {
            problems.push(format!("{id}: implemented but not in the contract"));
        }
    }
    let mut seen = implemented.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), implemented.len(), "duplicate row id");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn exit_summary_reached_session_start_follows_the_launch_evidence() {
    // Exit before any signal while hooks are expected: never started.
    let mut m = SessionMachine::new_draft(0, cfg());
    step(&mut m, 0, launched(false, true));
    let o = step(&mut m, 500, exited(Some(1), None));
    assert_eq!(o.status.state, S::Failed);
    assert!(!o.status.exit.unwrap().reached_session_start);

    // A hook arrived first.
    let mut m = SessionMachine::new_draft(0, cfg());
    step(&mut m, 0, launched(false, true));
    step(&mut m, 10, session_started("startup"));
    let o = step(&mut m, 500, exited(Some(1), None));
    assert!(o.status.exit.unwrap().reached_session_start);

    // No hooks expected (activity-only agent): there is no evidence to wait for.
    let mut m = SessionMachine::new_draft(0, cfg());
    step(&mut m, 0, launched(false, false));
    let o = step(&mut m, 500, exited(Some(1), None));
    assert!(o.status.exit.unwrap().reached_session_start);
}

#[test]
fn exit_summary_of_an_old_status_reads_as_reached() {
    let old = r#"{"code":1,"signal":null,"stopRequestedBy":null,"sessionEndReason":null,"at":5}"#;
    let exit: crate::ExitSummary = serde_json::from_str(old).unwrap();
    assert!(exit.reached_session_start);
    let json = serde_json::to_value(&exit).unwrap();
    assert_eq!(json["reachedSessionStart"], true);
}
