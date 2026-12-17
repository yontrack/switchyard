# Contract: agent adapters, hook relay, worktrees and the session rules

Status: revision 10 (the one-shot title run for notes on a space, 2026-12-17: `TitleRequest`, `OneShotSpec`, `AgentAdapter::build_title_run` and `parse_title`, §5.10; tested on 2.1.332 by `--help` only); revision 9 (a Generic relaunch also from `stopped`, issue #26, 2026-12-05); revision 8 (`RemoteControl` emitted on every accepted body, repeats included, issue #12, 2026-12-05); revision 7 (Remote Control, issue #12, 2026-12-05: `LaunchRequest.remote_control_name`, `DeliveryContext`, `AdapterOutput::RemoteControl`, the relay header, §5.9); revision 6 (instructions, issue #10, 2026-12-05: `LaunchRequest.instructions`, the per-launch instructions file, §5.3, §6, §10); revision 5 (Claude profiles, issue #20, 2026-12-04: `LaunchRequest.claude_config_dir`, §5.4, §5.7, §6, §9); revision 4 (attachments, issue #6, 2026-11-30); revision 3 was the Gate 1 draft. Owner of the code: adapter-engineer (`core/crates/agent`, `core/crates/relay`, `core/crates/worktree`). The core engineer calls these interfaces from `switchyard-app` and implements the platform module (§9). Evidence: `docs/spike-report.md` (cited as "spike §n") and `fixtures/spike/**`. Tested CLI points: **2.1.273 and 2.1.326**, macOS arm64 only.

Marking: **O** observed in the spike, **D** docs only, **U** unverified (a design assumption to check in the Phase 3 manual run).

## 1. Responsibilities

| Concern | Owner | Notes |
| --- | --- | --- |
| Building the program, argv, env and per-launch files | adapter (`build_launch`) | Spawning is the core's, through the platform PTY. |
| Parsing hook, status line and transcript data into `MachineEvent` and `MetadataUpdate` | adapter (`AgentSession`) | Never stores or logs raw data. |
| Hook endpoint (loopback HTTP server) and token registry | adapter (`agent::relay_server`) | The core routes delivered bodies to sessions. |
| The relay program | adapter (crate `switchyard-relay`, a separate small binary) | §4. Shipped next to the app binary. |
| Transcript tailing | adapter (inside `AgentSession::poll`) | Read-only. |
| Terminal activity detection | adapter (`agent::activity::ActivityDetector`) | Fed by the core. |
| State machine | adapter-engineer, crate `switchyard-state` | `state-machine.md`. |
| PTY, process groups, exit classification, env allowlist, PATH, command-line limits | core-engineer, `switchyard-platform` | §9. |
| Timers, persistence, events, the agent-binary guard | core-engineer, `switchyard-app` | `commands.md` §5. |
| Worktree operations (git) | adapter (`switchyard-worktree`) | §8. |

## 2. Data types

Wire types used here are defined once, in `switchyard-model` (`commands.md` §3) or `switchyard-state` (`state-machine.md` §3), and imported: `AgentKind`, `AdapterCapabilities`, `PermissionMode`, `ModelInfo`, `TokenCounts`, `MachineEvent`, `EpochMs`. `switchyard-agent` depends on both crates (`README.md` §2). The types below are the agent crate's own and never cross the UI boundary.

```rust
use switchyard_model::{AgentKind, AdapterCapabilities, PermissionMode, ModelInfo, TokenCounts};
use switchyard_state::{MachineEvent, EpochMs};

pub struct ProbeContext {
    pub path_env: OsString,                 // platform::env::login_path(), or the test override
    pub override_program: Option<PathBuf>,  // settings.claudePath (Claude) or the resolved genericCommand[0]
    pub allow_path_lookup: bool,            // false under AgentPolicy::TestOnly (commands.md §5)
    pub allowed_program: Option<PathBuf>,   // TestOnly: the canonical fake path; any other program → program: None
}

pub struct AgentProbe {
    pub program: Option<PathBuf>,      // None → agentUnavailable
    pub version: Option<String>,       // "2.1.326"
    pub version_tested: bool,
    pub tested_range: Option<String>,  // "2.1.273 – 2.1.326"
}

pub struct PtySize { pub cols: u16, pub rows: u16 }

pub enum LaunchKind {
    Fresh { prompt: Option<String> },  // Claude: the card's draft prompt, None if empty
    Resume { prompt: Option<String> },
}

pub struct LaunchRequest {
    pub card_id: String,
    pub card_title: String,
    pub session_id: String,            // Switchyard's session record
    pub launch_id: String,
    pub cli_session_id: Option<Uuid>,  // Claude: chosen by the core per session (v4), reused on resume
    pub kind: LaunchKind,
    pub cwd: PathBuf,                  // effective primary directory (worktree path when created)
    pub additional_dirs: Vec<PathBuf>, // effective paths, in card order
    pub attachments_dir: Option<PathBuf>, // the card's attachments folder when it has attachments and the adapter
                                       // has the `attachments` capability (commands.md §4.13); fresh and resume
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>, // resolved by the core, §6
    pub remote_control_name: Option<String>,     // Some iff the card's Remote Control switch is on (§5.9); Claude only
    pub generic_command: Option<Vec<String>>,
    pub size: PtySize,
    pub base_env: Vec<(OsString, OsString)>,     // allowlisted env from platform::env (§9)
    pub settings_lookup: SettingsLookup,         // where build_launch may read the user's Claude settings (§5.7)
    pub claude_config_dir: Option<PathBuf>,      // the session's Claude profile directory (commands.md §4.14), absolute;
                                                 // None: the built-in Default profile, no CLAUDE_CONFIG_DIR. Claude only;
                                                 // the Generic adapter ignores it. Fresh and resume (§6)
    pub instructions: Option<String>,            // composed instructions (commands.md §4.15), never empty when Some;
                                                 // None: no flag. Claude only; the Generic adapter ignores it. Fresh and resume (§6)
}

pub struct SettingsLookup {
    pub home_dir: PathBuf,                       // AppCoreConfig.home_dir (commands.md §5); tests: <tmp>/home
    pub managed_settings_dir: Option<PathBuf>,   // AppCoreConfig.managed_settings_dir; None: no managed lookup (tests)
    pub project_root: Option<PathBuf>,           // RepoInfo.main_root of the cwd (§8); None outside a git repository
}

pub struct RelayRegistration {
    pub endpoint: SocketAddr,          // 127.0.0.1:<port>, one server per AppCore
    pub token: String,                 // per launch, 32 random bytes, lowercase hex
    pub relay_program: PathBuf,        // absolute path of switchyard-relay (AppCoreConfig.relay_program)
    pub runtime_dir: PathBuf,          // platform::paths::runtime_dir(launch_id), created 0700 by the core
}

pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,           // never logged
    pub env: Vec<(OsString, OsString)>,// complete child env; the platform clears the rest
    pub cwd: PathBuf,
    pub files_written: Vec<PathBuf>,   // inside runtime_dir; removed by cleanup()
}

pub enum MetadataSource { StatusLine, TranscriptCostState, TranscriptUsage, Hook }

pub struct MetadataUpdate {            // every field optional: only what this signal carried
    pub source: MetadataSource,
    pub model: Option<ModelInfo>,
    pub cost_usd: Option<f64>,
    pub cost_final: bool,              // true only from cost-state
    pub cost_incomplete: Option<bool>, // hasUnknownModelCost
    pub tokens: Option<TokenCounts>,   // cumulative
    pub total_duration_ms: Option<u64>,
    pub api_duration_ms: Option<u64>,
    pub context_window_size: Option<u64>,
    pub context_used_percentage: Option<f64>,
    pub rate_limit_five_hour_pct: Option<f64>,
    pub rate_limit_seven_day_pct: Option<f64>,
    pub cli_version: Option<String>,
    pub observed_permission_mode: Option<PermissionMode>,
}

pub enum SessionEvidence { SessionStart, Hook, StatusLine, Transcript }

pub struct DeliveryContext {
    pub remote_control: Option<bool>,      // header X-Switchyard-Remote-Control (§4); None when absent (older relay, or a test POST)
}   // commands.md §4.7 "Session evidence"

pub enum AdapterOutput {
    Machine(MachineEvent),                 // state-machine.md §4
    Metadata(MetadataUpdate),
    CliSessionIdChanged { new_id: Uuid },  // D: /clear and in-session /resume (untested)
    Evidence(SessionEvidence),             // first time each kind is seen in this launch
    Notice(AdapterNotice),
    RemoteControl { active: bool },        // §5.9: Remote Control connected or not, as last seen by a hook or status line
}

#[derive(Serialize)] #[serde(rename_all = "camelCase")]
pub enum AdapterNotice { TranscriptUnavailable, TranscriptAvailable }  // internal; the core maps it to CardNotice `transcriptUnavailable`

pub struct TitleRequest {                // §5.10; commands.md §4.19
    pub text: String,                    // the note's body; goes to standard input, never into argv; never logged
    pub cwd: PathBuf,                    // <data dir>/title-run, an empty folder the core creates (0700)
    pub base_env: Vec<(OsString, OsString)>, // allowlisted env from platform::env (§9)
    pub claude_config_dir: Option<PathBuf>,  // the board's Claude profile directory, as for a launch (§5.4)
}

pub struct OneShotSpec {                 // a plain child process, no PTY, no relay, no runtime dir
    pub program: PathBuf,
    pub args: Vec<OsString>,             // never logged
    pub env: Vec<(OsString, OsString)>,  // complete child env; the platform clears the rest
    pub cwd: PathBuf,
    pub stdin: Vec<u8>,
    pub timeout: Duration,               // 30 s for a title
}

pub enum AdapterError {
    NotFound,
    NotAllowed,                         // program refused by AgentPolicy::TestOnly
    VersionProbeFailed(String),
    InvalidRequest(String),
    Io(std::io::Error),
    PromptTooLong { limit: usize, actual: usize },  // from platform::process::check_command_line
}
```

## 3. Traits

```rust
pub trait AgentAdapter: Send + Sync + 'static {
    fn kind(&self) -> AgentKind;
    fn display_name(&self) -> &'static str;
    fn capabilities(&self) -> AdapterCapabilities;
    /// Locate the program and read its version. May cache by (path, mtime). Blocking, ≤ 5 s.
    fn probe(&self, ctx: &ProbeContext) -> AgentProbe;
    /// Write per-launch files into relay.runtime_dir and return the spec. No process is started.
    /// `relay` is None for adapters without the `hooks` capability.
    fn build_launch(&self, req: &LaunchRequest, relay: Option<&RelayRegistration>, probe: &AgentProbe)
        -> Result<LaunchSpec, AdapterError>;
    /// Create the parser/tailer for one launch, after a successful spawn. Reads only
    /// `req.cli_session_id`, `req.kind` and `req.cwd` (and nothing of `spec` but its `cwd`);
    /// opens no file and starts nothing until `poll` (the replay tests rely on this, state-machine.md §8).
    fn open_session(&self, req: &LaunchRequest, spec: &LaunchSpec) -> Box<dyn AgentSession>;
    /// Remove files_written and runtime_dir. Idempotent. Called after exit and at app start for leftovers.
    fn cleanup(&self, spec: &LaunchSpec) -> Result<(), AdapterError>;
    /// A one-shot run that writes a short card title for `req.text` (§5.10). None: this adapter cannot.
    /// No process is started. Default: None.
    fn build_title_run(&self, req: &TitleRequest, probe: &AgentProbe) -> Option<Result<OneShotSpec, AdapterError>> { None }
    /// The title from the run's standard output, cleaned (§5.10). None: nothing usable. Default: None.
    fn parse_title(&self, stdout: &[u8]) -> Option<String> { None }
}

pub trait AgentSession: Send {
    /// A body delivered by the relay server for this card's current launch.
    /// `ctx` carries what the relay saw outside the body (§4, §5.9).
    fn on_hook(&mut self, body: &[u8], ctx: &DeliveryContext, at: EpochMs) -> Vec<AdapterOutput>;
    fn on_status_line(&mut self, body: &[u8], ctx: &DeliveryContext, at: EpochMs) -> Vec<AdapterOutput>;
    /// PTY traffic, sizes only, for the activity detector.
    fn on_pty_output(&mut self, len: usize, at: EpochMs);
    fn on_pty_input(&mut self, at: EpochMs);
    /// Called by the core every 200 ms (and may be called more often). Tails the transcript and
    /// runs the activity detector. Must not block for more than a few milliseconds.
    fn poll(&mut self, at: EpochMs) -> Vec<AdapterOutput>;
}
```

The core drives each live launch from one task: relay deliveries, PTY activity, `poll`, process exit and timers are serialised into `SessionMachine::step` in arrival order. `at` is the AppCore clock (`commands.md` §5) at arrival. Within one `poll`, outputs are in this order: transcript events in line order, then at most one `transcriptActivity`, then detector events.

## 4. Hook relay (Claude Code)

### Endpoint

- One HTTP/1.1 server per `AppCore`, bound to `127.0.0.1` on a port chosen by the OS (port 0). Never `0.0.0.0`, never IPv6 any. Implementation crate is the adapter engineer's.
- Routes: `POST /v1/hook/{cardId}` and `POST /v1/statusline/{cardId}`. Anything else: 404.
- Auth: header `X-Switchyard-Token` must equal the token registered for `cardId`'s current launch (constant-time compare). Missing, wrong or stale (an earlier launch): 401, body not read. O: wrong token got 401 (spike §2).
- Body: `Content-Type: application/json`, at most 16 MiB (a `PostToolUse` `tool_response` can hold a file). Over the limit: 413. The server answers **204 immediately** after reading the body, then hands `(cardId, launchId, kind, body, at, DeliveryContext)` to the core over a channel.
- Header `X-Switchyard-Remote-Control`: `1` or `0`, set by the relay (below). Parsed into `DeliveryContext.remote_control`; absent or any other value: `None`. Logged as its parsed value only.
- Registry: `TokenRegistry::register(card_id, launch_id, token)` before spawn, `unregister(card_id, launch_id)` after exit.
- Logged: route kind, card ID, status code, body length. Never the body, never the token.

### The relay program: a separate binary

**Choice:** the relay is its own small binary, `switchyard-relay` (crate `core/crates/relay`), not a mode of the Tauri app binary. Reasons:

1. **Start-up cost.** Every synchronous hook waits for the relay to exit, twelve event kinds, several per tool call. The app binary links WebKit and the GUI frameworks; the dynamic loader maps them before `main` runs, so "exit before Tauri initialises" does not avoid that cost. A binary that links only `std`, a minimal HTTP client and the platform crate does.
2. **Windows.** Exec-form hooks need a real `.exe` (D). The app is built with the GUI subsystem; the relay is a console-subsystem executable that reads stdin and exits, with no window.
3. **Tests.** The end-to-end harness runs the real relay against an `AppCore` with no app binary at all (`fake-cli.md` §7).

Packaging: listed in `core/tauri.conf.json` as `bundle.externalBin` (`binaries/switchyard-relay`, with the `-<target triple>` file suffix the Tauri docs require, D). The bundle places it next to the app executable (U: checked on the first Phase 3 bundle). The Homebrew formula installs it in the same folder. `AppCoreConfig.relay_program` (`commands.md` §5) is, in production, `current_exe().parent()/switchyard-relay` (`.exe` on Windows); the app refuses to start sessions with `spawnFailed` if that file is missing.

```
switchyard-relay hook       --url http://127.0.0.1:<port>/v1/hook/<cardId>       --token-file <runtime_dir>/token
switchyard-relay statusline --url http://127.0.0.1:<port>/v1/statusline/<cardId> --token-file <runtime_dir>/token [--chain-file <runtime_dir>/statusline-chain.json]
```

- Both modes send `X-Switchyard-Remote-Control: 1` when the environment variable `CLAUDE_CODE_BRIDGE_SESSION_ID` is set and non-empty, else `0` (§5.9). The value of the variable is never sent, logged or stored: only whether it is set.
- `hook`: read stdin to EOF, read the token file, POST with `X-Switchyard-Token`, connect and total timeout 1 s. **Always exit 0 with empty stdout and stderr** on success, so the hook never makes a decision (D: "Exit code 0 with no output means the hook has no decision to report"). On failure, one line on stderr, exit 0.
- `statusline`: read stdin to EOF; POST as above with a 500 ms timeout, errors ignored; then, if a chain file exists, run the user's status line command (§5.7) through `platform::process::run_inherit` with the same stdin bytes and the inherited environment, copy its stdout to stdout and exit with its code; otherwise print nothing and exit 0. O: chaining (spike §2, §4, `spike/statusline.py`).
- The token is read from the 0600 file, never from argv or the environment (spike §7). Threat model (spike §2): the file protects against other local users, not against the session's own tools; a prompt-injected session could forge events for its own card. Impact: wrong card state only. Accepted.

**Evidence, stated exactly.** In the spike only `SessionStart` went through a command hook, and that relay was a Python script (`spike/relay.py`), 13 ms from relay start to receipt (spike §2). Every other event used an `http` hook (the `transport` field of every `fixtures/spike/**/sequences/*.jsonl` record). So: exec form (`command` + `args`, no shell) is **O for `SessionStart` on macOS only** and documented for every event (D: hooks docs, "Exec form runs when `args` is present"); exec form for the other eleven events is **U**; the start-up time of the Rust relay is **U**.

**Phase 3 measurement (required).** In the Phase 3 manual run, measure relay start to receipt at the endpoint for at least 20 hook deliveries of the bundled `switchyard-relay` on macOS arm64, and the wall time the CLI waits per synchronous hook. Budget: median ≤ 30 ms, 95th percentile ≤ 100 ms. Report the figures in `docs/spike-report.md`; over budget is a Gate 3 issue, not a silent fix.

### Per-launch settings file

`build_launch` writes `<runtime_dir>/settings.json` (0600) and `<runtime_dir>/token` (0600), and passes `--settings <runtime_dir>/settings.json`. Shape (O: `fixtures/spike/2.1.326/settings/session-settings.example.json`, here with the relay for every event, D2):

```json
{
  "hooks": {
    "<Event>": [ { "hooks": [ {
      "type": "command",
      "command": "<abs path of switchyard-relay>",
      "args": ["hook", "--url", "http://127.0.0.1:<port>/v1/hook/<cardId>", "--token-file", "<abs runtime_dir>/token"],
      "timeout": 3
    } ] } ]
  },
  "statusLine": {
    "type": "command",
    "command": "<shell-quoted relay path> statusline --url <url> --token-file <quoted path> [--chain-file <quoted path>]"
  }
}
```

- No `matcher`: every tool, every notification type. O.
- `timeout: 3` seconds on every hook. The relay itself gives up after 1 s, so a hung endpoint delays exit by about 1 s. `SessionEnd` hooks share a 1.5 s budget by default, which a per-hook `timeout` raises (D, hooks docs).
- `statusLine.command` is a shell string (O). The platform module quotes paths for the platform shell (§9).
- **Never** set `disableAllHooks` (D1). Never write any other key.

### Per-launch instructions file

When `req.instructions` is `Some`, `build_launch` writes it as UTF-8 to `<runtime_dir>/instructions.md` (0600), adds the path to `files_written`, and passes `--append-system-prompt-file <runtime_dir>/instructions.md` (§5.3). The text is never logged. D: `claude --help` on 2.1.326 lists `--append-system-prompt[-file]`, "Add text to the end of the default system prompt"; whether it applies on `--resume` is U (§11).

**Registered events (D2, amended):** `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch`, `PermissionRequest`, `PermissionDenied`, `Notification`, `Stop`, `StopFailure`, `SessionEnd`. Twelve events, one relay spawn each.

**Not registered:** `SubagentStart`, `SubagentStop`, `InstructionsLoaded`, `MessageDisplay`, `PreCompact`, `PostCompact`, `PostModelSwitch`, `CwdChanged` and every other event. Reasons: no state (O: `InstructionsLoaded` and `MessageDisplay` on 2.1.326; `SubagentStop` from a background `prompt_suggestion` after every turn), and a spawn per event.

**Settings files Switchyard never writes**, and the known limit of the byte-identical check: Switchyard writes only inside `<runtime_dir>`. The CLI itself rewrites `~/.claude.json` on every run (O, spike §2), and may write `.claude/settings.local.json` at the repository's main root (D since 2.1.211; the cwd outside a repository) and add `**/.claude/settings.local.json` to the user's global git excludes file (D) when the user picks a "don't ask again" answer in a permission dialog. All of these are the CLI acting on the user's input, not Switchyard. The Phase 3 byte-identical check of the Claude settings files is therefore run without choosing such an answer, and reports `~/.claude.json` separately.

## 5. Claude Code adapter

### 5.1 Capabilities

`hooks, resume, model_selection, permission_modes, additional_dirs, initial_prompt, cost, transcript, attachments, remote_control`: all `true`. The Generic adapter has `remote_control: false`.

### 5.2 Probe and version range

- Program: `ctx.override_program` (`settings.claudePath`) if set; else, only if `ctx.allow_path_lookup`, `claude` resolved on `ctx.path_env` (§9). Not found, or not equal to `ctx.allowed_program` when that is set: `program: None` → `agentUnavailable`. Under `AgentPolicy::TestOnly` the adapter therefore never finds a real `claude` on the PATH.
- Version: run `<program> --version` with the allowlisted env, 5 s timeout. Parse `^(\d+)\.(\d+)\.(\d+) \(Claude Code\)` (O: `2.1.326 (Claude Code)`).
- **Tested range: `2.1.273` to `2.1.326` inclusive**, constant `TESTED_RANGE` in the adapter. Only those two points were run (D3 amendment). Outside the range, or unparsable: the launch **proceeds**, `version_tested: false`, and the core adds the notice `cliVersionUntested`. Transcript parsing stays on and tolerant (§5.6).

### 5.3 Launch argv

Order is fixed (U for the `--` rule; the rest O):

```
<claude>
  --settings <runtime_dir>/settings.json
  --session-id <uuid>            | --resume <uuid>
  [--model <model>]
  [--permission-mode <mode>]
  [--append-system-prompt-file <runtime_dir>/instructions.md]
  [--remote-control=<name>]       (§5.9)
  [--add-dir <dir1> <dir2> …]     (one flag, all dirs; variadic)
  -n <name>
  [--] [<prompt>]
```

- `--session-id` on a fresh launch with the UUID the core chose for the session; `--resume` on a resume (O, spike §6).
- `--add-dir` is variadic (O with one directory; two or more: U), so `-n <name>` always follows it, separating the prompt (O, spike §5).
- The `--add-dir` list is `additional_dirs` in order, then `attachments_dir` when set. The flag is present when the list is not empty. The prompt already names the attached files (`commands.md` §4.13): the adapter adds nothing to it. The CLI's Read tool returns PNG, JPEG, GIF and WebP as images and reads PDFs, and reads inside `--add-dir` directories need no permission (D: code.claude.com/docs tools-reference and permissions pages). Whether the real CLI reads an attached image with no prompt: U, checked at the next gate's manual run.
- `--remote-control=<name>` only when `req.remote_control_name` is `Some`. Always the `=` form, with a name: the flag's value is optional (`--help`: `--remote-control [name]`), so a separate argument could be taken for the prompt, and a title starting with `-` for a flag (U: the `=` form, checked in the gate's manual run).
- `<name>`: `Switchyard: ` + card title truncated to 60 characters. It shows in `ps`; the title is less sensitive than the prompt.
- `<prompt>`: the draft prompt on a fresh launch, or the optional resume prompt. Omitted when empty. If it starts with `-`, `--` is inserted before it (U: commander-style end of options, not tested). O: positional prompt submitted as the first turn (spike §1).
- **`--permission-mode` strings passed, exactly:** the `PermissionMode` wire value, one of `default`, `acceptEdits`, `auto`, `bypassPermissions`, `dontAsk`, `plan`. `--help` on 2.1.326 lists `acceptEdits`, `auto`, `bypassPermissions`, `manual`, `dontAsk`, `plan`; `default` is not listed but was accepted and reported back as `permission_mode: "default"` (O, spike "Recheck"), and the docs name `default` the mode and `manual` its alias (D). Switchyard never passes `manual`. When parsing `permission_mode` from payloads, `manual` maps to `default`.
- `--append-system-prompt-file` only when `req.instructions` is `Some` (commands.md §4.15). Never `--system-prompt` or `--system-prompt-file`, which would replace the CLI's own prompt, and never `--append-system-prompt` with the text inline (it would show in `ps`).
- No `--debug`, no `--debug-file` in production.
- Command-line length: `build_launch` calls `platform::process::check_command_line(program, args)` and maps its error to `PromptTooLong` (§9).
- The argv is never logged (spike §1).

### 5.4 Environment

`base_env` from the platform allowlist (§9), plus `TERM=xterm-256color`, `COLORTERM=truecolor`, `SWITCHYARD_CARD_ID=<cardId>` (O), plus `CLAUDE_CONFIG_DIR=<req.claude_config_dir>` when it is `Some` (D: env-vars, claude-directory and authentication docs, checked 2026-12-04: the CLI then keeps every `~/.claude` path, `.claude.json`, the transcripts and the login under that directory, the macOS Keychain entry included; project `.claude/` and managed settings do not move). The token is never in the environment. A `CLAUDE_CONFIG_DIR` in the parent environment is never forwarded (§9): a Claude profile is the only way to set it (issue #20).

### 5.5 Hook mapping

Input: the JSON body. Unknown fields are ignored; missing optional fields are tolerated. If `session_id` differs from the launch's CLI session ID: when `hook_event_name == "SessionStart"` and `source ∈ {clear, resume, fork}`, emit `CliSessionIdChanged` then map normally (D); otherwise drop the body and count it. `subagent` = `agent_id` present and non-empty (O: `SubagentStop` has `agent_id`, `Stop` has none; for other events inside a subagent: U).

| `hook_event_name` | Condition | Output | Evidence |
| --- | --- | --- | --- |
| `SessionStart` | | `sessionStarted{source}`; `Evidence(SessionStart)`; metadata `model` if present (absent on resume) | O |
| `UserPromptSubmit` | | `promptSubmitted{subagent}`; metadata `observed_permission_mode` | O |
| `PreToolUse` | | `toolStarted{toolUseId: tool_use_id, toolName: tool_name, subagent}` | O |
| `PostToolUse` | | `toolSucceeded{toolUseId, subagent}` | O |
| `PostToolUseFailure` | | `toolFailed{toolUseId, isInterrupt: is_interrupt ?? false, subagent}` | O |
| `PostToolBatch` | | `toolBatchFinished{rejectedCalls, subagent}`: count of `tool_calls[]` whose `tool_use_id` had no `PreToolUse` in this launch and whose `tool_response` is a string starting with `<tool_use_error>` | O: `hooks/resume/02-PostToolBatch.json` |
| `PermissionRequest` | | `permissionRequested{toolName, subagent}` (the input has no `tool_use_id`, D) | O |
| `PermissionDenied` | | `permissionDenied{toolName, toolUseId: tool_use_id, reason, subagent}` | D (input fields `tool_name`, `tool_input`, `tool_use_id`, `reason`) |
| `Notification` | `notification_type == "idle_prompt"` | `idlePrompt` | O |
| `Notification` | `== "quota_auto_resume_fired"` | `quotaAutoResumed` | D |
| `Notification` | other | `otherHook{name: "Notification:<type>", subagent}` | O (`permission_prompt`) |
| `Stop` | | `turnStopped{backgroundTasks}`: the number of `background_tasks[]` entries whose `type` is `subagent`, `workflow` or `shell` and whose `status` is not `completed`, `failed`, `killed`, `stopped`, `cancelled` or `canceled` (any other status, or none, counts). Only `type` and `status` are read, never `description` or `command`. A missing, empty or malformed array, or a malformed entry, counts 0. Monitors and the other types (`teammate`, `cloud session`, `MCP task`) never count. A shell counts by the owner's decision, so a shell that never ends, such as a dev server, keeps the card running (issue #25) | O event (`2.1.326/hooks/main/07-Stop.json`, `background_tasks: []`). Non-empty array: D (hooks docs: `background_tasks` on `Stop` and `SubagentStop`, entries `id`, `type`, `status`, `description`, …; the status values are not listed) |
| `StopFailure` | | `turnFailed{error}` | D (field `error`; values `rate_limit`, `server_error`, `unknown`, …) |
| `SessionEnd` | | `sessionEnded{reason}` | O |
| anything else | | `otherHook{name, subagent}` | |

Every event with a `permission_mode` field also yields `observed_permission_mode` (O; not a state signal, spike "Risks"). The first payload, hook or status line, with `transcript_path` starts the tailer (§5.6).

**Hook evidence.** The first hook of the launch other than `SessionStart` and `SessionEnd` whose `session_id` equals the launch's CLI session ID also yields `Evidence(Hook)` (for example `UserPromptSubmit` when `SessionStart` was lost, row T04). `SessionEnd` never counts: a refused `--resume` fires `SessionEnd` with the refused ID and no `SessionStart` (O: `sequences/failed-bad-resume.jsonl`).

### 5.6 Transcript tailing

- Path: `transcript_path` from the first hook payload, or from the first status line payload when no hook has given it (degraded mode, D-f; status line payloads carry it, O: `2.1.326/statusline/main.json`). Read-only. It may not exist yet (spike "Risks"): retry on each `poll`; after 30 s without the file, emit `Notice(TranscriptUnavailable)` and keep retrying. When it opens: `Evidence(Transcript)`, and `Notice(TranscriptAvailable)` if the unavailable notice was emitted.
- `disableAllHooks: true` also disables the status line unless managed settings define one (D: status line docs, "Status line not appearing"). In that case neither source arrives and the card runs on terminal activity only.
- Start offset: on first open, scan the existing file once for the **last** `cost-state` record (baseline for cost and tokens on resume), then tail from the end-of-file offset at that moment. Records before it are history from earlier launches and must not trigger transitions.
- Read complete lines only (buffer a partial last line). Skip lines over 16 MiB and lines that fail to parse.
- **Parse only these records.** Prefilter each line by its `"type"` before full parsing, and drop everything else unread. Never copy, store or log a record (D3 amendment; decision 2026-11-29). `session-owner`, `api-request*`, `tools-used` and all other types are skipped. Every complete new line, parsed or skipped, counts towards `transcriptActivity` (state-machine.md E25), which reveals nothing of its content.

| Record | Fields read | Output | Evidence |
| --- | --- | --- | --- |
| `type == "assistant"` | `message.id`, `message.model`, `message.usage.{input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, output_tokens_details.thinking_tokens}` | `Metadata` with cumulative `tokens` = baseline + sum over distinct `message.id` (last record per id wins; one response spans several records) | O: `2.1.326/transcript/assistant-record.json` |
| `type == "user"`, `isSidechain != true`, `toolDenialKind == "user-rejected"` or `toolUseResult == "User rejected tool use"` | `toolDenialBeforeRun` | `transcriptRejected{beforeRun}` | O: `2.1.326/transcript/interrupt-and-deny-records.json` |
| `type == "user"`, `isSidechain != true`, a text content block starting with `[Request interrupted by user` | `interruptedMessageId` presence | `transcriptInterrupted{hasInterruptedMessageId}` | O (same fixture). Esc while streaming text: U |
| `type == "cost-state"` | `totalCostUSD`, `totalDuration`, `totalAPIDuration`, `hasUnknownModelCost`, `modelUsage.*.{inputTokens, outputTokens, thinkingTokens, cacheReadInputTokens, cacheCreationInputTokens}` | `Metadata{cost_final: true}`; tokens = sum over models. Written twice per exit: process each, later wins (identical except `totalDuration`) | O: `2.1.326/transcript/cost-state-records.json` |

**Line parser, public.** `switchyard_agent::claude::parse_transcript_line(line: &[u8]) -> Option<MachineEvent>` is a pure function: for one complete transcript line it returns `transcriptRejected{beforeRun}` or `transcriptInterrupted{hasInterruptedMessageId}` for the two `user` records of the table above, and `None` for every other line (including `assistant` and `cost-state`, whose metadata the tailer handles separately, and unparsable lines). The tailer uses this same function. The fixture replay tests call it directly (state-machine.md §8).

Denial against interrupt (for display only; both lead to `waitingForMe`): denial has `toolDenialBeforeRun: true` (2.1.326) or a marker without `interruptedMessageId`; interrupt has neither (O, spike "Gap 1", correction).

### 5.7 Status line

Each status line body whose `session_id` equals the launch's CLI session ID yields `Machine(statusLine)`, `Evidence(StatusLine)` the first time, and a `Metadata` from these fields (O, `fixtures/spike/2.1.326/statusline/*.json`). A body with another `session_id` is dropped and counted. The CLI shows no status line before the workspace trust dialog is accepted (D: status line docs), which is why a status line payload is evidence that the session exists.

| Field | MetadataUpdate |
| --- | --- |
| `model.id`, `model.display_name` | `model` (the only model source on resume) |
| `cost.total_cost_usd` | `cost_usd`, `cost_final: false` (cumulative across resumes) |
| `cost.total_duration_ms`, `cost.total_api_duration_ms` | durations |
| `context_window.context_window_size`, `context_window.used_percentage` | context |
| `rate_limits.five_hour.used_percentage`, `rate_limits.seven_day.used_percentage` | rate limits (early warning only, not a state signal) |
| `version` | `cli_version` |
| `transcript_path` | starts the tailer if no hook did (§5.6) |

Status line token fields describe the current context window only; they are not cumulative and are not used for `tokens` (spike §4). The status line runs on events, debounced at 300 ms, and goes quiet when the session is idle (D); Switchyard sets no `refreshInterval`.

**Chaining.** In `build_launch`, find the user's effective `statusLine` by reading, never writing, in the CLI's precedence order and stopping at the first that defines `statusLine` (D: settings docs, "Settings precedence", checked 2026-11-29):

1. Managed settings, file-based source only: `<managed_settings_dir>/managed-settings.json`, then `<managed_settings_dir>/managed-settings.d/*.json` in alphabetical order (later files win), when `req.settings_lookup.managed_settings_dir` is `Some`. If they define one, it overrides ours and live metadata comes only from the transcript. MDM profiles, the Windows registry and server-managed settings are not read (U: a status line set there is missed, and the card still works on the transcript).
2. Project local: `<project_root>/.claude/settings.local.json` (the main checkout's root, also for a worktree), then `<cwd>/.claude/settings.local.json` (the docs say the CLI still reads a file an earlier version left in the starting directory, below the root file). With `project_root: None`, only the cwd file. D (CLI 2.1.211 and later); the docs' exceptions (repository root equal to the home directory, Windows, a root not owned by the user) keep the file in the cwd, which the second lookup covers.
3. Shared project: `<cwd>/.claude/settings.json` (the session's primary working directory, D).
4. User: `<req.claude_config_dir>/settings.json` when the session has a Claude profile directory (§5.4; D: "every `~/.claude` path lives under that directory instead"), else `<req.settings_lookup.home_dir>/.claude/settings.json`. The CLI reads the same file, because Switchyard passes exactly that `CLAUDE_CONFIG_DIR` or none. Read only, like every file of this list: Switchyard never writes inside a profile directory.

No other path is read: in particular `platform::paths::home_dir()` is never called here, so a test with `home_dir = <tmp>/home` and `managed_settings_dir = None` never reads, or runs, the owner's status line. If found and its `type` is `command`, write `{"command": "<its command>"}` to `<runtime_dir>/statusline-chain.json` (0600) and pass `--chain-file`. The relay runs it through `platform::shell::chain_command` (`/bin/sh -c` on Unix, O: the spike used a shell; `cmd /C` on Windows, U). Parse errors in a settings file: skip that file.

### 5.8 Cost and model rules

- Live cost: last status line `cost.total_cost_usd`. Final: last `cost-state` `totalCostUSD`. A `cost-state` received after the last status line wins (it includes background calls, spike §4).
- Tokens: `cost-state` when present, plus transcript usage after it (`costStatePlusTranscript`).
- Model: status line `model.id` and `display_name`; `SessionStart` `model` on a fresh start. No model ID is ever hard-coded (decision 2026-11-29, flag B).
- Every cost shown is an API-equivalent estimate (D: `total_cost_usd` is "computed client-side at list price").

### 5.9 Remote Control

Issue #12. Remote Control lets the user watch and drive the card's local session from claude.ai/code or the Claude mobile app (D: https://code.claude.com/docs/en/remote-control, read 2026-12-05). The session keeps running in Switchyard's pseudo-terminal; nothing else changes. Switchyard never uses the `claude remote-control` server mode, never writes a Remote Control setting, and never runs `/config`.

- **Name.** The core sets `remote_control_name` to the card title truncated to 60 characters, then ` · `, then the first 8 characters of the card ID, e.g. `Fix login · 3f9a1c2e`. The CLI shows it in claude.ai (D: a name passed to `--remote-control` or `/remote-control` comes first).
- **At launch.** `--remote-control=<name>` (§5.3), on a fresh launch and on a resume when the card's switch is on (§6).
- **In a running session.** The CLI command `/remote-control [name]` (alias `/rc`) turns it on and keeps the conversation (D). Run again, it opens a status panel from which the user can disconnect (D); there is no plain "off" command. The core types these commands into the terminal (`commands.md` §4.7, "Remote Control"); the adapter only provides the text: `remote_control_connect_input(name) -> Vec<u8>` = `/remote-control <name>` followed by `\r`, and `remote_control_panel_input() -> Vec<u8>` = `/remote-control\r` (U: Enter is not taken by the command menu, checked in the gate's manual run).
- **Detection.** The CLI sets `CLAUDE_CODE_BRIDGE_SESSION_ID` to the Remote Control session ID while a connection is active (D: hooks docs, CLI 2.1.199 and later; U: that hook and status line commands see it, checked in the gate's manual run). The relay reports only whether it is set (§4). For every hook or status line body it accepts (its `session_id` is the launch's), `AgentSession` emits `RemoteControl { active }` whenever `ctx.remote_control` is `Some`, repeats included: the core drops values that change nothing, and needs a repeated `false` to raise `remoteControlInactive` after its grace period (`commands.md` §4.7). A dropped body emits nothing. The value lags until the next hook or status line: disconnecting in the panel shows only at the next one.
- **Unavailable.** The CLI starts with Remote Control off, and says why in the terminal, under an API key or long-lived token, Bedrock, Vertex or Foundry, a non-Anthropic `ANTHROPIC_BASE_URL`, `disableRemoteControl`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, ZDR or HIPAA, or a Team or Enterprise organisation that has not enabled it (D). Switchyard does not try to detect the cause; the core raises `remoteControlInactive` (`commands.md` §4.7).
- **Not known (U, gate manual run):** whether hooks fire for a prompt sent from the phone or the web (if not, card state drifts while driven remotely; stop and report); what passing `--remote-control` on a resume of a session that already had it does.

### 5.10 One-shot title run (notes on a space)

`commands.md` §4.19. A separate, short, non-interactive run of the CLI, never a session: it is not tagged with a card ID, has no hooks of Switchyard's, no relay, no PTY, no state machine, and its output is never a state signal. This is the only use of print mode in Switchyard, decided with the owner on 2026-12-17 (`docs/decisions.md`); every session stays interactive.

Argv (each flag checked against `claude --help` on **2.1.332**, D for the help text; the run itself: U until the gate's manual check):

```
<claude> -p
  --model haiku
  --output-format text
  --tools ""
  --strict-mcp-config
  --disable-slash-commands
  --no-session-persistence
  --system-prompt <TITLE_PROMPT>
```

- `-p` (`--print`): print the answer and exit. The note's text arrives on **standard input**, so it never shows in `ps`; no positional prompt.
- `--model haiku`: the alias, so the CLI picks its current Haiku.
- `--tools ""`: no built-in tool at all; `--strict-mcp-config` with no `--mcp-config`: no MCP server; `--disable-slash-commands`: no skills or commands. The run can only answer in text.
- `--no-session-persistence`: the CLI saves no transcript for it, so it never shows in `--resume` lists.
- `--system-prompt` replaces the CLI's default prompt with `TITLE_PROMPT`, a constant of the adapter: *"You write titles for task cards. Reply with one title for the task described in the user's message: at most 8 words, in the language of the message, plain text, no quotes, no trailing full stop, nothing else."* It is a fixed text, so its place in argv leaks nothing.
- Not used: `--bare`, because it never reads OAuth or the keychain and so would not work with a subscription login; `--settings`, so Switchyard injects nothing; `--max-budget-usd` (not needed for one Haiku turn; may be revisited).
- The user's own settings still apply (user hooks may run, as with any `claude -p`). `settings*.json` stay untouched.
- Env: `base_env` + `CLAUDE_CONFIG_DIR` when `claude_config_dir` is `Some` (§5.4). No `SWITCHYARD_CARD_ID`, no `TERM`.
- `cwd`: `req.cwd`, an empty folder in the data directory, so no project `CLAUDE.md` or project settings are picked up from a repository.
- Program: the probed Claude program (§5.2); `None` from `build_title_run` when `probe.program` is `None`.

`parse_title(stdout)`: decode UTF-8 lossily; take the first line that is not blank; trim; strip one pair of surrounding quotes (`"…"`, `'…'`, `“…”`, `«…»`, backticks), a leading `#`s-and-spaces Markdown heading marker and a leading `Title:` (any case); trim again; drop one trailing `.`; cut to 80 Unicode scalar values (with `…` replacing the last one when cut). Empty: `None`. Control characters are removed first.

The Generic adapter returns `None` from `build_title_run`. The core always asks the **Claude Code** adapter, whatever the space's default agent (`commands.md` §4.19).

## 6. Resume and restart

The core builds the resume `LaunchRequest` from the session record, not from the card's current editable fields, except model and permission mode:

| Item | Passed on resume | Evidence |
| --- | --- | --- |
| `--resume <cliSessionId>` | always | O |
| `--add-dir` | always, the session's additional directories resolved as below (the CLI does not restore them), then the card's attachments folder when it has attachments | O: not restored; re-passing works (2.1.326 `resume-adddir`) |
| cwd | the session's primary directory resolved as below | O for an unchanged folder; a worktree recreated at the same path: U, expected to work |
| `--model` | `card.model` if set; otherwise **omitted** | O: without `--model` a resume kept the session's saved model (2.1.326) |
| `--permission-mode` | `card.permissionMode` if set; else `sessions.permission_mode_observed` if any; else omitted | Decision 2026-11-29; O: a resume without the flag kept the previous mode |
| `--settings` | always, a new file with a new token | O |
| `--append-system-prompt-file` | composed again from the **current** global and board instructions at each resume (commands.md §4.15), a new file; omitted when empty | U: that a resumed session takes the new text |
| `CLAUDE_CONFIG_DIR` | always the session's recorded `sessions.claude_config_dir` (set when the session record was created, `commands.md` §4.14), never the board's current profile: the transcript and the login live in that directory | D |
| `--remote-control=<name>` | when `card.remoteControl` is on (§5.9) | D: a resume reconnects the Remote Control session recorded in the conversation by itself; passing the flag again: U |
| prompt | only if the user typed one in the resume dialog | O |

**Resolving the session's directories** (`commands.md` §4.7, schema.md `session_directories`). For each `session_directories` row in (role, position) order: if `worktree_id` is null (an in-place directory), the path is `effective_path`; otherwise it is the `path` of the `worktrees` row named by `worktree_id`. If that row is removed (`removed_at` set) the session is not resumable (`commands.md` §4.7). Recreating it (`worktree_create`) re-adds the worktree at the **same path** and revives the same row (decided at Gate 1, 2026-11-29; schema.md §4, §8), so `session_directories` is untouched and the resume runs in the same working directory. The CLI stores a session under a folder derived from its working directory (the recorded `transcript_path` values are `~/.claude/projects/<cwd slug>/<id>.jsonl`), so the same path gives the same slug and `--resume` is **expected to find the session; unverified until the Phase 3 manual run**. If it answers "No conversation found", the launch ends `failed` without `sessionStarted`, which makes the card restartable (`commands.md` §4.7).

**Deliberate deviation (decision after the contract review):** `BUILD_PROMPT.md` §3 says "Pass the model … again on every resume". Switchyard passes `--model` on resume only when the card has a model. With none, the CLI keeps the model the session was saved with (O on 2.1.326), which is the model the user saw; passing a default instead could silently switch it.

On the first launch, `--permission-mode` is passed only if `card.permissionMode` is set (decision 2026-11-29). Unknown session ID: exit 1 and `SessionEnd` `other` with no `SessionStart` → `failed` (O: `sequences/failed-bad-resume.jsonl`).

**Restart** (`commands.md` §4.7, "restartable"): a new session record with a new CLI session ID, launched with `--session-id` and the card's draft prompt, as a first launch. The earlier session stays in `session_history`.

## 7. Activity detector and the Generic adapter

### 7.1 `ActivityDetector`

Pure struct in `agent::activity`, used by both adapters, fed by `on_pty_output`, `on_pty_input` and `poll`:

- `terminalBusy` when output arrives more than `ECHO_GRACE_MS = 300` after the last input and the detector is idle.
- `terminalQuiet` when busy and no output for `QUIET_MS = 2000`.
- Initial state: idle. It emits edges only; the machine keeps the current level (`terminal_busy`, state-machine.md rule B2). Constants, not settings (U: tuned on real use).
- **Time.** The detector reads no clock. `ECHO_GRACE_MS` and `QUIET_MS` are measured only between the `at` values it is given, which are the AppCore clock (`ClockSource`, `commands.md` §5) at arrival. The quiet edge is emitted by the first `poll(at)` with `at - last_output_at ≥ QUIET_MS`. With the test clock, `TestClock::advance` runs one `poll` at the new time before it fires timers, so after an advance of 2 s or more over a terminal that wrote nothing, the level is quiet when the timer's row runs (`commands.md` §5).

The Claude Code adapter always runs it; in hooks mode the machine only records the level. O: the CLI writes nothing when idle at the prompt and about 13 chunks/s while a tool runs (spike §1).

### 7.2 Generic terminal adapter

- Capabilities: all `false`. `attachments_dir` is ignored.
- `probe`: resolve `genericCommand[0]` on `ctx.path_env` (or use it as a path if it contains a separator), subject to `ctx.allow_path_lookup` and `ctx.allowed_program` as in §5.2. No version. Under `AgentPolicy::TestOnly` no PATH lookup happens, so `genericCommand[0]` must be the absolute path of the fake (`fake-cli.md` §2).
- `build_launch` (with `relay: None`): `program` = resolved `genericCommand[0]`, `args` = the rest, `env` = `base_env` + `TERM`, `COLORTERM`, `SWITCHYARD_CARD_ID`, `cwd` = primary. No files, no token. The draft prompt is not passed.
- `AgentSession`: `on_hook`/`on_status_line` return nothing; `poll` returns only detector events.
- Relaunch: `session_start` from `ended`/`stopped`/`failed` creates a new session (commands.md §4.7).

## 8. Worktrees (`core/crates/worktree`)

```rust
pub trait WorktreeOps: Send + Sync {
    fn inspect(&self, path: &Path) -> Result<RepoInfo, WorktreeError>;
    fn create(&self, req: &CreateWorktree) -> Result<CreatedWorktree, WorktreeError>;
    fn list(&self, repo_root: &Path) -> Result<Vec<GitWorktree>, WorktreeError>;
    fn branch_exists(&self, repo_root: &Path, branch: &str) -> Result<bool, WorktreeError>;
    fn status(&self, worktree_path: &Path) -> Result<GitStatus, WorktreeError>;
    fn remove(&self, repo_root: &Path, worktree_path: &Path, force: bool) -> Result<(), WorktreeError>;
}
pub struct RepoInfo {
    pub git_root: Option<PathBuf>,     // top of this checkout (a linked worktree's own folder for a worktree)
    pub main_root: Option<PathBuf>,    // the main checkout's root: parent of the absolute git common dir
    pub current_branch: Option<String>,
    pub is_worktree: bool,
}
pub struct CreateWorktree {
    pub repo_root: PathBuf,
    pub path: PathBuf,                 // new worktree: from worktree_path(), below; recreation: the row's kept path
    pub branch: String,
    pub base_ref: Option<String>,
    pub existing_branch: bool,         // true when re-adding a removed worktree on its kept branch;
                                       // false with base_ref = the row's base_ref when that branch was deleted
                                       // and the caller asked for recreateBranch (commands.md §4.9)
}
pub struct CreatedWorktree { pub path: PathBuf, pub branch: String, pub base_commit: String }
pub struct GitWorktree { pub path: PathBuf, pub head: Option<String>, pub branch: Option<String>, pub prunable: bool }
pub struct GitStatus { pub exists: bool, pub dirty: bool, pub changed_files: u32, pub branch: Option<String> }
pub enum WorktreeError { NotARepository, BranchExists, InvalidBranchName, PathTaken, Git { exit_code: Option<i32>, stderr_first_line: String }, Io(std::io::Error) }

/// Pure: the folder for a worktree. `worktrees_dir` = platform::paths::worktrees_dir().
pub fn worktree_path(worktrees_dir: &Path, canonical_repo_root: &Path, branch: &str, taken: &dyn Fn(&Path) -> bool) -> PathBuf;
```

`GitStatus` is the git-level result. The wire type `WorktreeStatus` (`commands.md` §3) is built from it by the core, which adds `worktreeId`. They are different types on purpose.

Implemented with the `git` CLI resolved through the platform PATH, run with `-C <dir>` and `GIT_TERMINAL_PROMPT=0`, never through a shell, through `platform::process::run_capture`, with the child environment of §9 built from `AppCoreConfig.parent_env` (so in tests `HOME` is the test home and the owner's git configuration is not read):

| Operation | Command |
| --- | --- |
| inspect | `git -C <path> rev-parse --show-toplevel`, `--abbrev-ref HEAD`, `--path-format=absolute --git-common-dir` vs `--path-format=absolute --git-dir` (worktree if they differ; `main_root` = parent of the common dir) |
| branch name check | `git check-ref-format --branch <name>`; then `git -C <root> rev-parse --verify --quiet refs/heads/<name>` must fail, else `BranchExists` (skipped when `existing_branch`) |
| create | `git -C <root> worktree add -b <branch> <path> <base_ref or HEAD>`; with `existing_branch`: `git -C <root> worktree add <path> <branch>`; then `git -C <path> rev-parse HEAD` for `base_commit`. `<path>` must not exist or be an empty directory (git accepts both; O locally, git 2.50.1); never `-f` |
| list | `git -C <root> worktree list --porcelain -z` (git ≥ 2.36; checked locally with 2.50.1) |
| branch_exists | `git -C <root> rev-parse --verify --quiet refs/heads/<branch>`: exit 0 → true, exit 1 → false, else `Git` |
| status | `git -C <path> status --porcelain=v1 -z --untracked-files=normal`; dirty = any entry |
| remove | `git -C <root> worktree remove [--force] <path>`; never deletes the branch |

**Worktree location (decision after the contract review).** Nothing is written in the user's repository by Switchyard. Worktrees live under the app data directory:

```
<app data dir>/worktrees/<repo slug>-<repo hash>/<branch slug>
```

- `<repo slug>`: the last component of the canonical repository root, with every character outside `[A-Za-z0-9._-]` replaced by `-`, cut to 40 characters, never empty (`repo`).
- `<repo hash>`: the first 8 lowercase hex digits of SHA-256 over the UTF-8 bytes of `platform::paths::canonical_for_compare(repo root)`.
- `<branch slug>`: the branch name with `/` and `\`, the characters `<>:"|?*`, and control characters (U+0000 to U+001F, U+007F) replaced by `-`; trailing dots and spaces removed; a leading `.` replaced by `_`; cut to 80 characters; if the result is a Windows reserved name (`CON`, `PRN`, `AUX`, `NUL`, `COM1` to `COM9`, `LPT1` to `LPT9`, any case, with or without an extension) it gets a `_` prefix. If the folder is already taken (on disk or in the `worktrees` table, removed rows included), append `-2`, `-3`, … until free. This applies to new worktrees only.
- **Recreation keeps the path** (decided at Gate 1, 2026-11-29). Recreating a removed worktree never calls `worktree_path`: it re-adds the worktree at the removed row's `path`, on its kept branch, and revives that row (`commands.md` §4.9, which defines the checks: adopt an existing registration, clear a stale one, `worktreePathOccupied` if the folder holds anything else, `branchNotFound` if the branch was deleted). The removed row keeps the path reserved, so no other worktree takes it meanwhile.
- `git worktree add` itself records the worktree in the repository's own administrative area (`<git common dir>/worktrees/`) and creates the branch. That is git's bookkeeping for the worktree the user asked for, not a Switchyard file.
- Trust: whether the CLI shows its workspace trust dialog in such a folder is **U, checked in the Phase 3 manual run**. If it does, the Starting notice and notification (`answerPromptInTerminal`, state-machine T05) tell the user to answer it in the terminal, and a declined dialog leaves the card restartable.

Default branch name offered by the UI: `switchyard/<card title slug, max 40>-<first 6 of card ID>`.

## 9. Platform module and the PTY rules (`core/crates/platform`, core-engineer)

Everything platform-specific goes through this crate. No other crate calls `portable-pty`, `libc`, `nix`, `windows-sys` or spawns processes directly; `worktree`, `agent` and `relay` spawn through `platform::process`.

| Module | Provides |
| --- | --- |
| `paths` | `DataDir::resolve(override: Option<PathBuf>) -> DataDir`: the override (`AppCoreConfig.data_dir`, or `SWITCHYARD_DATA_DIR` in the app) if given, else the per-user app data dir for identifier `io.github.yontrack.switchyard`. Derived from it: `db_file()`, `log_dir()` (`<data>/logs`), `runtime_dir(launch_id)` (`<data>/run/<launch_id>`, 0700), `worktrees_dir()` (`<data>/worktrees`). Also `write_private_file()` (0600; ACL on Windows, U), `canonical_for_compare(path)` (resolves symlinks; case-folds on case-insensitive volumes). `home_dir()` and `managed_settings_dir()` (D, managed settings docs: macOS `/Library/Application Support/ClaudeCode`, Linux `/etc/claude-code`, Windows `C:\Program Files\ClaudeCode`) are called **only** by the app binary to fill `AppCoreConfig.home_dir` and `managed_settings_dir`; every other home or managed-settings lookup takes the value from `AppCoreConfig` |
| `env` | `login_path(home: &Path)`: on macOS and Linux, PATH captured once at start-up by running the user's login shell (`$SHELL -l -c` printing PATH between markers, 3 s timeout), falling back to the current PATH plus `/opt/homebrew/bin`, `/usr/local/bin`, `<home>/.local/bin`; not called when `AppCoreConfig.path_override` is set; on Windows, the current process PATH unchanged (no login shell; U). `resolve_program(name, path)` (PATHEXT on Windows). `child_env(parent_env, path)`: the allowlist below applied to `parent_env` (`AppCoreConfig.parent_env`) |
| `pty` | `spawn(PtySpawnSpec) -> PtySession` with `reader`, `writer`, `resize`, `pid`, `process_group`, `wait`; wraps `portable-pty` 0.9 |
| `process` | `terminate(session, grace)`; `ExitInfo { code: Option<i32>, signal: Option<i32> }`; `run_capture(program, args, env, cwd, timeout) -> Result<CapturedOutput>` (stdout, stderr, exit); `run_inherit(program, args, stdin: &[u8], timeout) -> Result<(ExitInfo, Vec<u8>)>` (inherited environment and stderr, the given stdin, captured stdout; used by the relay for chaining); `check_command_line(program, args) -> Result<(), CommandLineTooLong { limit, actual }>`: on Windows the encoded command line must stay at or under 30,000 UTF-16 units (the system limit is 32,767; U); no limit on macOS and Linux below `ARG_MAX` |
| `shell` | `quote_for_shell(arg)` for the status line command string; `chain_command(cmd) -> (program, args)` (`/bin/sh -c` or `cmd /C`) |

**Child environment allowlist** (O, spike §1): `HOME USER LOGNAME PATH SHELL LANG LC_* TMPDIR`, with `PATH = login_path()` (or the test override). Also passed through if set (U, not in the spike): `HTTP_PROXY HTTPS_PROXY NO_PROXY` (and lowercase forms), `SSL_CERT_FILE SSL_CERT_DIR NODE_EXTRA_CA_CERTS`. Windows (U): `USERPROFILE APPDATA LOCALAPPDATA SystemRoot PATHEXT COMSPEC TEMP TMP USERNAME HOMEDRIVE HOMEPATH`. Never passed: `CLAUDECODE`, any `CLAUDE_CODE_*` (O: a child with `CLAUDE_CODE_CHILD_SESSION=1` wrote no transcript), `ANTHROPIC_*`, any `SWITCHYARD_*` (Switchyard adds `SWITCHYARD_CARD_ID` itself), `CLAUDE_CONFIG_DIR` (the adapter adds it from the session's Claude profile, §5.4), any other variable.

**PTY rules** (O: spike "`portable-pty` smoke test"; all six are mandatory and each gets a unit or integration test on macOS and Linux):

1. Call `env_clear()` on the `CommandBuilder`, then add exactly the spec's env. Without it, the whole parent environment leaks.
2. Check that `cwd` exists and is a directory before spawning; fail with `directoryNotFound`. The crate silently falls back to `$HOME`.
3. Keep the writer for the life of the session. Dropping it types `\n` + Ctrl-D into the child.
4. Drop the slave handle right after spawn, so the reader sees EOF when the child exits.
5. Classify the exit by signal first, then by code. Take the signal number from the downcast `std::process::Child` (`ExitStatusExt::signal()`); never parse the `strsignal` text. `portable-pty` reports `exit_code() == 1` for every signalled child. If neither can be read, report `ExitInfo { code: None, signal: None }` (state-machine T28d).
6. Never use `Child::kill()` to stop a session (SIGHUP to the pid only). Stop sequence: SIGTERM to the process group (`killpg(pgid)`), wait up to 5 s, then SIGKILL to the group. Grandchildren that left the group (`setpgid`) can survive (O); version 1 does not track them and documents it as a known limit. Windows (U, not run): no signals; terminate the process tree through a Job Object with kill-on-close, assigned at spawn; a Switchyard stop shows as exit code 1, so the machine relies on `stopRequested` (T28).

Additional session rules: the reader runs on its own thread and never blocks on the UI (events.md §4 rule 3); ConPTY may ask for the cursor position at start (U), which the core answers when no view is attached (events.md §4 rule 7).

## 10. Cleanup

- After process exit: `unregister` the token, `cleanup(spec)` removes `settings.json`, `token`, `statusline-chain.json`, `instructions.md` and the runtime dir.
- At app start: remove every leftover `<data>/run/*` directory (a crash leaves them).
- Never removes worktrees, transcripts, anything under `~/.claude` or anything inside a Claude profile directory.

## 11. Unverified, to check in the Phase 3 manual run

- §5.10, the one-shot title run on the real CLI (2.1.332 or later): it exits 0 and prints one line with a subscription login; with a Claude profile directory; that `--tools ""` with `-p` leaves no tool; that `--no-session-persistence` writes no transcript; the time it takes (the timeout is 30 s).

Exec-form hooks for the eleven events other than `SessionStart`, and the relay timing budget (§4); `PermissionDenied` and `StopFailure` payloads; `agent_id` on hooks fired inside a subagent, including `PermissionRequest`; `--add-dir` with two directories; `--` before a prompt starting with `-`; trust of a worktree under `<app data>/worktrees/`; the bundle location of `switchyard-relay`; Esc while text streams; `/clear` changing the session ID; the project settings lookup for chaining (§5.7) and status lines set by MDM, registry or server-managed settings; the proxy and certificate env pass-through; `--append-system-prompt-file` with the real CLI on a fresh launch and on `--resume` (issue #10); a session under a Claude profile directory with the real CLI (its status line chaining, its transcript path and its login, issue #20); `--resume` from a worktree recreated at the same path (§6; expected to work); Remote Control (§5.9, issue #12): hooks for remote prompts, `CLAUDE_CODE_BRIDGE_SESSION_ID` seen by hook and status line commands, the `--remote-control=<name>` form, Enter after the typed slash commands, and the flag on resume; everything on Linux and Windows. No longer open: a status line payload can arrive before `SessionStart` (O: `sequences/failed-sighup.jsonl` with `statusline/failed-sighup.json`, status line at 525 ms, `SessionStart` at 527 ms).
