//! A child that stops reading its terminal must not stall the session task or the commands
//! that wait for it: `session_write` is bounded and never blocks, the task keeps handling
//! hooks and resizes, and `session_stop` and `app_quit` end the process.
//!
//! Uses only the public API, so it also runs against the code before the writer thread existed.

mod common;

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::SessionState;

/// Puts the terminal in raw mode (so the line discipline stops accepting input once its small
/// queue is full), prints its pid, and never reads.
const DEAF: &str = "stty raw -echo; echo pid=$$ ready; exec sleep 600";

/// A started card running [`DEAF`], with a view attached, and the child's pid.
async fn deaf_card(h: &Harness) -> (CardDetail, FrameLog, u32) {
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "deaf").await;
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

fn write_request(card_id: &str, bytes: &[u8]) -> SessionWriteRequest {
    SessionWriteRequest {
        card_id: card_id.into(),
        data: STANDARD.encode(bytes),
    }
}

/// Fills the terminal input until the core refuses more. Every call must return at once.
async fn flood(h: &Harness, card_id: &str) -> ErrorCode {
    let chunk = vec![b'x'; 64 * 1024];
    for _ in 0..400 {
        let started = Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            h.core().session_write(write_request(card_id, &chunk)),
        )
        .await
        .expect("session_write must never block");
        assert!(started.elapsed() < Duration::from_secs(2));
        if let Err(error) = result {
            return error.code;
        }
    }
    panic!("the input queue never filled: it is not bounded");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_never_reads_gets_a_bounded_queue_and_the_task_stays_responsive() {
    let h = Harness::with_script(DEAF).await;
    let (card, _log, pid) = deaf_card(&h).await;

    // The input queue is bounded: a clear refusal, not a block and not unbounded memory.
    assert_eq!(flood(&h, &card.id).await, ErrorCode::InvalidState);

    // The task did not stop: it still answers commands and handles hooks.
    tokio::time::timeout(
        Duration::from_secs(5),
        h.core().session_resize(SessionResizeRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
        }),
    )
    .await
    .expect("the task must answer a resize")
    .unwrap();
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"sessionStarted","source":"startup"})
        ),
        204
    );
    assert_eq!(
        h.machine(&card.id, json!({"type":"promptSubmitted","subagent":false})),
        204
    );
    tokio::time::timeout(WAIT, h.events.wait_state(&card.id, SessionState::Running))
        .await
        .expect("the task must handle hooks");

    // Stop ends the process although it is blocked on a full terminal.
    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(10),
        h.core().session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        }),
    )
    .await
    .expect("session_stop must not hang")
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(8));
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id))
        .await;
    assert!(!alive(pid), "the process must be gone");
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn quit_ends_a_child_that_never_reads_within_the_limit() {
    let h = Harness::with_script(DEAF).await;
    let (card, _log, pid) = deaf_card(&h).await;
    assert_eq!(flood(&h, &card.id).await, ErrorCode::InvalidState);

    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(12),
        h.core().app_quit(AppQuitRequest { confirmed: true }),
    )
    .await
    .expect("app_quit must not hang")
    .unwrap();
    // `commands.md` section 4.1: 6 s in total (a little more only for the final kill).
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
    assert!(!alive(pid), "the process must be gone");
    drop(h);
}
