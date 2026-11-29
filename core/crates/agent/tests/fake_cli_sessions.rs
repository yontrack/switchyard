//! The FAKE CLI, run through the Claude Code and Generic adapters, the platform PTY, the
//! real `switchyard-relay` binary and the `RelayServer`, with the resulting events fed into
//! `SessionMachine` (`docs/contracts/fake-cli.md` sections 5 and 7).
//!
//! This is the first place where the real relay, the server, the adapter and the machine
//! run together. Each test asserts the final state and the notifications of the scenario
//! file's own expectations, and that every row the scenario file claims in `rows` was really
//! applied by the machine.

#![cfg(unix)]

mod rig;

use rig::{LaunchParams, Obs, Rig, fresh, observed_rows};
use switchyard_agent::{LaunchKind, SessionEvidence};
use switchyard_model::PermissionMode;
use switchyard_state::{MachineEvent as E, NotificationKind as N, SessionState as S};
use uuid::Uuid;

const EXIT: &[u8] = b"/exit\r";
const APPROVE: &[u8] = b"1";
const ESC: &[u8] = b"\x1b";

fn count(obs: &Obs<'_>, pred: impl Fn(&E) -> bool) -> usize {
    obs.events.iter().filter(|e| pred(e)).count()
}

/// True on the second `turnStopped` of a scenario that has two turns.
fn second_stop(obs: &Obs<'_>) -> bool {
    matches!(obs.event, E::TurnStopped) && count(obs, |e| matches!(e, E::TurnStopped)) == 2
}

fn print_rows(name: &str, log: &rig::RunLog) {
    eprintln!(
        "{name}: claimed {:?}, applied {:?}, states {:?}",
        rig::claimed_rows(name),
        observed_rows(log),
        log.states
    );
}

/// Every row a scenario file claims must have been applied by the machine in the run.
fn assert_claimed_rows(name: &str, log: &rig::RunLog) {
    assert_claimed_rows_except(name, log, &[]);
}

/// As above, minus rows listed as known mismatches (each one is a finding in the report).
fn assert_claimed_rows_except(name: &str, log: &rig::RunLog, known: &[&str]) {
    let applied = observed_rows(log);
    let missing: Vec<String> = rig::claimed_rows(name)
        .into_iter()
        .filter(|r| !applied.contains(&r.as_str()) && !known.contains(&r.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "{name}: claimed rows not applied: {missing:?} (applied {applied:?})"
    );
}

#[test]
fn happy_path_ends_with_two_waiting_notifications_and_is_resumable() {
    let rig = Rig::new("happy");
    let run = rig.launch(LaunchParams::claude(
        "card-1",
        Uuid::new_v4(),
        fresh("happy-path"),
    ));
    let done = rig.run(
        run,
        |obs| if second_stop(obs) { vec![EXIT] } else { vec![] },
    );
    print_rows("happy-path", &done.log);
    assert_eq!(done.log.final_state, Some(S::Ended));
    assert_eq!(done.log.notifications, [N::WaitingForMe, N::WaitingForMe]);
    assert_eq!(
        done.log.session_end_reason.as_deref(),
        Some("prompt_input_exit")
    );
    assert!(done.log.evidence.contains(&SessionEvidence::SessionStart));
    // The relay forwarded only registered events, and the one status line.
    assert!(done.log.hooks > 0 && done.log.status_lines == 1);
    assert!(
        !done.events.iter().any(|e| matches!(
            e,
            E::OtherHook { name, .. } if name == "InstructionsLoaded" || name == "MessageDisplay" || name == "SubagentStop"
        )),
        "unregistered events must not reach the relay"
    );
    assert_eq!(rig.server.rejected_total(), 0);
    // Cleanup removed the per-launch files.
    assert!(done.spec.files_written.iter().all(|f| !f.exists()));
    assert_claimed_rows("happy-path", &done.log);
}

#[test]
fn permission_approve_needs_permission_then_running_then_waiting() {
    let rig = Rig::new("approve");
    let run = rig.launch(LaunchParams::claude(
        "card-1",
        Uuid::new_v4(),
        fresh("permission-approve"),
    ));
    let done = rig.run(run, |obs| match obs.event {
        E::PermissionRequested { .. } => vec![APPROVE],
        E::TurnStopped => vec![EXIT],
        _ => vec![],
    });
    print_rows("permission-approve", &done.log);
    assert_eq!(done.log.final_state, Some(S::Ended));
    assert_eq!(
        done.log.notifications,
        [N::NeedsPermission, N::WaitingForMe]
    );
    assert!(done.log.states.contains(&S::NeedsPermission));
    assert_claimed_rows("permission-approve", &done.log);
}

#[test]
fn interrupt_tool_leaves_running_through_the_transcript() {
    let rig = Rig::new("interrupt");
    let cli = Uuid::new_v4();
    // Finding F1: the fake creates the transcript only at its first `transcript` step, which
    // in this scenario is the interrupt record itself. The real CLI has the file long before.
    rig.touch_transcript(cli);
    let run = rig.launch(LaunchParams::claude("card-1", cli, fresh("interrupt-tool")));
    let done = rig.run(run, |obs| match obs.event {
        E::PermissionRequested { .. } => vec![APPROVE],
        // The status line after the approval returns the card to running (T35).
        E::StatusLine if obs.state == S::Running => vec![ESC],
        E::TranscriptInterrupted { .. } => vec![EXIT],
        _ => vec![],
    });
    print_rows("interrupt-tool", &done.log);
    assert_eq!(done.log.final_state, Some(S::Ended));
    assert_eq!(
        done.log.notifications,
        [N::NeedsPermission, N::WaitingForMe]
    );
    assert!(
        done.events
            .iter()
            .any(|e| matches!(e, E::TranscriptInterrupted { .. }))
    );
    assert_claimed_rows("interrupt-tool", &done.log);
}

#[test]
fn no_prompt_waits_for_the_user_without_a_notification() {
    let rig = Rig::new("noprompt");
    let run = rig.launch(LaunchParams::claude(
        "card-1",
        Uuid::new_v4(),
        LaunchKind::Fresh { prompt: None },
    ));
    let done = rig.run(run, |obs| match obs.event {
        E::SessionStarted { .. } => vec![EXIT],
        _ => vec![],
    });
    print_rows("no-prompt", &done.log);
    assert_eq!(done.log.states, [S::Starting, S::WaitingForMe, S::Ended]);
    assert!(done.log.notifications.is_empty());
    assert_claimed_rows("no-prompt", &done.log);
}

#[test]
fn resume_chains_after_happy_path_with_the_argv_the_contract_gives() {
    let rig = Rig::new("resume");
    let cli = Uuid::new_v4();
    let extra = rig.root.join("extra");
    std::fs::create_dir_all(&extra).unwrap();

    let first = rig.launch(LaunchParams::claude("card-1", cli, fresh("happy-path")));
    let first_token = first.token.clone().unwrap();
    let first = rig.run(
        first,
        |obs| if second_stop(obs) { vec![EXIT] } else { vec![] },
    );
    assert_eq!(first.log.final_state, Some(S::Ended));

    let mut params = LaunchParams::claude("card-1", cli, LaunchKind::Resume { prompt: None });
    params.model = Some("rig-model".into());
    params.permission_mode = Some(PermissionMode::AcceptEdits);
    params.additional_dirs = vec![extra.clone()];
    // The card's machine is in `ended`, so the launch applies T52 (not T01).
    let second = rig.launch(params).with_machine(first.machine);
    let second_token = second.token.clone().unwrap();
    assert_ne!(first_token, second_token, "a new token per launch");
    let second = rig.run(second, |obs| match obs.event {
        E::TurnStopped => vec![EXIT],
        _ => vec![],
    });
    print_rows("resume", &second.log);
    assert_eq!(second.log.final_state, Some(S::Ended));
    assert_eq!(second.log.notifications, [N::WaitingForMe]);
    // Finding F2: `resume.json` claims T02, which needs `initial_prompt`; the chain table of
    // fake-cli.md 7.1 resumes with no prompt, so the machine applies T03 and T45 instead.
    assert_claimed_rows_except("resume", &second.log, &["T02"]);
    assert!(observed_rows(&second.log).contains(&"T52"));

    // The fake recorded both launches. The resume's argv is the contract's (adapter.md 5.3).
    let state = rig.fake_state(cli);
    let launches = state["launches"].as_array().unwrap();
    assert_eq!(launches.len(), 2);
    let argv: Vec<&str> = launches[1]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let pos = |flag: &str| {
        argv.iter()
            .position(|a| *a == flag)
            .unwrap_or_else(|| panic!("{flag}"))
    };
    assert_eq!(argv[pos("--resume") + 1], cli.to_string());
    assert!(!argv.contains(&"--session-id"));
    assert_eq!(argv[pos("--model") + 1], "rig-model");
    assert_eq!(argv[pos("--permission-mode") + 1], "acceptEdits");
    assert_eq!(argv[pos("--add-dir") + 1], extra.to_str().unwrap());
    assert!(pos("--settings") < pos("--resume"));
    assert!(pos("--add-dir") < pos("-n"));
    assert_eq!(
        argv.last(),
        Some(&"Switchyard: Rig card"),
        "no prompt on this resume"
    );
    assert_eq!(launches[1]["cardId"], "card-1");
    // Two tokens, one per launch.
    assert_eq!(state["tokens"].as_array().unwrap().len(), 2);
}

#[test]
fn generic_shell_runs_on_terminal_activity_and_a_failed_exit() {
    let rig = Rig::new("generic");
    let mut params =
        LaunchParams::claude("card-g", Uuid::new_v4(), LaunchKind::Fresh { prompt: None });
    params.cli_session_id = None;
    params.generic_command = Some(vec![
        rig.fake.to_str().unwrap().to_owned(),
        "--generic".into(),
        "--scenario".into(),
        "generic-shell".into(),
    ]);
    let run = rig.launch(params);
    assert!(run.token.is_none(), "no token for an adapter without hooks");
    assert!(run.spec.files_written.is_empty());
    let done = rig.run(run, |_| vec![]);
    print_rows("generic-shell", &done.log);
    assert_eq!(done.log.exit.unwrap().code, Some(3));
    assert_eq!(done.log.final_state, Some(S::Failed));
    assert_eq!(
        done.log.states,
        [
            S::Starting,
            S::Running,
            S::WaitingForMe,
            S::Running,
            // The last pause (2.6 s) is longer than the quiet window (2 s).
            S::WaitingForMe,
            S::Failed
        ]
    );
    assert_eq!(done.log.notifications, [N::Failed]);
    assert_eq!(done.log.hooks + done.log.status_lines, 0);
    assert_claimed_rows("generic-shell", &done.log);
}

#[test]
fn the_users_status_line_is_chained_and_its_output_reaches_the_terminal() {
    let rig = Rig::new("chain");
    let dot_claude = rig.home.join(".claude");
    std::fs::create_dir_all(&dot_claude).unwrap();
    std::fs::write(
        dot_claude.join("settings.json"),
        r#"{"statusLine":{"type":"command","command":"cat >/dev/null; printf 'USER-STATUS-LINE-MARK'"}}"#,
    )
    .unwrap();
    let run = rig.launch(LaunchParams::claude(
        "card-1",
        Uuid::new_v4(),
        fresh("happy-path"),
    ));
    assert!(
        run.spec
            .files_written
            .iter()
            .any(|f| f.file_name().is_some_and(|n| n == "statusline-chain.json"))
    );
    let done = rig.run(
        run,
        |obs| if second_stop(obs) { vec![EXIT] } else { vec![] },
    );
    assert_eq!(done.log.final_state, Some(S::Ended));
    assert_eq!(
        done.log.status_lines, 1,
        "the relay still posted the status line"
    );
    let terminal = String::from_utf8_lossy(&done.log.terminal);
    assert!(
        terminal.contains("USER-STATUS-LINE-MARK"),
        "the chained output reached the terminal"
    );
}

#[test]
fn the_child_environment_has_no_secrets_and_the_launch_is_tagged_with_the_card() {
    let rig = Rig::new("env");
    let run = rig.launch(LaunchParams::claude(
        "card-tag",
        Uuid::new_v4(),
        LaunchKind::Fresh { prompt: None },
    ));
    let names: Vec<String> = run
        .spec
        .env
        .iter()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().any(|n| n == "SWITCHYARD_CARD_ID"));
    assert!(names.iter().any(|n| n == "TERM"));
    for bad in [
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_CHILD_SESSION",
        "SWITCHYARD_E2E_BIN_DIR",
    ] {
        assert!(!names.iter().any(|n| n == bad), "{bad} must not pass");
    }
    // The token is in the 0600 file, not in argv or env.
    let token = run.token.clone().unwrap();
    let in_args = run
        .spec
        .args
        .iter()
        .any(|a| a.to_string_lossy().contains(&token));
    let in_env = run
        .spec
        .env
        .iter()
        .any(|(_, v)| v.to_string_lossy().contains(&token));
    assert!(!in_args && !in_env);
    let done = rig.run(run, |obs| match obs.event {
        E::SessionStarted { .. } => vec![EXIT],
        _ => vec![],
    });
    assert_eq!(done.log.final_state, Some(S::Ended));
    let state_card = rig_state_card(&rig);
    assert_eq!(state_card.as_deref(), Some("card-tag"));
}

/// The `cardId` the fake saw in `SWITCHYARD_CARD_ID`, from whichever state file exists.
fn rig_state_card(rig: &Rig) -> Option<String> {
    let dir = rig.tmp.join("switchyard-fake-cli");
    for entry in std::fs::read_dir(dir).ok()? {
        let path = entry.ok()?.path();
        if path.to_string_lossy().ends_with(".state.json") {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            return v["launches"][0]["cardId"].as_str().map(str::to_owned);
        }
    }
    None
}
