//! Failures inside a session task are contained: a panic ends the session through the state
//! machine (the card is `failed`, the process group is gone, the token is unregistered, the
//! runtime directory is removed, the card can be started again), a panic of the terminal
//! emulator degrades the view only, and a stuck task cannot stop `session_stop` or `app_quit`
//! from ending the process.
//!
//! The faults are injected through `AppCore::inject_fault_for_test` (feature `test-clock`).

mod common;

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use serde_json::json;
use switchyard_app::{CoreEvent, TestFault};
use switchyard_model::*;
use switchyard_state::SessionState;

const PRINT_PID: &str = "echo pid=$$ ready; exec sleep 600";

async fn detail(h: &Harness, id: &str) -> CardDetail {
    h.core()
        .card_get(CardGetRequest { card_id: id.into() })
        .await
        .unwrap()
}

/// A started card, a view attached, and the child's pid read from its output.
async fn started_card(h: &Harness) -> (CardDetail, FrameLog, u32) {
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "fault").await;
    h.start(&card.id).await;
    let log = FrameLog::default();
    h.core()
        .terminal_attach(
            TerminalAttachRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24,
            },
            log.sink(),
        )
        .await
        .unwrap();
    log.wait_for(|_| pid_of(&terminal_text(&log)).is_some())
        .await;
    let pid = pid_of(&terminal_text(&log)).unwrap();
    (card, log, pid)
}

fn runtime_dirs(h: &Harness) -> usize {
    std::fs::read_dir(h.data.join("run")).map_or(0, Iterator::count)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panic_in_the_task_fails_the_card_and_cleans_up() {
    let h = Harness::with_script(PRINT_PID).await;
    let (card, _log, pid) = started_card(&h).await;
    let launch_id = h
        .adapter
        .registered
        .lock()
        .unwrap()
        .get(&card.id)
        .unwrap()
        .launch_id
        .clone()
        .unwrap();
    assert_eq!(runtime_dirs(&h), 1);

    h.core()
        .inject_fault_for_test(&card.id, TestFault::PanicInHandler);
    // Any message makes the task handle (and panic).
    assert_eq!(h.hook(&card.id, json!({"evidence": "hook"})), 204);

    // The machine ends the card: `failed`, with an exit, and the exit event.
    h.events.wait_state(&card.id, SessionState::Failed).await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == launch_id))
        .await;
    let failed = detail(&h, &card.id).await;
    assert_eq!(failed.status.state, SessionState::Failed);
    assert!(
        failed.status.exit.is_some(),
        "exit is set for a failed card"
    );
    // The process is gone, the token is dead, the runtime directory is removed.
    assert!(!alive(pid));
    assert_eq!(runtime_dirs(&h), 0);
    let registered = h
        .adapter
        .registered
        .lock()
        .unwrap()
        .get(&card.id)
        .cloned()
        .unwrap();
    assert_eq!(
        post(
            registered.endpoint.unwrap(),
            "hook",
            &card.id,
            registered.token.as_deref().unwrap(),
            "{}"
        ),
        401
    );
    // The card is not live any more: stop is `sessionNotLive`, and it can be started again.
    assert_eq!(
        h.core()
            .session_stop(SessionStopRequest {
                card_id: card.id.clone()
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::SessionNotLive
    );
    let again = h.start(&card.id).await;
    assert_ne!(again.launch_id, launch_id);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panic_before_ready_fails_the_start_and_the_card() {
    let h = Harness::with_script(PRINT_PID).await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "early").await;
    h.core()
        .inject_fault_for_test(&card.id, TestFault::PanicBeforeReady);
    let error = h
        .core()
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    // The card went through the machine to `failed`; nothing is left behind.
    h.events.wait_state(&card.id, SessionState::Failed).await;
    assert_eq!(runtime_dirs(&h), 0);
    // Not live: a start is possible again (it does not answer `invalidState`).
    let again = h.start(&card.id).await;
    assert_eq!(again.status.state, SessionState::Starting);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panic_of_the_terminal_emulator_degrades_the_view_not_the_session() {
    let h =
        Harness::with_script("read a; echo pid=$$ ready; read x; echo after-$x; exec sleep 600")
            .await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "view").await;
    h.core()
        .inject_fault_for_test(&card.id, TestFault::PanicInScreen);
    h.start(&card.id).await;
    let log = FrameLog::default();
    h.core()
        .terminal_attach(
            TerminalAttachRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24,
            },
            log.sink(),
        )
        .await
        .unwrap();
    // The child prints nothing before it is told to, so every byte arrives after the attach.
    // The first output hits the panicking emulator; the raw bytes still reach the view, the
    // session stays live, and later output (after the input below) arrives too.
    h.core()
        .session_write(SessionWriteRequest {
            card_id: card.id.clone(),
            data: STANDARD.encode(b"a\n"),
        })
        .await
        .unwrap();
    log.wait_for(|_| pid_of(&terminal_text(&log)).is_some())
        .await;
    h.core()
        .session_write(SessionWriteRequest {
            card_id: card.id.clone(),
            data: STANDARD.encode(b"go\n"),
        })
        .await
        .unwrap();
    log.wait_for(|_| terminal_text(&log).contains("after-go"))
        .await;
    let live = detail(&h, &card.id).await;
    assert_eq!(live.status.state, SessionState::Starting, "not failed");
    // A new view gets a snapshot from the reset model, and the session answers commands.
    let second = FrameLog::default();
    h.core()
        .terminal_attach(
            TerminalAttachRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24,
            },
            second.sink(),
        )
        .await
        .unwrap();
    second
        .wait_for(|frames| matches!(frames.first(), Some(TerminalFrame::Snapshot { .. })))
        .await;
    h.finish().await;
}

/// Stalls the task on its next message, using a hook as the trigger.
async fn stalled(h: &Harness, card_id: &str) -> std::sync::mpsc::Sender<()> {
    let (release, hold) = std::sync::mpsc::channel();
    h.core()
        .inject_fault_for_test(card_id, TestFault::Stall(hold));
    assert_eq!(h.hook(card_id, json!({"evidence": "hook"})), 204);
    // A command the stuck task cannot answer proves it is stuck (and is itself bounded).
    let started = Instant::now();
    let resize = h
        .core()
        .session_resize(SessionResizeRequest {
            card_id: card_id.into(),
            cols: 90,
            rows: 30,
        })
        .await;
    assert!(resize.is_err(), "the stalled task cannot answer");
    assert!(started.elapsed() < Duration::from_secs(8));
    release
}

#[tokio::test(flavor = "multi_thread")]
async fn session_stop_ends_the_process_when_the_task_is_stuck() {
    let h = Harness::with_script(PRINT_PID).await;
    let (card, _log, pid) = started_card(&h).await;
    let release = stalled(&h, &card.id).await;
    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(12),
        h.core().session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        }),
    )
    .await
    .expect("session_stop must not hang")
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(8));
    assert!(!alive(pid), "the process group is terminated");
    // Let the task go: it records the exit and ends.
    drop(release);
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id))
        .await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn app_quit_ends_the_process_within_the_limit_when_the_task_is_stuck() {
    let h = Harness::with_script(PRINT_PID).await;
    let (card, _log, pid) = started_card(&h).await;
    let release = stalled(&h, &card.id).await;
    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(12),
        h.core().app_quit(AppQuitRequest { confirmed: true }),
    )
    .await
    .expect("app_quit must not hang")
    .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
    assert!(!alive(pid), "the process group is terminated");
    drop(release);
    drop(h);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_generic_session_ending_leaves_an_empty_working_directory_alone() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let empty = h.tmp.path().join("empty-work");
    std::fs::create_dir_all(&empty).unwrap();
    let sh = std::path::Path::new("/bin/sh");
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
            generic_command: Some(vec![
                sh.to_string_lossy().into_owned(),
                "-c".into(),
                "exit 0".into(),
            ]),
            color: None,
            tag_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: empty.to_string_lossy().into_owned(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
            }]),
            repository_ids: None,
        })
        .await
        .unwrap();
    for _ in 0..2 {
        let started = h.start(&card.id).await;
        h.events
            .wait_for(
                |e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == started.launch_id),
            )
            .await;
        assert!(
            empty.is_dir(),
            "the working directory must survive the session"
        );
    }
    h.finish().await;
}
