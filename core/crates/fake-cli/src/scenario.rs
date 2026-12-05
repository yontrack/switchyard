//! Scenario file format (`docs/contracts/fake-cli.md` section 3).
//!
//! Unknown fields are rejected everywhere. The `Step` type is a union tagged by `do`
//! plus the common fields `id`, `afterMs` and `note`, so serde's `deny_unknown_fields`
//! cannot be used for it (it does not work with `flatten`); `Step::from_value` checks
//! the key set per `do` by hand instead.

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::Path;

pub const SESSION_STATES: &[&str] = &[
    "draft",
    "starting",
    "running",
    "needsPermission",
    "waitingForMe",
    "stuck",
    "failed",
    "ended",
    "stopped",
];
pub const STUCK_KINDS: &[&str] = &[
    "silence",
    "toolTimeout",
    "repeatedToolFailures",
    "rateLimit",
];
pub const NOTICE_KINDS: &[&str] = &[
    "answerPromptInTerminal",
    "degradedMode",
    "permissionDenied",
    "turnError",
    "sharedWorkingDirectory",
    "remoteControlInactive",
    "cliVersionUntested",
    "transcriptUnavailable",
];
pub const NOTIFICATION_KINDS: &[&str] = &[
    "needsPermission",
    "waitingForMe",
    "stuck",
    "failed",
    "answerPrompt",
];
pub const APP_ACTIONS: &[&str] = &[
    "stop",
    "quit",
    "resume",
    "restart",
    "typeAnswer",
    "crash",
    "relaunch",
    "remoteControlOn",
    "remoteControlOff",
];
pub const TIMERS: &[&str] = &["startupNotice", "degraded", "silence", "toolTimeout"];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSpec {
    pub id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
}

impl Default for ModelSpec {
    fn default() -> Self {
        ModelSpec {
            id: "fake-model".into(),
            display_name: "Fake".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signals {
    #[serde(rename = "SIGTERM")]
    pub sigterm: Option<Vec<Step>>,
    #[serde(rename = "SIGHUP")]
    pub sighup: Option<Vec<Step>>,
    #[serde(rename = "SIGINT")]
    pub sigint: Option<Vec<Step>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Expectation {
    pub after_step: Option<String>,
    pub app_action: Option<String>,
    pub state: Option<String>,
    pub stuck_reason: Option<String>,
    pub notices: Option<Vec<String>>,
    /// Absent: no assertion. Present as JSON `null`: assert that no notification fires.
    #[serde(default, deserialize_with = "double_option")]
    pub notification: Option<Option<String>>,
    pub resumable: Option<bool>,
    pub restartable: Option<bool>,
    pub tool_in_flight: Option<bool>,
    pub background_tasks: Option<u32>,
    pub session_end_reason: Option<String>,
    pub within_ms: Option<u64>,
    pub advance_timer: Option<String>,
    /// `CardSummary.remoteControl`, only the fields given (read by the e2e harness).
    pub remote_control: Option<RemoteControlExpect>,
    pub advance_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteControlExpect {
    pub requested: Option<bool>,
    pub active: Option<bool>,
    /// Absent: no assertion. JSON `null`: assert no pending command.
    #[serde(default, deserialize_with = "double_option")]
    pub pending: Option<Option<String>>,
}

/// Whether a scenario's Remote Control connects when the CLI is launched with the flag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteControlMode {
    #[default]
    Connect,
    Unavailable,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(d)?))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Scenario {
    pub name: String,
    pub description: String,
    pub rows: Vec<String>,
    pub version: Option<String>,
    pub model: Option<ModelSpec>,
    pub permission_mode: Option<String>,
    pub resume: Option<String>,
    pub signals: Option<Signals>,
    #[serde(default)]
    pub remote_control: RemoteControlMode,
    pub steps: Vec<Step>,
    pub expect: Vec<Expectation>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    #[serde(rename = "cacheRead")]
    pub cache_read: u64,
    #[serde(rename = "cacheCreation")]
    pub cache_creation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum KillSignal {
    #[serde(rename = "SIGKILL")]
    Kill,
    #[serde(rename = "SIGTERM")]
    Term,
    #[serde(rename = "SIGHUP")]
    Hup,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Hook {
        event: String,
        fields: Option<Map<String, Value>>,
        fixture: Option<String>,
        token: Option<TokenKind>,
        expect_status: Option<u16>,
    },
    StatusLine {
        fields: Option<Map<String, Value>>,
        fixture: Option<String>,
    },
    Transcript {
        record: Option<Map<String, Value>>,
        fixture: Option<String>,
        index: Option<usize>,
    },
    Output {
        text: Option<String>,
        base64: Option<String>,
    },
    Spinner {
        duration_ms: u64,
        rate_hz: Option<f64>,
    },
    WaitInput {
        #[serde(rename = "match")]
        matcher: String,
        timeout_ms: Option<u64>,
        on_timeout: Option<OnTimeout>,
    },
    Cost {
        usd: f64,
        tokens: Option<Tokens>,
    },
    CostState,
    Exit {
        code: i32,
    },
    KillSelf {
        signal: KillSignal,
    },
    Hang,
    RemoteControl {
        connected: bool,
    },
}

/// Which launch's token a `hook` step presents (fake-cli.md section 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenKind {
    Current,
    PreviousLaunch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnTimeout {
    Fail,
    Continue,
}

#[derive(Debug, Clone)]
pub struct Step {
    pub id: Option<String>,
    pub after_ms: u64,
    pub note: Option<String>,
    pub action: Action,
}

#[derive(Deserialize)]
struct StepRaw {
    id: Option<String>,
    #[serde(rename = "afterMs")]
    after_ms: Option<u64>,
    note: Option<String>,
    #[serde(flatten)]
    action: Action,
}

const COMMON: &[&str] = &["do", "id", "afterMs", "note"];

fn allowed_keys(action: &str) -> Option<&'static [&'static str]> {
    Some(match action {
        "hook" => &["event", "fields", "fixture", "token", "expectStatus"],
        "statusLine" => &["fields", "fixture"],
        "transcript" => &["record", "fixture", "index"],
        "output" => &["text", "base64"],
        "spinner" => &["durationMs", "rateHz"],
        "waitInput" => &["match", "timeoutMs", "onTimeout"],
        "cost" => &["usd", "tokens"],
        "costState" | "hang" => &[],
        "exit" => &["code"],
        "killSelf" => &["signal"],
        "remoteControl" => &["connected"],
        _ => return None,
    })
}

impl Step {
    pub fn from_value(v: &Value) -> Result<Step, String> {
        let obj = v.as_object().ok_or("a step must be a JSON object")?;
        let kind = obj
            .get("do")
            .and_then(Value::as_str)
            .ok_or("a step needs a string field `do`")?;
        let allowed = allowed_keys(kind).ok_or_else(|| format!("unknown step kind `{kind}`"))?;
        for key in obj.keys() {
            if !COMMON.contains(&key.as_str()) && !allowed.contains(&key.as_str()) {
                return Err(format!("step `{kind}`: unknown field `{key}`"));
            }
        }
        let raw: StepRaw =
            serde_json::from_value(v.clone()).map_err(|e| format!("step `{kind}`: {e}"))?;
        Ok(Step {
            id: raw.id,
            after_ms: raw.after_ms.unwrap_or(0),
            note: raw.note,
            action: raw.action,
        })
    }
}

impl<'de> Deserialize<'de> for Step {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Step::from_value(&v).map_err(serde::de::Error::custom)
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn valid_row(r: &str) -> bool {
    // T01 .. T99 with an optional lowercase letter suffix (T01b, T35b, T51e).
    let b = r.as_bytes();
    b.len() >= 3
        && b[0] == b'T'
        && b[1].is_ascii_digit()
        && b[2].is_ascii_digit()
        && (b.len() == 3 || (b.len() == 4 && b[3].is_ascii_lowercase()))
}

impl Scenario {
    /// Parse and validate a scenario file's text. `file_stem` is the file name without `.json`.
    pub fn parse(text: &str, file_stem: &str) -> Result<Scenario, String> {
        let s: Scenario = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let problems = s.validate(file_stem);
        if problems.is_empty() {
            Ok(s)
        } else {
            Err(problems.join("; "))
        }
    }

    pub fn load(dir: &Path, name: &str) -> Result<Scenario, LoadError> {
        if !valid_name(name) {
            return Err(LoadError::Unknown);
        }
        let path = dir.join(format!("{name}.json"));
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::Unknown),
            Err(e) => return Err(LoadError::Invalid(format!("{}: {e}", path.display()))),
        };
        Scenario::parse(&text, name)
            .map_err(|e| LoadError::Invalid(format!("{}: {e}", path.display())))
    }

    pub fn validate(&self, file_stem: &str) -> Vec<String> {
        let mut p = Vec::new();
        if self.name != file_stem {
            p.push(format!(
                "name `{}` must equal the file name `{file_stem}`",
                self.name
            ));
        }
        if !valid_name(&self.name) {
            p.push("name may only use letters, digits, `-` and `_`".into());
        }
        if self.description.trim().is_empty() {
            p.push("description is empty".into());
        }
        for r in &self.rows {
            if !valid_row(r) {
                p.push(format!(
                    "row `{r}` is not a state-machine row id like T01 or T35b"
                ));
            }
        }
        if let Some(m) = &self.permission_mode
            && !crate::args::PERMISSION_MODES.contains(&m.as_str())
        {
            p.push(format!("permissionMode `{m}` is not a CLI permission mode"));
        }
        if let Some(r) = &self.resume
            && !valid_name(r)
        {
            p.push(format!("resume `{r}` is not a valid scenario name"));
        }
        let mut ids = HashSet::new();
        self.validate_steps("steps", &self.steps, false, &mut ids, &mut p);
        if let Some(sig) = &self.signals {
            let mut ignore = HashSet::new();
            for (n, list) in [
                ("signals.SIGTERM", &sig.sigterm),
                ("signals.SIGHUP", &sig.sighup),
                ("signals.SIGINT", &sig.sigint),
            ] {
                if let Some(list) = list {
                    self.validate_steps(n, list, true, &mut ignore, &mut p);
                }
            }
        }
        for (i, e) in self.expect.iter().enumerate() {
            let at = format!("expect[{i}]");
            if let Some(id) = &e.after_step
                && !ids.contains(id.as_str())
            {
                p.push(format!("{at}: afterStep `{id}` is not a step id"));
            }
            check_enum(&at, "state", e.state.as_deref(), SESSION_STATES, &mut p);
            check_enum(
                &at,
                "stuckReason",
                e.stuck_reason.as_deref(),
                STUCK_KINDS,
                &mut p,
            );
            check_enum(
                &at,
                "appAction",
                e.app_action.as_deref(),
                APP_ACTIONS,
                &mut p,
            );
            check_enum(
                &at,
                "advanceTimer",
                e.advance_timer.as_deref(),
                TIMERS,
                &mut p,
            );
            if let Some(Some(n)) = &e.notification {
                check_enum(&at, "notification", Some(n), NOTIFICATION_KINDS, &mut p);
            }
            if let Some(Some(k)) = e.remote_control.as_ref().and_then(|r| r.pending.as_ref()) {
                check_enum(
                    &at,
                    "remoteControl.pending",
                    Some(k),
                    &["connect", "openPanel"],
                    &mut p,
                );
            }
            for n in e.notices.iter().flatten() {
                check_enum(&at, "notices", Some(n), NOTICE_KINDS, &mut p);
            }
        }
        p
    }

    fn validate_steps<'a>(
        &self,
        label: &str,
        steps: &'a [Step],
        must_end: bool,
        ids: &mut HashSet<&'a str>,
        p: &mut Vec<String>,
    ) {
        for (i, s) in steps.iter().enumerate() {
            let at = format!("{label}[{i}]");
            if let Some(id) = &s.id
                && (id.is_empty() || !ids.insert(id.as_str()))
            {
                p.push(format!("{at}: step id `{id}` is empty or duplicated"));
            }
            match &s.action {
                Action::Hook {
                    event,
                    fixture,
                    token,
                    expect_status,
                    ..
                } => {
                    if event.is_empty() {
                        p.push(format!("{at}: hook event is empty"));
                    }
                    check_fixture(&at, fixture.as_deref(), p);
                    if let Some(st) = expect_status {
                        if *token != Some(TokenKind::PreviousLaunch) {
                            p.push(format!(
                                "{at}: `expectStatus` is only valid with token `previousLaunch`"
                            ));
                        }
                        if !(100..=599).contains(st) {
                            p.push(format!("{at}: expectStatus {st} is not an HTTP status"));
                        }
                    }
                }
                Action::StatusLine { fixture, .. } => check_fixture(&at, fixture.as_deref(), p),
                Action::Transcript {
                    record,
                    fixture,
                    index,
                } => {
                    check_fixture(&at, fixture.as_deref(), p);
                    if record.is_none() && fixture.is_none() {
                        p.push(format!("{at}: transcript needs `record` or `fixture`"));
                    }
                    if index.is_some() && fixture.is_none() {
                        p.push(format!("{at}: `index` needs `fixture`"));
                    }
                }
                Action::Output { text, base64 } => match (text, base64) {
                    (Some(_), None) => {}
                    (None, Some(b)) => {
                        if crate::b64::decode(b).is_none() {
                            p.push(format!("{at}: `base64` is not valid base64"));
                        }
                    }
                    _ => p.push(format!(
                        "{at}: output needs exactly one of `text`, `base64`"
                    )),
                },
                Action::Spinner { rate_hz, .. } => {
                    if let Some(r) = rate_hz
                        && !(*r > 0.0 && *r <= 1000.0)
                    {
                        p.push(format!("{at}: rateHz must be in (0, 1000]"));
                    }
                }
                Action::WaitInput { matcher, .. } => {
                    if matcher.is_empty() {
                        p.push(format!("{at}: waitInput `match` is empty"));
                    }
                }
                Action::Cost { usd, .. } if (!usd.is_finite() || *usd < 0.0) => {
                    p.push(format!("{at}: cost `usd` must be a non-negative number"));
                }
                _ => {}
            }
            let terminal = matches!(
                s.action,
                Action::Exit { .. } | Action::Hang | Action::KillSelf { .. }
            );
            if terminal && i + 1 != steps.len() {
                p.push(format!(
                    "{at}: steps after a terminal step (exit, killSelf, hang) never run"
                ));
            }
        }
        if must_end
            && !matches!(
                steps.last().map(|s| &s.action),
                Some(Action::Exit { .. } | Action::KillSelf { .. })
            )
        {
            p.push(format!(
                "{label}: a signal handler must end with exit or killSelf"
            ));
        }
    }

    /// Step id lookups used by harnesses.
    pub fn step_index(&self, id: &str) -> Option<usize> {
        self.steps.iter().position(|s| s.id.as_deref() == Some(id))
    }
}

fn check_enum(at: &str, field: &str, v: Option<&str>, allowed: &[&str], p: &mut Vec<String>) {
    if let Some(v) = v
        && !allowed.contains(&v)
    {
        p.push(format!("{at}: {field} `{v}` is not one of {allowed:?}"));
    }
}

fn check_fixture(at: &str, fixture: Option<&str>, p: &mut Vec<String>) {
    if let Some(f) = fixture {
        let path = Path::new(f);
        let bad = path.is_absolute()
            || f.contains('\\')
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir));
        if bad {
            p.push(format!(
                "{at}: fixture `{f}` must be a relative path under fixtures/ without `..`"
            ));
        }
    }
}

#[derive(Debug)]
pub enum LoadError {
    Unknown,
    Invalid(String),
}
