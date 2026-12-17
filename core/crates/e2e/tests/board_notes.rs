//! Notes on a space end to end (`commands.md` section 4.19): `board_note_start` runs the real
//! one-shot title path (the Claude Code adapter's `build_title_run`, the platform module's
//! process runner) against the fake CLI's print mode (`fake-cli.md` section 1). The real
//! `claude` never runs. Needs the built `switchyard-fake-cli` and `switchyard-relay`.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use switchyard_e2e::rig::Rig;
use switchyard_e2e::run::permit;
use switchyard_model::*;

async fn rig(title_run: Option<Value>) -> Rig {
    let sidecar = title_run.map_or_else(|| json!({}), |t| json!({ "titleRun": t }));
    let mut rig = Rig::with_sidecar(Some(sidecar)).await;
    rig.prepare_board().await;
    rig
}

async fn note(rig: &Rig, board: &str, body: &str) -> BoardNote {
    rig.core()
        .board_note_create(BoardNoteCreateRequest {
            board_id: board.into(),
            body: body.into(),
            to_index: None,
        })
        .await
        .unwrap()
}

async fn start(rig: &Rig, note: &BoardNote) -> Result<BoardNoteStartResult, CoreError> {
    rig.core()
        .board_note_start(BoardNoteStartRequest {
            note_id: note.id.clone(),
        })
        .await
}

/// The record of every print-mode run of the fake (`print-<uuid>.json`).
fn print_runs(rig: &Rig) -> Vec<Value> {
    let Ok(dir) = std::fs::read_dir(rig.tmpdir.join("switchyard-fake-cli")) else {
        return Vec::new();
    };
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("print-"))
        .map(|e| serde_json::from_slice(&std::fs::read(e.path()).unwrap()).unwrap())
        .collect()
}

async fn remaining(rig: &Rig, board: &str) -> Vec<String> {
    rig.core()
        .board_notes_list(BoardNotesListRequest {
            board_id: board.into(),
        })
        .await
        .unwrap()
        .into_iter()
        .map(|n| n.body)
        .collect()
}

async fn draft_prompt(rig: &Rig, card: &CardSummary) -> String {
    rig.core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap()
        .draft_prompt
}

const BODY: &str = "\n  Fix the login redirect when the session has expired, and then some more words\nSecond line stays.\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_title_comes_from_the_one_shot_run_and_the_note_becomes_the_draft_prompt() {
    let _permit = permit().await;
    let rig = rig(None).await;
    let board = rig.board.clone().unwrap();
    // The defaults of a new card.
    rig.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                default_model: Some(Some("sonnet".into())),
                default_permission_mode: Some(Some(PermissionMode::AcceptEdits)),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    let other = note(&rig, &board.id, "other note").await;
    let target = note(&rig, &board.id, BODY).await;

    let result = start(&rig, &target).await.unwrap();
    assert_eq!(result.title_source, TitleSource::Agent);
    // The fake's own title: the first non-blank line, trimmed, the first six words.
    assert_eq!(result.card.title, "Fake: Fix the login redirect when the");
    assert_eq!(result.card.agent, AgentKind::ClaudeCode);
    assert_eq!(result.card.model.as_deref(), Some("sonnet"));
    assert_eq!(result.card.status.state, SessionState::Draft);
    assert_eq!(draft_prompt(&rig, &result.card).await, BODY, "verbatim");
    let detail = rig
        .core()
        .card_get(CardGetRequest {
            card_id: result.card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(detail.permission_mode, Some(PermissionMode::AcceptEdits));
    // The note is gone, the other one renumbered.
    assert_eq!(remaining(&rig, &board.id).await, ["other note"]);
    let left = rig
        .core()
        .board_notes_list(BoardNotesListRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        (left[0].id.as_str(), left[0].position),
        (other.id.as_str(), 0)
    );

    // What the fake saw: the adapter's argv, the folder, no card tag, no profile, and the
    // length of the text but never the text.
    let runs = print_runs(&rig);
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    let argv: Vec<&str> = run["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert_eq!(
        argv[..11],
        [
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
            "--system-prompt"
        ]
    );
    assert_eq!(argv.len(), 12);
    assert!(!argv[11].is_empty());
    assert!(
        !run.to_string().contains("login redirect"),
        "the text is on stdin only"
    );
    assert_eq!(run["stdinBytes"], json!(BODY.len()));
    assert_eq!(run["cardId"], Value::Null, "never tagged with a card");
    assert_eq!(run["claudeConfigDir"], Value::Null);
    let title_dir = rig.data.join("title-run").canonicalize().unwrap();
    assert_eq!(
        std::path::Path::new(run["cwd"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        title_dir
    );
    assert_eq!(std::fs::read_dir(&title_dir).unwrap().count(), 0);
    // Nothing of a session: no transcript or state file, only the print record.
    let names: Vec<String> = std::fs::read_dir(rig.tmpdir.join("switchyard-fake-cli"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| n.starts_with("print-")), "{names:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_spaces_claude_profile_directory_is_passed_to_the_run() {
    let _permit = permit().await;
    let rig = rig(None).await;
    let board = rig.board.clone().unwrap();
    let profile_dir = rig.root().join("profile-work");
    std::fs::create_dir_all(&profile_dir).unwrap();
    let profile = rig
        .core()
        .claude_profile_create(ClaudeProfileCreateRequest {
            name: "Work".into(),
            config_dir: profile_dir.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    rig.core()
        .board_set_claude_profile(BoardSetClaudeProfileRequest {
            board_id: board.id.clone(),
            profile_id: Some(profile.id),
        })
        .await
        .unwrap();
    let n = note(&rig, &board.id, "Plan the migration").await;
    let result = start(&rig, &n).await.unwrap();
    assert_eq!(result.title_source, TitleSource::Agent);
    assert_eq!(result.card.title, "Fake: Plan the migration");
    let runs = print_runs(&rig);
    assert_eq!(runs.len(), 1);
    assert_eq!(
        std::path::Path::new(runs[0]["claudeConfigDir"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        profile_dir.canonicalize().unwrap()
    );
    // The fake never writes inside the profile directory, nor does the core.
    assert_eq!(std::fs::read_dir(&profile_dir).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scripted_title_is_cleaned_by_the_adapter() {
    let _permit = permit().await;
    let rig = rig(Some(
        json!({ "stdout": "\n  \"Title: Tidy the CSS.\"\nignored second line\n" }),
    ))
    .await;
    let board = rig.board.clone().unwrap();
    let n = note(&rig, &board.id, "css is a mess").await;
    let result = start(&rig, &n).await.unwrap();
    assert_eq!(result.title_source, TitleSource::Agent);
    assert_eq!(result.card.title, "Tidy the CSS");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_run_falls_back_to_the_first_line() {
    let _permit = permit().await;
    // A good title on stdout does not save a run that exited 1.
    let rig = rig(Some(json!({ "stdout": "Agent title\n", "exitCode": 1 }))).await;
    let board = rig.board.clone().unwrap();
    let n = note(&rig, &board.id, BODY).await;
    let result = start(&rig, &n).await.unwrap();
    assert_eq!(result.title_source, TitleSource::FirstLine);
    assert_eq!(
        result.card.title,
        "Fix the login redirect when the session has expired, and then some more words"
    );
    assert_eq!(draft_prompt(&rig, &result.card).await, BODY);
    assert!(
        remaining(&rig, &board.id).await.is_empty(),
        "the note is gone"
    );
    assert_eq!(print_runs(&rig).len(), 1, "the run did happen");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_empty_answer_falls_back_to_the_first_line() {
    let _permit = permit().await;
    let rig = rig(Some(json!({ "stdout": "  \n\n" }))).await;
    let board = rig.board.clone().unwrap();
    let n = note(&rig, &board.id, "Short note").await;
    let result = start(&rig, &n).await.unwrap();
    assert_eq!(result.title_source, TitleSource::FirstLine);
    assert_eq!(result.card.title, "Short note");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_outlives_the_timeout_falls_back_to_the_first_line() {
    let _permit = permit().await;
    let rig = rig(Some(json!({ "stdout": "Late title\n", "delayMs": 30_000 }))).await;
    rig.core()
        .set_title_timeout_for_test(Duration::from_millis(500));
    let board = rig.board.clone().unwrap();
    let n = note(&rig, &board.id, "Slow note\nwith detail").await;
    let started = Instant::now();
    let result = start(&rig, &n).await.unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the run was killed"
    );
    assert_eq!(result.title_source, TitleSource::FirstLine);
    assert_eq!(result.card.title, "Slow note");
    assert!(remaining(&rig, &board.id).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unavailable_agent_falls_back_without_running_anything() {
    let _permit = permit().await;
    let rig = rig(None).await;
    let board = rig.board.clone().unwrap();
    // The private copy of the fake (the configured `claudePath`) is gone: the probe finds no
    // program.
    std::fs::remove_file(&rig.fake).unwrap();
    let n = note(&rig, &board.id, "Do the thing\nlater").await;
    let result = start(&rig, &n).await.unwrap();
    assert_eq!(result.title_source, TitleSource::FirstLine);
    assert_eq!(result.card.title, "Do the thing");
    assert!(print_runs(&rig).is_empty(), "nothing was run");
    assert_eq!(result.card.agent, AgentKind::ClaudeCode);
    assert!(remaining(&rig, &board.id).await.is_empty());
}
