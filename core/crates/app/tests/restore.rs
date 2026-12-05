//! Restore after a crash (`processLost`), the event-log replay test of `state-machine.md`
//! section 8 item 5, `seq` under concurrency and snapshot-then-events consistency.

mod common;

use std::collections::HashMap;

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::{
    MachineConfig, MachineInput, SessionMachine, SessionState, SessionStatus, StopRequester,
};
use switchyard_store::Store;

fn started() -> serde_json::Value {
    json!({"type":"sessionStarted","source":"startup"})
}
fn prompt() -> serde_json::Value {
    json!({"type":"promptSubmitted","subagent":false})
}

fn seq_of(e: &CoreEvent) -> u64 {
    match e {
        CoreEvent::CardStatus(x) => x.seq,
        CoreEvent::CardNotices(x) => x.seq,
        CoreEvent::SessionMetadata(x) => x.seq,
        CoreEvent::SessionExited(x) => x.seq,
        CoreEvent::Notification(x) => x.seq,
        CoreEvent::DataChanged(x) => x.seq,
        CoreEvent::QuitRequested(x) => x.seq,
        CoreEvent::FocusCard(x) => x.seq,
        CoreEvent::KeepAwake(x) => x.seq,
    }
}

async fn wait_processed(h: &Harness, card_id: &str, n: u64) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while h.core().delivery_counts_for_test(card_id).processed < n {
        assert!(
            tokio::time::Instant::now() < deadline,
            "bodies were not handled"
        );
        tokio::task::yield_now().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_leaves_live_cards_stopped_by_process_lost_on_the_next_open() {
    let mut h = Harness::new().await;
    let (board, column) = h.board().await;
    let live = h.card(&board, &column, "live").await;
    let other_dir = h.tmp.path().join("other");
    std::fs::create_dir_all(&other_dir).unwrap();
    let evidence = h.card_in(&board, &column, "evidence", &other_dir).await;
    let draft = h.card(&board, &column, "draft").await;
    let first = h.start(&live.id).await;
    h.machine(&live.id, started());
    h.machine(&live.id, prompt());
    h.events.wait_state(&live.id, SessionState::Running).await;
    let second = h.start(&evidence.id).await;
    h.hook(&evidence.id, json!({"evidence":"hook"}));
    wait_processed(&h, &evidence.id, 1).await;

    h.crash_and_reopen().await;
    // The persisted status of a live card is replaced by `processLost` (T29).
    let after = h
        .core()
        .card_get(CardGetRequest {
            card_id: live.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(after.status.state, SessionState::Stopped);
    let exit = after
        .status
        .exit
        .clone()
        .expect("exit is present after processLost (errata 12)");
    assert_eq!((exit.code, exit.signal), (None, None));
    assert_eq!(exit.session_end_reason.as_deref(), Some("appExited"));
    assert!(after.restartable && !after.resumable);
    // The card with evidence is resumable.
    let resumable = h
        .core()
        .card_get(CardGetRequest {
            card_id: evidence.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(resumable.status.state, SessionState::Stopped);
    assert!(resumable.resumable);
    // A draft stays a draft.
    let d = h
        .core()
        .card_get(CardGetRequest {
            card_id: draft.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(d.status.state, SessionState::Draft);
    assert_eq!(d.live_seq, 0);
    // The relaunch emitted the status change and the exit, with seq starting at 1.
    let events = h.events.all();
    assert_eq!(seq_of(&events[0]), 1);
    assert!(events.iter().any(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == first.launch_id && x.outcome == ExitOutcome::Ended)));
    assert!(events.iter().any(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == second.launch_id && x.resumable)));
    // The launch rows are finished in the database.
    let history = h
        .core()
        .session_history(SessionHistoryRequest {
            card_id: live.id.clone(),
        })
        .await
        .unwrap();
    assert!(history[0].launches[0].exited_at.is_some());
    assert_eq!(
        history[0].launches[0]
            .exit
            .as_ref()
            .unwrap()
            .session_end_reason
            .as_deref(),
        Some("appExited")
    );
    // The card can be started again.
    h.start(&live.id).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clean_quit_then_relaunch_keeps_the_stopped_status_and_the_settings() {
    let mut h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "quit").await;
    h.start(&card.id).await;
    h.core()
        .app_quit(AppQuitRequest { confirmed: true })
        .await
        .unwrap();
    let core = h.core.take().unwrap();
    drop(core);
    h.open().await;
    let after = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(after.status.state, SessionState::Stopped);
    assert_eq!(
        after.status.exit.as_ref().unwrap().stop_requested_by,
        Some(StopRequester::AppQuit)
    );
    // The app started: the database file is private and stale runtime directories are gone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(h.data.join("switchyard.sqlite3"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    assert!(
        !h.data
            .join("run")
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
    );
    h.finish().await;
}

/// The replay recipe of `state-machine.md` section 8 item 5.
fn replay(store: &Store, card_id: &str, created_at: i64, config: MachineConfig) -> SessionStatus {
    let mut rows = Vec::new();
    for session in store.sessions_for_card(card_id).unwrap() {
        rows.extend(store.session_events(&session.id).unwrap());
    }
    rows.sort_by_key(|r| r.id);
    let mut machine = SessionMachine::new_draft(created_at, config);
    for row in rows {
        machine.step(MachineInput {
            at: row.at,
            event: row.event,
        });
    }
    machine.status()
}

fn without_signal(mut status: SessionStatus) -> SessionStatus {
    status.last_signal_at = None;
    status
}

#[tokio::test(flavor = "multi_thread")]
async fn replaying_the_event_log_reproduces_the_persisted_status() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "replay").await;
    let created_at = card.created_at;
    let mut expected = Vec::new();

    // Session 1: hooks, a tool, a permission request, timers, a stop. No evidence, so the card
    // restarts into session 2.
    let first = h.start(&card.id).await;
    h.clock.advance(10_000).await; // start-up notice
    for event in [
        started(),
        prompt(),
        json!({"type":"toolStarted","toolName":"Bash","subagent":false}),
        json!({"type":"toolFailed","isInterrupt":false,"subagent":false}),
        json!({"type":"permissionRequested","toolName":"Edit","subagent":false}),
        json!({"type":"permissionDenied","toolName":"Edit","reason":"no","subagent":false}),
        prompt(),
    ] {
        assert_eq!(h.machine(&card.id, event), 204);
    }
    wait_processed(&h, &card.id, 7).await;
    h.clock.advance(5 * 60_000).await; // silence
    h.events.wait_state(&card.id, SessionState::Stuck).await;
    h.machine(&card.id, json!({"type":"turnStopped"}));
    wait_processed(&h, &card.id, 8).await;
    h.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == first.launch_id))
        .await;
    expected.push(first.session_id.clone());

    // Session 2 (a restart): start-up notice, degraded mode, then a failure of the process.
    h.adapter.set_script("sleep 1; exit 2");
    let second = h.start(&card.id).await;
    h.clock.advance(60_000).await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == second.launch_id))
        .await;
    expected.push(second.session_id.clone());

    let ended = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert!(ended.status.state.is_inactive_for_test());

    // The log, replayed through a fresh machine, equals the persisted status without `lastSignalAt`.
    let store = Store::open(&h.data.join("switchyard.sqlite3")).unwrap();
    let row = store.card_get(&card.id).unwrap().unwrap();
    let replayed = replay(&store, &card.id, created_at, MachineConfig::default());
    assert_eq!(without_signal(replayed), without_signal(row.status.clone()));
    assert_eq!(
        without_signal(row.status),
        without_signal(ended.status.clone())
    );
    // Both sessions contributed rows.
    for id in expected {
        assert!(!store.session_events(&id).unwrap().is_empty());
    }
    h.finish().await;
}

trait StateExt {
    fn is_inactive_for_test(&self) -> bool;
}
impl StateExt for SessionState {
    fn is_inactive_for_test(&self) -> bool {
        matches!(
            self,
            SessionState::Ended | SessionState::Stopped | SessionState::Failed
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn seq_is_strictly_increasing_and_reads_are_never_older_than_applied_events() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let mut ids = Vec::new();
    for n in 0..4 {
        let dir = h.tmp.path().join(format!("d{n}"));
        std::fs::create_dir_all(&dir).unwrap();
        let card = h.card_in(&board, &column, &format!("c{n}"), &dir).await;
        h.start(&card.id).await;
        h.machine(&card.id, started());
        ids.push(card.id.clone());
    }

    // Rounds: every card gets one event posted from its own blocking thread while this task
    // reads the board, so every read overlaps events being applied. The number of reads is
    // fixed (one per round), so the check does not depend on scheduling.
    let endpoints: HashMap<String, Registered> = h.adapter.registered.lock().unwrap().clone();
    let mut reads: Vec<(u64, Vec<CardSummary>)> = Vec::new();
    for n in 0..60 {
        let mut posts = Vec::new();
        for id in &ids {
            let reg = endpoints[id].clone();
            let id = id.clone();
            posts.push(tokio::task::spawn_blocking(move || {
                let event = if n % 2 == 0 {
                    json!({"machine": {"type":"promptSubmitted","subagent":false}})
                } else {
                    json!({"machine": {"type":"turnStopped"}})
                };
                post(
                    reg.endpoint.unwrap(),
                    "hook",
                    &id,
                    reg.token.as_deref().unwrap(),
                    &event.to_string(),
                )
            }));
        }
        let view = core
            .board_get(BoardGetRequest {
                board_id: board.id.clone(),
                include_archived: None,
            })
            .await
            .unwrap();
        reads.push((view.seq, view.cards));
        for post in posts {
            assert_eq!(post.await.unwrap(), 204);
        }
    }
    for id in &ids {
        wait_processed(&h, id, 61).await;
        let view = core
            .board_get(BoardGetRequest {
                board_id: board.id.clone(),
                include_archived: None,
            })
            .await
            .unwrap();
        reads.push((view.seq, view.cards));
    }

    // Every event has been enqueued; wait for the emitter to deliver the last one.
    let last = core.app_snapshot().await.unwrap().seq;
    h.events.wait_for(|e| seq_of(e) == last).await;
    let events = h.events.all();
    let seqs: Vec<u64> = events.iter().map(seq_of).collect();
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "seq must increase in delivery order"
    );
    assert_eq!(seqs[0], 1);

    // Snapshot-then-events: a read at seq S shows each card in the state of (or after) the last
    // status event of that card with seq <= S, and its liveSeq is not older than that event.
    let status_events: Vec<&CardStatusEvent> = events
        .iter()
        .filter_map(|e| match e {
            CoreEvent::CardStatus(s) => Some(s),
            _ => None,
        })
        .collect();
    assert!(reads.len() >= 60);
    for (seq, cards) in &reads {
        for card in cards {
            let latest = status_events
                .iter()
                .filter(|s| s.card_id == card.id && s.seq <= *seq)
                .max_by_key(|s| s.seq);
            if let Some(event) = latest {
                assert!(
                    card.live_seq >= event.seq,
                    "a read at seq {seq} shows liveSeq {} older than applied event {}",
                    card.live_seq,
                    event.seq
                );
                if card.live_seq == event.seq {
                    assert_eq!(card.status.state, event.status.state);
                }
            }
            // And whatever liveSeq says, the state is the state of the event with that seq.
            if let Some(event) = status_events
                .iter()
                .find(|s| s.card_id == card.id && s.seq == card.live_seq)
            {
                assert_eq!(card.status.state, event.status.state);
            }
        }
    }
    h.finish().await;
}
