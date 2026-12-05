//! Sessions through the real IPC path with the fake CLI and the real relay: events, the terminal
//! channel, a full session and the quit flow. See `common/mod.rs` for the runtime's limits.

mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use switchyard_model::*;

fn b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// An event payload deserialises as its contract type and re-serialises to the same JSON: no
/// missing, extra or renamed field.
fn assert_shape<T: DeserializeOwned + serde::Serialize>(name: &str, payload: &Value) {
    let typed: T = serde_json::from_value(payload.clone())
        .unwrap_or_else(|e| panic!("{name}: not the contract payload ({e}): {payload}"));
    assert_eq!(&serde_json::to_value(typed).unwrap(), payload, "{name}");
}

fn assert_event_shape(name: &str, payload: &Value) {
    match name {
        "sy:card-status" => assert_shape::<CardStatusEvent>(name, payload),
        "sy:card-notices" => assert_shape::<CardNoticesEvent>(name, payload),
        "sy:card-remote-control" => assert_shape::<CardRemoteControlEvent>(name, payload),
        "sy:session-metadata" => assert_shape::<SessionMetadataEvent>(name, payload),
        "sy:session-exited" => assert_shape::<SessionExitedEvent>(name, payload),
        "sy:notification" => assert_shape::<NotificationEvent>(name, payload),
        "sy:focus-card" => assert_shape::<FocusCardEvent>(name, payload),
        "sy:data-changed" => assert_shape::<DataChangedEvent>(name, payload),
        "sy:quit-requested" => assert_shape::<QuitRequestedEvent>(name, payload),
        other => panic!("unknown event {other}"),
    }
}

fn count_state(log: &[(String, Value)], card: &str, state: &str) -> usize {
    log.iter()
        .filter(|(n, v)| {
            n == "sy:card-status" && v["cardId"] == card && v["status"]["state"] == state
        })
        .count()
}

/// Waits until the happy-path card is waiting for the second time, which is where the fake
/// waits for `/exit`.
fn wait_second_wait(h: &mut Harness, card: &str) {
    let id = card.to_owned();
    h.wait_for("the second waitingForMe", WAIT, move |log, _| {
        count_state(log, &id, "waitingForMe") >= 2
    });
}

fn wait_exited(h: &mut Harness, card: &str, launches: usize) {
    let id = card.to_owned();
    h.wait_for("sy:session-exited", WAIT, move |log, _| {
        log.iter()
            .filter(|(n, v)| n == "sy:session-exited" && v["cardId"] == id.as_str())
            .count()
            >= launches
    });
}

#[test]
fn a_full_session_through_ipc() {
    let mut h = Harness::new();
    let snapshot = h.ok0("app_snapshot");
    assert!(snapshot["seq"].is_u64());
    let agents = h.ok0("agents_list");
    assert!(
        agents
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "claudeCode"),
        "{agents}"
    );

    let (card, _work) = h.card_with_draft("@scenario happy-path");
    // The window is not focused while the card works, so its notification is a system one.
    switchyard_lib::on_focus_changed(&h.handle, false);
    let started = h.ok(
        "session_start",
        json!({ "cardId": card, "cols": 100, "rows": 30 }),
    );
    assert_eq!(started["status"]["state"], "starting");
    let session_id = started["sessionId"].as_str().unwrap().to_owned();

    // Started cards are visible as running, then waiting; the card DTO agrees.
    h.wait_state(&card, "running");
    wait_second_wait(&mut h, &card);
    let detail = h.ok("card_get", json!({ "cardId": card }));
    assert_eq!(detail["status"]["state"], "waitingForMe");
    assert_eq!(detail["resumable"], false, "a live card is not resumable");

    // The user comes back to the window: the card of the last notification is focused, once.
    switchyard_lib::on_focus_changed(&h.handle, true);
    h.wait_for("sy:focus-card", WAIT, |log, _| {
        log.iter().any(|(n, _)| n == "sy:focus-card")
    });
    let focus = h.events("sy:focus-card")[0].clone();
    assert_eq!(focus["cardId"], card.as_str());
    assert_eq!(focus["reason"], "notificationActivated");

    // Answer the CLI as a user would: /exit, as base64 bytes from the terminal.
    h.ok(
        "session_write",
        json!({ "cardId": card, "data": b64(b"/exit\r") }),
    );
    h.wait_state(&card, "ended");
    wait_exited(&mut h, &card, 1);

    let detail = h.ok("card_get", json!({ "cardId": card }));
    assert_eq!(detail["status"]["state"], "ended");
    assert_eq!(detail["resumable"], true);
    assert_eq!(detail["restartable"], false);
    let history = h.ok("session_history", json!({ "cardId": card }));
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["id"], session_id.as_str());
    let metadata = h.ok("session_metadata", json!({ "cardId": card }));
    assert!(metadata.is_null() || metadata["cardId"] == card.as_str());

    // Events: shapes, a strictly increasing seq, and the order the contract promises.
    h.drain();
    let mut last = 0;
    let mut names = std::collections::BTreeSet::new();
    for (name, payload) in &h.log {
        assert_event_shape(name, payload);
        let seq = payload["seq"].as_u64().expect("every event has a seq");
        assert!(seq > last, "{name}: seq {seq} after {last}");
        last = seq;
        names.insert(name.as_str());
    }
    for expected in [
        "sy:card-status",
        "sy:session-exited",
        "sy:notification",
        "sy:data-changed",
        "sy:session-metadata",
    ] {
        assert!(names.contains(expected), "no {expected} event: {names:?}");
    }
    let pos = |name: &str, state: Option<&str>| {
        h.log
            .iter()
            .rposition(|(n, v)| n == name && state.is_none_or(|s| v["status"]["state"] == s))
            .unwrap()
    };
    assert!(
        pos("sy:card-status", Some("ended")) < pos("sy:session-exited", None),
        "sy:session-exited follows the final sy:card-status"
    );
    let exited = h.events("sy:session-exited")[0].clone();
    assert_eq!(exited["outcome"], "ended");
    assert_eq!(exited["resumable"], true);
    // A notification has a fixed body and the card title, never terminal content.
    let notification = h.events("sy:notification")[0].clone();
    assert_eq!(notification["kind"], "waitingForMe");
    assert_eq!(notification["body"], "Waiting for you");
    assert_eq!(notification["title"], "Happy");
    assert_eq!(h.notifier.0.lock().unwrap()[0].1, "Waiting for you");

    // Resume: the second launch of the same session, through IPC.
    let before = h.log.len();
    h.ok(
        "session_resume",
        json!({ "cardId": card, "cols": 100, "rows": 30 }),
    );
    h.wait_state(&card, "running");
    h.wait_for("the resumed launch waiting", WAIT, move |log, _| {
        log.iter()
            .skip(before)
            .any(|(n, v)| n == "sy:card-status" && v["status"]["state"] == "waitingForMe")
    });
    h.ok(
        "session_write",
        json!({ "cardId": card, "data": b64(b"/exit\r") }),
    );
    wait_exited(&mut h, &card, 2);
    let detail = h.ok("card_get", json!({ "cardId": card }));
    assert_eq!(detail["status"]["state"], "ended");
    assert_eq!(detail["resumable"], true);

    // The confirmation flow: a card with a session needs a confirmed delete.
    let err = h
        .call("card_delete", json!({ "cardId": card, "confirmed": false }))
        .unwrap_err();
    assert_eq!(err["code"], "confirmationRequired");
    assert_eq!(err["details"]["kind"], "confirmation");
    assert_eq!(err["details"]["confirmation"], "deleteCardWithSession");
    assert_eq!(err["details"]["cardIds"], json!([card]));
    assert_eq!(
        h.ok("card_get", json!({ "cardId": card }))["id"],
        card.as_str()
    );
    assert!(
        h.ok("card_delete", json!({ "cardId": card, "confirmed": true }))
            .is_null()
    );
    let gone = h.call("card_get", json!({ "cardId": card })).unwrap_err();
    assert_eq!(gone["code"], "notFound");
}

#[test]
fn the_terminal_channel_delivers_a_snapshot_then_ordered_output() {
    let mut h = Harness::new();
    let (card, _work) = h.card_with_draft("@scenario happy-path");
    // No session yet: attach is refused with the contract's error (the channel is still given).
    let (result, _) = h.attach(json!({ "cardId": card, "cols": 100, "rows": 30 }));
    assert_eq!(result.unwrap_err()["code"], "sessionNotLive");

    h.ok(
        "session_start",
        json!({ "cardId": card, "cols": 100, "rows": 30 }),
    );
    let (result, channel) = h.attach(json!({ "cardId": card, "cols": 90, "rows": 24 }));
    let attached = result.expect("terminal_attach");
    let attachment = attached["attachmentId"].as_str().unwrap().to_owned();
    assert!(attached["launchId"].is_string());

    // The first frame is the snapshot, at the size the attach asked for.
    h.wait_for("the snapshot frame", WAIT, |_, frames| !frames.is_empty());
    let first = &h.frames[0];
    assert_eq!(first.callback, channel);
    assert_eq!(first.index, 0);
    assert_eq!(first.body["kind"], "snapshot");
    assert_eq!(first.body["seq"], 1);
    assert_eq!(
        (first.body["cols"].as_u64(), first.body["rows"].as_u64()),
        (Some(90), Some(24))
    );
    STANDARD
        .decode(first.body["data"].as_str().unwrap())
        .expect("snapshot data is base64");

    // Keystrokes reach the process, which the terminal echoes back as output frames.
    h.ok(
        "session_write",
        json!({ "cardId": card, "data": b64(b"hello") }),
    );
    h.wait_for("an output frame", WAIT, |_, frames| {
        frames.iter().any(|f| f.body["kind"] == "output")
    });
    h.ok(
        "terminal_ack",
        json!({ "attachmentId": attachment, "seq": 1 }),
    );
    let missing = h
        .call(
            "terminal_ack",
            json!({ "attachmentId": "0190a0b0-0000-7000-8000-000000000099", "seq": 1 }),
        )
        .unwrap_err();
    assert_eq!(missing["code"], "notFound");

    // A second attach replaces the first, which is told so on its own channel.
    let (second, channel2) = h.attach(json!({ "cardId": card, "cols": 90, "rows": 24 }));
    let second = second.expect("the second attach");
    assert_ne!(second["attachmentId"], attached["attachmentId"]);
    h.wait_for("the replaced frame", WAIT, move |_, frames| {
        frames.iter().any(|f| {
            f.callback == channel && f.body["kind"] == "detached" && f.body["reason"] == "replaced"
        }) && frames
            .iter()
            .any(|f| f.callback == channel2 && f.body["kind"] == "snapshot")
    });

    // Detaching is idempotent and never stops the session.
    let second_id = second["attachmentId"].as_str().unwrap().to_owned();
    h.ok("terminal_detach", json!({ "attachmentId": second_id }));
    h.ok("terminal_detach", json!({ "attachmentId": second_id }));
    h.wait_for("the requested frame", WAIT, move |_, frames| {
        frames.iter().any(|f| {
            f.callback == channel2
                && f.body["kind"] == "detached"
                && f.body["reason"] == "requested"
        })
    });
    let detail = h.ok("card_get", json!({ "cardId": card }));
    assert_ne!(
        detail["status"]["state"], "ended",
        "detach stopped the session"
    );

    // Attach once more and let the process end: the last frame of the launch is `exited`.
    let (third, channel3) = h.attach(json!({ "cardId": card, "cols": 90, "rows": 24 }));
    third.expect("the third attach");
    wait_second_wait(&mut h, &card);
    h.ok(
        "session_write",
        json!({ "cardId": card, "data": b64(b"/exit\r") }),
    );
    h.wait_for("the exited frame", WAIT, move |_, frames| {
        frames
            .iter()
            .any(|f| f.callback == channel3 && f.body["kind"] == "exited")
    });
    h.drain();

    // Per channel: `seq` starts at 1 and increases by one, every frame is a contract frame and
    // `index` (the channel's own message counter) is gapless.
    for id in [channel, channel2, channel3] {
        let own: Vec<&ChannelMessage> = h.frames.iter().filter(|f| f.callback == id).collect();
        assert!(!own.is_empty());
        for (i, f) in own.iter().enumerate() {
            assert_eq!(f.index, i, "channel {id}: message index");
            assert_eq!(f.body["seq"], i as u64 + 1, "channel {id}: frame seq");
            let frame: TerminalFrame = serde_json::from_value(f.body.clone())
                .unwrap_or_else(|e| panic!("not a TerminalFrame ({e}): {}", f.body));
            assert_eq!(serde_json::to_value(&frame).unwrap(), f.body);
            if i == 0 {
                assert!(matches!(frame, TerminalFrame::Snapshot { .. }));
            }
        }
    }
    let third: Vec<&ChannelMessage> = h.frames.iter().filter(|f| f.callback == channel3).collect();
    assert_eq!(third.last().unwrap().body["kind"], "exited");
    let first_channel: Vec<&ChannelMessage> =
        h.frames.iter().filter(|f| f.callback == channel).collect();
    assert!(
        first_channel.iter().any(|f| f.body["kind"] == "output"),
        "the keystrokes produced no output frame"
    );
}

#[test]
fn the_quit_flow_through_ipc() {
    let mut h = Harness::new();
    let (first, work) = h.card_with_draft("@scenario app-quit");
    // A second card on the same directory: both are live at once, which is also the case that
    // raises `sy:card-notices` (the shared working directory warning).
    let summary = h.ok("card_get", json!({ "cardId": first }));
    let second = h.ok(
        "card_create",
        json!({
            "boardId": summary["boardId"],
            "columnId": summary["columnId"],
            "title": "Second",
            "model": null,
            "permissionMode": null,
            "draftPrompt": "@scenario app-quit",
            "directories": [
                { "role": "primary", "path": work.to_string_lossy(), "mode": "inPlace" }
            ],
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // The window close path is the wrapper's `request_quit` (the mock runtime never calls
    // `Builder::on_window_event` handlers, so the one-line forwarding from `CloseRequested` is
    // not exercised). With no live session there is nothing to ask: the app exits at once.
    switchyard_lib::request_quit(&h.handle);
    assert_eq!(h.wait_exit(), 0);
    h.drain();
    assert!(h.events("sy:quit-requested").is_empty());

    for card in [&first, &second] {
        h.ok(
            "session_start",
            json!({ "cardId": card, "cols": 100, "rows": 30 }),
        );
        h.wait_state(card, "running");
    }
    h.wait_for("the shared directory notice", WAIT, |log, _| {
        log.iter().any(|(n, v)| {
            n == "sy:card-notices"
                && v["notices"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|x| x["kind"] == "sharedWorkingDirectory"))
        })
    });

    let mut both = vec![first.clone(), second.clone()];
    both.sort();
    let sorted_ids = |v: &Value| {
        let mut ids: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i.as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };

    // Unconfirmed: the contract's confirmation error, naming the live cards.
    let err = h
        .call("app_quit", json!({ "confirmed": false }))
        .unwrap_err();
    assert_eq!(err["code"], "confirmationRequired");
    assert_eq!(err["details"]["kind"], "confirmation");
    assert_eq!(err["details"]["confirmation"], "quitWithLiveSessions");
    assert_eq!(err["details"]["liveSessionCount"], 2);
    assert_eq!(sorted_ids(&err["details"]["cardIds"]), both);
    assert!(
        !err.to_string().contains("scenario"),
        "the error echoes the prompt"
    );
    h.assert_no_exit();

    // The window close with live sessions is intercepted and the UI is asked.
    switchyard_lib::request_quit(&h.handle);
    h.wait_for("sy:quit-requested", WAIT, |log, _| {
        log.iter().any(|(n, _)| n == "sy:quit-requested")
    });
    let asked = h.events("sy:quit-requested")[0].clone();
    assert_shape::<QuitRequestedEvent>("sy:quit-requested", &asked);
    assert_eq!(asked["liveSessionCount"], 2);
    assert_eq!(sorted_ids(&asked["cardIds"]), both);
    h.assert_no_exit();

    // Confirmed: every session is stopped before the command resolves, then the app exits.
    assert!(h.ok("app_quit", json!({ "confirmed": true })).is_null());
    assert_eq!(h.wait_exit(), 0);
    for card in [&first, &second] {
        h.wait_state(card, "ended");
        wait_exited(&mut h, card, 1);
        let detail = h.ok("card_get", json!({ "cardId": card }));
        assert_eq!(detail["status"]["state"], "ended");
        assert_eq!(detail["resumable"], true);
    }
    h.drain();
    for (name, payload) in &h.log {
        assert_event_shape(name, payload);
    }
    assert!(
        h.events("sy:session-exited")
            .iter()
            .all(|e| e["outcome"] == "ended")
    );
}
