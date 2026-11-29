//! Model precedence (contracts README, erratum 17): the model of the status line and of
//! `SessionStart` wins; the model of a transcript `assistant` record is a fallback.

mod common;

use std::io::Write;
use std::path::PathBuf;

use common::{fixtures, read_json, scratch};
use serde_json::{Value, json};
use switchyard_agent::{AdapterOutput, AgentSession, ClaudeSession, MetadataUpdate};
use uuid::Uuid;

const SESSION: &str = "0e056b83-fa49-4cc0-a128-8a752b184b79";

fn line(v: &Value) -> Vec<u8> {
    let mut l = serde_json::to_vec(v).unwrap();
    l.push(b'\n');
    l
}

fn assistant() -> Value {
    match read_json(&fixtures().join("2.1.326/transcript/assistant-record.json")) {
        Value::Array(mut a) => a.remove(0),
        one => one,
    }
}

fn metadata(out: &[AdapterOutput]) -> Vec<MetadataUpdate> {
    out.iter()
        .filter_map(|o| match o {
            AdapterOutput::Metadata(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

/// A session whose transcript exists and is open, so the next appended line is "new".
fn open_session(start_model: Option<&str>) -> (ClaudeSession, PathBuf) {
    let path = scratch("precedence").join("transcript.jsonl");
    std::fs::write(&path, b"").unwrap();
    let mut s = ClaudeSession::new(Some(SESSION.parse::<Uuid>().unwrap()));
    let mut hook = json!({
        "session_id": SESSION, "hook_event_name": "SessionStart", "source": "startup",
        "transcript_path": path.to_str().unwrap()
    });
    if let Some(m) = start_model {
        hook["model"] = json!(m);
    }
    s.on_hook(&serde_json::to_vec(&hook).unwrap(), 0);
    s.poll(1);
    (s, path)
}

fn append(path: &PathBuf, v: &Value) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(&line(v)).unwrap();
}

#[test]
fn with_no_other_source_the_transcript_model_is_delivered_as_a_fallback() {
    let (mut s, path) = open_session(None);
    append(&path, &assistant());
    let m = metadata(&s.poll(10));
    assert_eq!(m.len(), 1);
    assert!(m[0].fallback_model().is_some());
    assert!(m[0].authoritative_model().is_none());
    assert!(m[0].tokens.is_some());
}

#[test]
fn after_the_status_line_named_a_model_the_transcript_model_is_withheld() {
    let (mut s, path) = open_session(None);
    let status =
        json!({"session_id": SESSION, "model": {"id": "status-model", "display_name": "S"}});
    let out = s.on_status_line(&serde_json::to_vec(&status).unwrap(), 5);
    let m = metadata(&out);
    assert_eq!(m[0].authoritative_model().unwrap().id, "status-model");
    assert!(m[0].fallback_model().is_none());

    append(&path, &assistant());
    let m = metadata(&s.poll(10));
    assert_eq!(m.len(), 1, "the usage still arrives");
    assert!(m[0].model.is_none());
    assert!(m[0].tokens.is_some());
}

#[test]
fn after_session_start_named_a_model_the_transcript_model_is_withheld() {
    let (mut s, path) = open_session(Some("start-model"));
    append(&path, &assistant());
    let m = metadata(&s.poll(10));
    assert!(m.iter().all(|u| u.model.is_none()));
    assert!(m.iter().any(|u| u.tokens.is_some()));
}
