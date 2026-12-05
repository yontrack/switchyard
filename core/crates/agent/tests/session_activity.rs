//! The activity detector as the sessions drive it: sizes and times in, edges out through
//! `poll`, on an injected clock (a plain number). Nothing here reads a clock.

mod common;

use std::io::Write;

use common::scratch;
use serde_json::json;
use switchyard_agent::{
    ActivityDetector, AdapterOutput, AgentSession, ClaudeSession, ECHO_GRACE_MS, GenericSession,
    QUIET_MS,
};
use switchyard_state::MachineEvent as E;

fn machine(out: &[AdapterOutput]) -> Vec<E> {
    out.iter()
        .filter_map(|o| match o {
            AdapterOutput::Machine(e) => Some(e.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn constants_are_the_contract_values() {
    assert_eq!((ECHO_GRACE_MS, QUIET_MS), (300, 2_000));
    let d = ActivityDetector::new();
    assert!(!d.is_busy());
}

#[test]
fn a_generic_session_reports_busy_then_quiet_through_poll() {
    let mut s = GenericSession::default();
    assert!(s.poll(0).is_empty());
    s.on_pty_output(120, 1_000);
    assert_eq!(machine(&s.poll(1_000)), vec![E::TerminalBusy]);
    s.on_pty_output(80, 2_500);
    assert!(s.poll(2_600).is_empty(), "output at 2500 keeps it busy");
    assert!(s.poll(4_499).is_empty());
    assert_eq!(machine(&s.poll(4_500)), vec![E::TerminalQuiet]);
    assert!(s.poll(9_000).is_empty(), "edges only");
}

#[test]
fn typing_echo_is_not_busy_and_hooks_and_status_lines_are_ignored() {
    let mut s = GenericSession::default();
    s.on_pty_input(5_000);
    s.on_pty_output(3, 5_100);
    assert!(s.poll(5_100).is_empty());
    s.on_pty_output(3, 5_400);
    assert_eq!(machine(&s.poll(5_400)), vec![E::TerminalBusy]);
    assert!(
        s.on_hook(
            b"{\"hook_event_name\":\"Stop\"}",
            &switchyard_agent::DeliveryContext::default(),
            1
        )
        .is_empty()
    );
    assert!(
        s.on_status_line(b"{}", &switchyard_agent::DeliveryContext::default(), 1)
            .is_empty()
    );
}

#[test]
fn a_busy_edge_between_two_polls_is_not_lost_and_both_edges_can_share_a_poll() {
    let mut s = GenericSession::default();
    s.on_pty_output(1, 0);
    // The core polled late: the output and its quiet period both lie before this poll.
    assert_eq!(
        machine(&s.poll(10_000)),
        vec![E::TerminalBusy, E::TerminalQuiet]
    );
}

#[test]
fn claude_poll_orders_transcript_events_then_activity_then_detector_edges() {
    let dir = scratch("order");
    let path = dir.join("t.jsonl");
    std::fs::write(&path, b"").unwrap();
    let id = "0e056b83-fa49-4cc0-a128-8a752b184b79";
    let mut s = ClaudeSession::new(Some(id.parse().unwrap()));
    let hook = json!({
        "session_id": id, "hook_event_name": "SessionStart", "source": "startup",
        "transcript_path": path.to_str().unwrap()
    });
    s.on_hook(
        &serde_json::to_vec(&hook).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        0,
    );
    s.poll(100); // opens the file

    s.on_pty_output(10, 1_000);
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(
        f,
        "{}",
        json!({"type": "user", "toolDenialKind": "user-rejected", "toolDenialBeforeRun": true})
    )
    .unwrap();
    assert_eq!(
        machine(&s.poll(1_100)),
        vec![
            E::TranscriptRejected {
                before_run: Some(true)
            },
            E::TranscriptActivity,
            E::TerminalBusy
        ]
    );
    assert_eq!(machine(&s.poll(3_100)), vec![E::TerminalQuiet]);
}
