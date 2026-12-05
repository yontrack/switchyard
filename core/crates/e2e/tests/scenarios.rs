//! One end-to-end test per scenario file in `fixtures/scenarios/`: the scenario runs against a
//! real `AppCore` (real store on a temp data dir, real session manager, real adapters, the real
//! `switchyard-relay` binary, the fake CLI as the agent) and its own `expect` list is the
//! assertion (`docs/contracts/fake-cli.md` section 7).
//!
//! Beyond the expectations each test asserts that the card's persisted state after a reopen of
//! the data directory equals the last expected state, that the temp home's `.claude` is
//! untouched, and that the state-machine rows the scenario file claims in `rows` were in fact
//! applied (read back from the session event log).
//!
//! Needs `switchyard-fake-cli` and `switchyard-relay` built: `cargo build -p switchyard-fake-cli
//! -p switchyard-relay` (`cargo test --workspace` builds both).

use switchyard_e2e::run::run_scenario;
use switchyard_e2e::scenario::scenario_names;

/// A scenario whose `rows` claim does not hold end to end: documented findings, listed here and
/// nowhere else. The test asserts the missing rows are exactly these, so a fix is noticed (the
/// test then fails until the entry is removed) and no new gap hides behind an old one.
/// `(scenario, finding id, rows claimed but not applied)`.
const ROW_FINDINGS: &[(&str, &str, &[&str])] = &[];

/// A scenario whose own expectations fail because the product (or a scenario file) disagrees
/// with the contract: documented findings. The test asserts the run fails with a message that
/// contains the text, and fails if it passes (the finding is fixed).
/// `(scenario, finding id, text the failure message contains)`.
///
/// `RC-1`: `adapter.md` section 5.9 has the adapter emit `RemoteControl { active }` only for
/// the first body of a launch and when the value changes, while `commands.md` section 4.7 raises
/// `remoteControlInactive` only when an `active: false` output arrives 30 s after the request
/// point. A launch whose first hook (`SessionStart`, milliseconds after the spawn) already says
/// "not connected" never emits `false` again, so the notice cannot appear (the scenario row of
/// `fake-cli.md` section 5 describes exactly that flow). Needs a contract decision.
const RUN_FINDINGS: &[(&str, &str, &str)] = &[(
    "remote-control-unavailable",
    "RC-1",
    "notices are [], expected [\"remoteControlInactive\"]",
)];

async fn scenario_test(name: &str) {
    let result = run_scenario(name).await;
    let finding = RUN_FINDINGS.iter().find(|(s, _, _)| *s == name);
    let outcome = match (finding, result) {
        (None, Ok(outcome)) => outcome,
        (None, Err(e)) => panic!("{e}"),
        (Some((_, id, text)), Err(e)) => {
            assert!(
                e.contains(text),
                "scenario `{name}` is a documented known finding ({id}) but failed differently: {e}"
            );
            println!("E2E-RESULT {name} known-finding {id}");
            return;
        }
        (Some((_, id, _)), Ok(_)) => {
            panic!(
                "scenario `{name}` passes now: finding {id} is fixed, remove it from RUN_FINDINGS"
            )
        }
    };
    println!(
        "E2E-RESULT {name} wall={:?} claimed={:?} applied={:?} missing={:?}",
        outcome.wall, outcome.claimed, outcome.applied, outcome.missing
    );
    assert_eq!(
        outcome.settings_hash_before, outcome.settings_hash_after,
        "scenario `{name}`: the settings files under the temp home changed"
    );
    assert_eq!(
        outcome.home_top_level,
        [".claude"],
        "scenario `{name}`: something other than the planted .claude is under the temp home"
    );
    assert!(
        outcome.replay_mismatches.is_empty(),
        "scenario `{name}`: replaying the logged inputs through the machine disagrees with the \
         log: {:?}",
        outcome.replay_mismatches
    );
    let known = ROW_FINDINGS.iter().find(|(s, _, _)| *s == name);
    match known {
        None => assert!(
            outcome.missing.is_empty(),
            "scenario `{name}` claims rows {:?} that the state machine never applied: missing \
             {:?}; applied {:?}",
            outcome.claimed,
            outcome.missing,
            outcome.applied
        ),
        Some((_, id, rows)) => {
            let mut expected: Vec<String> = rows.iter().map(|r| (*r).to_owned()).collect();
            expected.sort();
            let mut missing = outcome.missing.clone();
            missing.sort();
            assert_eq!(
                missing, expected,
                "scenario `{name}` is a documented row finding ({id}); the rows missing now differ"
            );
        }
    }
}

macro_rules! scenario_tests {
    ($($test:ident => $name:literal,)*) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            async fn $test() {
                scenario_test($name).await;
            }
        )*
        /// Every scenario that has a test.
        const TESTED: &[&str] = &[$($name),*];
    };
}

scenario_tests! {
    app_quit_crash => "app-quit-crash",
    app_quit => "app-quit",
    app_stop => "app-stop",
    auto_denied => "auto-denied",
    bad_resume => "bad-resume",
    clear => "clear",
    cost => "cost",
    degraded_statusline => "degraded-statusline",
    generic_relaunch => "generic-relaunch",
    generic_shell => "generic-shell",
    happy_path => "happy-path",
    idle_backstop => "idle-backstop",
    interrupt_tool => "interrupt-tool",
    killed => "killed",
    late_session_start => "late-session-start",
    lost_session_start => "lost-session-start",
    no_hooks => "no-hooks",
    no_prompt => "no-prompt",
    permission_approve_tool_event => "permission-approve-tool-event",
    permission_approve => "permission-approve",
    permission_deny => "permission-deny",
    permission_next_events_denied => "permission-next-events-denied",
    permission_next_events_other_hook => "permission-next-events-other-hook",
    permission_next_events_prompt => "permission-next-events-prompt",
    permission_next_events_second_request => "permission-next-events-second-request",
    permission_next_events_stop_failure => "permission-next-events-stop-failure",
    permission_next_events_stop => "permission-next-events-stop",
    permission_next_events_tool_started => "permission-next-events-tool-started",
    permission_next_events_while_waiting => "permission-next-events-while-waiting",
    rate_limit_prompt => "rate-limit-prompt",
    rate_limit => "rate-limit",
    remote_control_launch => "remote-control-launch",
    remote_control_mid_session => "remote-control-mid-session",
    remote_control_resume => "remote-control-resume",
    remote_control_unavailable => "remote-control-unavailable",
    rejected_calls => "rejected-calls",
    repeated_failures => "repeated-failures",
    restart_after_decline => "restart-after-decline",
    readme_ended_1 => "readme-ended-1",
    readme_ended_2 => "readme-ended-2",
    readme_permission => "readme-permission",
    readme_running => "readme-running",
    readme_waiting => "readme-waiting",
    resume => "resume",
    shared_dir => "shared-dir",
    silence => "silence",
    stale_hook => "stale-hook",
    stuck_exits_interrupt => "stuck-exits-interrupt",
    stuck_exits_permission => "stuck-exits-permission",
    stuck_exits_stop => "stuck-exits-stop",
    stuck_exits_timer => "stuck-exits-timer",
    stuck_subagent => "stuck-subagent",
    subagent_noise => "subagent-noise",
    background_tasks => "background-tasks",
    tool_timeout => "tool-timeout",
    trust_declined => "trust-declined",
    trust_dialog => "trust-dialog",
    turn_error => "turn-error",
    untested_version => "untested-version",
}

/// A scenario file with no test, or a test with no file, fails here.
#[test]
fn every_scenario_file_has_a_test_and_every_test_has_a_file() {
    let files = scenario_names();
    let missing_test: Vec<_> = files
        .iter()
        .filter(|f| !TESTED.contains(&f.as_str()))
        .collect();
    let missing_file: Vec<_> = TESTED
        .iter()
        .filter(|t| !files.iter().any(|f| f == *t))
        .collect();
    assert!(
        missing_test.is_empty() && missing_file.is_empty(),
        "scenario files without a test: {missing_test:?}; tests without a file: {missing_file:?}"
    );
    let named = ROW_FINDINGS
        .iter()
        .map(|f| f.0)
        .chain(RUN_FINDINGS.iter().map(|f| f.0));
    for scenario in named {
        assert!(
            TESTED.contains(&scenario),
            "a finding names the unknown scenario `{scenario}`"
        );
    }
}
