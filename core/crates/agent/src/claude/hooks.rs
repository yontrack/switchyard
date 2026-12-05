//! Hook payloads to `MachineEvent`s (`adapter.md` section 5.5).
//!
//! Parsing is typed and takes only the fields the mapping needs, so a `PostToolUse` body that
//! carries a whole file in `tool_response` is never copied. Nothing here logs or stores a body.

use std::collections::HashSet;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use switchyard_model::{ModelInfo, PermissionMode};
use switchyard_state::MachineEvent;

/// A field whose type may be wrong: a mismatch reads as absent instead of failing the body.
/// Only used for small fields.
#[derive(Debug, Clone)]
pub(crate) struct Soft<T>(pub Option<T>);

impl<T> Default for Soft<T> {
    fn default() -> Self {
        Soft(None)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Soft<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(Soft(serde_json::from_value(v).ok()))
    }
}

/// `model` is a plain string in `SessionStart` (O: `2.1.326/hooks/main/00-SessionStart-startup.json`)
/// and an object in the status line.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum ModelField {
    Id(String),
    Object {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        display_name: Option<String>,
    },
}

impl ModelField {
    pub(crate) fn into_info(self) -> Option<ModelInfo> {
        let (id, display_name) = match self {
            ModelField::Id(id) => (Some(id), None),
            ModelField::Object { id, display_name } => (id, display_name),
        };
        let id = id.filter(|s| !s.is_empty())?;
        Some(ModelInfo { id, display_name })
    }
}

#[derive(Deserialize)]
struct HookBody {
    #[serde(default)]
    session_id: Soft<String>,
    #[serde(default)]
    transcript_path: Soft<String>,
    #[serde(default)]
    hook_event_name: Soft<String>,
    #[serde(default)]
    agent_id: Soft<String>,
    #[serde(default)]
    permission_mode: Soft<String>,
    #[serde(default)]
    source: Soft<String>,
    #[serde(default)]
    model: Soft<ModelField>,
    #[serde(default)]
    tool_name: Soft<String>,
    #[serde(default)]
    tool_use_id: Soft<String>,
    #[serde(default)]
    is_interrupt: Soft<bool>,
    #[serde(default)]
    notification_type: Soft<String>,
    #[serde(default)]
    error: Soft<String>,
    #[serde(default)]
    reason: Soft<String>,
    /// `Stop` (and `SubagentStop`) only. An entry's `description` and `command` are never
    /// kept: only `type` and `status` are read.
    #[serde(default)]
    background_tasks: Soft<Vec<Soft<BackgroundTask>>>,
}

/// Only `PostToolBatch` needs these, and `tool_response` is borrowed, never copied.
#[derive(Deserialize)]
struct BatchBody<'a> {
    #[serde(default, borrow)]
    tool_calls: Vec<BatchCall<'a>>,
}

#[derive(Deserialize)]
struct BatchCall<'a> {
    #[serde(default)]
    tool_use_id: Soft<String>,
    #[serde(default, borrow)]
    tool_response: Option<&'a serde_json::value::RawValue>,
}

#[derive(Deserialize)]
struct BackgroundTask {
    #[serde(default, rename = "type")]
    kind: Soft<String>,
    #[serde(default)]
    status: Soft<String>,
}

/// Background task types whose completion wakes the main agent: subagents, workflows and
/// shells (issue #25, owner's decision). A shell that never ends, such as a dev server, keeps
/// the card running. Monitors and the other types are left out.
const BACKGROUND_TASK_TYPES: &[&str] = &["subagent", "workflow", "shell"];

/// Statuses of a task that no longer runs. The docs leave the values open, so any other
/// status, or none, counts as in flight.
const FINISHED_TASK_STATUSES: &[&str] = &[
    "completed",
    "failed",
    "killed",
    "stopped",
    "cancelled",
    "canceled",
];

/// The number of background tasks in flight in a `Stop` body (`adapter.md` section 5.5).
fn count_background_tasks(tasks: Option<Vec<Soft<BackgroundTask>>>) -> u32 {
    let running = tasks
        .unwrap_or_default()
        .into_iter()
        .filter_map(|t| t.0)
        .filter(|t| {
            t.kind
                .0
                .as_deref()
                .is_some_and(|k| BACKGROUND_TASK_TYPES.contains(&k))
                && !t
                    .status
                    .0
                    .as_deref()
                    .is_some_and(|s| FINISHED_TASK_STATUSES.contains(&s))
        })
        .count();
    u32::try_from(running).unwrap_or(u32::MAX)
}

/// The first characters of the JSON text of a rejected call's `tool_response` string.
const TOOL_USE_ERROR_PREFIX: &str = "\"<tool_use_error>";

/// The parts of a hook body the adapter uses. Small, owned.
#[derive(Clone, Default)]
pub(crate) struct ParsedHook {
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub event_name: String,
    pub subagent: bool,
    pub permission_mode: Option<PermissionMode>,
    pub source: Option<String>,
    pub model: Option<ModelInfo>,
    pub tool_name: Option<String>,
    pub tool_use_id: Option<String>,
    pub is_interrupt: bool,
    pub notification_type: Option<String>,
    pub error: Option<String>,
    pub reason: Option<String>,
    /// `(tool_use_id, tool_response is a string starting with <tool_use_error>)` per call.
    pub batch: Vec<(Option<String>, bool)>,
    /// `Stop` only: background tasks still in flight.
    pub background_tasks: u32,
}

// Written by hand: `error`, `reason` and the transcript path come from the CLI and can hold
// content. Presence and length only.
impl std::fmt::Debug for ParsedHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParsedHook")
            .field("session_id", &self.session_id)
            .field("transcript_path", &self.transcript_path.is_some())
            .field("event_name", &self.event_name)
            .field("subagent", &self.subagent)
            .field("permission_mode", &self.permission_mode)
            .field("source", &self.source)
            .field("model", &self.model)
            .field("tool_name", &self.tool_name)
            .field("tool_use_id", &self.tool_use_id)
            .field("is_interrupt", &self.is_interrupt)
            .field("notification_type", &self.notification_type)
            .field("error_len", &self.error.as_ref().map(String::len))
            .field("reason_len", &self.reason.as_ref().map(String::len))
            .field("batch", &self.batch.len())
            .field("background_tasks", &self.background_tasks)
            .finish()
    }
}

/// serde reads a JSON array as the fields of a struct, so every parser checks for `{` first.
pub(crate) fn is_json_object(bytes: &[u8]) -> bool {
    bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

/// `None` if the body is not a JSON object or has no event name.
pub(crate) fn parse_hook(body: &[u8]) -> Option<ParsedHook> {
    if !is_json_object(body) {
        return None;
    }
    let b: HookBody = serde_json::from_slice(body).ok()?;
    let event_name = b.hook_event_name.0.filter(|s| !s.is_empty())?;
    let batch = if event_name == "PostToolBatch" {
        serde_json::from_slice::<BatchBody>(body)
            .map(|b| {
                b.tool_calls
                    .into_iter()
                    .map(|c| {
                        let rejected = c
                            .tool_response
                            .is_some_and(|r| r.get().starts_with(TOOL_USE_ERROR_PREFIX));
                        (c.tool_use_id.0, rejected)
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let background_tasks = if event_name == "Stop" {
        count_background_tasks(b.background_tasks.0)
    } else {
        0
    };
    Some(ParsedHook {
        session_id: b.session_id.0,
        transcript_path: b.transcript_path.0,
        event_name,
        subagent: b.agent_id.0.is_some_and(|s| !s.is_empty()),
        permission_mode: b
            .permission_mode
            .0
            .as_deref()
            .and_then(parse_permission_mode),
        source: b.source.0,
        model: b.model.0.and_then(ModelField::into_info),
        tool_name: b.tool_name.0,
        tool_use_id: b.tool_use_id.0,
        is_interrupt: b.is_interrupt.0.unwrap_or(false),
        notification_type: b.notification_type.0,
        error: b.error.0,
        reason: b.reason.0,
        batch,
        background_tasks,
    })
}

/// `manual` is the documented alias of `default` (`adapter.md` section 5.3).
pub fn parse_permission_mode(s: &str) -> Option<PermissionMode> {
    Some(match s {
        "default" | "manual" => PermissionMode::Default,
        "acceptEdits" => PermissionMode::AcceptEdits,
        "auto" => PermissionMode::Auto,
        "bypassPermissions" => PermissionMode::BypassPermissions,
        "dontAsk" => PermissionMode::DontAsk,
        "plan" => PermissionMode::Plan,
        _ => return None,
    })
}

/// The string passed to `--permission-mode`: the wire value, never `manual`.
pub fn permission_mode_arg(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Default => "default",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Auto => "auto",
        PermissionMode::BypassPermissions => "bypassPermissions",
        PermissionMode::DontAsk => "dontAsk",
        PermissionMode::Plan => "plan",
    }
}

/// Map one parsed hook to its machine event. `seen_tools` holds the `tool_use_id`s of the
/// `PreToolUse` hooks of this launch; a `PostToolBatch` call outside it that failed with
/// `<tool_use_error>` was rejected before running (`resume/02-PostToolBatch.json`).
pub(crate) fn map_event(p: &ParsedHook, seen_tools: &mut HashSet<String>) -> MachineEvent {
    let subagent = p.subagent;
    let tool_name = || p.tool_name.clone().unwrap_or_else(|| "unknown".to_owned());
    match p.event_name.as_str() {
        "SessionStart" => MachineEvent::SessionStarted {
            source: p.source.clone().unwrap_or_else(|| "startup".to_owned()),
        },
        "UserPromptSubmit" => MachineEvent::PromptSubmitted { subagent },
        "PreToolUse" => {
            if let Some(id) = &p.tool_use_id {
                if seen_tools.len() >= 10_000 {
                    seen_tools.clear();
                }
                seen_tools.insert(id.clone());
            }
            MachineEvent::ToolStarted {
                tool_use_id: p.tool_use_id.clone(),
                tool_name: tool_name(),
                subagent,
            }
        }
        "PostToolUse" => MachineEvent::ToolSucceeded {
            tool_use_id: p.tool_use_id.clone(),
            subagent,
        },
        "PostToolUseFailure" => MachineEvent::ToolFailed {
            tool_use_id: p.tool_use_id.clone(),
            is_interrupt: p.is_interrupt,
            subagent,
        },
        "PostToolBatch" => {
            let mut rejected_calls = 0u32;
            for (id, error_response) in &p.batch {
                let seen = id.as_ref().is_some_and(|id| seen_tools.remove(id));
                if !seen && *error_response {
                    rejected_calls += 1;
                }
            }
            MachineEvent::ToolBatchFinished {
                rejected_calls,
                subagent,
            }
        }
        "PermissionRequest" => MachineEvent::PermissionRequested {
            tool_name: tool_name(),
            subagent,
        },
        "PermissionDenied" => MachineEvent::PermissionDenied {
            tool_name: tool_name(),
            tool_use_id: p.tool_use_id.clone(),
            reason: p.reason.clone(),
            subagent,
        },
        "Notification" => match p.notification_type.as_deref() {
            Some("idle_prompt") => MachineEvent::IdlePrompt,
            Some("quota_auto_resume_fired") => MachineEvent::QuotaAutoResumed,
            other => MachineEvent::OtherHook {
                name: format!("Notification:{}", other.unwrap_or("")),
                subagent,
            },
        },
        // Contracts README erratum 16: a `Stop` with a non-empty `agent_id` is a subagent's and
        // maps to `otherHook`, not `turnStopped` (untested against the real CLI).
        "Stop" if !subagent => MachineEvent::TurnStopped {
            background_tasks: p.background_tasks,
        },
        "StopFailure" => MachineEvent::TurnFailed {
            error: p.error.clone().unwrap_or_else(|| "unknown".to_owned()),
        },
        "SessionEnd" => MachineEvent::SessionEnded {
            reason: p.reason.clone().unwrap_or_else(|| "other".to_owned()),
        },
        other => MachineEvent::OtherHook {
            name: other.to_owned(),
            subagent,
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parsed_hook_debug_never_shows_free_text() {
        let marker = format!("MARK-{}", uuid::Uuid::new_v4().simple());
        let hook = super::ParsedHook {
            error: Some(marker.clone()),
            reason: Some(marker.clone()),
            transcript_path: Some(marker.clone()),
            ..Default::default()
        };
        let text = format!("{hook:?}");
        assert!(!text.contains(&marker), "{text}");
    }

    use super::*;

    fn parse(json: &str) -> ParsedHook {
        parse_hook(json.as_bytes()).expect("parses")
    }

    #[test]
    fn subagent_is_a_non_empty_agent_id() {
        assert!(parse(r#"{"hook_event_name":"PreToolUse","agent_id":"a1"}"#).subagent);
        assert!(!parse(r#"{"hook_event_name":"PreToolUse","agent_id":""}"#).subagent);
        assert!(!parse(r#"{"hook_event_name":"PreToolUse"}"#).subagent);
        assert!(!parse(r#"{"hook_event_name":"PreToolUse","agent_id":7}"#).subagent);
    }

    #[test]
    fn wrong_types_in_small_fields_read_as_absent() {
        let p = parse(
            r#"{"hook_event_name":"PostToolUseFailure","tool_use_id":5,"is_interrupt":"yes","model":7}"#,
        );
        assert_eq!(p.tool_use_id, None);
        assert!(!p.is_interrupt);
        assert_eq!(p.model, None);
    }

    #[test]
    fn bodies_without_an_event_name_or_not_json_are_refused() {
        assert!(parse_hook(b"{}").is_none());
        assert!(parse_hook(b"[1]").is_none());
        assert!(parse_hook(b"not json").is_none());
        assert!(parse_hook(br#"{"hook_event_name":""}"#).is_none());
    }

    #[test]
    fn model_may_be_a_string_or_an_object() {
        let p = parse(r#"{"hook_event_name":"SessionStart","model":"some-model"}"#);
        assert_eq!(p.model.unwrap().id, "some-model");
        let p =
            parse(r#"{"hook_event_name":"SessionStart","model":{"id":"x","display_name":"X"}}"#);
        let m = p.model.unwrap();
        assert_eq!((m.id.as_str(), m.display_name.as_deref()), ("x", Some("X")));
    }

    #[test]
    fn permission_mode_strings() {
        assert_eq!(
            parse_permission_mode("manual"),
            Some(PermissionMode::Default)
        );
        assert_eq!(
            parse_permission_mode("default"),
            Some(PermissionMode::Default)
        );
        assert_eq!(parse_permission_mode("weird"), None);
        for m in [
            PermissionMode::Default,
            PermissionMode::AcceptEdits,
            PermissionMode::Auto,
            PermissionMode::BypassPermissions,
            PermissionMode::DontAsk,
            PermissionMode::Plan,
        ] {
            assert_eq!(parse_permission_mode(permission_mode_arg(m)), Some(m));
        }
    }

    #[test]
    fn batch_counts_calls_rejected_before_running() {
        let mut seen = HashSet::new();
        let pre = parse(r#"{"hook_event_name":"PreToolUse","tool_use_id":"a","tool_name":"Bash"}"#);
        map_event(&pre, &mut seen);
        let batch = parse(
            r#"{"hook_event_name":"PostToolBatch","tool_calls":[
                {"tool_use_id":"a","tool_response":"<tool_use_error>ran and failed"},
                {"tool_use_id":"b","tool_response":"<tool_use_error>blocked"},
                {"tool_use_id":"c","tool_response":"fine"},
                {"tool_use_id":"d","tool_response":{"k":"<tool_use_error>"}}]}"#,
        );
        match map_event(&batch, &mut seen) {
            MachineEvent::ToolBatchFinished {
                rejected_calls,
                subagent,
            } => assert_eq!((rejected_calls, subagent), (1, false)),
            e => panic!("{e:?}"),
        }
        assert!(seen.is_empty(), "batched ids are forgotten");
    }

    fn stopped_with(background_tasks: &str) -> MachineEvent {
        let json = format!(r#"{{"hook_event_name":"Stop","background_tasks":{background_tasks}}}"#);
        map_event(&parse(&json), &mut HashSet::new())
    }

    fn stopped(background_tasks: u32) -> MachineEvent {
        MachineEvent::TurnStopped { background_tasks }
    }

    #[test]
    fn stop_counts_the_background_tasks_still_in_flight() {
        assert_eq!(
            stopped_with(
                r#"[{"id":"a1","type":"subagent","status":"running","description":"Core work","agent_type":"core-engineer"},
                    {"id":"a2","type":"subagent","status":"running","description":"UI work"},
                    {"id":"w1","type":"workflow","status":"running","name":"review"}]"#
            ),
            stopped(3)
        );
    }

    #[test]
    fn background_shells_count_alone_or_with_agents() {
        assert_eq!(
            stopped_with(
                r#"[{"id":"s1","type":"shell","status":"running","command":"cargo build"},
                    {"id":"s2","type":"shell","status":"running","command":"npm test"}]"#
            ),
            stopped(2)
        );
        assert_eq!(
            stopped_with(
                r#"[{"id":"s1","type":"shell","status":"running","command":"npm run dev"},
                    {"id":"a1","type":"subagent","status":"running"},
                    {"id":"s2","type":"shell","status":"completed","command":"ls"}]"#
            ),
            stopped(2)
        );
    }

    #[test]
    fn monitors_and_other_task_types_do_not_count() {
        assert_eq!(
            stopped_with(
                r#"[{"id":"m1","type":"monitor","status":"running"},
                    {"id":"t1","type":"teammate","status":"running"},
                    {"id":"c1","type":"cloud session","status":"running"},
                    {"id":"p1","type":"MCP task","status":"running"},
                    {"id":"a1","type":"subagent","status":"running"}]"#
            ),
            stopped(1)
        );
    }

    #[test]
    fn finished_background_tasks_do_not_count() {
        assert_eq!(
            stopped_with(
                r#"[{"id":"a1","type":"subagent","status":"completed"},
                    {"id":"a2","type":"subagent","status":"failed"},
                    {"id":"a3","type":"subagent","status":"killed"}]"#
            ),
            stopped(0)
        );
    }

    #[test]
    fn missing_or_malformed_background_tasks_count_as_none() {
        let mut seen = HashSet::new();
        assert_eq!(
            map_event(&parse(r#"{"hook_event_name":"Stop"}"#), &mut seen),
            stopped(0)
        );
        assert_eq!(stopped_with(r#""oops""#), stopped(0));
        assert_eq!(stopped_with("[]"), stopped(0));
        assert_eq!(
            stopped_with(r#"[7, {"type":3}, {"status":"running"}]"#),
            stopped(0)
        );
    }

    #[test]
    fn notification_types_and_unknown_events() {
        let mut seen = HashSet::new();
        let mut ev = |json: &str| map_event(&parse(json), &mut seen);
        assert_eq!(
            ev(r#"{"hook_event_name":"Notification","notification_type":"idle_prompt"}"#),
            MachineEvent::IdlePrompt
        );
        assert_eq!(
            ev(
                r#"{"hook_event_name":"Notification","notification_type":"quota_auto_resume_fired"}"#
            ),
            MachineEvent::QuotaAutoResumed
        );
        assert_eq!(
            ev(r#"{"hook_event_name":"Notification","notification_type":"permission_prompt"}"#),
            MachineEvent::OtherHook {
                name: "Notification:permission_prompt".into(),
                subagent: false
            }
        );
        assert_eq!(
            ev(r#"{"hook_event_name":"SubagentStop","agent_id":"x"}"#),
            MachineEvent::OtherHook {
                name: "SubagentStop".into(),
                subagent: true
            }
        );
        assert_eq!(
            ev(r#"{"hook_event_name":"Stop","agent_id":"x"}"#),
            MachineEvent::OtherHook {
                name: "Stop".into(),
                subagent: true
            }
        );
    }
}
