//! End-to-end suite of the fake CLI itself: every scenario in `fixtures/scenarios/` is run
//! to completion through the standalone harness and checked against what its steps say.
//! This is the fake's own suite; it does not exercise the app's relay, adapter or core.

mod common;

use common::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
#[cfg_attr(not(unix), allow(unused_imports))]
use switchyard_fake_cli::scenario::KillSignal;
use switchyard_fake_cli::scenario::{Action, RemoteControlMode, Scenario, TokenKind};

enum Kind {
    /// Fresh launch selected by `@scenario <name>`.
    Fresh,
    /// Generic adapter: `--generic --scenario <name>`.
    Generic,
    /// First launch with the named scenario, then a resume launch that picks `<name>` from
    /// the remembered `resume` field of the first.
    ResumeOf(&'static str),
    /// First launch with the named scenario, then a resume launch of the same session forced
    /// onto `<name>` by the resume prompt `@scenario <name>` (fake-cli.md section 2, item 2).
    ChainAfter(&'static str),
    /// First launch with the named scenario, then a second, fresh launch of `<name>` with a
    /// new `--session-id` (what a restart does).
    RestartAfter(&'static str),
    /// Fresh launch whose process is stopped with SIGHUP (a crashed app drops its PTYs).
    Hup,
    /// Fresh launch of a copy of the fake whose sidecar says this version.
    SidecarVersion(&'static str),
}

fn expected_exit(sc: &Scenario, hup: bool) -> (Option<i32>, Option<i32>) {
    match sc.steps.last().map(|s| &s.action) {
        Some(Action::Exit { code }) => (Some(*code), None),
        Some(Action::Hang) => (Some(if hup { 129 } else { 143 }), None),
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

/// The name the adapter would pass for the card the Remote Control scenarios use.
const RC_NAME: &str = "Remote Control card \u{b7} 3f2a9c1e";

/// Scenarios whose launches carry `--remote-control=<name>` (the card's switch is on).
fn launches_with_rc(name: &str) -> bool {
    matches!(
        name,
        "remote-control-launch" | "remote-control-resume" | "remote-control-unavailable"
    )
}

fn run_kind(name: &str, kind: &Kind) {
    let sc = load(name);
    let env = match kind {
        Kind::SidecarVersion(v) => TestEnv::with(EnvOpts {
            version: Some(v),
            ..Default::default()
        }),
        _ => TestEnv::new(),
    };
    let server = Arc::new(TokenServer::start());
    let hup = matches!(kind, Kind::Hup);
    let mut prior_lines = 0;
    let (out, session_id) = match kind {
        Kind::Fresh | Kind::Hup | Kind::SidecarVersion(_) => {
            let mut o = LaunchOpts::fresh(name);
            o.stop_with_hup = hup;
            o.remote_control = launches_with_rc(name).then(|| RC_NAME.to_string());
            (run(&env, Some(&sc), &o), o.session_id)
        }
        Kind::Generic => {
            let o = LaunchOpts::generic(name);
            (run(&env, Some(&sc), &o), o.session_id)
        }
        Kind::ResumeOf(first_name) | Kind::ChainAfter(first_name) => {
            let first = load(first_name);
            let mut o = LaunchOpts::fresh(first_name);
            o.remote_control = launches_with_rc(first_name).then(|| RC_NAME.to_string());
            let r1 = run(&env, Some(&first), &o);
            assert_eq!(
                r1.code,
                expected_exit(&first, false).0,
                "first launch: {}",
                r1.stderr
            );
            prior_lines = env.transcript(&o.session_id).len();
            let mut resume = LaunchOpts::resume(
                &o.session_id,
                matches!(kind, Kind::ChainAfter(_)).then_some(name),
            );
            resume.server = Some(server.clone());
            resume.remote_control = launches_with_rc(name).then(|| RC_NAME.to_string());
            (run(&env, Some(&sc), &resume), o.session_id)
        }
        Kind::RestartAfter(first_name) => {
            let first = load(first_name);
            let o = LaunchOpts::fresh(first_name);
            let r1 = run(&env, Some(&first), &o);
            assert_eq!(r1.code, expected_exit(&first, false).0, "{}", r1.stderr);
            assert!(r1.hooks.is_empty(), "the first launch must show no session");
            let o2 = LaunchOpts::fresh(name);
            assert_ne!(
                o2.session_id, o.session_id,
                "a restart has a new session id"
            );
            (run(&env, Some(&sc), &o2), o2.session_id)
        }
    };
    check(
        &env,
        &sc,
        &out,
        &session_id,
        prior_lines,
        matches!(kind, Kind::Generic),
        hup,
    );
    check_bridge_env(&sc, &out, &session_id, launches_with_rc(name));
    if launches_with_rc(name) {
        let want = format!("--remote-control={RC_NAME}");
        // The argv is never printed: it can hold the prompt (CodeQL rust/cleartext-logging).
        assert!(
            out.args.contains(&want),
            "{name}: the launch argv lacks --remote-control=<name>"
        );
    }
    if let Kind::SidecarVersion(v) = kind {
        let o = env.command().arg("--version").output_safe().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&o.stdout).trim(),
            format!("{v} (Claude Code)")
        );
    }
    if name == "stale-hook" {
        check_stale_hook(&env, &server, &session_id, &out);
    }
    env.assert_home_untouched();
}

/// The `previousLaunch` hook step went to the endpoint with the first launch's token, once,
/// and was not relayed.
fn check_stale_hook(env: &TestEnv, server: &TokenServer, session_id: &str, out: &Outcome) {
    let tokens: Vec<String> = env.state_file(session_id)["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .collect();
    assert_eq!(tokens.len(), 2, "one token per launch");
    assert_ne!(tokens[0], tokens[1]);
    assert_eq!(
        tokens[1],
        launch_token(&out.args),
        "the last token is this launch's"
    );
    let seen = server.seen.lock().unwrap();
    assert_eq!(
        seen.len(),
        1,
        "exactly the stale POST reaches the endpoint: {seen:?}"
    );
    assert_eq!(seen[0].token, tokens[0], "the previous launch's token");
    assert_eq!(seen[0].path, "/v1/hook/card-test");
    assert_eq!(seen[0].body["hook_event_name"], "Stop");
    assert_eq!(seen[0].body["session_id"], session_id);
}

/// Checks that hold for every scenario, derived from its steps.
fn check(
    env: &TestEnv,
    sc: &Scenario,
    out: &Outcome,
    session_id: &str,
    prior_lines: usize,
    generic: bool,
    hup: bool,
) {
    let (code, signal) = expected_exit(sc, hup);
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
            Action::Hook {
                event,
                fields,
                token,
                ..
            } => {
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
                // A `previousLaunch` step is POSTed by the fake itself: no relay runs for it.
                if !generic
                    && REGISTERED.contains(&event.as_str())
                    && *token != Some(TokenKind::PreviousLaunch)
                {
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
        // fake-cli.md section 3: transcript_path is in every status line payload.
        assert_eq!(
            b["transcript_path"],
            env.tmp
                .join("switchyard-fake-cli")
                .join(format!("{session_id}.jsonl"))
                .to_string_lossy()
                .as_ref(),
            "{}: status line transcript_path",
            sc.name
        );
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

/// Every hook and status line command sees `CLAUDE_CODE_BRIDGE_SESSION_ID=fake-bridge-<id>`
/// exactly while Remote Control is connected (fake-cli.md section 3, `remoteControl`), and
/// never otherwise.
fn check_bridge_env(sc: &Scenario, out: &Outcome, session_id: &str, flag: bool) {
    let mut connected = flag && sc.remote_control == RemoteControlMode::Connect;
    let mut cur = session_id.to_string();
    let mut want: Vec<Option<String>> = Vec::new();
    for s in &sc.steps {
        match &s.action {
            Action::RemoteControl { connected: c } => connected = *c,
            Action::Hook {
                event,
                fields,
                token,
                ..
            } => {
                if event == "SessionStart"
                    && let Some(id) = fields
                        .as_ref()
                        .and_then(|f| f.get("session_id"))
                        .and_then(Value::as_str)
                {
                    cur = id.to_string();
                }
                if REGISTERED.contains(&event.as_str()) && *token != Some(TokenKind::PreviousLaunch)
                {
                    want.push(connected.then(|| format!("fake-bridge-{cur}")));
                }
            }
            Action::StatusLine { .. } => {
                want.push(connected.then(|| format!("fake-bridge-{cur}")));
            }
            _ => {}
        }
    }
    let got: Vec<Option<String>> = out
        .events
        .iter()
        .take(want.len())
        .map(|e| e["bridgeSessionId"].as_str().map(str::to_string))
        .collect();
    assert_eq!(got, want, "{}: CLAUDE_CODE_BRIDGE_SESSION_ID", sc.name);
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
scenario_test!(background_tasks, "background-tasks", Kind::Fresh);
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
scenario_test!(
    restart_after_decline,
    "restart-after-decline",
    Kind::RestartAfter("trust-declined")
);
scenario_test!(no_hooks, "no-hooks", Kind::Fresh);
scenario_test!(degraded_statusline, "degraded-statusline", Kind::Fresh);
scenario_test!(late_session_start, "late-session-start", Kind::Fresh);
scenario_test!(lost_session_start, "lost-session-start", Kind::Fresh);
scenario_test!(bad_resume, "bad-resume", Kind::ChainAfter("happy-path"));
scenario_test!(killed, "killed", Kind::Fresh);
scenario_test!(readme_ended_1, "readme-ended-1", Kind::Fresh);
scenario_test!(readme_ended_2, "readme-ended-2", Kind::Fresh);
scenario_test!(readme_permission, "readme-permission", Kind::Fresh);
scenario_test!(readme_running, "readme-running", Kind::Fresh);
scenario_test!(readme_waiting, "readme-waiting", Kind::Fresh);
scenario_test!(app_stop, "app-stop", Kind::Fresh);
scenario_test!(app_quit, "app-quit", Kind::Fresh);
scenario_test!(app_quit_crash, "app-quit-crash", Kind::Hup);
scenario_test!(shared_dir, "shared-dir", Kind::Fresh);
scenario_test!(resume, "resume", Kind::ResumeOf("happy-path"));
scenario_test!(clear, "clear", Kind::Fresh);
scenario_test!(cost, "cost", Kind::Fresh);
scenario_test!(
    untested_version,
    "untested-version",
    Kind::SidecarVersion("2.1.400")
);
scenario_test!(stale_hook, "stale-hook", Kind::ChainAfter("happy-path"));
scenario_test!(remote_control_launch, "remote-control-launch", Kind::Fresh);
scenario_test!(
    remote_control_resume,
    "remote-control-resume",
    Kind::ChainAfter("remote-control-launch")
);
scenario_test!(
    remote_control_unavailable,
    "remote-control-unavailable",
    Kind::Fresh
);
scenario_test!(
    remote_control_mid_session,
    "remote-control-mid-session",
    Kind::Fresh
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

/// `typeAnswer` types the bytes of the next unanswered `waitInput` (fake-cli.md section 4),
/// so a scenario needs exactly one `typeAnswer` expectation per `waitInput` step, or the
/// harness would leave the fake waiting. `CORE:` waits are typed by the core itself.
#[test]
fn every_wait_input_has_a_type_answer_expectation() {
    let mut bad = Vec::new();
    for name in scenario_files() {
        let sc = load(&name);
        let waits = sc
            .steps
            .iter()
            .filter(|s| {
                matches!(s.action, Action::WaitInput { .. })
                    && !s.note.as_deref().is_some_and(|n| n.starts_with("CORE:"))
            })
            .count();
        let types = sc
            .expect
            .iter()
            .filter(|e| e.app_action.as_deref() == Some("typeAnswer"))
            .count();
        if waits != types {
            bad.push(format!("{name}: {waits} waitInput, {types} typeAnswer"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ---------------------------------------------------------------------------------------
// Coverage of the state machine, read from the contracts themselves
// ---------------------------------------------------------------------------------------

fn contract(file: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/contracts")
        .join(file);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Row ids (`T01`, `T35b`) found in a piece of text.
fn row_ids(text: &str) -> BTreeSet<String> {
    let b = text.as_bytes();
    let mut ids = BTreeSet::new();
    let mut i = 0;
    while i + 2 < b.len() {
        let boundary = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        if boundary && b[i] == b'T' && b[i + 1].is_ascii_digit() && b[i + 2].is_ascii_digit() {
            let mut end = i + 3;
            if end < b.len() && b[end].is_ascii_lowercase() {
                end += 1;
            }
            if end == b.len() || !b[end].is_ascii_alphanumeric() {
                ids.insert(text[i..end].to_string());
            }
            i = end;
        } else {
            i += 1;
        }
    }
    ids
}

/// state-machine.md section 5 rows (83 since issue #25).
fn contract_rows() -> BTreeSet<String> {
    contract("state-machine.md")
        .lines()
        .filter_map(|l| l.strip_prefix("| T"))
        .filter_map(|l| l.split('|').next())
        .map(|id| format!("T{}", id.trim()))
        .collect()
}

/// The required-scenarios table of fake-cli.md section 5: scenario name -> rows column.
fn contract_table() -> BTreeMap<String, BTreeSet<String>> {
    let doc = contract("fake-cli.md");
    let section = doc
        .split("## 5. Required scenarios")
        .nth(1)
        .expect("fake-cli.md section 5")
        .split("**Unit-test only**")
        .next()
        .unwrap();
    let mut table = BTreeMap::new();
    for line in section.lines().filter(|l| l.starts_with("| `")) {
        let cells: Vec<&str> = line.split('|').collect();
        let name = cells[1].trim().trim_start_matches('`');
        let name = name.split('`').next().unwrap().to_string();
        let rows = row_ids(cells[cells.len() - 2]);
        assert!(
            table.insert(name.clone(), rows).is_none(),
            "scenario {name} appears twice in the contract table"
        );
    }
    table
}

/// Rows that the contract lists as unit-test only (fake-cli.md section 5: no reliable
/// end-to-end trigger, or a timing race; T35b because the 50 ms guard cannot be hit reliably
/// through real processes, T54 because it needs a stale timer generation).
const UNIT_TEST_ONLY: &[&str] = &[
    "T04b", "T06b", "T28d", "T29b", "T32b", "T33b", "T35b", "T39b", "T39c", "T44b", "T44c", "T47b",
    "T47c", "T48c", "T51e", "T51f", "T53", "T54", "T55",
];

/// T49 is covered by `repeated-failures` for `toolStarted` and `toolFailed`; the contract's
/// unit-only list names only its `toolBatchFinished` form.
const PARTLY_UNIT_ONLY: &[&str] = &["T49"];

/// The contract's unit-only list and ours must be the same list.
#[test]
fn unit_only_list_matches_the_contract_exactly() {
    let doc = contract("fake-cli.md");
    let para = doc
        .split("**Unit-test only**")
        .nth(1)
        .expect("a **Unit-test only** paragraph in fake-cli.md")
        .lines()
        .next()
        .unwrap();
    let from_contract = row_ids(para);
    assert!(from_contract.len() >= 15, "could not read {para:?}");
    let ours: BTreeSet<String> = UNIT_TEST_ONLY
        .iter()
        .chain(PARTLY_UNIT_ONLY)
        .map(|r| r.to_string())
        .collect();
    assert_eq!(
        ours, from_contract,
        "unit-only list differs from fake-cli.md"
    );
}

/// Every row of state-machine.md is claimed by a scenario or listed unit-only.
///
/// What this proves and what it does not: it proves that the `rows` claims cover the table.
/// Nothing verifies a claim until the state machine and the end-to-end harness exist
/// (Phase 2); until then a claim is the test engineer's statement of intent.
#[test]
fn scenarios_cover_every_state_machine_row() {
    let mut covered = BTreeSet::new();
    for name in scenario_files() {
        covered.extend(load(&name).rows);
    }
    let rows = contract_rows();
    assert!(
        rows.len() >= 79,
        "could not read the table from state-machine.md: {rows:?}"
    );
    let unit_only: BTreeSet<String> = UNIT_TEST_ONLY.iter().map(|r| r.to_string()).collect();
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
    let ghosts: Vec<_> = unit_only.difference(&rows).collect();
    assert!(
        ghosts.is_empty(),
        "unit-only rows that do not exist: {ghosts:?}"
    );
}

/// Each scenario of the contract table exists, as `<name>.json` or as `<name>-<variant>.json`
/// files, and the rows its files claim are exactly the rows of its table line; no file is
/// outside the table.
#[test]
fn scenario_files_match_the_contract_table_exactly() {
    let table = contract_table();
    assert!(table.len() >= 35, "could not read the table: {table:?}");
    let files = scenario_files();
    let owner = |file: &str| -> Option<&String> {
        table
            .keys()
            .filter(|n| file == n.as_str() || file.starts_with(&format!("{n}-")))
            .max_by_key(|n| n.len())
    };
    let mut claimed: BTreeMap<&String, BTreeSet<String>> = BTreeMap::new();
    let mut orphans = Vec::new();
    for f in &files {
        // README screenshot scenarios (issue #13) claim no state-machine rows and are not
        // part of the required-scenarios table.
        if f.starts_with("readme-") {
            assert!(
                load(f).rows.is_empty(),
                "{f}: README scenarios claim no rows"
            );
            continue;
        }
        // A chain scenario named in fake-cli.md section 7.1 is owned by its first scenario.
        let owned = match f.as_str() {
            "remote-control-resume" => table.get_key_value("remote-control-launch").map(|(k, _)| k),
            _ => owner(f),
        };
        match owned {
            Some(n) => claimed.entry(n).or_default().extend(load(f).rows),
            None => orphans.push(f.clone()),
        }
    }
    assert!(
        orphans.is_empty(),
        "files outside the contract table: {orphans:?}"
    );
    for (name, rows) in &table {
        let got = claimed
            .get(name)
            .unwrap_or_else(|| panic!("required scenario {name} has no file"));
        assert_eq!(
            got, rows,
            "rows claimed for {name} differ from the contract"
        );
    }
}

/// Variants of one scenario are separate files named `<name>-<variant>`: the families the
/// contract names must have more than one file, and a base name and a family never collide.
#[test]
fn scenario_families_have_their_variants() {
    let files = scenario_files();
    for (family, want) in [
        ("permission-next-events", 8),
        ("stuck-exits", 4),
        ("rate-limit", 2),
        ("app-quit", 2),
    ] {
        let n = files
            .iter()
            .filter(|f| f.as_str() == family || f.starts_with(&format!("{family}-")))
            .count();
        assert!(n >= want, "{family}: {n} files, expected at least {want}");
    }
}

/// `bad-resume` and `stale-hook` follow `happy-path`; their chain is only sound if the first
/// launch ends cleanly and offers session evidence.
#[test]
fn chain_starting_points_end_cleanly_with_session_evidence() {
    let first = load("happy-path");
    assert!(
        first
            .steps
            .iter()
            .any(|s| matches!(&s.action, Action::Hook { event, .. } if event == "SessionStart"))
    );
    assert!(matches!(
        first.steps.last().map(|s| &s.action),
        Some(Action::Exit { code: 0 })
    ));
    assert_eq!(first.resume.as_deref(), Some("resume"));
    let decl = load("trust-declined");
    assert!(
        !decl
            .steps
            .iter()
            .any(|s| matches!(s.action, Action::Hook { .. } | Action::StatusLine { .. })),
        "the declined trust dialog must leave no session evidence"
    );
}
