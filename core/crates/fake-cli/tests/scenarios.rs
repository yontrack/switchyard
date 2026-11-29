//! End-to-end suite of the fake CLI itself: every scenario in `fixtures/scenarios/` is run
//! to completion through the standalone harness and checked against what its steps say.
//! This is the fake's own suite; it does not exercise the app's relay, adapter or core.

mod common;

use common::*;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
#[cfg_attr(not(unix), allow(unused_imports))]
use switchyard_fake_cli::scenario::KillSignal;
use switchyard_fake_cli::scenario::{Action, Scenario};

enum Kind {
    /// Fresh launch selected by `@scenario <name>`.
    Fresh,
    /// Generic adapter: `--generic --scenario <name>`.
    Generic,
    /// First launch with the named scenario, then a resume launch that picks `<name>` from
    /// the remembered `resume` field of the first.
    ResumeOf(&'static str),
    /// A resume launch of an unknown session id, forced onto `<name>` by prompt.
    ResumeUnknown,
}

fn expected_exit(sc: &Scenario) -> (Option<i32>, Option<i32>) {
    match sc.steps.last().map(|s| &s.action) {
        Some(Action::Exit { code }) => (Some(*code), None),
        Some(Action::Hang) => (Some(143), None),
        Some(Action::KillSelf { signal }) => {
            #[cfg(unix)]
            {
                let n = match signal {
                    KillSignal::Kill => 9,
                    KillSignal::Term => 15,
                    KillSignal::Hup => 1,
                };
                (None, Some(n))
            }
            #[cfg(not(unix))]
            {
                let _ = signal;
                (Some(137), None)
            }
        }
        _ => (Some(0), None),
    }
}

fn run_kind(name: &str, kind: &Kind) {
    let sc = load(name);
    let env = TestEnv::new();
    let (out, prior_lines, session_id) = match kind {
        Kind::Fresh => {
            let o = LaunchOpts::fresh(name);
            let r = run(&env, Some(&sc), &o);
            (r, 0, o.session_id)
        }
        Kind::Generic => {
            let o = LaunchOpts::generic(name);
            let r = run(&env, Some(&sc), &o);
            (r, 0, o.session_id)
        }
        Kind::ResumeOf(first_name) => {
            let first = load(first_name);
            let o = LaunchOpts::fresh(first_name);
            let r1 = run(&env, Some(&first), &o);
            assert_eq!(
                r1.code,
                expected_exit(&first).0,
                "first launch: {}",
                r1.stderr
            );
            let prior = env.transcript(&o.session_id).len();
            let r = run(&env, Some(&sc), &LaunchOpts::resume(&o.session_id, None));
            (r, prior, o.session_id)
        }
        Kind::ResumeUnknown => {
            let o = LaunchOpts::resume(&new_session_id(), Some(name));
            let r = run(&env, Some(&sc), &o);
            (r, 0, o.session_id)
        }
    };
    check(
        &env,
        &sc,
        &out,
        &session_id,
        prior_lines,
        matches!(kind, Kind::Generic),
    );
    env.assert_home_untouched();
}

/// Checks that hold for every scenario, derived from its steps.
fn check(
    env: &TestEnv,
    sc: &Scenario,
    out: &Outcome,
    session_id: &str,
    prior_lines: usize,
    generic: bool,
) {
    let (code, signal) = expected_exit(sc);
    #[cfg(unix)]
    {
        assert_eq!(out.signal, signal, "{}: signal ({})", sc.name, out.stderr);
        assert_eq!(out.code, code, "{}: exit code ({})", sc.name, out.stderr);
    }
    #[cfg(not(unix))]
    {
        let _ = signal;
        if !matches!(sc.steps.last().map(|s| &s.action), Some(Action::Hang)) {
            assert_eq!(out.code, code, "{}: exit code", sc.name);
        }
    }

    // Hook events, in order, only registered ones, with the contract's body fields.
    let mut expected = Vec::new();
    let mut ids = Vec::new(); // session id in force for each expected hook
    let mut cur = session_id.to_string();
    let mut started = false;
    let mut statuses = 0;
    let mut transcript_steps = 0;
    for s in &sc.steps {
        match &s.action {
            Action::Hook { event, fields, .. } => {
                if event == "SessionStart" {
                    started = true;
                    if let Some(id) = fields
                        .as_ref()
                        .and_then(|f| f.get("session_id"))
                        .and_then(Value::as_str)
                    {
                        cur = id.to_string();
                    }
                }
                if !generic && REGISTERED.contains(&event.as_str()) {
                    expected.push(event.clone());
                    ids.push(cur.clone());
                }
            }
            Action::StatusLine { .. } if !generic => statuses += 1,
            Action::Transcript { .. } => transcript_steps += 1,
            Action::CostState => transcript_steps += 2,
            _ => {}
        }
    }
    let stopped_by_harness = matches!(sc.steps.last().map(|s| &s.action), Some(Action::Hang));
    if stopped_by_harness && started && sc.signals.is_none() {
        #[cfg(unix)]
        {
            expected.push("SessionEnd".into());
            ids.push(cur.clone());
        }
    }
    #[cfg(not(unix))]
    if stopped_by_harness {
        return;
    }
    assert_eq!(out.hook_names(), expected, "{}: hook sequence", sc.name);
    for (h, want_id) in out.hooks.iter().zip(&ids) {
        let b = &h["body"];
        let ev = b["hook_event_name"].as_str().unwrap();
        assert_eq!(b["session_id"], *want_id, "{}: {ev} session_id", sc.name);
        let tp = Path::new(b["transcript_path"].as_str().unwrap());
        assert_eq!(
            tp.parent().unwrap(),
            env.tmp.join("switchyard-fake-cli"),
            "{}: transcript dir",
            sc.name
        );
        assert_eq!(
            tp.file_name().unwrap().to_str().unwrap(),
            format!("{want_id}.jsonl")
        );
        assert_eq!(
            b["cwd"],
            env.work.to_string_lossy().as_ref(),
            "{}: {ev} cwd",
            sc.name
        );
        assert_eq!(
            b.get("permission_mode").is_some(),
            ev != "SessionStart",
            "{}: {ev} permission_mode presence",
            sc.name
        );
        assert!(
            b["transcript_path"]
                .as_str()
                .unwrap()
                .find(".claude")
                .is_none()
        );
    }

    // Status lines.
    assert_eq!(
        out.status_lines.len(),
        statuses,
        "{}: status line count",
        sc.name
    );
    let want_version = sc.version.clone().unwrap_or_else(|| "2.1.326".into());
    let want_model = sc
        .model
        .as_ref()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "fake-model".into());
    for s in &out.status_lines {
        let b = &s["body"];
        assert_eq!(b["version"], want_version.as_str());
        assert_eq!(b["model"]["id"], want_model.as_str());
        assert!(b["cost"]["total_cost_usd"].is_number());
        assert_eq!(b["session_id"], session_id);
    }
    if statuses > 0 {
        assert!(
            out.output.contains("FAKESTATUS"),
            "{}: status line output reaches the terminal",
            sc.name
        );
    }

    // Transcript lines: one per transcript step, two per costState.
    if !sc.name.eq("clear") {
        let n = env.transcript(session_id).len() - prior_lines;
        assert_eq!(n, transcript_steps, "{}: transcript line count", sc.name);
    }

    // Scripted terminal output reaches stdout.
    for s in &sc.steps {
        if let Action::Output { text: Some(t), .. } = &s.action {
            let t = t.trim();
            if !t.is_empty() && t.is_ascii() {
                let first_line = t.lines().next().unwrap().trim();
                assert!(
                    out.output.contains(first_line),
                    "{}: output {first_line:?} missing",
                    sc.name
                );
            }
        }
    }
}

macro_rules! scenario_test {
    ($fn_name:ident, $name:expr, $kind:expr) => {
        #[test]
        fn $fn_name() {
            run_kind($name, &$kind);
        }
    };
}

scenario_test!(happy_path, "happy-path", Kind::Fresh);
scenario_test!(no_prompt, "no-prompt", Kind::Fresh);
scenario_test!(permission_approve, "permission-approve", Kind::Fresh);
scenario_test!(
    permission_approve_tool_event,
    "permission-approve-tool-event",
    Kind::Fresh
);
scenario_test!(permission_guard, "permission-guard", Kind::Fresh);
scenario_test!(permission_deny, "permission-deny", Kind::Fresh);
scenario_test!(
    pne_tool_started,
    "permission-next-events-tool-started",
    Kind::Fresh
);
scenario_test!(pne_stop, "permission-next-events-stop", Kind::Fresh);
scenario_test!(
    pne_second_request,
    "permission-next-events-second-request",
    Kind::Fresh
);
scenario_test!(pne_denied, "permission-next-events-denied", Kind::Fresh);
scenario_test!(pne_prompt, "permission-next-events-prompt", Kind::Fresh);
scenario_test!(
    pne_stop_failure,
    "permission-next-events-stop-failure",
    Kind::Fresh
);
scenario_test!(
    pne_other_hook,
    "permission-next-events-other-hook",
    Kind::Fresh
);
scenario_test!(
    pne_while_waiting,
    "permission-next-events-while-waiting",
    Kind::Fresh
);
scenario_test!(interrupt_tool, "interrupt-tool", Kind::Fresh);
scenario_test!(subagent_noise, "subagent-noise", Kind::Fresh);
scenario_test!(repeated_failures, "repeated-failures", Kind::Fresh);
scenario_test!(rejected_calls, "rejected-calls", Kind::Fresh);
scenario_test!(silence, "silence", Kind::Fresh);
scenario_test!(tool_timeout, "tool-timeout", Kind::Fresh);
scenario_test!(stuck_subagent, "stuck-subagent", Kind::Fresh);
scenario_test!(stuck_exits_stop, "stuck-exits-stop", Kind::Fresh);
scenario_test!(
    stuck_exits_permission,
    "stuck-exits-permission",
    Kind::Fresh
);
scenario_test!(stuck_exits_interrupt, "stuck-exits-interrupt", Kind::Fresh);
scenario_test!(stuck_exits_timer, "stuck-exits-timer", Kind::Fresh);
scenario_test!(rate_limit, "rate-limit", Kind::Fresh);
scenario_test!(rate_limit_prompt, "rate-limit-prompt", Kind::Fresh);
scenario_test!(turn_error, "turn-error", Kind::Fresh);
scenario_test!(auto_denied, "auto-denied", Kind::Fresh);
scenario_test!(idle_backstop, "idle-backstop", Kind::Fresh);
scenario_test!(trust_dialog, "trust-dialog", Kind::Fresh);
scenario_test!(trust_declined, "trust-declined", Kind::Fresh);
scenario_test!(no_hooks, "no-hooks", Kind::Fresh);
scenario_test!(late_session_start, "late-session-start", Kind::Fresh);
scenario_test!(lost_session_start, "lost-session-start", Kind::Fresh);
scenario_test!(bad_resume, "bad-resume", Kind::ResumeUnknown);
scenario_test!(killed, "killed", Kind::Fresh);
scenario_test!(app_stop, "app-stop", Kind::Fresh);
scenario_test!(app_quit, "app-quit", Kind::Fresh);
scenario_test!(shared_dir, "shared-dir", Kind::Fresh);
scenario_test!(resume, "resume", Kind::ResumeOf("happy-path"));
scenario_test!(clear, "clear", Kind::Fresh);
scenario_test!(cost, "cost", Kind::Fresh);
scenario_test!(untested_version, "untested-version", Kind::Fresh);
scenario_test!(stale_hook, "stale-hook", Kind::Fresh);
scenario_test!(
    stale_hook_resume,
    "stale-hook-resume",
    Kind::ResumeOf("stale-hook")
);
scenario_test!(generic_shell, "generic-shell", Kind::Generic);
scenario_test!(generic_relaunch, "generic-relaunch", Kind::Generic);

fn scenario_files() -> BTreeSet<String> {
    std::fs::read_dir(REPO_SCENARIOS)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            n.strip_suffix(".json").map(str::to_string)
        })
        .collect()
}

/// A scenario file nobody runs would rot; this keeps the list above and the directory in step.
#[test]
fn every_scenario_file_has_a_test() {
    let source = include_str!("scenarios.rs");
    for name in scenario_files() {
        assert!(
            source.contains(&format!("\"{name}\"")),
            "scenario {name} has no test in tests/scenarios.rs"
        );
    }
}

/// Every file parses against the format (unknown fields rejected), validates, and its
/// fixture references exist.
#[test]
fn every_scenario_file_is_valid_and_fixtures_exist() {
    let fixtures = Path::new(REPO_SCENARIOS).parent().unwrap();
    for name in scenario_files() {
        let text = std::fs::read_to_string(Path::new(REPO_SCENARIOS).join(format!("{name}.json")))
            .unwrap();
        let sc = Scenario::parse(&text, &name).unwrap_or_else(|e| panic!("{name}: {e}"));
        for s in sc.steps.iter().chain(sc.signals.iter().flat_map(|g| {
            g.sigterm
                .iter()
                .chain(g.sighup.iter())
                .chain(g.sigint.iter())
                .flatten()
        })) {
            let fx = match &s.action {
                Action::Hook { fixture, .. }
                | Action::StatusLine { fixture, .. }
                | Action::Transcript { fixture, .. } => fixture,
                _ => continue,
            };
            if let Some(f) = fx {
                assert!(
                    fixtures.join(f).is_file(),
                    "{name}: fixture {f} does not exist"
                );
            }
        }
        if let Some(r) = &sc.resume {
            assert!(
                scenario_files().contains(r),
                "{name}: resume scenario {r} does not exist"
            );
        }
    }
}

/// state-machine.md section 5 rows, read from the contract itself.
fn contract_rows() -> BTreeSet<String> {
    let doc =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/contracts/state-machine.md");
    let text = std::fs::read_to_string(doc).unwrap();
    text.lines()
        .filter_map(|l| l.strip_prefix("| T"))
        .filter_map(|l| l.split('|').next())
        .map(|id| format!("T{}", id.trim()))
        .collect()
}

/// Rows that no scenario can exercise end to end, with the reason.
const UNIT_TEST_ONLY: &[(&str, &str)] = &[
    (
        "T53",
        "events in draft, ended or failed are ignored: no live process can send them",
    ),
    (
        "T34",
        "needs a transcript_path, which only a hook payload provides, so it cannot occur without hooks",
    ),
];

#[test]
fn scenarios_cover_every_state_machine_row() {
    let mut covered = BTreeSet::new();
    for name in scenario_files() {
        covered.extend(load(&name).rows);
    }
    let rows = contract_rows();
    assert!(
        rows.len() >= 55,
        "could not read the table from state-machine.md: {rows:?}"
    );
    let unit_only: BTreeSet<String> = UNIT_TEST_ONLY.iter().map(|(r, _)| r.to_string()).collect();
    let missing: Vec<_> = rows
        .difference(&covered)
        .filter(|r| !unit_only.contains(*r))
        .collect();
    assert!(missing.is_empty(), "rows without a scenario: {missing:?}");
    let unknown: Vec<_> = covered.difference(&rows).collect();
    assert!(
        unknown.is_empty(),
        "scenarios name rows that do not exist: {unknown:?}"
    );
    let wrongly_listed: Vec<_> = unit_only.intersection(&covered).collect();
    assert!(
        wrongly_listed.is_empty(),
        "rows listed unit-test-only but covered: {wrongly_listed:?}"
    );
}

/// The contract's required scenario names, each present as a file or as a family of
/// `<name>-<variant>` files (permission-next-events, stuck-exits).
#[test]
fn every_required_scenario_exists() {
    const REQUIRED: &[&str] = &[
        "happy-path",
        "no-prompt",
        "permission-approve",
        "permission-guard",
        "permission-deny",
        "permission-next-events",
        "interrupt-tool",
        "subagent-noise",
        "repeated-failures",
        "rejected-calls",
        "silence",
        "tool-timeout",
        "stuck-subagent",
        "stuck-exits",
        "rate-limit",
        "turn-error",
        "auto-denied",
        "idle-backstop",
        "trust-dialog",
        "trust-declined",
        "no-hooks",
        "late-session-start",
        "lost-session-start",
        "bad-resume",
        "killed",
        "app-stop",
        "app-quit",
        "resume",
        "clear",
        "cost",
        "untested-version",
        "shared-dir",
        "stale-hook",
        "generic-shell",
        "generic-relaunch",
    ];
    let files = scenario_files();
    for r in REQUIRED {
        let family = format!("{r}-");
        assert!(
            files.contains(*r) || files.iter().any(|f| f.starts_with(&family)),
            "required scenario {r} is missing"
        );
    }
}
