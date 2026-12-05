//! Scenario files (`fake-cli.md` section 3) as the harness reads them, and the run plan of each
//! scenario (cards, agent kind, chain, copied fake), which comes from the contract's tables.

use std::path::PathBuf;

use serde::{Deserialize, Deserializer};

/// `fixtures/scenarios/`, from the compile-time manifest directory.
pub fn scenario_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/scenarios")
}

/// Names of every scenario file, sorted.
pub fn scenario_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(scenario_dir())
        .expect("read fixtures/scenarios")
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "json").then(|| path.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    names.sort();
    names
}

/// The fields of a step the harness needs (the fake reads the rest).
#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(rename = "do")]
    pub kind: String,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default, rename = "match")]
    pub match_bytes: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

fn double_option<'de, D>(d: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(d)?))
}

/// The `remoteControl` expectation: only the fields given are checked
/// (`pending: null` is given, and means no pending command).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteControlExpectation {
    #[serde(default)]
    pub requested: Option<bool>,
    #[serde(default)]
    pub active: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    pub pending: Option<Option<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Expectation {
    #[serde(default)]
    pub after_step: Option<String>,
    #[serde(default)]
    pub advance_timer: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub stuck_reason: Option<String>,
    #[serde(default)]
    pub notices: Option<Vec<String>>,
    /// `Some(None)` is the explicit `null`: no notification.
    #[serde(default, deserialize_with = "double_option")]
    pub notification: Option<Option<String>>,
    #[serde(default)]
    pub tool_in_flight: Option<bool>,
    #[serde(default)]
    pub background_tasks: Option<u32>,
    #[serde(default)]
    pub session_end_reason: Option<String>,
    #[serde(default)]
    pub resumable: Option<bool>,
    #[serde(default)]
    pub restartable: Option<bool>,
    #[serde(default)]
    pub remote_control: Option<RemoteControlExpectation>,
    /// `TestClock::advance` by this many ms, after `advanceTimer`.
    #[serde(default)]
    pub advance_ms: Option<u64>,
    #[serde(default)]
    pub within_ms: Option<u64>,
    #[serde(default)]
    pub app_action: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Scenario {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub rows: Vec<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub resume: Option<String>,
    pub steps: Vec<Step>,
    pub expect: Vec<Expectation>,
}

impl Scenario {
    pub fn load(name: &str) -> Scenario {
        let path = scenario_dir().join(format!("{name}.json"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let scenario: Scenario =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        assert_eq!(
            scenario.name, name,
            "scenario name must equal its file name"
        );
        scenario
    }
}

/// How a later scenario's launch starts after its earlier scenario ran to completion
/// (`fake-cli.md` section 7.1, chain table).
#[derive(Debug, Clone)]
pub enum Chain {
    /// `session_resume`, with this prompt (`None`: no prompt).
    Resume {
        earlier: &'static str,
        prompt: Option<String>,
    },
    /// `card_update` of the draft prompt, then `session_start`.
    Restart {
        earlier: &'static str,
        draft: String,
    },
}

/// What the harness builds for one scenario.
#[derive(Debug, Clone)]
pub struct Plan {
    pub name: String,
    /// Cards running the scenario at once.
    pub cards: usize,
    /// Both cards in one in-place directory (`shared-dir`), else one directory each.
    pub shared_directory: bool,
    pub generic: bool,
    /// The scenario runs against a copy of the fake whose sidecar has this `--version`.
    pub fake_version: Option<String>,
    /// An empty draft prompt (the fake then runs `no-prompt`).
    pub empty_draft: bool,
    pub chain: Option<Chain>,
    /// The card is created titled `Remote Control card`, with the switch given (Remote Control
    /// scenarios only; `fake-cli.md` section 5).
    pub remote_control: Option<bool>,
}

impl Plan {
    pub fn for_scenario(scenario: &Scenario) -> Plan {
        let name = scenario.name.as_str();
        let chain = match name {
            "bad-resume" | "stale-hook" => Some(Chain::Resume {
                earlier: "happy-path",
                prompt: Some(format!("@scenario {name}")),
            }),
            "resume" => Some(Chain::Resume {
                earlier: "happy-path",
                prompt: None,
            }),
            "remote-control-resume" => Some(Chain::Resume {
                earlier: "remote-control-launch",
                prompt: Some("@scenario remote-control-resume".into()),
            }),
            "restart-after-decline" => Some(Chain::Restart {
                earlier: "trust-declined",
                draft: "@scenario restart-after-decline".into(),
            }),
            _ => None,
        };
        let two = matches!(name, "app-quit" | "app-quit-crash" | "shared-dir");
        Plan {
            name: name.to_owned(),
            cards: if two { 2 } else { 1 },
            shared_directory: name == "shared-dir",
            generic: name.starts_with("generic-"),
            fake_version: (name == "untested-version").then(|| {
                scenario
                    .version
                    .clone()
                    .expect("untested-version has a version")
            }),
            empty_draft: name == "no-prompt",
            chain,
            remote_control: name
                .starts_with("remote-control-")
                .then_some(name != "remote-control-mid-session"),
        }
    }
}
