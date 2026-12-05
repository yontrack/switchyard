//! The `stopped` state (`state-machine.md` section 8, required test 6; issue #26).
//!
//! Synthetic inputs only. Every step goes through the rig of `common/mod.rs`, which also
//! checks the global rows, rule N and the derived status against the contract text; each test
//! below asserts the state, `status().exit`, the effects and that no `Notify` is requested.

mod common;

use common::*;
use switchyard_state::StateGroup;

/// The live states, each reached through events (hooks mode), with the time of its last step.
fn live_setups() -> Vec<(&'static str, Vec<Step>, SessionState)> {
    vec![
        ("starting", starting(true), S::Starting),
        ("running", running(), S::Running),
        ("needsPermission", needs_permission(), S::NeedsPermission),
        ("waitingForMe", waiting(), S::WaitingForMe),
        ("stuck", stuck_silence(), S::Stuck),
    ]
}

const EXITS: [(Option<i32>, Option<i32>); 3] = [(Some(143), None), (None, Some(15)), (None, None)];

fn no_notify(out: &StepOutput) -> bool {
    !out.effects
        .iter()
        .any(|e| matches!(e, Effect::Notify { .. }))
}

/// Only timer cancellations: an exit arms nothing.
fn only_cancels(out: &StepOutput) -> bool {
    out.effects
        .iter()
        .all(|e| matches!(e, Effect::CancelTimer { .. }))
}

#[test]
fn an_app_quit_then_an_exit_stops_every_live_state_and_a_user_stop_ends_it() {
    for (name, setup, st) in live_setups() {
        for (code, signal) in EXITS {
            for (by, want, row) in [
                (StopRequester::AppQuit, S::Stopped, "T28e"),
                (StopRequester::User, S::Ended, "T28"),
            ] {
                let ctx = format!("{name} {by:?} code={code:?} signal={signal:?}");
                let mut rig = Rig::new(cfg());
                rig.run(&setup);
                assert_eq!(rig.status().state, st, "{ctx}");
                let out = rig.ev(400_000, stop_req(by));
                assert_eq!(out.row, Some("T27"), "{ctx}");
                assert_eq!(
                    out.status.state, st,
                    "{ctx}: a stop request changes no state"
                );
                assert!(out.effects.is_empty(), "{ctx}");
                let out = rig.ev(400_100, exited(code, signal));
                assert_eq!(out.row, Some(row), "{ctx}");
                assert_eq!(out.status.state, want, "{ctx}");
                assert!(no_notify(&out), "{ctx}: no Notify");
                assert!(only_cancels(&out), "{ctx}: {:?}", out.effects);
                let exit = out.status.exit.expect("exit");
                assert_eq!((exit.code, exit.signal), (code, signal), "{ctx}");
                assert_eq!(exit.stop_requested_by, Some(by), "{ctx}");
                assert_eq!(exit.at, 400_100, "{ctx}");
                assert_eq!(out.status.since, 400_100, "{ctx}");
                assert!(out.status.tool_in_flight.is_none(), "{ctx}");
                assert!(out.status.stuck_reason.is_none(), "{ctx}");
                assert_eq!(out.status.background_tasks, 0, "{ctx}");
            }
        }
    }
}

#[test]
fn a_user_stop_stays_the_cause_when_the_app_quits_before_the_exit() {
    for (name, setup, _) in live_setups() {
        // User, then app quit: ended, by the user (T27, T28).
        let mut rig = Rig::new(cfg());
        rig.run(&setup);
        rig.ev(400_000, stop_req(StopRequester::User));
        let out = rig.ev(400_010, stop_req(StopRequester::AppQuit));
        assert_eq!(out.row, Some("T27"), "{name}");
        assert_eq!(out.status.stop_requested_by, Some(StopRequester::User));
        let out = rig.ev(400_100, exited(Some(143), None));
        assert_eq!(
            (out.row, out.status.state),
            (Some("T28"), S::Ended),
            "{name}"
        );
        assert_eq!(
            out.status.exit.clone().unwrap().stop_requested_by,
            Some(StopRequester::User)
        );
        assert!(no_notify(&out) && only_cancels(&out), "{name}");

        // App quit, then user: the later request wins, so ended by the user too.
        let mut rig = Rig::new(cfg());
        rig.run(&setup);
        rig.ev(400_000, stop_req(StopRequester::AppQuit));
        rig.ev(400_010, stop_req(StopRequester::User));
        let out = rig.ev(400_100, exited(None, Some(15)));
        assert_eq!(
            (out.row, out.status.state),
            (Some("T28"), S::Ended),
            "{name}"
        );

        // App quit twice: stopped, by the app.
        let mut rig = Rig::new(cfg());
        rig.run(&setup);
        rig.ev(400_000, stop_req(StopRequester::AppQuit));
        rig.ev(400_010, stop_req(StopRequester::AppQuit));
        let out = rig.ev(400_100, exited(Some(0), None));
        assert_eq!(
            (out.row, out.status.state),
            (Some("T28e"), S::Stopped),
            "{name}"
        );
        assert_eq!(
            out.status.exit.clone().unwrap().stop_requested_by,
            Some(StopRequester::AppQuit)
        );
        assert!(no_notify(&out) && only_cancels(&out), "{name}");
    }
}

fn restored_live(state: SessionState, stop: Option<StopRequester>) -> SessionStatus {
    SessionStatus {
        state,
        since: 100,
        tool_in_flight: None,
        stuck_reason: (state == S::Stuck).then_some(StuckReason::RateLimit),
        mode: SignalMode::Hooks,
        last_signal_at: Some(150),
        stop_requested_by: stop,
        exit: None,
        background_tasks: 0,
    }
}

#[test]
fn process_lost_after_restore_stops_every_live_state() {
    for (_, _, st) in live_setups() {
        for stop in [
            None,
            Some(StopRequester::User),
            Some(StopRequester::AppQuit),
        ] {
            let ctx = format!("{st:?} stop={stop:?}");
            let mut rig = Rig::restored(&restored_live(st, stop), cfg());
            let out = rig.ev(5000, lost());
            assert_eq!(out.row, Some("T29"), "{ctx}");
            assert_eq!(out.status.state, S::Stopped, "{ctx}");
            assert!(
                out.effects.is_empty(),
                "{ctx}: a restored machine has no timer"
            );
            let exit = out.status.exit.expect("exit");
            assert_eq!((exit.code, exit.signal), (None, None), "{ctx}");
            assert_eq!(
                exit.session_end_reason.as_deref(),
                Some("appExited"),
                "{ctx}"
            );
            assert_eq!(exit.stop_requested_by, stop, "{ctx}");
            assert_eq!(exit.at, 5000, "{ctx}");
        }
    }
}

#[test]
fn process_lost_keeps_the_session_end_reason_set_before() {
    let mut rig = Rig::new(cfg());
    rig.run(&running());
    rig.ev(
        400,
        E::SessionEnded {
            reason: "other".into(),
        },
    );
    let out = rig.ev(500, lost());
    assert_eq!((out.row, out.status.state), (Some("T29"), S::Stopped));
    assert_eq!(
        out.status
            .exit
            .clone()
            .unwrap()
            .session_end_reason
            .as_deref(),
        Some("other")
    );
    assert!(no_notify(&out) && only_cancels(&out));
}

fn stopped_status() -> SessionStatus {
    SessionStatus {
        state: S::Stopped,
        since: 90,
        tool_in_flight: None,
        stuck_reason: None,
        mode: SignalMode::Hooks,
        last_signal_at: Some(80),
        stop_requested_by: Some(StopRequester::AppQuit),
        exit: Some(ExitSummary {
            code: Some(143),
            signal: None,
            stop_requested_by: Some(StopRequester::AppQuit),
            session_end_reason: None,
            reached_session_start: true,
            at: 90,
        }),
        background_tasks: 0,
    }
}

#[test]
fn a_restored_stopped_status_is_inactive() {
    let status = stopped_status();
    let machine = SessionMachine::restore(&status, cfg());
    assert_eq!(machine.status(), status);
    assert!(machine.notices().is_empty());
    let events = [
        status_line(),
        ss("startup"),
        prompt(),
        tool("a", "Bash"),
        exited(Some(0), None),
        lost(),
        stop_req(StopRequester::User),
        session_ended("other"),
        busy(),
    ];
    for e in events {
        let mut rig = Rig::restored(&status, cfg());
        let out = rig.ev(1000, e.clone());
        assert_eq!(out.row, Some("T53"), "{e:?}");
        assert_eq!(out.disposition, Disposition::Ignored, "{e:?}");
        assert!(out.effects.is_empty(), "{e:?}");
        assert!(!out.changed, "{e:?}");
        assert_eq!(rig.status(), status, "{e:?}");
    }
}

#[test]
fn a_launch_from_a_restored_stopped_status_starts_afresh() {
    for (hooks, row) in [(true, "T52"), (false, "T52b")] {
        let mut status = stopped_status();
        status.mode = SignalMode::Activity;
        let mut rig = Rig::restored(&status, cfg());
        let out = rig.ev(1000, launched(true, true, hooks));
        assert_eq!(out.row, Some(row));
        assert_eq!(out.status.state, S::Starting);
        assert!(out.status.exit.is_none());
        assert!(out.status.stop_requested_by.is_none());
        assert!(out.status.last_signal_at.is_none());
        assert_eq!(out.status.since, 1000);
        assert!(rig.m.notices().is_empty());
        assert!(no_notify(&out));
        assert_eq!(
            out.status.mode,
            if hooks {
                SignalMode::Hooks
            } else {
                SignalMode::Activity
            }
        );
    }
}

#[test]
fn every_state_maps_to_its_column() {
    use StateGroup as G;
    let want = [
        (S::Draft, G::Draft),
        (S::Starting, G::Working),
        (S::Running, G::Working),
        (S::NeedsPermission, G::NeedsMe),
        (S::WaitingForMe, G::NeedsMe),
        (S::Stuck, G::NeedsMe),
        (S::Failed, G::NeedsMe),
        (S::Stopped, G::Stopped),
        (S::Ended, G::Ended),
    ];
    assert_eq!(want.len(), SessionState::ALL.len());
    for st in SessionState::ALL {
        let (_, g) = want.iter().find(|(s, _)| *s == st).expect("every state");
        assert_eq!(st.group(), *g, "{st:?}");
    }
    // The five columns, in display order, with their wire names (commands.md section 3).
    let wire: Vec<String> = StateGroup::ALL
        .iter()
        .map(|g| {
            serde_json::to_value(g)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(wire, ["draft", "working", "needsMe", "stopped", "ended"]);
    let mut sorted = StateGroup::ALL;
    sorted.sort();
    assert_eq!(sorted, StateGroup::ALL, "Ord follows the column order");
    // Stopped is inactive and not live (state-machine.md section 2).
    assert!(!S::Stopped.is_live());
    assert!(S::Stopped.is_inactive());
    assert!(S::Stopped.is_exited());
}

#[test]
fn a_stopped_status_round_trips_through_json() {
    let status = stopped_status();
    let json = serde_json::to_value(&status).unwrap();
    assert_eq!(json["state"], "stopped");
    assert_eq!(json["exit"]["stopRequestedBy"], "appQuit");
    let back: SessionStatus = serde_json::from_value(json).unwrap();
    assert_eq!(back, status);
    let st: SessionState = serde_json::from_str("\"stopped\"").unwrap();
    assert_eq!(st, S::Stopped);
}
