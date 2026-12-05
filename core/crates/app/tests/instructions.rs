//! Global and board instructions in the core (`commands.md` section 4.15, issue #10): validation
//! of both commands, the preview with and without a refresh, the test-mode network guard, the
//! cache garbage collection, and what `session_start` and `session_resume` pass, record and
//! warn about. Scripted adapter (it records `LaunchRequest.instructions`); the sources are real
//! git repositories reached by `file://` URLs. The fake CLI end to end is in
//! `core/crates/e2e/tests/instructions.rs`.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::CardNotice;

fn reason(error: &CoreError) -> (String, String) {
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    match error.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => (field.clone(), reason.clone()),
        other => panic!("not a validation error: {other:?}"),
    }
}

fn src(url: &str, r#ref: Option<&str>, path: &str) -> InstructionSource {
    InstructionSource {
        url: url.into(),
        r#ref: r#ref.map(Into::into),
        path: path.into(),
    }
}

fn ins(text: &str, source: Option<InstructionSource>) -> Instructions {
    Instructions {
        text: text.into(),
        source,
    }
}

async fn set_board(
    h: &Harness,
    board: &Board,
    instructions: Instructions,
    ignore: bool,
) -> Result<Board, CoreError> {
    h.core()
        .board_set_instructions(BoardSetInstructionsRequest {
            board_id: board.id.clone(),
            instructions,
            ignore_global_instructions: ignore,
        })
        .await
}

async fn set_global(h: &Harness, instructions: Instructions) -> Result<Settings, CoreError> {
    h.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                instructions: Some(instructions),
                ..Default::default()
            },
        })
        .await
}

async fn preview(h: &Harness, board: Option<&Board>, refresh: bool) -> InstructionsPreview {
    h.core()
        .instructions_preview(InstructionsPreviewRequest {
            board_id: board.map(|b| b.id.clone()),
            refresh: Some(refresh),
        })
        .await
        .unwrap()
}

/// A git repository with `file` holding `text`, committed on `main`.
fn repo(h: &Harness, name: &str, file: &str, text: &str) -> PathBuf {
    let dir = h.tmp.path().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    git(h, &dir, &["init", "-q", "-b", "main"]);
    write_commit(h, &dir, file, text);
    dir
}

fn write_commit(h: &Harness, dir: &Path, file: &str, text: &str) {
    let full = dir.join(file);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
    git(h, dir, &["add", "-A"]);
    git(h, dir, &["commit", "-q", "-m", "c"]);
}

fn git(h: &Harness, dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &h.home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn url(dir: &Path) -> String {
    format!("file://{}", dir.display())
}

fn cache_dirs(h: &Harness) -> Vec<String> {
    let root = h.data.join("instruction-sources");
    let mut names: Vec<String> = std::fs::read_dir(root)
        .map(|it| {
            it.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn last_instructions(h: &Harness) -> Option<String> {
    h.adapter
        .last_instructions
        .lock()
        .unwrap()
        .clone()
        .expect("a launch happened")
}

fn stale(warnings: &[CardNotice]) -> Vec<(String, String, Option<i64>, String)> {
    warnings
        .iter()
        .filter_map(|w| match w {
            CardNotice::InstructionsStale {
                level,
                url,
                fetched_at,
                error,
            } => Some((level.clone(), url.clone(), *fetched_at, error.clone())),
            _ => None,
        })
        .collect()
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

async fn resume(h: &Harness, card_id: &str) -> SessionStartResult {
    h.core()
        .session_resume(SessionResumeRequest {
            card_id: card_id.into(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap()
}

// ---- validation ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn both_commands_validate_with_the_contracts_fields_and_reasons() {
    let h = Harness::new().await;
    let (board, _) = h.board().await;
    let cases: Vec<(Instructions, &str, &str)> = vec![
        (
            ins(&"a".repeat(262_145), None),
            "instructions.text",
            "tooLong",
        ),
        (
            ins("", Some(src("http://h/r.git", None, ""))),
            "instructions.source.url",
            "unsupportedScheme",
        ),
        (
            ins("", Some(src("ext::sh -c x", None, ""))),
            "instructions.source.url",
            "unsupportedScheme",
        ),
        (
            ins("", Some(src("https://u:secret@h/r.git", None, ""))),
            "instructions.source.url",
            "credentialsInUrl",
        ),
        (
            ins("", Some(src("file:///r", Some("a..b"), ""))),
            "instructions.source.ref",
            "invalidRef",
        ),
        (
            ins("", Some(src("file:///r", None, "../x"))),
            "instructions.source.path",
            "invalidPath",
        ),
    ];
    for (value, field, why) in cases {
        let e = set_board(&h, &board, value.clone(), false)
            .await
            .unwrap_err();
        assert_eq!(reason(&e), (field.into(), why.into()));
        let e = set_global(&h, value).await.unwrap_err();
        assert_eq!(reason(&e), (field.into(), why.into()));
        // The message never echoes the value.
        assert!(!e.message.contains("secret"));
    }
    // Nothing was stored.
    assert_eq!(
        h.core().settings_get().await.unwrap().instructions,
        Instructions::default()
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn values_are_stored_normalised_and_events_are_emitted() {
    let h = Harness::new().await;
    let (board, _) = h.board().await;
    let saved = set_board(
        &h,
        &board,
        ins(
            "  as given \n",
            Some(src(" https://github.com/acme/r.git ", Some("  "), "/a/b/")),
        ),
        true,
    )
    .await
    .unwrap();
    assert_eq!(saved.instructions.text, "  as given \n");
    assert_eq!(
        saved.instructions.source,
        Some(src("https://github.com/acme/r.git", None, "a/b"))
    );
    assert!(saved.ignore_global_instructions);
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::DataChanged(d) if d.changes.iter().any(|c|
                c.entity == DataEntity::Board && c.ids.contains(&board.id)))
        })
        .await;
    let after = h
        .core()
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(after.board.instructions, saved.instructions);
    assert!(after.board.ignore_global_instructions);

    h.events.clear();
    let settings = set_global(
        &h,
        ins("global", Some(src("git@h:a/b.git", Some("v1"), ""))),
    )
    .await
    .unwrap();
    assert_eq!(
        settings.instructions.source,
        Some(src("git@h:a/b.git", Some("v1"), ""))
    );
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::DataChanged(d) if d.changes.iter().any(|c| c.entity == DataEntity::Settings))
        })
        .await;
    assert_eq!(h.core().settings_get().await.unwrap(), settings);

    let missing = h
        .core()
        .board_set_instructions(BoardSetInstructionsRequest {
            board_id: "nope".into(),
            instructions: Instructions::default(),
            ignore_global_instructions: false,
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    h.finish().await;
}

// ---- preview, fetch, test mode, garbage collection ----------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_preview_without_refresh_never_fetches_and_with_refresh_does() {
    let h = Harness::new().await;
    let (board, _) = h.board().await;
    let dir = repo(&h, "rules", "rules/a.md", "Repo rule.\n");
    set_board(
        &h,
        &board,
        ins("Inline.", Some(src(&url(&dir), None, "rules/a.md"))),
        false,
    )
    .await
    .unwrap();

    let cold = preview(&h, Some(&board), false).await;
    assert_eq!(
        cold.text,
        "## Board instructions \u{2014} Board\n\nInline.\n"
    );
    assert_eq!(cold.sources.len(), 1);
    assert_eq!(
        (
            cold.sources[0].commit.clone(),
            cold.sources[0].fetched_at,
            cold.sources[0].error.clone()
        ),
        (None, None, None)
    );
    assert!(
        cache_dirs(&h).is_empty(),
        "a preview without refresh touched the cache"
    );

    let warm = preview(&h, Some(&board), true).await;
    let head = git(&h, &dir, &["rev-parse", "HEAD"]);
    assert_eq!(
        warm.text,
        format!(
            "## Board instructions \u{2014} Board\n\n\
             Source: {} @ default branch ({}), rules/a.md\n\nRepo rule.\n\nInline.\n",
            url(&dir),
            &head[..12]
        )
    );
    assert_eq!(warm.bytes as usize, warm.text.len());
    assert!(!warm.over_warning && !warm.over_limit);
    let status = &warm.sources[0];
    assert_eq!(status.level, InstructionLevel::Board);
    assert_eq!(status.commit.as_deref(), Some(head.as_str()));
    assert!(status.fetched_at.is_some() && status.error.is_none());

    // A new commit is not seen until the next refresh.
    write_commit(&h, &dir, "rules/a.md", "Newer.\n");
    assert!(
        preview(&h, Some(&board), false)
            .await
            .text
            .contains("Repo rule.")
    );
    assert!(
        preview(&h, Some(&board), true)
            .await
            .text
            .contains("Newer.")
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_global_level_alone_and_an_ignored_global_level() {
    let h = Harness::new().await;
    let (board, _) = h.board().await;
    set_global(&h, ins("Global.", None)).await.unwrap();
    assert_eq!(
        preview(&h, None, false).await.text,
        "## Global instructions\n\nGlobal.\n"
    );
    set_board(&h, &board, ins("Board.", None), true)
        .await
        .unwrap();
    let p = preview(&h, Some(&board), false).await;
    assert_eq!(p.text, "## Board instructions \u{2014} Board\n\nBoard.\n");
    assert!(p.sources.is_empty());
    let missing = h
        .core()
        .instructions_preview(InstructionsPreviewRequest {
            board_id: Some("nope".into()),
            refresh: None,
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_mode_fetches_only_file_urls_and_records_the_reason() {
    let h = Harness::new().await;
    let (board, _) = h.board().await;
    set_board(
        &h,
        &board,
        ins("", Some(src("https://github.com/acme/rules.git", None, ""))),
        false,
    )
    .await
    .unwrap();
    let p = preview(&h, Some(&board), true).await;
    assert_eq!(p.text, "");
    assert_eq!(
        p.sources[0].error.as_deref(),
        Some("network fetch disabled in test mode")
    );
    assert_eq!(
        (p.sources[0].commit.clone(), p.sources[0].fetched_at),
        (None, None)
    );
    // No cache repository was even created for it.
    assert!(cache_dirs(&h).is_empty());
    // Without a refresh, the recorded error is still shown.
    let again = preview(&h, Some(&board), false).await;
    assert_eq!(
        again.sources[0].error.as_deref(),
        Some("network fetch disabled in test mode")
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cache_repository_nothing_uses_is_deleted_with_its_rows() {
    let h = Harness::new().await;
    let (board, _) = h.board().await;
    let (one, two) = (repo(&h, "one", "a.md", "1"), repo(&h, "two", "b.md", "2"));
    set_global(&h, ins("", Some(src(&url(&one), None, "a.md"))))
        .await
        .unwrap();
    set_board(
        &h,
        &board,
        ins("", Some(src(&url(&two), None, "b.md"))),
        false,
    )
    .await
    .unwrap();
    preview(&h, Some(&board), true).await;
    assert_eq!(cache_dirs(&h).len(), 2);

    // The board drops its source: its repository goes; the global one stays.
    set_board(&h, &board, Instructions::default(), false)
        .await
        .unwrap();
    assert_eq!(cache_dirs(&h).len(), 1);
    // The row of the deleted one is gone too: a new preview shows no fetch outcome.
    set_board(
        &h,
        &board,
        ins("", Some(src(&url(&two), None, "b.md"))),
        false,
    )
    .await
    .unwrap();
    let p = preview(&h, Some(&board), false).await;
    assert_eq!(
        (
            p.sources[1].commit.clone(),
            p.sources[1].fetched_at,
            p.sources[1].error.clone()
        ),
        (None, None, None)
    );
    assert_eq!(cache_dirs(&h).len(), 1);

    // An archived board still counts as a user.
    preview(&h, Some(&board), true).await;
    assert_eq!(cache_dirs(&h).len(), 2);
    h.core()
        .board_archive(BoardArchiveRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
    set_global(&h, Instructions::default()).await.unwrap();
    assert_eq!(
        cache_dirs(&h).len(),
        1,
        "the archived board's source was deleted"
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unused_cache_repositories_are_deleted_at_app_start() {
    let mut h = Harness::new().await;
    let dir = repo(&h, "one", "a.md", "1");
    let (board, _) = h.board().await;
    set_board(
        &h,
        &board,
        ins("", Some(src(&url(&dir), None, "a.md"))),
        false,
    )
    .await
    .unwrap();
    preview(&h, Some(&board), true).await;
    assert_eq!(cache_dirs(&h).len(), 1);
    // A stray cache repository no source names (an interrupted earlier run, say).
    let stray = h
        .data
        .join("instruction-sources")
        .join(format!("{}.git", "ab".repeat(16)));
    std::fs::create_dir_all(&stray).unwrap();
    assert_eq!(cache_dirs(&h).len(), 2);
    h.crash_and_reopen().await;
    // The start-up collection runs in the background.
    for _ in 0..100 {
        if !stray.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(cache_dirs(&h).len(), 1);
    assert!(!stray.exists());
    h.finish().await;
}

// ---- launches -----------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_launch_composes_passes_and_records_and_a_resume_composes_again() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let dir = repo(&h, "rules", "g.md", "Repo global.\n");
    set_global(
        &h,
        ins("Global inline.", Some(src(&url(&dir), None, "g.md"))),
    )
    .await
    .unwrap();
    set_board(&h, &board, ins("Board inline.", None), false)
        .await
        .unwrap();
    let card = h.card(&board, &column, "c").await;

    let started = start_with_evidence_and_stop(&h, &card.id).await;
    let head = git(&h, &dir, &["rev-parse", "HEAD"]);
    let expected = format!(
        "Board instructions override global instructions where they conflict.\n\n\
         ## Global instructions\n\nSource: {} @ default branch ({}), g.md\n\nRepo global.\n\n\
         Global inline.\n\n## Board instructions \u{2014} Board\n\nBoard inline.\n",
        url(&dir),
        &head[..12]
    );
    assert_eq!(last_instructions(&h).as_deref(), Some(expected.as_str()));
    assert!(stale(&started.warnings).is_empty());

    // The launch record: hash, size and commits, never the text.
    let history = h
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    let record = history[0].launches[0].instructions.clone().unwrap();
    assert_eq!(record.bytes as usize, expected.len());
    assert_eq!(
        record.sha256,
        switchyard_instructions::sha256_hex(expected.as_bytes())
    );
    assert_eq!(
        record.sources,
        vec![LaunchInstructionSource {
            level: InstructionLevel::Global,
            url: url(&dir),
            r#ref: None,
            path: "g.md".into(),
            commit: Some(head),
        }]
    );
    assert!(
        !serde_json::to_string(&history)
            .unwrap()
            .contains("Board inline")
    );

    // The sources and the board change; the resume composes again, fetching again.
    write_commit(&h, &dir, "g.md", "Repo newer.\n");
    set_board(&h, &board, ins("Board newer.", None), false)
        .await
        .unwrap();
    let resumed = resume(&h, &card.id).await;
    let text = last_instructions(&h).unwrap();
    assert!(
        text.contains("Repo newer.") && text.contains("Board newer."),
        "{text}"
    );
    assert!(
        !text.contains("Repo global.") && !text.contains("Board inline."),
        "{text}"
    );
    assert!(stale(&resumed.warnings).is_empty());
    let history = h
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_ne!(
        history[0].launches[0].instructions.as_ref().unwrap().sha256,
        history[0].launches[1].instructions.as_ref().unwrap().sha256
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_composition_passes_nothing_and_records_nothing() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    set_global(&h, ins(" \n", None)).await.unwrap();
    let card = h.card(&board, &column, "c").await;
    h.start(&card.id).await;
    assert_eq!(last_instructions(&h), None);
    let history = h
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history[0].launches[0].instructions, None);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn generic_cards_get_no_instructions_and_no_fetch() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    set_global(&h, ins("Global.", None)).await.unwrap();
    let dir = repo(&h, "rules", "g.md", "x");
    set_board(
        &h,
        &board,
        ins("", Some(src(&url(&dir), None, "g.md"))),
        false,
    )
    .await
    .unwrap();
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
    let started = h.start(&card.id).await;
    assert!(started.warnings.is_empty(), "{:?}", started.warnings);
    assert!(cache_dirs(&h).is_empty(), "a generic launch fetched");
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_fetch_uses_the_cached_copy_and_warns_and_the_next_launch_replaces_the_notice() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let dir = repo(&h, "rules", "g.md", "Cached rule.\n");
    git(&h, &dir, &["branch", "side"]);
    set_board(
        &h,
        &board,
        ins("", Some(src(&url(&dir), Some("side"), "g.md"))),
        false,
    )
    .await
    .unwrap();
    let card = h.card(&board, &column, "c").await;
    let first = start_with_evidence_and_stop(&h, &card.id).await;
    assert!(stale(&first.warnings).is_empty());

    git(&h, &dir, &["branch", "-q", "-D", "side"]);
    let second = resume(&h, &card.id).await;
    let notices = stale(&second.warnings);
    assert_eq!(notices.len(), 1, "{:?}", second.warnings);
    let (level, notice_url, fetched_at, error) = &notices[0];
    assert_eq!(
        (level.as_str(), notice_url.as_str()),
        ("board", url(&dir).as_str())
    );
    assert!(fetched_at.is_some());
    assert!(!error.is_empty() && !error.contains('\n'));
    // The cached copy is what the session got.
    assert!(last_instructions(&h).unwrap().contains("Cached rule."));
    // The notice is on the card, and the preview shows the failed attempt next to the commit.
    let live = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert!(
        live.summary
            .notices
            .iter()
            .any(|n| matches!(n, CardNotice::InstructionsStale { .. }))
    );
    let p = preview(&h, Some(&board), false).await;
    assert!(p.sources[0].commit.is_some() && p.sources[0].error.is_some());

    // Cleared: the next launch of the card replaces the notice.
    stop_and_wait(&h, &card.id, &second.launch_id).await;
    set_board(&h, &board, Instructions::default(), false)
        .await
        .unwrap();
    let third = resume(&h, &card.id).await;
    assert!(stale(&third.warnings).is_empty());
    let live = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert!(
        !live
            .summary
            .notices
            .iter()
            .any(|n| matches!(n, CardNotice::InstructionsStale { .. }))
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_with_no_cached_copy_is_skipped_with_a_notice_without_a_date() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    set_global(
        &h,
        ins(
            "Inline stays.",
            Some(src("https://github.com/acme/rules.git", None, "")),
        ),
    )
    .await
    .unwrap();
    let card = h.card(&board, &column, "c").await;
    let started = h.start(&card.id).await;
    let notices = stale(&started.warnings);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, "global");
    assert_eq!(notices[0].2, None);
    assert_eq!(notices[0].3, "network fetch disabled in test mode");
    assert_eq!(
        last_instructions(&h).as_deref(),
        Some("## Global instructions\n\nInline stays.\n")
    );
    let history = h
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    let record = history[0].launches[0].instructions.clone().unwrap();
    assert_eq!(record.sources[0].commit, None);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_content_error_gives_the_same_notice_with_the_error() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let dir = repo(&h, "rules", "g.md", "x");
    set_board(
        &h,
        &board,
        ins("Inline.", Some(src(&url(&dir), None, "absent.md"))),
        false,
    )
    .await
    .unwrap();
    let card = h.card(&board, &column, "c").await;
    let started = h.start(&card.id).await;
    let notices = stale(&started.warnings);
    assert_eq!(notices.len(), 1, "{:?}", started.warnings);
    assert_eq!(notices[0].3, "path not found");
    assert!(notices[0].2.is_some(), "the cached copy has a date");
    assert_eq!(
        last_instructions(&h).as_deref(),
        Some("## Board instructions \u{2014} Board\n\nInline.\n")
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_composition_over_the_limit_is_refused_before_anything_is_spawned() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let big = "x".repeat(200_000);
    set_global(&h, ins(&big, None)).await.unwrap();
    set_board(&h, &board, ins(&big, None), false).await.unwrap();
    let p = preview(&h, Some(&board), false).await;
    assert!(p.over_warning && p.over_limit);
    assert_eq!(p.bytes as usize, p.text.len());
    let card = h.card(&board, &column, "c").await;
    let error = h
        .core()
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(reason(&error), ("instructions".into(), "tooLarge".into()));
    assert!(
        error.message.contains(&p.bytes.to_string()),
        "{}",
        error.message
    );
    assert!(
        h.adapter.last_instructions.lock().unwrap().is_none(),
        "something was launched"
    );
    let after = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        after.summary.status.state,
        switchyard_state::SessionState::Draft
    );
    // Ignoring the global level brings it back under the limit, and the card starts.
    set_board(&h, &board, ins(&big, None), true).await.unwrap();
    h.start(&card.id).await;
    assert!(last_instructions(&h).is_some());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sources_of_a_launch_are_fetched_in_parallel_and_a_shared_url_once_per_ref() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let dir = repo(&h, "rules", "g.md", "Same repo.\n");
    set_global(&h, ins("", Some(src(&url(&dir), None, "g.md"))))
        .await
        .unwrap();
    set_board(
        &h,
        &board,
        ins("", Some(src(&url(&dir), None, "g.md"))),
        false,
    )
    .await
    .unwrap();
    let card = h.card(&board, &column, "c").await;
    let started = h.start(&card.id).await;
    assert!(stale(&started.warnings).is_empty());
    // One cache repository serves both levels.
    assert_eq!(cache_dirs(&h).len(), 1);
    let text = last_instructions(&h).unwrap();
    assert_eq!(text.matches("Same repo.").count(), 2, "{text}");
    h.finish().await;
}
