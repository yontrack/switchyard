//! Targeted behaviour tests for the fake CLI, against `docs/contracts/fake-cli.md` and
//! `docs/contracts/adapter.md`. Platform gaps: signal behaviour and the PTY tests run on
//! Unix only; on Windows the fake has no signal handling (see runtime.rs).

mod common;

use common::*;
use serde_json::{Value, json};
#[cfg(unix)]
use std::io::Read;
use std::io::Write;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use switchyard_fake_cli::scenario::Scenario;

fn mini(env: &TestEnv, name: &str, steps: Value) {
    env.write_scenario(
        name,
        &json!({ "name": name, "description": "test", "rows": [], "steps": steps, "expect": [] }),
    );
}

fn custom_env() -> TestEnv {
    TestEnv::with(EnvOpts {
        custom_scenarios: true,
        ..Default::default()
    })
}

fn run_custom(env: &TestEnv, name: &str) -> Outcome {
    run(env, None, &LaunchOpts::fresh(name))
}

// ---- argv, version, scenario selection --------------------------------------------------

#[test]
fn version_comes_from_the_sidecar_config_or_defaults() {
    let env = TestEnv::new();
    let o = env.command().arg("--version").output_safe().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        "2.1.326 (Claude Code)"
    );
    let env = TestEnv::with(EnvOpts {
        version: Some("2.1.400"),
        ..Default::default()
    });
    let o = env.command().arg("--version").output_safe().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        "2.1.400 (Claude Code)"
    );
}

#[test]
fn works_without_a_sidecar_using_the_compiled_in_scenario_dir() {
    // The binary in target/ has no sidecar: scenario dir defaults to the repository's.
    let env = TestEnv::new();
    let o = std::process::Command::new(FAKE)
        .args(["--generic", "--scenario", "generic-relaunch"])
        .env_clear()
        .env("TMPDIR", &env.tmp)
        .env("TMP", &env.tmp)
        .env("TEMP", &env.tmp)
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).contains("hello"));
}

#[test]
fn rejects_unknown_flags_and_bad_modes_with_exit_2() {
    let env = TestEnv::new();
    for args in [
        vec!["--bogus"],
        vec!["--permission-mode", "yolo", "hello"],
        vec!["--resume", "a", "--session-id", "b"],
        vec!["--print", "hello"],
    ] {
        let o = env
            .command()
            .args(&args)
            .stdin(Stdio::null())
            .output_safe()
            .unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty());
    }
}

#[test]
fn unknown_scenario_exits_1_with_the_contract_message() {
    let env = TestEnv::new();
    let o = env
        .command()
        .args(["--session-id", "abc", "@scenario no-such"])
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        "fake-cli: unknown scenario no-such"
    );
    // A name that tries to leave the scenario directory is "unknown", not a file read.
    let o = env
        .command()
        .args(["--session-id", "abc", "@scenario ../x"])
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn a_prompt_that_is_not_a_scenario_selector_is_refused() {
    let env = TestEnv::new();
    let o = env
        .command()
        .args(["--session-id", "abc", "fix the bug"])
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn a_fresh_launch_without_a_prompt_runs_no_prompt() {
    let env = TestEnv::new();
    let mut o = LaunchOpts::fresh("ignored");
    o.prompt = None;
    let sc = load("no-prompt");
    let r = run(&env, Some(&sc), &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(r.hook_names(), ["SessionStart", "SessionEnd"]);
    assert_eq!(r.hooks[0]["body"]["source"], "startup");
}

#[test]
fn resume_picks_the_remembered_scenario_and_a_prompt_overrides_it() {
    let env = custom_env();
    mini(
        &env,
        "first",
        json!([{ "do": "output", "text": "first\r\n" }]),
    );
    env.write_scenario(
        "first",
        &json!({
        "name": "first", "description": "t", "rows": [], "resume": "second",
        "steps": [{ "do": "output", "text": "first-ran\r\n" }], "expect": [] }),
    );
    mini(
        &env,
        "second",
        json!([{ "do": "output", "text": "second-ran\r\n" }]),
    );
    mini(
        &env,
        "third",
        json!([{ "do": "output", "text": "third-ran\r\n" }]),
    );
    let o = LaunchOpts::fresh("first");
    assert!(run(&env, None, &o).output.contains("first-ran"));
    assert!(
        run(&env, None, &LaunchOpts::resume(&o.session_id, None))
            .output
            .contains("second-ran")
    );
    assert!(
        run(
            &env,
            None,
            &LaunchOpts::resume(&o.session_id, Some("third"))
        )
        .output
        .contains("third-ran")
    );
    // The state file keeps the argv of every launch for harness assertions.
    let st = env.state_file(&o.session_id);
    assert_eq!(st["launches"].as_array().unwrap().len(), 3);
    assert_eq!(st["resume"], "second");
}

#[test]
fn resuming_an_unknown_session_without_a_scenario_says_no_conversation() {
    let env = TestEnv::new();
    let o = env
        .command()
        .args(["--resume", "00000000-0000-4000-8000-000000000001"])
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stdout).contains("No conversation found"));
}

#[test]
fn argv_permission_mode_model_and_add_dirs_reach_the_payloads_and_the_state_file() {
    let env = custom_env();
    mini(
        &env,
        "payloads",
        json!([
            { "do": "hook", "event": "SessionStart" },
            { "do": "hook", "event": "UserPromptSubmit" },
            { "do": "statusLine" }
        ]),
    );
    let mut o = LaunchOpts::fresh("payloads");
    o.permission_mode = Some("plan".into());
    o.model = Some("some-model".into());
    o.add_dirs = vec!["/dir/one".into(), "/dir/two".into()];
    let r = run_custom_opts(&env, &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(r.hooks[1]["body"]["permission_mode"], "plan");
    assert!(r.hooks[0]["body"].get("permission_mode").is_none());
    assert_eq!(
        r.status_lines[0]["body"]["workspace"]["added_dirs"],
        json!(["/dir/one", "/dir/two"])
    );
    assert_eq!(
        r.status_lines[0]["body"]["session_name"],
        "Switchyard: test card"
    );
    let st = env.state_file(&o.session_id);
    let argv: Vec<String> = st["launches"][0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(argv, r.args);
    assert_eq!(st["launches"][0]["cardId"], "card-test");
    env.assert_home_untouched();
}

/// Issue #20: the state file records `CLAUDE_CONFIG_DIR` per launch, `null` when unset, and the
/// fake never touches that directory.
#[test]
fn state_file_records_claude_config_dir() {
    let env = custom_env();
    mini(
        &env,
        "cfg",
        json!([{ "do": "hook", "event": "SessionStart" }]),
    );
    let cfg = env.root.join("profile-config");
    let cfg_s = cfg.to_string_lossy().into_owned();

    let mut with = LaunchOpts::fresh("cfg");
    with.claude_config_dir = Some(cfg_s.clone());
    let r = run(&env, None, &with);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let st = env.state_file(&with.session_id);
    assert_eq!(st["launches"][0]["claudeConfigDir"], json!(cfg_s));
    assert!(!cfg.exists(), "the fake created CLAUDE_CONFIG_DIR");

    let without = LaunchOpts::fresh("cfg");
    let r = run(&env, None, &without);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let st = env.state_file(&without.session_id);
    assert!(st["launches"][0]["claudeConfigDir"].is_null());
    assert!(st["launches"][0].get("claudeConfigDir").is_some());
    env.assert_home_untouched();
}

/// Issue #10: `--append-system-prompt-file` is read at start and its text recorded per launch;
/// `null` without the flag; an unreadable file is exit 1 with the contract's message.
#[test]
fn state_file_records_the_appended_system_prompt() {
    let env = custom_env();
    mini(
        &env,
        "sys",
        json!([{ "do": "hook", "event": "SessionStart" }]),
    );
    let file = env.root.join("instructions.md");
    let text = "## Global instructions\n\nBe kind.\n";
    std::fs::write(&file, text).unwrap();

    let mut with = LaunchOpts::fresh("sys");
    with.append_system_prompt_file = Some(file.to_string_lossy().into_owned());
    let r = run(&env, None, &with);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let st = env.state_file(&with.session_id);
    assert_eq!(st["launches"][0]["appendSystemPrompt"], json!(text));

    // A resume reads the file again; a changed file shows in the second launch's entry.
    std::fs::write(&file, "Changed.\n").unwrap();
    let mut again = LaunchOpts::fresh("sys");
    again.session_id = with.session_id.clone();
    again.resume = true;
    again.append_system_prompt_file = with.append_system_prompt_file.clone();
    let r = run(&env, None, &again);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let st = env.state_file(&with.session_id);
    assert_eq!(st["launches"][1]["appendSystemPrompt"], json!("Changed.\n"));

    let without = LaunchOpts::fresh("sys");
    let r = run(&env, None, &without);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let st = env.state_file(&without.session_id);
    assert!(st["launches"][0]["appendSystemPrompt"].is_null());
    assert!(st["launches"][0].get("appendSystemPrompt").is_some());

    let mut missing = LaunchOpts::fresh("sys");
    let gone = env.root.join("nope.md");
    missing.append_system_prompt_file = Some(gone.to_string_lossy().into_owned());
    let r = run(&env, None, &missing);
    assert_eq!(r.code, Some(1));
    assert!(
        r.stderr
            .contains(&format!("Error: cannot read {}", gone.display())),
        "{}",
        r.stderr
    );
    env.assert_home_untouched();
}

fn run_custom_opts(env: &TestEnv, o: &LaunchOpts) -> Outcome {
    run(env, None, o)
}

// ---- hooks ------------------------------------------------------------------------------

#[test]
fn hook_body_is_common_fields_then_fixture_then_fields() {
    let env = custom_env();
    mini(
        &env,
        "body",
        json!([
            { "do": "hook", "event": "PreToolUse", "fixture": "spike/2.1.326/hooks/main/03-PreToolUse-Bash.json",
              "fields": { "tool_name": "Edit" } }
        ]),
    );
    let r = run_custom(&env, "body");
    let b = &r.hooks[0]["body"];
    assert_eq!(b["tool_name"], "Edit", "fields win over the fixture");
    assert!(
        b["tool_input"]["command"]
            .as_str()
            .unwrap()
            .contains("does_not_exist.txt"),
        "fixture content kept"
    );
    assert!(b["tool_use_id"].as_str().unwrap().starts_with("toolu_"));
    assert_ne!(
        b["session_id"], "0e056b83-fa49-4cc0-a128-8a752b184b79",
        "session_id is rewritten"
    );
    assert!(
        !b["cwd"].as_str().unwrap().contains("/Users/USER"),
        "cwd is rewritten"
    );
    assert_eq!(b["hook_event_name"], "PreToolUse");
    assert_eq!(b["permission_mode"], "auto");
}

#[test]
fn hook_event_not_registered_in_the_settings_is_not_sent() {
    let env = TestEnv::new();
    let r = run(
        &env,
        Some(&load("happy-path")),
        &LaunchOpts::fresh("happy-path"),
    );
    for unregistered in ["InstructionsLoaded", "MessageDisplay", "SubagentStop"] {
        assert!(
            !r.hook_names().iter().any(|n| n == unregistered),
            "{unregistered} reached the relay"
        );
    }
    assert_eq!(r.hooks[0]["body"]["hook_event_name"], "SessionStart");
}

#[test]
fn recorded_model_ids_never_reach_the_payloads() {
    let env = TestEnv::new();
    let r = run(
        &env,
        Some(&load("happy-path")),
        &LaunchOpts::fresh("happy-path"),
    );
    let start = &r.hooks[0]["body"];
    assert_eq!(start["source"], "startup");
    assert_eq!(start["model"], "fake-model");
    assert_eq!(
        r.status_lines[0]["body"]["model"],
        json!({ "id": "fake-model", "display_name": "Fake" })
    );
}

#[test]
fn scenario_model_and_permission_mode_apply() {
    let env = custom_env();
    env.write_scenario("m", &json!({
        "name": "m", "description": "t", "rows": [], "permissionMode": "acceptEdits",
        "model": { "id": "test-model-x", "displayName": "Test X" },
        "steps": [{ "do": "hook", "event": "SessionStart" }, { "do": "hook", "event": "Stop" }, { "do": "statusLine" }],
        "expect": [] }));
    let r = run_custom(&env, "m");
    assert_eq!(r.hooks[0]["body"]["model"], "test-model-x");
    assert_eq!(r.hooks[1]["body"]["permission_mode"], "acceptEdits");
    assert_eq!(r.status_lines[0]["body"]["model"]["display_name"], "Test X");
}

#[test]
fn a_hook_that_outlives_its_timeout_is_killed_and_the_run_goes_on() {
    let env = custom_env();
    mini(
        &env,
        "slow",
        json!([
            { "do": "hook", "event": "SessionStart" },
            { "do": "output", "text": "after\r\n" }
        ]),
    );
    let mut o = LaunchOpts::fresh("slow");
    o.hook_timeout = Some(2.0);
    o.extra_hook_args = vec!["--sleep-ms".into(), "20000".into()];
    let t = Instant::now();
    let r = run_custom_opts(&env, &o);
    assert!(
        t.elapsed() < Duration::from_secs(12),
        "the 20 s stub was not cut at the 2 s timeout"
    );
    assert!(
        t.elapsed() >= Duration::from_millis(1900),
        "the timeout was not waited for"
    );
    assert_eq!(r.code, Some(0));
    assert!(r.hooks.len() <= 1); // the stub may have been killed before it logged, under load
    assert!(r.output.contains("after"));
}

#[test]
fn a_hook_step_waits_for_the_relay_to_exit() {
    let env = custom_env();
    mini(
        &env,
        "sync",
        json!([
            { "do": "hook", "event": "SessionStart" },
            { "do": "output", "text": "next\r\n" }
        ]),
    );
    let mut o = LaunchOpts::fresh("sync");
    o.extra_hook_args = vec!["--sleep-ms".into(), "400".into()];
    let t = Instant::now();
    let r = run_custom_opts(&env, &o);
    assert!(t.elapsed() >= Duration::from_millis(400));
    assert_eq!(r.code, Some(0));
}

#[test]
fn after_ms_is_measured_from_the_end_of_the_previous_step() {
    let env = custom_env();
    mini(
        &env,
        "timing",
        json!([
            { "do": "output", "text": "a\r\n", "afterMs": 300 },
            { "do": "output", "text": "b\r\n", "afterMs": 300 }
        ]),
    );
    let t = Instant::now();
    run_custom(&env, "timing");
    assert!(t.elapsed() >= Duration::from_millis(600));
}

// ---- versions: `--version` is the sidecar's, the payload's is the scenario's -------------------

#[test]
fn scenario_version_only_sets_the_status_line_payload_and_the_sidecar_only_sets_version_output() {
    let env = TestEnv::with(EnvOpts {
        custom_scenarios: true,
        version: Some("2.1.400"),
    });
    mini(&env, "plain", json!([{ "do": "statusLine" }]));
    env.write_scenario(
        "versioned",
        &json!({ "name": "versioned", "description": "t", "rows": [], "version": "3.0.0",
                 "steps": [{ "do": "statusLine" }], "expect": [] }),
    );
    let plain = run_custom(&env, "plain");
    assert_eq!(
        plain.status_lines[0]["body"]["version"], "2.1.326",
        "the sidecar version must not leak into payloads"
    );
    let versioned = run_custom(&env, "versioned");
    assert_eq!(versioned.status_lines[0]["body"]["version"], "3.0.0");
    let o = env.command().arg("--version").output_safe().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        "2.1.400 (Claude Code)",
        "`--version` is the sidecar's and nothing else"
    );
}

#[test]
fn every_status_line_payload_carries_the_transcript_path_with_and_without_a_fixture() {
    let env = custom_env();
    mini(
        &env,
        "sl",
        json!([
            { "do": "statusLine" },
            { "do": "statusLine", "fixture": "spike/2.1.326/statusline/main.json" }
        ]),
    );
    let o = LaunchOpts::fresh("sl");
    let r = run(&env, None, &o);
    assert_eq!(r.status_lines.len(), 2, "{}", r.stderr);
    let want = env
        .tmp
        .join("switchyard-fake-cli")
        .join(format!("{}.jsonl", o.session_id));
    for s in &r.status_lines {
        assert_eq!(
            s["body"]["transcript_path"],
            want.to_string_lossy().as_ref()
        );
        assert_eq!(s["body"]["session_id"], o.session_id.as_str());
    }
}

// ---- tokens and the previousLaunch hook step ----------------------------------------------------

fn relay_args_start_with_the_subcommand(args: &[String], env: &TestEnv) {
    let i = args.iter().position(|a| a == "--settings").unwrap();
    let text = std::fs::read_to_string(&args[i + 1]).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let hook = &v["hooks"]["Stop"][0]["hooks"][0];
    assert_eq!(hook["command"], STUB);
    assert_eq!(hook["args"][0], "hook", "args never start with `relay`");
    assert_eq!(hook["args"][1], "--url");
    assert_eq!(hook["args"][3], "--token-file");
    assert!(
        v["statusLine"]["command"]
            .as_str()
            .unwrap()
            .contains("statusline --url")
    );
    let _ = env;
}

#[test]
fn the_launch_token_is_read_from_the_settings_args_and_appended_to_the_state_file() {
    let env = custom_env();
    mini(&env, "t1", json!([{ "do": "output", "text": "one\r\n" }]));
    env.write_scenario(
        "t1",
        &json!({ "name": "t1", "description": "t", "rows": [], "resume": "t2",
                 "steps": [{ "do": "output", "text": "one\r\n" }], "expect": [] }),
    );
    mini(&env, "t2", json!([{ "do": "output", "text": "two\r\n" }]));
    let o = LaunchOpts::fresh("t1");
    let r1 = run(&env, None, &o);
    relay_args_start_with_the_subcommand(&r1.args, &env);
    let r2 = run(&env, None, &LaunchOpts::resume(&o.session_id, None));
    let st = env.state_file(&o.session_id);
    let tokens: Vec<&str> = st["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert_eq!(tokens, [launch_token(&r1.args), launch_token(&r2.args)]);
    assert_ne!(tokens[0], tokens[1], "a new token per launch");
    // A Generic launch has no settings file and so no token.
    // (A Generic launch has no `--session-id`: its state file has a random name.)
    mini(&env, "gen", json!([{ "do": "output", "text": "g\r\n" }]));
    run(&env, None, &LaunchOpts::generic("gen"));
    let dir = env.tmp.join("switchyard-fake-cli");
    let generic: Vec<Value> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().into_owned();
            n.ends_with(".state.json") && !n.starts_with(&o.session_id)
        })
        .map(|p| serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap())
        .collect();
    assert_eq!(generic.len(), 1);
    assert_eq!(generic[0]["tokens"], json!([]));
}

#[test]
fn an_unreadable_token_file_is_a_bad_launch_not_a_silent_skip() {
    let env = custom_env();
    mini(&env, "t", json!([{ "do": "output", "text": "x" }]));
    let o = LaunchOpts::fresh("t");
    let args = build_args(&env, &o);
    let i = args.iter().position(|a| a == "--settings").unwrap();
    let dir = std::path::Path::new(&args[i + 1]).parent().unwrap();
    std::fs::remove_file(dir.join("token")).unwrap();
    let out = env
        .command()
        .args(&args)
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--token-file"));
}

fn write_first_and_stale(env: &TestEnv, expect_status: Option<u16>) {
    env.write_scenario(
        "first",
        &json!({ "name": "first", "description": "t", "rows": [], "resume": "stale",
                 "steps": [{ "do": "output", "text": "first\r\n" }], "expect": [] }),
    );
    let mut step = json!({ "do": "hook", "event": "Stop", "token": "previousLaunch",
                           "fields": { "stop_hook_active": false } });
    if let Some(n) = expect_status {
        step["expectStatus"] = json!(n);
    }
    mini(
        env,
        "stale",
        json!([step, { "do": "output", "text": "after-stale\r\n" }]),
    );
}

#[test]
fn previous_launch_posts_directly_with_the_second_to_last_token_and_expects_401_by_default() {
    let env = custom_env();
    write_first_and_stale(&env, None);
    let server = Arc::new(TokenServer::start());
    let o = LaunchOpts::fresh("first");
    let r1 = run(&env, None, &o);
    let mut resume = LaunchOpts::resume(&o.session_id, None);
    resume.server = Some(server.clone());
    let r2 = run(&env, None, &resume);
    assert_eq!(r2.code, Some(0), "{}", r2.stderr);
    assert!(r2.output.contains("after-stale"));
    assert!(
        r2.hooks.is_empty(),
        "no relay runs for a previousLaunch step"
    );
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(
        seen[0].token,
        launch_token(&r1.args),
        "the previous launch's token"
    );
    assert_ne!(seen[0].token, launch_token(&r2.args));
    assert_eq!(seen[0].path, "/v1/hook/card-test");
    assert_eq!(seen[0].body["hook_event_name"], "Stop");
    assert_eq!(seen[0].body["session_id"], o.session_id.as_str());
}

#[test]
fn previous_launch_exits_3_with_the_contract_message_on_a_status_mismatch() {
    let env = custom_env();
    write_first_and_stale(&env, Some(200));
    let server = Arc::new(TokenServer::start());
    let o = LaunchOpts::fresh("first");
    run(&env, None, &o);
    let mut resume = LaunchOpts::resume(&o.session_id, None);
    resume.server = Some(server);
    let r = run(&env, None, &resume);
    assert_eq!(r.code, Some(3));
    assert!(
        r.stderr.contains("fake-cli: expected HTTP 200, got 401"),
        "{}",
        r.stderr
    );
    assert!(
        !r.output.contains("after-stale"),
        "the scenario stops at the mismatch"
    );
}

#[test]
fn previous_launch_exits_3_when_there_is_no_previous_launch() {
    let env = custom_env();
    mini(
        &env,
        "lonely",
        json!([{ "do": "hook", "event": "Stop", "token": "previousLaunch" }]),
    );
    let mut o = LaunchOpts::fresh("lonely");
    o.server = Some(Arc::new(TokenServer::start()));
    let r = run(&env, None, &o);
    assert_eq!(r.code, Some(3));
    assert!(
        r.stderr.contains("fake-cli: expected HTTP 401, got none"),
        "{}",
        r.stderr
    );
}

#[test]
fn token_current_is_the_default_and_goes_through_the_relay() {
    let env = custom_env();
    mini(
        &env,
        "cur",
        json!([{ "do": "hook", "event": "SessionStart", "token": "current" },
               { "do": "hook", "event": "Stop" }]),
    );
    let r = run_custom(&env, "cur");
    assert_eq!(r.hook_names(), ["SessionStart", "Stop"]);
}

#[cfg(unix)]
#[test]
fn a_launch_killed_by_signal_still_leaves_its_state_file_for_the_resume() {
    let env = custom_env();
    env.write_scenario(
        "doomed",
        &json!({ "name": "doomed", "description": "t", "rows": [], "resume": "after",
                 "steps": [{ "do": "hook", "event": "SessionStart" }, { "do": "killSelf", "signal": "SIGKILL" }],
                 "expect": [] }),
    );
    mini(
        &env,
        "after",
        json!([{ "do": "output", "text": "resumed\r\n" }]),
    );
    let o = LaunchOpts::fresh("doomed");
    let r = run(&env, None, &o);
    assert_eq!(r.signal, Some(9));
    let st = env.state_file(&o.session_id);
    assert_eq!(st["resume"], "after");
    assert_eq!(st["tokens"].as_array().unwrap().len(), 1);
    let r2 = run(&env, None, &LaunchOpts::resume(&o.session_id, None));
    assert!(r2.output.contains("resumed"), "{}", r2.stderr);
}

// ---- transcript, cost, status line ------------------------------------------------------

#[test]
fn cost_scenario_writes_deduplicable_records_and_two_identical_cost_states() {
    let env = TestEnv::new();
    let sc = load("cost");
    let o = LaunchOpts::fresh("cost");
    let r = run(&env, Some(&sc), &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let costs: Vec<f64> = r
        .status_lines
        .iter()
        .map(|s| s["body"]["cost"]["total_cost_usd"].as_f64().unwrap())
        .collect();
    assert_eq!(costs, [0.01, 0.02]);
    let t = env.transcript(&o.session_id);
    let assistants: Vec<&Value> = t.iter().filter(|r| r["type"] == "assistant").collect();
    assert_eq!(assistants.len(), 3);
    assert_eq!(
        assistants[0]["message"]["id"], assistants[1]["message"]["id"],
        "records share a message.id"
    );
    assert_ne!(
        assistants[1]["message"]["id"],
        assistants[2]["message"]["id"]
    );
    assert_eq!(
        assistants[1]["message"]["usage"]["output_tokens"], 40,
        "later record of the same id differs"
    );
    assert_eq!(
        assistants[0]["message"]["model"], "fake-model",
        "recorded model id replaced"
    );
    assert_eq!(assistants[0]["sessionId"], o.session_id.as_str());
    let cs: Vec<&Value> = t.iter().filter(|r| r["type"] == "cost-state").collect();
    assert_eq!(cs.len(), 2);
    for c in &cs {
        assert_eq!(c["totalCostUSD"], 0.025);
        let u = &c["modelUsage"]["fake-model"];
        assert_eq!(u["inputTokens"], 11);
        assert_eq!(u["outputTokens"], 22);
        assert_eq!(u["cacheReadInputTokens"], 33);
        assert_eq!(u["cacheCreationInputTokens"], 44);
        assert_eq!(c["hasUnknownModelCost"], false);
    }
    // Identical except totalDuration, like the recorded pair.
    let (mut a, mut b) = ((*cs[0]).clone(), (*cs[1]).clone());
    assert_ne!(a["totalDuration"], b["totalDuration"]);
    a["totalDuration"] = json!(0);
    b["totalDuration"] = json!(0);
    assert_eq!(a, b);
}

#[test]
fn denial_and_interrupt_records_come_from_the_recorded_fixture() {
    let env = TestEnv::new();
    let o = LaunchOpts::fresh("permission-deny");
    let r = run(&env, Some(&load("permission-deny")), &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let t: Vec<Value> = env
        .transcript(&o.session_id)
        .into_iter()
        .filter(|r| r["type"] != "cost-state")
        .collect();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0]["toolDenialBeforeRun"], true);
    assert_eq!(t[0]["toolDenialKind"], "user-rejected");
    assert!(
        t[1]["message"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("[Request interrupted by user")
    );
    assert!(t[1].get("interruptedMessageId").is_none());
    for rec in &t {
        assert_eq!(rec["sessionId"], o.session_id.as_str());
    }
    // And the interrupt pair carries interruptedMessageId.
    let o = LaunchOpts::fresh("interrupt-tool");
    run(&env, Some(&load("interrupt-tool")), &o);
    let t: Vec<Value> = env
        .transcript(&o.session_id)
        .into_iter()
        .filter(|r| r["type"] != "cost-state")
        .collect();
    assert!(t[1].get("interruptedMessageId").is_some());
}

#[test]
fn transcript_file_exists_empty_from_start_up_and_follows_a_session_id_change() {
    let env = custom_env();
    let path = |id: &str| {
        env.tmp
            .join("switchyard-fake-cli")
            .join(format!("{id}.jsonl"))
    };
    // A scenario with no transcript step still leaves an empty transcript file.
    mini(&env, "quiet", json!([{"do": "exit", "code": 0}]));
    let opts = LaunchOpts::fresh("quiet");
    let r = run(&env, None, &opts);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(std::fs::metadata(path(&opts.session_id)).unwrap().len(), 0);
    // A resume keeps the existing content.
    mini(
        &env,
        "writer",
        json!([{"do": "transcript", "record": {"type": "summary"}}, {"do": "exit", "code": 0}]),
    );
    let opts = LaunchOpts::fresh("writer");
    run(&env, None, &opts);
    let before = std::fs::read(path(&opts.session_id)).unwrap();
    assert!(!before.is_empty());
    run(
        &env,
        None,
        &LaunchOpts::resume(&opts.session_id, Some("quiet")),
    );
    assert_eq!(std::fs::read(path(&opts.session_id)).unwrap(), before);
    // A SessionStart that changes the session id creates the new file at once.
    let new_id = "00000000-0000-4000-8000-0000000000c2";
    mini(
        &env,
        "cleared",
        json!([{"do": "hook", "event": "SessionStart", "fields": {"source": "clear", "session_id": new_id}}, {"do": "exit", "code": 0}]),
    );
    let r = run_custom(&env, "cleared");
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(std::fs::metadata(path(new_id)).unwrap().len(), 0);
}

#[test]
fn status_line_cost_is_cumulative_across_resume() {
    let env = TestEnv::new();
    let first = LaunchOpts::fresh("happy-path");
    run(&env, Some(&load("happy-path")), &first);
    let r = run(
        &env,
        Some(&load("resume")),
        &LaunchOpts::resume(&first.session_id, None),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(
        r.status_lines[0]["body"]["cost"]["total_cost_usd"], 0.0047,
        "carried over from the first launch"
    );
    assert_eq!(r.hooks[0]["body"]["source"], "resume");
    assert!(
        r.hooks[0]["body"].get("model").is_none(),
        "no model on a resumed SessionStart"
    );
    assert_eq!(
        r.status_lines[0]["body"]["model"]["id"], "fake-model",
        "the status line is the model source on resume"
    );
}

#[test]
fn status_line_output_is_written_to_the_terminal_stream() {
    let env = custom_env();
    mini(&env, "sl", json!([{ "do": "statusLine" }]));
    let r = run_custom(&env, "sl");
    assert!(r.output.contains("FAKESTATUS"));
    assert_eq!(r.status_lines.len(), 1);
}

// ---- terminal steps ---------------------------------------------------------------------

#[test]
fn output_text_base64_and_spinner() {
    let env = custom_env();
    mini(
        &env,
        "term",
        json!([
            { "do": "output", "base64": "G1tj" },
            { "do": "output", "text": "T\u{e9}xt\r\n" },
            { "do": "spinner", "durationMs": 500, "rateHz": 20 }
        ]),
    );
    let r = run_custom(&env, "term");
    assert!(r.output.starts_with("\u{1b}[c"));
    assert!(r.output.contains("T\u{e9}xt"));
    let frames = r.output.matches("Working").count();
    assert!(
        (5..=12).contains(&frames),
        "{frames} spinner frames at 20 Hz for 0.5 s"
    );
}

#[test]
fn wait_input_matches_raw_bytes_and_keeps_early_input_buffered() {
    let env = custom_env();
    mini(
        &env,
        "wait",
        json!([
            { "do": "waitInput", "match": "ab", "timeoutMs": 5000 },
            { "do": "output", "text": "got-ab\r\n" },
            { "do": "waitInput", "match": "\u{1b}", "timeoutMs": 5000 },
            { "do": "output", "text": "got-esc\r\n" }
        ]),
    );
    let mut child = env
        .command()
        .args(["--session-id", "s1", "@scenario wait"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn_safe()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // Everything up front, in pieces: the second wait must find its byte in the buffer.
    stdin.write_all(b"xxa").unwrap();
    stdin.flush().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    stdin.write_all(b"b\x1b").unwrap();
    stdin.flush().unwrap();
    let out = child.wait_with_output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(s.contains("got-ab") && s.contains("got-esc"), "{s}");
}

#[test]
fn wait_input_timeout_fails_by_default_and_continues_on_request() {
    let env = custom_env();
    mini(
        &env,
        "to-fail",
        json!([{ "do": "waitInput", "match": "1", "timeoutMs": 200 }, { "do": "output", "text": "not-reached" }]),
    );
    mini(
        &env,
        "to-go",
        json!([{ "do": "waitInput", "match": "1", "timeoutMs": 200, "onTimeout": "continue" }, { "do": "output", "text": "reached" }]),
    );
    for (name, code, text) in [("to-fail", 97, false), ("to-go", 0, true)] {
        let mut c = env
            .command()
            .args(["--session-id", "s2", &format!("@scenario {name}")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn_safe()
            .unwrap();
        let stdin = c.stdin.take().unwrap(); // held open: no EOF
        let out = c.wait_with_output().unwrap();
        drop(stdin);
        assert_eq!(out.status.code(), Some(code), "{name}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).contains("reached"),
            text,
            "{name}"
        );
    }
}

#[test]
fn closed_stdin_ends_a_pending_wait_input_instead_of_hanging() {
    let env = custom_env();
    mini(&env, "eof", json!([{ "do": "waitInput", "match": "1" }]));
    let out = env
        .command()
        .args(["--session-id", "s3", "@scenario eof"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(out.status.code(), Some(98));
}

// ---- process end (Unix signals) ---------------------------------------------------------

#[cfg(unix)]
fn spawn_and_signal(
    env: &TestEnv,
    name: &str,
    sig: i32,
    events_first: usize,
) -> (Option<i32>, Option<i32>, Vec<Value>, String) {
    let o = LaunchOpts::fresh(name);
    let args = build_args(env, &o);
    let mut child = env
        .command()
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn_safe()
        .unwrap();
    // Readiness is observable, never timed: collect stdout from the start and wait until the
    // scenario has printed its marker (it is the first step) and logged `events_first` hooks.
    // Both happen after the fake installed its handlers and put the terminal in raw mode.
    let mut stdout = child.stdout.take().unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = seen.clone();
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 1024];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 {
                break;
            }
            sink.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });
    let t = Instant::now();
    while all_events(env, &o.session_id).len() < events_first
        || (events_first == 0
            && !String::from_utf8_lossy(&seen.lock().unwrap()).contains("trust dialog"))
    {
        assert!(t.elapsed() < BOUND, "the fake never became ready");
        std::thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: kill(2) on our own child.
    unsafe { libc::kill(child.id() as i32, sig) };
    let stdin = child.stdin.take();
    reader.join().unwrap();
    let out = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
    let st = child.wait().unwrap();
    drop(stdin);
    let (code, signal) = exit_parts(st);
    (code, signal, all_events(env, &o.session_id), out)
}

#[cfg(unix)]
#[test]
fn default_sigterm_sends_session_end_other_then_exits_143() {
    let env = custom_env();
    mini(
        &env,
        "h",
        json!([{ "do": "hook", "event": "SessionStart" }, { "do": "hang" }]),
    );
    let (code, signal, events, _) = spawn_and_signal(&env, "h", libc::SIGTERM, 1);
    assert_eq!((code, signal), (Some(143), None));
    assert_eq!(events.len(), 2);
    assert_eq!(events[1]["body"]["hook_event_name"], "SessionEnd");
    assert_eq!(events[1]["body"]["reason"], "other");
}

#[cfg(unix)]
#[test]
fn default_sighup_exits_129_with_session_end_other() {
    let env = custom_env();
    mini(
        &env,
        "h",
        json!([{ "do": "hook", "event": "SessionStart" }, { "do": "hang" }]),
    );
    let (code, _, events, _) = spawn_and_signal(&env, "h", libc::SIGHUP, 1);
    assert_eq!(code, Some(129));
    assert_eq!(events[1]["body"]["reason"], "other");
}

#[cfg(unix)]
#[test]
fn a_signal_before_session_start_exits_without_session_end() {
    let env = custom_env();
    mini(
        &env,
        "h",
        json!([{ "do": "output", "text": "trust dialog\r\n" }, { "do": "hang" }]),
    );
    let (code, _, events, out) = spawn_and_signal(&env, "h", libc::SIGTERM, 0);
    assert_eq!(code, Some(143));
    assert!(events.is_empty());
    assert!(out.contains("trust dialog"));
}

#[cfg(unix)]
#[test]
fn scenario_signal_override_replaces_the_default_handler() {
    let env = custom_env();
    env.write_scenario("o", &json!({
        "name": "o", "description": "t", "rows": [],
        "signals": { "SIGTERM": [{ "do": "output", "text": "custom-term\r\n" }, { "do": "exit", "code": 7 }] },
        "steps": [{ "do": "hook", "event": "SessionStart" }, { "do": "hang" }], "expect": [] }));
    let (code, _, events, out) = spawn_and_signal(&env, "o", libc::SIGTERM, 1);
    assert_eq!(code, Some(7));
    assert_eq!(events.len(), 1, "no default SessionEnd when overridden");
    assert!(out.contains("custom-term"));
}

#[cfg(unix)]
#[test]
fn kill_self_terminates_by_the_requested_signal() {
    let env = custom_env();
    for (name, sig) in [("SIGKILL", 9), ("SIGTERM", 15), ("SIGHUP", 1)] {
        mini(
            &env,
            "k",
            json!([{ "do": "output", "text": "x" }, { "do": "killSelf", "signal": name }]),
        );
        let r = run_custom(&env, "k");
        assert_eq!((r.code, r.signal), (None, Some(sig)), "{name}");
        assert!(r.hooks.is_empty(), "killSelf is abrupt: no SessionEnd");
    }
}

// ---- scenario format ---------------------------------------------------------------------

fn parse(v: Value) -> Result<Scenario, String> {
    Scenario::parse(&v.to_string(), "t")
}

fn base() -> Value {
    json!({ "name": "t", "description": "d", "rows": ["T01"], "steps": [{ "do": "exit", "code": 0 }], "expect": [{ "state": "ended" }] })
}

fn with(mut v: Value, key: &str, val: Value) -> Value {
    v[key] = val;
    v
}

#[test]
fn format_accepts_a_minimal_valid_scenario() {
    assert!(parse(base()).is_ok());
}

#[test]
fn format_rejects_unknown_fields_everywhere() {
    assert!(
        parse(with(base(), "extra", json!(1)))
            .unwrap_err()
            .contains("unknown field")
    );
    let e = parse(with(
        base(),
        "steps",
        json!([{ "do": "exit", "code": 0, "bogus": 1 }]),
    ))
    .unwrap_err();
    assert!(e.contains("unknown field `bogus`"), "{e}");
    let e = parse(with(
        base(),
        "steps",
        json!([{ "do": "output", "text": "x", "base65": "x" }]),
    ))
    .unwrap_err();
    assert!(e.contains("base65"), "{e}");
    // A field valid for another step kind is still unknown here.
    let e = parse(with(base(), "steps", json!([{ "do": "hang", "code": 1 }]))).unwrap_err();
    assert!(e.contains("unknown field `code`"), "{e}");
    assert!(
        parse(with(
            base(),
            "expect",
            json!([{ "state": "ended", "bogus": 1 }])
        ))
        .is_err()
    );
    assert!(parse(with(base(), "signals", json!({ "SIGUSR1": [] }))).is_err());
    assert!(
        parse(with(
            base(),
            "model",
            json!({ "id": "x", "displayName": "X", "extra": 1 })
        ))
        .is_err()
    );
}

#[test]
fn format_rejects_unknown_step_kinds_and_wrong_types() {
    assert!(
        parse(with(base(), "steps", json!([{ "do": "dance" }])))
            .unwrap_err()
            .contains("unknown step kind")
    );
    assert!(parse(with(base(), "steps", json!([{ "event": "Stop" }]))).is_err());
    assert!(
        parse(with(
            base(),
            "steps",
            json!([{ "do": "exit", "code": "zero" }])
        ))
        .is_err()
    );
    assert!(
        parse(with(
            base(),
            "steps",
            json!([{ "do": "killSelf", "signal": "SIGUSR1" }])
        ))
        .is_err()
    );
    assert!(parse(with(base(), "steps", json!([{ "do": "spinner" }]))).is_err());
    assert!(parse(with(base(), "steps", json!([{ "do": "afterMs" }]))).is_err());
}

#[test]
fn format_validation_rules() {
    let cases: Vec<(Value, &str)> = vec![
        (
            with(base(), "name", json!("other")),
            "must equal the file name",
        ),
        (
            with(base(), "description", json!(" ")),
            "description is empty",
        ),
        (
            with(base(), "rows", json!(["metadata"])),
            "not a state-machine row",
        ),
        (
            with(base(), "permissionMode", json!("yolo")),
            "permissionMode",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "exit", "code": 0 }, { "do": "hang" }]),
            ),
            "never run",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "id": "a", "do": "hang" }, { "id": "a", "do": "hang" }]),
            ),
            "duplicated",
        ),
        (
            with(base(), "steps", json!([{ "do": "output" }])),
            "exactly one of",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "output", "text": "a", "base64": "YQ==" }]),
            ),
            "exactly one of",
        ),
        (
            with(base(), "steps", json!([{ "do": "output", "base64": "!!" }])),
            "valid base64",
        ),
        (
            with(base(), "steps", json!([{ "do": "transcript" }])),
            "needs `record` or `fixture`",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "transcript", "record": {}, "index": 1 }]),
            ),
            "`index` needs `fixture`",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "hook", "event": "Stop", "fixture": "../x.json" }]),
            ),
            "without `..`",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "hook", "event": "Stop", "fixture": "/etc/passwd" }]),
            ),
            "relative path",
        ),
        (
            with(base(), "steps", json!([{ "do": "waitInput", "match": "" }])),
            "`match` is empty",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "spinner", "durationMs": 10, "rateHz": 0 }]),
            ),
            "rateHz",
        ),
        (
            with(base(), "steps", json!([{ "do": "cost", "usd": -1 }])),
            "usd",
        ),
        (
            with(base(), "expect", json!([{ "afterStep": "nope" }])),
            "not a step id",
        ),
        (
            with(base(), "expect", json!([{ "state": "sleeping" }])),
            "state `sleeping`",
        ),
        (
            with(base(), "expect", json!([{ "stuckReason": "bored" }])),
            "stuckReason",
        ),
        (
            with(base(), "expect", json!([{ "notification": "ping" }])),
            "notification",
        ),
        (
            with(base(), "expect", json!([{ "notices": ["x"] }])),
            "notices",
        ),
        (
            with(base(), "expect", json!([{ "appAction": "dance" }])),
            "appAction",
        ),
        (
            with(base(), "expect", json!([{ "advanceTimer": "midnight" }])),
            "advanceTimer",
        ),
        (
            with(base(), "expect", json!([{ "resumable": "yes" }])),
            "invalid type",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "hook", "event": "Stop", "expectStatus": 401 }]),
            ),
            "only valid with token `previousLaunch`",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "hook", "event": "Stop", "token": "current", "expectStatus": 401 }]),
            ),
            "only valid with token `previousLaunch`",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "hook", "event": "Stop", "token": "previousLaunch", "expectStatus": 99 }]),
            ),
            "not an HTTP status",
        ),
        (
            with(
                base(),
                "steps",
                json!([{ "do": "statusLine", "token": "previousLaunch" }]),
            ),
            "unknown field `token`",
        ),
        (
            with(
                base(),
                "signals",
                json!({ "SIGTERM": [{ "do": "output", "text": "x" }] }),
            ),
            "must end with exit",
        ),
    ];
    for (v, needle) in cases {
        let e = parse(v.clone()).unwrap_err();
        assert!(e.contains(needle), "{v}: expected {needle:?} in {e:?}");
    }
}

#[test]
fn format_accepts_the_revised_expectation_fields_and_hook_token_fields() {
    let sc = parse(with(
        with(
            base(),
            "steps",
            json!([
                { "do": "hook", "event": "Stop", "token": "previousLaunch", "expectStatus": 401 },
                { "do": "hook", "event": "Stop", "token": "current" },
                { "do": "exit", "code": 0 }
            ]),
        ),
        "expect",
        json!([
            { "state": "ended", "resumable": true, "restartable": false, "appAction": "restart" },
            { "appAction": "crash" },
            { "appAction": "relaunch" }
        ]),
    ))
    .unwrap();
    assert_eq!(sc.expect[0].resumable, Some(true));
    assert_eq!(sc.expect[0].restartable, Some(false));
    assert_eq!(sc.expect[1].resumable, None);
}

#[test]
fn format_accepts_null_notification_as_an_assertion_that_none_fires() {
    let sc = parse(with(
        base(),
        "expect",
        json!([{ "notification": null }, { "state": "ended" }]),
    ))
    .unwrap();
    assert_eq!(sc.expect[0].notification, Some(None));
    assert_eq!(sc.expect[1].notification, None);
}

// ---- real PTY (Unix) ---------------------------------------------------------------------

#[cfg(unix)]
mod pty {
    use super::*;
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::sync::{Arc, Mutex};

    struct PtyRun {
        output: Arc<Mutex<Vec<u8>>>,
        code: u32,
    }

    /// Follows the six PTY rules of the spike report: env_clear, cwd checked, writer kept for
    /// the whole run, slave dropped after spawn, exit read from the child.
    fn run_in_pty(
        env: &TestEnv,
        args: &[String],
        mut driver: impl FnMut(&mut dyn Write, &Arc<Mutex<Vec<u8>>>),
    ) -> PtyRun {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        let mut cmd = CommandBuilder::new(&env.fake);
        cmd.env_clear();
        assert!(env.work.is_dir());
        cmd.cwd(&env.work);
        for (k, v) in [("TMPDIR", &env.tmp), ("HOME", &env.home)] {
            cmd.env(k, v);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("SWITCHYARD_CARD_ID", "card-test");
        cmd.env("PATH", std::env::var("PATH").unwrap_or_default());
        cmd.args(args);
        let mut child = retry_busy(|| {
            pair.slave.spawn_command(cmd.clone()).map_err(|e| {
                match e.downcast::<std::io::Error>() {
                    Ok(io) => io,
                    Err(e) => std::io::Error::other(e.to_string()),
                }
            })
        })
        .unwrap();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        let output = Arc::new(Mutex::new(Vec::new()));
        let sink = output.clone();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done_w = done.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock().unwrap().extend_from_slice(&buf[..n]);
            }
            done_w.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        driver(&mut writer, &output);
        let t = Instant::now();
        let code = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break st.exit_code();
            }
            if t.elapsed() > BOUND {
                let _ = child.kill();
                panic!("fake did not exit in the PTY");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        // Let the reader drain what the child wrote before it exited: wait for EOF, bounded
        // (ConPTY only signals EOF once the master is dropped).
        let t = Instant::now();
        while !done.load(std::sync::atomic::Ordering::SeqCst)
            && t.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(writer); // only after the child exited (rule 3)
        PtyRun { output, code }
    }

    fn wait_for(output: &Arc<Mutex<Vec<u8>>>, needle: &str) {
        let t = Instant::now();
        while !String::from_utf8_lossy(&output.lock().unwrap()).contains(needle) {
            assert!(t.elapsed() < BOUND, "never saw {needle:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn terminal_is_put_in_raw_mode_so_keystrokes_arrive_unechoed_and_unprocessed() {
        let env = custom_env();
        mini(
            &env,
            "raw",
            json!([
                { "do": "output", "text": "READY\r\n" },
                { "do": "waitInput", "match": "q\u{3}\r", "timeoutMs": 10000 },
                { "do": "output", "text": "GOT\r\n" }
            ]),
        );
        let r = run_in_pty(
            &env,
            &["--session-id".into(), "pty1".into(), "@scenario raw".into()],
            |w, out| {
                wait_for(out, "READY");
                // Ctrl-C and CR must be delivered as bytes, not turned into a signal or a newline.
                w.write_all(b"q\x03\r").unwrap();
                w.flush().unwrap();
            },
        );
        assert_eq!(r.code, 0);
        let s = String::from_utf8_lossy(&r.output.lock().unwrap()).into_owned();
        let after = s.split("READY").nth(1).unwrap();
        assert!(after.contains("GOT"), "{s:?}");
        assert!(!after.contains('q'), "typed input was echoed: {s:?}");
    }

    #[test]
    fn permission_approve_runs_in_a_real_pty_driven_by_keystrokes() {
        let env = TestEnv::new();
        let sc = load("permission-approve");
        let o = LaunchOpts::fresh("permission-approve");
        let args = build_args(&env, &o);
        let plan = plan(&sc, true);
        let sid = o.session_id.clone();
        let r = run_in_pty(&env, &args, |w, _| {
            for d in &plan {
                let Drive::Type { bytes, events } = d else {
                    continue;
                };
                let t = Instant::now();
                while all_events(&env, &sid).len() < *events {
                    assert!(t.elapsed() < BOUND);
                    std::thread::sleep(Duration::from_millis(5));
                }
                w.write_all(bytes).unwrap();
                w.flush().unwrap();
            }
        });
        assert_eq!(r.code, 0);
        let s = String::from_utf8_lossy(&r.output.lock().unwrap()).into_owned();
        assert!(s.contains("FAKESTATUS"), "status line text on the terminal");
        assert!(s.contains("Working"), "spinner on the terminal");
        let names: Vec<String> = all_events(&env, &sid)
            .iter()
            .filter(|e| e["kind"] == "hook")
            .map(|e| e["body"]["hook_event_name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names.first().map(String::as_str), Some("SessionStart"));
        assert_eq!(names.last().map(String::as_str), Some("SessionEnd"));
        env.assert_home_untouched();
    }
}

// ---- sidecar promptScenarios (fake-cli.md section 2, rule 1b) ----------------------------

fn add_prompt_scenarios(env: &TestEnv, map: Value) {
    let mut sidecar = env.fake.clone().into_os_string();
    sidecar.push(".config.json");
    let path = std::path::PathBuf::from(sidecar);
    let mut cfg: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    cfg["promptScenarios"] = map;
    std::fs::write(&path, cfg.to_string()).unwrap();
}

#[test]
fn a_prompt_listed_in_prompt_scenarios_selects_that_scenario() {
    let env = custom_env();
    mini(
        &env,
        "mapped",
        json!([{ "do": "output", "text": "mapped-ran\r\n" }]),
    );
    mini(
        &env,
        "tagged",
        json!([{ "do": "output", "text": "tagged-ran\r\n" }]),
    );
    add_prompt_scenarios(&env, json!({ "Add a wishlist page": "mapped" }));
    let mut o = LaunchOpts::fresh("ignored");
    o.prompt = Some("Add a wishlist page".into());
    let r = run(&env, None, &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert!(r.output.contains("mapped-ran"));
    // `@scenario` still wins when the prompt is not a key, and unknown prompts still exit 1.
    let o = LaunchOpts::fresh("tagged");
    assert!(run(&env, None, &o).output.contains("tagged-ran"));
    let out = env
        .command()
        .args(["--session-id", "abc", "Some other prompt"])
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn a_prompt_scenarios_key_naming_an_unknown_scenario_exits_1() {
    let env = custom_env();
    add_prompt_scenarios(&env, json!({ "Do it": "missing" }));
    let out = env
        .command()
        .args(["--session-id", "abc", "Do it"])
        .stdin(Stdio::null())
        .output_safe()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "fake-cli: unknown scenario missing"
    );
}

// ---- Remote Control (issue #12) -----------------------------------------------------------

fn bridge_values(r: &Outcome) -> Vec<Option<String>> {
    r.events
        .iter()
        .map(|e| e["bridgeSessionId"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn remote_control_flag_is_recorded_in_the_launch_argv() {
    let env = custom_env();
    mini(
        &env,
        "rc",
        json!([{ "do": "hook", "event": "SessionStart" }]),
    );
    let mut o = LaunchOpts::fresh("rc");
    o.remote_control = Some("Card title \u{b7} 1a2b3c4d".into());
    let r = run(&env, None, &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let launches = env.state_file(&o.session_id)["launches"].clone();
    let argv = launches[0]["argv"].as_array().unwrap();
    assert!(argv.contains(&json!("--remote-control=Card title \u{b7} 1a2b3c4d")));
}

#[test]
fn bare_remote_control_is_rejected_with_exit_2() {
    let env = TestEnv::new();
    for args in [
        vec!["--remote-control", "--session-id", "abc"],
        vec!["--remote-control", "a name", "hello"],
        vec!["--remote-control=", "hello"],
    ] {
        let out = env
            .command()
            .args(&args)
            .stdin(Stdio::null())
            .output_safe()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn bridge_variable_follows_the_connected_flag_and_never_leaks_in() {
    let env = custom_env();
    mini(
        &env,
        "rc-steps",
        json!([
            { "do": "hook", "event": "SessionStart" },
            { "do": "statusLine" },
            { "do": "remoteControl", "connected": false },
            { "do": "hook", "event": "Stop" },
            { "do": "statusLine" },
            { "do": "remoteControl", "connected": true },
            { "do": "hook", "event": "UserPromptSubmit" },
            { "do": "statusLine" }
        ]),
    );
    // Launched with the flag: connected from the first step, then off, then on again.
    let mut o = LaunchOpts::fresh("rc-steps");
    o.remote_control = Some("n".into());
    let r = run(&env, None, &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let id = format!("fake-bridge-{}", o.session_id);
    assert_eq!(
        bridge_values(&r),
        [
            Some(id.clone()),
            Some(id.clone()),
            None,
            None,
            Some(id.clone()),
            Some(id)
        ]
    );
    // Launched without the flag: off, even when the fake's own environment carries the variable.
    let mut o = LaunchOpts::fresh("rc-steps");
    o.extra_env = vec![("CLAUDE_CODE_BRIDGE_SESSION_ID".into(), "leaked".into())];
    let r = run(&env, None, &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let id = format!("fake-bridge-{}", o.session_id);
    assert_eq!(
        bridge_values(&r),
        [None, None, None, None, Some(id.clone()), Some(id)]
    );
}

#[test]
fn unavailable_remote_control_never_connects_until_a_step_says_so() {
    let env = custom_env();
    env.write_scenario(
        "rc-unavailable",
        &json!({
            "name": "rc-unavailable", "description": "test", "rows": [],
            "remoteControl": "unavailable",
            "steps": [
                { "do": "hook", "event": "SessionStart" },
                { "do": "statusLine" },
                { "do": "remoteControl", "connected": true },
                { "do": "statusLine" }
            ],
            "expect": []
        }),
    );
    let mut o = LaunchOpts::fresh("rc-unavailable");
    o.remote_control = Some("n".into());
    let r = run(&env, None, &o);
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(
        bridge_values(&r),
        [None, None, Some(format!("fake-bridge-{}", o.session_id))]
    );
}

#[test]
fn the_new_expectation_fields_and_step_parse_and_bad_values_are_refused() {
    let ok = r#"{
        "name": "x", "description": "d", "rows": [], "remoteControl": "unavailable",
        "steps": [{ "id": "a", "do": "remoteControl", "connected": true }],
        "expect": [
          { "afterStep": "a", "advanceMs": 30000, "appAction": "remoteControlOn",
            "remoteControl": { "requested": true, "active": false, "pending": null } },
          { "appAction": "remoteControlOff", "remoteControl": { "pending": "connect" } }
        ]
    }"#;
    let sc = Scenario::parse(ok, "x").unwrap();
    assert_eq!(sc.expect[0].advance_ms, Some(30000));
    for bad in [
        ok.replace("\"unavailable\"", "\"offline\""),
        ok.replace("\"connect\"", "\"close\""),
        ok.replace("\"connected\": true", "\"connected\": 1"),
        ok.replace("\"active\": false", "\"live\": false"),
    ] {
        assert!(Scenario::parse(&bad, "x").is_err(), "{bad}");
    }
}
