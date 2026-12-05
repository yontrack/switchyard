//! Launch construction: the per-launch settings file (golden), the argument vector for fresh
//! and resumed launches, the environment, status line chaining, probe and cleanup.
//!
//! Uses `common::TestPlatform` instead of the platform crate, and temporary directories for
//! every path. Never runs a program.

mod common;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{TestPlatform, scratch};
use serde_json::{Value, json};
use switchyard_agent::claude::{self, REGISTERED_EVENTS};
use switchyard_agent::{
    AdapterError, AgentAdapter, ClaudeCodeAdapter, GenericAdapter, LaunchKind, LaunchRequest,
    ProbeContext, PtySize, RelayRegistration, SettingsLookup,
};
use switchyard_model::PermissionMode;
use uuid::Uuid;

const TOKEN: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const SESSION: &str = "11111111-2222-4333-8444-555555555555";
const RELAY: &str = "/opt/switchyard/switchyard-relay";

struct Env {
    root: PathBuf,
    runtime: PathBuf,
    home: PathBuf,
    cwd: PathBuf,
}

fn env() -> Env {
    let root = scratch("launch");
    let runtime = root.join("run");
    let home = root.join("home");
    let cwd = root.join("work");
    for d in [&runtime, &home, &cwd] {
        std::fs::create_dir_all(d).unwrap();
    }
    Env {
        root,
        runtime,
        home,
        cwd,
    }
}

fn request(e: &Env, kind: LaunchKind) -> LaunchRequest {
    LaunchRequest {
        card_id: "card-1".into(),
        card_title: "Fix the bug".into(),
        session_id: "s1".into(),
        launch_id: "l1".into(),
        cli_session_id: Some(Uuid::parse_str(SESSION).unwrap()),
        kind,
        cwd: e.cwd.clone(),
        additional_dirs: vec![],
        attachments_dir: None,
        model: None,
        permission_mode: None,
        remote_control_name: None,
        generic_command: None,
        size: PtySize {
            cols: 100,
            rows: 30,
        },
        base_env: vec![
            ("HOME".into(), e.home.clone().into_os_string()),
            ("PATH".into(), "/usr/bin".into()),
            ("TERM".into(), "dumb".into()),
        ],
        settings_lookup: SettingsLookup {
            home_dir: e.home.clone(),
            managed_settings_dir: None,
            project_root: None,
        },
        claude_config_dir: None,
        instructions: None,
    }
}

fn relay(e: &Env) -> RelayRegistration {
    RelayRegistration {
        endpoint: "127.0.0.1:50123".parse().unwrap(),
        token: TOKEN.into(),
        relay_program: RELAY.into(),
        runtime_dir: e.runtime.clone(),
    }
}

fn claude_probe(e: &Env) -> switchyard_agent::AgentProbe {
    // Any existing file stands for the CLI; nothing runs it.
    let program = e.root.join("claude");
    std::fs::write(&program, b"").unwrap();
    switchyard_agent::AgentProbe {
        program: Some(program),
        version: Some("2.1.326".into()),
        version_tested: true,
        tested_range: Some(claude::TESTED_RANGE.into()),
    }
}

fn adapter() -> ClaudeCodeAdapter {
    ClaudeCodeAdapter::with_platform(Arc::new(TestPlatform::default()))
}

/// Replace the temporary runtime directory with a stable placeholder.
fn stable(text: &str, e: &Env) -> String {
    text.replace(e.runtime.to_str().unwrap(), "<RUNTIME>")
}

fn args_of(spec: &switchyard_agent::LaunchSpec, e: &Env) -> Vec<String> {
    spec.args
        .iter()
        .map(|a| stable(&a.to_string_lossy(), e))
        .collect()
}

/// Compare with `tests/golden/<name>`. `UPDATE_GOLDEN=1` rewrites the file; review the diff.
fn check_golden(name: &str, actual: &str) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&p, format!("{}\n", actual.trim_end())).unwrap();
    }
    let want = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    assert_eq!(actual.trim_end(), want.trim_end(), "{name}");
}

// ----- settings file -----

#[test]
fn settings_file_matches_the_golden_text() {
    let e = env();
    let spec = adapter()
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    let text = std::fs::read_to_string(e.runtime.join("settings.json")).unwrap();
    check_golden("settings.json", &stable(&text, &e));
    assert!(
        spec.files_written
            .contains(&e.runtime.join("settings.json"))
    );
}

#[test]
fn settings_file_with_a_chained_status_line_matches_the_golden_text() {
    let e = env();
    std::fs::create_dir_all(e.home.join(".claude")).unwrap();
    std::fs::write(
        e.home.join(".claude/settings.json"),
        json!({"statusLine": {"type": "command", "command": "echo hi 'there'"}}).to_string(),
    )
    .unwrap();
    adapter()
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    let text = std::fs::read_to_string(e.runtime.join("settings.json")).unwrap();
    check_golden("settings-chained.json", &stable(&text, &e));
    let chain: Value = serde_json::from_str(
        &std::fs::read_to_string(e.runtime.join("statusline-chain.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(chain, json!({"command": "echo hi 'there'"}));
}

#[test]
fn settings_register_exactly_the_twelve_events_with_exec_form_and_no_other_key() {
    let e = env();
    adapter()
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(e.runtime.join("settings.json")).unwrap())
            .unwrap();
    let top: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        top,
        ["hooks", "statusLine"],
        "no other key, never disableAllHooks"
    );
    let hooks = v["hooks"].as_object().unwrap();
    let mut names: Vec<&str> = hooks.keys().map(String::as_str).collect();
    names.sort_unstable();
    let mut want: Vec<&str> = REGISTERED_EVENTS.to_vec();
    want.sort_unstable();
    assert_eq!(names, want);
    for forbidden in [
        "SubagentStart",
        "SubagentStop",
        "InstructionsLoaded",
        "MessageDisplay",
        "PreCompact",
        "PostCompact",
        "PostModelSwitch",
        "CwdChanged",
    ] {
        assert!(!hooks.contains_key(forbidden), "{forbidden}");
    }
    for (event, entry) in hooks {
        let inner = &entry[0]["hooks"][0];
        assert_eq!(entry.as_array().unwrap().len(), 1, "{event}");
        assert!(entry[0].get("matcher").is_none(), "no matcher: {event}");
        assert_eq!(inner["type"], "command");
        assert_eq!(inner["command"], RELAY);
        assert_eq!(inner["timeout"], 3);
        let args: Vec<&str> = inner["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert_eq!(args[0], "hook");
        assert_eq!(args[1], "--url");
        assert_eq!(args[2], "http://127.0.0.1:50123/v1/hook/card-1");
        assert_eq!(args[3], "--token-file");
        assert!(args[4].ends_with("/token"));
        assert_eq!(args.len(), 5);
    }
    // The token is in its own file only.
    assert!(
        !std::fs::read_to_string(e.runtime.join("settings.json"))
            .unwrap()
            .contains(TOKEN)
    );
    assert_eq!(
        std::fs::read_to_string(e.runtime.join("token")).unwrap(),
        TOKEN
    );
}

#[test]
fn the_card_id_is_percent_encoded_in_the_urls() {
    let e = env();
    let mut req = request(&e, LaunchKind::Fresh { prompt: None });
    req.card_id = "a b/c".into();
    adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    let text = std::fs::read_to_string(e.runtime.join("settings.json")).unwrap();
    assert!(text.contains("/v1/hook/a%20b%2Fc"));
    assert!(text.contains("/v1/statusline/a%20b%2Fc"));
}

#[cfg(unix)]
#[test]
fn per_launch_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    std::fs::create_dir_all(e.home.join(".claude")).unwrap();
    std::fs::write(
        e.home.join(".claude/settings.json"),
        json!({"statusLine": {"type": "command", "command": "x"}}).to_string(),
    )
    .unwrap();
    let spec = adapter()
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    assert_eq!(spec.files_written.len(), 3);
    for f in &spec.files_written {
        assert_eq!(
            std::fs::metadata(f).unwrap().permissions().mode() & 0o777,
            0o600,
            "{}",
            f.display()
        );
    }
}

// ----- argv -----

#[test]
fn fresh_launch_argv_golden() {
    let e = env();
    let mut req = request(
        &e,
        LaunchKind::Fresh {
            prompt: Some("write the tests".into()),
        },
    );
    req.model = Some("some-model".into());
    req.permission_mode = Some(PermissionMode::Plan);
    req.additional_dirs = vec!["/work/extra one".into(), "/work/two".into()];
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert_eq!(
        args_of(&spec, &e),
        [
            "--settings",
            "<RUNTIME>/settings.json",
            "--session-id",
            SESSION,
            "--model",
            "some-model",
            "--permission-mode",
            "plan",
            "--add-dir",
            "/work/extra one",
            "/work/two",
            "-n",
            "Switchyard: Fix the bug",
            "write the tests"
        ]
    );
    assert_eq!(spec.cwd, e.cwd);
    assert!(spec.program.ends_with("claude"));
}

#[test]
fn resume_argv_golden_without_model_or_permission_mode() {
    let e = env();
    let req = request(&e, LaunchKind::Resume { prompt: None });
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert_eq!(
        args_of(&spec, &e),
        [
            "--settings",
            "<RUNTIME>/settings.json",
            "--resume",
            SESSION,
            "-n",
            "Switchyard: Fix the bug"
        ]
    );
}

#[test]
fn resume_argv_golden_with_everything() {
    let e = env();
    let mut req = request(
        &e,
        LaunchKind::Resume {
            prompt: Some("-continue".into()),
        },
    );
    req.model = Some("m".into());
    req.permission_mode = Some(PermissionMode::AcceptEdits);
    req.additional_dirs = vec!["/a".into()];
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert_eq!(
        args_of(&spec, &e),
        [
            "--settings",
            "<RUNTIME>/settings.json",
            "--resume",
            SESSION,
            "--model",
            "m",
            "--permission-mode",
            "acceptEdits",
            "--add-dir",
            "/a",
            "-n",
            "Switchyard: Fix the bug",
            "--",
            "-continue"
        ]
    );
}

#[test]
fn the_environment_is_the_base_plus_ours_and_never_carries_the_token() {
    let e = env();
    let spec = adapter()
        .build_launch(
            &request(
                &e,
                LaunchKind::Fresh {
                    prompt: Some("p".into()),
                },
            ),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    let get = |k: &str| {
        spec.env
            .iter()
            .filter(|(key, _)| key == k)
            .map(|(_, v)| v.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        get("TERM"),
        ["xterm-256color"],
        "ours replaces the base value"
    );
    assert_eq!(get("COLORTERM"), ["truecolor"]);
    assert_eq!(get("SWITCHYARD_CARD_ID"), ["card-1"]);
    assert_eq!(get("PATH"), ["/usr/bin"]);
    assert_eq!(spec.env.len(), 5);
    for (k, v) in &spec.env {
        assert!(!v.to_string_lossy().contains(TOKEN), "{k:?}");
    }
    for a in &spec.args {
        assert!(!a.to_string_lossy().contains(TOKEN));
    }
}

#[test]
fn launch_errors() {
    let e = env();
    let a = adapter();
    let probe = claude_probe(&e);
    let req = request(&e, LaunchKind::Fresh { prompt: None });
    assert!(matches!(
        a.build_launch(&req, None, &probe),
        Err(AdapterError::InvalidRequest(_))
    ));
    let no_program = switchyard_agent::AgentProbe {
        program: None,
        ..probe.clone()
    };
    assert!(matches!(
        a.build_launch(&req, Some(&relay(&e)), &no_program),
        Err(AdapterError::NotFound)
    ));
    let mut no_id = req.clone();
    no_id.cli_session_id = None;
    assert!(matches!(
        a.build_launch(&no_id, Some(&relay(&e)), &probe),
        Err(AdapterError::InvalidRequest(_))
    ));
    // The core creates the runtime directory; a missing one is an I/O error.
    let mut missing = relay(&e);
    missing.runtime_dir = e.root.join("nope");
    assert!(matches!(
        a.build_launch(&req, Some(&missing), &probe),
        Err(AdapterError::Io(_))
    ));
    // The command-line limit maps to PromptTooLong.
    let limited = ClaudeCodeAdapter::with_platform(Arc::new(TestPlatform {
        command_line_limit: Some(50),
        ..TestPlatform::default()
    }));
    match limited.build_launch(&req, Some(&relay(&e)), &probe) {
        Err(AdapterError::PromptTooLong { limit, actual }) => {
            assert_eq!(limit, 50);
            assert!(actual > 50);
        }
        other => panic!("{other:?}"),
    }
}

// ----- chaining to the user's status line -----

fn write_settings(path: &Path, v: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, v.to_string()).unwrap();
}

fn sl(command: &str) -> Value {
    json!({"statusLine": {"type": "command", "command": command}})
}

fn chained_command(e: &Env, lookup: SettingsLookup) -> Option<String> {
    claude::find_user_status_line(&lookup, &e.cwd, None).and_then(|s| s.command)
}

fn lookup(e: &Env) -> SettingsLookup {
    SettingsLookup {
        home_dir: e.home.clone(),
        managed_settings_dir: Some(e.root.join("managed")),
        project_root: Some(e.root.join("repo")),
    }
}

#[test]
fn status_line_lookup_follows_the_cli_precedence_and_stops_at_the_first_definition() {
    let e = env();
    let managed = e.root.join("managed");
    let repo = e.root.join("repo");
    assert_eq!(chained_command(&e, lookup(&e)), None, "nothing defined");

    write_settings(&e.home.join(".claude/settings.json"), &sl("user"));
    assert_eq!(chained_command(&e, lookup(&e)).as_deref(), Some("user"));

    write_settings(&e.cwd.join(".claude/settings.json"), &sl("project"));
    assert_eq!(chained_command(&e, lookup(&e)).as_deref(), Some("project"));

    write_settings(&e.cwd.join(".claude/settings.local.json"), &sl("local-cwd"));
    assert_eq!(
        chained_command(&e, lookup(&e)).as_deref(),
        Some("local-cwd")
    );

    write_settings(&repo.join(".claude/settings.local.json"), &sl("local-root"));
    assert_eq!(
        chained_command(&e, lookup(&e)).as_deref(),
        Some("local-root")
    );

    write_settings(&managed.join("managed-settings.json"), &sl("managed"));
    assert_eq!(chained_command(&e, lookup(&e)).as_deref(), Some("managed"));

    // Later files of managed-settings.d win, alphabetically.
    write_settings(
        &managed.join("managed-settings.d/20-b.json"),
        &sl("managed-b"),
    );
    write_settings(
        &managed.join("managed-settings.d/10-a.json"),
        &sl("managed-a"),
    );
    assert_eq!(
        chained_command(&e, lookup(&e)).as_deref(),
        Some("managed-b")
    );
    let found = claude::find_user_status_line(&lookup(&e), &e.cwd, None).unwrap();
    assert_eq!(found.source, claude::StatusLineSource::Managed);
}

#[test]
fn without_a_managed_dir_or_project_root_only_the_other_files_are_read() {
    let e = env();
    write_settings(
        &e.root.join("managed/managed-settings.json"),
        &sl("managed"),
    );
    write_settings(
        &e.root.join("repo/.claude/settings.local.json"),
        &sl("local-root"),
    );
    write_settings(&e.home.join(".claude/settings.json"), &sl("user"));
    let l = SettingsLookup {
        home_dir: e.home.clone(),
        managed_settings_dir: None,
        project_root: None,
    };
    assert_eq!(chained_command(&e, l).as_deref(), Some("user"));
}

#[test]
fn unparsable_files_are_skipped_and_non_command_status_lines_are_not_chained() {
    let e = env();
    std::fs::create_dir_all(e.cwd.join(".claude")).unwrap();
    std::fs::write(e.cwd.join(".claude/settings.local.json"), "{ not json").unwrap();
    write_settings(&e.home.join(".claude/settings.json"), &sl("user"));
    assert_eq!(chained_command(&e, lookup(&e)).as_deref(), Some("user"));

    // A definition of another type still ends the search, and nothing is chained.
    write_settings(
        &e.cwd.join(".claude/settings.json"),
        &json!({"statusLine": {"type": "static", "text": "x"}}),
    );
    assert_eq!(chained_command(&e, lookup(&e)), None);
    // An empty command is nothing to run.
    write_settings(&e.cwd.join(".claude/settings.json"), &sl("  "));
    assert_eq!(chained_command(&e, lookup(&e)), None);
}

#[test]
fn the_lookup_only_reads_and_the_owners_home_is_never_consulted() {
    let e = env();
    let user_file = e.home.join(".claude/settings.json");
    write_settings(&user_file, &sl("user"));
    let before = std::fs::read(&user_file).unwrap();
    let modified = std::fs::metadata(&user_file).unwrap().modified().unwrap();
    let _ = adapter()
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    assert_eq!(std::fs::read(&user_file).unwrap(), before);
    assert_eq!(
        std::fs::metadata(&user_file).unwrap().modified().unwrap(),
        modified
    );
    // Nothing was created beside it, and the test home is the only one the lookup saw.
    let listing: Vec<_> = std::fs::read_dir(e.home.join(".claude")).unwrap().collect();
    assert_eq!(listing.len(), 1);
    // The lookup takes its paths from the request, so a different home gives a different answer.
    let other = scratch("other-home");
    let l = SettingsLookup {
        home_dir: other,
        managed_settings_dir: None,
        project_root: None,
    };
    assert_eq!(chained_command(&e, l), None);
}

#[test]
fn the_status_line_command_quotes_paths_and_adds_the_chain_file() {
    let e = env();
    let spaced = e.root.join("space dir");
    std::fs::create_dir_all(&spaced).unwrap();
    write_settings(&e.home.join(".claude/settings.json"), &sl("echo x"));
    let mut reg = relay(&e);
    reg.runtime_dir = spaced.clone();
    reg.relay_program = "/Applications/Switch Yard/switchyard-relay".into();
    adapter()
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&reg),
            &claude_probe(&e),
        )
        .unwrap();
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(spaced.join("settings.json")).unwrap())
            .unwrap();
    let cmd = v["statusLine"]["command"].as_str().unwrap();
    assert_eq!(
        cmd,
        format!(
            "'/Applications/Switch Yard/switchyard-relay' statusline --url http://127.0.0.1:50123/v1/statusline/card-1 --token-file '{0}/token' --chain-file '{0}/statusline-chain.json'",
            spaced.display()
        )
    );
}

// ----- open_session, cleanup -----

#[test]
fn cleanup_removes_the_files_and_the_runtime_dir_and_is_idempotent() {
    let e = env();
    std::fs::write(e.root.join("keep.txt"), b"x").unwrap();
    write_settings(&e.home.join(".claude/settings.json"), &sl("x"));
    let a = adapter();
    let spec = a
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    assert!(spec.files_written.iter().all(|f| f.exists()));
    a.cleanup(&spec).unwrap();
    assert!(!e.runtime.exists());
    a.cleanup(&spec).unwrap();
    assert!(e.root.join("keep.txt").exists(), "nothing else is touched");
    assert!(e.home.join(".claude/settings.json").exists());
}

#[test]
fn cleanup_leaves_a_runtime_dir_that_holds_other_files() {
    let e = env();
    let a = adapter();
    let spec = a
        .build_launch(
            &request(&e, LaunchKind::Fresh { prompt: None }),
            Some(&relay(&e)),
            &claude_probe(&e),
        )
        .unwrap();
    std::fs::write(e.runtime.join("other"), b"x").unwrap();
    a.cleanup(&spec).unwrap();
    assert!(e.runtime.join("other").exists());
}

// ----- probe -----

fn ctx(e: &Env) -> ProbeContext {
    ProbeContext {
        path_env: std::env::join_paths([&e.root]).unwrap(),
        base_env: Vec::new(),
        override_program: None,
        allow_path_lookup: true,
        allowed_program: None,
    }
}

fn probe_with_version(
    e: &Env,
    version_output: Option<&str>,
    tweak: impl FnOnce(&mut ProbeContext),
) -> switchyard_agent::AgentProbe {
    let mut c = ctx(e);
    tweak(&mut c);
    ClaudeCodeAdapter::with_platform(Arc::new(TestPlatform {
        version_output: version_output.map(str::to_owned),
        ..TestPlatform::default()
    }))
    .probe(&c)
}

#[test]
fn probe_finds_the_program_on_the_path_and_reports_the_version_range() {
    let e = env();
    std::fs::write(e.root.join("claude"), b"").unwrap();
    for (out, tested) in [
        ("2.1.326 (Claude Code)", true),
        ("2.1.273 (Claude Code)", true),
        ("2.1.272 (Claude Code)", false),
        ("2.1.327 (Claude Code)", false),
        ("3.0.0 (Claude Code)", false),
    ] {
        let p = probe_with_version(&e, Some(out), |_| {});
        assert_eq!(p.program, Some(e.root.join("claude")));
        assert_eq!(p.version.as_deref(), Some(out.split(' ').next().unwrap()));
        assert_eq!(p.version_tested, tested, "{out}");
        assert_eq!(p.tested_range.as_deref(), Some("2.1.273 – 2.1.326"));
    }
    // Unparsable output or a failed run: the launch still proceeds, untested.
    for out in [Some("garbage"), None] {
        let p = probe_with_version(&e, out, |_| {});
        assert!(p.program.is_some());
        assert_eq!(p.version, None);
        assert!(!p.version_tested);
    }
}

#[test]
fn probe_runs_the_version_with_the_base_environment_and_the_path() {
    let e = env();
    std::fs::write(e.root.join("claude"), b"").unwrap();
    let platform = Arc::new(TestPlatform::default());
    let mut c = ctx(&e);
    c.base_env = vec![(OsString::from("HOME"), OsString::from("/home/probe"))];
    let probe = ClaudeCodeAdapter::with_platform(platform.clone()).probe(&c);
    assert!(probe.program.is_some());
    let seen = platform.version_env.lock().unwrap().clone();
    assert!(seen.contains(&(OsString::from("HOME"), OsString::from("/home/probe"))));
    assert!(seen.contains(&(OsString::from("PATH"), c.path_env.clone())));
}

#[test]
fn probe_honours_the_override_the_policy_and_missing_programs() {
    let e = env();
    let program = e.root.join("claude");
    std::fs::write(&program, b"").unwrap();
    // Not found.
    let other = scratch("empty");
    assert_eq!(
        probe_with_version(&e, None, |c| c.path_env = other.clone().into()).program,
        None
    );
    // The override wins over the path.
    let custom = e.root.join("custom-claude");
    std::fs::write(&custom, b"").unwrap();
    assert_eq!(
        probe_with_version(&e, None, |c| c.override_program = Some(custom.clone())).program,
        Some(custom.clone())
    );
    // An override that does not exist is not found.
    assert_eq!(
        probe_with_version(&e, None, |c| c.override_program =
            Some(e.root.join("missing")))
        .program,
        None
    );
    // TestOnly: no path lookup, and only the allowed program is accepted.
    assert_eq!(
        probe_with_version(&e, None, |c| c.allow_path_lookup = false).program,
        None
    );
    assert_eq!(
        probe_with_version(&e, None, |c| {
            c.allow_path_lookup = false;
            c.override_program = Some(custom.clone());
            c.allowed_program = Some(custom.clone());
        })
        .program,
        Some(custom.clone())
    );
    assert_eq!(
        probe_with_version(&e, None, |c| {
            c.override_program = Some(custom.clone());
            c.allowed_program = Some(program.clone());
        })
        .program,
        None,
        "a program other than the allowed one is refused"
    );
    assert_eq!(
        probe_with_version(&e, None, |c| c.allowed_program = Some(custom.clone())).program,
        None,
        "the PATH hit is not the allowed program"
    );
}

#[test]
fn capabilities_and_identity() {
    let a = adapter();
    let c = a.capabilities();
    assert!(c.hooks && c.resume && c.model_selection && c.permission_modes);
    assert!(c.additional_dirs && c.initial_prompt && c.cost && c.transcript);
    assert!(c.attachments);
    assert_eq!(a.display_name(), "Claude Code");
    let g = GenericAdapter::with_platform(Arc::new(TestPlatform::default()));
    let c = g.capabilities();
    assert!(!(c.hooks || c.resume || c.model_selection || c.permission_modes));
    assert!(!(c.additional_dirs || c.initial_prompt || c.cost || c.transcript));
    assert!(!c.attachments);
}

// ----- generic adapter -----

#[test]
fn generic_launch_uses_the_command_and_no_files_or_token() {
    let e = env();
    let program = e.root.join("tool");
    std::fs::write(&program, b"").unwrap();
    let g = GenericAdapter::with_platform(Arc::new(TestPlatform::default()));
    let probe = g.probe(&ProbeContext {
        path_env: OsString::new(),
        base_env: Vec::new(),
        override_program: Some(program.clone()),
        allow_path_lookup: false,
        allowed_program: Some(program.clone()),
    });
    assert_eq!(probe.program, Some(program.clone()));
    assert!(probe.version.is_none() && probe.version_tested);

    let mut req = request(
        &e,
        LaunchKind::Fresh {
            prompt: Some("ignored".into()),
        },
    );
    req.instructions = Some("Be kind.\n".into());
    req.generic_command = Some(vec![
        program.to_string_lossy().into_owned(),
        "-l".into(),
        "--x".into(),
    ]);
    req.claude_config_dir = Some(e.root.join("profile"));
    let spec = g.build_launch(&req, None, &probe).unwrap();
    assert_eq!(spec.program, program);
    assert!(env_values(&spec, "CLAUDE_CONFIG_DIR").is_empty());
    assert_eq!(spec.args, [OsString::from("-l"), OsString::from("--x")]);
    assert!(spec.files_written.is_empty());
    assert!(
        spec.env
            .iter()
            .any(|(k, v)| k == "SWITCHYARD_CARD_ID" && v == "card-1")
    );
    g.cleanup(&spec).unwrap();

    req.generic_command = None;
    assert!(matches!(
        g.build_launch(&req, None, &probe),
        Err(AdapterError::InvalidRequest(_))
    ));
    // A bare name is looked up on the PATH only when allowed.
    let by_name = ProbeContext {
        path_env: std::env::join_paths([&e.root]).unwrap(),
        base_env: Vec::new(),
        override_program: Some("tool".into()),
        allow_path_lookup: true,
        allowed_program: None,
    };
    assert_eq!(g.probe(&by_name).program, Some(program));
    let denied = ProbeContext {
        allow_path_lookup: false,
        ..by_name
    };
    assert_eq!(g.probe(&denied).program, None);
}

fn add_dir_args(kind: LaunchKind, extra: &[&str], attach: Option<&str>) -> Vec<String> {
    let e = env();
    let mut req = request(&e, kind);
    req.additional_dirs = extra.iter().map(Into::into).collect();
    req.attachments_dir = attach.map(Into::into);
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    let args: Vec<String> = args_of(&spec, &e).into_iter().collect();
    match args.iter().position(|a| a == "--add-dir") {
        None => vec![],
        Some(i) => {
            let n = args.iter().position(|a| a == "-n").unwrap();
            assert!(n > i);
            args[i + 1..n].to_vec()
        }
    }
}

#[test]
fn attachments_dir_follows_additional_dirs_fresh_and_resume() {
    let fresh = || LaunchKind::Fresh { prompt: None };
    let resume = || LaunchKind::Resume { prompt: None };
    for kind in [fresh as fn() -> LaunchKind, resume] {
        assert!(add_dir_args(kind(), &[], None).is_empty());
        assert_eq!(add_dir_args(kind(), &[], Some("/att")), ["/att"]);
        assert_eq!(
            add_dir_args(kind(), &["/a", "/b"], Some("/att")),
            ["/a", "/b", "/att"]
        );
        assert_eq!(add_dir_args(kind(), &["/a"], None), ["/a"]);
    }
}

// ----- Claude profiles (adapter.md section 2, 5.7 step 4) -----

fn env_values(spec: &switchyard_agent::LaunchSpec, k: &str) -> Vec<String> {
    spec.env
        .iter()
        .filter(|(key, _)| key == k)
        .map(|(_, v)| v.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_profile_sets_claude_config_dir_and_none_leaves_it_out() {
    let e = env();
    let profile = e.root.join("profile");
    let mut req = request(&e, LaunchKind::Fresh { prompt: None });
    let without = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert!(env_values(&without, "CLAUDE_CONFIG_DIR").is_empty());

    req.claude_config_dir = Some(profile.clone());
    // A stale value in the base environment is replaced, never duplicated.
    req.base_env
        .push(("CLAUDE_CONFIG_DIR".into(), "/stale".into()));
    let with = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert_eq!(
        env_values(&with, "CLAUDE_CONFIG_DIR"),
        [profile.to_string_lossy().into_owned()]
    );
}

#[test]
fn the_profile_is_passed_again_on_resume() {
    let e = env();
    let mut req = request(&e, LaunchKind::Resume { prompt: None });
    req.claude_config_dir = Some(e.root.join("profile"));
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert_eq!(env_values(&spec, "CLAUDE_CONFIG_DIR").len(), 1);
}

#[test]
fn chaining_reads_the_profile_settings_and_ignores_the_home_file_when_a_profile_is_set() {
    let e = env();
    let profile = e.root.join("profile");
    write_settings(&e.home.join(".claude/settings.json"), &sl("home-cmd"));
    let l = SettingsLookup {
        home_dir: e.home.clone(),
        managed_settings_dir: None,
        project_root: None,
    };
    // A profile without a settings file: the home file is not consulted.
    assert!(claude::find_user_status_line(&l, &e.cwd, Some(&profile)).is_none());
    write_settings(&profile.join("settings.json"), &sl("profile-cmd"));
    let found = claude::find_user_status_line(&l, &e.cwd, Some(&profile)).unwrap();
    assert_eq!(found.command.as_deref(), Some("profile-cmd"));
    assert_eq!(found.source, claude::StatusLineSource::User);
    // No profile: the home file again.
    let found = claude::find_user_status_line(&l, &e.cwd, None).unwrap();
    assert_eq!(found.command.as_deref(), Some("home-cmd"));
}

#[test]
fn build_launch_chains_the_profile_status_line() {
    let e = env();
    let profile = e.root.join("profile");
    write_settings(&e.home.join(".claude/settings.json"), &sl("home-cmd"));
    write_settings(&profile.join("settings.json"), &sl("profile-cmd"));
    let mut req = request(&e, LaunchKind::Fresh { prompt: None });
    req.claude_config_dir = Some(profile);
    adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    let chain: Value = serde_json::from_str(
        &std::fs::read_to_string(e.runtime.join("statusline-chain.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(chain, json!({"command": "profile-cmd"}));
}

// ----- instructions (commands.md 4.15, adapter.md "Per-launch instructions file") -----

fn arg_after(spec: &switchyard_agent::LaunchSpec, flag: &str) -> Option<String> {
    let at = spec.args.iter().position(|a| a == flag)?;
    spec.args
        .get(at + 1)
        .map(|a| a.to_string_lossy().into_owned())
}

#[cfg(unix)]
#[test]
fn instructions_are_written_to_a_private_file_and_passed_by_path() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let mut req = request(
        &e,
        LaunchKind::Fresh {
            prompt: Some("go".into()),
        },
    );
    let text = "## Global instructions\n\nBe kind.\n";
    req.instructions = Some(text.into());
    req.permission_mode = Some(PermissionMode::Plan);
    req.additional_dirs = vec![e.root.join("extra")];
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    let file = e.runtime.join("instructions.md");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(spec.files_written.contains(&file));
    assert_eq!(
        arg_after(&spec, "--append-system-prompt-file").as_deref(),
        Some(file.to_str().unwrap())
    );
    // The text itself is never an argument, and the replacing flags are never used.
    assert!(
        spec.args
            .iter()
            .all(|a| !a.to_string_lossy().contains("Be kind"))
    );
    for flag in [
        "--system-prompt",
        "--system-prompt-file",
        "--append-system-prompt",
    ] {
        assert!(!spec.args.iter().any(|a| a == flag), "{flag}");
    }
    // After --permission-mode, before --add-dir.
    let at = |flag: &str| spec.args.iter().position(|a| a == flag).unwrap();
    assert!(at("--permission-mode") < at("--append-system-prompt-file"));
    assert!(at("--append-system-prompt-file") < at("--add-dir"));
    adapter().cleanup(&spec).unwrap();
    assert!(!file.exists());
    assert!(!e.runtime.exists());
}

#[test]
fn no_instructions_means_no_file_and_no_flag() {
    let e = env();
    let req = request(&e, LaunchKind::Fresh { prompt: None });
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert!(!e.runtime.join("instructions.md").exists());
    assert!(
        !spec
            .args
            .iter()
            .any(|a| a.to_string_lossy().contains("system-prompt"))
    );
    // `Some("")` is treated as none: the contract says never empty, and an empty file is useless.
    let mut req = request(&e, LaunchKind::Fresh { prompt: None });
    req.instructions = Some(String::new());
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert!(!spec.args.iter().any(|a| a == "--append-system-prompt-file"));
}

#[test]
fn instructions_are_passed_again_on_resume() {
    let e = env();
    let mut req = request(&e, LaunchKind::Resume { prompt: None });
    req.instructions = Some("Again.\n".into());
    let spec = adapter()
        .build_launch(&req, Some(&relay(&e)), &claude_probe(&e))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(e.runtime.join("instructions.md")).unwrap(),
        "Again.\n"
    );
    assert!(arg_after(&spec, "--append-system-prompt-file").is_some());
}
