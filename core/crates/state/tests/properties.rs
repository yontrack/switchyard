//! Totality, determinism, restore and timer properties of the state machine
//! (`state-machine.md` section 8, required tests 2 and 3, plus the properties of section 1,
//! section 3 `restore`, rule N and the stale-timer row T54).
//!
//! Every step of every run goes through the rig of `common/mod.rs`, which checks the global
//! rows, bookkeeping B1, the timer rule TM, rule N and the disposition rule against the
//! contract text. The random sequences only feed it; the verdicts come from the contract.

mod common;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;

// ---- a tiny deterministic generator (no dependency, no clock) ----------------------------

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

const DELTAS: &[i64] = &[
    0, 1, 1, 49, 50, 51, 100, 1_000, 29_999, 30_000, 60_000, 299_999, 300_000, 900_000,
];

fn random_event(r: &mut Rng) -> E {
    let sub = r.chance(15);
    let ids = [None, Some("a"), Some("b"), Some("c")];
    let tool_ids = ["a", "b", "c"];
    let names = ["Bash", "Read", "Edit"];
    match r.below(26) {
        0 => ss(r.pick(&["startup", "resume", "clear", "compact", "fork"])),
        1 => E::PromptSubmitted { subagent: sub },
        2 | 3 => E::ToolStarted {
            tool_use_id: Some(r.pick(&tool_ids).to_string()),
            tool_name: r.pick(&names).to_string(),
            subagent: sub,
        },
        4 | 5 => E::ToolSucceeded {
            tool_use_id: r.pick(&ids).map(Into::into),
            subagent: sub,
        },
        6 => E::ToolFailed {
            tool_use_id: r.pick(&ids).map(Into::into),
            is_interrupt: r.chance(25),
            subagent: sub,
        },
        7 => E::ToolBatchFinished {
            rejected_calls: r.below(4) as u32,
            subagent: sub,
        },
        8 => E::PermissionRequested {
            tool_name: r.pick(&names).to_string(),
            subagent: sub,
        },
        9 => E::PermissionDenied {
            tool_name: r.pick(&names).to_string(),
            tool_use_id: r.pick(&ids).map(Into::into),
            reason: if r.chance(50) {
                Some("policy".into())
            } else {
                None
            },
            subagent: sub,
        },
        10 => E::TurnStopped {
            background_tasks: if r.chance(30) { 2 } else { 0 },
        },
        11 => turn_failed(r.pick(&["rate_limit", "server_error", "billing_error"])),
        12 => E::IdlePrompt,
        13 => E::QuotaAutoResumed,
        14 => session_ended(r.pick(&["other", "prompt_input_exit", "clear"])),
        15 => E::OtherHook {
            name: "Notification".into(),
            subagent: sub,
        },
        16 | 17 => E::StatusLine,
        18 => t_rejected(*r.pick(&[None, Some(true), Some(false)])),
        19 => t_interrupted(r.chance(50)),
        20 => E::TerminalBusy,
        21 => E::TerminalQuiet,
        22 => E::StopRequested {
            by: if r.chance(50) {
                StopRequester::User
            } else {
                StopRequester::AppQuit
            },
        },
        23 => {
            if r.chance(3) {
                E::ProcessLost
            } else {
                E::ProcessExited {
                    code: *r.pick(&[None, Some(0), Some(1), Some(143)]),
                    signal: if r.chance(25) {
                        Some(*r.pick(&[9, 15]))
                    } else {
                        None
                    },
                }
            }
        }
        _ => E::TranscriptActivity,
    }
}

fn random_input(r: &mut Rng, rig: &Rig) -> In {
    let st = rig.status().state;
    let live = st.is_live();
    if !live && r.chance(60) {
        return In::Ev(launched(r.chance(30), r.chance(70), r.chance(80)));
    }
    let kinds = [SQ, DG, SL, TT];
    if r.chance(10) {
        let k = *r.pick(&kinds);
        return match r.below(10) {
            0 => In::FireOld(k),
            1 => In::FireFuture(k),
            _ => In::Fire(k),
        };
    }
    // Prefer firing a timer that is actually armed, so Stuck and degraded mode are reached.
    for k in kinds {
        if rig.timer_armed(k) && r.chance(6) {
            return In::Fire(k);
        }
    }
    In::Ev(random_event(r))
}

fn random_cfg(r: &mut Rng) -> MachineConfig {
    MachineConfig {
        silence_ms: *r.pick(&[60_000, 300_000]),
        tool_timeout_ms: *r.pick(&[120_000, 900_000]),
        failure_threshold: *r.pick(&[2, 3, 5]),
        startup_notice_ms: 10_000,
        degraded_after_ms: *r.pick(&[30_000, 60_000]),
    }
}

/// Runs one random sequence through the rig. Returns the statuses seen and the rig.
fn run_sequence(seed: u64, steps: usize) -> (Rig, Vec<SessionStatus>) {
    let mut r = Rng::new(seed);
    let cfg = random_cfg(&mut r);
    let mut rig = Rig::new(cfg);
    let mut statuses = vec![rig.status()];
    let mut at = 0i64;
    for _ in 0..steps {
        at += *r.pick(DELTAS);
        let i = random_input(&mut r, &rig);
        let stale = matches!(i, In::FireOld(_) | In::FireFuture(_));
        let before = rig.status();
        let notices_before = rig.m.notices();
        let out = rig.input(at, &i);
        if stale {
            // T54: a stale fire changes nothing at all.
            assert_eq!(
                rig.status(),
                before,
                "seed {seed}: stale fire changed the status"
            );
            assert_eq!(
                rig.m.notices(),
                notices_before,
                "seed {seed}: stale fire changed notices"
            );
            assert!(
                out.effects.is_empty(),
                "seed {seed}: stale fire produced effects"
            );
            assert_eq!(out.disposition, Disposition::Stale);
            assert_eq!(out.row, Some("T54"));
            assert!(!out.changed && !out.signal_changed && !out.notices_changed);
        }
        statuses.push(rig.status());
    }
    (rig, statuses)
}

fn with_seed<T>(seed: u64, f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(p) => {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            panic!("seed {seed}: {msg}");
        }
    }
}

// ---- the properties ----------------------------------------------------------------------

/// Section 8 item 3 and the universal statements: 600 random sequences of 80 inputs.
#[test]
fn random_sequences_satisfy_the_contract_everywhere() {
    let mut rows: BTreeSet<String> = BTreeSet::new();
    let mut steps = 0u64;
    for seed in 0..600u64 {
        let (rig, _) = with_seed(seed, || run_sequence(seed, 80));
        rows.extend(rig.rows_seen.iter().cloned());
        steps += rig.steps;
    }
    // The generator must have teeth: it reaches most of the table.
    assert!(steps >= 48_000, "steps {steps}");
    assert!(
        rows.len() >= 55,
        "random runs reached only {} rows: {rows:?}",
        rows.len()
    );
    eprintln!("random runs: {steps} steps, {} distinct rows", rows.len());
}

/// Section 1 and section 8 item 3: the same input sequence and config give the same
/// outputs, byte for byte, and the same final status.
#[test]
fn same_inputs_give_identical_serialised_outputs() {
    for seed in 1000..1150u64 {
        let (rig, _) = with_seed(seed, || run_sequence(seed, 80));
        let mut r = Rng::new(seed);
        let cfg = random_cfg(&mut r);
        let mut twin = SessionMachine::new_draft(0, cfg);
        for (n, (input, out_json)) in rig.log.iter().enumerate() {
            let again = twin.step(input.clone());
            assert_eq!(
                &serde_json::to_string(&again).unwrap(),
                out_json,
                "seed {seed} step {n}: outputs differ for {input:?}"
            );
        }
        assert_eq!(
            serde_json::to_string(&twin.status()).unwrap(),
            serde_json::to_string(&rig.status()).unwrap()
        );
        assert_eq!(twin.notices(), rig.m.notices());
    }
}

/// Section 8 item 2, totality: every state, both modes, `restored` on and off, one
/// representative of every event (plus the subagent and guard variants): no panic, and the
/// rig's check of the evaluation order of 5.1 on each result.
#[test]
fn totality_every_state_mode_restored_and_event() {
    type Setup = (&'static str, fn() -> Vec<Step>);
    let hooks: &[Setup] = &[
        ("draft", Vec::new),
        ("starting", || starting(true)),
        ("running", running),
        ("running-tool", running_tool),
        ("needsPermission", needs_permission),
        ("needsPermission-sub", needs_permission_sub),
        ("waitingForMe", waiting),
        ("stuck-silence", stuck_silence),
        ("stuck-toolTimeout", stuck_tool_timeout),
        ("stuck-failures", stuck_failures),
        ("stuck-rateLimit", stuck_rate_limit),
        ("ended", ended_by_stop),
        ("failed", failed_code1),
        ("stopped", stopped_by_quit),
    ];
    let activity: &[Setup] = &[
        ("a-starting", starting_activity),
        ("a-running", activity_running),
        ("a-waiting", activity_waiting),
        ("a-degraded-waiting", degraded_waiting),
        ("a-degraded-running", degraded_running),
        ("a-ended", || {
            concat(&[
                starting_activity(),
                vec![ev(10, busy()), ev(20, exited(Some(0), None))],
            ])
        }),
        ("a-failed", || {
            concat(&[
                starting_activity(),
                vec![ev(10, busy()), ev(20, exited(Some(1), None))],
            ])
        }),
        ("a-stopped", || {
            concat(&[
                starting_activity(),
                vec![
                    ev(10, busy()),
                    ev(15, stop_req(StopRequester::AppQuit)),
                    ev(20, exited(None, Some(1))),
                ],
            ])
        }),
    ];
    let events = representative_events();
    assert!(events.len() >= 45);
    let mut combos = 0usize;
    let mut modes: BTreeSet<(String, String)> = BTreeSet::new();
    for (name, setup) in hooks.iter().chain(activity.iter()) {
        for restored in [false, true] {
            for (ei, (ename, e)) in events.iter().enumerate() {
                let mut rig = Rig::new(cfg());
                rig.run(&setup());
                let st = rig.status();
                modes.insert((format!("{:?}", st.state), format!("{:?}", st.mode)));
                if restored {
                    rig = Rig::restored(&st, cfg());
                }
                let r = catch_unwind(AssertUnwindSafe(|| {
                    let _ = rig.ev(1_000_000, e.clone());
                }));
                if let Err(p) = r {
                    let m = p
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default();
                    panic!("{name} restored={restored} event #{ei} {ename}: {m}");
                }
                combos += 1;
            }
        }
    }
    // Every state exists in hooks mode; the activity-mode states are the ones the contract allows.
    for st in [
        "Draft",
        "Starting",
        "Running",
        "NeedsPermission",
        "WaitingForMe",
        "Stuck",
        "Ended",
        "Failed",
        "Stopped",
    ] {
        assert!(
            modes.contains(&(st.to_string(), "Hooks".to_string())),
            "no hooks-mode setup reached {st}"
        );
    }
    for st in [
        "Starting",
        "Running",
        "WaitingForMe",
        "Ended",
        "Failed",
        "Stopped",
    ] {
        assert!(
            modes.contains(&(st.to_string(), "Activity".to_string())),
            "no activity-mode setup reached {st}"
        );
    }
    eprintln!("totality: {combos} combinations");
}

fn representative_events() -> Vec<(String, E)> {
    let mut v: Vec<(String, E)> = vec![
        ("launched-hooks".into(), launched(false, true, true)),
        ("launched-generic".into(), launched(true, false, false)),
        ("sessionStarted-startup".into(), ss("startup")),
        ("sessionStarted-clear".into(), ss("clear")),
        ("sessionStarted-compact".into(), ss("compact")),
        ("promptSubmitted".into(), prompt()),
        ("promptSubmitted-sub".into(), prompt_sub()),
        ("toolStarted".into(), tool("a", "Bash")),
        ("toolStarted-sub".into(), tool_sub("s", "Bash")),
        ("toolSucceeded".into(), ok("a")),
        ("toolSucceeded-anon".into(), ok_anon()),
        ("toolSucceeded-sub".into(), ok_sub()),
        ("toolFailed".into(), fail(Some("a"))),
        ("toolFailed-interrupt".into(), fail_int(None)),
        ("toolFailed-sub".into(), fail_sub()),
        ("toolBatchFinished".into(), batch(0)),
        ("toolBatchFinished-rejected".into(), batch(9)),
        ("toolBatchFinished-sub".into(), batch_sub(1)),
        ("permissionRequested".into(), perm("Bash")),
        ("permissionRequested-sub".into(), perm_sub("Bash")),
        ("permissionDenied".into(), denied("Bash", Some("x"))),
        ("permissionDenied-sub".into(), denied_sub("Bash")),
        ("turnStopped".into(), turn_stopped()),
        ("turnFailed-rate".into(), turn_failed("rate_limit")),
        ("turnFailed-other".into(), turn_failed("server_error")),
        ("idlePrompt".into(), idle()),
        ("quotaAutoResumed".into(), quota()),
        ("sessionEnded".into(), session_ended("other")),
        ("otherHook".into(), other("x")),
        ("otherHook-sub".into(), other_sub("x")),
        ("statusLine".into(), status_line()),
        ("transcriptRejected".into(), t_rejected(Some(true))),
        ("transcriptRejected-none".into(), t_rejected(None)),
        ("transcriptInterrupted".into(), t_interrupted(true)),
        ("terminalBusy".into(), busy()),
        ("terminalQuiet".into(), quiet()),
        ("stopRequested-user".into(), stop_req(StopRequester::User)),
        (
            "stopRequested-appQuit".into(),
            stop_req(StopRequester::AppQuit),
        ),
        ("processExited-0".into(), exited(Some(0), None)),
        ("processExited-1".into(), exited(Some(1), None)),
        ("processExited-signal".into(), exited(None, Some(9))),
        ("processExited-none".into(), exited(None, None)),
        ("processLost".into(), lost()),
        ("transcriptActivity".into(), t_activity()),
    ];
    for k in [SQ, DG, SL, TT] {
        for g in [0u64, 1, 2, 7] {
            v.push((
                format!("timerFired-{k:?}-{g}"),
                E::TimerFired {
                    timer: k,
                    generation: g,
                },
            ));
        }
    }
    v
}

/// `restore` of any reachable status (README of the contract, state-machine.md section 3):
/// inactive statuses behave like the machine that reached them; a live status gives a
/// machine that ignores everything but `processLost` (T29b) and ends the card on it (T29).
#[test]
fn restore_of_any_reachable_status_then_process_lost_stops_the_card() {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut live_checked = 0usize;
    let mut inactive_checked = 0usize;
    for seed in 2000..2150u64 {
        let (_rig, statuses) = with_seed(seed, || run_sequence(seed, 60));
        for st in statuses {
            let key = serde_json::to_string(&st).unwrap();
            if !seen.insert(key) {
                continue;
            }
            let live = st.state.is_live();
            let m = SessionMachine::restore(&st, cfg());
            let got = m.status();
            assert_eq!(got.state, st.state, "restore changed the state");
            assert_eq!(got.since, st.since);
            assert_eq!(got.mode, st.mode);
            assert_eq!(got.last_signal_at, st.last_signal_at);
            assert_eq!(got.stop_requested_by, st.stop_requested_by);
            assert_eq!(got.stuck_reason, st.stuck_reason);
            assert_eq!(got.exit, st.exit);
            if live {
                live_checked += 1;
                // Every event but processLost is ignored; then processLost stops the card (T29).
                let mut rig = Rig::restored(&st, cfg());
                let restored_status = rig.status();
                for (n, (_, e)) in representative_events().iter().enumerate() {
                    if matches!(e, E::ProcessLost) {
                        continue;
                    }
                    let out = rig.ev(10_000 + n as i64, e.clone());
                    assert_eq!(out.row, Some("T29b"), "restored live machine, event {e:?}");
                    assert_eq!(out.disposition, Disposition::Ignored);
                    assert_eq!(
                        rig.status(),
                        restored_status,
                        "restored live machine changed on {e:?}"
                    );
                    assert!(out.effects.is_empty());
                }
                let out = rig.ev(99_999, lost());
                assert_eq!(out.row, Some("T29"));
                assert_eq!(
                    out.status.state,
                    S::Stopped,
                    "processLost must stop {:?}",
                    st.state
                );
                assert_eq!(out.status.since, 99_999);
                assert!(out.effects.is_empty(), "no timer is armed after restore");
                let exit = out
                    .status
                    .exit
                    .clone()
                    .expect("exit is present after processLost (errata 12)");
                assert_eq!(exit.code, None);
                assert_eq!(exit.signal, None);
                assert_eq!(exit.session_end_reason.as_deref(), Some("appExited"));
                assert_eq!(exit.stop_requested_by, st.stop_requested_by);
                assert_eq!(exit.at, 99_999);
                assert_eq!(out.status.stuck_reason, None);
                assert_eq!(out.status.tool_in_flight, None);
                // The card can then be launched again (T52), as the core does for a restart.
                let out = rig.ev(100_000, launched(false, true, true));
                assert_eq!(out.row, Some("T52"));
                assert_eq!(out.status.state, S::Starting);
            } else {
                inactive_checked += 1;
                let mut rig = Rig::restored(&st, cfg());
                let out = rig.ev(10_000, status_line());
                assert_eq!(out.row, Some("T53"));
                assert_eq!(
                    rig.status(),
                    st,
                    "restored inactive machine changed on a late hook"
                );
                let out = rig.ev(10_001, launched(false, true, true));
                let want = if st.state == S::Draft { "T01" } else { "T52" };
                assert_eq!(out.row, Some(want));
                assert_eq!(out.status.state, S::Starting);
                assert_eq!(out.status.exit, None);
            }
        }
    }
    assert!(
        live_checked > 40 && inactive_checked > 10,
        "live {live_checked}, inactive {inactive_checked}"
    );
}

/// Timers (section 1): a stale fire changes nothing, a fire does not re-arm itself, the
/// generation of every effect follows the slot, and a current fire acts exactly once.
#[test]
fn a_fire_is_current_exactly_once() {
    // Silence: armed with generation 1 at the SessionStart signal.
    let mut rig = Rig::new(cfg());
    rig.run(&running());
    assert!(rig.timer_armed(SL));
    assert_eq!(rig.timer_generation(SL), 1);
    // The same generation fires once; the second delivery of it is stale (slot cleared).
    let out = rig.input(300_100, &In::Fire(SL));
    assert_eq!(out.row, Some("T24"));
    assert_eq!(out.status.state, S::Stuck);
    let out = rig.ev(
        300_101,
        E::TimerFired {
            timer: SL,
            generation: 1,
        },
    );
    assert_eq!(out.row, Some("T54"));
    assert_eq!(out.disposition, Disposition::Stale);
    assert_eq!(out.status.state, S::Stuck);
    assert!(out.effects.is_empty());

    // A signal restarts Silence with the next generation, so the old one is stale.
    let mut rig = Rig::new(cfg());
    rig.run(&running());
    rig.ev(5_000, status_line());
    assert_eq!(rig.timer_generation(SL), 2);
    let out = rig.ev(
        300_100,
        E::TimerFired {
            timer: SL,
            generation: 1,
        },
    );
    assert_eq!(out.row, Some("T54"));
    assert_eq!(out.status.state, S::Running);

    // A cancel increments the generation too: a tool starts, the Silence slot is cancelled.
    let mut rig = Rig::new(cfg());
    rig.run(&running());
    let out = rig.ev(200, tool("a", "Bash"));
    let cancel = out
        .effects
        .iter()
        .find_map(|e| match e {
            Effect::CancelTimer {
                timer: SL,
                generation,
            } => Some(*generation),
            _ => None,
        })
        .expect("Silence is cancelled while a tool is in flight");
    assert_eq!(
        cancel, 2,
        "CancelTimer carries the generation after the increment (errata 15)"
    );
    let out = rig.ev(
        300_100,
        E::TimerFired {
            timer: SL,
            generation: 1,
        },
    );
    assert_eq!(out.row, Some("T54"));
    let out = rig.ev(
        300_101,
        E::TimerFired {
            timer: SL,
            generation: 2,
        },
    );
    assert_eq!(out.row, Some("T54"), "a cancelled generation never fires");
}

/// Section 3: `set_config` affects timers started afterwards, not the ones already armed.
#[test]
fn set_config_applies_to_timers_started_afterwards() {
    let mut rig = Rig::new(cfg());
    rig.run(&running());
    let new = MachineConfig {
        silence_ms: 1_000,
        tool_timeout_ms: 2_000,
        ..cfg()
    };
    rig.set_config(new);
    let out = rig.ev(500, status_line());
    assert_eq!(
        out.effects.iter().map(fx_of).collect::<Vec<_>>(),
        vec![Fx::Start(SL, 1_000)]
    );
    let out = rig.ev(600, tool("a", "Bash"));
    assert_eq!(
        out.effects.iter().map(fx_of).collect::<Vec<_>>(),
        vec![Fx::Cancel(SL), Fx::Start(TT, 2_000)]
    );
}

/// Rule N, in both directions, over every step of every random run is checked by the rig;
/// this test pins the rule's three exemptions by name so a change to them is visible.
#[test]
fn rule_n_exemptions_by_name() {
    // T05 notifies although the state stays Starting.
    let mut rig = Rig::new(cfg());
    rig.run(&starting(true));
    let out = rig.input(10_000, &In::Fire(SQ));
    assert_eq!(notify_of(&out), Some(NK::AnswerPrompt));
    assert_eq!(out.status.state, S::Starting);
    // T40 notifies although the state stays NeedsPermission.
    let mut rig = Rig::new(cfg());
    rig.run(&needs_permission());
    let out = rig.ev(400, perm("Edit"));
    assert_eq!(notify_of(&out), Some(NK::NeedsPermission));
    // T03, T06, T06b and T33's own branch never notify.
    let mut rig = Rig::new(cfg());
    rig.run(&starting(false));
    assert_eq!(notify_of(&rig.ev(100, ss("startup"))), None);
    let mut rig = Rig::new(cfg());
    rig.run(&starting(true));
    assert_eq!(notify_of(&rig.input(60_000, &In::Fire(DG))), None);
    let mut rig = Rig::new(cfg());
    rig.run(&degraded_waiting());
    assert_eq!(notify_of(&rig.ev(61_000, ss("startup"))), None);
    // A request is dropped when the state after equals the state before (T18 through T51e).
    let mut m = SessionMachine::new_draft(0, cfg());
    for (at, e) in [
        (0, launched(false, true, true)),
        (100, ss("startup")),
        (200, turn_failed("rate_limit")),
    ] {
        m.step(MachineInput { at, event: e });
    }
    let out = m.step(MachineInput {
        at: 500_000,
        event: turn_failed("rate_limit"),
    });
    assert_eq!(out.status.state, S::Stuck);
    assert_eq!(out.row, Some("T18"));
    assert!(
        !out.effects
            .iter()
            .any(|e| matches!(e, Effect::Notify { .. }))
    );
}
