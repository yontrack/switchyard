//! The per-session event log and its key allowlist (`schema.md` section 5).

use serde_json::{Map, Value, json};
use switchyard_model::CauseSource;
use switchyard_state::{Disposition, MachineEvent, SessionState, StopRequester, TimerKind};

use super::*;
use crate::events::{EVENT_DETAIL_KEYS, check_detail_keys};
use crate::{NewSessionEvent, StoreError};

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    card_with_session(&mut store, "k1", "s1");
    (dir, store)
}

/// One of every variant of the input alphabet, E1 to E25 (`state-machine.md` section 4), with
/// every optional field present, so each key of the allowlist is exercised.
fn every_event() -> Vec<MachineEvent> {
    vec![
        MachineEvent::Launched {
            resume: true,
            initial_prompt: true,
            hooks_expected: true,
        },
        MachineEvent::SessionStarted {
            source: "resume".into(),
        },
        MachineEvent::PromptSubmitted { subagent: false },
        MachineEvent::ToolStarted {
            tool_use_id: Some("tu1".into()),
            tool_name: "Bash".into(),
            subagent: true,
        },
        MachineEvent::ToolSucceeded {
            tool_use_id: Some("tu1".into()),
            subagent: false,
        },
        MachineEvent::ToolFailed {
            tool_use_id: None,
            is_interrupt: true,
            subagent: false,
        },
        MachineEvent::ToolBatchFinished {
            rejected_calls: 3,
            subagent: false,
        },
        MachineEvent::PermissionRequested {
            tool_name: "Edit".into(),
            subagent: false,
        },
        MachineEvent::PermissionDenied {
            tool_name: "Bash".into(),
            tool_use_id: Some("tu2".into()),
            reason: Some("classifier".into()),
            subagent: false,
        },
        MachineEvent::TurnStopped {
            background_agents: 0,
        },
        MachineEvent::TurnStopped {
            background_agents: 2,
        },
        MachineEvent::TurnFailed {
            error: "rate_limit".into(),
        },
        MachineEvent::IdlePrompt,
        MachineEvent::QuotaAutoResumed,
        MachineEvent::SessionEnded {
            reason: "prompt_input_exit".into(),
        },
        MachineEvent::OtherHook {
            name: "Notification:idle_prompt".into(),
            subagent: false,
        },
        MachineEvent::StatusLine,
        MachineEvent::TranscriptRejected {
            before_run: Some(true),
        },
        MachineEvent::TranscriptInterrupted {
            has_interrupted_message_id: true,
        },
        MachineEvent::TerminalBusy,
        MachineEvent::TerminalQuiet,
        MachineEvent::StopRequested {
            by: StopRequester::AppQuit,
        },
        MachineEvent::ProcessExited {
            code: Some(0),
            signal: None,
        },
        MachineEvent::ProcessLost,
        MachineEvent::TimerFired {
            timer: TimerKind::Silence,
            generation: 7,
        },
        MachineEvent::TranscriptActivity,
    ]
}

fn insert(
    store: &mut Store,
    at: i64,
    event: &MachineEvent,
    before: SessionState,
    after: SessionState,
) -> i64 {
    store
        .session_event_insert(&NewSessionEvent {
            session_id: "s1",
            launch_id: "l-s1",
            at,
            source: CauseSource::Hook,
            event,
            disposition: Disposition::Applied,
            state_before: before,
            state_after: after,
            row_id: Some("T17"),
        })
        .unwrap()
}

#[test]
fn every_machine_event_round_trips_through_a_row() {
    let (_dir, mut store) = seeded();
    let events = every_event();
    // The 25 events of the alphabet, `turnStopped` twice (with and without background agents).
    assert_eq!(events.len(), 26);
    for (i, event) in events.iter().enumerate() {
        insert(
            &mut store,
            i as i64,
            event,
            SessionState::Running,
            SessionState::Running,
        );
    }
    let rows = store.session_events("s1").unwrap();
    assert_eq!(rows.len(), 26);
    for (row, event) in rows.iter().zip(&events) {
        assert_eq!(&row.event, event);
    }
    // Insertion order.
    assert!(rows.windows(2).all(|w| w[0].id < w[1].id));
}

#[test]
fn detail_json_is_the_event_fields_without_the_type_tag_and_uses_only_allowed_keys() {
    let (_dir, mut store) = seeded();
    // A signalled exit carries the one key a clean exit leaves out.
    let mut events = every_event();
    events.push(MachineEvent::ProcessExited {
        code: None,
        signal: Some(15),
    });
    for (i, event) in events.iter().enumerate() {
        insert(
            &mut store,
            i as i64,
            event,
            SessionState::Running,
            SessionState::Running,
        );
    }
    let mut stmt = store
        .conn
        .prepare("SELECT event_type, detail_json FROM session_events ORDER BY id")
        .unwrap();
    let rows: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut seen_keys = std::collections::BTreeSet::new();
    for (event_type, detail) in &rows {
        let value: Value = serde_json::from_str(detail).unwrap();
        let object = value
            .as_object()
            .expect("an object, `{}` for events without fields");
        assert!(
            !object.contains_key("type"),
            "{event_type}: the tag is a column, not a key"
        );
        for key in object.keys() {
            assert!(
                EVENT_DETAIL_KEYS.contains(&key.as_str()),
                "{event_type}: {key}"
            );
            seen_keys.insert(key.clone());
        }
    }
    // The allowlist is exactly what the alphabet can produce: no key is dead, none is missing.
    let allowed: std::collections::BTreeSet<String> =
        EVENT_DETAIL_KEYS.iter().map(|k| k.to_string()).collect();
    assert_eq!(seen_keys, allowed);
    // Events without fields give `{}`.
    let stop: &(String, String) = rows.iter().find(|(t, _)| t == "turnStopped").unwrap();
    assert_eq!(stop.1, "{}");
}

#[test]
fn keys_outside_the_allowlist_are_refused() {
    for key in [
        "prompt",
        "tool_input",
        "toolInput",
        "last_assistant_message",
        "transcript",
        "output",
        "cwd",
    ] {
        let mut detail = Map::new();
        detail.insert(key.into(), json!("secret"));
        let err = check_detail_keys(&detail).unwrap_err();
        assert!(matches!(err, StoreError::Invalid(_)), "{key}");
        // The message names the key, never the value.
        assert!(!err.to_string().contains("secret"));
    }
    assert!(check_detail_keys(&Map::new()).is_ok());
    let mut ok = Map::new();
    for key in EVENT_DETAIL_KEYS {
        ok.insert((*key).into(), json!(1));
    }
    assert!(check_detail_keys(&ok).is_ok());
}

#[test]
fn a_row_with_a_foreign_key_in_its_detail_is_refused_on_read() {
    let (_dir, mut store) = seeded();
    insert(
        &mut store,
        1,
        &MachineEvent::TurnStopped {
            background_agents: 0,
        },
        SessionState::Running,
        SessionState::WaitingForMe,
    );
    store
        .conn
        .execute(
            "INSERT INTO session_events (session_id, launch_id, at, source, event_type, disposition, \
             state_before, state_after, detail_json) \
             VALUES ('s1', 'l-s1', 2, 'hook', 'otherHook', 'applied', 'running', 'running', \
             '{\"name\":\"x\",\"subagent\":false,\"prompt\":\"leaked\"}')",
            [],
        )
        .unwrap();
    let err = store.session_events("s1").unwrap_err();
    assert!(matches!(err, StoreError::Invalid(_)), "{err:?}");
}

#[test]
fn dispositions_sources_and_states_are_stored_as_wire_strings() {
    let (_dir, mut store) = seeded();
    for (disposition, source) in [
        (Disposition::Applied, CauseSource::Hook),
        (Disposition::Ignored, CauseSource::StatusLine),
        (Disposition::Stale, CauseSource::Terminal),
    ] {
        store
            .session_event_insert(&NewSessionEvent {
                session_id: "s1",
                launch_id: "l-s1",
                at: 1,
                source,
                event: &MachineEvent::TerminalBusy,
                disposition,
                state_before: SessionState::NeedsPermission,
                state_after: SessionState::WaitingForMe,
                row_id: None,
            })
            .unwrap();
    }
    let rows = store.session_events("s1").unwrap();
    assert_eq!(rows[1].disposition, Disposition::Ignored);
    assert_eq!(rows[1].source, CauseSource::StatusLine);
    assert_eq!(rows[2].source, CauseSource::Terminal);
    assert_eq!(rows[0].row_id, None);
    assert_eq!(rows[0].state_before, SessionState::NeedsPermission);
    let (source, disposition): (String, String) = store
        .conn
        .query_row(
            "SELECT source, disposition FROM session_events WHERE id = ?1",
            [rows[1].id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (source.as_str(), disposition.as_str()),
        ("statusLine", "ignored")
    );
}

#[test]
fn active_duration_counts_running_needs_permission_and_stuck() {
    use SessionState::*;
    let (_dir, mut store) = seeded();
    let step = |store: &mut Store, at, before, after| {
        insert(store, at, &MachineEvent::StatusLine, before, after);
    };
    assert_eq!(
        store.active_duration_ms("s1", 10_000).unwrap(),
        0,
        "no events"
    );
    step(&mut store, 1_000, Draft, Starting); // starting: not counted
    step(&mut store, 2_000, Starting, Running); // running 2_000..5_000 = 3_000
    step(&mut store, 5_000, Running, NeedsPermission); // 5_000..6_000 = 1_000
    step(&mut store, 6_000, NeedsPermission, Running); // 6_000..8_000 = 2_000
    step(&mut store, 8_000, Running, WaitingForMe); // waiting: not counted
    step(&mut store, 20_000, WaitingForMe, Running);
    step(&mut store, 21_000, Running, Stuck); // 20_000..21_000 = 1_000, stuck open
    // Stuck is still active: counts until `now`.
    assert_eq!(
        store.active_duration_ms("s1", 25_000).unwrap(),
        3_000 + 1_000 + 2_000 + 1_000 + 4_000
    );
    step(&mut store, 30_000, Stuck, Ended); // 21_000..30_000 = 9_000, then closed
    assert_eq!(
        store.active_duration_ms("s1", 99_000).unwrap(),
        3_000 + 1_000 + 2_000 + 1_000 + 9_000
    );
}
