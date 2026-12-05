//! Claude profiles (`commands.md` section 4.14, issue #20): CRUD and validation, refusal to
//! delete while in use, the default resolution, the directory recorded at start, resume and
//! restart, and a missing directory. Scripted adapter; the fake CLI's `CLAUDE_CONFIG_DIR` is
//! checked in `claude_profiles_fake_cli.rs`.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;

fn code(result: Result<impl std::fmt::Debug, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn reason(error: &CoreError) -> (String, String) {
    match error.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => (field.clone(), reason.clone()),
        other => panic!("not a validation error: {other:?}"),
    }
}

fn dir(h: &Harness, name: &str) -> PathBuf {
    let path = h.tmp.path().join(name);
    std::fs::create_dir_all(&path).unwrap();
    path
}

async fn create(h: &Harness, name: &str, path: &Path) -> ClaudeProfile {
    h.core()
        .claude_profile_create(ClaudeProfileCreateRequest {
            name: name.into(),
            config_dir: path.to_string_lossy().into_owned(),
        })
        .await
        .unwrap()
}

async fn set_board(h: &Harness, board: &Board, profile: Option<&str>) -> Board {
    h.core()
        .board_set_claude_profile(BoardSetClaudeProfileRequest {
            board_id: board.id.clone(),
            profile_id: profile.map(str::to_string),
        })
        .await
        .unwrap()
}

async fn set_default(h: &Harness, id: &str) {
    h.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                default_claude_profile_id: Some(id.into()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
}

fn config_of_last_launch(h: &Harness) -> String {
    let request = h.adapter.last_request.lock().unwrap().clone().unwrap();
    request.split(" config=").nth(1).unwrap().to_string()
}

async fn stop_and_wait(h: &Harness, card_id: &str, launch_id: &str) {
    h.core()
        .session_stop(SessionStopRequest {
            card_id: card_id.into(),
        })
        .await
        .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == launch_id))
        .await;
}

/// Starts the card, gives it evidence so it can resume, stops it.
async fn start_with_evidence_and_stop(h: &Harness, card_id: &str) -> SessionStartResult {
    let started = h.start(card_id).await;
    assert_eq!(h.hook(card_id, json!({"evidence":"hook"})), 204);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.core().delivery_counts_for_test(card_id).processed < 1 {
        assert!(tokio::time::Instant::now() < deadline, "body not handled");
        tokio::task::yield_now().await;
    }
    stop_and_wait(h, card_id, &started.launch_id).await;
    started
}

async fn detail(h: &Harness, id: &str) -> CardDetail {
    h.core()
        .card_get(CardGetRequest { card_id: id.into() })
        .await
        .unwrap()
}

/// Waits for a data-changed event with this change (events are emitted by a task of their own).
async fn wait_change(h: &Harness, entity: DataEntity, op: DataChangeOp, id: &str) {
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::DataChanged(d) if d.changes.iter().any(|c| {
                c.entity == entity && c.op == op && (id.is_empty() || c.ids.iter().any(|i| i == id))
            }))
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn crud_and_validation() {
    let h = Harness::new().await;
    let core = h.core();
    let work = dir(&h, "work-profile");
    let file = h.tmp.path().join("a-file");
    std::fs::write(&file, b"x").unwrap();
    std::fs::create_dir_all(h.home.join("claude-home")).unwrap();

    assert!(core.claude_profiles_list().await.unwrap().is_empty());
    // Name trimmed; the directory is stored as given (not canonicalised).
    let padded = format!("  {}  ", work.display());
    let work_profile = core
        .claude_profile_create(ClaudeProfileCreateRequest {
            name: "  Work  ".into(),
            config_dir: padded,
        })
        .await
        .unwrap();
    assert_eq!(work_profile.name, "Work");
    assert_eq!(work_profile.config_dir, work.to_string_lossy());
    // `~` and `~/x` expand against the configured home directory.
    let tilde = core
        .claude_profile_create(ClaudeProfileCreateRequest {
            name: "alpha".into(),
            config_dir: "~/claude-home".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        tilde.config_dir,
        h.home.join("claude-home").to_string_lossy()
    );
    let home_itself = core
        .claude_profile_create(ClaudeProfileCreateRequest {
            name: "Home".into(),
            config_dir: "~".into(),
        })
        .await
        .unwrap();
    assert_eq!(home_itself.config_dir, h.home.to_string_lossy());
    // Listed by name, case-insensitively.
    let names: Vec<_> = core
        .claude_profiles_list()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["alpha", "Home", "Work"]);
    // The snapshot carries them, and the built-in default.
    let snapshot = core.app_snapshot().await.unwrap();
    assert_eq!(snapshot.claude_profiles.len(), 3);
    assert_eq!(
        snapshot.settings.default_claude_profile_id,
        "builtin:default"
    );

    let create = |name: &str, dir: &str| ClaudeProfileCreateRequest {
        name: name.into(),
        config_dir: dir.into(),
    };
    let work_dir = work.to_string_lossy().into_owned();
    for (name, expected) in [
        ("   ", "empty"),
        (&"x".repeat(101), "tooLong"),
        ("WORK", "duplicate"),
        (" work ", "duplicate"),
    ] {
        let e = core
            .claude_profile_create(create(name, &work_dir))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidArgument);
        assert_eq!(reason(&e), ("name".into(), expected.into()), "{name}");
    }
    assert_eq!(
        core.claude_profile_create(create(&"é".repeat(100), &work_dir))
            .await
            .unwrap()
            .name
            .chars()
            .count(),
        100
    );
    for bad in ["relative/dir", "", "~bob/x", "."] {
        let e = core
            .claude_profile_create(create("other", bad))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidArgument, "{bad}");
        assert_eq!(reason(&e), ("configDir".into(), "notAbsolute".into()));
    }
    for missing in [
        h.tmp.path().join("nope").to_string_lossy().into_owned(),
        file.to_string_lossy().into_owned(),
    ] {
        assert_eq!(
            code(core.claude_profile_create(create("other", &missing)).await),
            ErrorCode::DirectoryNotFound
        );
    }
    // Nothing was created by a refused call, and the directory was never created.
    assert!(!h.tmp.path().join("nope").exists());

    // Update: partial patches, the same validation, a rename to its own name in another case.
    let renamed = core
        .claude_profile_update(ClaudeProfileUpdateRequest {
            profile_id: work_profile.id.clone(),
            patch: ClaudeProfilePatch {
                name: Some("WORK".into()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(
        (renamed.name.as_str(), renamed.config_dir.as_str()),
        ("WORK", work_dir.as_str())
    );
    let other_dir = dir(&h, "other-dir");
    let moved = core
        .claude_profile_update(ClaudeProfileUpdateRequest {
            profile_id: work_profile.id.clone(),
            patch: ClaudeProfilePatch {
                config_dir: Some(other_dir.to_string_lossy().into_owned()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(moved.config_dir, other_dir.to_string_lossy());
    assert_eq!(moved.name, "WORK");
    let e = core
        .claude_profile_update(ClaudeProfileUpdateRequest {
            profile_id: work_profile.id.clone(),
            patch: ClaudeProfilePatch {
                name: Some("ALPHA".into()),
                ..Default::default()
            },
        })
        .await
        .unwrap_err();
    assert_eq!(reason(&e), ("name".into(), "duplicate".into()));
    assert_eq!(
        code(
            core.claude_profile_update(ClaudeProfileUpdateRequest {
                profile_id: "nope".into(),
                patch: ClaudeProfilePatch::default(),
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.claude_profile_update(ClaudeProfileUpdateRequest {
                profile_id: work_profile.id.clone(),
                patch: ClaudeProfilePatch {
                    config_dir: Some("rel".into()),
                    ..Default::default()
                },
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    // The built-in is not stored: it cannot be edited or deleted.
    for builtin in ["builtin:default"] {
        assert_eq!(
            code(
                core.claude_profile_delete(ClaudeProfileDeleteRequest {
                    profile_id: builtin.into()
                })
                .await
            ),
            ErrorCode::NotFound
        );
    }
    // Events: an upsert per create and update, a delete.
    core.claude_profile_delete(ClaudeProfileDeleteRequest {
        profile_id: tilde.id.clone(),
    })
    .await
    .unwrap();
    wait_change(
        &h,
        DataEntity::ClaudeProfile,
        DataChangeOp::Upsert,
        &work_profile.id,
    )
    .await;
    wait_change(
        &h,
        DataEntity::ClaudeProfile,
        DataChangeOp::Delete,
        &tilde.id,
    )
    .await;
    assert_eq!(
        code(
            core.claude_profile_delete(ClaudeProfileDeleteRequest {
                profile_id: tilde.id
            })
            .await
        ),
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_in_use_cannot_be_deleted() {
    let h = Harness::new().await;
    let core = h.core();
    let profile = create(&h, "Work", &dir(&h, "w")).await;
    let (board, _) = h.board().await;
    let delete = || {
        core.claude_profile_delete(ClaudeProfileDeleteRequest {
            profile_id: profile.id.clone(),
        })
    };

    // A board names it.
    let named = set_board(&h, &board, Some(&profile.id)).await;
    assert_eq!(
        named.claude_profile_id.as_deref(),
        Some(profile.id.as_str())
    );
    let e = delete().await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    assert_eq!(reason(&e), ("profileId".into(), "profileInUse".into()));
    // An archived board still counts.
    core.board_archive(BoardArchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(delete().await.unwrap_err().code, ErrorCode::InvalidArgument);
    // Released: null follows the app default.
    let released = set_board(&h, &board, None).await;
    assert_eq!(released.claude_profile_id, None);
    // The app default names it.
    set_default(&h, &profile.id).await;
    assert_eq!(delete().await.unwrap_err().code, ErrorCode::InvalidArgument);
    set_default(&h, "builtin:default").await;
    delete().await.unwrap();
    assert!(core.claude_profiles_list().await.unwrap().is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn board_and_default_ids_are_validated_and_emit_events() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, _) = h.board().await;
    let profile = create(&h, "Work", &dir(&h, "w")).await;
    h.events.clear();

    assert_eq!(
        code(
            core.board_set_claude_profile(BoardSetClaudeProfileRequest {
                board_id: board.id.clone(),
                profile_id: Some("unknown".into()),
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.board_set_claude_profile(BoardSetClaudeProfileRequest {
                board_id: "no-board".into(),
                profile_id: None,
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        set_board(&h, &board, Some("builtin:default"))
            .await
            .claude_profile_id
            .as_deref(),
        Some("builtin:default")
    );
    set_board(&h, &board, Some(&profile.id)).await;
    // The board read shows it.
    let boards = core
        .boards_list(BoardsListRequest {
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(
        boards[0].claude_profile_id.as_deref(),
        Some(profile.id.as_str())
    );
    wait_change(&h, DataEntity::Board, DataChangeOp::Upsert, &board.id).await;

    let e = core
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                default_claude_profile_id: Some("unknown".into()),
                ..Default::default()
            },
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    assert_eq!(
        reason(&e),
        ("defaultClaudeProfileId".into(), "unknownProfile".into())
    );
    assert_eq!(
        core.settings_get().await.unwrap().default_claude_profile_id,
        "builtin:default"
    );
    h.events.clear();
    set_default(&h, &profile.id).await;
    assert_eq!(
        core.settings_get().await.unwrap().default_claude_profile_id,
        profile.id
    );
    wait_change(&h, DataEntity::Settings, DataChangeOp::Upsert, "").await;
    // It survives a restart of the core.
    let mut h = h;
    h.crash_and_reopen().await;
    assert_eq!(
        h.core()
            .settings_get()
            .await
            .unwrap()
            .default_claude_profile_id,
        profile.id
    );
    assert_eq!(h.core().claude_profiles_list().await.unwrap().len(), 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_records_the_resolved_profile_directory() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let (dir_a, dir_b) = (dir(&h, "a"), dir(&h, "b"));
    let a = create(&h, "A", &dir_a).await;
    let b = create(&h, "B", &dir_b).await;

    // No profile anywhere: Default, no directory.
    let card = h.card(&board, &column, "one").await;
    assert_eq!(detail(&h, &card.id).await.claude_config_dir, None);
    let first = h.start(&card.id).await;
    assert_eq!(config_of_last_launch(&h), "None");
    assert_eq!(detail(&h, &card.id).await.claude_config_dir, None);
    stop_and_wait(&h, &card.id, &first.launch_id).await;

    // The app default applies to a board that picks none.
    set_default(&h, &a.id).await;
    let two = h.card(&board, &column, "two").await;
    let started = h.start(&two.id).await;
    assert_eq!(config_of_last_launch(&h), format!("Some({:?})", dir_a));
    assert_eq!(
        detail(&h, &two.id).await.claude_config_dir.as_deref(),
        Some(dir_a.to_str().unwrap())
    );
    stop_and_wait(&h, &two.id, &started.launch_id).await;

    // The board's own profile wins over the default; `builtin:default` is explicit Default.
    set_board(&h, &board, Some(&b.id)).await;
    let three = h.card(&board, &column, "three").await;
    let started = h.start(&three.id).await;
    assert_eq!(config_of_last_launch(&h), format!("Some({:?})", dir_b));
    stop_and_wait(&h, &three.id, &started.launch_id).await;
    set_board(&h, &board, Some("builtin:default")).await;
    let four = h.card(&board, &column, "four").await;
    let started = h.start(&four.id).await;
    assert_eq!(config_of_last_launch(&h), "None");
    stop_and_wait(&h, &four.id, &started.launch_id).await;

    // Editing a profile's path never changes a recorded session; it is a copy.
    let history = core
        .session_history(SessionHistoryRequest {
            card_id: three.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history[0].claude_config_dir.as_deref(), dir_b.to_str());
    core.claude_profile_update(ClaudeProfileUpdateRequest {
        profile_id: b.id.clone(),
        patch: ClaudeProfilePatch {
            config_dir: Some(dir_a.to_string_lossy().into_owned()),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    let history = core
        .session_history(SessionHistoryRequest {
            card_id: three.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history[0].claude_config_dir.as_deref(), dir_b.to_str());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_generic_session_records_no_directory() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let a = create(&h, "A", &dir(&h, "a")).await;
    set_board(&h, &board, Some(&a.id)).await;
    let card = h
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: "generic".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: Some(AgentKind::Generic),
            generic_command: Some(vec!["/bin/sh".into(), "-c".into(), "sleep 60".into()]),
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: h.work.to_string_lossy().into_owned(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
            }]),
        })
        .await
        .unwrap();
    // A profile directory that is gone does not stop a Generic session either.
    std::fs::remove_dir_all(h.tmp.path().join("a")).unwrap();
    let started = h.start(&card.id).await;
    assert_eq!(detail(&h, &card.id).await.claude_config_dir, None);
    stop_and_wait(&h, &card.id, &started.launch_id).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resume_keeps_the_recorded_directory_and_a_restart_takes_the_new_profile() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let (dir_a, dir_b) = (dir(&h, "a"), dir(&h, "b"));
    let a = create(&h, "A", &dir_a).await;
    let b = create(&h, "B", &dir_b).await;
    set_board(&h, &board, Some(&a.id)).await;

    let card = h.card(&board, &column, "pinned").await;
    let first = start_with_evidence_and_stop(&h, &card.id).await;
    assert_eq!(config_of_last_launch(&h), format!("Some({:?})", dir_a));
    assert!(detail(&h, &card.id).await.resumable);

    // The board moves to B, and A's path is edited: the resume still uses the recorded dir.
    set_board(&h, &board, Some(&b.id)).await;
    let other = dir(&h, "elsewhere");
    core.claude_profile_update(ClaudeProfileUpdateRequest {
        profile_id: a.id.clone(),
        patch: ClaudeProfilePatch {
            config_dir: Some(other.to_string_lossy().into_owned()),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    let resumed = core
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap();
    assert_eq!(resumed.session_id, first.session_id);
    assert!(
        h.adapter
            .last_request
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .starts_with("Resume")
    );
    assert_eq!(config_of_last_launch(&h), format!("Some({:?})", dir_a));
    assert_eq!(
        detail(&h, &card.id).await.claude_config_dir.as_deref(),
        dir_a.to_str()
    );
    stop_and_wait(&h, &card.id, &resumed.launch_id).await;

    // A restart is a new session: it takes the board's current profile. Make the card
    // restartable the supported way: a new session whose resume ended without evidence is
    // not available with the scripted adapter, so use a card with no evidence.
    let plain = h.card(&board, &column, "restarted").await;
    let started = h.start(&plain.id).await;
    assert_eq!(config_of_last_launch(&h), format!("Some({:?})", dir_b));
    stop_and_wait(&h, &plain.id, &started.launch_id).await;
    assert!(detail(&h, &plain.id).await.restartable);
    set_board(&h, &board, Some(&a.id)).await;
    let restarted = h.start(&plain.id).await;
    assert_ne!(restarted.session_id, started.session_id);
    // A's directory is now `elsewhere`.
    assert_eq!(config_of_last_launch(&h), format!("Some({:?})", other));
    stop_and_wait(&h, &plain.id, &restarted.launch_id).await;
    let history = core
        .session_history(SessionHistoryRequest {
            card_id: plain.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history[0].claude_config_dir.as_deref(), other.to_str());
    assert_eq!(history[1].claude_config_dir.as_deref(), dir_b.to_str());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_directory_is_directory_not_found_and_leaves_the_card_alone() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let dir_a = dir(&h, "a");
    let a = create(&h, "Work", &dir_a).await;
    set_board(&h, &board, Some(&a.id)).await;

    // Resume: the recorded directory vanished.
    let card = h.card(&board, &column, "resume").await;
    start_with_evidence_and_stop(&h, &card.id).await;
    let before = detail(&h, &card.id).await;
    std::fs::remove_dir_all(&dir_a).unwrap();
    let e = core
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::DirectoryNotFound);
    assert!(e.message.contains("\"Work\""), "{}", e.message);
    let after = detail(&h, &card.id).await;
    assert_eq!(after.status.state, before.status.state);
    assert!(after.resumable);

    // Start: the resolved directory vanished; the card stays a draft with no session.
    let draft = h.card(&board, &column, "start").await;
    let e = core
        .session_start(SessionStartRequest {
            card_id: draft.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::DirectoryNotFound);
    assert!(e.message.contains("\"Work\""), "{}", e.message);
    let after = detail(&h, &draft.id).await;
    assert_eq!(after.status.state, SessionState::Draft);
    assert!(!after.has_session);
    assert!(
        core.session_history(SessionHistoryRequest {
            card_id: draft.id.clone()
        })
        .await
        .unwrap()
        .is_empty()
    );

    // Once the directory is back, the same card starts.
    std::fs::create_dir_all(&dir_a).unwrap();
    let started = h.start(&draft.id).await;
    stop_and_wait(&h, &draft.id, &started.launch_id).await;
    h.finish().await;
}
