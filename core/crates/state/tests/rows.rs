//! Table-driven suite for `docs/contracts/state-machine.md` section 5.3 (required test 1 of
//! section 8).
//!
//! Each case names a starting point reached through the public API only (events fed to a new
//! draft machine, or `restore` for the restart rows), one input, and the outcome written from
//! the contract's table cells: new state, row (and `via`), notification, effects, context
//! visible in `status()` and `notices()`. The expectations are not read from the machine.
//!
//! On top of every case, the rig of `common/mod.rs` checks the universal statements of the
//! contract after every step, setup steps included.
//!
//! A case that disagrees with the contract is a finding. It stays listed in `KNOWN_FAILURES`
//! with the finding's ID so the suite is green and the list stays visible; a listed case
//! that starts to pass fails the suite.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;

#[derive(Clone, Debug)]
enum Chk {
    Tool(Option<(&'static str, i64)>),
    Stuck(Option<StuckReason>),
    Notices(Vec<CardNotice>),
    Mode(SignalMode),
    Exit(Option<ExitSummary>),
    StopBy(Option<StopRequester>),
    Signal(Option<i64>),
    Since(i64),
    State(SessionState),
    BackgroundTasks(u32),
}

struct Case {
    id: String,
    cfg: MachineConfig,
    restore: Option<SessionStatus>,
    setup: Vec<Step>,
    pre: Vec<Chk>,
    input: Step,
    state: SessionState,
    row: Option<&'static str>,
    via: Option<&'static str>,
    notify: Option<NotificationKind>,
    fx: Option<Vec<Fx>>,
    chk: Vec<Chk>,
    then: Vec<Step>,
    after: Vec<Chk>,
}

fn c(
    id: &str,
    setup: Vec<Step>,
    input: Step,
    state: SessionState,
    row: Option<&'static str>,
) -> Case {
    Case {
        id: id.to_string(),
        cfg: cfg(),
        restore: None,
        setup,
        pre: vec![],
        input,
        state,
        row,
        via: None,
        notify: None,
        fx: None,
        chk: vec![],
        then: vec![],
        after: vec![],
    }
}

impl Case {
    fn via(mut self, v: &'static str) -> Self {
        self.via = Some(v);
        self
    }
    fn n(mut self, k: NotificationKind) -> Self {
        self.notify = Some(k);
        self
    }
    fn fx(mut self, v: Vec<Fx>) -> Self {
        self.fx = Some(v);
        self
    }
    fn chk(mut self, k: Chk) -> Self {
        self.chk.push(k);
        self
    }
    fn pre(mut self, k: Chk) -> Self {
        self.pre.push(k);
        self
    }
    fn then(mut self, s: Vec<Step>) -> Self {
        self.then = s;
        self
    }
    fn after(mut self, k: Chk) -> Self {
        self.after.push(k);
        self
    }
    fn cfg(mut self, c: MachineConfig) -> Self {
        self.cfg = c;
        self
    }
    fn restored(mut self, s: SessionStatus) -> Self {
        self.restore = Some(s);
        self
    }
}

fn check(chk: &Chk, st: &SessionStatus, notices: &[CardNotice]) -> Result<(), String> {
    let ok = match chk {
        Chk::Tool(t) => {
            let got = st
                .tool_in_flight
                .as_ref()
                .map(|t| (t.tool_name.clone(), t.since));
            let want = t.map(|(n, s)| (Some(n.to_string()), s));
            if got != want {
                return Err(format!("toolInFlight {got:?}, expected {want:?}"));
            }
            true
        }
        Chk::Stuck(r) => {
            if st.stuck_reason != *r {
                return Err(format!("stuckReason {:?}, expected {r:?}", st.stuck_reason));
            }
            true
        }
        Chk::Notices(n) => {
            if notices != n.as_slice() {
                return Err(format!("notices {notices:?}, expected {n:?}"));
            }
            true
        }
        Chk::Mode(m) => {
            if st.mode != *m {
                return Err(format!("mode {:?}, expected {m:?}", st.mode));
            }
            true
        }
        Chk::Exit(e) => {
            if st.exit != *e {
                return Err(format!("exit {:?}, expected {e:?}", st.exit));
            }
            true
        }
        Chk::StopBy(b) => {
            if st.stop_requested_by != *b {
                return Err(format!(
                    "stopRequestedBy {:?}, expected {b:?}",
                    st.stop_requested_by
                ));
            }
            true
        }
        Chk::Signal(s) => {
            if st.last_signal_at != *s {
                return Err(format!(
                    "lastSignalAt {:?}, expected {s:?}",
                    st.last_signal_at
                ));
            }
            true
        }
        Chk::Since(s) => {
            if st.since != *s {
                return Err(format!("since {}, expected {s}", st.since));
            }
            true
        }
        Chk::State(s) => {
            if st.state != *s {
                return Err(format!("state {:?}, expected {s:?}", st.state));
            }
            true
        }
        Chk::BackgroundTasks(n) => {
            if st.background_tasks != *n {
                return Err(format!(
                    "backgroundTasks {}, expected {n}",
                    st.background_tasks
                ));
            }
            true
        }
    };
    debug_assert!(ok);
    Ok(())
}

/// Runs a case; returns the rows the machine reported (for the observed-coverage check).
fn run_case_inner(k: &Case) -> Result<BTreeSet<String>, String> {
    let mut rig = match &k.restore {
        Some(s) => Rig::restored(s, k.cfg),
        None => Rig::new(k.cfg),
    };
    rig.run(&k.setup);
    for p in &k.pre {
        check(p, &rig.status(), &rig.m.notices()).map_err(|e| format!("precondition: {e}"))?;
    }
    let out = rig.input(k.input.at, &k.input.i);
    if out.status.state != k.state {
        return Err(format!(
            "state {:?}, expected {:?} (row {:?}, via {:?})",
            out.status.state, k.state, out.row, out.via
        ));
    }
    if out.row != k.row {
        return Err(format!("row {:?}, expected {:?}", out.row, k.row));
    }
    if out.via != k.via {
        return Err(format!("via {:?}, expected {:?}", out.via, k.via));
    }
    if notify_of(&out) != k.notify {
        return Err(format!(
            "notify {:?}, expected {:?}",
            notify_of(&out),
            k.notify
        ));
    }
    if let Some(want) = &k.fx {
        let got: Vec<Fx> = out.effects.iter().map(fx_of).collect();
        let mut want = want.clone();
        if let Some(n) = k.notify {
            want.push(Fx::Notify(n));
        }
        if got != want {
            return Err(format!("effects {got:?}, expected {want:?}"));
        }
    }
    for chk in &k.chk {
        check(chk, &out.status, &rig.m.notices())?;
    }
    if !k.then.is_empty() || !k.after.is_empty() {
        rig.run(&k.then);
        for chk in &k.after {
            check(chk, &rig.status(), &rig.m.notices()).map_err(|e| format!("after: {e}"))?;
        }
    }
    Ok(rig.rows_seen.clone())
}

fn run_case(k: &Case) -> Result<BTreeSet<String>, String> {
    match catch_unwind(AssertUnwindSafe(|| run_case_inner(k))) {
        Ok(r) => r,
        Err(p) => Err(if let Some(s) = p.downcast_ref::<String>() {
            format!("invariant: {s}")
        } else if let Some(s) = p.downcast_ref::<&str>() {
            format!("invariant: {s}")
        } else {
            "panic".to_string()
        }),
    }
}

// ---- vocabulary --------------------------------------------------------------------------

fn pd(tool: &str, reason: Option<&str>, at: i64) -> CardNotice {
    CardNotice::PermissionDenied {
        tool_name: tool.into(),
        reason: reason.map(Into::into),
        at,
    }
}
fn te(error: &str, at: i64) -> CardNotice {
    CardNotice::TurnError {
        error: error.into(),
        at,
    }
}
const ANS: CardNotice = CardNotice::AnswerPromptInTerminal;
const DEG: CardNotice = CardNotice::DegradedMode;

fn fails(n: usize, from: i64) -> Vec<Step> {
    (0..n as i64).map(|i| ev(from + i, fail(None))).collect()
}
fn rf(count: u32) -> Option<StuckReason> {
    Some(StuckReason::RepeatedToolFailures { count })
}
fn exit_sum(
    code: Option<i32>,
    signal: Option<i32>,
    by: Option<StopRequester>,
    reason: Option<&str>,
    at: i64,
) -> ExitSummary {
    ExitSummary {
        code,
        signal,
        stop_requested_by: by,
        session_end_reason: reason.map(Into::into),
        reached_session_start: true,
        at,
    }
}
/// The same exit of a launch that produced no session evidence.
fn unreached(mut e: ExitSummary) -> ExitSummary {
    e.reached_session_start = false;
    e
}
fn rs(
    state: SessionState,
    since: i64,
    mode: SignalMode,
    last_signal: Option<i64>,
    stop: Option<StopRequester>,
    stuck: Option<StuckReason>,
) -> SessionStatus {
    SessionStatus {
        state,
        since,
        tool_in_flight: None,
        stuck_reason: stuck,
        mode,
        last_signal_at: last_signal,
        stop_requested_by: stop,
        exit: None,
        background_tasks: 0,
    }
}

// ---- the table ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn cases() -> Vec<Case> {
    use StopRequester::{AppQuit, User};
    let mut v: Vec<Case> = Vec::new();

    // ===== 5.3.1 global rows =============================================================

    // T29: processLost, from a restored live machine and from a live one.
    for (st, mode, stuck) in [
        (S::Starting, SignalMode::Hooks, None),
        (S::Running, SignalMode::Hooks, None),
        (S::NeedsPermission, SignalMode::Hooks, None),
        (S::WaitingForMe, SignalMode::Hooks, None),
        (S::Stuck, SignalMode::Hooks, Some(StuckReason::RateLimit)),
        (S::Running, SignalMode::Activity, None),
    ] {
        v.push(
            c(
                &format!("T29/restored-{st:?}-{mode:?}"),
                vec![],
                ev(5000, lost()),
                S::Stopped,
                Some("T29"),
            )
            .restored(rs(st, 100, mode, Some(150), None, stuck))
            .fx(vec![])
            .chk(Chk::Exit(Some(exit_sum(
                None,
                None,
                None,
                Some("appExited"),
                5000,
            ))))
            .chk(Chk::Since(5000))
            .chk(Chk::Signal(Some(150)))
            .chk(Chk::Stuck(None))
            .chk(Chk::Notices(vec![])),
        );
    }
    v.push(
        c(
            "T29/restored-with-stop-request",
            vec![],
            ev(5000, lost()),
            S::Stopped,
            Some("T29"),
        )
        .restored(rs(
            S::Running,
            100,
            SignalMode::Hooks,
            None,
            Some(User),
            None,
        ))
        .chk(Chk::Exit(Some(exit_sum(
            None,
            None,
            Some(User),
            Some("appExited"),
            5000,
        ))))
        .chk(Chk::StopBy(Some(User))),
    );
    v.push(
        c(
            "T29/live-tool-in-flight",
            running_tool(),
            ev(5000, lost()),
            S::Stopped,
            Some("T29"),
        )
        .fx(vec![Fx::Cancel(TT)])
        .chk(Chk::Tool(None))
        .chk(Chk::Exit(Some(exit_sum(
            None,
            None,
            None,
            Some("appExited"),
            5000,
        )))),
    );
    v.push(
        c(
            "T29/live-start-notice",
            concat(&[starting(true), vec![fire(10_000, SQ)]]),
            ev(11_000, lost()),
            S::Stopped,
            Some("T29"),
        )
        .pre(Chk::Notices(vec![ANS]))
        .fx(vec![Fx::Cancel(DG)])
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T29/keeps-session-end-reason",
            concat(&[running(), vec![ev(400, session_ended("other"))]]),
            ev(5000, lost()),
            S::Stopped,
            Some("T29"),
        )
        .chk(Chk::Exit(Some(exit_sum(
            None,
            None,
            None,
            Some("other"),
            5000,
        )))),
    );
    v.push(
        c(
            "T29/keeps-stop-request",
            concat(&[running(), vec![ev(400, stop_req(AppQuit))]]),
            ev(5000, lost()),
            S::Stopped,
            Some("T29"),
        )
        .chk(Chk::Exit(Some(exit_sum(
            None,
            None,
            Some(AppQuit),
            Some("appExited"),
            5000,
        ))))
        .chk(Chk::StopBy(Some(AppQuit))),
    );

    // T29b: every event but processLost on a restored live machine.
    for (name, e) in [
        ("statusLine", status_line()),
        ("stopRequested", stop_req(User)),
        ("launched", launched(true, true, true)),
        ("processExited", exited(Some(0), None)),
        ("sessionEnded", session_ended("other")),
        ("toolStarted", tool("a", "Bash")),
        ("terminalBusy", busy()),
    ] {
        v.push(
            c(
                &format!("T29b/{name}"),
                vec![],
                ev(5000, e),
                S::Running,
                Some("T29b"),
            )
            .restored(rs(
                S::Running,
                100,
                SignalMode::Hooks,
                Some(150),
                None,
                None,
            ))
            .fx(vec![])
            .chk(Chk::Signal(Some(150)))
            .chk(Chk::StopBy(None))
            .chk(Chk::Since(100)),
        );
    }
    v.push(
        c(
            "T29b/timerFired",
            vec![],
            fire(5000, SL),
            S::WaitingForMe,
            Some("T29b"),
        )
        .restored(rs(
            S::WaitingForMe,
            100,
            SignalMode::Hooks,
            None,
            None,
            None,
        ))
        .fx(vec![]),
    );
    v.push(
        c(
            "T29b/starting",
            vec![],
            ev(5000, ss("startup")),
            S::Starting,
            Some("T29b"),
        )
        .restored(rs(S::Starting, 100, SignalMode::Hooks, None, None, None))
        .fx(vec![]),
    );

    // T54: a timer fire that is not current.
    v.push(
        c(
            "T54/old-generation-starting",
            starting(true),
            fire_old(10_000, SQ),
            S::Starting,
            Some("T54"),
        )
        .fx(vec![])
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T54/future-generation",
            starting(true),
            fire_future(10_000, SQ),
            S::Starting,
            Some("T54"),
        )
        .fx(vec![])
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T54/slot-cancelled-by-tool",
            running_tool(),
            fire_old(300_100, SL),
            S::Running,
            Some("T54"),
        )
        .fx(vec![])
        .chk(Chk::Tool(Some(("Bash", 200))))
        .chk(Chk::Signal(Some(200))),
    );
    v.push(
        c(
            "T54/slot-restarted-by-signal",
            concat(&[running(), vec![ev(5000, status_line())]]),
            fire_old(300_100, SL),
            S::Running,
            Some("T54"),
        )
        .fx(vec![])
        .then(vec![fire(305_000, SL)])
        .after(Chk::State(S::Stuck))
        .after(Chk::Stuck(Some(StuckReason::Silence { since: Some(5000) }))),
    );
    v.push(
        c(
            "T54/never-armed-in-waiting",
            waiting(),
            fire(9000, SL),
            S::WaitingForMe,
            Some("T54"),
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "T54/does-not-clear-armed",
            running(),
            fire_old(1000, SL),
            S::Running,
            Some("T54"),
        )
        .fx(vec![])
        .then(vec![fire(300_100, SL)])
        .after(Chk::State(S::Stuck)),
    );
    v.push(
        c(
            "T54/ended",
            ended_by_stop(),
            fire_old(9000, SQ),
            S::Ended,
            Some("T54"),
        )
        .fx(vec![]),
    );
    v.push(c("T54/draft", vec![], fire(10, SQ), S::Draft, Some("T54")).fx(vec![]));

    // T53: inactive states ignore everything but `launched`.
    for (name, e) in [
        ("promptSubmitted", prompt()),
        ("stopRequested", stop_req(User)),
        ("processExited", exited(Some(0), None)),
        ("processLost", lost()),
        ("sessionStarted", ss("startup")),
        ("terminalBusy", busy()),
    ] {
        v.push(
            c(
                &format!("T53/draft-{name}"),
                vec![],
                ev(5, e),
                S::Draft,
                Some("T53"),
            )
            .fx(vec![])
            .chk(Chk::Signal(None)),
        );
    }
    for (name, e) in [
        ("statusLine", status_line()),
        ("toolStarted", tool("a", "Bash")),
        ("processExited", exited(Some(1), None)),
        ("processLost", lost()),
        ("sessionEnded", session_ended("other")),
        ("stopRequested", stop_req(User)),
    ] {
        v.push(
            c(
                &format!("T53/ended-{name}"),
                ended_by_stop(),
                ev(9000, e.clone()),
                S::Ended,
                Some("T53"),
            )
            .fx(vec![])
            .chk(Chk::Exit(Some(exit_sum(
                Some(0),
                None,
                Some(User),
                None,
                600,
            ))))
            .chk(Chk::Since(600)),
        );
        v.push(
            c(
                &format!("T53/failed-{name}"),
                failed_code1(),
                ev(9000, e.clone()),
                S::Failed,
                Some("T53"),
            )
            .fx(vec![])
            .chk(Chk::Exit(Some(exit_sum(Some(1), None, None, None, 600)))),
        );
        v.push(
            c(
                &format!("T53/stopped-{name}"),
                stopped_by_quit(),
                ev(9000, e.clone()),
                S::Stopped,
                Some("T53"),
            )
            .fx(vec![])
            .chk(Chk::Exit(Some(exit_sum(
                Some(143),
                None,
                Some(AppQuit),
                None,
                600,
            ))))
            .chk(Chk::Since(600)),
        );
        v.push(
            c(
                &format!("T53/restored-stopped-{name}"),
                vec![],
                ev(9000, e.clone()),
                S::Stopped,
                Some("T53"),
            )
            .restored(SessionStatus {
                exit: Some(exit_sum(None, None, None, Some("appExited"), 90)),
                ..rs(S::Stopped, 90, SignalMode::Hooks, Some(80), None, None)
            })
            .fx(vec![])
            .chk(Chk::Exit(Some(exit_sum(
                None,
                None,
                None,
                Some("appExited"),
                90,
            ))))
            .chk(Chk::Since(90))
            .chk(Chk::Signal(Some(80))),
        );
    }

    // T55: a launch of a live card.
    for (name, setup, st) in [
        ("starting", starting(true), S::Starting),
        ("running", running(), S::Running),
        ("needsPermission", needs_permission(), S::NeedsPermission),
        ("waitingForMe", waiting(), S::WaitingForMe),
        ("stuck", stuck_silence(), S::Stuck),
    ] {
        v.push(
            c(
                &format!("T55/{name}"),
                setup,
                ev(9000, launched(true, true, true)),
                st,
                Some("T55"),
            )
            .fx(vec![]),
        );
    }

    // T27: stopRequested on a live machine.
    for (name, setup, st) in [
        ("starting", starting(true), S::Starting),
        ("running", running(), S::Running),
        ("needsPermission", needs_permission(), S::NeedsPermission),
        ("waitingForMe", waiting(), S::WaitingForMe),
        ("stuck", stuck_silence(), S::Stuck),
    ] {
        v.push(
            c(
                &format!("T27/{name}-user"),
                setup.clone(),
                ev(9000, stop_req(User)),
                st,
                Some("T27"),
            )
            .fx(vec![])
            .chk(Chk::StopBy(Some(User)))
            .chk(Chk::Since(match st {
                S::Starting => 0,
                S::Stuck => 300_100,
                S::NeedsPermission => 300,
                _ => 100,
            })),
        );
    }
    v.push(
        c(
            "T27/appQuit",
            waiting(),
            ev(9000, stop_req(AppQuit)),
            S::WaitingForMe,
            Some("T27"),
        )
        .chk(Chk::StopBy(Some(AppQuit))),
    );
    v.push(
        c(
            "T27/user-stop-not-replaced-by-app-quit",
            concat(&[running(), vec![ev(400, stop_req(User))]]),
            ev(500, stop_req(AppQuit)),
            S::Running,
            Some("T27"),
        )
        .fx(vec![])
        .chk(Chk::StopBy(Some(User))),
    );
    v.push(
        c(
            "T27/later-request-wins",
            concat(&[running(), vec![ev(400, stop_req(AppQuit))]]),
            ev(500, stop_req(User)),
            S::Running,
            Some("T27"),
        )
        .chk(Chk::StopBy(Some(User))),
    );

    // T28: exit after a stop request: ended, no notification.
    v.push(
        c(
            "T28/sigterm-143",
            concat(&[running(), vec![ev(500, stop_req(User))]]),
            ev(600, exited(Some(143), None)),
            S::Ended,
            Some("T28"),
        )
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Exit(Some(exit_sum(
            Some(143),
            None,
            Some(User),
            None,
            600,
        ))))
        .chk(Chk::Since(600)),
    );
    v.push(
        c(
            "T28/sighup-129",
            concat(&[
                running(),
                vec![ev(500, stop_req(User)), ev(520, session_ended("other"))],
            ]),
            ev(600, exited(Some(129), None)),
            S::Ended,
            Some("T28"),
        )
        .chk(Chk::Exit(Some(exit_sum(
            Some(129),
            None,
            Some(User),
            Some("other"),
            600,
        )))),
    );
    v.push(
        c(
            "T28/signal-with-stop-is-ended-not-failed",
            concat(&[waiting(), vec![ev(500, stop_req(User))]]),
            ev(600, exited(None, Some(15))),
            S::Ended,
            Some("T28"),
        )
        .chk(Chk::Exit(Some(exit_sum(
            None,
            Some(15),
            Some(User),
            None,
            600,
        )))),
    );
    v.push(
        c(
            "T28/no-code-no-signal-with-stop",
            concat(&[waiting(), vec![ev(500, stop_req(User))]]),
            ev(600, exited(None, None)),
            S::Ended,
            Some("T28"),
        )
        .chk(Chk::Exit(Some(exit_sum(None, None, Some(User), None, 600)))),
    );
    v.push(
        c(
            "T28/starting-clears-both-start-timers",
            concat(&[starting(true), vec![ev(500, stop_req(User))]]),
            ev(600, exited(Some(0), None)),
            S::Ended,
            Some("T28"),
        )
        .fx(vec![Fx::Cancel(SQ), Fx::Cancel(DG)]),
    );
    v.push(
        c(
            "T28/rmStart-and-clear",
            concat(&[
                starting(true),
                vec![fire(10_000, SQ), ev(10_100, stop_req(User))],
            ]),
            ev(10_200, exited(Some(0), None)),
            S::Ended,
            Some("T28"),
        )
        .pre(Chk::Notices(vec![ANS]))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T28/clears-tool-in-flight",
            concat(&[running_tool(), vec![ev(500, stop_req(User))]]),
            ev(600, exited(Some(0), None)),
            S::Ended,
            Some("T28"),
        )
        .fx(vec![Fx::Cancel(TT)])
        .chk(Chk::Tool(None)),
    );
    v.push(
        c(
            "T28/clears-stuck",
            concat(&[stuck_silence(), vec![ev(400_000, stop_req(User))]]),
            ev(400_100, exited(Some(0), None)),
            S::Ended,
            Some("T28"),
        )
        .fx(vec![])
        .chk(Chk::Stuck(None)),
    );
    v.push(c(
        "T28/from-needsPermission",
        concat(&[needs_permission(), vec![ev(500, stop_req(User))]]),
        ev(600, exited(Some(0), None)),
        S::Ended,
        Some("T28"),
    ));
    v.push(
        c(
            "T28/user-stop-then-app-quit-is-ended",
            concat(&[
                running(),
                vec![ev(500, stop_req(User)), ev(550, stop_req(AppQuit))],
            ]),
            ev(600, exited(Some(143), None)),
            S::Ended,
            Some("T28"),
        )
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Exit(Some(exit_sum(
            Some(143),
            None,
            Some(User),
            None,
            600,
        )))),
    );

    // T28e: exit after an app quit: stopped, whatever the exit, no notification.
    for (name, setup, st) in [
        ("starting", starting(true), S::Starting),
        ("running", running(), S::Running),
        ("needsPermission", needs_permission(), S::NeedsPermission),
        ("waitingForMe", waiting(), S::WaitingForMe),
        ("stuck", stuck_silence(), S::Stuck),
    ] {
        for (exit_name, code, signal) in [
            ("code-143", Some(143), None),
            ("code-0", Some(0), None),
            ("signal-15", None, Some(15)),
            ("neither", None, None),
        ] {
            v.push(
                c(
                    &format!("T28e/{name}-{exit_name}"),
                    concat(&[setup.clone(), vec![ev(400_000, stop_req(AppQuit))]]),
                    ev(400_100, exited(code, signal)),
                    S::Stopped,
                    Some("T28e"),
                )
                .chk(Chk::Exit(Some(ExitSummary {
                    code,
                    signal,
                    stop_requested_by: Some(AppQuit),
                    session_end_reason: None,
                    reached_session_start: st != S::Starting,
                    at: 400_100,
                })))
                .chk(Chk::Since(400_100))
                .chk(Chk::Tool(None))
                .chk(Chk::Stuck(None)),
            );
        }
    }
    v.push(
        c(
            "T28e/app-quit-then-user-stop-is-ended",
            concat(&[
                running(),
                vec![ev(500, stop_req(AppQuit)), ev(550, stop_req(User))],
            ]),
            ev(600, exited(Some(143), None)),
            S::Ended,
            Some("T28"),
        )
        .chk(Chk::StopBy(Some(User))),
    );
    v.push(
        c(
            "T28e/rmStart-and-clear",
            concat(&[
                starting(true),
                vec![fire(10_000, SQ), ev(10_100, stop_req(AppQuit))],
            ]),
            ev(10_200, exited(Some(143), None)),
            S::Stopped,
            Some("T28e"),
        )
        .pre(Chk::Notices(vec![ANS]))
        .fx(vec![Fx::Cancel(DG)])
        .chk(Chk::Notices(vec![])),
    );

    // T28a: no stop request, a signal.
    v.push(
        c(
            "T28a/sigkill",
            running(),
            ev(600, exited(None, Some(9))),
            S::Failed,
            Some("T28a"),
        )
        .n(NK::Failed)
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Exit(Some(exit_sum(None, Some(9), None, None, 600))))
        .chk(Chk::Since(600)),
    );
    v.push(
        c(
            "T28a/signal-wins-over-code",
            running(),
            ev(600, exited(Some(137), Some(9))),
            S::Failed,
            Some("T28a"),
        )
        .n(NK::Failed)
        .chk(Chk::Exit(Some(exit_sum(
            Some(137),
            Some(9),
            None,
            None,
            600,
        )))),
    );
    v.push(
        c(
            "T28a/keeps-session-end-reason",
            concat(&[waiting(), vec![ev(400, session_ended("other"))]]),
            ev(600, exited(None, Some(1))),
            S::Failed,
            Some("T28a"),
        )
        .n(NK::Failed)
        .chk(Chk::Exit(Some(exit_sum(
            None,
            Some(1),
            None,
            Some("other"),
            600,
        )))),
    );

    // T28b: clean exit.
    v.push(
        c(
            "T28b/code-0",
            running(),
            ev(600, exited(Some(0), None)),
            S::Ended,
            Some("T28b"),
        )
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Exit(Some(exit_sum(Some(0), None, None, None, 600)))),
    );
    v.push(
        c(
            "T28b/after-prompt-input-exit",
            concat(&[waiting(), vec![ev(400, session_ended("prompt_input_exit"))]]),
            ev(450, exited(Some(0), None)),
            S::Ended,
            Some("T28b"),
        )
        .chk(Chk::Exit(Some(exit_sum(
            Some(0),
            None,
            None,
            Some("prompt_input_exit"),
            450,
        )))),
    );

    // T28c: non-zero exit, no signal.
    v.push(
        c(
            "T28c/code-1",
            running(),
            ev(600, exited(Some(1), None)),
            S::Failed,
            Some("T28c"),
        )
        .n(NK::Failed)
        .chk(Chk::Exit(Some(exit_sum(Some(1), None, None, None, 600)))),
    );
    v.push(
        c(
            "T28c/code-1-before-any-signal",
            starting(true),
            ev(600, exited(Some(1), None)),
            S::Failed,
            Some("T28c"),
        )
        .n(NK::Failed)
        .chk(Chk::Exit(Some(unreached(exit_sum(
            Some(1),
            None,
            None,
            None,
            600,
        ))))),
    );
    v.push(
        c(
            "T28c/143-without-app-request",
            running(),
            ev(600, exited(Some(143), None)),
            S::Failed,
            Some("T28c"),
        )
        .n(NK::Failed),
    );
    v.push(
        c(
            "T28c/bad-resume",
            concat(&[starting(true), vec![ev(500, session_ended("other"))]]),
            ev(600, exited(Some(1), None)),
            S::Failed,
            Some("T28c"),
        )
        .n(NK::Failed)
        .fx(vec![Fx::Cancel(SQ), Fx::Cancel(DG)])
        .chk(Chk::Exit(Some(exit_sum(
            Some(1),
            None,
            None,
            Some("other"),
            600,
        )))),
    );

    // T28d: neither code nor signal.
    v.push(
        c(
            "T28d/unclassified",
            running(),
            ev(600, exited(None, None)),
            S::Failed,
            Some("T28d"),
        )
        .n(NK::Failed)
        .chk(Chk::Exit(Some(exit_sum(None, None, None, None, 600)))),
    );
    for (name, setup) in [
        ("needsPermission-code1", needs_permission()),
        ("stuck-code1", stuck_rate_limit()),
        ("waitingForMe-code1", waiting()),
    ] {
        v.push(
            c(
                &format!("T28c/{name}"),
                setup,
                ev(500_000, exited(Some(1), None)),
                S::Failed,
                Some("T28c"),
            )
            .n(NK::Failed),
        );
    }

    // T08 / T26: SessionEnd alone never ends the card.
    v.push(
        c(
            "T08/starting-bad-resume",
            starting(true),
            ev(500, session_ended("other")),
            S::Starting,
            Some("T08"),
        )
        .fx(vec![])
        .chk(Chk::Signal(Some(500)))
        .then(vec![ev(600, exited(Some(1), None))])
        .after(Chk::Exit(Some(exit_sum(
            Some(1),
            None,
            None,
            Some("other"),
            600,
        )))),
    );
    v.push(
        c(
            "T08/activity-starting",
            starting_activity(),
            ev(500, session_ended("other")),
            S::Starting,
            Some("T08"),
        )
        .fx(vec![]),
    );
    for (name, setup, st, fx) in [
        (
            "running",
            running(),
            S::Running,
            vec![Fx::Start(SL, 300_000)],
        ),
        (
            "needsPermission",
            needs_permission(),
            S::NeedsPermission,
            vec![],
        ),
        ("waitingForMe", waiting(), S::WaitingForMe, vec![]),
        ("stuck-silence", stuck_silence(), S::Stuck, vec![]),
        ("stuck-rateLimit", stuck_rate_limit(), S::Stuck, vec![]),
        (
            "activity-waiting",
            activity_waiting(),
            S::WaitingForMe,
            vec![],
        ),
        ("activity-running", activity_running(), S::Running, vec![]),
    ] {
        v.push(
            c(
                &format!("T26/{name}"),
                setup,
                ev(900_000, session_ended("prompt_input_exit")),
                st,
                Some("T26"),
            )
            .fx(fx)
            .chk(Chk::Signal(Some(900_000)))
            .then(vec![ev(900_100, exited(Some(0), None))])
            .after(Chk::Exit(Some(exit_sum(
                Some(0),
                None,
                None,
                Some("prompt_input_exit"),
                900_100,
            ))))
            .after(Chk::State(S::Ended)),
        );
    }

    // T33 / T33b: late hooks in degraded mode.
    v.push(
        c(
            "T33/sessionStarted-with-initial-prompt",
            degraded_waiting(),
            ev(61_000, ss("startup")),
            S::Running,
            Some("T33"),
        )
        .pre(Chk::Notices(vec![DEG]))
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T33/sessionStarted-without-initial-prompt",
            concat(&[starting(false), vec![fire(60_000, DG)]]),
            ev(61_000, ss("startup")),
            S::WaitingForMe,
            Some("T33"),
        )
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T33/late-turnStopped",
            degraded_running(),
            ev(70_000, turn_stopped()),
            S::WaitingForMe,
            Some("T17"),
        )
        .via("T33")
        .n(NK::WaitingForMe)
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T33/late-permission-running",
            degraded_running(),
            ev(70_000, perm("Bash")),
            S::NeedsPermission,
            Some("T15"),
        )
        .via("T33")
        .n(NK::NeedsPermission)
        .chk(Chk::Mode(SignalMode::Hooks)),
    );
    v.push(
        c(
            "T33/late-permission-waiting",
            degraded_waiting(),
            ev(70_000, perm("Bash")),
            S::NeedsPermission,
            Some("T46"),
        )
        .via("T33")
        .n(NK::NeedsPermission),
    );
    v.push(
        c(
            "T33/late-prompt-waiting",
            degraded_waiting(),
            ev(70_000, prompt()),
            S::Running,
            Some("T45"),
        )
        .via("T33")
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T33/late-tool-running",
            degraded_running(),
            ev(70_000, tool("a", "Bash")),
            S::Running,
            Some("T11"),
        )
        .via("T33")
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 70_000))))
        .chk(Chk::Mode(SignalMode::Hooks)),
    );
    v.push(
        c(
            "T33/late-idlePrompt",
            degraded_running(),
            ev(70_000, idle()),
            S::WaitingForMe,
            Some("T20"),
        )
        .via("T33")
        .n(NK::WaitingForMe),
    );
    v.push(
        c(
            "T33/late-otherHook",
            degraded_waiting(),
            ev(70_000, other("Notification")),
            S::WaitingForMe,
            Some("T47"),
        )
        .via("T33")
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T33/statusLine-is-not-a-HOOK",
            degraded_waiting(),
            ev(70_000, status_line()),
            S::WaitingForMe,
            None,
        )
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Notices(vec![DEG])),
    );
    v.push(
        c(
            "T33/sessionEnded-excluded",
            degraded_waiting(),
            ev(70_000, session_ended("other")),
            S::WaitingForMe,
            Some("T26"),
        )
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Notices(vec![DEG])),
    );
    v.push(
        c(
            "T33b/running-sessionStarted",
            activity_running(),
            ev(5000, ss("startup")),
            S::Running,
            Some("T33b"),
        )
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Activity)),
    );
    v.push(
        c(
            "T33b/waiting-turnStopped",
            activity_waiting(),
            ev(5000, turn_stopped()),
            S::WaitingForMe,
            Some("T33b"),
        )
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Activity)),
    );
    v.push(
        c(
            "T33b/starting-prompt",
            starting_activity(),
            ev(5000, prompt()),
            S::Starting,
            Some("T33b"),
        )
        .fx(vec![]),
    );

    // ===== 5.3.2 draft, ended, failed ====================================================
    v.push(
        c(
            "T01/prompt",
            vec![],
            ev(5, launched(false, true, true)),
            S::Starting,
            Some("T01"),
        )
        .fx(vec![Fx::Start(SQ, 10_000), Fx::Start(DG, 60_000)])
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Since(5)),
    );
    v.push(
        c(
            "T01/no-prompt-resume",
            vec![],
            ev(5, launched(true, false, true)),
            S::Starting,
            Some("T01"),
        )
        .fx(vec![Fx::Start(SQ, 10_000), Fx::Start(DG, 60_000)]),
    );
    v.push(
        c(
            "T01b/generic",
            vec![],
            ev(5, launched(false, true, false)),
            S::Starting,
            Some("T01b"),
        )
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Since(5)),
    );
    v.push(
        c(
            "T52/after-clean-end",
            ended_by_stop(),
            ev(5000, launched(true, true, true)),
            S::Starting,
            Some("T52"),
        )
        .fx(vec![Fx::Start(SQ, 10_000), Fx::Start(DG, 60_000)])
        .chk(Chk::Exit(None))
        .chk(Chk::StopBy(None))
        .chk(Chk::Signal(None))
        .chk(Chk::Mode(SignalMode::Hooks))
        .chk(Chk::Notices(vec![]))
        .chk(Chk::Since(5000)),
    );
    v.push(
        c(
            "T52/after-failure-with-notices",
            concat(&[
                running(),
                vec![
                    ev(200, denied("Bash", None)),
                    ev(210, turn_failed("server_error")),
                    ev(300, exited(Some(2), None)),
                ],
            ]),
            ev(5000, launched(false, false, true)),
            S::Starting,
            Some("T52"),
        )
        .pre(Chk::State(S::Failed))
        .pre(Chk::Notices(vec![
            pd("Bash", None, 200),
            te("server_error", 210),
        ]))
        .fx(vec![Fx::Start(SQ, 10_000), Fx::Start(DG, 60_000)])
        .chk(Chk::Notices(vec![]))
        .chk(Chk::Exit(None)),
    );
    v.push(
        c(
            "T52/restored-ended",
            vec![],
            ev(5000, launched(true, true, true)),
            S::Starting,
            Some("T52"),
        )
        .restored(SessionStatus {
            exit: Some(exit_sum(Some(0), None, None, None, 90)),
            ..rs(S::Ended, 90, SignalMode::Hooks, Some(80), None, None)
        })
        .fx(vec![Fx::Start(SQ, 10_000), Fx::Start(DG, 60_000)])
        .chk(Chk::Exit(None))
        .chk(Chk::Signal(None)),
    );
    for (name, hooks, row, fx, mode) in [
        (
            "hooks",
            true,
            "T52",
            vec![Fx::Start(SQ, 10_000), Fx::Start(DG, 60_000)],
            SignalMode::Hooks,
        ),
        ("generic", false, "T52b", vec![], SignalMode::Activity),
    ] {
        v.push(
            c(
                &format!("{row}/after-app-quit-{name}"),
                stopped_by_quit(),
                ev(5000, launched(false, true, hooks)),
                S::Starting,
                Some(row),
            )
            .pre(Chk::State(S::Stopped))
            .fx(fx.clone())
            .chk(Chk::Exit(None))
            .chk(Chk::StopBy(None))
            .chk(Chk::Signal(None))
            .chk(Chk::Mode(mode))
            .chk(Chk::Notices(vec![]))
            .chk(Chk::Since(5000)),
        );
        v.push(
            c(
                &format!("{row}/restored-stopped-{name}"),
                vec![],
                ev(5000, launched(true, true, hooks)),
                S::Starting,
                Some(row),
            )
            .restored(SessionStatus {
                exit: Some(exit_sum(None, None, Some(User), Some("appExited"), 90)),
                ..rs(
                    S::Stopped,
                    90,
                    SignalMode::Hooks,
                    Some(80),
                    Some(User),
                    None,
                )
            })
            .fx(fx)
            .chk(Chk::Exit(None))
            .chk(Chk::StopBy(None))
            .chk(Chk::Signal(None))
            .chk(Chk::Mode(mode))
            .chk(Chk::Notices(vec![])),
        );
    }
    v.push(
        c(
            "T52b/generic-relaunch",
            concat(&[
                starting_activity(),
                vec![ev(500, busy()), ev(900, exited(Some(1), None))],
            ]),
            ev(5000, launched(false, false, false)),
            S::Starting,
            Some("T52b"),
        )
        .pre(Chk::State(S::Failed))
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Exit(None)),
    );
    v.push(
        c(
            "T52/mode-resets-to-hooks",
            concat(&[
                starting_activity(),
                vec![ev(500, busy()), ev(900, exited(Some(0), None))],
            ]),
            ev(5000, launched(false, true, true)),
            S::Starting,
            Some("T52"),
        )
        .pre(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Mode(SignalMode::Hooks)),
    );

    // ===== 5.3.3 starting ================================================================
    v.push(
        c(
            "T02/prompt",
            starting(true),
            ev(100, ss("startup")),
            S::Running,
            Some("T02"),
        )
        .fx(vec![Fx::Cancel(SQ), Fx::Cancel(DG), Fx::Start(SL, 300_000)])
        .chk(Chk::Since(100))
        .chk(Chk::Signal(Some(100))),
    );
    v.push(
        c(
            "T02/after-answer-notice",
            concat(&[starting(true), vec![fire(10_000, SQ)]]),
            ev(10_500, ss("startup")),
            S::Running,
            Some("T02"),
        )
        .pre(Chk::Notices(vec![ANS]))
        .fx(vec![Fx::Cancel(DG), Fx::Start(SL, 300_000)])
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T03/no-prompt",
            starting(false),
            ev(100, ss("startup")),
            S::WaitingForMe,
            Some("T03"),
        )
        .fx(vec![Fx::Cancel(SQ), Fx::Cancel(DG)])
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T03/after-answer-notice",
            concat(&[starting(false), vec![fire(10_000, SQ)]]),
            ev(10_500, ss("resume")),
            S::WaitingForMe,
            Some("T03"),
        )
        .chk(Chk::Notices(vec![])),
    );

    // T04: the first hook is not SessionStart (lost relay): running→ then the Running row.
    let t04: Vec<(&str, E, S, &'static str, Option<NK>)> = vec![
        ("promptSubmitted", prompt(), S::Running, "T10", None),
        ("toolStarted", tool("a", "Bash"), S::Running, "T11", None),
        ("toolSucceeded", ok_anon(), S::Running, "T12", None),
        ("toolFailed", fail(None), S::Running, "T13", None),
        (
            "toolFailed-interrupt",
            fail_int(None),
            S::Running,
            "T13b",
            None,
        ),
        ("toolBatchFinished", batch(0), S::Running, "T14", None),
        (
            "permissionDenied",
            denied("Bash", None),
            S::Running,
            "T16",
            None,
        ),
        (
            "turnStopped",
            turn_stopped(),
            S::WaitingForMe,
            "T17",
            Some(NK::WaitingForMe),
        ),
        (
            "turnFailed-rateLimit",
            turn_failed("rate_limit"),
            S::Stuck,
            "T18",
            Some(NK::Stuck),
        ),
        (
            "turnFailed-other",
            turn_failed("server_error"),
            S::WaitingForMe,
            "T19",
            Some(NK::WaitingForMe),
        ),
        (
            "idlePrompt",
            idle(),
            S::WaitingForMe,
            "T20",
            Some(NK::WaitingForMe),
        ),
    ];
    for (name, e, st, row, n) in t04 {
        let mut k = c(
            &format!("T04/{name}"),
            starting(true),
            ev(500, e),
            st,
            Some(row),
        )
        .via("T04")
        .chk(Chk::Notices(match row {
            "T16" => vec![pd("Bash", None, 500)],
            "T19" => vec![te("server_error", 500)],
            _ => vec![],
        }));
        if let Some(n) = n {
            k = k.n(n);
        }
        v.push(k);
    }
    v.push(
        c(
            "T04/removes-start-notices",
            concat(&[starting(true), vec![fire(10_000, SQ)]]),
            ev(500, prompt()),
            S::Running,
            Some("T10"),
        )
        .via("T04")
        .pre(Chk::Notices(vec![ANS]))
        .chk(Chk::Notices(vec![]))
        .fx(vec![Fx::Cancel(DG), Fx::Start(SL, 300_000)]),
    );
    v.push(
        c(
            "T04/tool-cancels-silence-arms-tooltimeout",
            starting(true),
            ev(500, tool("a", "Bash")),
            S::Running,
            Some("T11"),
        )
        .via("T04")
        .fx(vec![Fx::Cancel(SQ), Fx::Cancel(DG), Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 500)))),
    );
    // T04 needs a main-agent event: subagent events in Starting fall to D0.
    for (name, e) in [
        ("promptSubmitted", prompt_sub()),
        ("toolStarted", tool_sub("a", "Bash")),
        ("toolSucceeded", ok_sub()),
        ("permissionDenied", denied_sub("Bash")),
    ] {
        v.push(
            c(
                &format!("T04/subagent-{name}-is-D0"),
                starting(true),
                ev(500, e),
                S::Starting,
                None,
            )
            .fx(vec![])
            .chk(Chk::Tool(None)),
        );
    }
    v.push(
        c(
            "T04b/permission-in-starting",
            starting(true),
            ev(500, perm("Bash")),
            S::NeedsPermission,
            Some("T15"),
        )
        .via("T04b")
        .n(NK::NeedsPermission)
        .fx(vec![Fx::Cancel(SQ), Fx::Cancel(DG)])
        .chk(Chk::Since(500)),
    );
    v.push(
        c(
            "T04b/removes-start-notices",
            concat(&[starting(true), vec![fire(10_000, SQ)]]),
            ev(500, perm("Bash")),
            S::NeedsPermission,
            Some("T15"),
        )
        .via("T04b")
        .n(NK::NeedsPermission)
        .chk(Chk::Notices(vec![])),
    );

    // T05
    v.push(
        c(
            "T05/startup-notice",
            starting(true),
            fire(10_000, SQ),
            S::Starting,
            Some("T05"),
        )
        .n(NK::AnswerPrompt)
        .fx(vec![])
        .chk(Chk::Notices(vec![ANS]))
        .chk(Chk::Since(0)),
    );
    v.push(
        c(
            "T05/custom-delay",
            starting(false),
            fire(3_000, SQ),
            S::Starting,
            Some("T05"),
        )
        .cfg(MachineConfig {
            startup_notice_ms: 3_000,
            ..cfg()
        })
        .n(NK::AnswerPrompt)
        .chk(Chk::Notices(vec![ANS])),
    );

    // T06 / T06b
    v.push(
        c(
            "T06/idle-terminal",
            starting(true),
            fire(60_000, DG),
            S::WaitingForMe,
            Some("T06"),
        )
        .fx(vec![Fx::Cancel(SQ)])
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Notices(vec![DEG]))
        .chk(Chk::Since(60_000)),
    );
    v.push(
        c(
            "T06/after-answer-notice",
            concat(&[starting(true), vec![fire(10_000, SQ)]]),
            fire(60_000, DG),
            S::WaitingForMe,
            Some("T06"),
        )
        .fx(vec![])
        .chk(Chk::Notices(vec![ANS, DEG])),
    );
    v.push(
        c(
            "T06/busy-then-quiet-is-idle",
            concat(&[starting(true), vec![ev(10, busy()), ev(20, quiet())]]),
            fire(60_000, DG),
            S::WaitingForMe,
            Some("T06"),
        )
        .chk(Chk::Notices(vec![DEG])),
    );
    v.push(
        c(
            "T06b/busy-terminal",
            concat(&[starting(true), vec![ev(10, busy())]]),
            fire(60_000, DG),
            S::Running,
            Some("T06b"),
        )
        .fx(vec![Fx::Cancel(SQ)])
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Notices(vec![DEG]))
        .chk(Chk::Since(60_000)),
    );

    // T07
    v.push(
        c(
            "T07/generic-busy",
            starting_activity(),
            ev(500, busy()),
            S::Running,
            Some("T07"),
        )
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Since(500)),
    );

    // ===== 5.3.4 running =================================================================
    v.push(
        c(
            "T10/prompt",
            running(),
            ev(500, prompt()),
            S::Running,
            Some("T10"),
        )
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Signal(Some(500))),
    );
    v.push(
        c(
            "T10/clears-permissionDenied",
            concat(&[running(), vec![ev(200, denied("Bash", Some("no")))]]),
            ev(500, prompt()),
            S::Running,
            Some("T10"),
        )
        .pre(Chk::Notices(vec![pd("Bash", Some("no"), 200)]))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T10/clears-turnError",
            concat(&[
                running(),
                vec![
                    ev(200, turn_failed("server_error")),
                    ev(300, perm("Bash")),
                    ev(400, ok_anon()),
                ],
            ]),
            ev(500, prompt()),
            S::Running,
            Some("T10"),
        )
        .pre(Chk::State(S::Running))
        .pre(Chk::Notices(vec![te("server_error", 200)]))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T10/resets-failure-count",
            concat(&[running(), fails(2, 200)]),
            ev(500, prompt()),
            S::Running,
            Some("T10"),
        )
        .then(fails(5, 600))
        .after(Chk::Stuck(rf(5))),
    );

    // T11
    v.push(
        c(
            "T11/first-tool",
            running(),
            ev(200, tool("a", "Bash")),
            S::Running,
            Some("T11"),
        )
        .fx(vec![Fx::Cancel(SL), Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );
    v.push(
        c(
            "T11/second-tool-keeps-since",
            running_tool(),
            ev(300, tool("b", "Read")),
            S::Running,
            Some("T11"),
        )
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Read", 200)))),
    );
    v.push(
        c(
            "T11/no-id",
            running(),
            ev(
                200,
                E::ToolStarted {
                    tool_use_id: None,
                    tool_name: "Edit".into(),
                    subagent: false,
                },
            ),
            S::Running,
            Some("T11"),
        )
        .chk(Chk::Tool(Some(("Edit", 200)))),
    );

    // T12
    v.push(
        c(
            "T12/last-tool",
            running_tool(),
            ev(400, ok("a")),
            S::Running,
            Some("T12"),
        )
        .fx(vec![Fx::Start(SL, 300_000), Fx::Cancel(TT)])
        .chk(Chk::Tool(None)),
    );
    v.push(
        c(
            "T12/remove-by-id-keeps-other",
            running_two_tools(),
            ev(400, ok("b")),
            S::Running,
            Some("T12"),
        )
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );
    v.push(
        c(
            "T12/no-id-removes-oldest",
            running_two_tools(),
            ev(400, ok_anon()),
            S::Running,
            Some("T12"),
        )
        .chk(Chk::Tool(Some(("Read", 200)))),
    );
    v.push(
        c(
            "T12/unknown-id-removes-oldest",
            running_two_tools(),
            ev(400, ok("zzz")),
            S::Running,
            Some("T12"),
        )
        .chk(Chk::Tool(Some(("Read", 200)))),
    );
    v.push(
        c(
            "T12/resets-failure-count",
            concat(&[running(), fails(2, 200)]),
            ev(300, ok_anon()),
            S::Running,
            Some("T12"),
        )
        .then(fails(4, 400))
        .after(Chk::State(S::Running)),
    );

    // T13 / T13c / T13b
    v.push(
        c(
            "T13/first-failure",
            running_tool(),
            ev(400, fail(Some("a"))),
            S::Running,
            Some("T13"),
        )
        .fx(vec![Fx::Start(SL, 300_000), Fx::Cancel(TT)])
        .chk(Chk::Tool(None))
        .chk(Chk::Stuck(None)),
    );
    v.push(c(
        "T13/fourth-failure",
        concat(&[running(), fails(3, 200)]),
        ev(210, fail(None)),
        S::Running,
        Some("T13"),
    ));
    v.push(
        c(
            "T13c/fifth-failure",
            concat(&[running(), fails(4, 200)]),
            ev(210, fail(None)),
            S::Stuck,
            Some("T13c"),
        )
        .n(NK::Stuck)
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Stuck(rf(5)))
        .chk(Chk::Since(210)),
    );
    {
        // Six tools in flight so that five failures leave one: the newest stays.
        let mut setup = running();
        for (i, name) in ["Bash", "Bash", "Bash", "Bash", "Bash", "Edit"]
            .iter()
            .enumerate()
        {
            setup.push(ev(200 + i as i64, tool(&format!("t{i}"), name)));
        }
        setup.extend(fails(4, 300));
        v.push(
            c(
                "T13c/tool-still-in-flight",
                setup,
                ev(310, fail(None)),
                S::Stuck,
                Some("T13c"),
            )
            .n(NK::Stuck)
            .fx(vec![Fx::Cancel(TT)])
            .chk(Chk::Tool(Some(("Edit", 200))))
            .chk(Chk::Stuck(rf(5))),
        );
    }
    v.push(
        c(
            "T13c/threshold-2",
            concat(&[running(), vec![ev(200, fail(None))]]),
            ev(210, fail(None)),
            S::Stuck,
            Some("T13c"),
        )
        .cfg(MachineConfig {
            failure_threshold: 2,
            ..cfg()
        })
        .n(NK::Stuck)
        .chk(Chk::Stuck(rf(2))),
    );
    v.push(
        c(
            "T13b/interrupt-removes-tool",
            running_tool(),
            ev(400, fail_int(Some("a"))),
            S::Running,
            Some("T13b"),
        )
        .chk(Chk::Tool(None)),
    );
    v.push(
        c(
            "T13b/interrupt-at-threshold-does-not-stick",
            concat(&[running(), fails(4, 200)]),
            ev(210, fail_int(None)),
            S::Running,
            Some("T13b"),
        )
        .then(fails(1, 220))
        .after(Chk::Stuck(rf(5))),
    );
    v.push(c(
        "T13b/many-interrupts",
        concat(&[
            running(),
            (0..5).map(|i| ev(200 + i, fail_int(None))).collect(),
        ]),
        ev(300, fail_int(None)),
        S::Running,
        Some("T13b"),
    ));

    // T14 / T14c
    v.push(
        c(
            "T14/batch-clears-tools",
            running_tool(),
            ev(400, batch(0)),
            S::Running,
            Some("T14"),
        )
        .fx(vec![Fx::Start(SL, 300_000), Fx::Cancel(TT)])
        .chk(Chk::Tool(None)),
    );
    v.push(
        c(
            "T14/clears-all-tools",
            running_two_tools(),
            ev(400, batch(0)),
            S::Running,
            Some("T14"),
        )
        .chk(Chk::Tool(None)),
    );
    v.push(c(
        "T14/rejected-4-below-threshold",
        running(),
        ev(400, batch(4)),
        S::Running,
        Some("T14"),
    ));
    v.push(
        c(
            "T14/rejected-adds-to-failures",
            running(),
            ev(400, batch(2)),
            S::Running,
            Some("T14"),
        )
        .then(fails(3, 500))
        .after(Chk::Stuck(rf(5))),
    );
    v.push(
        c(
            "T14c/rejected-5",
            running(),
            ev(400, batch(5)),
            S::Stuck,
            Some("T14c"),
        )
        .n(NK::Stuck)
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Stuck(rf(5))),
    );
    v.push(
        c(
            "T14c/failures-plus-rejected",
            concat(&[running(), fails(3, 200)]),
            ev(400, batch(2)),
            S::Stuck,
            Some("T14c"),
        )
        .n(NK::Stuck)
        .chk(Chk::Stuck(rf(5))),
    );
    v.push(
        c(
            "T14c/count-is-total",
            running(),
            ev(400, batch(7)),
            S::Stuck,
            Some("T14c"),
        )
        .n(NK::Stuck)
        .chk(Chk::Stuck(rf(7))),
    );
    v.push(
        c(
            "T14c/clears-tools",
            running_tool(),
            ev(400, batch(5)),
            S::Stuck,
            Some("T14c"),
        )
        .n(NK::Stuck)
        .fx(vec![Fx::Cancel(TT)])
        .chk(Chk::Tool(None)),
    );

    // T15
    v.push(
        c(
            "T15/permission",
            running(),
            ev(300, perm("Bash")),
            S::NeedsPermission,
            Some("T15"),
        )
        .n(NK::NeedsPermission)
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Since(300)),
    );
    v.push(
        c(
            "T15/with-tool-in-flight",
            running_tool(),
            ev(300, perm("Bash")),
            S::NeedsPermission,
            Some("T15"),
        )
        .n(NK::NeedsPermission)
        .fx(vec![Fx::Cancel(TT)])
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );
    v.push(
        c(
            "T15/subagent-counts",
            running(),
            ev(300, perm_sub("Bash")),
            S::NeedsPermission,
            Some("T15"),
        )
        .n(NK::NeedsPermission),
    );

    // T16
    v.push(
        c(
            "T16/denied-with-reason",
            running(),
            ev(400, denied("Bash", Some("blocked by policy"))),
            S::Running,
            Some("T16"),
        )
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Notices(vec![pd(
            "Bash",
            Some("blocked by policy"),
            400,
        )])),
    );
    v.push(
        c(
            "T16/denied-no-reason",
            running(),
            ev(400, denied("Bash", None)),
            S::Running,
            Some("T16"),
        )
        .chk(Chk::Notices(vec![pd("Bash", None, 400)])),
    );
    v.push(
        c(
            "T16/only-latest-kept",
            concat(&[running(), vec![ev(300, denied("Bash", Some("a")))]]),
            ev(400, denied("Edit", None)),
            S::Running,
            Some("T16"),
        )
        .chk(Chk::Notices(vec![pd("Edit", None, 400)])),
    );
    v.push(
        c(
            "T16/removes-denied-call",
            running_tool(),
            ev(
                400,
                E::PermissionDenied {
                    tool_name: "Bash".into(),
                    tool_use_id: Some("a".into()),
                    reason: None,
                    subagent: false,
                },
            ),
            S::Running,
            Some("T16"),
        )
        .chk(Chk::Tool(None)),
    );

    // T17 .. T21
    v.push(
        c(
            "T17/turn-stopped",
            running(),
            ev(400, turn_stopped()),
            S::WaitingForMe,
            Some("T17"),
        )
        .n(NK::WaitingForMe)
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Since(400)),
    );
    v.push(
        c(
            "T17/clears-tool",
            running_tool(),
            ev(400, turn_stopped()),
            S::WaitingForMe,
            Some("T17"),
        )
        .n(NK::WaitingForMe)
        .fx(vec![Fx::Cancel(TT)])
        .chk(Chk::Tool(None)),
    );
    v.push(
        c(
            "T17/keeps-permissionDenied-notice",
            concat(&[running(), vec![ev(200, denied("Bash", None))]]),
            ev(400, turn_stopped()),
            S::WaitingForMe,
            Some("T17"),
        )
        .n(NK::WaitingForMe)
        .chk(Chk::Notices(vec![pd("Bash", None, 200)])),
    );
    // T17b (issue #25)
    v.push(
        c(
            "T17b/background-tasks-keep-running",
            running_tool(),
            ev(400, turn_stopped_with(2)),
            S::Running,
            Some("T17b"),
        )
        .fx(vec![Fx::Start(SL, 300_000), Fx::Cancel(TT)])
        .chk(Chk::Tool(None))
        .chk(Chk::BackgroundTasks(2))
        .chk(Chk::Since(100)),
    );
    v.push(
        c(
            "T17b/main-prompt-recounts",
            concat(&[running(), vec![ev(400, turn_stopped_with(2))]]),
            ev(500, prompt()),
            S::Running,
            Some("T10"),
        )
        .pre(Chk::BackgroundTasks(2))
        .chk(Chk::BackgroundTasks(0)),
    );
    v.push(
        c(
            "T18/rate-limit",
            running(),
            ev(400, turn_failed("rate_limit")),
            S::Stuck,
            Some("T18"),
        )
        .n(NK::Stuck)
        .fx(vec![Fx::Cancel(SL)])
        .chk(Chk::Stuck(Some(StuckReason::RateLimit))),
    );
    v.push(
        c(
            "T18/clears-tool",
            running_tool(),
            ev(400, turn_failed("rate_limit")),
            S::Stuck,
            Some("T18"),
        )
        .n(NK::Stuck)
        .chk(Chk::Tool(None)),
    );
    for err in ["server_error", "authentication_failed", "billing_error"] {
        v.push(
            c(
                &format!("T19/{err}"),
                running(),
                ev(400, turn_failed(err)),
                S::WaitingForMe,
                Some("T19"),
            )
            .n(NK::WaitingForMe)
            .chk(Chk::Notices(vec![te(err, 400)])),
        );
    }
    v.push(
        c(
            "T20/idle-prompt",
            running(),
            ev(400, idle()),
            S::WaitingForMe,
            Some("T20"),
        )
        .n(NK::WaitingForMe),
    );
    for (name, e) in [
        ("rejected-before-run", t_rejected(Some(true))),
        ("rejected-unknown", t_rejected(None)),
        ("interrupted-with-id", t_interrupted(true)),
        ("interrupted-without-id", t_interrupted(false)),
    ] {
        v.push(
            c(
                &format!("T21/{name}"),
                running_tool(),
                ev(400, e),
                S::WaitingForMe,
                Some("T21"),
            )
            .n(NK::WaitingForMe)
            .fx(vec![Fx::Cancel(TT)])
            .chk(Chk::Tool(None)),
        );
    }

    // T22 / T23 / T23b
    for (name, e) in [
        ("statusLine", status_line()),
        ("transcriptActivity", t_activity()),
        ("quotaAutoResumed", quota()),
    ] {
        v.push(
            c(
                &format!("T22/{name}"),
                running(),
                ev(5000, e.clone()),
                S::Running,
                Some("T22"),
            )
            .fx(vec![Fx::Start(SL, 300_000)])
            .chk(Chk::Signal(Some(5000))),
        );
        v.push(
            c(
                &format!("T22/{name}-tool-in-flight"),
                running_tool(),
                ev(5000, e),
                S::Running,
                Some("T22"),
            )
            .fx(vec![])
            .chk(Chk::Signal(Some(5000)))
            .chk(Chk::Tool(Some(("Bash", 200)))),
        );
    }
    for (name, e) in [
        ("promptSubmitted", prompt_sub()),
        ("toolStarted", tool_sub("s", "Bash")),
        ("toolSucceeded", ok_sub()),
        ("toolFailed", fail_sub()),
        ("toolBatchFinished", batch_sub(9)),
        ("permissionDenied", denied_sub("Bash")),
    ] {
        v.push(
            c(
                &format!("T23/subagent-{name}-in-flight"),
                running_tool(),
                ev(400, e.clone()),
                S::Running,
                Some("T23"),
            )
            .fx(vec![Fx::Start(TT, 900_000)])
            .chk(Chk::Tool(Some(("Bash", 200))))
            .chk(Chk::Notices(vec![])),
        );
        v.push(
            c(
                &format!("T23/subagent-{name}-idle"),
                running(),
                ev(400, e),
                S::Running,
                Some("T23"),
            )
            .fx(vec![Fx::Start(SL, 300_000)])
            .chk(Chk::Tool(None))
            .chk(Chk::Notices(vec![])),
        );
    }
    v.push(c(
        "T23/subagent-failures-do-not-count",
        concat(&[running(), (0..6).map(|i| ev(200 + i, fail_sub())).collect()]),
        ev(300, fail(None)),
        S::Running,
        Some("T13"),
    ));
    v.push(
        c(
            "T23b/otherHook",
            running(),
            ev(400, other("Notification:permission_prompt")),
            S::Running,
            Some("T23b"),
        )
        .fx(vec![Fx::Start(SL, 300_000)]),
    );
    v.push(
        c(
            "T23b/otherHook-tool-in-flight",
            running_tool(),
            ev(400, other("x")),
            S::Running,
            Some("T23b"),
        )
        .fx(vec![]),
    );

    // T32 / T32b
    v.push(
        c(
            "T32/clear-from-running",
            running_tool(),
            ev(400, ss("clear")),
            S::WaitingForMe,
            Some("T32"),
        )
        .fx(vec![Fx::Cancel(TT)])
        .chk(Chk::Tool(None))
        .chk(Chk::Since(400)),
    );
    v.push(
        c(
            "T32/clear-removes-notices",
            concat(&[
                running(),
                vec![
                    ev(200, denied("Bash", None)),
                    ev(210, turn_failed("server_error")),
                ],
            ]),
            ev(400, ss("clear")),
            S::WaitingForMe,
            Some("T32"),
        )
        .pre(Chk::Notices(vec![
            pd("Bash", None, 200),
            te("server_error", 210),
        ]))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T32/clear-from-stuck",
            stuck_rate_limit(),
            ev(400, ss("clear")),
            S::WaitingForMe,
            Some("T32"),
        )
        .chk(Chk::Stuck(None)),
    );
    v.push(c(
        "T32/clear-from-stuck-silence",
        stuck_silence(),
        ev(400_000, ss("clear")),
        S::WaitingForMe,
        Some("T32"),
    ));
    v.push(
        c(
            "T32/clear-when-waiting",
            waiting(),
            ev(400, ss("clear")),
            S::WaitingForMe,
            Some("T32"),
        )
        .fx(vec![]),
    );
    for src in ["compact", "resume", "fork", "startup"] {
        v.push(
            c(
                &format!("T32b/running-{src}"),
                running(),
                ev(400, ss(src)),
                S::Running,
                Some("T32b"),
            )
            .fx(vec![Fx::Start(SL, 300_000)]),
        );
        v.push(
            c(
                &format!("T32b/waiting-{src}"),
                waiting(),
                ev(400, ss(src)),
                S::WaitingForMe,
                Some("T32b"),
            )
            .fx(vec![]),
        );
    }
    v.push(
        c(
            "T32b/keeps-notices",
            concat(&[running(), vec![ev(200, turn_failed("server_error"))]]),
            ev(400, ss("compact")),
            S::WaitingForMe,
            Some("T32b"),
        )
        .chk(Chk::Notices(vec![te("server_error", 200)])),
    );

    // T24 / T25
    v.push(
        c(
            "T24/silence",
            running(),
            fire(300_100, SL),
            S::Stuck,
            Some("T24"),
        )
        .n(NK::Stuck)
        .fx(vec![])
        .chk(Chk::Stuck(Some(StuckReason::Silence { since: Some(100) })))
        .chk(Chk::Since(300_100)),
    );
    v.push(
        c(
            "T24/since-is-last-signal",
            concat(&[running(), vec![ev(5000, status_line())]]),
            fire(305_000, SL),
            S::Stuck,
            Some("T24"),
        )
        .n(NK::Stuck)
        .chk(Chk::Stuck(Some(StuckReason::Silence { since: Some(5000) }))),
    );
    v.push(
        c(
            "T24/custom-silence",
            running(),
            fire(60_100, SL),
            S::Stuck,
            Some("T24"),
        )
        .cfg(MachineConfig {
            silence_ms: 60_000,
            ..cfg()
        })
        .n(NK::Stuck),
    );
    v.push(
        c(
            "T25/tool-timeout",
            running_tool(),
            fire(900_200, TT),
            S::Stuck,
            Some("T25"),
        )
        .n(NK::Stuck)
        .fx(vec![])
        .chk(Chk::Stuck(Some(StuckReason::ToolTimeout {
            tool_name: Some("Bash".into()),
            since: 200,
        })))
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );
    v.push(
        c(
            "T25/newest-tool-named",
            running_two_tools(),
            fire(900_300, TT),
            S::Stuck,
            Some("T25"),
        )
        .n(NK::Stuck)
        .chk(Chk::Stuck(Some(StuckReason::ToolTimeout {
            tool_name: Some("Read".into()),
            since: 200,
        }))),
    );

    // T30 / T34 / T31 / T07
    v.push(
        c(
            "T30/exactly-30s-notifies",
            activity_running(),
            ev(31_000, quiet()),
            S::WaitingForMe,
            Some("T30"),
        )
        .n(NK::WaitingForMe),
    );
    v.push(
        c(
            "T30/29s-silent",
            activity_running(),
            ev(30_999, quiet()),
            S::WaitingForMe,
            Some("T30"),
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "T30/after-T31-counts-from-new-run",
            concat(&[activity_waiting(), vec![ev(50_000, busy())]]),
            ev(79_999, quiet()),
            S::WaitingForMe,
            Some("T30"),
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "T30/after-T31-notifies-at-30s",
            concat(&[activity_waiting(), vec![ev(50_000, busy())]]),
            ev(80_000, quiet()),
            S::WaitingForMe,
            Some("T30"),
        )
        .n(NK::WaitingForMe),
    );
    v.push(
        c(
            "T30/degraded-run-counts-from-fire",
            degraded_running(),
            ev(89_999, quiet()),
            S::WaitingForMe,
            Some("T30"),
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "T30/degraded-run-notifies",
            degraded_running(),
            ev(90_000, quiet()),
            S::WaitingForMe,
            Some("T30"),
        )
        .n(NK::WaitingForMe),
    );
    for (name, e) in [
        ("rejected", t_rejected(Some(true))),
        ("interrupted", t_interrupted(true)),
    ] {
        v.push(
            c(
                &format!("T34/{name}-even-when-short"),
                activity_running(),
                ev(1500, e),
                S::WaitingForMe,
                Some("T34"),
            )
            .n(NK::WaitingForMe),
        );
    }
    v.push(
        c(
            "T31/busy-in-waiting",
            activity_waiting(),
            ev(5000, busy()),
            S::Running,
            Some("T31"),
        )
        .fx(vec![])
        .chk(Chk::Mode(SignalMode::Activity))
        .chk(Chk::Since(5000)),
    );

    // ===== 5.3.5 needs permission ========================================================
    v.push(
        c(
            "T35/approved-no-tool",
            needs_permission(),
            ev(350, status_line()),
            S::Running,
            Some("T35"),
        )
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 350)))),
    );
    v.push(c(
        "T35/exactly-50ms",
        needs_permission(),
        ev(350, status_line()),
        S::Running,
        Some("T35"),
    ));
    v.push(c(
        "T35/102ms-observed",
        needs_permission(),
        ev(402, status_line()),
        S::Running,
        Some("T35"),
    ));
    v.push(
        c(
            "T35/tool-in-flight-restarts-clock",
            concat(&[running_tool(), vec![ev(300, perm("Write"))]]),
            ev(400, status_line()),
            S::Running,
            Some("T35"),
        )
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 400)))),
    );
    v.push(
        c(
            "T35/placeholder-takes-permission-tool",
            concat(&[running(), vec![ev(300, perm("Write"))]]),
            ev(400, status_line()),
            S::Running,
            Some("T35"),
        )
        .chk(Chk::Tool(Some(("Write", 400))))
        .then(vec![ev(500, ok("unrelated-id"))])
        .after(Chk::Tool(None))
        .after(Chk::State(S::Running)),
    );
    v.push(
        c(
            "T35/tool-timeout-counts-from-approval",
            concat(&[running(), vec![ev(300, perm("Write"))]]),
            ev(400, status_line()),
            S::Running,
            Some("T35"),
        )
        .then(vec![fire(900_400, TT)])
        .after(Chk::Stuck(Some(StuckReason::ToolTimeout {
            tool_name: Some("Write".into()),
            since: 400,
        }))),
    );
    v.push(
        c(
            "T35/tool-timeout-from-approval-even-with-pretooluse",
            concat(&[running_tool(), vec![ev(300, perm("Write"))]]),
            ev(400, status_line()),
            S::Running,
            Some("T35"),
        )
        .then(vec![fire(900_400, TT)])
        .after(Chk::Stuck(Some(StuckReason::ToolTimeout {
            tool_name: Some("Bash".into()),
            since: 400,
        }))),
    );
    v.push(
        c(
            "T35b/49ms",
            needs_permission(),
            ev(349, status_line()),
            S::NeedsPermission,
            Some("T35b"),
        )
        .fx(vec![])
        .chk(Chk::Signal(Some(349))),
    );
    v.push(
        c(
            "T35b/20ms",
            needs_permission(),
            ev(320, status_line()),
            S::NeedsPermission,
            Some("T35b"),
        )
        .fx(vec![]),
    );
    for (name, e) in [
        ("rejected", t_rejected(Some(true))),
        ("interrupted", t_interrupted(false)),
    ] {
        v.push(
            c(
                &format!("T36/{name}"),
                needs_permission_tool(),
                ev(400, e),
                S::WaitingForMe,
                Some("T36"),
            )
            .n(NK::WaitingForMe)
            .chk(Chk::Tool(None)),
        );
    }

    // T37: the permission was answered; running→ then the tool row.
    for (name, setup, e, st, row, n) in [
        (
            "toolSucceeded",
            needs_permission(),
            ok_anon(),
            S::Running,
            "T12",
            None,
        ),
        (
            "toolFailed",
            needs_permission(),
            fail(None),
            S::Running,
            "T13",
            None,
        ),
        (
            "toolFailed-interrupt",
            needs_permission(),
            fail_int(None),
            S::Running,
            "T13b",
            None,
        ),
        (
            "toolBatchFinished",
            needs_permission(),
            batch(0),
            S::Running,
            "T14",
            None,
        ),
        (
            "toolFailed-at-threshold",
            concat(&[running(), fails(4, 200), vec![ev(300, perm("Bash"))]]),
            fail(None),
            S::Stuck,
            "T13c",
            Some(NK::Stuck),
        ),
        (
            "toolBatchFinished-at-threshold",
            needs_permission(),
            batch(5),
            S::Stuck,
            "T14c",
            Some(NK::Stuck),
        ),
        (
            "subagent-toolSucceeded",
            needs_permission_sub(),
            ok_sub(),
            S::Running,
            "T23",
            None,
        ),
        (
            "subagent-toolFailed",
            needs_permission_sub(),
            fail_sub(),
            S::Running,
            "T23",
            None,
        ),
        (
            "subagent-toolBatchFinished",
            needs_permission_sub(),
            batch_sub(0),
            S::Running,
            "T23",
            None,
        ),
    ] {
        let mut k = c(&format!("T37/{name}"), setup, ev(400, e), st, Some(row)).via("T37");
        if let Some(n) = n {
            k = k.n(n);
        }
        v.push(k);
    }
    v.push(
        c(
            "T37/tool-completes",
            needs_permission_tool(),
            ev(400, ok("a")),
            S::Running,
            Some("T12"),
        )
        .via("T37")
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Tool(None)),
    );

    // T38
    v.push(
        c(
            "T38/next-tool",
            needs_permission(),
            ev(400, tool("a", "Bash")),
            S::Running,
            Some("T11"),
        )
        .via("T38")
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Tool(Some(("Bash", 400)))),
    );
    v.push(
        c(
            "T38/subagent-tool",
            needs_permission_sub(),
            ev(400, tool_sub("s", "Bash")),
            S::Running,
            Some("T23"),
        )
        .via("T38")
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Tool(None)),
    );
    v.push(
        c(
            "T39/turn-stopped",
            needs_permission(),
            ev(400, turn_stopped()),
            S::WaitingForMe,
            Some("T39"),
        )
        .n(NK::WaitingForMe),
    );

    v.push(
        c(
            "T39b/turn-stopped-with-background-tasks",
            needs_permission(),
            ev(400, turn_stopped_with(1)),
            S::Running,
            Some("T17b"),
        )
        .via("T39b")
        .chk(Chk::BackgroundTasks(1)),
    );
    v.push(
        c(
            "T39c/background-agent-dialog-stays",
            needs_permission_sub(),
            ev(400, turn_stopped_with(2)),
            S::NeedsPermission,
            Some("T39c"),
        )
        .fx(vec![])
        .chk(Chk::BackgroundTasks(0))
        .chk(Chk::Since(300)),
    );

    // T40
    v.push(
        c(
            "T40/new-request",
            needs_permission(),
            ev(500, perm("Edit")),
            S::NeedsPermission,
            Some("T40"),
        )
        .n(NK::NeedsPermission)
        .fx(vec![])
        .chk(Chk::Since(300)),
    );
    v.push(
        c(
            "T40/updates-subagent-flag",
            needs_permission(),
            ev(500, perm_sub("Edit")),
            S::NeedsPermission,
            Some("T40"),
        )
        .n(NK::NeedsPermission)
        .then(vec![ev(600, ok_anon())])
        .after(Chk::State(S::NeedsPermission)),
    );
    v.push(
        c(
            "T40/updates-time-for-status-line-guard",
            needs_permission(),
            ev(500, perm("Edit")),
            S::NeedsPermission,
            Some("T40"),
        )
        .n(NK::NeedsPermission)
        .then(vec![ev(520, status_line())])
        .after(Chk::State(S::NeedsPermission)),
    );

    // T41 / T42 / T43
    v.push(
        c(
            "T41/denied",
            needs_permission(),
            ev(400, denied("Bash", Some("auto"))),
            S::Running,
            Some("T16"),
        )
        .via("T41")
        .chk(Chk::Notices(vec![pd("Bash", Some("auto"), 400)])),
    );
    v.push(
        c(
            "T42/prompt",
            needs_permission(),
            ev(400, prompt()),
            S::Running,
            Some("T10"),
        )
        .via("T42"),
    );
    v.push(
        c(
            "T43/rate-limit",
            needs_permission(),
            ev(400, turn_failed("rate_limit")),
            S::Stuck,
            Some("T18"),
        )
        .via("T43")
        .n(NK::Stuck),
    );
    v.push(
        c(
            "T43/other-error",
            needs_permission(),
            ev(400, turn_failed("overloaded")),
            S::WaitingForMe,
            Some("T19"),
        )
        .via("T43")
        .n(NK::WaitingForMe)
        .chk(Chk::Notices(vec![te("overloaded", 400)])),
    );

    // T44 / T44b / T44c
    for (name, e) in [
        ("otherHook", other("Notification:permission_prompt")),
        ("idlePrompt", idle()),
        ("quotaAutoResumed", quota()),
        ("sessionStarted", ss("compact")),
        ("sessionStarted-clear", ss("clear")),
        ("transcriptActivity", t_activity()),
    ] {
        v.push(
            c(
                &format!("T44/{name}"),
                needs_permission(),
                ev(400, e),
                S::NeedsPermission,
                Some("T44"),
            )
            .fx(vec![])
            .chk(Chk::Signal(Some(400)))
            .chk(Chk::Since(300)),
        );
    }
    for (name, setup, e) in [
        ("sub-toolStarted", needs_permission(), tool_sub("s", "Bash")),
        ("sub-toolSucceeded", needs_permission(), ok_sub()),
        ("sub-toolFailed", needs_permission(), fail_sub()),
        ("sub-toolBatchFinished", needs_permission(), batch_sub(0)),
        (
            "main-toolStarted",
            needs_permission_sub(),
            tool("a", "Bash"),
        ),
        ("main-toolSucceeded", needs_permission_sub(), ok_anon()),
        ("main-toolFailed", needs_permission_sub(), fail(None)),
        ("main-toolBatchFinished", needs_permission_sub(), batch(0)),
    ] {
        v.push(
            c(
                &format!("T44b/{name}"),
                setup,
                ev(400, e),
                S::NeedsPermission,
                Some("T44b"),
            )
            .fx(vec![])
            .chk(Chk::Tool(None)),
        );
    }
    for (name, setup, e) in [
        ("main-perm-sub-prompt", needs_permission(), prompt_sub()),
        (
            "main-perm-sub-denied",
            needs_permission(),
            denied_sub("Bash"),
        ),
        ("sub-perm-sub-prompt", needs_permission_sub(), prompt_sub()),
        (
            "sub-perm-sub-denied",
            needs_permission_sub(),
            denied_sub("Bash"),
        ),
    ] {
        v.push(
            c(
                &format!("T44c/{name}"),
                setup,
                ev(400, e),
                S::NeedsPermission,
                Some("T44c"),
            )
            .fx(vec![])
            .chk(Chk::Notices(vec![])),
        );
    }

    // ===== 5.3.6 waiting for me ==========================================================
    v.push(
        c(
            "T45/prompt",
            waiting(),
            ev(500, prompt()),
            S::Running,
            Some("T45"),
        )
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Since(500)),
    );
    v.push(
        c(
            "T45/clears-turnError",
            concat(&[running(), vec![ev(200, turn_failed("server_error"))]]),
            ev(500, prompt()),
            S::Running,
            Some("T45"),
        )
        .pre(Chk::Notices(vec![te("server_error", 200)]))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T45/clears-permissionDenied",
            concat(&[
                running(),
                vec![ev(200, denied("Bash", None)), ev(300, turn_stopped())],
            ]),
            ev(500, prompt()),
            S::Running,
            Some("T45"),
        )
        .pre(Chk::Notices(vec![pd("Bash", None, 200)]))
        .chk(Chk::Notices(vec![])),
    );
    v.push(
        c(
            "T46/permission",
            waiting(),
            ev(500, perm("Bash")),
            S::NeedsPermission,
            Some("T46"),
        )
        .n(NK::NeedsPermission)
        .fx(vec![]),
    );
    v.push(
        c(
            "T46/subagent-permission",
            waiting(),
            ev(500, perm_sub("Bash")),
            S::NeedsPermission,
            Some("T46"),
        )
        .n(NK::NeedsPermission)
        .then(vec![ev(600, ok_sub())])
        .after(Chk::State(S::Running)),
    );
    for (name, e) in [
        ("turnStopped", turn_stopped()),
        ("idlePrompt", idle()),
        ("statusLine", status_line()),
        ("toolStarted", tool("a", "Bash")),
        ("toolSucceeded", ok_anon()),
        ("toolFailed", fail(None)),
        ("toolBatchFinished", batch(3)),
        ("sub-toolStarted", tool_sub("s", "Bash")),
        ("sub-toolSucceeded", ok_sub()),
        ("sub-toolFailed", fail_sub()),
        ("sub-toolBatchFinished", batch_sub(3)),
        ("permissionDenied", denied("Bash", None)),
        ("sub-permissionDenied", denied_sub("Bash")),
        ("turnFailed-rate-limit", turn_failed("rate_limit")),
        ("turnFailed-other", turn_failed("server_error")),
        ("quotaAutoResumed", quota()),
        ("otherHook", other("x")),
        ("transcriptRejected", t_rejected(Some(true))),
        ("transcriptInterrupted", t_interrupted(true)),
        ("transcriptActivity", t_activity()),
    ] {
        v.push(
            c(
                &format!("T47/{name}"),
                waiting(),
                ev(500, e),
                S::WaitingForMe,
                Some("T47"),
            )
            .fx(vec![])
            .chk(Chk::Tool(None))
            .chk(Chk::Notices(vec![]))
            .chk(Chk::Since(100))
            .chk(Chk::Signal(Some(500))),
        );
    }
    v.push(
        c(
            "T47b/subagent-prompt",
            waiting(),
            ev(500, prompt_sub()),
            S::WaitingForMe,
            Some("T47b"),
        )
        .fx(vec![]),
    );

    v.push(
        c(
            "T47c/turn-stopped-with-background-tasks",
            waiting(),
            ev(500, turn_stopped_with(2)),
            S::Running,
            Some("T17b"),
        )
        .via("T47c")
        .chk(Chk::BackgroundTasks(2))
        .chk(Chk::Since(500)),
    );

    // ===== 5.3.7 stuck ===================================================================
    v.push(
        c(
            "T51f/turn-stopped-with-background-tasks",
            stuck_silence(),
            ev(400_000, turn_stopped_with(3)),
            S::Running,
            Some("T17b"),
        )
        .via("T51f")
        .chk(Chk::Stuck(None))
        .chk(Chk::BackgroundTasks(3)),
    );
    for (name, setup, e) in [
        ("silence-turnStopped", stuck_silence(), turn_stopped()),
        ("rateLimit-idlePrompt", stuck_rate_limit(), idle()),
        ("failures-turnStopped", stuck_failures(), turn_stopped()),
        ("toolTimeout-idlePrompt", stuck_tool_timeout(), idle()),
    ] {
        v.push(
            c(
                &format!("T51/{name}"),
                setup,
                ev(1_000_000, e),
                S::WaitingForMe,
                Some("T51"),
            )
            .n(NK::WaitingForMe)
            .fx(vec![])
            .chk(Chk::Stuck(None))
            .chk(Chk::Tool(None)),
        );
    }
    for (name, setup) in [
        ("silence", stuck_silence()),
        ("rateLimit", stuck_rate_limit()),
        ("failures", stuck_failures()),
    ] {
        v.push(
            c(
                &format!("T51b/{name}"),
                setup,
                ev(1_000_000, perm("Bash")),
                S::NeedsPermission,
                Some("T51b"),
            )
            .n(NK::NeedsPermission)
            .chk(Chk::Stuck(None)),
        );
    }
    v.push(
        c(
            "T51b/tool-stays-in-flight",
            stuck_tool_timeout(),
            ev(1_000_000, perm("Bash")),
            S::NeedsPermission,
            Some("T51b"),
        )
        .n(NK::NeedsPermission)
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );
    for (name, setup) in [
        ("silence", stuck_silence()),
        ("toolTimeout", stuck_tool_timeout()),
        ("rateLimit", stuck_rate_limit()),
        ("failures", stuck_failures()),
    ] {
        v.push(
            c(
                &format!("T51c/{name}-rejected"),
                setup.clone(),
                ev(1_000_000, t_rejected(Some(true))),
                S::WaitingForMe,
                Some("T51c"),
            )
            .n(NK::WaitingForMe)
            .chk(Chk::Stuck(None)),
        );
        v.push(
            c(
                &format!("T51c/{name}-interrupted"),
                setup,
                ev(1_000_000, t_interrupted(true)),
                S::WaitingForMe,
                Some("T51c"),
            )
            .n(NK::WaitingForMe),
        );
    }
    v.push(
        c(
            "T51e/other-error",
            stuck_silence(),
            ev(400_000, turn_failed("server_error")),
            S::WaitingForMe,
            Some("T19"),
        )
        .via("T51e")
        .n(NK::WaitingForMe)
        .chk(Chk::Stuck(None))
        .chk(Chk::Notices(vec![te("server_error", 400_000)])),
    );
    v.push(
        c(
            "T51e/rate-limit-from-silence-is-dropped",
            stuck_silence(),
            ev(400_000, turn_failed("rate_limit")),
            S::Stuck,
            Some("T18"),
        )
        .via("T51e")
        .fx(vec![])
        .chk(Chk::Stuck(Some(StuckReason::RateLimit)))
        .chk(Chk::Since(300_100)),
    );
    v.push(
        c(
            "T51e/rate-limit-while-rate-limited",
            stuck_rate_limit(),
            ev(400_000, turn_failed("rate_limit")),
            S::Stuck,
            Some("T18"),
        )
        .via("T51e")
        .fx(vec![])
        .chk(Chk::Since(200)),
    );

    // T49
    v.push(
        c(
            "T49/another-failure",
            stuck_failures(),
            ev(600, fail(None)),
            S::Stuck,
            Some("T49"),
        )
        .fx(vec![])
        .chk(Chk::Stuck(rf(6))),
    );
    v.push(
        c(
            "T49/interrupt-keeps-count",
            stuck_failures(),
            ev(600, fail_int(None)),
            S::Stuck,
            Some("T49"),
        )
        .chk(Chk::Stuck(rf(5))),
    );
    v.push(
        c(
            "T49/tool-started",
            stuck_failures(),
            ev(600, tool("a", "Bash")),
            S::Stuck,
            Some("T49"),
        )
        .fx(vec![])
        .chk(Chk::Tool(Some(("Bash", 600))))
        .chk(Chk::Stuck(rf(5))),
    );
    v.push(
        c(
            "T49/batch-adds-rejected",
            stuck_failures(),
            ev(600, batch(2)),
            S::Stuck,
            Some("T49"),
        )
        .chk(Chk::Stuck(rf(7)))
        .chk(Chk::Tool(None)),
    );

    // T49b
    v.push(
        c(
            "T49b/success",
            stuck_failures(),
            ev(600, ok_anon()),
            S::Running,
            Some("T12"),
        )
        .via("T49b")
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Stuck(None))
        .then(fails(4, 700))
        .after(Chk::State(S::Running)),
    );
    v.push(
        c(
            "T49b/prompt",
            stuck_failures(),
            ev(600, prompt()),
            S::Running,
            Some("T10"),
        )
        .via("T49b")
        .chk(Chk::Stuck(None))
        .then(fails(4, 700))
        .after(Chk::State(S::Running)),
    );

    // T50
    for (name, e, row) in [
        ("prompt", prompt(), "T10"),
        ("quota", quota(), "T22"),
        ("toolStarted", tool("a", "Bash"), "T11"),
        ("toolSucceeded", ok_anon(), "T12"),
        ("toolFailed", fail(None), "T13"),
        ("toolBatchFinished", batch(0), "T14"),
    ] {
        v.push(
            c(
                &format!("T50/{name}"),
                stuck_rate_limit(),
                ev(1_000_000, e),
                S::Running,
                Some(row),
            )
            .via("T50")
            .chk(Chk::Stuck(None)),
        );
    }

    // T48
    for (name, e, row) in [
        ("prompt", prompt(), "T10"),
        ("toolStarted", tool("n", "Edit"), "T11"),
        ("toolSucceeded", ok_anon(), "T12"),
        ("toolFailed", fail(None), "T13"),
        ("toolBatchFinished", batch(0), "T14"),
        ("permissionDenied", denied("Bash", None), "T16"),
        ("sessionStarted", ss("startup"), "T32b"),
        ("quotaAutoResumed", quota(), "T22"),
    ] {
        v.push(
            c(
                &format!("T48/silence-{name}"),
                stuck_silence(),
                ev(1_000_000, e),
                S::Running,
                Some(row),
            )
            .via("T48")
            .chk(Chk::Stuck(None)),
        );
    }
    v.push(
        c(
            "T48/toolTimeout-success-removes-tool",
            stuck_tool_timeout(),
            ev(1_000_000, ok("a")),
            S::Running,
            Some("T12"),
        )
        .via("T48")
        .chk(Chk::Tool(None))
        .fx(vec![Fx::Start(SL, 300_000)]),
    );
    v.push(
        c(
            "T48/toolTimeout-prompt-keeps-tool",
            stuck_tool_timeout(),
            ev(1_000_000, prompt()),
            S::Running,
            Some("T10"),
        )
        .via("T48")
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );
    v.push(c(
        "T48/clear-found-before-the-stuck-table",
        stuck_silence(),
        ev(1_000_000, ss("clear")),
        S::WaitingForMe,
        Some("T32"),
    ));

    v.push(
        c(
            "T48/silence-batch-reaches-threshold-again",
            stuck_silence(),
            ev(1_000_000, batch(2)),
            S::Stuck,
            Some("T14c"),
        )
        .cfg(MachineConfig {
            failure_threshold: 2,
            ..cfg()
        })
        .via("T48")
        .fx(vec![])
        .chk(Chk::Stuck(rf(2)))
        .chk(Chk::Since(300_100)),
    );
    v.push(
        c(
            "T50/rateLimit-batch-reaches-threshold",
            stuck_rate_limit(),
            ev(1_000_000, batch(2)),
            S::Stuck,
            Some("T14c"),
        )
        .cfg(MachineConfig {
            failure_threshold: 2,
            ..cfg()
        })
        .via("T50")
        .fx(vec![])
        .chk(Chk::Stuck(rf(2)))
        .chk(Chk::Since(200)),
    );

    // T48b
    for (name, e) in [
        ("sub-prompt", prompt_sub()),
        ("sub-toolStarted", tool_sub("s", "Bash")),
        ("sub-toolSucceeded", ok_sub()),
        ("sub-permissionDenied", denied_sub("Bash")),
        ("otherHook", other("x")),
        ("sub-otherHook", other_sub("x")),
    ] {
        v.push(
            c(
                &format!("T48b/silence-{name}"),
                stuck_silence(),
                ev(1_000_000, e),
                S::Running,
                Some("T48b"),
            )
            .fx(vec![Fx::Start(SL, 300_000)])
            .chk(Chk::Stuck(None)),
        );
    }
    v.push(
        c(
            "T48b/toolTimeout-sub-tool",
            stuck_tool_timeout(),
            ev(1_000_000, tool_sub("s", "Bash")),
            S::Running,
            Some("T48b"),
        )
        .fx(vec![Fx::Start(TT, 900_000)])
        .chk(Chk::Stuck(None))
        .chk(Chk::Tool(Some(("Bash", 200)))),
    );

    // T48c and the rest of "falls to D0 and stays stuck"
    v.push(
        c(
            "T48c/statusLine-ends-silence",
            stuck_silence(),
            ev(1_000_000, status_line()),
            S::Running,
            Some("T48c"),
        )
        .fx(vec![Fx::Start(SL, 300_000)])
        .chk(Chk::Stuck(None)),
    );
    v.push(
        c(
            "T48c/transcriptActivity-ends-silence",
            stuck_silence(),
            ev(1_000_000, t_activity()),
            S::Running,
            Some("T48c"),
        )
        .fx(vec![Fx::Start(SL, 300_000)]),
    );
    for (name, setup, e) in [
        (
            "toolTimeout-statusLine",
            stuck_tool_timeout(),
            status_line(),
        ),
        ("rateLimit-statusLine", stuck_rate_limit(), status_line()),
        ("failures-statusLine", stuck_failures(), status_line()),
        (
            "rateLimit-transcriptActivity",
            stuck_rate_limit(),
            t_activity(),
        ),
        (
            "rateLimit-subagent-prompt",
            stuck_rate_limit(),
            prompt_sub(),
        ),
        (
            "rateLimit-subagent-tool",
            stuck_rate_limit(),
            tool_sub("s", "Bash"),
        ),
        (
            "failures-permissionDenied",
            stuck_failures(),
            denied("Bash", None),
        ),
        ("failures-otherHook", stuck_failures(), other("x")),
        ("failures-sessionStarted", stuck_failures(), ss("startup")),
        ("failures-quotaAutoResumed", stuck_failures(), quota()),
        ("failures-subagent-prompt", stuck_failures(), prompt_sub()),
        ("rateLimit-otherHook", stuck_rate_limit(), other("x")),
    ] {
        v.push(
            c(
                &format!("D0/stuck-{name}"),
                setup,
                ev(1_000_000, e),
                S::Stuck,
                None,
            )
            .fx(vec![])
            .chk(Chk::Signal(Some(1_000_000))),
        );
    }

    // D0 elsewhere.
    v.push(
        c(
            "D0/starting-hooks-terminalBusy",
            starting(true),
            ev(500, busy()),
            S::Starting,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/starting-hooks-statusLine",
            starting(true),
            ev(500, status_line()),
            S::Starting,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/starting-hooks-otherHook",
            starting(true),
            ev(500, other("x")),
            S::Starting,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/starting-hooks-transcript",
            starting(true),
            ev(500, t_rejected(None)),
            S::Starting,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/starting-activity-terminalQuiet",
            starting_activity(),
            ev(500, quiet()),
            S::Starting,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/running-hooks-terminalQuiet",
            running(),
            ev(500, quiet()),
            S::Running,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/waiting-hooks-terminalBusy",
            waiting(),
            ev(500, busy()),
            S::WaitingForMe,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/needsPermission-terminalBusy",
            needs_permission(),
            ev(500, busy()),
            S::NeedsPermission,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/activity-running-transcriptActivity",
            activity_running(),
            ev(5000, t_activity()),
            S::Running,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/activity-running-statusLine",
            activity_running(),
            ev(5000, status_line()),
            S::Running,
            None,
        )
        .fx(vec![]),
    );
    v.push(
        c(
            "D0/activity-waiting-quiet",
            activity_waiting(),
            ev(5000, quiet()),
            S::WaitingForMe,
            None,
        )
        .fx(vec![]),
    );

    v
}

/// Documented expected failures: case ID prefix -> finding. A case whose ID starts with the
/// prefix is allowed to fail; a prefix that matches no failing case fails the suite.
// Empty since finding F-STATE-1 was fixed (errata 23).
const KNOWN_FAILURES: &[(&str, &str)] = &[];

fn known(id: &str) -> Option<&'static str> {
    KNOWN_FAILURES
        .iter()
        .find(|(p, _)| id.starts_with(p))
        .map(|(_, f)| *f)
}

#[test]
fn every_case_matches_the_contract() {
    let all = cases();
    let mut ids = BTreeSet::new();
    for k in &all {
        assert!(ids.insert(k.id.clone()), "duplicate case id {}", k.id);
    }
    let mut failures = Vec::new();
    let mut known_hit = BTreeSet::new();
    let mut observed: BTreeSet<String> = BTreeSet::new();
    for k in &all {
        match (run_case(k), known(&k.id)) {
            (Ok(rows), None) => observed.extend(rows),
            (Ok(_), Some(f)) => failures.push(format!(
                "{}: listed as known failure {f} but passes: remove the marker",
                k.id
            )),
            (Err(e), Some(f)) => {
                known_hit.insert(k.id.clone());
                eprintln!("KNOWN FAILURE {f}: {}: {e}", k.id);
            }
            (Err(e), None) => failures.push(format!("{}: {e}", k.id)),
        }
    }
    for (p, f) in KNOWN_FAILURES {
        assert!(
            ids.contains(*p) || ids.iter().any(|i| i.starts_with(p)),
            "known failure {f} names unknown case {p}"
        );
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases disagree with the contract:\n{}",
        failures.len(),
        all.len(),
        failures.join("\n")
    );
    let _ = observed;
}

#[test]
fn every_contract_row_has_a_case() {
    let mut named: BTreeMap<String, usize> = BTreeMap::new();
    for k in cases() {
        if let Some(r) = k.row {
            *named.entry(r.to_string()).or_default() += 1;
        }
        if let Some(r) = k.via {
            *named.entry(r.to_string()).or_default() += 1;
        }
    }
    let missing: Vec<&String> = contract_rows()
        .iter()
        .filter(|r| !named.contains_key(*r))
        .collect();
    assert!(
        missing.is_empty(),
        "contract rows with no case in the table: {missing:?}"
    );
    let unknown: Vec<&String> = named
        .keys()
        .filter(|r| !contract_rows().contains(*r))
        .collect();
    assert!(
        unknown.is_empty(),
        "table names rows the contract does not define: {unknown:?}"
    );
    // The machine produced each of them too (observed coverage, from the rig's record).
    let mut observed: BTreeSet<String> = BTreeSet::new();
    for k in cases() {
        if known(&k.id).is_none()
            && let Ok(rows) = run_case(&k)
        {
            observed.extend(rows);
        }
    }
    let unseen: Vec<&String> = contract_rows()
        .iter()
        .filter(|r| !observed.contains(*r))
        .collect();
    assert!(
        unseen.is_empty(),
        "rows no passing case drove the machine to: {unseen:?}"
    );
    eprintln!("rows: {}, cases: {}", contract_rows().len(), cases().len());
}

#[test]
fn row_case_counts() {
    // Prints the "row ID -> case count" table for the report (run with --nocapture).
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for k in cases() {
        if let Some(r) = k.row {
            *count.entry(r.to_string()).or_default() += 1;
        }
        if let Some(r) = k.via {
            *count.entry(r.to_string()).or_default() += 1;
        }
    }
    for (r, n) in &count {
        eprintln!("ROWCOUNT {r} {n}");
    }
    assert_eq!(count.len(), contract_rows().len());
}
