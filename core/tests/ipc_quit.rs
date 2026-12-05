//! Every quit path of the app through the production wiring on the mock runtime: the Quit menu
//! item's handler, the window close helper, the framework's exit request and the final `Exit`.
//!
//! What the mock runtime cannot do: it never sends `WindowEvent::CloseRequested` to
//! `Builder::on_window_event`, never runs `NSApplication terminate:` (Cmd-Q, the Dock's Quit,
//! log-out), and `ExitRequestApi` has no public constructor, so `on_run_event` itself cannot be
//! fed a synthetic `ExitRequested`; `on_exit_requested`, which it calls, is tested instead.

mod common;

use common::*;
use serde_json::{Value, json};
use switchyard_lib::{QUIT_MENU_ID, on_exit, on_exit_requested, on_menu_event};
use tauri::menu::{MenuEvent, MenuId};

fn menu_event(id: &str) -> MenuEvent {
    MenuEvent {
        id: MenuId::new(id),
    }
}

fn start(h: &mut Harness, card: &str) {
    h.ok(
        "session_start",
        json!({ "cardId": card, "cols": 100, "rows": 30 }),
    );
    h.wait_state(card, "running");
}

fn asked(h: &Harness) -> usize {
    h.events("sy:quit-requested").len()
}

#[test]
fn the_menu_handler_answers_to_the_quit_item_id() {
    // The menu itself cannot be built on the mock runtime (its loop is off the main thread and
    // the menu objects need the main thread): a human checks the Quit item, see the report.
    // What is tested is the identity the handler answers to.
    assert_eq!(QUIT_MENU_ID, "switchyard-quit");
}

#[test]
fn quit_from_the_menu_with_no_session_exits_at_once() {
    let h = Harness::new();
    on_menu_event(&h.handle, menu_event(QUIT_MENU_ID));
    assert_eq!(h.wait_exit(), 0);
}

#[test]
fn other_menu_items_do_not_quit() {
    let h = Harness::new();
    on_menu_event(&h.handle, menu_event("something-else"));
    h.assert_no_exit();
}

#[test]
fn every_quit_path_asks_while_a_session_is_live_and_a_second_request_cannot_bypass() {
    let mut h = Harness::new();
    let (card, _) = h.card_with_draft("@scenario app-quit");
    start(&mut h, &card);

    // Menu (Cmd-Q).
    on_menu_event(&h.handle, menu_event(QUIT_MENU_ID));
    h.wait_for("the first request", WAIT, |log, _| {
        log.iter().filter(|(n, _)| n == "sy:quit-requested").count() == 1
    });
    h.assert_no_exit();
    let first: Value = h.events("sy:quit-requested")[0].clone();
    assert_eq!(first["liveSessionCount"], 1);

    // The framework's own request, with and without a code, is prevented and asks again, and
    // so does the window close helper while the dialog is still open.
    assert!(on_exit_requested(&h.handle, None));
    assert!(on_exit_requested(&h.handle, Some(0)));
    switchyard_lib::request_quit(&h.handle);
    h.wait_for("the later requests", WAIT, |log, _| {
        log.iter().filter(|(n, _)| n == "sy:quit-requested").count() == 4
    });
    assert_eq!(asked(&h), 4);
    h.assert_no_exit();

    // Cancelling is doing nothing: the session is still live.
    assert_eq!(
        h.ok("card_get", json!({ "cardId": card }))["status"]["state"],
        "running"
    );

    // Confirmed: the sessions stop, then the app's own exit is let through.
    assert!(h.ok("app_quit", json!({ "confirmed": true })).is_null());
    assert_eq!(h.wait_exit(), 0);
    assert!(
        !on_exit_requested(&h.handle, Some(0)),
        "the app's own exit must not be prevented"
    );
    // A user request after the confirmation is ignored: no new dialog, no second exit.
    h.drain();
    let before = asked(&h);
    on_menu_event(&h.handle, menu_event(QUIT_MENU_ID));
    assert!(on_exit_requested(&h.handle, None));
    h.drain();
    assert_eq!(asked(&h), before);
    h.assert_no_exit();
    h.wait_state(&card, "stopped");
}

#[test]
fn the_framework_exit_with_no_session_is_not_prevented() {
    let h = Harness::new();
    assert!(!on_exit_requested(&h.handle, None));
    assert!(!on_exit_requested(&h.handle, Some(0)));
    h.assert_no_exit();
}

#[test]
fn a_failed_confirmation_does_not_leave_the_gate_closed() {
    let mut h = Harness::new();
    let (card, _) = h.card_with_draft("@scenario app-quit");
    start(&mut h, &card);
    let err = h
        .call("app_quit", json!({ "confirmed": false }))
        .unwrap_err();
    assert_eq!(err["code"], "confirmationRequired");
    // Not confirmed, so not stopping: a request asks.
    assert!(on_exit_requested(&h.handle, None));
    h.wait_for("the request", WAIT, |log, _| {
        log.iter().any(|(n, _)| n == "sy:quit-requested")
    });
}

#[test]
fn the_final_exit_stops_a_session_the_flow_never_saw() {
    // The Dock's Quit and a log-out end the process without `ExitRequested`; the run loop then
    // only reports `Exit`.
    let mut h = Harness::new();
    let (card, _) = h.card_with_draft("@scenario app-quit");
    start(&mut h, &card);
    on_exit(&h.handle);
    h.wait_state(&card, "stopped");
    h.wait_for("the exit event", WAIT, |log, _| {
        log.iter().any(|(n, _)| n == "sy:session-exited")
    });
    let exited = h.events("sy:session-exited")[0].clone();
    assert_eq!(exited["outcome"], "stopped");
    let detail = h.ok("card_get", json!({ "cardId": card }));
    assert_eq!(detail["resumable"], true);
    // This path asks nobody and does not call the app's exit itself (the framework does).
    assert_eq!(asked(&h), 0);
    h.assert_no_exit();
}
