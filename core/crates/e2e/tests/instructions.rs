//! Global and board instructions end to end (`commands.md` section 4.15, issue #10): the text a
//! launch composes reaches the fake CLI through `--append-system-prompt-file` on a fresh
//! launch and again, composed anew, on a resume; the flag is absent when the composition is
//! empty; a source that cannot be fetched keeps its cached copy and raises
//! `instructionsStale`. The sources are real git repositories reached by `file://` URLs in the
//! temporary tree (no network). The fake records the file's contents per launch in its state
//! file (`fake-cli.md` section 1, `launches[].appendSystemPrompt`). Needs the built
//! `switchyard-fake-cli` and `switchyard-relay`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use switchyard_e2e::rig::{CardSpec, Rig, in_place};
use switchyard_e2e::run::permit;
use switchyard_model::*;

const SCENARIO: &str = "@scenario app-quit";

fn git_out(rig: &Rig, dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", switchyard_e2e::rig::TEST_PATH)
        .env("HOME", &rig.home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run git");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository with `rules/<file>` on `main`; returns its directory.
fn source_repo(rig: &Rig, file: &str, text: &str) -> PathBuf {
    let dir = rig.work_dir("rules-source");
    rig.git(&dir, &["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(dir.join("rules")).unwrap();
    std::fs::write(dir.join("rules").join(file), text).unwrap();
    rig.git(&dir, &["add", "-A"]);
    rig.git(&dir, &["commit", "-q", "-m", "rules"]);
    dir
}

fn url_of(dir: &Path) -> String {
    format!("file://{}", dir.display())
}

fn source(url: &str, r#ref: Option<&str>, path: &str) -> InstructionSource {
    InstructionSource {
        url: url.into(),
        r#ref: r#ref.map(Into::into),
        path: path.into(),
    }
}

async fn set_global(rig: &Rig, instructions: Instructions) {
    rig.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                instructions: Some(instructions),
                ..Default::default()
            },
        })
        .await
        .unwrap();
}

async fn set_board(rig: &Rig, instructions: Instructions, ignore_global: bool) {
    rig.core()
        .board_set_instructions(BoardSetInstructionsRequest {
            board_id: rig.board.as_ref().unwrap().id.clone(),
            instructions,
            ignore_global_instructions: ignore_global,
        })
        .await
        .unwrap();
}

async fn card(rig: &Rig, title: &str, dir: &Path) -> CardDetail {
    rig.create_card(CardSpec {
        title: title.into(),
        draft: Some(SCENARIO.into()),
        generic_command: None,
        directories: vec![in_place(dir)],
    })
    .await
}

/// The `launches` of the session's state file, once it has `n` of them.
async fn launches(rig: &Rig, card_id: &str, n: usize) -> Vec<Value> {
    let history = rig
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card_id.into(),
        })
        .await
        .unwrap();
    let cli_id = history[0].cli_session_id.clone().unwrap();
    let path = rig
        .tmpdir
        .join("switchyard-fake-cli")
        .join(format!("{cli_id}.state.json"));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(state) = serde_json::from_str::<Value>(&text)
            && let Some(all) = state["launches"].as_array()
            && all.len() >= n
        {
            return all.clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no state file with {n} launches"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn has_flag(launch: &Value) -> bool {
    launch["argv"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a == "--append-system-prompt-file")
}

async fn stop(rig: &Rig, card_id: &str, exits: usize) {
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card_id.into(),
        })
        .await
        .unwrap();
    rig.wait_exits(card_id, exits).await;
}

async fn resume(rig: &Rig, card_id: &str) -> SessionStartResult {
    rig.core()
        .session_resume(SessionResumeRequest {
            card_id: card_id.into(),
            cols: 100,
            rows: 30,
            prompt: Some(SCENARIO.into()),
        })
        .await
        .unwrap_or_else(|e| panic!("session_resume failed: {e:?}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_composed_text_reaches_the_cli_on_a_fresh_launch_and_again_on_a_resume() {
    let _permit = permit().await;
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    let src = source_repo(&rig, "global.md", "From the repository.\n");
    let work = rig.work_dir("primary");
    set_global(
        &rig,
        Instructions {
            text: "Global inline.".into(),
            source: Some(source(&url_of(&src), None, "rules/global.md")),
        },
    )
    .await;
    set_board(
        &rig,
        Instructions {
            text: "Board inline.".into(),
            source: None,
        },
        false,
    )
    .await;
    let card = card(&rig, "With instructions", &work).await;

    let started = rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    assert!(
        started
            .warnings
            .iter()
            .all(|w| !matches!(w, CardNotice::InstructionsStale { .. })),
        "{:?}",
        started.warnings
    );
    let commit = git_out(&rig, &src, &["rev-parse", "HEAD"]);
    let expected = format!(
        "Space instructions override global instructions where they conflict.\n\n\
         ## Global instructions\n\n\
         Source: {url} @ default branch ({short}), rules/global.md\n\n\
         From the repository.\n\n\
         Global inline.\n\n\
         ## Space instructions \u{2014} E2E\n\n\
         Board inline.\n",
        url = url_of(&src),
        short = &commit[..12],
    );
    let first = launches(&rig, &card.id, 1).await;
    assert!(has_flag(&first[0]));
    assert_eq!(first[0]["appendSystemPrompt"], expected.as_str());
    // The launch record keeps the hash, the size and the commit, never the text.
    let history = rig
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    let recorded = history[0].launches[0].instructions.clone().unwrap();
    assert_eq!(recorded.bytes, expected.len() as u64);
    assert_eq!(recorded.sha256.len(), 64);
    assert_eq!(recorded.sources.len(), 1);
    assert_eq!(recorded.sources[0].commit.as_deref(), Some(commit.as_str()));
    assert!(
        !serde_json::to_string(&history)
            .unwrap()
            .contains("Board inline")
    );
    stop(&rig, &card.id, 1).await;

    // The repository moves on and the board text changes: a resume composes again from both.
    std::fs::write(src.join("rules/global.md"), "Newer rules.\n").unwrap();
    rig.git(&src, &["commit", "-q", "-am", "newer"]);
    set_board(
        &rig,
        Instructions {
            text: "Board again.".into(),
            source: None,
        },
        false,
    )
    .await;
    resume(&rig, &card.id).await;
    rig.wait_state(&card.id, "running").await;
    let second = launches(&rig, &card.id, 2).await;
    assert!(has_flag(&second[1]));
    let text = second[1]["appendSystemPrompt"].as_str().unwrap();
    assert!(text.contains("Newer rules."), "{text}");
    assert!(text.contains("Board again."), "{text}");
    assert!(!text.contains("From the repository."), "{text}");
    assert!(!text.contains("Board inline."), "{text}");
    // The instructions file is removed with the launch's runtime directory.
    stop(&rig, &card.id, 2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_empty_composition_passes_no_flag_and_ignoring_the_global_level_drops_it() {
    let _permit = permit().await;
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    let work = rig.work_dir("primary");

    // Nothing set anywhere: no flag, nothing recorded.
    let plain = card(&rig, "Plain", &work).await;
    rig.start(&plain.id).await;
    rig.wait_state(&plain.id, "running").await;
    let all = launches(&rig, &plain.id, 1).await;
    assert!(!has_flag(&all[0]));
    assert!(all[0]["appendSystemPrompt"].is_null());
    let history = rig
        .core()
        .session_history(SessionHistoryRequest {
            card_id: plain.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history[0].launches[0].instructions, None);
    stop(&rig, &plain.id, 1).await;

    // A global text the board ignores: still no flag.
    set_global(
        &rig,
        Instructions {
            text: "Global only.".into(),
            source: None,
        },
    )
    .await;
    set_board(&rig, Instructions::default(), true).await;
    let ignoring = card(&rig, "Ignoring", &work).await;
    rig.start(&ignoring.id).await;
    rig.wait_state(&ignoring.id, "running").await;
    let all = launches(&rig, &ignoring.id, 1).await;
    assert!(!has_flag(&all[0]));
    stop(&rig, &ignoring.id, 1).await;

    // The board stops ignoring it: the flag appears.
    set_board(&rig, Instructions::default(), false).await;
    let using = card(&rig, "Using", &work).await;
    rig.start(&using.id).await;
    rig.wait_state(&using.id, "running").await;
    let all = launches(&rig, &using.id, 1).await;
    assert_eq!(
        all[0]["appendSystemPrompt"],
        "## Global instructions\n\nGlobal only.\n"
    );
    stop(&rig, &using.id, 1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_that_cannot_be_fetched_keeps_its_cached_copy_and_raises_a_notice() {
    let _permit = permit().await;
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    let src = source_repo(&rig, "side.md", "On the side.\n");
    rig.git(&src, &["branch", "side"]);
    let work = rig.work_dir("primary");
    let url = url_of(&src);
    set_board(
        &rig,
        Instructions {
            text: String::new(),
            source: Some(source(&url, Some("side"), "rules/side.md")),
        },
        false,
    )
    .await;
    let card = card(&rig, "Stale", &work).await;
    let started = rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    assert!(started.warnings.is_empty(), "{:?}", started.warnings);
    stop(&rig, &card.id, 1).await;

    // The branch disappears from the source: the fetch fails, the cached copy is used.
    rig.git(&src, &["branch", "-q", "-D", "side"]);
    let resumed = resume(&rig, &card.id).await;
    rig.wait_state(&card.id, "running").await;
    let stale: Vec<&CardNotice> = resumed
        .warnings
        .iter()
        .filter(|w| matches!(w, CardNotice::InstructionsStale { .. }))
        .collect();
    assert_eq!(stale.len(), 1, "{:?}", resumed.warnings);
    match stale[0] {
        CardNotice::InstructionsStale {
            level,
            url: notice_url,
            fetched_at,
            error,
        } => {
            assert_eq!(level, "board");
            assert_eq!(notice_url, &url);
            assert!(fetched_at.is_some());
            assert!(!error.is_empty() && !error.contains('\n'));
        }
        other => panic!("{other:?}"),
    }
    let all = launches(&rig, &card.id, 2).await;
    assert!(
        all[1]["appendSystemPrompt"]
            .as_str()
            .unwrap()
            .contains("On the side."),
        "the cached copy was not used"
    );
    // The notice is on the card, and the next launch replaces it.
    let live = rig.card(&card.id).await;
    assert!(
        live.summary
            .notices
            .iter()
            .any(|n| matches!(n, CardNotice::InstructionsStale { .. }))
    );
    stop(&rig, &card.id, 2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_source_with_no_cached_copy_is_skipped_and_the_other_parts_still_pass() {
    let _permit = permit().await;
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    let work = rig.work_dir("primary");
    let missing = format!("file://{}/nowhere", rig.root().display());
    set_global(
        &rig,
        Instructions {
            text: "Inline survives.".into(),
            source: Some(source(&missing, None, "")),
        },
    )
    .await;
    let card = card(&rig, "Skipped", &work).await;
    let started = rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    match started
        .warnings
        .iter()
        .find(|w| matches!(w, CardNotice::InstructionsStale { .. }))
        .unwrap_or_else(|| panic!("no notice in {:?}", started.warnings))
    {
        CardNotice::InstructionsStale {
            level, fetched_at, ..
        } => {
            assert_eq!(level, "global");
            assert_eq!(*fetched_at, None);
        }
        other => panic!("{other:?}"),
    }
    let all = launches(&rig, &card.id, 1).await;
    assert_eq!(
        all[0]["appendSystemPrompt"],
        "## Global instructions\n\nInline survives.\n"
    );
    stop(&rig, &card.id, 1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_composition_over_the_limit_is_refused_before_anything_is_spawned() {
    let _permit = permit().await;
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    let work = rig.work_dir("primary");
    // Each level is within the text limit; together they are over it.
    let big = "x".repeat(200_000);
    set_global(
        &rig,
        Instructions {
            text: big.clone(),
            source: None,
        },
    )
    .await;
    set_board(
        &rig,
        Instructions {
            text: big,
            source: None,
        },
        false,
    )
    .await;
    let card = card(&rig, "Too big", &work).await;
    let error = rig
        .core()
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    match error.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => {
            assert_eq!(
                (field.as_str(), reason.as_str()),
                ("instructions", "tooLarge")
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(error.message.contains("400"), "{}", error.message);
    // Nothing was spawned: the card is still a draft with no session.
    let after = rig.card(&card.id).await;
    assert_eq!(after.summary.status.state, SessionState::Draft);
    let preview = rig
        .core()
        .instructions_preview(InstructionsPreviewRequest {
            board_id: Some(rig.board.as_ref().unwrap().id.clone()),
            refresh: None,
        })
        .await
        .unwrap();
    assert!(preview.over_limit && preview.over_warning);
}
