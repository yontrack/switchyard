# Contract: fake CLI, its scenario format and the end-to-end harness

Status: revision 11 (print mode for the one-shot title run, `titleRun` in the sidecar, the print state file, 2026-12-17); revision 10 (the `stopped` state: `app-quit` and `app-quit-crash` end in `stopped`, row T28e, issue #26, 2026-12-05); revision 9 (Remote Control: `--remote-control=<name>`, the bridge variable, the `remoteControl` step and scenario field, `CORE:` waits, the `remoteControl` and `advanceMs` expectations, issue #12, 2026-12-05); revision 8 (scenario `background-agents` renamed `background-tasks`, expectation `backgroundTasks`, issue #25, 2026-12-05); revision 7 (`appendSystemPrompt` in the state file, issue #10, 2026-12-05); revision 6 (scenario `background-agents`, expectation `backgroundAgents`, issue #25, 2026-12-05); revision 5 (`claudeConfigDir` in the state file, issue #20, 2026-12-04); revision 4 (sidecar `promptScenarios`, issue #13, 2026-11-30); revision 3 was the Gate 1 draft. Owner of the code: test-engineer (`core/crates/fake-cli`, `core/crates/e2e`, `fixtures/scenarios/`). Every automated test that needs an agent uses the fake. The real `claude` never runs in tests.

## 1. What the fake is

A Rust binary, `switchyard-fake-cli`, built in the workspace so it runs on macOS, Linux and Windows (a script would not satisfy Windows exec-form hooks, which need a real `.exe`; adapter.md §4). The core launches it through the **unchanged** Claude Code adapter path: same argv, same per-launch settings file, same relay (`switchyard-relay`), same transcript tailing. Only the program path differs.

It behaves like the CLI as observed in the spike:

| Real CLI behaviour (evidence) | Fake |
| --- | --- |
| Parses `--settings`, `--session-id`/`--resume`, `--model`, `--permission-mode`, `--remote-control=<name>`, `--add-dir…`, `-n`, `--`, positional prompt (adapter.md §5.3) | Parses the same; rejects unknown flags with exit 2 so argv drift is caught. `--remote-control` without `=<name>` is rejected too, since the adapter always passes the `=` form |
| Sets `CLAUDE_CODE_BRIDGE_SESSION_ID` for hook and status line commands while Remote Control is connected (D, adapter.md §5.9) | Same, while its Remote Control flag is on (§3, `remoteControl`); the value is `fake-bridge-<cli-session-id>` |
| `--version` prints `2.1.326 (Claude Code)` | Prints the sidecar `version` (§2), default `2.1.326` |
| Runs every `type: "command"` hook in the settings file, exec form, payload on stdin, honours `timeout` (spike §2) | Same: spawns the configured `command` with its `args` (the real `switchyard-relay` in end-to-end tests), the body on stdin |
| Runs `statusLine.command` through the shell with the payload on stdin and renders its stdout (spike §4) | Same, and writes the output to the terminal |
| Writes the transcript at `transcript_path` | Writes JSON lines to `<TMPDIR>/switchyard-fake-cli/<cli-session-id>.jsonl`, and reports that path in every hook and status line payload. Never writes under `~/.claude`. |
| Puts the terminal in raw mode and reads keystrokes | Same; `waitInput` steps match raw bytes |
| SIGTERM: `SessionEnd` `other`, then exit 143; SIGHUP: `SessionEnd` `other`, then exit 129 (O: `sequences/failed-sigterm.jsonl`, `sequences/failed-sighup.jsonl`) | Default signal handlers do exactly that (§3, signals); scenarios may override |

**State file.** `<TMPDIR>/switchyard-fake-cli/<cli-session-id>.state.json` is written before the first step, again at exit, and on every `cost` step. It records `scenario` and `resume` (both set by each fresh launch of the session, from its scenario; a resume leaves them), `tokens` (oldest first, one per launch, the contents of the file named by `--token-file` in the settings file's first hook `args`), `cost` (`{usd, input, output, cacheRead, cacheCreation}`, the running totals, carried across resumes), and `launches`: one `{argv, scenario, cwd, cardId, claudeConfigDir, appendSystemPrompt}` per launch, oldest first (`cardId` is `SWITCHYARD_CARD_ID`, or `null`; `claudeConfigDir` is `CLAUDE_CONFIG_DIR`, or `null`, issue #20; `appendSystemPrompt`, issue #10, is the contents of the file named by `--append-system-prompt-file`, read at start, or `null` without the flag). The fake accepts `--append-system-prompt-file <path>` and exits 1 with `Error: cannot read <path>` on stderr if the file cannot be read. The fake never reads or writes inside `CLAUDE_CONFIG_DIR`. A Generic launch has no `--session-id`: its state file has a random UUID as its name and `tokens: []`. The state file lives in the test's temporary `TMPDIR` only; the harness may read it to assert argv.

**Print mode** (2026-12-17, `adapter.md` §5.10). With `-p` the fake runs no scenario, sends no hook and writes no transcript. It accepts exactly the flags of `adapter.md` §5.10 (`--model`, `--output-format`, `--tools`, `--strict-mcp-config`, `--disable-slash-commands`, `--no-session-persistence`, `--system-prompt`) and rejects any other, or a positional argument, with exit 2. It reads standard input to the end, then writes `<TMPDIR>/switchyard-fake-cli/print-<random UUID>.json` holding `{argv, cwd, claudeConfigDir, stdinBytes, cardId}` (never the text itself), then behaves as the sidecar's `titleRun` says: `{ "stdout"?: string, "exitCode"?: number, "delayMs"?: number }`, every field optional. Without `stdout`, it prints a title made from the input: its first line that is not blank, trimmed, first 6 words, prefixed with `Fake: `, then a newline. `exitCode` defaults to 0; `delayMs` (default 0) is slept before printing, to exercise the core's timeout.


- The end-to-end harness constructs `AppCore` with `AgentPolicy::TestOnly { fake_cli }` (`commands.md` §5) and sets `settings.claudePath` to the same path through `settings_update` before creating cards. The core refuses any other agent program and never looks `claude` up on a PATH.
- The scenario is chosen by the launch, in this order:
  1. a positional prompt of the form `@scenario <name>` (the card's draft prompt in tests);
  1b. a positional prompt equal to a key of the sidecar's `promptScenarios` map: the scenario it names (lets a card show a realistic prompt, for the README screenshots);
  2. on `--resume <id>`: the `resume` field remembered in the state file (from the scenario of the session's fresh launch); a resume prompt `@scenario <name>` overrides it;
  3. for the Generic adapter: the argv `["<absolute path of the fake>", "--generic", "--scenario", "<name>"]` (the card's `genericCommand`). Under `AgentPolicy::TestOnly` no PATH lookup happens, so the first element must be the absolute path given as `fake_cli` (`adapter.md` §7.2); a bare `switchyard-fake-cli` is refused with `agentUnavailable`.
  4. a fresh launch with no prompt runs the scenario `no-prompt`; the sidecar field `defaultScenario` overrides that name.
- **Sidecar config:** `<fake executable path>.config.json`, `{"scenarioDir": "...", "version": "2.1.326", "fixturesDir": "...", "defaultScenario": "...", "promptScenarios": {"<exact prompt>": "<scenario name>"}, "titleRun": {...}}`, every field optional, unknown fields rejected (exit 2), written by the harness. `fixturesDir` (default: the repository's `fixtures/`, resolved at compile time) is where `fixture` paths are resolved. `version` is the only source of the `--version` output, because the core's version probe runs `--version` with no prompt and no scenario. A test that needs another version (`untested-version`) **copies** the fake binary to its own temporary path (a copy, not a symlink: `current_exe()` resolves symlinks on Linux), writes a sidecar next to the copy, and points `fake_cli` and `claudePath` at the copy. Default `scenarioDir`: `fixtures/scenarios/` resolved at compile time from the crate's manifest directory.
- Unknown scenario: print `fake-cli: unknown scenario <name>` on stdout and exit 1. An invalid scenario file also exits 1, with the reason on stderr.
- A positional prompt that is neither `@scenario <name>` nor a key of `promptScenarios` exits 1.
- `--resume <id>` with no `@scenario` prompt and no remembered `resume` field (no state file, or a `resume` of `null`) behaves as an unknown session: it prints the real CLI's message (O, spike report §6) `No conversation found with session ID: <id>` on stdout and exits 1, sending no hook.

## 3. Scenario file format: JSON

**JSON, not YAML.** Reasons: every payload it carries (hook bodies, status line payloads, transcript records) is JSON already and can be pasted from `fixtures/spike/` unchanged; `serde_json` is already a dependency, with no YAML parser to add, audit and licence-check; JSON has no implicit typing traps (`no`, `1.10`, `on`). The one drawback, no comments, is handled by a `note` field on every step.

```ts
interface Scenario {
  name: string;                       // equals the file name without .json
  description: string;
  rows: string[];                     // state-machine.md rows this scenario covers, e.g. ["T01","T02","T17"]
  version?: string;                   // the `version` field of status line payloads; default "2.1.326". Not the --version output (§2)
  model?: { id: string; displayName: string }; // default { id: "fake-model", displayName: "Fake" }; never a real ID
  permissionMode?: string;            // value put in hook payloads, default "auto"
  resume?: string;                    // scenario name used when this session is resumed
  signals?: { SIGTERM?: Step[]; SIGHUP?: Step[]; SIGINT?: Step[] }; // replaces the default handler; must end with exit
  remoteControl?: 'connect' | 'unavailable'; // default 'connect': launched with --remote-control, the fake is connected from its first step; 'unavailable': it never is (until a remoteControl step)
  steps: Step[];
  expect: Expectation[];              // read by the test harness, not by the fake
}

type Step = { id?: string; afterMs?: number; note?: string } & (   // afterMs: delay after the previous step ends, default 0
  | { do: 'hook'; event: string; fields?: object; fixture?: string;
      token?: 'current' | 'previousLaunch';  // default 'current' (through the relay)
      expectStatus?: number }                 // only with token 'previousLaunch'
  | { do: 'statusLine'; fields?: object; fixture?: string }
  | { do: 'transcript'; record?: object; fixture?: string; index?: number }
  | { do: 'output'; text?: string; base64?: string }
  | { do: 'spinner'; durationMs: number; rateHz?: number }          // default 13 Hz (spike §1)
  | { do: 'waitInput'; match: string; timeoutMs?: number; onTimeout?: 'fail' | 'continue' } // match: JSON string of the raw bytes, e.g. "\r", "\u001b", "1"
  | { do: 'cost'; usd: number; tokens?: { input: number; output: number; cacheRead: number; cacheCreation: number } } // sets the running totals used by later statusLine/costState steps
  | { do: 'costState' }                                             // writes two identical cost-state records (spike §4)
  | { do: 'exit'; code: number }
  | { do: 'killSelf'; signal: 'SIGKILL' | 'SIGTERM' | 'SIGHUP' }
  | { do: 'hang' }                                                  // wait forever (stop-by-app tests)
  | { do: 'remoteControl'; connected: boolean }                     // sets the Remote Control flag for later hook and status line commands
);

interface Expectation {
  afterStep?: string;                  // step id; default: after the scenario ends
  advanceTimer?: 'startupNotice' | 'degraded' | 'silence' | 'toolTimeout'; // TestClock::advance by that setting (commands.md §5)
  state?: SessionState;
  stuckReason?: StuckReason['kind'];
  notices?: CardNotice['kind'][];      // CardSummary.notices kinds, in order
  notification?: NotificationKind | null; // a kind: one of that kind was emitted for the card since the previous
                                       // expectation was checked; null: none was, checked at the end of withinMs
  toolInFlight?: boolean;              // CardSummary.status.toolInFlight !== null
  backgroundTasks?: number;           // CardSummary.status.backgroundTasks (issue #25)
  sessionEndReason?: string;           // CardSummary.status.exit.sessionEndReason
  resumable?: boolean;                 // CardSummary.resumable
  restartable?: boolean;               // CardSummary.restartable
  remoteControl?: Partial<RemoteControlStatus>; // CardSummary.remoteControl, only the fields given
  advanceMs?: number;                  // TestClock::advance by this many ms, after advanceTimer
  withinMs?: number;                   // default 1000 (badge within one second)
  appAction?: 'stop' | 'quit' | 'resume' | 'restart' | 'typeAnswer' | 'crash' | 'relaunch'
    | 'remoteControlOn' | 'remoteControlOff';  // what the harness does at this point; the last two: card_update { remoteControl }
}
```

Order within one expectation: wait for `afterStep` (§7.1); then `advanceTimer`; then check `state`, `stuckReason`, `notices`, `notification`, `toolInFlight`, `backgroundTasks`, `sessionEndReason`, `resumable` and `restartable` within `withinMs`; then perform `appAction`. `restart` calls `session_start` on an ended, stopped or failed card; `crash` calls `AppCore::crash_for_test`; `relaunch` opens a new `AppCore` on the same data directory (`commands.md` §5).

Step semantics:

- Steps run strictly in order. `afterMs` is measured from the end of the previous step, so the timeline is deterministic. A `hook` step ends when the relay process exits, which is how the real CLI behaves for synchronous hooks. A `hook` step runs every command the settings file registers for its event; for an event it does not register, nothing is run.
- **`hook` body.** The common fields are `session_id`, `transcript_path`, `cwd`, `hook_event_name` and `permission_mode` (the `--permission-mode` argument, else the scenario's `permissionMode`, else `auto`). `SessionStart` has no `permission_mode`, has `source` (`startup` on a fresh launch, `resume` on `--resume`) and, on a fresh launch only, `model` (the scenario model id). Then the `fixture` body if given (the `body` of a recorded file), with `session_id`, `transcript_path`, `cwd` and `hook_event_name` rewritten, and its `model` and `permission_mode`, when present, replaced by the values above, so no recorded model id reaches a payload. Then `fields`, merged shallowly on top. A `SessionStart` whose `fields.session_id` differs from the current one makes the fake use that id, and the transcript `<TMPDIR>/switchyard-fake-cli/<new id>.jsonl`, for every later step (`clear`); the state file keeps its name. Fixture paths are relative to `fixturesDir` (§2).
- `hook` with `token: "previousLaunch"`: the fake does not run the relay. It POSTs the body itself to the hook URL from the settings file, with header `X-Switchyard-Token` set to the token of the previous launch of this CLI session (the second-to-last entry of `tokens` in the state file), and compares the HTTP status with `expectStatus` (default 401). On a mismatch it prints `fake-cli: expected HTTP <n>, got <m>`; if no previous token exists or the POST fails, `fake-cli: expected HTTP <n>, got none`; either way it exits 3, which fails the scenario's final expectation.
- `transcript` appends one line; with `fixture` and `index` it takes element `index` of a fixture array (e.g. `spike/2.1.326/transcript/interrupt-and-deny-records.json`, default index 0). `record` is merged deeply into the fixture record (or is the record without a fixture). `sessionId`/`session_id`, when present, are rewritten, and `message.model`, when present, is replaced by the scenario model id.
- **`statusLine` payload:** `session_id`, `transcript_path`, `cwd`, `session_name` (from `-n`), `cost` (`total_cost_usd`: the running total, carried across resumes; durations), `context_window`, `workspace.{current_dir, project_dir, added_dirs}` (`added_dirs` from `--add-dir`), `model` (`{id, display_name}` of the scenario), `version` (`Scenario.version`, default `2.1.326`). With a `fixture`, its body replaces the generated `session_name`, `cost` durations and `context_window`; `session_id`, `transcript_path`, `cwd`, `model`, `version`, `cost.total_cost_usd`, `workspace.current_dir` and `workspace.added_dirs` are still set over it (`workspace.project_dir` only when absent). Then `fields`, merged shallowly. The fake runs the settings file's `statusLine.command` through the shell with the payload on stdin; its stdout, with trailing line ends removed, is written to the terminal followed by CRLF, or nothing if empty.
- **`waitInput` answered by the core:** a `waitInput` step whose `note` starts with `CORE:` waits for bytes the core types itself (Remote Control, `commands.md` §4.7). It needs no `typeAnswer`, and `afterStep` on it gives no synchronisation.
- **`waitInput`:** bytes typed before the step starts stay buffered. Matching is on raw bytes, as a substring, in arrival order; a match consumes the buffer up to and including the matched bytes. `timeoutMs` is absent by default (wait forever).
- **Timeouts:** a hook command with no `timeout` in the settings file is killed after 60 s; the status line command after 5 s. The run continues either way.
- **Signals.** Without a `signals` override, SIGTERM, SIGHUP and SIGINT behave alike: if a `SessionStart` hook has been sent, send `SessionEnd` with `reason: "other"`; then exit 128 + the signal number (143, 129, 130; 130 is a choice, SIGINT was not observed). A signal that arrives before the first step is held and handled at the first step. An override runs its steps instead (it must end with `exit` or `killSelf`). `killSelf` restores the default disposition and raises the signal, so no hook runs. On Windows, `signals` overrides and the default handlers never trigger, and `killSelf` exits with 128 + the signal number.
- **Exit codes of the fake itself** (scenarios script the CLI's own): 1 unknown or invalid scenario, prompt that is not `@scenario`, or no conversation to resume; 2 bad argv, sidecar, settings file or token file; 3 `previousLaunch` status mismatch; 96 fixture or scenario error while running; 97 `waitInput` timed out with `onTimeout: "fail"` (the default); 98 stdin closed during a `waitInput`.
- Timers in tests: the harness owns a `TestClock` (`commands.md` §5); `advanceTimer` advances it, so no test sleeps for minutes. Advancing for a timer that is not armed fires nothing (for example `silence` while a tool is in flight or while Stuck, state-machine.md rule TM).
- Each scenario run is bounded: the harness fails a test that does not finish within 30 s of wall time.

## 4. Example

```json
{
  "name": "permission-approve",
  "description": "Prompt, tool needs permission, user approves, tool runs, turn stops.",
  "rows": ["T01", "T02", "T11", "T15", "T35", "T12", "T14", "T17", "T28b"],
  "steps": [
    { "do": "output", "text": "\u001b[c" },
    { "do": "hook", "event": "SessionStart", "afterMs": 400, "fields": { "source": "startup" } },
    { "do": "hook", "event": "UserPromptSubmit", "afterMs": 150 },
    { "do": "hook", "event": "PreToolUse", "afterMs": 900, "fields": { "tool_name": "Bash", "tool_use_id": "toolu_fake_1", "tool_input": { "command": "ping -c 2 localhost" } } },
    { "id": "ask", "do": "hook", "event": "PermissionRequest", "afterMs": 30, "fields": { "tool_name": "Bash" } },
    { "do": "waitInput", "match": "1", "timeoutMs": 10000 },
    { "id": "approved", "do": "statusLine", "afterMs": 100 },
    { "do": "spinner", "durationMs": 1500 },
    { "do": "hook", "event": "PostToolUse", "fields": { "tool_name": "Bash", "tool_use_id": "toolu_fake_1" } },
    { "do": "hook", "event": "PostToolBatch", "afterMs": 5, "fields": { "tool_calls": [ { "tool_name": "Bash", "tool_use_id": "toolu_fake_1", "tool_response": "ok" } ] } },
    { "do": "cost", "usd": 0.0123 },
    { "do": "statusLine", "afterMs": 300 },
    { "id": "stopped", "do": "hook", "event": "Stop", "afterMs": 600 },
    { "do": "waitInput", "match": "/exit\r", "timeoutMs": 10000 },
    { "do": "hook", "event": "SessionEnd", "fields": { "reason": "prompt_input_exit" } },
    { "do": "costState", "afterMs": 20 },
    { "do": "exit", "code": 0, "afterMs": 300 }
  ],
  "expect": [
    { "afterStep": "ask", "state": "needsPermission", "notification": "needsPermission", "appAction": "typeAnswer" },
    { "afterStep": "approved", "state": "running" },
    { "afterStep": "stopped", "state": "waitingForMe", "notification": "waitingForMe" },
    { "state": "ended", "resumable": true, "restartable": false }
  ]
}
```

`typeAnswer` means the harness writes the bytes the next `waitInput` expects through `session_write`, as a user would.

## 5. Required scenarios

Every row of `state-machine.md` §5.3 is covered by at least one scenario, or is listed as unit-test only below (state-machine unit tests cover each row too; these prove the end-to-end path). Files go in `fixtures/scenarios/`. A scenario named `x` with variants is one file per variant, `x-<variant>.json`.

The `readme-*` scenarios (issue #13) script the README screenshots, not state-machine rows: their `rows` is empty, they are exempt from this table, and their `expect` lists still run in the end-to-end suite. `readme-running`, `readme-permission` and `readme-waiting` end in `hang` in running, needs permission and waiting for me; `readme-ended-1` and `readme-ended-2` end with a cost and exit 0.

| Scenario | What it scripts | Rows |
| --- | --- | --- |
| `happy-path` | SessionStart startup, prompt, Bash fails once (PostToolUseFailure), batch, Stop, idle_prompt, second prompt, Read succeeds, Stop, `/exit`, SessionEnd (in waitingForMe), costState, exit 0. Replays `fixtures/spike/2.1.326/hooks/main/*` | T01, T02, T10, T11, T12, T13, T14, T17, T45, T47, T22, T26, T28b |
| `no-prompt` | Launch with an empty draft: SessionStart, no prompt, `/exit` | T03 |
| `permission-approve` | §4 | T15, T35, T37 |
| `permission-deny` | PermissionRequest, wait Esc, transcript denial pair (`toolDenialBeforeRun: true`), status line 160 ms later, no hook | T36, T47 |
| `permission-next-events` | One file per variant: after PermissionRequest comes PreToolUse / Stop / a second PermissionRequest / PermissionDenied (with `tool_use_id`) / UserPromptSubmit / StopFailure / a `Notification` `permission_prompt`; plus a variant where PermissionRequest arrives while waiting for me | T38, T39, T40, T41, T42, T43, T44, T46 |
| `interrupt-tool` | Approved tool, spinner, Esc, transcript interrupt pair with `interruptedMessageId`, silence | T21, T11 |
| `background-tasks` | Issue #25. The main agent launches two background subagents (Agent `run_in_background`) and a background shell, then Stop with those three plus a `monitor` in `background_tasks` (stays running, `backgroundTasks: 3`, no notification); `agent_id` hooks; then, three times, a main UserPromptSubmit (a task reporting back) and a Stop counting again: two left, only the shell left (running, 1), none (waitingForMe, notified) | T10, T17, T17b, T23 |
| `subagent-noise` | While running: a main PreToolUse, then hooks with `agent_id` (PreToolUse, PostToolUse) and an `otherHook`, then the main PostToolUse; Stop; then more `agent_id` hooks and an `otherHook` | T23, T23b, T47 |
| `repeated-failures` | One PostToolUseFailure with `is_interrupt: true` (not counted), then four ordinary ones, then a fifth (default threshold 5), then a sixth PreToolUse, then PostToolUse success | T13b, T13, T13c, T49, T49b |
| `rejected-calls` | One PostToolUseFailure, then a PostToolBatch holding that call plus four `<tool_use_error>` calls without PreToolUse (1 + 4 = 5) | T13, T14c |
| `silence` | Prompt, then nothing; harness advances `silence`; then a hook arrives | T24, T48 |
| `tool-timeout` | PreToolUse, spinner, harness advances `silence` (nothing fires: the timer is not armed while a tool is in flight; must stay running) then `toolTimeout`; then PostToolUse | T11, T25, T48 |
| `stuck-subagent` | Stuck on silence, then a subagent hook | T48b |
| `stuck-exits` | Stuck on silence, then Stop / PermissionRequest / transcript interrupt / a second `silence` advance (fires nothing, stays Stuck, no notification), one variant each | T51, T51b, T51c, T24 |
| `rate-limit` (docs only) | StopFailure `rate_limit`, then Notification `quota_auto_resume_fired`; variant with UserPromptSubmit | T18, T50 |
| `turn-error` (docs only) | StopFailure `server_error` | T19 |
| `auto-denied` (docs only) | PreToolUse, then PermissionDenied with the same `tool_use_id` and a `reason`, while running; the card shows no tool in flight afterwards | T16 |
| `idle-backstop` | UserPromptSubmit, no Stop, Notification `idle_prompt` | T20 |
| `trust-dialog` | Output the trust dialog text, no hook; harness advances `startupNotice`; `waitInput "\r"`; then SessionStart and a prompt (before the degraded timer, so hooks mode throughout) | T05, T02 |
| `trust-declined` | Trust dialog, `waitInput "\u001b"`, exit 0 with no hook. Final: `ended`, `resumable: false`, `restartable: true` | T05, T28b |
| `restart-after-decline` | Follows `trust-declined` (chain, §7.1): the harness restarts the card with the draft prompt `@scenario restart-after-decline`; the new launch has a new `--session-id`, SessionStart, prompt, Stop | T52, T02, T17 |
| `no-hooks` | No hook and no status line ever (as with `disableAllHooks`, which also disables the status line, D); harness advances `startupNotice` and `degraded` while the terminal is quiet (→ `waitingForMe`); spinner then quiet, twice. Final: `restartable: true` | T05, T06, T31, T30 |
| `degraded-statusline` | No hook, but status line payloads (with `transcript_path`); harness advances `startupNotice` and `degraded` (→ `waitingForMe`); spinner (→ `running`); transcript interrupt pair during the spinner; exit 0. Final: `resumable: true` (status line evidence) | T06, T31, T34 |
| `late-session-start` | As `no-hooks` until degraded mode (→ `waitingForMe`), then SessionStart arrives: hooks mode, `running` (draft prompt present), notices empty | T06, T33 |
| `lost-session-start` | No SessionStart; UserPromptSubmit arrives first | T04 |
| `bad-resume` | First launch as `happy-path`; then resume: SessionEnd `other`, exit 1, no SessionStart (replays `fixtures/spike/hooks/failed-bad-resume/`). Final: `failed`, `resumable: true`, `restartable: true` | T52, T08, T28c |
| `killed` | SessionStart, `killSelf SIGKILL` | T28a |
| `app-stop` | SessionStart, prompt, `hang`; harness calls `session_stop`; default SIGTERM handler: SessionEnd `other` (in running), exit 143. Final: `ended` (a user's stop, T28), never `stopped` | T27, T26, T28 |
| `app-quit` | Two cards with `hang`; harness quits with confirmation (`quit`), then `relaunch`; both `stopped` (T28e) and resumable, no notification. Variant `app-quit-crash`: `crash` instead of quit, then `relaunch`; both `stopped` (T29) with `sessionEndReason: 'appExited'`, resumable, no notification | T27, T28e, T29 |
| `resume` | First run of `happy-path`, then resume: SessionStart `resume` without `model`, status line with model, prompt, Stop. Checks `--resume`, `--add-dir` re-passed, `--model` only when the card has one, `--permission-mode` per adapter.md §6 | T52, T03, T45 |
| `clear` (docs only) | SessionEnd `clear`, SessionStart `clear` with a new `session_id` | T32 |
| `cost` | Status line costs 0.01, 0.02; costState twice with 0.025; assistant records sharing a `message.id`. Checks card cost 0.025 final, tokens deduplicated | metadata, not a row |
| `untested-version` | Run with a copied fake whose sidecar `version` is `2.1.400` (§2) | notice `cliVersionUntested` |
| `shared-dir` | Two cards in one in-place directory, both `hang` | notice `sharedWorkingDirectory` |
| `stale-hook` | First launch as `happy-path` (ends cleanly); on resume, a `hook` step with `token: "previousLaunch"`, `expectStatus: 401`; the state does not change | 401, no transition |
| `generic-shell` | Generic adapter: output bursts and pauses, exit 3 | T01b, T07, T30, T31, T28c |
| `generic-relaunch` | Generic: exit 0, then `session_start` again (`restart`) | T01b, T52b |
| `remote-control-launch` | Card created with `remoteControl: true`: SessionStart, status line, prompt, Stop: `active` true; `/exit`. The harness asserts the argv holds `--remote-control=<title> · <first 8 of card ID>`. Chain `remote-control-resume`: resumed, the argv holds the flag again | Remote Control, not a row |
| `remote-control-unavailable` | `remoteControl: 'unavailable'`, card switch on: SessionStart, status line: no notice; `advanceMs: 30000`; status line: notice `remoteControlInactive`; `remoteControlOff`: notice gone | Remote Control |
| `remote-control-mid-session` | Switch off: SessionStart, prompt, PreToolUse; `remoteControlOn` while running: `pending: 'connect'`, nothing typed; PostToolUse, Stop (`waitingForMe`); `CORE:` `waitInput` `/remote-control `, then `\r`; `remoteControl connected: true`; status line: `active` true, `pending` null; `remoteControlOff`: `CORE:` `waitInput` `/remote-control\r`; `remoteControl connected: false`; status line: `active` false; `/exit` | Remote Control |

**Unit-test only** (no reliable end-to-end trigger, or a timing race): T04b, T06b, T28d, T29b, T32b, T33b, T35b (the 50 ms guard cannot be hit reliably through real processes), T39b, T39c, T44b, T44c, T47b, T47c, T48c, T49 with `toolBatchFinished`, T51e, T51f (T39b, T39c, T47c and T51f: a `Stop` with background agents in needs permission, waiting for me or stuck, which needs a CLI race), T53, T54 (stale generation), T55.

## 6. Recording and isolation rules

The fake never contacts a network service other than the loopback hook endpoint. It never reads or writes `~/.claude` or `~/.claude.json`. The harness gives every test its own temporary directory and passes, through `AppCoreConfig.parent_env`, `HOME=<tmp>/home` and `TMPDIR=<tmp>/tmp`, which the allowlist forwards to the fake and to git. `parent_env` reaches only children; the test process itself runs `AppCore`, so the harness also sets `AppCoreConfig.home_dir = <tmp>/home` and `managed_settings_dir = None` (`commands.md` §5). The core therefore never reads the owner's `~/.claude/settings.json` or the machine's managed settings, and never chains or runs the owner's status line command (`adapter.md` §5.7). The harness asserts afterwards that nothing outside `<tmp>` was written by the fake.

## 7. End-to-end harness (`core/crates/e2e`)

- **Crate:** `switchyard-e2e` in `core/crates/e2e`, `publish = false`, owner test-engineer. It holds the harness library (`src/`) and the end-to-end tests (`tests/`). It depends on `switchyard-app` with the `test-clock` feature and on `switchyard-model`. It does not depend on `tauri` and starts no webview.
- **Binaries:** it runs the built `switchyard-fake-cli` and `switchyard-relay` executables, found in `SWITCHYARD_E2E_BIN_DIR` if set, else in the Cargo target directory of the current profile. CI builds both (`cargo build -p switchyard-fake-cli -p switchyard-relay`) before `cargo test -p switchyard-e2e`.
- **Per test:** a fresh temporary directory holding `data/` (`AppCoreConfig.data_dir`; never the per-user app data dir), `home/`, `tmp/`, the repositories the scenario needs (created with `git init`), and, when needed, a copy of the fake with its sidecar.
- **`AppCoreConfig`:** `agent_policy: TestOnly { fake_cli }`; `clock: ClockSource::Test(clock)`; `relay_program` = the built relay; `parent_env` as in §6; `home_dir = <tmp>/home`; `managed_settings_dir = None`; `path_override` = a PATH holding only the directory of `git` and the system directories (`/usr/bin:/bin` on Unix); `events` = a collecting `EventSink` with `wait_for(predicate, timeout)`; `notifier` = a recorder; `dialogs` = scripted.
- **No real `claude`:** before the first test, the harness resolves `claude` on `path_override` and fails the run if it is found. Together with `TestOnly`, no step of a test can start the real CLI, even on a machine where it is installed.
- **Relaunch:** drop the `AppCore` and call `AppCore::open` again on the same `data_dir`, passing a clone of the same `TestClock` (`commands.md` §5), so its offset continues.

### 7.1 How the harness reads a scenario

- **`afterStep`** (the expectation waits for the step named): for a `hook` step whose event the settings file registers, or a `statusLine` step, it is satisfied once `AppCore::delivery_counts_for_test(card).processed` (`commands.md` §5) reaches k, where k is the step's position among the relayed steps of the current launch (those two kinds; `hook` steps for unregistered events and `previousLaunch` steps are not relayed and not counted). For a `hook` step with `token: "previousLaunch"`, once `rejected` has grown by one. For a `waitInput` step, once the harness has typed its bytes. Any other step kind (`output`, `spinner`, `transcript`, `cost`, `costState`) gives no synchronisation: the harness proceeds as soon as the previous expectation is done, and the check relies on `withinMs`. Scenarios that need an exact order use a gate (next item).
- **Gate.** A scenario that must pause until the harness has acted uses a `waitInput` step with `match: "\r"` and a `note` starting `GATE:` that says what the harness does first. Every `waitInput` step needs exactly one `typeAnswer` expectation; the k-th `typeAnswer` answers the k-th `waitInput`, in step order.
- **Timers and the terminal.** `advanceTimer` calls `TestClock::advance`, which polls every session at the new time before firing (`commands.md` §5). A scenario waiting at a gate writes nothing, so after an advance of 2 s or more the activity detector is quiet when the timer's row runs (T06 in `no-hooks`, `degraded-statusline`, `late-session-start`; never T06b).
- **Chains**, listed exactly (the file named by the table row is the later launch; the harness runs the earlier scenario first, to completion with its own expectations):

  | Later scenario | Earlier scenario | How the later launch starts |
  | --- | --- | --- |
  | `bad-resume` | `happy-path` | `session_resume` with `prompt: "@scenario bad-resume"` |
  | `stale-hook` | `happy-path` | `session_resume` with `prompt: "@scenario stale-hook"` |
  | `resume` | `happy-path` | `session_resume` with no prompt; the fake follows `happy-path`'s `resume` field |
  | `restart-after-decline` | `trust-declined` | `card_update` `draftPrompt: "@scenario restart-after-decline"`, then `session_start` |
  | `remote-control-resume` | `remote-control-launch` | `session_resume` with `prompt: "@scenario remote-control-resume"` |

  No other scenario is a chain. A row that describes its steps "as X" (for example `late-session-start`, "as `no-hooks` until degraded mode") only repeats X's steps in its own file.
- **Launches.** After an expectation with `appAction` `resume`, `restart` or `relaunch`, the later expectations apply to the next launch (for `relaunch`, the same card after `AppCore::open`). `afterStep` positions count from the start of the launch they apply to.
- **Variants.** Variant files are named `<name>-<variant>.json`, owned by the longest table name that prefixes them; the Rows cell of a table line is the union of the `rows` of its files.
