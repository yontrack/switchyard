//! The terminal channel (`events.md` section 4) against a real `sh` in a real pseudo-terminal:
//! snapshot first, strictly increasing frame `seq`, input, resize, replacement, acks and the
//! lag resync, the exit frames, and terminal queries answered with no view attached.
#![cfg(unix)]

mod common;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::SessionState;

fn write_req(card: &str, text: &str) -> SessionWriteRequest {
    SessionWriteRequest {
        card_id: card.into(),
        data: STANDARD.encode(text.as_bytes()),
    }
}

fn attach_req(card: &str, cols: u32, rows: u32) -> TerminalAttachRequest {
    TerminalAttachRequest {
        card_id: card.into(),
        cols,
        rows,
    }
}

fn seqs(frames: &[TerminalFrame]) -> Vec<u64> {
    frames
        .iter()
        .map(|f| match f {
            TerminalFrame::Snapshot { seq, .. }
            | TerminalFrame::Output { seq, .. }
            | TerminalFrame::Resized { seq, .. }
            | TerminalFrame::Exited { seq, .. }
            | TerminalFrame::Detached { seq, .. } => *seq,
        })
        .collect()
}

fn snapshot_text(frames: &[TerminalFrame]) -> String {
    let mut text = String::new();
    for f in frames {
        if let TerminalFrame::Snapshot { data, .. } = f {
            text.push_str(&String::from_utf8_lossy(&STANDARD.decode(data).unwrap()));
        }
    }
    text
}

async fn live_card(h: &Harness, name: &str) -> CardDetail {
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, name).await;
    h.start(&card.id).await;
    card
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_snapshot_then_output_input_and_detach() {
    let h = Harness::with_script("read x; printf 'got:%s\\n' \"$x\"; sleep 60").await;
    let core = h.core();
    let card = live_card(&h, "term").await;
    let log = FrameLog::default();
    let attached = core
        .terminal_attach(attach_req(&card.id, 100, 30), log.sink())
        .await
        .unwrap();
    assert!(!attached.attachment_id.is_empty());
    // The first frame is a snapshot at the attached size; seq starts at 1.
    let frames = log.frames();
    assert!(matches!(
        frames[0],
        TerminalFrame::Snapshot {
            seq: 1,
            cols: 100,
            rows: 30,
            ..
        }
    ));
    // Input goes through `session_write`; the output frames carry the echo and the answer.
    core.session_write(write_req(&card.id, "hi\n"))
        .await
        .unwrap();
    log.wait_for(|f| {
        let text: String = f
            .iter()
            .filter_map(|x| match x {
                TerminalFrame::Output { data, .. } => STANDARD.decode(data).ok(),
                _ => None,
            })
            .flatten()
            .map(char::from)
            .collect();
        text.contains("got:hi")
    })
    .await;
    let s = seqs(&log.frames());
    assert_eq!(
        s,
        (1..=s.len() as u64).collect::<Vec<_>>(),
        "strictly increasing by one"
    );
    // Acknowledge everything; unknown attachments are `notFound`.
    core.terminal_ack(TerminalAckRequest {
        attachment_id: attached.attachment_id.clone(),
        seq: *s.last().unwrap(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.terminal_ack(TerminalAckRequest {
            attachment_id: "nope".into(),
            seq: 1
        })
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    // Detach: a `detached` frame, the session keeps running, and detach is idempotent.
    core.terminal_detach(TerminalDetachRequest {
        attachment_id: attached.attachment_id.clone(),
    })
    .await
    .unwrap();
    log.wait_for(|f| {
        matches!(
            f.last(),
            Some(TerminalFrame::Detached {
                reason: DetachReason::Requested,
                ..
            })
        )
    })
    .await;
    core.terminal_detach(TerminalDetachRequest {
        attachment_id: attached.attachment_id.clone(),
    })
    .await
    .unwrap();
    core.terminal_detach(TerminalDetachRequest {
        attachment_id: "never-existed".into(),
    })
    .await
    .unwrap();
    assert!(
        h.events
            .all()
            .iter()
            .all(|e| !matches!(e, CoreEvent::SessionExited(_)))
    );
    // Re-attach: the snapshot reproduces what was on screen.
    let again = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 100, 30), again.sink())
        .await
        .unwrap();
    assert!(snapshot_text(&again.frames()).contains("got:hi"));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_attach_replaces_the_first() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "replace").await;
    let first = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), first.sink())
        .await
        .unwrap();
    let second = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 90, 25), second.sink())
        .await
        .unwrap();
    first
        .wait_for(|f| {
            matches!(
                f.last(),
                Some(TerminalFrame::Detached {
                    reason: DetachReason::Replaced,
                    ..
                })
            )
        })
        .await;
    assert!(matches!(
        second.frames()[0],
        TerminalFrame::Snapshot {
            seq: 1,
            cols: 90,
            rows: 25,
            ..
        }
    ));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resize_resizes_the_pty_and_sends_a_frame() {
    let h = Harness::with_script("read x; stty size; sleep 60").await;
    let core = h.core();
    let card = live_card(&h, "resize").await;
    let log = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    core.session_resize(SessionResizeRequest {
        card_id: card.id.clone(),
        cols: 100,
        rows: 30,
    })
    .await
    .unwrap();
    log.wait_for(|f| {
        f.iter().any(|x| {
            matches!(
                x,
                TerminalFrame::Resized {
                    cols: 100,
                    rows: 30,
                    ..
                }
            )
        })
    })
    .await;
    core.session_write(write_req(&card.id, "\n")).await.unwrap();
    log.wait_for(|_| log.output_text().contains("30 100")).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_exit_frame_is_last_after_the_output() {
    let h = Harness::with_script("read x; printf bye").await;
    let core = h.core();
    let card = live_card(&h, "exit").await;
    let log = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    core.session_write(write_req(&card.id, "\n")).await.unwrap();
    log.wait_for(|f| matches!(f.last(), Some(TerminalFrame::Exited { .. })))
        .await;
    let frames = log.frames();
    assert!(log.output_text().contains("bye"));
    let TerminalFrame::Exited { exit, .. } = frames.last().unwrap() else {
        unreachable!()
    };
    assert_eq!(exit.code, Some(0));
    assert_eq!(
        frames
            .iter()
            .filter(|f| matches!(f, TerminalFrame::Exited { .. }))
            .count(),
        1
    );
    // The attachment is closed.
    assert_eq!(
        core.terminal_attach(attach_req(&card.id, 80, 24), FrameLog::default().sink())
            .await
            .unwrap_err()
            .code,
        ErrorCode::SessionNotLive
    );
    h.events.wait_state(&card.id, SessionState::Ended).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_that_never_acknowledges_gets_a_resync_snapshot_after_it_catches_up() {
    // 3 MB of output, then waits for a second line and prints a marker.
    let h = Harness::with_script(
        "read x; head -c 3000000 /dev/zero | tr '\\0' x; echo; read y; printf AFTER; sleep 60",
    )
    .await;
    let core = h.core();
    let card = live_card(&h, "lag").await;
    let log = FrameLog::default();
    let attached = core
        .terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    core.session_write(write_req(&card.id, "\n")).await.unwrap();
    let bytes = |f: &[TerminalFrame]| -> usize {
        f.iter()
            .map(|x| match x {
                TerminalFrame::Output { data, .. } => STANDARD.decode(data).unwrap().len(),
                _ => 0,
            })
            .sum()
    };
    // Past the 2 MiB limit the core stops sending: the view has seen more than 2 MiB and
    // fewer than the whole 3 MB (64 KiB frames, one more may land after the limit).
    log.wait_for(|f| bytes(f) > 2 * 1024 * 1024).await;
    let sent = bytes(&log.frames());
    assert!(sent <= 2 * 1024 * 1024 + 64 * 1024, "{sent}");
    let last_seq = *seqs(&log.frames()).last().unwrap();
    // Acknowledge everything sent: a fresh snapshot arrives, then output resumes.
    core.terminal_ack(TerminalAckRequest {
        attachment_id: attached.attachment_id.clone(),
        seq: last_seq,
    })
    .await
    .unwrap();
    log.wait_for(|f| {
        f.iter()
            .filter(|x| matches!(x, TerminalFrame::Snapshot { .. }))
            .count()
            == 2
    })
    .await;
    let frames = log.frames();
    let resync = frames
        .iter()
        .rposition(|x| matches!(x, TerminalFrame::Snapshot { .. }))
        .unwrap();
    assert!(snapshot_text(&frames[resync..=resync]).contains('x'));
    // The model kept up while the view lagged: output resumes after the snapshot.
    core.session_write(write_req(&card.id, "\n")).await.unwrap();
    log.wait_for(|_| frames_text_after(&log, resync).contains("AFTER"))
        .await;
    h.finish().await;
}

fn frames_text_after(log: &FrameLog, index: usize) -> String {
    let mut bytes = Vec::new();
    for f in log.frames().into_iter().skip(index + 1) {
        if let TerminalFrame::Output { data, .. } = f {
            bytes.extend(STANDARD.decode(data).unwrap());
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lagging_view_gets_the_final_screen_before_the_exit_frame() {
    let h =
        Harness::with_script("read x; head -c 3000000 /dev/zero | tr '\\0' x; printf '\\nFINAL'")
            .await;
    let core = h.core();
    let card = live_card(&h, "lag-exit").await;
    let log = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    core.session_write(write_req(&card.id, "\n")).await.unwrap();
    log.wait_for(|f| matches!(f.last(), Some(TerminalFrame::Exited { .. })))
        .await;
    let frames = log.frames();
    let n = frames.len();
    assert!(
        matches!(frames[n - 2], TerminalFrame::Snapshot { .. }),
        "a snapshot precedes exited"
    );
    assert!(snapshot_text(&frames[n - 2..n - 1]).contains("FINAL"));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_queries_are_answered_only_when_no_view_is_attached() {
    // The child waits for a file, asks for device attributes and the cursor position, reads
    // the answers (raw mode, exact byte counts) and prints them.
    let script = "while [ ! -e go ]; do sleep 0.02; done; stty raw -echo opost onlcr; \
                  printf '\\033[c'; dd bs=1 count=7 2>/dev/null | od -An -c; \
                  printf 'ab\\033[6n'; dd bs=1 count=6 2>/dev/null | od -An -c; touch done; sleep 60";
    let h = Harness::with_script(script).await;
    let core = h.core();
    let card = live_card(&h, "queries").await;
    // No view is attached while the child asks; it tells us (a file) when it has read both answers.
    std::fs::write(h.work.join("go"), b"").unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    while !h.work.join("done").exists() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the child never got its answers"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    // Attaching now, the snapshot carries what the child printed: both answers.
    let log = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    let text = snapshot_text(&log.frames());
    assert!(text.contains("033   [   ?   1   ;   2   c"), "{text:?}");
    // The cursor report names the row where "ab" sits on the screen, column 3.
    let row = text
        .split("\u{1b}[")
        .filter_map(|part| part.split_once(";1Hab").map(|(row, _)| row.to_string()))
        .next()
        .unwrap_or_else(|| panic!("no `ab` in {text:?}"));
    assert!(
        text.contains(&format!("033   [   {row}   ;   3   R")),
        "{text:?}"
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_sink_drops_the_attachment_and_the_session_keeps_running() {
    let h = Harness::with_script("while true; do read x; echo \"echo:$x\"; done").await;
    let core = h.core();
    let card = live_card(&h, "closed").await;
    let log = FrameLog::default();
    let attached = core
        .terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    log.close();
    core.session_write(write_req(&card.id, "one\n"))
        .await
        .unwrap();
    // The failed send drops the attachment: acks for it are `notFound` from then on.
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let r = core
            .terminal_ack(TerminalAckRequest {
                attachment_id: attached.attachment_id.clone(),
                seq: 1,
            })
            .await;
        if r.is_err() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the attachment was not dropped"
        );
        tokio::task::yield_now().await;
    }
    // No `detached` frame was sent, and a new attach works on the same running session.
    assert!(
        !log.frames()
            .iter()
            .any(|f| matches!(f, TerminalFrame::Detached { .. }))
    );
    let fresh = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), fresh.sink())
        .await
        .unwrap();
    core.session_write(write_req(&card.id, "two\n"))
        .await
        .unwrap();
    fresh
        .wait_for(|_| fresh.output_text().contains("echo:two"))
        .await;
    assert_eq!(
        h.core()
            .card_get(CardGetRequest {
                card_id: card.id.clone()
            })
            .await
            .unwrap()
            .status
            .state,
        SessionState::Starting
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn output_is_batched_not_sent_byte_by_byte() {
    let h = Harness::with_script(
        "read x; i=0; while [ $i -lt 500 ]; do printf 'line %d\\n' $i; i=$((i+1)); done; sleep 60",
    )
    .await;
    let core = h.core();
    let card = live_card(&h, "batch").await;
    let log = FrameLog::default();
    core.terminal_attach(attach_req(&card.id, 80, 24), log.sink())
        .await
        .unwrap();
    core.session_write(write_req(&card.id, "\n")).await.unwrap();
    log.wait_for(|_| log.output_text().contains("line 499"))
        .await;
    let outputs = log
        .frames()
        .iter()
        .filter(|f| matches!(f, TerminalFrame::Output { .. }))
        .count();
    let text = log.output_text();
    assert!(text.contains("line 0") && text.contains("line 250"));
    assert!(outputs < 400, "{outputs} output frames for 500 lines");
    h.finish().await;
}
