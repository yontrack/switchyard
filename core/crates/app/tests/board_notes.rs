//! Notes on a space (`commands.md` section 4.19): the commands, their errors, the order, the
//! events, the starting mark, the start algorithm with a scripted title run, and the move of a
//! card note to its space. A real `AppCore` with the scripted adapter (its title run is a
//! shell script, run through the platform module's process runner).

mod common;

use std::path::Path;
use std::time::Duration;

use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;

fn create(board: &str, body: &str, to_index: Option<u32>) -> BoardNoteCreateRequest {
    BoardNoteCreateRequest {
        board_id: board.into(),
        body: body.into(),
        to_index,
    }
}

fn update(note: &str, body: &str) -> BoardNoteUpdateRequest {
    BoardNoteUpdateRequest {
        note_id: note.into(),
        body: body.into(),
    }
}

fn delete(note: &str) -> BoardNoteDeleteRequest {
    BoardNoteDeleteRequest {
        note_id: note.into(),
    }
}

fn mv(note: &str, to_index: u32) -> BoardNoteMoveRequest {
    BoardNoteMoveRequest {
        note_id: note.into(),
        to_index,
    }
}

fn start(note: &str) -> BoardNoteStartRequest {
    BoardNoteStartRequest {
        note_id: note.into(),
    }
}

async fn list(h: &Harness, board: &str) -> Result<Vec<BoardNote>, CoreError> {
    h.core()
        .board_notes_list(BoardNotesListRequest {
            board_id: board.into(),
        })
        .await
}

async fn bodies(h: &Harness, board: &str) -> Vec<String> {
    list(h, board)
        .await
        .unwrap()
        .into_iter()
        .map(|n| n.body)
        .collect()
}

/// The notes are dense from 0, in list order.
async fn assert_dense(h: &Harness, board: &str) {
    let positions: Vec<u32> = list(h, board)
        .await
        .unwrap()
        .iter()
        .map(|n| n.position)
        .collect();
    let expected: Vec<u32> = (0..positions.len() as u32).collect();
    assert_eq!(positions, expected);
}

/// Events are delivered asynchronously: waits until none is arriving, then forgets them all.
async fn settle(h: &Harness) {
    loop {
        let seen = h.events.all().len();
        tokio::time::sleep(Duration::from_millis(100)).await;
        if h.events.all().len() == seen {
            break;
        }
    }
    h.events.clear();
}

async fn events(h: &Harness) -> Vec<Vec<DataChange>> {
    h.events
        .wait_for(|e| matches!(e, CoreEvent::DataChanged(_)))
        .await;
    h.events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::DataChanged(d) => Some(d.changes),
            _ => None,
        })
        .collect()
}

fn validation(e: &CoreError) -> (String, String) {
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    match e.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => (field.clone(), reason.clone()),
        other => panic!("expected validation details, got {other:?}"),
    }
}

fn on(c: &DataChange, entity: DataEntity, id: &str) -> bool {
    c.entity == entity && c.ids == [id.to_string()] && c.op == DataChangeOp::Upsert
}

async fn archive(h: &Harness, board: &Board) {
    h.core()
        .board_archive(BoardArchiveRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
}

async fn unarchive(h: &Harness, board: &Board) {
    h.core()
        .board_unarchive(BoardUnarchiveRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
}

fn set_title_script(h: &Harness, script: &str) {
    *h.adapter.title_script.lock().unwrap() = Some(script.into());
}

async fn set_settings(h: &Harness, patch: SettingsPatch) {
    h.core()
        .settings_update(SettingsUpdateRequest { patch })
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_are_created_at_the_top_by_default_or_at_an_index_and_renumbered() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    assert!(list(&h, &board.id).await.unwrap().is_empty());

    let a = core
        .board_note_create(create(&board.id, "  a\n", None))
        .await
        .unwrap();
    assert_eq!(a.body, "  a\n", "stored as typed");
    assert_eq!((a.position, a.board_id.as_str()), (0, board.id.as_str()));
    assert_eq!(a.created_at, a.updated_at);
    core.board_note_create(create(&board.id, "b", None))
        .await
        .unwrap();
    core.board_note_create(create(&board.id, "c", Some(1)))
        .await
        .unwrap();
    core.board_note_create(create(&board.id, "last", Some(99)))
        .await
        .unwrap();
    assert_eq!(bodies(&h, &board.id).await, ["b", "c", "  a\n", "last"]);
    assert_dense(&h, &board.id).await;

    // Another space has its own order.
    let other = core
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    assert!(list(&h, &other.id).await.unwrap().is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn move_reorders_returns_the_notes_and_delete_renumbers() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let mut ids = Vec::new();
    for body in ["a", "b", "c", "d"] {
        let note = core
            .board_note_create(create(&board.id, body, Some(u32::MAX)))
            .await
            .unwrap();
        ids.push(note.id);
    }
    let moved = core.board_note_move(mv(&ids[0], 2)).await.unwrap();
    let order: Vec<&str> = moved.iter().map(|n| n.body.as_str()).collect();
    assert_eq!(order, ["b", "c", "a", "d"]);
    assert_eq!(
        moved.iter().map(|n| n.position).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    core.board_note_move(mv(&ids[3], 0)).await.unwrap();
    assert_eq!(bodies(&h, &board.id).await, ["d", "b", "c", "a"]);
    core.board_note_move(mv(&ids[3], 77)).await.unwrap();
    assert_eq!(bodies(&h, &board.id).await, ["b", "c", "a", "d"]);

    core.board_note_delete(delete(&ids[1])).await.unwrap();
    assert_eq!(bodies(&h, &board.id).await, ["c", "a", "d"]);
    assert_dense(&h, &board.id).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn update_changes_updated_at_only_when_the_body_differs_and_never_moves_the_note() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let first = core
        .board_note_create(create(&board.id, "one", None))
        .await
        .unwrap();
    core.board_note_create(create(&board.id, "two", None))
        .await
        .unwrap();
    h.clock.advance(5_000).await;

    let same = core
        .board_note_update(update(&first.id, "one"))
        .await
        .unwrap();
    assert_eq!(
        (same.body.as_str(), same.created_at, same.updated_at),
        ("one", first.created_at, first.updated_at),
        "an identical body changes nothing"
    );
    let edited = core
        .board_note_update(update(&first.id, "one!"))
        .await
        .unwrap();
    assert_eq!(edited.body, "one!");
    assert_eq!(edited.created_at, first.created_at);
    assert!(edited.updated_at > first.updated_at);
    assert_eq!(
        (edited.id.as_str(), edited.position),
        (first.id.as_str(), 1)
    );
    assert_eq!(bodies(&h, &board.id).await, ["two", "one!"]);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_error_row_of_the_contract() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let note = core
        .board_note_create(create(&board.id, "kept", None))
        .await
        .unwrap();
    let nf = ErrorCode::NotFound;

    // board_notes_list
    assert_eq!(
        core.board_notes_list(BoardNotesListRequest {
            board_id: "nope".into()
        })
        .await
        .unwrap_err()
        .code,
        nf
    );
    // board_note_create: unknown board, empty, too long.
    assert_eq!(
        core.board_note_create(create("nope", "x", None))
            .await
            .unwrap_err()
            .code,
        nf
    );
    for body in ["", "  \n\t ", "\u{a0}"] {
        let e = core
            .board_note_create(create(&board.id, body, None))
            .await
            .unwrap_err();
        assert_eq!(validation(&e), ("body".into(), "empty".into()));
        let e = core
            .board_note_update(update(&note.id, body))
            .await
            .unwrap_err();
        assert_eq!(validation(&e), ("body".into(), "empty".into()));
    }
    let over = "x".repeat(65_537);
    let limit = "x".repeat(65_536);
    let e = core
        .board_note_create(create(&board.id, &over, None))
        .await
        .unwrap_err();
    assert_eq!(validation(&e), ("body".into(), "tooLong".into()));
    assert!(
        !e.message.contains("xxxx"),
        "the message never holds the body"
    );
    let e = core
        .board_note_update(update(&note.id, &over))
        .await
        .unwrap_err();
    assert_eq!(validation(&e), ("body".into(), "tooLong".into()));
    core.board_note_create(create(&board.id, &limit, None))
        .await
        .unwrap();
    // Two-byte characters count in bytes.
    let wide = "é".repeat(32_769);
    let e = core
        .board_note_create(create(&board.id, &wide, None))
        .await
        .unwrap_err();
    assert_eq!(validation(&e).1, "tooLong");
    assert_eq!(
        list(&h, &board.id).await.unwrap().len(),
        2,
        "nothing changed on an error"
    );
    // update, delete, move, start: unknown note.
    assert_eq!(
        core.board_note_update(update("nope", "x"))
            .await
            .unwrap_err()
            .code,
        nf
    );
    assert_eq!(
        core.board_note_delete(delete("nope"))
            .await
            .unwrap_err()
            .code,
        nf
    );
    assert_eq!(
        core.board_note_move(mv("nope", 0)).await.unwrap_err().code,
        nf
    );
    assert_eq!(
        core.board_note_start(start("nope")).await.unwrap_err().code,
        nf
    );
    // Wire: a bad request is rejected as invalidArgument by the Tauri layer; here the model.
    assert!(
        serde_json::from_value::<BoardNoteCreateRequest>(serde_json::json!({
            "boardId": "b", "body": "x", "toIndex": -1
        }))
        .is_err()
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_archived_space_lists_its_notes_and_refuses_every_write() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let a = core
        .board_note_create(create(&board.id, "a", None))
        .await
        .unwrap();
    core.board_note_create(create(&board.id, "b", None))
        .await
        .unwrap();
    set_title_script(&h, "echo T");
    archive(&h, &board).await;

    assert_eq!(bodies(&h, &board.id).await, ["b", "a"]);
    let nf = ErrorCode::NotFound;
    assert_eq!(
        core.board_note_create(create(&board.id, "x", None))
            .await
            .unwrap_err()
            .code,
        nf
    );
    assert_eq!(
        core.board_note_update(update(&a.id, "x"))
            .await
            .unwrap_err()
            .code,
        nf
    );
    assert_eq!(
        core.board_note_delete(delete(&a.id))
            .await
            .unwrap_err()
            .code,
        nf
    );
    assert_eq!(
        core.board_note_move(mv(&a.id, 0)).await.unwrap_err().code,
        nf
    );
    assert_eq!(
        core.board_note_start(start(&a.id)).await.unwrap_err().code,
        nf
    );
    assert_eq!(bodies(&h, &board.id).await, ["b", "a"]);

    unarchive(&h, &board).await;
    assert_eq!(
        bodies(&h, &board.id).await,
        ["b", "a"],
        "the notes come back unchanged"
    );
    core.board_note_update(update(&a.id, "a2")).await.unwrap();
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn create_update_delete_and_move_each_emit_one_board_notes_event() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;

    settle(&h).await;
    let a = core
        .board_note_create(create(&board.id, "a", None))
        .await
        .unwrap();
    let evs = events(&h).await;
    assert_eq!(evs.len(), 1, "one sy:data-changed");
    assert_eq!(evs[0].len(), 1);
    assert!(on(&evs[0][0], DataEntity::BoardNotes, &board.id));

    settle(&h).await;
    core.board_note_update(update(&a.id, "b")).await.unwrap();
    let evs = events(&h).await;
    assert_eq!((evs.len(), evs[0].len()), (1, 1));
    assert!(on(&evs[0][0], DataEntity::BoardNotes, &board.id));

    // An identical body and a refused one emit nothing; the move is the next event.
    settle(&h).await;
    core.board_note_update(update(&a.id, "b")).await.unwrap();
    core.board_note_update(update(&a.id, " "))
        .await
        .unwrap_err();
    core.board_note_move(mv(&a.id, 0)).await.unwrap();
    let evs = events(&h).await;
    assert_eq!(evs.len(), 1);
    assert!(on(&evs[0][0], DataEntity::BoardNotes, &board.id));

    settle(&h).await;
    core.board_note_delete(delete(&a.id)).await.unwrap();
    let evs = events(&h).await;
    assert_eq!((evs.len(), evs[0].len()), (1, 1));
    assert!(on(&evs[0][0], DataEntity::BoardNotes, &board.id));
    h.finish().await;
}

// ---- starting a task from a note -------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn start_makes_a_draft_card_with_the_agent_title_the_note_verbatim_and_the_defaults() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    // Not Claude Code: the card is a Claude Code card anyway.
    set_settings(
        &h,
        SettingsPatch {
            default_agent: Some(AgentKind::Generic),
            default_model: Some(Some("opus".into())),
            default_permission_mode: Some(Some(PermissionMode::Plan)),
            default_remote_control: Some(true),
            ..Default::default()
        },
    )
    .await;
    // The title run reads the note on its standard input: the title proves it did.
    set_title_script(&h, "head -n 1 | sed 's/^/Titled: /'");
    let body = "  Fix the login\n\nit loops on  Safari \n";
    let top = core
        .board_note_create(create(&board.id, "other", None))
        .await
        .unwrap();
    let note = core
        .board_note_create(create(&board.id, body, Some(1)))
        .await
        .unwrap();
    core.board_note_create(create(&board.id, "third", Some(2)))
        .await
        .unwrap();

    settle(&h).await;
    let result = core.board_note_start(start(&note.id)).await.unwrap();
    assert_eq!(result.title_source, TitleSource::Agent);
    let card = &result.card;
    assert_eq!(card.title, "Titled:   Fix the login");
    assert_eq!(card.board_id, board.id);
    assert_eq!(card.agent, AgentKind::ClaudeCode);
    assert_eq!(card.model.as_deref(), Some("opus"));
    assert_eq!(card.status.state, SessionState::Draft);
    assert!(card.tag_ids.is_empty() && card.color.is_none() && !card.flagged);
    let detail = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(detail.draft_prompt, body, "the note's text, verbatim");
    assert_eq!(detail.permission_mode, Some(PermissionMode::Plan));
    assert!(detail.summary.remote_control.requested);
    assert!(detail.generic_command.is_none());

    // The note is gone and the rest renumbered.
    assert_eq!(bodies(&h, &board.id).await, ["other", "third"]);
    assert_dense(&h, &board.id).await;
    assert_eq!(list(&h, &board.id).await.unwrap()[0].id, top.id);
    assert_eq!(
        core.board_note_update(update(&note.id, "x"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    let view = core
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(view.board.card_count, 1);

    // One event: the card, the board (cardCount) and the notes.
    let evs = events(&h).await;
    assert_eq!(evs.len(), 1, "one sy:data-changed");
    assert_eq!(evs[0].len(), 3);
    assert!(on(&evs[0][0], DataEntity::Card, &card.id));
    assert!(evs[0].iter().any(|c| on(c, DataEntity::Board, &board.id)));
    assert!(
        evs[0]
            .iter()
            .any(|c| on(c, DataEntity::BoardNotes, &board.id))
    );

    // The run's folder: empty, in the data directory, private.
    let (config_dir, cwd) = h
        .adapter
        .last_title_request
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    assert_eq!(
        config_dir, None,
        "the default profile sets no CLAUDE_CONFIG_DIR"
    );
    assert_eq!(cwd, h.data.join("title-run"));
    assert_eq!(std::fs::read_dir(&cwd).unwrap().count(), 0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&cwd).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_run_gets_the_spaces_claude_profile_directory() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let profile_dir = h.tmp.path().join("profile");
    std::fs::create_dir_all(&profile_dir).unwrap();
    let profile = core
        .claude_profile_create(ClaudeProfileCreateRequest {
            name: "Work".into(),
            config_dir: profile_dir.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    core.board_set_claude_profile(BoardSetClaudeProfileRequest {
        board_id: board.id.clone(),
        profile_id: Some(profile.id.clone()),
    })
    .await
    .unwrap();
    // The title is the variable the child saw.
    set_title_script(&h, "cat >/dev/null; echo \"$CLAUDE_CONFIG_DIR\"");
    let note = core
        .board_note_create(create(&board.id, "text", None))
        .await
        .unwrap();
    let result = core.board_note_start(start(&note.id)).await.unwrap();
    assert_eq!(result.title_source, TitleSource::Agent);
    let seen = Path::new(&result.card.title);
    assert_eq!(seen, Path::new(&profile.config_dir));
    let (config_dir, _) = h
        .adapter
        .last_title_request
        .lock()
        .unwrap()
        .clone()
        .unwrap();
    assert_eq!(config_dir.as_deref(), Some(Path::new(&profile.config_dir)));
    h.finish().await;
}

async fn start_with_fallback(h: &Harness, body: &str) -> (Board, BoardNoteStartResult) {
    let board = h.board().await;
    let note = h
        .core()
        .board_note_create(create(&board.id, body, None))
        .await
        .unwrap();
    let result = h.core().board_note_start(start(&note.id)).await.unwrap();
    (board, result)
}

#[tokio::test(flavor = "multi_thread")]
async fn start_falls_back_to_the_first_line_when_the_run_cannot_give_a_title() {
    let body = "\n  \n  Ship the release notes  \nsecond line";
    // The adapter has no title run.
    let h = Harness::new().await;
    let (board, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    assert_eq!(r.card.title, "Ship the release notes");
    assert!(
        list(&h, &board.id).await.unwrap().is_empty(),
        "the note is gone"
    );
    h.finish().await;

    // A non-zero exit, with a perfectly good title on stdout: a failure is a failure.
    let h = Harness::new().await;
    set_title_script(&h, "echo Agent title; exit 1");
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    assert_eq!(r.card.title, "Ship the release notes");
    h.finish().await;

    // Nothing usable on stdout.
    let h = Harness::new().await;
    set_title_script(&h, "printf '  \\n\\n'");
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    h.finish().await;

    // The agent is unavailable (the probe finds no program).
    let h = Harness::new().await;
    set_title_script(&h, "echo Agent title");
    *h.adapter.available.lock().unwrap() = false;
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    assert!(
        h.adapter.last_title_request.lock().unwrap().is_none(),
        "no run was built"
    );
    h.finish().await;

    // The run outlives its timeout and is killed.
    let h = Harness::new().await;
    h.core()
        .set_title_timeout_for_test(Duration::from_millis(300));
    set_title_script(&h, "sleep 30; echo late");
    let started = std::time::Instant::now();
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    assert!(started.elapsed() < Duration::from_secs(20));
    h.finish().await;

    // A program the policy refuses (the test policy runs only the allowed one).
    let h = Harness::new().await;
    set_title_script(&h, "echo Agent title");
    *h.adapter.probe_program.lock().unwrap() = std::path::PathBuf::from("/usr/bin/true");
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_first_line_is_cut_to_80_characters() {
    let h = Harness::new().await;
    let (_, r) = start_with_fallback(&h, &format!("{}\nrest", "é".repeat(120))).await;
    assert_eq!(r.card.title.chars().count(), 80);
    assert!(r.card.title.ends_with('\u{2026}'));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_starting_note_cannot_be_edited_deleted_or_started_again_but_can_move() {
    let h = Harness::new().await;
    let board = h.board().await;
    let gate = h.tmp.path().join("gate");
    set_title_script(
        &h,
        &format!(
            "cat >/dev/null; while [ ! -f '{}' ]; do sleep 0.02; done; echo Done",
            gate.display()
        ),
    );
    let core = h.core();
    let other = core
        .board_note_create(create(&board.id, "other", None))
        .await
        .unwrap();
    let note = core
        .board_note_create(create(&board.id, "the task", None))
        .await
        .unwrap();

    // `join!` polls the start first: its first poll sets the mark, then the run blocks on the
    // gate, so the probes below always see a starting note.
    let running = core.board_note_start(start(&note.id));
    let probes = async {
        assert_eq!(
            core.board_note_update(update(&note.id, "changed"))
                .await
                .unwrap_err()
                .code,
            ErrorCode::InvalidState
        );
        assert_eq!(
            core.board_note_delete(delete(&note.id))
                .await
                .unwrap_err()
                .code,
            ErrorCode::InvalidState
        );
        assert_eq!(
            core.board_note_start(start(&note.id))
                .await
                .unwrap_err()
                .code,
            ErrorCode::InvalidState
        );
        // Other notes are free, and so is moving the starting one.
        core.board_note_update(update(&other.id, "other, edited"))
            .await
            .unwrap();
        let moved = core.board_note_move(mv(&note.id, 1)).await.unwrap();
        assert_eq!(moved[1].id, note.id);
        std::fs::write(&gate, "go").unwrap();
    };
    let (result, ()) = tokio::join!(running, probes);
    let result = result.unwrap();
    assert_eq!(result.title_source, TitleSource::Agent);
    assert_eq!(result.card.title, "Done");
    assert_eq!(bodies(&h, &board.id).await, ["other, edited"]);
    assert_dense(&h, &board.id).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mark_is_cleared_when_a_start_fails() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let gate = h.tmp.path().join("gate");
    set_title_script(
        &h,
        &format!(
            "cat >/dev/null; while [ ! -f '{}' ]; do sleep 0.02; done; echo Done",
            gate.display()
        ),
    );
    let note = core
        .board_note_create(create(&board.id, "task", None))
        .await
        .unwrap();
    let running = core.board_note_start(start(&note.id));
    let archiving = async {
        // The mark is set (see the test above): archive the space while the title is written.
        assert_eq!(
            core.board_note_delete(delete(&note.id))
                .await
                .unwrap_err()
                .code,
            ErrorCode::InvalidState
        );
        archive(&h, &board).await;
        std::fs::write(&gate, "go").unwrap();
    };
    let (result, ()) = tokio::join!(running, archiving);
    assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    // No card, the note is there, and the mark is gone.
    assert_eq!(bodies(&h, &board.id).await, ["task"]);
    unarchive(&h, &board).await;
    core.board_note_update(update(&note.id, "task, edited"))
        .await
        .unwrap();
    core.board_note_delete(delete(&note.id)).await.unwrap();
    let view = core
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
    assert!(view.cards.is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_starting_note_refuses_before_it_validates_the_body() {
    let h = Harness::new().await;
    let board = h.board().await;
    let gate = h.tmp.path().join("gate");
    set_title_script(
        &h,
        &format!(
            "cat >/dev/null; while [ ! -f '{}' ]; do sleep 0.02; done; echo Done",
            gate.display()
        ),
    );
    let core = h.core();
    let note = core
        .board_note_create(create(&board.id, "the task", None))
        .await
        .unwrap();
    let running = core.board_note_start(start(&note.id));
    let probes = async {
        for body in ["", "   ", "changed"] {
            assert_eq!(
                core.board_note_update(update(&note.id, body))
                    .await
                    .unwrap_err()
                    .code,
                ErrorCode::InvalidState,
                "body {body:?}"
            );
        }
        std::fs::write(&gate, "go").unwrap();
    };
    let (result, ()) = tokio::join!(running, probes);
    result.unwrap();
    h.finish().await;
}

fn process_is_alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_kills_a_title_run_still_in_progress() {
    let h = Harness::new().await;
    let board = h.board().await;
    let pids = h.tmp.path().join("pids");
    // The shell and a child of it, both of which must go with the group.
    set_title_script(
        &h,
        &format!(
            "cat >/dev/null; sleep 60 & echo \"$$ $!\" > '{}.tmp'; mv '{}.tmp' '{}'; wait",
            pids.display(),
            pids.display(),
            pids.display()
        ),
    );
    let core = h.core();
    let note = core
        .board_note_create(create(&board.id, "the task", None))
        .await
        .unwrap();
    let began = std::time::Instant::now();
    let running = core.board_note_start(start(&note.id));
    let quitting = async {
        let ids = loop {
            if let Ok(text) = std::fs::read_to_string(&pids) {
                break text;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "the run began");
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let ids: Vec<String> = ids.split_whitespace().map(String::from).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|p| process_is_alive(p)));
        core.app_quit(AppQuitRequest { confirmed: true })
            .await
            .unwrap();
        ids
    };
    let (result, ids) = tokio::join!(running, quitting);
    // The start ends well before the 30 s timeout, with the first-line title.
    assert!(began.elapsed() < Duration::from_secs(20));
    assert_eq!(result.unwrap().title_source, TitleSource::FirstLine);
    for pid in &ids {
        assert!(!process_is_alive(pid), "process {pid} outlived the quit");
    }
    h.finish().await;
}

#[derive(Clone, Default)]
struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;
    fn make_writer(&'a self) -> LogBuffer {
        self.clone()
    }
}

// A global subscriber: a per-thread one is ignored once another test of this binary has made
// the callsite uninteresting. The other tests' lines land in the buffer too, which only makes
// the check stricter (the strings below are unique to this test).
#[tokio::test(flavor = "multi_thread")]
async fn the_log_never_holds_the_note_the_title_or_the_run_output() {
    let log = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("the only test that logs");
    let body = "zq-secret-note-body-7731 and more\nsecond line";

    // Success: the agent's title.
    let h = Harness::new().await;
    set_title_script(&h, "cat >/dev/null; echo zq-generated-title-5512");
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::Agent);
    assert_eq!(r.card.title, "zq-generated-title-5512");
    h.finish().await;

    // Fallback: a failing run that printed text to both streams.
    let h = Harness::new().await;
    set_title_script(
        &h,
        "cat >/dev/null; echo zq-run-output-9904; echo zq-run-error-3318 >&2; exit 2",
    );
    let (_, r) = start_with_fallback(&h, body).await;
    assert_eq!(r.title_source, TitleSource::FirstLine);
    h.finish().await;

    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(
        text.contains("note title run finished"),
        "the run was logged: {text}"
    );
    for secret in [
        "zq-secret-note-body",
        "zq-generated-title",
        "zq-run-output",
        "zq-run-error",
    ] {
        assert!(!text.contains(secret), "the log holds {secret}");
    }
}

// ---- a card note moves to its space ---------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_card_note_moves_to_the_top_of_its_space_in_one_transaction_with_its_events() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    let existing = core
        .board_note_create(create(&board.id, "existing", None))
        .await
        .unwrap();
    let note = core
        .card_note_create(CardNoteCreateRequest {
            card_id: card.id.clone(),
            body: "  from the card\n".into(),
        })
        .await
        .unwrap();
    h.clock.advance(5_000).await;
    let edited = core
        .card_note_update(CardNoteUpdateRequest {
            note_id: note.id.clone(),
            body: "  from the card, edited\n".into(),
        })
        .await
        .unwrap();

    settle(&h).await;
    let moved = core
        .card_note_move_to_board(CardNoteMoveToBoardRequest {
            note_id: note.id.clone(),
        })
        .await
        .unwrap();
    assert_ne!(moved.id, note.id, "a new ID");
    assert_eq!(moved.board_id, board.id);
    assert_eq!(moved.body, edited.body);
    assert_eq!(
        (moved.created_at, moved.updated_at),
        (edited.created_at, edited.updated_at)
    );
    assert_eq!(moved.position, 0);
    let notes = list(&h, &board.id).await.unwrap();
    assert_eq!(notes[0].id, moved.id);
    assert_eq!(notes[1].id, existing.id);
    assert_dense(&h, &board.id).await;
    // The card note is gone and the card's count with it.
    assert!(
        core.card_notes_list(CardNotesListRequest {
            card_id: card.id.clone()
        })
        .await
        .unwrap()
        .is_empty()
    );
    let summary = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap()
        .summary;
    assert_eq!(summary.note_count, 0);
    assert_eq!(
        core.card_note_update(CardNoteUpdateRequest {
            note_id: note.id.clone(),
            body: "x".into()
        })
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );

    let evs = events(&h).await;
    assert_eq!(evs.len(), 1, "one sy:data-changed");
    assert_eq!(evs[0].len(), 3);
    assert!(evs[0].iter().any(|c| on(c, DataEntity::Card, &card.id)));
    assert!(
        evs[0]
            .iter()
            .any(|c| on(c, DataEntity::CardNotes, &card.id))
    );
    assert!(
        evs[0]
            .iter()
            .any(|c| on(c, DataEntity::BoardNotes, &board.id))
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_note_stays_when_its_card_or_space_is_archived_or_it_is_gone() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    let note = core
        .card_note_create(CardNoteCreateRequest {
            card_id: card.id.clone(),
            body: "stay".into(),
        })
        .await
        .unwrap();
    let request = || CardNoteMoveToBoardRequest {
        note_id: note.id.clone(),
    };
    assert_eq!(
        core.card_note_move_to_board(CardNoteMoveToBoardRequest {
            note_id: "nope".into()
        })
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    core.card_archive(CardArchiveRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.card_note_move_to_board(request())
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    core.card_unarchive(CardUnarchiveRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    archive(&h, &board).await;
    assert_eq!(
        core.card_note_move_to_board(request())
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert!(list(&h, &board.id).await.unwrap().is_empty());
    assert_eq!(
        core.card_notes_list(CardNotesListRequest {
            card_id: card.id.clone()
        })
        .await
        .unwrap()
        .len(),
        1
    );
    h.finish().await;
}
