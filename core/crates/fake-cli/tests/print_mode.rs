//! The fake CLI's print mode, the one-shot title run (`docs/contracts/fake-cli.md` section 1,
//! `adapter.md` section 5.10).

mod common;

use common::*;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Output, Stdio};
use std::time::Instant;

const ARGV: &[&str] = &[
    "-p",
    "--model",
    "haiku",
    "--output-format",
    "text",
    "--tools",
    "",
    "--strict-mcp-config",
    "--disable-slash-commands",
    "--no-session-persistence",
    "--system-prompt",
    "You write titles.",
];

/// Rewrite the sidecar with a `titleRun` (and optional extra top-level fields).
fn set_sidecar(env: &TestEnv, title_run: Option<Value>, extra: Option<(&str, Value)>) {
    let mut cfg = json!({ "scenarioDir": env.scenarios });
    if let Some(t) = title_run {
        cfg["titleRun"] = t;
    }
    if let Some((k, v)) = extra {
        cfg[k] = v;
    }
    let mut sidecar = env.fake.clone().into_os_string();
    sidecar.push(".config.json");
    std::fs::write(sidecar, cfg.to_string()).unwrap();
}

fn run_print(env: &TestEnv, args: &[&str], input: &[u8], extra_env: &[(&str, &str)]) -> Output {
    let mut cmd = env.command();
    cmd.args(args)
        .envs(extra_env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn_safe().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let w = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    w.join().unwrap();
    out
}

fn print_files(env: &TestEnv) -> Vec<Value> {
    let dir = env.tmp.join("switchyard-fake-cli");
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("print-"))
        .map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap())
        .collect()
}

#[test]
fn default_title_is_first_six_words_of_first_non_blank_line() {
    let env = TestEnv::new();
    let o = run_print(
        &env,
        ARGV,
        b"\n  \n  one two  three four five six seven eight\nsecond line\n",
        &[],
    );
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "Fake: one two three four five six\n"
    );
    let o = run_print(&env, ARGV, b"short note", &[]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "Fake: short note\n");
}

#[test]
fn state_file_records_the_run_but_never_the_text() {
    let env = TestEnv::new();
    let secret = "do not leak this sentence";
    let o = run_print(
        &env,
        ARGV,
        secret.as_bytes(),
        &[("CLAUDE_CONFIG_DIR", "/profiles/work")],
    );
    assert_eq!(o.status.code(), Some(0));
    let files = print_files(&env);
    assert_eq!(files.len(), 1);
    let f = &files[0];
    assert_eq!(f["argv"], json!(ARGV));
    assert_eq!(f["cwd"], json!(env.work.to_string_lossy()));
    assert_eq!(f["claudeConfigDir"], json!("/profiles/work"));
    assert_eq!(f["stdinBytes"], json!(secret.len()));
    assert_eq!(f["cardId"], json!("card-test"));
    // Exactly these keys, and the text nowhere in the file or in the argv record.
    assert_eq!(f.as_object().unwrap().len(), 5);
    assert!(!f.to_string().contains("leak"));
    // A second run writes a second file.
    run_print(&env, ARGV, b"x", &[]);
    assert_eq!(print_files(&env).len(), 2);
    // No transcript, no session state: only print files.
    let names: Vec<String> = std::fs::read_dir(env.tmp.join("switchyard-fake-cli"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| n.starts_with("print-")), "{names:?}");
    env.assert_home_untouched();
}

#[test]
fn absent_config_dir_and_card_id_are_null() {
    let env = TestEnv::new();
    let mut cmd = env.command();
    cmd.env_remove("SWITCHYARD_CARD_ID")
        .args(ARGV)
        .stdin(Stdio::null());
    assert!(cmd.output_safe().unwrap().status.success());
    let f = &print_files(&env)[0];
    assert!(f["claudeConfigDir"].is_null());
    assert!(f["cardId"].is_null());
    assert_eq!(f["stdinBytes"], json!(0));
}

#[test]
fn sidecar_title_run_sets_stdout_and_exit_code() {
    let env = TestEnv::new();
    set_sidecar(
        &env,
        Some(json!({ "stdout": "\"A Quoted Title.\"\nignored", "exitCode": 7 })),
        None,
    );
    let o = run_print(&env, ARGV, b"hello", &[]);
    assert_eq!(o.status.code(), Some(7));
    // Printed verbatim, no newline added.
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "\"A Quoted Title.\"\nignored"
    );
    // The state file is written whatever the exit code.
    assert_eq!(print_files(&env).len(), 1);
}

#[test]
fn sidecar_title_run_all_fields_optional() {
    let env = TestEnv::new();
    set_sidecar(&env, Some(json!({})), None);
    let o = run_print(&env, ARGV, b"hello there", &[]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "Fake: hello there\n");
    set_sidecar(&env, Some(json!({ "stdout": "" })), None);
    let o = run_print(&env, ARGV, b"hello", &[]);
    assert!(o.stdout.is_empty());
}

#[test]
fn delay_is_slept_before_printing() {
    let env = TestEnv::new();
    set_sidecar(&env, Some(json!({ "delayMs": 400 })), None);
    let t = Instant::now();
    let o = run_print(&env, ARGV, b"hello", &[]);
    assert!(t.elapsed().as_millis() >= 400);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "Fake: hello\n");
}

#[test]
fn unknown_sidecar_fields_are_still_rejected() {
    let env = TestEnv::new();
    set_sidecar(&env, Some(json!({ "stdout": "x", "bogus": 1 })), None);
    assert_eq!(run_print(&env, ARGV, b"x", &[]).status.code(), Some(2));
    set_sidecar(&env, None, Some(("bogus", json!(1))));
    assert_eq!(run_print(&env, ARGV, b"x", &[]).status.code(), Some(2));
    assert!(print_files(&env).is_empty());
}

#[test]
fn unknown_flags_and_positionals_exit_2() {
    let env = TestEnv::new();
    for args in [
        vec!["-p", "--bogus"],
        vec!["-p", "--session-id", "abc"],
        vec!["-p", "--permission-mode", "plan"],
        vec!["-p", "a prompt"],
        vec!["-p", "--model"],
        vec!["-p", "--bare"],
    ] {
        let o = run_print(&env, &args, b"x", &[]);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty());
    }
    assert!(print_files(&env).is_empty());
}

#[test]
fn print_mode_runs_no_scenario_and_sends_no_hook() {
    // `--version` alone is not print mode; `-p` never loads a scenario, so a missing
    // scenario directory is fine.
    let env = TestEnv::new();
    set_sidecar(&env, None, Some(("scenarioDir", json!("/nonexistent"))));
    let o = run_print(&env, ARGV, b"hello", &[]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "Fake: hello\n");
}
