//! The session manager with the scripted adapter: lifecycle, timers on the test clock,
//! notifications, notices, resume and restart, cost, the launch guard, quit, the relay.

mod common;

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::{CardNotice, SessionState, StuckReason};

fn code(result: Result<impl std::fmt::Debug, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn started() -> serde_json::Value {
    json!({"type":"sessionStarted","source":"startup"})
}
fn prompt() -> serde_json::Value {
    json!({"type":"promptSubmitted","subagent":false})
}

async fn detail(h: &Harness, id: &str) -> CardDetail {
    h.core()
        .card_get(CardGetRequest { card_id: id.into() })
        .await
        .unwrap()
}

async fn running(h: &Harness, id: &str) {
    assert_eq!(h.machine(id, started()), 204);
    assert_eq!(h.machine(id, prompt()), 204);
    h.events.wait_state(id, SessionState::Running).await;
}

fn statuses(h: &Harness, id: &str) -> Vec<SessionState> {
    h.events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::CardStatus(s) if s.card_id == id => Some(s.status.state),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn lifecycle_draft_to_ended_with_events_in_order() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "Lifecycle").await;
    let result = h.start(&card.id).await;
    assert_eq!(result.status.state, SessionState::Starting);
    assert!(result.warnings.is_empty());
    let now = detail(&h, &card.id).await;
    assert_eq!(now.status.state, SessionState::Starting);
    assert!(now.live_seq > 0);
    assert!(now.has_session && !now.resumable && !now.restartable);
    assert!(now.session_started_at.is_some());

    // Hooks through the real relay server, token registry and session task.
    assert_eq!(h.machine(&card.id, started()), 204);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    assert_eq!(h.machine(&card.id, prompt()), 204);
    h.events.wait_state(&card.id, SessionState::Running).await;
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"permissionRequested","toolName":"Bash","subagent":false})
        ),
        204
    );
    h.events
        .wait_state(&card.id, SessionState::NeedsPermission)
        .await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::NeedsPermission))
        .await;
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"toolStarted","toolName":"Bash","subagent":false})
        ),
        204
    );
    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    h.events
        .wait_for(
            |e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::WaitingForMe),
        )
        .await;
    assert_eq!(h.notifier.shown.lock().unwrap().len(), 2);
    assert_eq!(h.notifier.shown.lock().unwrap()[0].1, "Needs permission");

    h.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    h.events.wait_state(&card.id, SessionState::Ended).await;
    let exited = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id))
        .await;
    let CoreEvent::SessionExited(exited) = exited else {
        unreachable!()
    };
    assert_eq!(exited.outcome, ExitOutcome::Ended);
    assert_eq!(
        exited.exit.stop_requested_by,
        Some(switchyard_state::StopRequester::User)
    );
    assert!(!exited.resumable && exited.restartable);

    // seq is strictly increasing across every event, and the exit follows the final status.
    let all = h.events.all();
    let seqs: Vec<u64> = all
        .iter()
        .map(|e| match e {
            CoreEvent::CardStatus(x) => x.seq,
            CoreEvent::CardNotices(x) => x.seq,
            CoreEvent::CardRemoteControl(x) => x.seq,
            CoreEvent::SessionMetadata(x) => x.seq,
            CoreEvent::SessionExited(x) => x.seq,
            CoreEvent::Notification(x) => x.seq,
            CoreEvent::DataChanged(x) => x.seq,
            CoreEvent::QuitRequested(x) => x.seq,
            CoreEvent::FocusCard(x) => x.seq,
            CoreEvent::KeepAwake(x) => x.seq,
        })
        .collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    let names: Vec<_> = all.iter().map(CoreEvent::name).collect();
    let last_status = names.iter().rposition(|n| *n == "sy:card-status").unwrap();
    let exit_at = names
        .iter()
        .position(|n| *n == "sy:session-exited")
        .unwrap();
    assert!(last_status < exit_at);
    assert_eq!(
        statuses(&h, &card.id),
        vec![
            SessionState::Starting,
            SessionState::WaitingForMe,
            SessionState::Running,
            SessionState::NeedsPermission,
            SessionState::Running,
            SessionState::WaitingForMe,
            // The stop request is a status change of its own (`stopRequestedBy`).
            SessionState::WaitingForMe,
            SessionState::Ended
        ]
    );
    let end = detail(&h, &card.id).await;
    assert_eq!(end.status.state, SessionState::Ended);
    assert!(end.status.exit.is_some());
    assert!(end.restartable && !end.resumable);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_process_that_exits_with_an_error_fails_the_card_and_notifies() {
    let h = Harness::with_script("exit 3").await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "Fails").await;
    h.start(&card.id).await;
    let failed = h.events.wait_state(&card.id, SessionState::Failed).await;
    let CoreEvent::CardStatus(failed) = failed else {
        unreachable!()
    };
    assert_eq!(failed.status.exit.as_ref().unwrap().code, Some(3));
    assert_eq!(failed.cause.source, CauseSource::Process);
    let note = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::Failed))
        .await;
    let CoreEvent::Notification(note) = note else {
        unreachable!()
    };
    assert_eq!(note.body, "Failed (exit 3)");
    assert_eq!(note.title, "Fails");
    assert!(note.shown_by_system);
    let exited = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(_)))
        .await;
    let CoreEvent::SessionExited(exited) = exited else {
        unreachable!()
    };
    assert_eq!(exited.outcome, ExitOutcome::Failed);
    // The card can be started again (a restart).
    let again = h.start(&card.id).await;
    assert_eq!(again.status.state, SessionState::Starting);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn timers_run_on_the_test_clock() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;

    // Start-up notice at 10 s, degraded mode at 60 s.
    let card = h.card(&board, &column, "startup").await;
    h.start(&card.id).await;
    assert_eq!(h.clock.advance(10_000).await, 1);
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardNotices(n) if n.notices.contains(&CardNotice::AnswerPromptInTerminal)))
        .await;
    h.events
        .wait_for(
            |e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::AnswerPrompt),
        )
        .await;
    assert_eq!(
        detail(&h, &card.id).await.status.state,
        SessionState::Starting
    );
    // Advancing for a timer that is not armed fires nothing.
    assert_eq!(h.clock.advance(1_000).await, 0);
    assert_eq!(h.clock.advance(49_000).await, 1);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    let degraded = detail(&h, &card.id).await;
    assert!(degraded.notices.contains(&CardNotice::DegradedMode));
    assert_eq!(degraded.status.mode, SignalMode::Activity);

    // Silence: running with nothing in flight, 5 minutes.
    let silent = h.card(&board, &column, "silent").await;
    h.start(&silent.id).await;
    running(&h, &silent.id).await;
    h.clock.advance(5 * 60_000).await;
    let stuck = h.events.wait_state(&silent.id, SessionState::Stuck).await;
    let CoreEvent::CardStatus(stuck) = stuck else {
        unreachable!()
    };
    assert!(matches!(
        stuck.status.stuck_reason,
        Some(StuckReason::Silence { .. })
    ));
    h.events
        .wait_for(|e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::Stuck && n.body == "Stuck: silent"))
        .await;
    // Any hook ends silence (T48).
    assert_eq!(h.machine(&silent.id, prompt()), 204);
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardStatus(s) if s.card_id == silent.id && s.previous_state == SessionState::Stuck && s.status.state == SessionState::Running))
        .await;

    // Tool timeout: a tool in flight for 15 minutes.
    let tool = h.card(&board, &column, "tool").await;
    h.start(&tool.id).await;
    running(&h, &tool.id).await;
    assert_eq!(
        h.machine(
            &tool.id,
            json!({"type":"toolStarted","toolName":"Bash","subagent":false})
        ),
        204
    );
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardStatus(s) if s.card_id == tool.id && s.status.tool_in_flight.is_some()))
        .await;
    h.clock.advance(15 * 60_000).await;
    let stuck = h.events.wait_state(&tool.id, SessionState::Stuck).await;
    let CoreEvent::CardStatus(stuck) = stuck else {
        unreachable!()
    };
    assert!(matches!(
        stuck.status.stuck_reason,
        Some(StuckReason::ToolTimeout { .. })
    ));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notification_switches_refusals_and_the_focus_heuristic() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    core.settings_update(SettingsUpdateRequest {
        patch: SettingsPatch {
            notifications: Some(NotificationSwitchesPatch {
                waiting_for_me: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    let card = h.card(&board, &column, "n").await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    // Waiting for me is switched off: no system notification and no event.
    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    assert!(h.notifier.shown.lock().unwrap().is_empty());
    assert!(
        !h.events
            .all()
            .iter()
            .any(|e| matches!(e, CoreEvent::Notification(_)))
    );
    // Needs permission is on; the OS refuses it: the event says so.
    *h.notifier.refuse.lock().unwrap() = true;
    assert_eq!(h.machine(&card.id, prompt()), 204);
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"permissionRequested","toolName":"Bash","subagent":false})
        ),
        204
    );
    let note = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::NeedsPermission))
        .await;
    let CoreEvent::Notification(note) = note else {
        unreachable!()
    };
    assert!(!note.shown_by_system);

    // Focus: shown while unfocused, then the window gains focus within 60 s: one `sy:focus-card`.
    core.window_focus_changed(false);
    *h.notifier.refuse.lock().unwrap() = false;
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"toolStarted","toolName":"Bash","subagent":false})
        ),
        204
    );
    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    core.settings_update(SettingsUpdateRequest {
        patch: SettingsPatch {
            notifications: Some(NotificationSwitchesPatch {
                waiting_for_me: Some(true),
                needs_permission: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    assert_eq!(h.machine(&card.id, prompt()), 204);
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"permissionRequested","toolName":"Edit","subagent":false})
        ),
        204
    );
    h.events
        .wait_for(|e| matches!(e, CoreEvent::Notification(n) if n.kind == NotificationKind::NeedsPermission && n.shown_by_system))
        .await;
    core.window_focus_changed(true);
    h.events
        .wait_for(|e| matches!(e, CoreEvent::FocusCard(f) if f.card_id == card.id))
        .await;
    core.window_focus_changed(false);
    core.window_focus_changed(true);
    assert_eq!(
        h.events
            .all()
            .iter()
            .filter(|e| matches!(e, CoreEvent::FocusCard(_)))
            .count(),
        1
    );
    // More than 60 s later it does not fire.
    h.machine(&card.id, prompt());
    h.machine(
        &card.id,
        json!({"type":"permissionRequested","toolName":"Edit","subagent":false}),
    );
    core.window_focus_changed(false);
    h.machine(&card.id, json!({"type":"turnStopped"}));
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    h.clock.advance(61_000).await;
    core.window_focus_changed(true);
    assert_eq!(
        h.events
            .all()
            .iter()
            .filter(|e| matches!(e, CoreEvent::FocusCard(_)))
            .count(),
        1
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_launch_guard_and_error_codes() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let start = |id: &str| {
        core.session_start(SessionStartRequest {
            card_id: id.into(),
            cols: 80,
            rows: 24,
        })
    };
    // Unknown card, bad size, no primary directory.
    assert_eq!(code(start("nope").await), ErrorCode::NotFound);
    let no_dir = core
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: "no dir".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            directories: None,
            repository_ids: None,
        })
        .await
        .unwrap();
    let e = start(&no_dir.id).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    assert!(
        matches!(e.details.as_deref(), Some(ErrorDetails::Validation { field, reason }) if field == "directories" && reason == "noPrimaryDirectory")
    );

    let card = h.card(&board, &column, "guard").await;
    assert_eq!(
        code(
            core.session_start(SessionStartRequest {
                card_id: card.id.clone(),
                cols: 0,
                rows: 24
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.session_start(SessionStartRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 1001
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    // The agent is probed before anything is created.
    *h.adapter.available.lock().unwrap() = false;
    assert_eq!(code(start(&card.id).await), ErrorCode::AgentUnavailable);
    assert!(
        core.session_history(SessionHistoryRequest {
            card_id: card.id.clone()
        })
        .await
        .unwrap()
        .is_empty()
    );
    assert_eq!(detail(&h, &card.id).await.status.state, SessionState::Draft);
    *h.adapter.available.lock().unwrap() = true;
    // A directory that vanished.
    let gone = h.tmp.path().join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    let doomed = h.card_in(&board, &column, "doomed", &gone).await;
    std::fs::remove_dir_all(&gone).unwrap();
    assert_eq!(code(start(&doomed.id).await), ErrorCode::DirectoryNotFound);
    // Not live: stop, write, resize, attach, metadata is null.
    assert_eq!(
        code(
            core.session_stop(SessionStopRequest {
                card_id: card.id.clone()
            })
            .await
        ),
        ErrorCode::SessionNotLive
    );
    assert_eq!(
        code(
            core.session_write(SessionWriteRequest {
                card_id: card.id.clone(),
                data: "aGk=".into()
            })
            .await
        ),
        ErrorCode::SessionNotLive
    );
    assert_eq!(
        code(
            core.session_resize(SessionResizeRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24
            })
            .await
        ),
        ErrorCode::SessionNotLive
    );
    assert_eq!(
        code(
            core.terminal_attach(
                TerminalAttachRequest {
                    card_id: card.id.clone(),
                    cols: 80,
                    rows: 24
                },
                FrameLog::default().sink()
            )
            .await
        ),
        ErrorCode::SessionNotLive
    );
    assert_eq!(
        core.session_metadata(SessionMetadataRequest {
            card_id: card.id.clone()
        })
        .await
        .unwrap(),
        None
    );
    assert_eq!(
        code(
            core.session_metadata(SessionMetadataRequest {
                card_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.session_history(SessionHistoryRequest {
                card_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.session_resume(SessionResumeRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24,
                prompt: None
            })
            .await
        ),
        ErrorCode::InvalidState
    );
    // Live: a second start is refused, resume too; bad base64 and size are invalid arguments.
    h.start(&card.id).await;
    assert_eq!(code(start(&card.id).await), ErrorCode::InvalidState);
    assert_eq!(
        code(
            core.session_resume(SessionResumeRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24,
                prompt: None
            })
            .await
        ),
        ErrorCode::InvalidState
    );
    assert_eq!(
        code(
            core.session_write(SessionWriteRequest {
                card_id: card.id.clone(),
                data: "***".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.session_resize(SessionResizeRequest {
                card_id: card.id.clone(),
                cols: 0,
                rows: 24
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    core.session_resize(SessionResizeRequest {
        card_id: card.id.clone(),
        cols: 100,
        rows: 30,
    })
    .await
    .unwrap();
    // Generic cards without a command cannot start (the card API refuses to create one, so
    // the database is the only way; here the primary check is enough).
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resume_and_restart_follow_session_evidence() {
    let h = Harness::with_script("sleep 60").await;
    let core = h.core();
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "evidence").await;
    core.card_update(CardUpdateRequest {
        card_id: card.id.clone(),
        patch: CardPatch {
            model: Some(Some("opus".into())),
            permission_mode: Some(Some(PermissionMode::Plan)),
            draft_prompt: Some("go".into()),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    let first = h.start(&card.id).await;
    assert!(
        h.adapter
            .last_request
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .starts_with("Fresh { prompt: Some(\"go\") }")
    );
    // Stopped with no evidence: restartable only.
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == first.launch_id))
        .await;
    let ended = detail(&h, &card.id).await;
    assert!(!ended.resumable && ended.restartable);
    assert_eq!(
        code(
            core.session_resume(SessionResumeRequest {
                card_id: card.id.clone(),
                cols: 80,
                rows: 24,
                prompt: None
            })
            .await
        ),
        ErrorCode::NotResumable
    );
    // The draft prompt can still be edited while restartable.
    core.card_update(CardUpdateRequest {
        card_id: card.id.clone(),
        patch: CardPatch {
            draft_prompt: Some("again".into()),
            ..Default::default()
        },
    })
    .await
    .unwrap();

    // A restart: a new session record with a new CLI session ID.
    let second = h.start(&card.id).await;
    assert_ne!(second.session_id, first.session_id);
    assert!(
        h.adapter
            .last_request
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .starts_with("Fresh { prompt: Some(\"again\") }")
    );
    // Evidence: a hook other than SessionEnd. (A lost SessionStart still makes it resumable.)
    assert_eq!(h.hook(&card.id, json!({"evidence":"hook"})), 204);
    // Wait for the handling of the body, not a sleep.
    wait_processed(&h, &card.id, 1).await;
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == second.launch_id))
        .await;
    let ended = detail(&h, &card.id).await;
    assert!(ended.resumable && !ended.restartable);
    let history = core
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].id, second.session_id);
    assert_eq!(
        history[0].cli_session_confirmed_by,
        Some(EvidenceKind::Hook)
    );
    assert_eq!(history[1].cli_session_confirmed_by, None);

    // Resume: the same session, a second launch, the card's model and mode.
    let resumed = core
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: Some("more".into()),
        })
        .await
        .unwrap();
    assert_eq!(resumed.session_id, second.session_id);
    assert_ne!(resumed.launch_id, second.launch_id);
    let request = h.adapter.last_request.lock().unwrap().clone().unwrap();
    assert!(
        request.starts_with("Resume { prompt: Some(\"more\") }"),
        "{request}"
    );
    assert!(
        request.contains("model=Some(\"opus\")") && request.contains("mode=Some(Plan)"),
        "{request}"
    );
    assert_eq!(resumed.status.state, SessionState::Starting);
    // A start is refused while the card is live; once the resume fails without a session start
    // (the CLI refused the ID), the card is resumable and restartable.
    h.adapter.set_script("exit 1");
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == resumed.launch_id))
        .await;
    h.adapter.set_script("exit 1");
    let refused = core
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == refused.launch_id))
        .await;
    let after = detail(&h, &card.id).await;
    assert_eq!(after.status.state, SessionState::Failed);
    assert!(after.resumable && after.restartable);
    let history = core
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(history[0].launches.len(), 3);
    assert_eq!(history[0].launches[2].kind, LaunchRecordKind::Resume);
    h.finish().await;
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
async fn delivery_counts_and_stale_tokens() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "counts").await;
    h.start(&card.id).await;
    assert_eq!(h.core().delivery_counts_for_test(&card.id).processed, 0);
    assert_eq!(h.machine(&card.id, started()), 204);
    assert_eq!(h.hook(&card.id, json!({"not":"a machine event"})), 204);
    wait_processed(&h, &card.id, 2).await;
    // A wrong token is refused with 401 and counted; nothing is processed.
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
            "wrong",
            "{}"
        ),
        401
    );
    assert_eq!(h.core().delivery_counts_for_test(&card.id).rejected, 1);
    assert_eq!(h.core().delivery_counts_for_test(&card.id).processed, 2);
    // A new launch resets `processed`, and the earlier launch's token is stale.
    let old_token = registered.token.clone().unwrap();
    h.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    h.events.wait_state(&card.id, SessionState::Ended).await;
    assert_eq!(
        post(
            registered.endpoint.unwrap(),
            "hook",
            &card.id,
            &old_token,
            "{}"
        ),
        401
    );
    h.start(&card.id).await;
    assert_eq!(h.core().delivery_counts_for_test(&card.id).processed, 0);
    assert_eq!(
        post(
            registered.endpoint.unwrap(),
            "hook",
            &card.id,
            &old_token,
            "{}"
        ),
        401
    );
    assert_eq!(h.core().delivery_counts_for_test(&card.id).rejected, 3);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_working_directory_notice_appears_and_disappears() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let a = h.card(&board, &column, "a").await;
    let b = h.card(&board, &column, "b").await;
    let first = h.start(&a.id).await;
    assert!(first.warnings.is_empty());
    let second = h.start(&b.id).await;
    let shared = |others: &[&str]| CardNotice::SharedWorkingDirectory {
        path: h.work.to_string_lossy().into_owned(),
        other_card_ids: others.iter().map(|s| (*s).to_string()).collect(),
    };
    assert_eq!(second.warnings, vec![shared(&[&a.id])]);
    assert!(detail(&h, &a.id).await.notices.contains(&shared(&[&b.id])));
    // It disappears when the overlap ends.
    h.core()
        .session_stop(SessionStopRequest {
            card_id: b.id.clone(),
        })
        .await
        .unwrap();
    h.events.wait_state(&b.id, SessionState::Ended).await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == b.id))
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !detail(&h, &a.id).await.notices.is_empty() {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::task::yield_now().await;
    }
    assert!(detail(&h, &b.id).await.notices.is_empty());
    // A different directory does not conflict.
    let other_dir = h.tmp.path().join("other");
    std::fs::create_dir_all(&other_dir).unwrap();
    let c = h.card_in(&board, &column, "c", &other_dir).await;
    assert!(h.start(&c.id).await.warnings.is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_untested_cli_version_warns_but_launches() {
    let h = Harness::new().await;
    *h.adapter.version.lock().unwrap() = "3.0.0".to_string();
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "v").await;
    let result = h.start(&card.id).await;
    assert_eq!(
        result.warnings,
        vec![CardNotice::CliVersionUntested {
            found: "3.0.0".into(),
            tested_range: "2.1.273 – 2.1.326".into()
        }]
    );
    let agents = h.core().agents_list().await.unwrap();
    assert!(
        !agents
            .iter()
            .find(|a| a.kind == AgentKind::ClaudeCode)
            .unwrap()
            .version_tested
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn metadata_cost_and_totals_never_sum_across_launches() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "cost").await;
    let first = h.start(&card.id).await;
    assert_eq!(h.hook(&card.id, json!({"evidence":"hook","metadata":{"source":"costState","costUsd":1.5,"final":false,"model":"model-a","cliVersion":"2.1.300"}})), 204);
    wait_processed(&h, &card.id, 1).await;
    let meta = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::SessionMetadata(m) if m.metadata.cost.as_ref().is_some_and(|c| c.usd == 1.5)))
        .await;
    let CoreEvent::SessionMetadata(meta) = meta else {
        unreachable!()
    };
    assert_eq!(meta.metadata.model.as_ref().unwrap().id, "model-a");
    assert_eq!(
        meta.metadata.cost.as_ref().unwrap().source,
        CostSource::CostState
    );
    assert_eq!(meta.metadata.cli_version.as_deref(), Some("2.1.300"));
    // The cost snapshot and the model are in the database.
    let md = core
        .session_metadata(SessionMetadataRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(md.session_id, first.session_id);
    assert_eq!(md.cost.as_ref().unwrap().usd, 1.5);
    assert!(md.started_at.is_some());
    let summary = detail(&h, &card.id).await;
    assert_eq!(summary.cost_usd, Some(1.5));
    assert_eq!(summary.resolved_model.as_ref().unwrap().id, "model-a");
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == first.launch_id))
        .await;

    // Resume: the CLI's figures are cumulative, so the latest replaces the earlier.
    let resumed = core
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap();
    assert_eq!(
        h.hook(
            &card.id,
            json!({"metadata":{"source":"costState","costUsd":2.25,"final":true}})
        ),
        204
    );
    wait_processed(&h, &card.id, 1).await;
    h.events.wait_for(|e| matches!(e, CoreEvent::SessionMetadata(m) if m.metadata.cost.as_ref().is_some_and(|c| c.usd == 2.25))).await;
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == resumed.launch_id))
        .await;
    assert_eq!(detail(&h, &card.id).await.cost_usd, Some(2.25));

    // A restart is a new CLI session: its cost adds to the first's. (A card with session
    // evidence resumes; one without restarts.)
    let other_dir = h.tmp.path().join("other");
    std::fs::create_dir_all(&other_dir).unwrap();
    let plain = h.card_in(&board, &column, "plain", &other_dir).await;
    let one = h.start(&plain.id).await;
    assert_eq!(
        h.hook(
            &plain.id,
            json!({"metadata":{"source":"costState","costUsd":1.0,"final":true}})
        ),
        204
    );
    wait_processed(&h, &plain.id, 1).await;
    core.session_stop(SessionStopRequest {
        card_id: plain.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == one.launch_id))
        .await;
    let two = h.start(&plain.id).await;
    assert_ne!(two.session_id, one.session_id);
    assert_eq!(
        h.hook(
            &plain.id,
            json!({"metadata":{"source":"costState","costUsd":0.5,"final":true,"incomplete":true}})
        ),
        204
    );
    wait_processed(&h, &plain.id, 1).await;
    core.session_stop(SessionStopRequest {
        card_id: plain.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == two.launch_id))
        .await;
    assert_eq!(detail(&h, &plain.id).await.cost_usd, Some(1.5));
    let totals = core
        .costs_totals(CostsTotalsRequest {
            scope: CostScope::Board {
                board_id: board.id.clone(),
            },
        })
        .await
        .unwrap();
    assert_eq!(
        (
            totals.usd,
            totals.card_count,
            totals.cards_with_cost,
            totals.incomplete
        ),
        (3.75, 2, 2, true)
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transcript_model_never_overrides_the_cli_model() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "model").await;
    h.start(&card.id).await;
    h.hook(
        &card.id,
        json!({"metadata":{"source":"transcriptUsage","model":"from-transcript"}}),
    );
    wait_processed(&h, &card.id, 1).await;
    assert_eq!(
        detail(&h, &card.id)
            .await
            .resolved_model
            .as_ref()
            .unwrap()
            .id,
        "from-transcript"
    );
    h.hook(
        &card.id,
        json!({"metadata":{"source":"statusLine","model":"from-status-line"}}),
    );
    wait_processed(&h, &card.id, 2).await;
    h.hook(
        &card.id,
        json!({"metadata":{"source":"transcriptUsage","model":"again-from-transcript"}}),
    );
    wait_processed(&h, &card.id, 3).await;
    assert_eq!(
        detail(&h, &card.id)
            .await
            .resolved_model
            .as_ref()
            .unwrap()
            .id,
        "from-status-line"
    );
    // The adapter's transcript notice becomes a card notice and goes away again.
    h.hook(&card.id, json!({"notice":"transcriptUnavailable"}));
    wait_processed(&h, &card.id, 4).await;
    assert!(
        detail(&h, &card.id)
            .await
            .notices
            .contains(&CardNotice::TranscriptUnavailable)
    );
    h.hook(&card.id, json!({"notice":"transcriptAvailable"}));
    wait_processed(&h, &card.id, 5).await;
    assert!(
        !detail(&h, &card.id)
            .await
            .notices
            .contains(&CardNotice::TranscriptUnavailable)
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_quit_flow() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    // No live session: the wrapper may exit at once.
    assert!(core.request_quit().await);
    core.app_quit(AppQuitRequest { confirmed: false })
        .await
        .unwrap();
    let a = h.card(&board, &column, "a").await;
    let other_dir = h.tmp.path().join("other");
    std::fs::create_dir_all(&other_dir).unwrap();
    let b = h.card_in(&board, &column, "b", &other_dir).await;
    h.start(&a.id).await;
    h.start(&b.id).await;
    assert!(!core.request_quit().await);
    let asked = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::QuitRequested(_)))
        .await;
    let CoreEvent::QuitRequested(asked) = asked else {
        unreachable!()
    };
    assert_eq!(asked.live_session_count, 2);
    let mut ids = vec![a.id.clone(), b.id.clone()];
    ids.sort();
    assert_eq!(asked.card_ids, ids);
    let e = core
        .app_quit(AppQuitRequest { confirmed: false })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ConfirmationRequired);
    match e.details.as_deref() {
        Some(ErrorDetails::Confirmation {
            confirmation,
            live_session_count,
            card_ids,
            ..
        }) => {
            assert_eq!(*confirmation, ConfirmationKind::QuitWithLiveSessions);
            assert_eq!(*live_session_count, Some(2));
            assert_eq!(card_ids.as_deref(), Some(&ids[..]));
        }
        other => panic!("{other:?}"),
    }
    // Confirmed: both are stopped as `appQuit`, and end as `ended`, restartable.
    core.app_quit(AppQuitRequest { confirmed: true })
        .await
        .unwrap();
    for id in [&a.id, &b.id] {
        let end = detail(&h, id).await;
        assert_eq!(end.status.state, SessionState::Ended);
        assert_eq!(
            end.status.exit.as_ref().unwrap().stop_requested_by,
            Some(switchyard_state::StopRequester::AppQuit)
        );
        assert!(end.restartable);
    }
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn signal_only_updates_are_emitted_at_most_every_15_seconds() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "signal").await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    let count = |h: &Harness| {
        h.events
            .all()
            .iter()
            .filter(|e| matches!(e, CoreEvent::CardStatus(s) if s.card_id == card.id))
            .count()
    };
    let before = count(&h);
    // A status line payload changes only `lastSignalAt`.
    for n in 1..=3u64 {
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
                "statusline",
                &card.id,
                registered.token.as_deref().unwrap(),
                "{}"
            ),
            204
        );
        wait_processed(&h, &card.id, 2 + n).await;
    }
    assert_eq!(count(&h), before, "nothing is emitted at once");
    // The state itself did not move; the live record's lastSignalAt did.
    assert!(detail(&h, &card.id).await.status.last_signal_at.is_some());
    // After 15 s the refresh goes out once, carrying the current status.
    h.clock.advance(15_000).await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardStatus(s) if s.card_id == card.id && s.previous_state == s.status.state && s.cause.event == MachineEventType::StatusLine))
        .await;
    assert_eq!(count(&h), before + 1);
    h.clock.advance(20_000).await;
    assert_eq!(
        count(&h),
        before + 1,
        "only while a step changed lastSignalAt since"
    );
    h.finish().await;
}

/// The state the first `SessionStart` of a launch gives: `running` when a prompt was passed
/// (the CLI starts a turn), `waitingForMe` when none was.
async fn state_after_session_start(h: &Harness, card_id: &str) -> SessionState {
    assert_eq!(h.machine(card_id, started()), 204);
    let event = h
        .events
        .wait_for(|e| {
            matches!(e, CoreEvent::CardStatus(s) if s.card_id == card_id
                && !matches!(s.status.state, SessionState::Starting))
        })
        .await;
    match event {
        CoreEvent::CardStatus(s) => s.status.state,
        _ => unreachable!(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whitespace_only_prompt_is_not_a_prompt_on_start_and_on_resume() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    // Control: a real prompt expects a turn.
    let real = h.card(&board, &column, "real").await;
    core.card_update(CardUpdateRequest {
        card_id: real.id.clone(),
        patch: CardPatch {
            draft_prompt: Some("go".into()),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    h.start(&real.id).await;
    assert_eq!(
        state_after_session_start(&h, &real.id).await,
        SessionState::Running
    );

    // Fresh start with a draft that is whitespace only: no prompt passed, no turn expected.
    let blank = h.card(&board, &column, "blank").await;
    core.card_update(CardUpdateRequest {
        card_id: blank.id.clone(),
        patch: CardPatch {
            draft_prompt: Some(" \n\t ".into()),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    let first = h.start(&blank.id).await;
    let request = h.adapter.last_request.lock().unwrap().clone().unwrap();
    assert!(request.starts_with("Fresh { prompt: None }"), "{request}");
    assert_eq!(
        state_after_session_start(&h, &blank.id).await,
        SessionState::WaitingForMe
    );

    // Resume with a whitespace-only prompt: the same rule.
    assert_eq!(h.hook(&blank.id, json!({"evidence":"hook"})), 204);
    core.session_stop(SessionStopRequest {
        card_id: blank.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == first.launch_id))
        .await;
    h.events.clear();
    core.session_resume(SessionResumeRequest {
        card_id: blank.id.clone(),
        cols: 80,
        rows: 24,
        prompt: Some("   ".into()),
    })
    .await
    .unwrap();
    let request = h.adapter.last_request.lock().unwrap().clone().unwrap();
    assert!(request.starts_with("Resume { prompt: None }"), "{request}");
    assert_eq!(
        state_after_session_start(&h, &blank.id).await,
        SessionState::WaitingForMe
    );
    h.finish().await;
}
