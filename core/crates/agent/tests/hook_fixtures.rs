//! Every recorded hook payload maps to the expected event (`adapter.md` section 5.5).
//!
//! `fixtures/spike/hooks/**` (2.1.273) and `fixtures/spike/2.1.326/hooks/**`. Each directory
//! is one recorded session, replayed in file order through one `ClaudeSession`. The expected
//! event is computed here, from the fixture's own fields, independently of the adapter, and
//! a few files also have hand-written expectations.

mod common;

use std::collections::HashSet;
use std::path::PathBuf;

use common::{fixtures, read_json};
use serde_json::Value;
use switchyard_agent::{AdapterOutput, AgentSession, ClaudeSession, SessionEvidence};
use switchyard_model::PermissionMode;
use switchyard_state::MachineEvent as E;
use uuid::Uuid;

fn session_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for root in [fixtures().join("hooks"), fixtures().join("2.1.326/hooks")] {
        let mut ds: Vec<PathBuf> = std::fs::read_dir(&root)
            .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_dir())
            .collect();
        ds.sort();
        dirs.extend(ds);
    }
    dirs
}

fn files_in(dir: &PathBuf) -> Vec<PathBuf> {
    let mut fs: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    fs.sort();
    fs
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// The independent specification of section 5.5, read straight off the fixture body.
fn expected(body: &Value, seen: &mut HashSet<String>) -> E {
    let name = str_of(body, "hook_event_name").expect("hook_event_name");
    let subagent = str_of(body, "agent_id").is_some_and(|s| !s.is_empty());
    let tool_name = || str_of(body, "tool_name").expect("tool_name");
    let tool_use_id = str_of(body, "tool_use_id");
    match name.as_str() {
        "SessionStart" => E::SessionStarted {
            source: str_of(body, "source").unwrap(),
        },
        "UserPromptSubmit" => E::PromptSubmitted { subagent },
        "PreToolUse" => {
            seen.insert(tool_use_id.clone().unwrap());
            E::ToolStarted {
                tool_use_id,
                tool_name: tool_name(),
                subagent,
            }
        }
        "PostToolUse" => E::ToolSucceeded {
            tool_use_id,
            subagent,
        },
        "PostToolUseFailure" => E::ToolFailed {
            tool_use_id,
            is_interrupt: body
                .get("is_interrupt")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            subagent,
        },
        "PostToolBatch" => {
            let rejected_calls = body["tool_calls"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| {
                    let id = c["tool_use_id"].as_str().unwrap();
                    !seen.contains(id)
                        && c["tool_response"]
                            .as_str()
                            .is_some_and(|r| r.starts_with("<tool_use_error>"))
                })
                .count() as u32;
            E::ToolBatchFinished {
                rejected_calls,
                subagent,
            }
        }
        "PermissionRequest" => E::PermissionRequested {
            tool_name: tool_name(),
            subagent,
        },
        "Notification" => match str_of(body, "notification_type").unwrap().as_str() {
            "idle_prompt" => E::IdlePrompt,
            "quota_auto_resume_fired" => E::QuotaAutoResumed,
            other => E::OtherHook {
                name: format!("Notification:{other}"),
                subagent,
            },
        },
        "Stop" => E::TurnStopped {
            background_tasks: 0,
        },
        "SessionEnd" => E::SessionEnded {
            reason: str_of(body, "reason").unwrap(),
        },
        other => E::OtherHook {
            name: other.to_owned(),
            subagent,
        },
    }
}

fn machine_of(out: &[AdapterOutput]) -> Vec<E> {
    out.iter()
        .filter_map(|o| match o {
            AdapterOutput::Machine(e) => Some(e.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn every_recorded_hook_maps_to_the_expected_event() {
    let mut checked = 0;
    for dir in session_dirs() {
        let files = files_in(&dir);
        // Stale empty folders exist in some checkouts; the run still fails below if no
        // fixture at all is found.
        if files.is_empty() {
            continue;
        }
        let first = read_json(&files[0]);
        let cli_id: Uuid = first["body"]["session_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let mut session = ClaudeSession::new(Some(cli_id));
        let mut seen = HashSet::new();
        for (i, f) in files.iter().enumerate() {
            let wrapper = read_json(f);
            let body = &wrapper["body"];
            let bytes = serde_json::to_vec(body).unwrap();
            let want = expected(body, &mut seen);
            let out = session.on_hook(
                &bytes,
                &switchyard_agent::DeliveryContext::default(),
                1_000 + i as i64,
            );
            assert_eq!(
                machine_of(&out),
                vec![want],
                "{}",
                f.strip_prefix(fixtures()).unwrap().display()
            );
            checked += 1;
        }
        assert_eq!(session.dropped_count(), 0, "{}", dir.display());
    }
    assert_eq!(checked, 84, "42 files for 2.1.273 and 42 for 2.1.326");
}

#[test]
fn anchored_expectations_written_by_hand() {
    // Session start: source, evidence, and the model from the CLI's own payload.
    let dir = fixtures().join("2.1.326/hooks/main");
    let start = read_json(&dir.join("00-SessionStart-startup.json"));
    let id: Uuid = start["body"]["session_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut s = ClaudeSession::new(Some(id));
    let out = s.on_hook(
        &serde_json::to_vec(&start["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        5,
    );
    assert_eq!(
        out[0],
        AdapterOutput::Machine(E::SessionStarted {
            source: "startup".into()
        })
    );
    assert!(out.contains(&AdapterOutput::Evidence(SessionEvidence::SessionStart)));
    let model = out
        .iter()
        .find_map(|o| match o {
            AdapterOutput::Metadata(m) => m.model.clone(),
            _ => None,
        })
        .expect("SessionStart carries the model");
    assert_eq!(model.id, start["body"]["model"].as_str().unwrap());

    // The prompt that follows: first hook evidence, and the observed permission mode.
    let prompt = read_json(&dir.join("02-UserPromptSubmit.json"));
    let out = s.on_hook(
        &serde_json::to_vec(&prompt["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        6,
    );
    assert_eq!(
        out[0],
        AdapterOutput::Machine(E::PromptSubmitted { subagent: false })
    );
    assert!(out.contains(&AdapterOutput::Evidence(SessionEvidence::Hook)));
    let observed = out.iter().find_map(|o| match o {
        AdapterOutput::Metadata(m) => m.observed_permission_mode,
        _ => None,
    });
    assert_eq!(observed, Some(PermissionMode::Auto));
    // Evidence is reported once per launch.
    let out = s.on_hook(
        &serde_json::to_vec(&prompt["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        7,
    );
    assert!(!out.iter().any(|o| matches!(o, AdapterOutput::Evidence(_))));

    // Tool start with its id and name.
    let pre = read_json(&dir.join("03-PreToolUse-Bash.json"));
    let out = s.on_hook(
        &serde_json::to_vec(&pre["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        8,
    );
    assert_eq!(
        out[0],
        AdapterOutput::Machine(E::ToolStarted {
            tool_use_id: pre["body"]["tool_use_id"].as_str().map(str::to_owned),
            tool_name: "Bash".into(),
            subagent: false
        })
    );

    // Idle prompt, and the subagent stop that is not registered in production.
    let idle = read_json(&dir.join("09-Notification-idle_prompt.json"));
    assert_eq!(
        machine_of(&s.on_hook(
            &serde_json::to_vec(&idle["body"]).unwrap(),
            &switchyard_agent::DeliveryContext::default(),
            9
        )),
        vec![E::IdlePrompt]
    );
    let sub = read_json(&dir.join("08-SubagentStop.json"));
    assert_eq!(
        machine_of(&s.on_hook(
            &serde_json::to_vec(&sub["body"]).unwrap(),
            &switchyard_agent::DeliveryContext::default(),
            10
        )),
        vec![E::OtherHook {
            name: "SubagentStop".into(),
            subagent: true
        }]
    );
}

#[test]
fn a_rejected_call_in_a_batch_is_counted_only_without_a_pre_tool_use() {
    // 2.1.273 resume: the call was blocked before it ran, so no PreToolUse preceded it.
    let batch = read_json(&fixtures().join("hooks/resume/02-PostToolBatch.json"));
    let id: Uuid = batch["body"]["session_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut s = ClaudeSession::new(Some(id));
    let out = s.on_hook(
        &serde_json::to_vec(&batch["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        1,
    );
    assert_eq!(
        machine_of(&out),
        vec![E::ToolBatchFinished {
            rejected_calls: 1,
            subagent: false
        }]
    );
    // The same call after its PreToolUse is a tool that ran and failed: not rejected.
    let mut s = ClaudeSession::new(Some(id));
    let call_id = batch["body"]["tool_calls"][0]["tool_use_id"]
        .as_str()
        .unwrap();
    let pre = serde_json::json!({
        "session_id": id.to_string(), "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_use_id": call_id
    });
    s.on_hook(
        &serde_json::to_vec(&pre).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        1,
    );
    let out = s.on_hook(
        &serde_json::to_vec(&batch["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        2,
    );
    assert_eq!(
        machine_of(&out),
        vec![E::ToolBatchFinished {
            rejected_calls: 0,
            subagent: false
        }]
    );
}

#[test]
fn session_end_is_never_evidence_and_a_refused_resume_stays_a_session_end() {
    // 2.1.273 failed-bad-resume: SessionEnd(other) only, with the refused session id.
    let end = read_json(&fixtures().join("hooks/failed-bad-resume/00-SessionEnd-other.json"));
    let id: Uuid = end["body"]["session_id"].as_str().unwrap().parse().unwrap();
    let mut s = ClaudeSession::new(Some(id));
    let out = s.on_hook(
        &serde_json::to_vec(&end["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        1,
    );
    assert_eq!(
        machine_of(&out),
        vec![E::SessionEnded {
            reason: "other".into()
        }]
    );
    assert!(!out.iter().any(|o| matches!(o, AdapterOutput::Evidence(_))));
}

#[test]
fn a_hook_of_another_cli_session_is_dropped_and_counted() {
    let start = read_json(&fixtures().join("2.1.326/hooks/main/02-UserPromptSubmit.json"));
    let other = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
    let mut s = ClaudeSession::new(Some(other));
    let out = s.on_hook(
        &serde_json::to_vec(&start["body"]).unwrap(),
        &switchyard_agent::DeliveryContext::default(),
        1,
    );
    assert!(out.is_empty());
    assert_eq!(s.dropped_count(), 1);
    // Garbage is dropped too.
    assert!(
        s.on_hook(
            b"not json",
            &switchyard_agent::DeliveryContext::default(),
            2
        )
        .is_empty()
    );
    assert_eq!(s.dropped_count(), 2);
}

#[test]
fn a_session_start_with_a_new_id_after_clear_resume_or_fork_changes_the_session() {
    let old = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
    let new = Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap();
    for source in ["clear", "resume", "fork"] {
        let mut s = ClaudeSession::new(Some(old));
        let body = serde_json::json!({
            "session_id": new.to_string(), "hook_event_name": "SessionStart", "source": source
        });
        let out = s.on_hook(
            &serde_json::to_vec(&body).unwrap(),
            &switchyard_agent::DeliveryContext::default(),
            1,
        );
        assert_eq!(
            out[0],
            AdapterOutput::CliSessionIdChanged { new_id: new },
            "{source}"
        );
        assert_eq!(
            out[1],
            AdapterOutput::Machine(E::SessionStarted {
                source: source.into()
            })
        );
        assert_eq!(s.cli_session_id(), Some(new));
        assert_eq!(s.dropped_count(), 0);
    }
    // `startup` and `compact` with a different id are foreign.
    for source in ["startup", "compact"] {
        let mut s = ClaudeSession::new(Some(old));
        let body = serde_json::json!({
            "session_id": new.to_string(), "hook_event_name": "SessionStart", "source": source
        });
        assert!(
            s.on_hook(
                &serde_json::to_vec(&body).unwrap(),
                &switchyard_agent::DeliveryContext::default(),
                1
            )
            .is_empty()
        );
        assert_eq!(s.dropped_count(), 1);
    }
}

#[test]
fn replaying_a_whole_recorded_session_gives_the_expected_event_stream() {
    // 2.1.326 main: the registered events only (the replay recipe drops the others).
    let dir = fixtures().join("2.1.326/hooks/main");
    let files = files_in(&dir);
    let id: Uuid = read_json(&files[0])["body"]["session_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut s = ClaudeSession::new(Some(id));
    let mut names = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let w = read_json(f);
        let name = w["body"]["hook_event_name"].as_str().unwrap().to_owned();
        if matches!(
            name.as_str(),
            "InstructionsLoaded" | "MessageDisplay" | "SubagentStop"
        ) {
            continue;
        }
        let out = s.on_hook(
            &serde_json::to_vec(&w["body"]).unwrap(),
            &switchyard_agent::DeliveryContext::default(),
            i as i64,
        );
        names.extend(machine_of(&out).into_iter().map(|e| match e {
            E::SessionStarted { .. } => "sessionStarted",
            E::PromptSubmitted { .. } => "promptSubmitted",
            E::ToolStarted { .. } => "toolStarted",
            E::ToolSucceeded { .. } => "toolSucceeded",
            E::ToolFailed { .. } => "toolFailed",
            E::ToolBatchFinished { .. } => "toolBatchFinished",
            E::TurnStopped { .. } => "turnStopped",
            E::IdlePrompt => "idlePrompt",
            E::SessionEnded { .. } => "sessionEnded",
            E::OtherHook { .. } => "otherHook",
            other => panic!("unexpected {other:?}"),
        }));
    }
    assert_eq!(
        names,
        [
            "sessionStarted",
            "promptSubmitted",
            "toolStarted",
            "toolFailed",
            "toolBatchFinished",
            "turnStopped",
            "idlePrompt",
            "promptSubmitted",
            "toolStarted",
            "toolSucceeded",
            "toolBatchFinished",
            "turnStopped",
            "idlePrompt",
            "sessionEnded"
        ]
    );
}
