//! Transcript parsing and tailing, and status line mapping, against the recorded payloads
//! in `fixtures/spike/**` (`adapter.md` sections 5.6, 5.7, 5.8).

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};

use common::{fixtures, read_json, scratch};
use serde_json::{Value, json};
use switchyard_agent::{
    AdapterNotice, AdapterOutput, AgentSession, ClaudeSession, MetadataSource, MetadataUpdate,
    SessionEvidence, parse_transcript_line,
};
use switchyard_model::TokenSource;
use switchyard_state::MachineEvent as E;
use uuid::Uuid;

const SESSION: &str = "0e056b83-fa49-4cc0-a128-8a752b184b79";

fn line(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn records(name: &str) -> Vec<Value> {
    match read_json(&fixtures().join("2.1.326/transcript").join(name)) {
        Value::Array(a) => a,
        one => vec![one],
    }
}

// ----- parse_transcript_line over the recorded records -----

#[test]
fn interrupt_and_denial_records_parse_as_the_contract_says() {
    let r = records("interrupt-and-deny-records.json");
    assert_eq!(r.len(), 4);
    let ev = |i: usize| parse_transcript_line(&line(&r[i]));
    // Pair 1 (interrupt of a tool that was running): rejection record, then the marker with
    // an interruptedMessageId.
    assert_eq!(ev(0), Some(E::TranscriptRejected { before_run: None }));
    assert_eq!(
        ev(1),
        Some(E::TranscriptInterrupted {
            has_interrupted_message_id: true
        })
    );
    // Pair 2 (denial): `toolDenialBeforeRun: true`, then a marker without the id.
    assert_eq!(
        ev(2),
        Some(E::TranscriptRejected {
            before_run: Some(true)
        })
    );
    assert_eq!(
        ev(3),
        Some(E::TranscriptInterrupted {
            has_interrupted_message_id: false
        })
    );
}

#[test]
fn assistant_cost_state_and_session_owner_records_are_not_machine_events() {
    for v in records("assistant-record.json")
        .into_iter()
        .chain(records("cost-state-records.json"))
    {
        assert_eq!(parse_transcript_line(&line(&v)), None, "{}", v["type"]);
    }
    let owner = json!({"type": "session-owner", "sessionId": SESSION, "owner": "someone"});
    assert_eq!(parse_transcript_line(&line(&owner)), None);
    assert_eq!(parse_transcript_line(b""), None);
    assert_eq!(
        parse_transcript_line(b"{\"type\":\"user\""),
        None,
        "partial line"
    );
}

// ----- the tailer through the public session API -----

struct Harness {
    path: PathBuf,
    session: ClaudeSession,
}

impl Harness {
    /// A session whose first hook names `<dir>/transcript.jsonl`, which does not exist yet.
    fn new() -> Self {
        let dir = scratch("tail");
        let path = dir.join("transcript.jsonl");
        let mut session = ClaudeSession::new(Some(SESSION.parse::<Uuid>().unwrap()));
        let hook = json!({
            "session_id": SESSION, "hook_event_name": "SessionStart", "source": "startup",
            "transcript_path": path.to_str().unwrap()
        });
        session.on_hook(
            &line(&hook),
            &switchyard_agent::DeliveryContext::default(),
            0,
        );
        Harness { path, session }
    }

    fn append(&self, data: &[u8]) {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .unwrap();
        f.write_all(data).unwrap();
    }

    fn append_records(&self, vs: &[Value]) {
        for v in vs {
            let mut l = line(v);
            l.push(b'\n');
            self.append(&l);
        }
    }

    fn poll(&mut self, at: i64) -> Vec<AdapterOutput> {
        self.session.poll(at)
    }
}

fn machine(out: &[AdapterOutput]) -> Vec<E> {
    out.iter()
        .filter_map(|o| match o {
            AdapterOutput::Machine(e) => Some(e.clone()),
            _ => None,
        })
        .collect()
}

fn metadata(out: &[AdapterOutput]) -> Vec<MetadataUpdate> {
    out.iter()
        .filter_map(|o| match o {
            AdapterOutput::Metadata(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn cost_state_tokens(v: &Value) -> (u64, u64, u64, u64, u64) {
    let mut t = (0, 0, 0, 0, 0);
    for m in v["modelUsage"].as_object().unwrap().values() {
        t.0 += m["inputTokens"].as_u64().unwrap();
        t.1 += m["outputTokens"].as_u64().unwrap();
        t.2 += m["cacheReadInputTokens"].as_u64().unwrap();
        t.3 += m["cacheCreationInputTokens"].as_u64().unwrap();
        t.4 += m["thinkingTokens"].as_u64().unwrap();
    }
    t
}

#[test]
fn the_transcript_may_appear_late_and_unavailable_is_raised_once_after_thirty_seconds() {
    let mut h = Harness::new();
    assert!(h.poll(0).is_empty(), "no file yet, no noise");
    assert!(h.poll(29_999).is_empty());
    assert_eq!(
        h.poll(30_000),
        vec![AdapterOutput::Notice(AdapterNotice::TranscriptUnavailable)]
    );
    assert!(h.poll(45_000).is_empty(), "once");
    h.append(b"");
    let out = h.poll(46_000);
    assert_eq!(
        out,
        vec![
            AdapterOutput::Evidence(SessionEvidence::Transcript),
            AdapterOutput::Notice(AdapterNotice::TranscriptAvailable)
        ]
    );
}

#[test]
fn opening_without_the_notice_gives_evidence_only() {
    let mut h = Harness::new();
    h.append(b"");
    assert_eq!(
        h.poll(100),
        vec![AdapterOutput::Evidence(SessionEvidence::Transcript)]
    );
    assert!(h.poll(200).is_empty());
}

#[test]
fn history_gives_a_cost_baseline_and_no_transitions() {
    let mut h = Harness::new();
    let costs = records("cost-state-records.json");
    let pairs = records("interrupt-and-deny-records.json");
    let mut history = vec![costs[0].clone(), pairs[0].clone(), pairs[1].clone()];
    history.extend(records("assistant-record.json"));
    history.push(costs[costs.len() - 1].clone());
    h.append_records(&history);

    let out = h.poll(1_000);
    assert!(
        machine(&out).is_empty(),
        "history must not trigger a transition: {out:?}"
    );
    assert_eq!(out[0], AdapterOutput::Evidence(SessionEvidence::Transcript));
    let m = metadata(&out);
    assert_eq!(m.len(), 1);
    let last = &costs[costs.len() - 1];
    assert_eq!(m[0].source, MetadataSource::TranscriptCostState);
    assert!(m[0].cost_final);
    assert_eq!(m[0].cost_usd, last["totalCostUSD"].as_f64());
    assert_eq!(m[0].cost_incomplete, Some(false));
    assert_eq!(m[0].total_duration_ms, last["totalDuration"].as_u64());
    assert_eq!(m[0].api_duration_ms, last["totalAPIDuration"].as_u64());
    let t = m[0].tokens.as_ref().unwrap();
    assert_eq!(t.source, TokenSource::CostState);
    let (i, o, cr, cc, th) = cost_state_tokens(last);
    assert_eq!(
        (
            t.input,
            t.output,
            t.cache_read,
            t.cache_creation,
            t.thinking
        ),
        (i, o, cr, cc, Some(th))
    );
    // Nothing new: nothing more.
    assert!(h.poll(2_000).is_empty());
}

#[test]
fn new_interrupt_and_denial_records_become_events_in_line_order_then_one_activity() {
    let mut h = Harness::new();
    h.append(b"");
    h.poll(100);
    let pairs = records("interrupt-and-deny-records.json");
    h.append_records(&pairs);
    let out = h.poll(300);
    assert_eq!(
        machine(&out),
        vec![
            E::TranscriptRejected { before_run: None },
            E::TranscriptInterrupted {
                has_interrupted_message_id: true
            },
            E::TranscriptRejected {
                before_run: Some(true)
            },
            E::TranscriptInterrupted {
                has_interrupted_message_id: false
            },
            E::TranscriptActivity
        ]
    );
}

#[test]
fn a_partial_last_line_waits_for_its_newline() {
    let mut h = Harness::new();
    h.append(b"");
    h.poll(0);
    let pairs = records("interrupt-and-deny-records.json");
    let l = line(&pairs[1]);
    let (a, b) = l.split_at(l.len() / 2);
    h.append(a);
    assert!(machine(&h.poll(10)).is_empty());
    h.append(b);
    assert!(machine(&h.poll(20)).is_empty(), "still no newline");
    h.append(b"\n");
    assert_eq!(
        machine(&h.poll(30)),
        vec![
            E::TranscriptInterrupted {
                has_interrupted_message_id: true
            },
            E::TranscriptActivity
        ]
    );
}

#[test]
fn assistant_records_are_deduplicated_by_message_id_and_added_to_the_baseline() {
    let mut h = Harness::new();
    let costs = records("cost-state-records.json");
    let baseline = &costs[costs.len() - 1];
    h.append_records(std::slice::from_ref(baseline));
    h.poll(0);

    let first = records("assistant-record.json").remove(0);
    let id1 = first["message"]["id"].as_str().unwrap().to_owned();
    // One response spans several records with the same id: the last one wins.
    let mut again = first.clone();
    again["message"]["usage"]["output_tokens"] = json!(150);
    let mut other = first.clone();
    other["message"]["id"] = json!("msg_other");
    other["message"]["usage"] = json!({
        "input_tokens": 7, "output_tokens": 11,
        "cache_read_input_tokens": 13, "cache_creation_input_tokens": 17,
        "output_tokens_details": {"thinking_tokens": 3}
    });
    h.append_records(&[first.clone(), again, other]);
    let out = h.poll(2_000);
    let m = metadata(&out);
    assert_eq!(m.len(), 1, "one cumulative update per poll");
    assert_eq!(m[0].source, MetadataSource::TranscriptUsage);
    let t = m[0].tokens.as_ref().unwrap();
    assert_eq!(t.source, TokenSource::CostStatePlusTranscript);
    let (i, o, cr, cc, th) = cost_state_tokens(baseline);
    let u = &first["message"]["usage"];
    assert_eq!(t.input, i + u["input_tokens"].as_u64().unwrap() + 7);
    assert_eq!(t.output, o + 150 + 11, "the last record of {id1} wins");
    assert_eq!(
        t.cache_read,
        cr + u["cache_read_input_tokens"].as_u64().unwrap() + 13
    );
    assert_eq!(
        t.cache_creation,
        cc + u["cache_creation_input_tokens"].as_u64().unwrap() + 17
    );
    assert_eq!(t.thinking, Some(th + 3));
    assert_eq!(
        m[0].model.as_ref().map(|m| m.id.as_str()),
        first["message"]["model"].as_str()
    );

    // A later record with an existing id replaces it again, in the next poll.
    let mut third = first.clone();
    third["message"]["usage"]["output_tokens"] = json!(200);
    h.append_records(&[third]);
    let t2 = metadata(&h.poll(4_000))[0].tokens.clone().unwrap();
    assert_eq!(t2.output, o + 200 + 11);
}

#[test]
fn the_last_cost_state_wins_and_resets_the_usage_since_the_baseline() {
    let mut h = Harness::new();
    h.append(b"");
    h.poll(0);
    let costs = records("cost-state-records.json");
    let assistant = records("assistant-record.json").remove(0);
    h.append_records(&[assistant.clone(), costs[0].clone(), costs[1].clone()]);
    let out = h.poll(100);
    let m: Vec<_> = metadata(&out)
        .into_iter()
        .filter(|u| u.cost_final)
        .collect();
    // Two cost-states (written twice per exit): each is processed, the later wins.
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].total_duration_ms, costs[0]["totalDuration"].as_u64());
    assert_eq!(m[1].total_duration_ms, costs[1]["totalDuration"].as_u64());
    assert_eq!(m[1].cost_usd, costs[1]["totalCostUSD"].as_f64());

    // Usage after the baseline starts from it, not from the assistant record before it.
    let mut next = assistant.clone();
    next["message"]["id"] = json!("msg_after");
    h.append_records(&[next]);
    let t = metadata(&h.poll(3_000))[0].tokens.clone().unwrap();
    let (i, ..) = cost_state_tokens(&costs[1]);
    let u = &assistant["message"]["usage"];
    assert_eq!(t.input, i + u["input_tokens"].as_u64().unwrap());
}

#[test]
fn session_owner_and_other_records_are_skipped_but_count_as_activity() {
    let mut h = Harness::new();
    h.append(b"");
    h.poll(0);
    h.append_records(&[
        json!({"type": "session-owner", "sessionId": SESSION, "secret": "do-not-surface"}),
        json!({"type": "api-request", "x": 1}),
        json!({"type": "tools-used", "tools": ["Bash"]}),
    ]);
    h.append(b"this line is not json\n");
    let out = h.poll(10);
    assert_eq!(out, vec![AdapterOutput::Machine(E::TranscriptActivity)]);
    assert!(!format!("{out:?}").contains("do-not-surface"));
}

#[test]
fn transcript_activity_is_limited_to_one_per_second() {
    let mut h = Harness::new();
    h.append(b"");
    h.poll(0);
    let owner = json!({"type": "session-owner"});
    h.append_records(std::slice::from_ref(&owner));
    assert_eq!(machine(&h.poll(5_000)), vec![E::TranscriptActivity]);
    h.append_records(std::slice::from_ref(&owner));
    assert!(machine(&h.poll(5_500)).is_empty(), "within 1000 ms");
    h.append_records(std::slice::from_ref(&owner));
    assert_eq!(machine(&h.poll(6_000)), vec![E::TranscriptActivity]);
}

#[test]
fn an_oversize_line_is_skipped_and_the_next_one_is_read() {
    let mut h = Harness::new();
    h.append(b"");
    h.poll(0);
    // 17 MiB of padding in one line, then a real record.
    let mut big = br#"{"type":"user","pad":""#.to_vec();
    big.extend(std::iter::repeat_n(b'x', 17 * 1024 * 1024));
    big.extend_from_slice(b"\"}\n");
    h.append(&big);
    let pairs = records("interrupt-and-deny-records.json");
    h.append_records(&pairs[1..2]);
    // The read budget is 1 MiB per poll, so it takes a number of polls; collect them all.
    let mut events = Vec::new();
    let mut at = 100;
    for _ in 0..40 {
        events.extend(machine(&h.poll(at)));
        at += 2_000;
    }
    assert!(events.contains(&E::TranscriptInterrupted {
        has_interrupted_message_id: true
    }));
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, E::TranscriptInterrupted { .. }))
            .count(),
        1
    );
}

#[test]
fn a_shrinking_file_never_replays_history() {
    let mut h = Harness::new();
    let pairs = records("interrupt-and-deny-records.json");
    h.append_records(&pairs);
    h.poll(0);
    std::fs::write(&h.path, b"").unwrap();
    h.append_records(&pairs[1..2]);
    // Shrunk below the old offset, then regrown a little: no old record is read twice.
    let out = h.poll(2_000);
    assert!(
        !machine(&out)
            .iter()
            .any(|e| !matches!(e, E::TranscriptActivity)),
        "no old record is turned into a transition: {out:?}"
    );
}

#[test]
fn only_jsonl_paths_are_tailed() {
    let dir = scratch("ext");
    let path: &Path = &dir.join("passwd");
    std::fs::write(
        path,
        b"{\"type\":\"user\",\"toolDenialKind\":\"user-rejected\"}\n",
    )
    .unwrap();
    let mut s = ClaudeSession::new(Some(SESSION.parse().unwrap()));
    let hook = json!({
        "session_id": SESSION, "hook_event_name": "SessionStart", "source": "startup",
        "transcript_path": path.to_str().unwrap()
    });
    s.on_hook(
        &line(&hook),
        &switchyard_agent::DeliveryContext::default(),
        0,
    );
    assert!(s.poll(100).is_empty());
    assert!(s.poll(100_000).is_empty());
    drop(dir);
}

// ----- status line -----

#[test]
fn status_line_payloads_map_to_events_evidence_and_metadata() {
    let mut checked = 0;
    for name in ["main", "interrupt", "deny", "resume-adddir"] {
        let items = read_json(
            &fixtures()
                .join("2.1.326/statusline")
                .join(format!("{name}.json")),
        );
        let items = items.as_array().unwrap();
        let id: Uuid = items[0]["body"]["session_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let mut s = ClaudeSession::new(Some(id));
        for (n, item) in items.iter().enumerate() {
            let body = &item["body"];
            let out = s.on_status_line(
                &serde_json::to_vec(body).unwrap(),
                &switchyard_agent::DeliveryContext::default(),
                n as i64,
            );
            assert_eq!(out[0], AdapterOutput::Machine(E::StatusLine));
            let has_evidence = out.contains(&AdapterOutput::Evidence(SessionEvidence::StatusLine));
            assert_eq!(has_evidence, n == 0, "evidence once per launch");
            let m = metadata(&out).remove(0);
            assert_eq!(m.source, MetadataSource::StatusLine);
            assert!(!m.cost_final);
            assert_eq!(
                m.model.as_ref().map(|m| m.id.as_str()),
                body["model"]["id"].as_str()
            );
            assert_eq!(
                m.model.as_ref().and_then(|m| m.display_name.as_deref()),
                body["model"]["display_name"].as_str()
            );
            assert_eq!(m.cost_usd, body["cost"]["total_cost_usd"].as_f64());
            assert_eq!(
                m.total_duration_ms,
                body["cost"]["total_duration_ms"].as_u64()
            );
            assert_eq!(
                m.api_duration_ms,
                body["cost"]["total_api_duration_ms"].as_u64()
            );
            assert_eq!(
                m.context_window_size,
                body["context_window"]["context_window_size"].as_u64()
            );
            assert_eq!(m.cli_version.as_deref(), body["version"].as_str());
            assert!(m.tokens.is_none());
            checked += 1;
        }
        assert_eq!(s.dropped_count(), 0);
    }
    assert!(checked >= 8);
}

#[test]
fn a_status_line_of_another_session_is_dropped() {
    let items = read_json(&fixtures().join("2.1.326/statusline/main.json"));
    let body = serde_json::to_vec(&items[0]["body"]).unwrap();
    let mut s = ClaudeSession::new(Some(
        Uuid::parse_str("00000000-0000-4000-8000-000000000009").unwrap(),
    ));
    assert!(
        s.on_status_line(&body, &switchyard_agent::DeliveryContext::default(), 0)
            .is_empty()
    );
    assert_eq!(s.dropped_count(), 1);
}

#[test]
fn the_status_line_starts_the_tailer_when_no_hook_did() {
    // Degraded mode: no hook ever arrived, the status line carries the transcript path.
    let dir = scratch("sl-tail");
    let path = dir.join("t.jsonl");
    std::fs::write(&path, b"").unwrap();
    let mut s = ClaudeSession::new(Some(SESSION.parse().unwrap()));
    let body = json!({"session_id": SESSION, "transcript_path": path.to_str().unwrap()});
    s.on_status_line(
        &line(&body),
        &switchyard_agent::DeliveryContext::default(),
        0,
    );
    assert_eq!(
        s.poll(10),
        vec![AdapterOutput::Evidence(SessionEvidence::Transcript)]
    );
}
