//! `AgentSession` emission of `RemoteControl { active }` (`adapter.md` section 5.9).

use serde_json::json;
use switchyard_agent::{AdapterOutput, AgentSession, ClaudeSession, DeliveryContext};
use uuid::Uuid;

const MINE: &str = "11111111-2222-4333-8444-555555555555";
const OTHER: &str = "99999999-2222-4333-8444-555555555555";

fn session() -> ClaudeSession {
    ClaudeSession::new(Some(Uuid::parse_str(MINE).unwrap()))
}

fn ctx(v: Option<bool>) -> DeliveryContext {
    DeliveryContext { remote_control: v }
}

fn prompt(id: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": id,
        "prompt": "hello",
    }))
    .unwrap()
}

fn status(id: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"session_id": id, "model": {"id": "m", "display_name": "M"}}))
        .unwrap()
}

fn rc(out: &[AdapterOutput]) -> Vec<bool> {
    out.iter()
        .filter_map(|o| match o {
            AdapterOutput::RemoteControl { active } => Some(*active),
            _ => None,
        })
        .collect()
}

#[test]
fn the_first_value_is_emitted_whether_on_or_off() {
    for first in [true, false] {
        let mut s = session();
        let out = s.on_hook(&prompt(MINE), &ctx(Some(first)), 1);
        assert_eq!(rc(&out), vec![first]);
    }
}

#[test]
fn a_repeat_emits_nothing_and_a_change_emits_again() {
    let mut s = session();
    assert_eq!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(false)), 1)), [false]);
    assert!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(false)), 2)).is_empty());
    assert_eq!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(true)), 3)), [true]);
    assert!(rc(&s.on_status_line(&status(MINE), &ctx(Some(true)), 4)).is_empty());
    assert_eq!(
        rc(&s.on_status_line(&status(MINE), &ctx(Some(false)), 5)),
        [false]
    );
    assert_eq!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(true)), 6)), [true]);
}

#[test]
fn a_status_line_can_be_the_first_and_a_hook_the_second() {
    let mut s = session();
    assert_eq!(
        rc(&s.on_status_line(&status(MINE), &ctx(Some(true)), 1)),
        [true]
    );
    assert!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(true)), 2)).is_empty());
}

#[test]
fn no_header_emits_nothing_and_does_not_change_what_was_last_emitted() {
    let mut s = session();
    assert!(rc(&s.on_hook(&prompt(MINE), &ctx(None), 1)).is_empty());
    assert_eq!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(true)), 2)), [true]);
    assert!(rc(&s.on_hook(&prompt(MINE), &ctx(None), 3)).is_empty());
    assert!(
        rc(&s.on_status_line(&status(MINE), &ctx(None), 4)).is_empty(),
        "None is not a disconnect"
    );
    assert!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(true)), 5)).is_empty());
}

#[test]
fn a_dropped_body_emits_nothing_and_does_not_consume_the_first_value() {
    let mut s = session();
    // Another session's hook, an unparsable body, a status line without a session ID.
    assert!(s.on_hook(&prompt(OTHER), &ctx(Some(true)), 1).is_empty());
    assert!(s.on_hook(b"not json", &ctx(Some(true)), 2).is_empty());
    assert!(
        s.on_status_line(&status(OTHER), &ctx(Some(true)), 3)
            .is_empty()
    );
    assert!(s.on_status_line(b"{}", &ctx(Some(true)), 4).is_empty());
    assert_eq!(s.dropped_count(), 4);
    // The first accepted body still emits.
    assert_eq!(rc(&s.on_hook(&prompt(MINE), &ctx(Some(true)), 5)), [true]);
}

#[test]
fn a_new_session_object_starts_over() {
    // One `ClaudeSession` per launch: a resume opens a new one, so the first value emits.
    let mut a = session();
    assert_eq!(rc(&a.on_hook(&prompt(MINE), &ctx(Some(true)), 1)), [true]);
    let mut b = session();
    assert_eq!(rc(&b.on_hook(&prompt(MINE), &ctx(Some(true)), 1)), [true]);
}
