# Contract: agent adapters, hook relay, worktrees and the session rules

Status: draft for Gate 1. Owner of the code: adapter-engineer (`core/crates/agent`, `core/crates/worktree`). The core engineer calls these interfaces from the session manager and implements the platform module (§9). Evidence: `docs/spike-report.md` (cited as "spike §n") and `fixtures/spike/**`. Tested CLI points: **2.1.273 and 2.1.326**, macOS arm64 only.

Marking: **O** observed in the spike, **D** docs only, **U** unverified (a design assumption to check in the Phase 3 manual run).

## 1. Responsibilities

| Concern | Owner | Notes |
| --- | --- | --- |
| Building the program, argv, env and per-launch files | adapter (`build_launch`) | Spawning is the core's, through the platform PTY. |
| Parsing hook, status line and transcript data into `MachineEvent` and `MetadataUpdate` | adapter (`AgentSession`) | Never stores or logs raw data. |
| Hook endpoint (loopback HTTP server) and token registry | adapter (`agent::relay_server`) | The core routes delivered bodies to sessions. |
| Relay mode of the app binary | adapter (`agent::relay_client::run`) | Called from `core/src/main.rs` before Tauri starts. |
| Transcript tailing | adapter (inside `AgentSession::poll`) | Read-only. |
| Terminal activity detection | adapter (`agent::activity::ActivityDetector`) | Fed by the core. |
| State machine | adapter-engineer, separate crate `core/crates/state` | `state-machine.md`. |
| PTY, process groups, exit classification, env allowlist, PATH | core-engineer, `core/crates/platform` | §9. |
| Timers, persistence, Tauri events | core-engineer | |
| Worktree operations (git) | adapter (`core/crates/worktree`) | §8. |

## 2. Data types

```rust
pub enum AgentKind { ClaudeCode, Generic }                 // wire: "claudeCode" | "generic"

pub struct AdapterCapabilities {                           // wire: AdapterCapabilities, commands.md §3
    pub hooks: bool,            // emits hook events; false → Activity mode from launch
    pub resume: bool,
    pub model_selection: bool,
    pub permission_modes: bool,
    pub additional_dirs: bool,
    pub initial_prompt: bool,   // draft prompt is passed at launch
    pub cost: bool,
    pub transcript: bool,
}

pub struct ProbeContext { pub path_env: OsString, pub override_program: Option<PathBuf> }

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
    pub cli_session_id: Option<Uuid>,  // Claude: chosen by the core at first launch (v4), reused on resume
    pub kind: LaunchKind,
    pub cwd: PathBuf,                  // effective primary directory (worktree path when created)
    pub additional_dirs: Vec<PathBuf>, // effective paths, in card order
    pub model: Option<String>,
    pub permission_mode: Option<PermissionMode>, // resolved by the core, §6
    pub generic_command: Option<Vec<String>>,
    pub size: PtySize,
    pub base_env: Vec<(OsString, OsString)>,     // allowlisted env from platform::env (§9)
}

pub struct RelayRegistration {
    pub endpoint: SocketAddr,          // 127.0.0.1:<port>, one server per app run
    pub token: String,                 // per launch, 32 random bytes, lowercase hex
    pub relay_program: PathBuf,        // std::env::current_exe() of the app
    pub runtime_dir: PathBuf,          // <app data>/run/<launch_id>/, created 0700 by the core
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
    pub model: Option<ModelInfo>,      // ModelInfo { id, display_name }
    pub cost_usd: Option<f64>,
    pub cost_final: bool,              // true only from cost-state
    pub cost_incomplete: Option<bool>, // hasUnknownModelCost
    pub tokens: Option<TokenCounts>,   // cumulative, commands.md §3
    pub total_duration_ms: Option<u64>,
    pub api_duration_ms: Option<u64>,
    pub context_window_size: Option<u64>,
    pub context_used_percentage: Option<f64>,
    pub rate_limit_five_hour_pct: Option<f64>,
    pub rate_limit_seven_day_pct: Option<f64>,
    pub cli_version: Option<String>,
    pub observed_permission_mode: Option<PermissionMode>,
}

pub enum AdapterOutput {
    Machine(MachineEvent),                 // state-machine.md §4
    Metadata(MetadataUpdate),
    CliSessionIdChanged { new_id: Uuid },  // D: /clear and in-session /resume (untested)
    Notice(AdapterNotice),                 // TranscriptUnavailable, TranscriptAvailable
}

pub enum AdapterError { NotFound, VersionProbeFailed(String), InvalidRequest(String), Io(std::io::Error), PromptTooLong { limit: usize, actual: usize } }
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
    fn build_launch(&self, req: &LaunchRequest, relay: &RelayRegistration, probe: &AgentProbe)
        -> Result<LaunchSpec, AdapterError>;
    /// Create the parser/tailer for one launch, after a successful spawn.
    fn open_session(&self, req: &LaunchRequest, spec: &LaunchSpec) -> Box<dyn AgentSession>;
    /// Remove files_written and runtime_dir. Idempotent. Called after exit and at app start for leftovers.
    fn cleanup(&self, spec: &LaunchSpec) -> Result<(), AdapterError>;
}

pub trait AgentSession: Send {
    /// A body delivered by the relay server for this card's current launch.
    fn on_hook(&mut self, body: &[u8], at: EpochMs) -> Vec<AdapterOutput>;
    fn on_status_line(&mut self, body: &[u8], at: EpochMs) -> Vec<AdapterOutput>;
    /// PTY traffic, sizes only, for the activity detector.
    fn on_pty_output(&mut self, len: usize, at: EpochMs);
    fn on_pty_input(&mut self, at: EpochMs);
    /// Called by the core every 200 ms (and may be called more often). Tails the transcript and
    /// runs the activity detector. Must not block for more than a few milliseconds.
    fn poll(&mut self, at: EpochMs) -> Vec<AdapterOutput>;
}
```

The core drives each live launch from one task: relay deliveries, PTY activity, `poll`, process exit and timers are serialised into `SessionMachine::step` in arrival order. `at` is the core's wall clock at arrival.

## 4. Hook relay (Claude Code)

### Endpoint

- One HTTP/1.1 server per app run, bound to `127.0.0.1` on a port chosen by the OS (port 0). Never `0.0.0.0`, never IPv6 any. Implementation crate is the adapter engineer's.
- Routes: `POST /v1/hook/{cardId}` and `POST /v1/statusline/{cardId}`. Anything else: 404.
- Auth: header `X-Switchyard-Token` must equal the token registered for `cardId`'s current launch (constant-time compare). Missing, wrong or stale (an earlier launch): 401, body not read. O: wrong token got 401 (spike §2).
- Body: `Content-Type: application/json`, at most 16 MiB (a `PostToolUse` `tool_response` can hold a file). Over the limit: 413. The server answers **204 immediately** after reading the body, then hands `(cardId, kind, body, at)` to the core over a channel. A slow endpoint delays the CLI's exit by up to the hook timeout (O: spike §2 "hung endpoint").
- Registry: `TokenRegistry::register(card_id, launch_id, token)` before spawn, `unregister(card_id, launch_id)` after exit.
- Logged: route kind, card ID, status code, body length. Never the body, never the token.

### Relay mode of the app binary

`core/src/main.rs` checks `argv[1] == "relay"` before building Tauri and calls `switchyard_agent::relay_client::run(args) -> ExitCode`. No window, no Tauri, no database.

```
<app> relay hook       --url http://127.0.0.1:<port>/v1/hook/<cardId>       --token-file <runtime_dir>/token
<app> relay statusline --url http://127.0.0.1:<port>/v1/statusline/<cardId> --token-file <runtime_dir>/token [--chain-file <runtime_dir>/statusline-chain.json]
```

- `hook`: read stdin to EOF, read the token file, POST with `X-Switchyard-Token`, connect and total timeout 1 s. **Always exit 0 with empty stdout and stderr** on success, so the hook never makes a decision (D: "Exit code 0 with no output means the hook has no decision to report"). On failure, one line on stderr, exit 0. O: relay pattern, 13 ms (spike §2, `spike/relay.py`).
- `statusline`: read stdin to EOF; POST as above with a 500 ms timeout, errors ignored; then, if a chain file exists, run the user's status line command (§5.6) with the same stdin bytes and the inherited environment, copy its stdout to stdout and exit with its code; otherwise print nothing and exit 0. O: chaining (spike §2, §4, `spike/statusline.py`).
- The token is read from the 0600 file, never from argv or the environment (spike §7). Threat model (spike §2): the file protects against other local users, not against the session's own tools; a prompt-injected session could forge events for its own card. Impact: wrong card state only. Accepted.

### Per-launch settings file

`build_launch` writes `<runtime_dir>/settings.json` (0600) and `<runtime_dir>/token` (0600), and passes `--settings <runtime_dir>/settings.json`. Shape (O: `fixtures/spike/2.1.326/settings/session-settings.example.json`, here with the relay for every event, D2):

```json
{
  "hooks": {
    "<Event>": [ { "hooks": [ {
      "type": "command",
      "command": "<abs path of the app binary>",
      "args": ["relay", "hook", "--url", "http://127.0.0.1:<port>/v1/hook/<cardId>", "--token-file", "<abs runtime_dir>/token"],
      "timeout": 3
    } ] } ]
  },
  "statusLine": {
    "type": "command",
    "command": "<shell-quoted app binary> relay statusline --url <url> --token-file <quoted path> [--chain-file <quoted path>]"
  }
}
```

- Exec form (`command` + `args`, no shell) for hooks: O on macOS (spike §2). On Windows `command` must be a real `.exe` (D, U).
- No `matcher`: every tool, every notification type. O.
- `timeout: 3` seconds on every hook. The relay itself gives up after 1 s, so a hung endpoint delays exit by about 1 s. `SessionEnd` hooks share a 1.5 s budget by default (D, hooks docs), which a per-hook timeout raises.
- `statusLine.command` is a shell string (O). The platform module quotes paths for the platform shell (§9).
- **Never** set `disableAllHooks` (D1). Never write any other key.

**Registered events (D2, amended):** `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch`, `PermissionRequest`, `PermissionDenied`, `Notification`, `Stop`, `StopFailure`, `SessionEnd`. Twelve events, one relay spawn each.

**Not registered:** `SubagentStart`, `SubagentStop`, `InstructionsLoaded`, `MessageDisplay`, `PreCompact`, `PostCompact`, `PostModelSwitch`, `CwdChanged` and every other event. Reasons: no state (O: `InstructionsLoaded` and `MessageDisplay` on 2.1.326; `SubagentStop` from a background `prompt_suggestion` after every turn), and a spawn per event.

## 5. Claude Code adapter

### 5.1 Capabilities

`hooks, resume, model_selection, permission_modes, additional_dirs, initial_prompt, cost, transcript`: all `true`.

### 5.2 Probe and version range

- Program: `settings.claudePath` if set, else `claude` resolved on the PATH from `platform::env::login_path()` (§9). Not found: `program: None` → `agentUnavailable`.
- Version: run `<program> --version` with the allowlisted env, 5 s timeout. Parse `^(\d+)\.(\d+)\.(\d+) \(Claude Code\)` (O: `2.1.326 (Claude Code)`).
- **Tested range: `2.1.273` to `2.1.326` inclusive**, constant `TESTED_RANGE` in the adapter. Only those two points were run (D3 amendment). Outside the range, or unparsable: the launch **proceeds**, `version_tested: false`, and the core adds the notice `cliVersionUntested`. Transcript parsing stays on and tolerant (§5.5).

### 5.3 Launch argv

Order is fixed (U for the `--` rule; the rest O):

```
<claude>
  --settings <runtime_dir>/settings.json
  --session-id <uuid>            | --resume <uuid>
  [--model <model>]
  [--permission-mode <mode>]
  [--add-dir <dir1> <dir2> …]     (one flag, all dirs; variadic)
  -n <name>
  [--] [<prompt>]
```

- `--session-id` on a fresh launch with the UUID the core chose; `--resume` on a resume (O, spike §6).
- `--add-dir` is variadic (O with one directory; two or more: U), so `-n <name>` always follows it, separating the prompt (O, spike §5).
- `<name>`: `Switchyard: ` + card title truncated to 60 characters. It shows in `ps`; the title is less sensitive than the prompt.
- `<prompt>`: the draft prompt on a fresh launch, or the optional resume prompt. Omitted when empty. If it starts with `-`, `--` is inserted before it (U: commander-style end of options, not tested). O: positional prompt submitted as the first turn (spike §1).
- `--permission-mode` values: `default`, `acceptEdits`, `auto`, `bypassPermissions`, `dontAsk`, `plan`. `default` is accepted though `--help` lists `manual` (O, spike "Recheck").
- No `--debug`, no `--debug-file` in production.
- Prompt length: if the encoded argv exceeds 30,000 characters on Windows, return `PromptTooLong` (spike §1, U). No limit on macOS and Linux below the platform `ARG_MAX`.
- The argv is never logged (spike §1).

### 5.4 Environment

`base_env` from the platform allowlist (§9), plus `TERM=xterm-256color`, `COLORTERM=truecolor`, `SWITCHYARD_CARD_ID=<cardId>` (O). The token is never in the environment.

### 5.5 Hook mapping

Input: the JSON body. Unknown fields are ignored; missing optional fields are tolerated. If `session_id` differs from the launch's CLI session ID: when `hook_event_name == "SessionStart"` and `source ∈ {clear, resume, fork}`, emit `CliSessionIdChanged` then map normally (D); otherwise drop the body and count it. `subagent = agent_id` present and non-empty (O: `SubagentStop` has `agent_id`, `Stop` has none).

| `hook_event_name` | Condition | Output | Evidence |
| --- | --- | --- | --- |
| `SessionStart` | | `sessionStarted{source}`; metadata `model` if present (absent on resume) | O |
| `UserPromptSubmit` | | `promptSubmitted`; metadata `observed_permission_mode` | O |
| `PreToolUse` | | `toolStarted{toolUseId, toolName}` | O |
| `PostToolUse` | | `toolSucceeded{toolUseId}` | O |
| `PostToolUseFailure` | | `toolFailed{toolUseId, isInterrupt: is_interrupt ?? false}` | O |
| `PostToolBatch` | | `toolBatchFinished{rejectedCalls}`: count of `tool_calls[]` whose `tool_use_id` had no `PreToolUse` in this launch and whose `tool_response` is a string starting with `<tool_use_error>` | O: `hooks/resume/02-PostToolBatch.json` |
| `PermissionRequest` | | `permissionRequested{toolName}` | O |
| `PermissionDenied` | | `permissionDenied{toolName, reason}` | D |
| `Notification` | `notification_type == "idle_prompt"` | `idlePrompt` | O |
| `Notification` | `== "quota_auto_resume_fired"` | `quotaAutoResumed` | D |
| `Notification` | other | `otherHook{name: "Notification:<type>"}` | O (`permission_prompt`) |
| `Stop` | | `turnStopped` | O |
| `StopFailure` | | `turnFailed{error}` | D |
| `SessionEnd` | | `sessionEnded{reason}` | O |
| anything else | | `otherHook{name}` | |

Every event with a `permission_mode` field also yields `observed_permission_mode` (O; not a state signal, spike "Risks"). The first event with `transcript_path` starts the tailer (§5.6).

### 5.6 Transcript tailing

- Path: `transcript_path` from the first hook payload. Read-only. It may not exist yet (spike "Risks"): retry on each `poll`; after 30 s without the file, emit `Notice(TranscriptUnavailable)` and keep retrying.
- Start offset: on first open, scan the existing file once for the **last** `cost-state` record (baseline for cost and tokens on resume), then tail from the end-of-file offset at that moment. Records before it are history from earlier launches and must not trigger transitions.
- Read complete lines only (buffer a partial last line). Skip lines over 16 MiB and lines that fail to parse.
- **Parse only these records.** Prefilter each line by its `"type"` before full parsing, and drop everything else unread. Never copy, store or log a record (D3 amendment; decision 2026-11-29). `session-owner`, `api-request*`, `tools-used` and all other types are skipped.

| Record | Fields read | Output | Evidence |
| --- | --- | --- | --- |
| `type == "assistant"` | `message.id`, `message.model`, `message.usage.{input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, output_tokens_details.thinking_tokens}` | `Metadata` with cumulative `tokens` = baseline + sum over distinct `message.id` (last record per id wins; one response spans several records) | O: `2.1.326/transcript/assistant-record.json` |
| `type == "user"`, `isSidechain != true`, `toolDenialKind == "user-rejected"` or `toolUseResult == "User rejected tool use"` | `toolDenialBeforeRun` | `transcriptRejected{beforeRun}` | O: `2.1.326/transcript/interrupt-and-deny-records.json` |
| `type == "user"`, `isSidechain != true`, a text content block starting with `[Request interrupted by user` | `interruptedMessageId` presence | `transcriptInterrupted{hasInterruptedMessageId}` | O (same fixture). Esc while streaming text: U |
| `type == "cost-state"` | `totalCostUSD`, `totalDuration`, `totalAPIDuration`, `hasUnknownModelCost`, `modelUsage.*.{inputTokens, outputTokens, thinkingTokens, cacheReadInputTokens, cacheCreationInputTokens}` | `Metadata{cost_final: true}`; tokens = sum over models. Written twice per exit: process each, later wins (identical except `totalDuration`) | O: `2.1.326/transcript/cost-state-records.json` |

Denial against interrupt (for display only; both lead to `waitingForMe`): denial has `toolDenialBeforeRun: true` (2.1.326) or a marker without `interruptedMessageId`; interrupt has neither (O, spike "Gap 1", correction).

### 5.7 Status line

Each status line body yields `Machine(statusLine)` and a `Metadata` from these fields (O, `fixtures/spike/2.1.326/statusline/*.json`):

| Field | MetadataUpdate |
| --- | --- |
| `model.id`, `model.display_name` | `model` (the only model source on resume) |
| `cost.total_cost_usd` | `cost_usd`, `cost_final: false` (cumulative across resumes) |
| `cost.total_duration_ms`, `cost.total_api_duration_ms` | durations |
| `context_window.context_window_size`, `context_window.used_percentage` | context |
| `rate_limits.five_hour.used_percentage`, `rate_limits.seven_day.used_percentage` | rate limits (early warning only, not a state signal) |
| `version` | `cli_version` |

Status line token fields describe the current context window only; they are not cumulative and are not used for `tokens` (spike §4).

**Chaining.** In `build_launch`, find the user's effective `statusLine` by reading, never writing, in the CLI's precedence order and stopping at the first that defines `statusLine`: managed settings (if they define one, it overrides ours and live metadata comes only from the transcript), `<cwd>/.claude/settings.local.json`, `<cwd>/.claude/settings.json`, `~/.claude/settings.json` (D: settings docs; U: project settings looked up from the cwd and not from the repository root). If found and its `type` is `command`, write `{"command": "<its command>"}` to `<runtime_dir>/statusline-chain.json` (0600) and pass `--chain-file`. The relay runs it through `/bin/sh -c` on Unix (O: spike used a shell), through `cmd /C` on Windows (U). Parse errors in a settings file: skip that file.

### 5.8 Cost and model rules

- Live cost: last status line `cost.total_cost_usd`. Final: last `cost-state` `totalCostUSD`. A `cost-state` received after the last status line wins (it includes background calls, spike §4).
- Tokens: `cost-state` when present, plus transcript usage after it (`costStatePlusTranscript`).
- Model: status line `model.id` and `display_name`; `SessionStart` `model` on a fresh start. No model ID is ever hard-coded (decision 2026-11-29, flag B).
- Every cost shown is an API-equivalent estimate (D: `total_cost_usd` is "computed client-side at list price").

## 6. Resume

The core builds the resume `LaunchRequest` from the session record, not from the card's current editable fields, except model and permission mode:

| Item | Passed on resume | Evidence |
| --- | --- | --- |
| `--resume <cliSessionId>` | always | O |
| `--add-dir` | always, the session's effective additional directories (the CLI does not restore them) | O: not restored; re-passing works (2.1.326 `resume-adddir`) |
| cwd | the session's effective primary directory | O (resume from another directory: U) |
| `--model` | `card.model` if set; otherwise omitted (the CLI keeps the saved model) | O (2.1.326) |
| `--permission-mode` | `card.permissionMode` if set; else `sessions.permission_mode_observed` if any; else omitted | Decision 2026-11-29; O: a resume without the flag kept the previous mode |
| `--settings` | always, a new file with a new token | O |
| prompt | only if the user typed one in the resume dialog | O |

On the first launch, `--permission-mode` is passed only if `card.permissionMode` is set (decision 2026-11-29). Unknown session ID: exit 1 and `SessionEnd` `other` with no `SessionStart` → `failed` (O: `sequences/failed-bad-resume.jsonl`).

## 7. Activity detector and the Generic adapter

### 7.1 `ActivityDetector`

Pure struct in `agent::activity`, used by both adapters, fed by `on_pty_output`, `on_pty_input` and `poll`:

- `terminalBusy` when output arrives more than `ECHO_GRACE_MS = 300` after the last input and the detector is idle.
- `terminalQuiet` when busy and no output for `QUIET_MS = 2000`.
- Initial state: idle. Constants, not settings (U: tuned on real use).

The Claude Code adapter always runs it; the machine ignores its events in Hooks mode (state-machine.md). O: the CLI writes nothing when idle at the prompt and about 13 chunks/s while a tool runs (spike §1).

### 7.2 Generic terminal adapter

- Capabilities: all `false`.
- `probe`: resolve `genericCommand[0]` on the login PATH (or use it as a path if it contains a separator). No version.
- `build_launch`: `program` = resolved `genericCommand[0]`, `args` = the rest, `env` = `base_env` + `TERM`, `COLORTERM`, `SWITCHYARD_CARD_ID`, `cwd` = primary. No files, no relay registration (the core skips the token for adapters without `hooks`). The draft prompt is not passed.
- `AgentSession`: `on_hook`/`on_status_line` return nothing; `poll` returns only detector events.
- Relaunch: `session_start` from `ended`/`failed` creates a new session (commands.md §4.7).

## 8. Worktrees (`core/crates/worktree`)

```rust
pub trait WorktreeOps: Send + Sync {
    fn inspect(&self, path: &Path) -> Result<RepoInfo, WorktreeError>;
    fn create(&self, req: &CreateWorktree) -> Result<CreatedWorktree, WorktreeError>;
    fn list(&self, repo_root: &Path) -> Result<Vec<GitWorktree>, WorktreeError>;
    fn status(&self, worktree_path: &Path) -> Result<WorktreeStatus, WorktreeError>;
    fn remove(&self, repo_root: &Path, worktree_path: &Path, force: bool) -> Result<(), WorktreeError>;
}
pub struct RepoInfo { pub git_root: Option<PathBuf>, pub current_branch: Option<String>, pub is_worktree: bool }
pub struct CreateWorktree { pub repo_root: PathBuf, pub branch: String, pub base_ref: Option<String> }
pub struct CreatedWorktree { pub path: PathBuf, pub branch: String, pub base_commit: String }
pub struct GitWorktree { pub path: PathBuf, pub head: Option<String>, pub branch: Option<String>, pub prunable: bool }
pub struct WorktreeStatus { pub exists: bool, pub dirty: bool, pub changed_files: u32, pub branch: Option<String> }
pub enum WorktreeError { NotARepository, BranchExists, InvalidBranchName, Git { exit_code: Option<i32>, stderr_first_line: String }, Io(std::io::Error) }
```

Implemented with the `git` CLI resolved through the platform PATH, run with `-C <dir>` and `GIT_TERMINAL_PROMPT=0`, never through a shell:

| Operation | Command |
| --- | --- |
| inspect | `git -C <path> rev-parse --show-toplevel`, `--abbrev-ref HEAD`, `--git-common-dir` vs `--git-dir` (worktree if they differ) |
| branch name check | `git check-ref-format --branch <name>`; then `git -C <root> rev-parse --verify --quiet refs/heads/<name>` must fail, else `BranchExists` |
| create | `git -C <root> worktree add -b <branch> <path> <base_ref or HEAD>`; then `git -C <path> rev-parse HEAD` for `base_commit` |
| list | `git -C <root> worktree list --porcelain -z` (git ≥ 2.36; checked locally with 2.50.1) |
| status | `git -C <path> status --porcelain=v1 -z --untracked-files=normal`; dirty = any entry |
| remove | `git -C <root> worktree remove [--force] <path>`; never deletes the branch |

**Worktree location:** `<repo root>/.switchyard/worktrees/<branch with "/" replaced by "-">`. On first use in a repository, append the line `/.switchyard/` to `<git common dir>/info/exclude` if it is absent, so the main checkout stays clean. Reason: the CLI ran hooks with no trust dialog in folders inside an already-trusted repository (O, spike §2 "Workspace trust"), while a new folder elsewhere may stop at the trust dialog (spike requirement 7). Whether a worktree inside a trusted repository is trusted is U; the Starting timeout notice covers the other case.

**Gate 1 owner decision pending.** Writing `info/exclude` modifies a file in the user's repository that is not a worktree, which `CLAUDE.md` ("Protect the machine") does not allow without approval. If the owner declines, the location becomes `<parent of repo root>/<repo dir name>.switchyard-worktrees/<branch slug>` with no exclude write; everything else in this section is unchanged. The constant `WORKTREE_LAYOUT` in the worktree crate selects between the two, so the switch is one line.

Default branch name offered by the UI: `switchyard/<card title slug, max 40>-<first 6 of card ID>`.

## 9. Platform module and the PTY rules (`core/crates/platform`, core-engineer)

Everything platform-specific goes through this crate. No other crate calls `portable-pty`, `libc`, `nix`, `windows-sys` or spawns processes directly, except `worktree` and `agent::relay_client` which spawn through `platform::process::run_capture` / `run_inherit`.

| Module | Provides |
| --- | --- |
| `paths` | `app_data_dir()`, `app_log_dir()`, `runtime_dir(launch_id)` (0700), `write_private_file()` (0600; ACL on Windows, U), `home_dir()`, `canonical_for_compare(path)` (resolves symlinks; case-folds on case-insensitive volumes) |
| `env` | `login_path()`: PATH captured once at start-up by running the user's login shell (`$SHELL -l -c` printing PATH between markers, 3 s timeout), falling back to the current PATH plus `/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`; `resolve_program(name, path)` (PATHEXT on Windows); `child_env()` |
| `pty` | `spawn(PtySpawnSpec) -> PtySession` with `reader`, `writer`, `resize`, `pid`, `process_group`, `wait`; wraps `portable-pty` 0.9 |
| `process` | `terminate(session, grace)`, `ExitInfo { code: Option<i32>, signal: Option<i32> }`, `run_capture(program, args, env, cwd, timeout)` |
| `shell` | `quote_for_shell(arg)` for the status line command string; `chain_command(cmd) -> (program, args)` (`/bin/sh -c` or `cmd /C`) |

**Child environment allowlist** (O, spike §1): `HOME USER LOGNAME PATH SHELL LANG LC_* TMPDIR`, with `PATH = login_path()`. Also passed through if set (U, not in the spike): `HTTP_PROXY HTTPS_PROXY NO_PROXY` (and lowercase forms), `SSL_CERT_FILE SSL_CERT_DIR NODE_EXTRA_CA_CERTS`. Windows (U): `USERPROFILE APPDATA LOCALAPPDATA SystemRoot PATHEXT COMSPEC TEMP TMP USERNAME HOMEDRIVE HOMEPATH`. Never passed: `CLAUDECODE`, any `CLAUDE_CODE_*` (O: a child with `CLAUDE_CODE_CHILD_SESSION=1` wrote no transcript), `ANTHROPIC_*`, any other variable.

**PTY rules** (O: spike "`portable-pty` smoke test"; all six are mandatory and each gets a unit or integration test on macOS and Linux):

1. Call `env_clear()` on the `CommandBuilder`, then add exactly the spec's env. Without it, the whole parent environment leaks.
2. Check that `cwd` exists and is a directory before spawning; fail with `directoryNotFound`. The crate silently falls back to `$HOME`.
3. Keep the writer for the life of the session. Dropping it types `\n` + Ctrl-D into the child.
4. Drop the slave handle right after spawn, so the reader sees EOF when the child exits.
5. Classify the exit by signal first, then by code. Take the signal number from the downcast `std::process::Child` (`ExitStatusExt::signal()`); never parse the `strsignal` text. `portable-pty` reports `exit_code() == 1` for every signalled child.
6. Never use `Child::kill()` to stop a session (SIGHUP to the pid only). Stop sequence: SIGTERM to the process group (`killpg(pgid)`), wait up to 5 s, then SIGKILL to the group. Grandchildren that left the group (`setpgid`) can survive (O); version 1 does not track them and documents it as a known limit. Windows (U, not run): no signals; terminate the process tree through a Job Object with kill-on-close, assigned at spawn; a Switchyard stop shows as exit code 1, so the machine relies on `stopRequested` (T28).

Additional session rules: the reader runs on its own thread and never blocks on the UI (events.md §4 rule 3); ConPTY may ask for the cursor position at start (U), which the core answers when no view is attached (events.md §4 rule 7).

## 10. Cleanup

- After process exit: `unregister` the token, `cleanup(spec)` removes `settings.json`, `token`, `statusline-chain.json` and the runtime dir.
- At app start: remove every leftover `<app data>/run/*` directory (a crash leaves them).
- Never removes worktrees, transcripts or anything under `~/.claude`.

## 11. Unverified, to check in the Phase 3 manual run

`PermissionDenied` and `StopFailure` payloads; `--add-dir` with two directories; `--` before a prompt starting with `-`; trust of a worktree under `.switchyard/worktrees/`; Esc while text streams; `/clear` changing the session ID; project settings lookup from the cwd for chaining; the proxy and certificate env pass-through; everything on Linux and Windows.
