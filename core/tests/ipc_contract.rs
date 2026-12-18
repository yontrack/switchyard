//! The Tauri wrapper through its real IPC path: command registration, the names the UI uses,
//! the contract fixtures as request and response JSON, and the error envelope on the wire.
//! The runtime is Tauri's mock runtime; see `common/mod.rs` for what that does not cover.

mod common;

use common::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use switchyard_lib::commands::COMMANDS;
use switchyard_model::*;

/// `CardsSearchRequest` becomes `cards_search`.
fn command_of(request_type: &str) -> String {
    let stem = request_type.strip_suffix("Request").unwrap();
    let mut out = String::new();
    for (i, c) in stem.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

const NO_REQUEST: [&str; 8] = [
    "app_snapshot",
    "tags_list",
    "views_list",
    "agents_list",
    "settings_get",
    "claude_profiles_list",
    "flag_messages_list",
    "shells_list",
];

/// Every `<Command>Request` fixture file, as (type name, file name).
fn request_fixtures() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = std::fs::read_dir(repo_root().join("fixtures/contract"))
        .unwrap()
        .filter_map(|e| {
            let name = e.ok()?.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".json")?;
            (stem.ends_with("Request") && !stem.contains('.'))
                .then(|| (stem.to_owned(), name.clone()))
        })
        .collect();
    found.sort();
    found
}

/// A result must deserialise as the contract type and re-serialise to the same JSON.
fn roundtrips<T: DeserializeOwned + serde::Serialize>(cmd: &str, value: &Value) {
    let typed: T = serde_json::from_value(value.clone())
        .unwrap_or_else(|e| panic!("{cmd}: the response is not the contract type: {e}"));
    assert_eq!(
        &serde_json::to_value(&typed).unwrap(),
        value,
        "{cmd}: the response does not round-trip"
    );
}

/// The result type of every command, by name.
fn check_result(cmd: &str, value: &Value) {
    match cmd {
        "app_snapshot" => roundtrips::<AppSnapshot>(cmd, value),
        "app_quit" | "card_delete" | "tag_delete" | "session_stop" | "session_write"
        | "session_resize" | "terminal_detach" | "terminal_ack" | "worktree_remove"
        | "url_open" | "card_note_delete" | "board_note_delete" | "shell_detach" | "shell_ack"
        | "shell_write" | "shell_resize" | "shell_close" => {
            assert!(value.is_null(), "{cmd}: void is null")
        }
        "dialog_pick_directory" => assert!(value.is_null() || value.is_string()),
        "dialog_pick_files" => roundtrips::<Vec<String>>(cmd, value),
        "card_attachments_add" | "card_attachment_remove" => {
            roundtrips::<Vec<CardAttachment>>(cmd, value)
        }
        "card_attachment_preview" => roundtrips::<AttachmentPreview>(cmd, value),
        "boards_list" | "board_reorder" => roundtrips::<Vec<Board>>(cmd, value),
        "board_get" => roundtrips::<BoardView>(cmd, value),
        "board_create"
        | "board_rename"
        | "board_archive"
        | "board_unarchive"
        | "board_repository_add"
        | "board_repository_update"
        | "board_repository_remove"
        | "board_repository_reorder"
        | "board_repository_set_primary"
        | "board_set_claude_profile"
        | "board_set_icon"
        | "board_set_instructions" => roundtrips::<Board>(cmd, value),
        "card_get"
        | "card_create"
        | "card_update"
        | "card_set_repositories"
        | "card_set_directories" => roundtrips::<CardDetail>(cmd, value),
        "card_move" | "card_archive" | "card_unarchive" | "card_set_tags" | "card_set_color"
        | "card_set_flag" => roundtrips::<CardSummary>(cmd, value),
        "cards_search" | "view_cards" | "cards_archive" => {
            roundtrips::<Vec<CardSummary>>(cmd, value)
        }
        "flag_messages_list" | "flag_message_remove" => roundtrips::<Vec<String>>(cmd, value),
        "card_notes_list" => roundtrips::<Vec<CardNote>>(cmd, value),
        "card_note_create" | "card_note_update" => roundtrips::<CardNote>(cmd, value),
        "board_notes_list" | "board_note_move" => roundtrips::<Vec<BoardNote>>(cmd, value),
        "board_note_create" | "board_note_update" | "card_note_move_to_board" => {
            roundtrips::<BoardNote>(cmd, value)
        }
        "board_note_start" => roundtrips::<BoardNoteStartResult>(cmd, value),
        "tags_list" => roundtrips::<Vec<Tag>>(cmd, value),
        "tag_create" | "tag_update" => roundtrips::<Tag>(cmd, value),
        "views_list" => roundtrips::<Vec<View>>(cmd, value),
        "agents_list" => roundtrips::<Vec<AgentInfo>>(cmd, value),
        "session_start" | "session_resume" => roundtrips::<SessionStartResult>(cmd, value),
        "session_metadata" => roundtrips::<Option<SessionMetadata>>(cmd, value),
        "session_history" => roundtrips::<Vec<SessionRecord>>(cmd, value),
        "terminal_attach" => roundtrips::<TerminalAttachResult>(cmd, value),
        "shells_list" => roundtrips::<Vec<ShellInfo>>(cmd, value),
        "shell_open" => roundtrips::<ShellInfo>(cmd, value),
        "shell_attach" => roundtrips::<ShellAttachResult>(cmd, value),
        "directory_inspect" => roundtrips::<DirectoryInfo>(cmd, value),
        "worktree_list" => roundtrips::<Vec<WorktreeInfo>>(cmd, value),
        "worktree_status" => roundtrips::<WorktreeStatus>(cmd, value),
        "worktree_create" => roundtrips::<CardDirectory>(cmd, value),
        "worktrees_remove" => roundtrips::<WorktreesRemoveResult>(cmd, value),
        "costs_totals" => roundtrips::<CostTotal>(cmd, value),
        "settings_get" | "settings_update" => roundtrips::<Settings>(cmd, value),
        "github_repositories_list" => roundtrips::<Vec<GitHubRepository>>(cmd, value),
        "github_labels_list" => roundtrips::<Vec<String>>(cmd, value),
        "github_milestones_list" => roundtrips::<Vec<GitHubMilestone>>(cmd, value),
        "github_issues_list" => roundtrips::<GitHubIssuePage>(cmd, value),
        "issues_import_options" => roundtrips::<IssuesImportOptions>(cmd, value),
        "issues_import" => roundtrips::<IssuesImportResult>(cmd, value),
        "claude_profiles_list" => roundtrips::<Vec<ClaudeProfile>>(cmd, value),
        "claude_profile_create" | "claude_profile_update" => {
            roundtrips::<ClaudeProfile>(cmd, value)
        }
        "claude_profile_delete" => assert!(value.is_null(), "{cmd}: void is null"),
        "instructions_preview" => roundtrips::<InstructionsPreview>(cmd, value),
        "card_issue_open" => assert!(value.is_null(), "{cmd}: void is null"),
        other => panic!("no result type for {other}"),
    }
}

/// An error on the wire is exactly the contract's envelope: `{code, message, details}`, a known
/// code, and it deserialises as `CoreError`.
fn assert_envelope(cmd: &str, err: &Value) -> CoreError {
    let object = err
        .as_object()
        .unwrap_or_else(|| panic!("{cmd}: the error is not an object: {err}"));
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["code", "details", "message"], "{cmd}: envelope keys");
    let error: CoreError = serde_json::from_value(err.clone())
        .unwrap_or_else(|e| panic!("{cmd}: not a CoreError ({e}): {err}"));
    assert!(!error.message.is_empty(), "{cmd}: empty message");
    error
}

#[test]
fn the_command_list_is_the_uis_and_the_capabilitys() {
    let ui = ui_command_names();
    let mut rust: Vec<String> = COMMANDS.iter().map(|c| (*c).to_owned()).collect();
    // The UI list is in contract order, like the wrapper's: compare as sets and as sequences.
    assert_eq!(
        ui, rust,
        "ui/src/core/names.ts differs from the wrapper's COMMANDS"
    );
    rust.sort();
    let capability = std::fs::read_to_string(repo_root().join("core/capabilities/default.json"))
        .expect("read the capability file");
    let value: Value = serde_json::from_str(&capability).unwrap();
    let mut allowed: Vec<String> = value["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_str()?.strip_prefix("allow-"))
        .map(|p| p.replace('-', "_"))
        .collect();
    allowed.sort();
    assert_eq!(
        allowed, rust,
        "the capability allows other commands than the UI's list"
    );
    let mut ui_sorted = ui;
    ui_sorted.sort();
    assert_eq!(ui_sorted, allowed);
    // The build script's list, parsed from its text.
    let build = std::fs::read_to_string(repo_root().join("core/build.rs")).unwrap();
    let list = build
        .split("const COMMANDS: &[&str] = &[")
        .nth(1)
        .unwrap()
        .split("];")
        .next()
        .unwrap();
    let mut built: Vec<String> = list
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    built.sort();
    assert_eq!(
        built, rust,
        "build.rs registers other commands than the UI's list"
    );
}

#[test]
fn every_command_is_registered_and_allowed() {
    let h = Harness::new();
    for cmd in COMMANDS {
        // An empty arguments object: a command with a request answers with an error of the
        // contract (the request is missing), never with Tauri's "command not found" or "not
        // allowed" string, which would mean it is unregistered or outside the capability.
        let result = h.raw(cmd, json!({}));
        match result {
            Ok(value) => check_result(cmd, &value),
            // The channel argument is Tauri's own: without it `terminal_attach` answers with
            // Tauri's argument error naming `onFrame`, which also proves it is reachable.
            Err(err) if *cmd == "terminal_attach" || *cmd == "shell_attach" => {
                assert!(err.as_str().is_some_and(|e| e.contains("onFrame")), "{err}");
            }
            Err(err) => {
                assert!(
                    err.is_object(),
                    "{cmd} is not reachable through IPC (got a raw error: {err})"
                );
                let e = assert_envelope(cmd, &err);
                assert_ne!(e.code, ErrorCode::Internal, "{cmd}: internal error");
            }
        }
    }
    // The negative control: a name that is not a command is a raw Tauri string error, which is
    // exactly what the loop above would have shown for an unregistered or unallowed command.
    let err = h.raw("not_a_command", json!({})).unwrap_err();
    assert!(err.is_string(), "{err}");
}

#[test]
fn a_command_outside_the_capability_is_refused() {
    let h = Harness::new();
    // The dialog plugin is registered but its commands are not in the capability file, so the
    // webview cannot open a dialog or write a notification except through the core.
    for cmd in ["plugin:dialog|open", "plugin:notification|notify"] {
        let err = h.raw(cmd, json!({})).unwrap_err();
        assert!(err.is_string(), "{cmd}: {err}");
        assert!(
            err.as_str().unwrap().contains("not allowed"),
            "{cmd} was not refused by the capability: {err}"
        );
    }
}

#[test]
fn the_request_fixtures_are_accepted_or_rejected_with_a_contract_error() {
    let mut h = Harness::new();
    let fixtures = request_fixtures();
    let mut covered: Vec<String> = Vec::new();
    for (type_name, file) in &fixtures {
        let cmd = command_of(type_name);
        assert!(
            COMMANDS.contains(&cmd.as_str()),
            "{file} is the request of {cmd}, which is not a command"
        );
        // `app_quit` with `confirmed: true` exits the app; its flow is in the session tests.
        if cmd == "app_quit" {
            continue;
        }
        for (name, value) in fixture_cases(file) {
            let result = if cmd == "terminal_attach" || cmd == "shell_attach" {
                h.attach_with(&cmd, value).0
            } else {
                h.call(&cmd, value)
            };
            match result {
                Ok(result) => check_result(&cmd, &result),
                Err(err) => {
                    assert!(err.is_object(), "{cmd} / {name}: a raw error string: {err}");
                    assert_envelope(&format!("{cmd} / {name}"), &err);
                }
            }
        }
        covered.push(cmd);
    }
    // Every command with input has a fixture, and no command without input has one.
    for cmd in COMMANDS {
        if *cmd == "app_quit" {
            continue;
        }
        assert_eq!(
            covered.contains(&(*cmd).to_owned()),
            !NO_REQUEST.contains(cmd),
            "{cmd}: request fixture coverage"
        );
    }
}

#[test]
fn the_invalid_request_fixtures_are_rejected_without_echoing_them() {
    let h = Harness::new();
    let dir = repo_root().join("fixtures/contract/invalid");
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let stem = name.strip_suffix(".json").unwrap();
        if !stem.ends_with("Request") {
            continue;
        }
        let cmd = command_of(stem);
        let cases = fixture_cases(&format!("invalid/{name}"));
        for (case, value) in cases {
            let err = h
                .call(&cmd, value.clone())
                .expect_err(&format!("{cmd} / {case}: an invalid request was accepted"));
            let e = assert_envelope(&cmd, &err);
            assert_eq!(e.code, ErrorCode::InvalidArgument, "{cmd} / {case}");
            // Nothing of the request (it may be a prompt) is in the message.
            for text in value
                .as_object()
                .into_iter()
                .flat_map(|o| o.values())
                .filter_map(Value::as_str)
                .filter(|t| t.len() > 3)
            {
                assert!(
                    !err.to_string().contains(text),
                    "{cmd}: the error echoes {text}"
                );
            }
            checked += 1;
        }
    }
    assert!(checked >= 3, "only {checked} invalid cases ran");
}

#[test]
fn the_error_envelope_on_the_wire() {
    let h = Harness::new();

    // An unknown card.
    let err = h
        .call(
            "card_get",
            json!({ "cardId": "0190a0b0-0000-7000-8000-0000000000ff" }),
        )
        .unwrap_err();
    let e = assert_envelope("card_get", &err);
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(err["details"], Value::Null, "details is present as null");

    // A malformed request: invalidArgument with validation details, no echo.
    let secret = "a-prompt-that-must-not-be-logged";
    let err = h
        .call(
            "session_start",
            json!({ "cardId": secret, "cols": "wide", "rows": 24 }),
        )
        .unwrap_err();
    let e = assert_envelope("session_start", &err);
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    assert_eq!(err["details"]["kind"], "validation");
    assert!(!err.to_string().contains(secret));
    // A missing argument, an argument of the wrong shape and an unknown field.
    for args in [
        json!({}),
        json!({ "req": null }),
        json!({ "req": 7 }),
        json!({ "req": "a string" }),
        json!({ "req": { "cardId": "x", "cols": 80, "rows": 24, "extra": 1 } }),
        json!({ "request": { "cardId": "x", "cols": 80, "rows": 24 } }),
    ] {
        let err = h.raw("session_start", args.clone()).unwrap_err();
        assert!(err.is_object(), "{args}: a raw error string: {err}");
        assert_eq!(
            assert_envelope("session_start", &err).code,
            ErrorCode::InvalidArgument,
            "{args}"
        );
    }
}
