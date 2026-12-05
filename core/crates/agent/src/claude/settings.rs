//! The per-launch settings file and the user's own status line (`adapter.md` section 4,
//! "Per-launch settings file", and section 5.7).
//!
//! Switchyard writes only inside the launch's runtime directory and never edits a Claude
//! settings file. The user's files are read, never written, and their contents are never
//! logged.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::platform_ops::PlatformOps;
use crate::types::SettingsLookup;
use crate::urlenc::percent_encode;

/// The twelve events the relay is registered for (D2, amended). Never registered:
/// `SubagentStart`, `SubagentStop`, `InstructionsLoaded`, `MessageDisplay`, `PreCompact`,
/// `PostCompact`, `PostModelSwitch`, `CwdChanged`, and every other event.
pub const REGISTERED_EVENTS: [&str; 12] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "PermissionRequest",
    "PermissionDenied",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

/// Seconds. The relay gives up after 1 s itself.
pub const HOOK_TIMEOUT_SECS: u64 = 3;

/// Names of the files inside the runtime directory.
pub const SETTINGS_FILE: &str = "settings.json";
pub const TOKEN_FILE: &str = "token";
pub const CHAIN_FILE: &str = "statusline-chain.json";
/// The per-launch instructions file (`adapter.md` "Per-launch instructions file").
pub const INSTRUCTIONS_FILE: &str = "instructions.md";

pub fn hook_url(endpoint: SocketAddr, card_id: &str) -> String {
    format!("http://{endpoint}/v1/hook/{}", percent_encode(card_id))
}

pub fn statusline_url(endpoint: SocketAddr, card_id: &str) -> String {
    format!(
        "http://{endpoint}/v1/statusline/{}",
        percent_encode(card_id)
    )
}

/// Everything the settings file depends on.
pub struct SettingsParams<'a> {
    pub relay_program: &'a str,
    pub endpoint: SocketAddr,
    pub card_id: &'a str,
    pub token_file: &'a str,
    /// Present when the user has a status line of their own to chain to.
    pub chain_file: Option<&'a str>,
}

/// The `settings.json` value: a relay hook for each registered event, and the status line.
/// Keys come out sorted, so the text is stable.
pub fn settings_value(p: &SettingsParams, ops: &dyn PlatformOps) -> Value {
    let url = hook_url(p.endpoint, p.card_id);
    let hook = json!({
        "hooks": [{
            "type": "command",
            "command": p.relay_program,
            "args": ["hook", "--url", url, "--token-file", p.token_file],
            "timeout": HOOK_TIMEOUT_SECS,
        }]
    });
    let mut hooks = serde_json::Map::new();
    for event in REGISTERED_EVENTS {
        hooks.insert(event.to_owned(), json!([hook.clone()]));
    }
    json!({
        "hooks": Value::Object(hooks),
        "statusLine": {
            "type": "command",
            "command": status_line_command(p, ops),
        },
    })
}

/// The shell string of `statusLine.command`. The URL is made of characters a shell leaves
/// alone (the card ID is percent-encoded), so only the paths are quoted.
fn status_line_command(p: &SettingsParams, ops: &dyn PlatformOps) -> String {
    let mut cmd = format!(
        "{} statusline --url {} --token-file {}",
        ops.quote_for_shell(p.relay_program),
        statusline_url(p.endpoint, p.card_id),
        ops.quote_for_shell(p.token_file),
    );
    if let Some(chain) = p.chain_file {
        cmd.push_str(" --chain-file ");
        cmd.push_str(&ops.quote_for_shell(chain));
    }
    cmd
}

/// `settings.json` text, pretty-printed.
pub fn settings_text(p: &SettingsParams, ops: &dyn PlatformOps) -> String {
    serde_json::to_string_pretty(&settings_value(p, ops)).unwrap_or_default()
}

// ----- the user's status line -----

/// Which settings source defined the effective `statusLine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusLineSource {
    Managed,
    ProjectLocal,
    Project,
    User,
}

/// The user's effective status line.
#[derive(Clone, PartialEq, Eq)]
pub struct UserStatusLine {
    pub source: StatusLineSource,
    /// Set only when its `type` is `command` with a non-empty `command`.
    pub command: Option<String>,
}

// Written by hand: the command is the user's shell command line.
impl std::fmt::Debug for UserStatusLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserStatusLine")
            .field("source", &self.source)
            .field("command_len", &self.command.as_ref().map(String::len))
            .finish()
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// `Some` if the file defines `statusLine` at the top level (null counts as not defined).
fn status_line_of(path: &Path) -> Option<Value> {
    let v = read_json(path)?;
    v.get("statusLine").filter(|s| !s.is_null()).cloned()
}

fn managed_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![dir.join("managed-settings.json")];
    if let Ok(rd) = std::fs::read_dir(dir.join("managed-settings.d")) {
        let mut d: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        d.sort();
        files.extend(d);
    }
    files
}

fn command_of(statusline: &Value) -> Option<String> {
    let is_command = statusline.get("type").and_then(Value::as_str) == Some("command");
    let cmd = statusline.get("command").and_then(Value::as_str)?;
    (is_command && !cmd.trim().is_empty()).then(|| cmd.to_owned())
}

/// Find the user's effective `statusLine` the way the CLI does, read-only, stopping at the
/// first source that defines one (`adapter.md` section 5.7):
///
/// 1. file-based managed settings (`managed-settings.json`, then `managed-settings.d/*.json`
///    alphabetically, later files win), when `lookup.managed_settings_dir` is set;
/// 2. `<project_root>/.claude/settings.local.json`, then `<cwd>/.claude/settings.local.json`;
/// 3. `<cwd>/.claude/settings.json`;
/// 4. `<claude_config_dir>/settings.json` when a profile is set (and then `~/.claude` is not
///    read), else `<home_dir>/.claude/settings.json`.
///
/// No other path is read. A file that fails to parse is skipped.
pub fn find_user_status_line(
    lookup: &SettingsLookup,
    cwd: &Path,
    claude_config_dir: Option<&Path>,
) -> Option<UserStatusLine> {
    let found = |source, v: Value| UserStatusLine {
        source,
        command: command_of(&v),
    };

    if let Some(dir) = &lookup.managed_settings_dir {
        let mut effective = None;
        for f in managed_files(dir) {
            if let Some(v) = status_line_of(&f) {
                effective = Some(v);
            }
        }
        if let Some(v) = effective {
            return Some(found(StatusLineSource::Managed, v));
        }
    }

    let mut local = Vec::new();
    if let Some(root) = &lookup.project_root {
        local.push(root.join(".claude").join("settings.local.json"));
    }
    local.push(cwd.join(".claude").join("settings.local.json"));
    local.dedup();
    for f in local {
        if let Some(v) = status_line_of(&f) {
            return Some(found(StatusLineSource::ProjectLocal, v));
        }
    }

    if let Some(v) = status_line_of(&cwd.join(".claude").join("settings.json")) {
        return Some(found(StatusLineSource::Project, v));
    }
    let user_file = match claude_config_dir {
        Some(dir) => dir.join("settings.json"),
        None => lookup.home_dir.join(".claude").join("settings.json"),
    };
    if let Some(v) = status_line_of(&user_file) {
        return Some(found(StatusLineSource::User, v));
    }
    None
}

/// The chain file content: `{"command": "<command>"}`.
pub fn chain_file_text(command: &str) -> String {
    json!({ "command": command }).to_string()
}
