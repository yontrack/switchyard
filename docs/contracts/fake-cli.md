# Contract: fake CLI, its scenario format and the end-to-end harness

Status: draft for Gate 1, revision 2. Owner of the code: test-engineer (`core/crates/fake-cli`, `core/crates/e2e`, `fixtures/scenarios/`). Every automated test that needs an agent uses the fake. The real `claude` never runs in tests.

## 1. What the fake is

A Rust binary, `switchyard-fake-cli`, built in the workspace so it runs on macOS, Linux and Windows (a script would not satisfy Windows exec-form hooks, which need a real `.exe`; adapter.md §4). The core launches it through the **unchanged** Claude Code adapter path: same argv, same per-launch settings file, same relay (`switchyard-relay`), same transcript tailing. Only the program path differs.

It behaves like the CLI as observed in the spike:

| Real CLI behaviour (evidence) | Fake |
| --- | --- |
| Parses `--settings`, `--session-id`/`--resume`, `--model`, `--permission-mode`, `--add-dir…`, `-n`, `--`, positional prompt (adapter.md §5.3) | Parses the same; rejects unknown flags with exit 2 so argv drift is caught |
| `--version` prints `2.1.326 (Claude Code)` | Prints the sidecar `version` (§2), default `2.1.326` |
| Runs every `type: "command"` hook in the settings file, exec form, payload on stdin, honours `timeout` (spike §2) | Same: spawns the configured `command` with its `args` (the real `switchyard-relay` in end-to-end tests), the body on stdin |
| Runs `statusLine.command` through the shell with the payload on stdin and renders its stdout (spike §4) | Same, and writes the output to the terminal |
| Writes the transcript at `transcript_path` | Writes JSON lines to `<TMPDIR>/switchyard-fake-cli/<cli-session-id>.jsonl`, and reports that path in every hook and status line payload. Never writes under `~/.claude`. |
| Puts the terminal in raw mode and reads keystrokes | Same; `waitInput` steps match raw bytes |
| SIGTERM: `SessionEnd` `other`, then exit 143; SIGHUP: exit 129 (O) | Default signal handlers do exactly that; scenarios may override |

At start-up the fake reads the token file named by `--token-file` in the settings file's hook `args` and appends it to `tokens` in its per-session state file `<TMPDIR>/switchyard-fake-cli/<cli-session-id>.state.json` (§3, `token: "previousLaunch"`). The state file lives in the test's temporary `TMPDIR` only.

## 2. Selecting the fake and the scenario

- The end-to-end harness constructs `AppCore` with `AgentPolicy::TestOnly { fake_cli }` (`commands.md` §5) and sets `settings.claudePath` to the same path through `settings_update` before creating cards. The core refuses any other agent program and never looks `claude` up on a PATH.
- The scenario is chosen by the launch, in this order:
  1. a positional prompt of the form `@scenario <name>` (the card's draft prompt in tests);
  2. on `--resume <id>`: the `resume` field of the scenario that first launched that session, remembered in the state file; a resume prompt `@scenario <name>` overrides it;
  3. for the Generic adapter: the argv `switchyard-fake-cli --generic --scenario <name>` (the card's `genericCommand`).
- **Sidecar config:** `<fake executable path>.config.json`, `{"scenarioDir": "...", "version": "2.1.326"}`, written by the harness. `version` is the only source of the `--version` output, because the core's version probe runs `--version` with no prompt and no scenario. A test that needs another version (`untested-version`) **copies** the fake binary to its own temporary path (a copy, not a symlink: `current_exe()` resolves symlinks on Linux), writes a sidecar next to the copy, and points `fake_cli` and `claudePath` at the copy. Default `scenarioDir`: `fixtures/scenarios/` resolved at compile time from the crate's manifest directory.
- Unknown scenario: print `fake-cli: unknown scenario <name>` and exit 1.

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
);

interface Expectation {
  afterStep?: string;                  // step id; default: after the scenario ends
  advanceTimer?: 'startupNotice' | 'degraded' | 'silence' | 'toolTimeout'; // TestClock::advance by that setting (commands.md §5)
  state?: SessionState;
  stuckReason?: StuckReason['kind'];
  notices?: CardNotice['kind'][];
  notification?: NotificationKind | null;
  resumable?: boolean;                 // CardSummary.resumable
  restartable?: boolean;               // CardSummary.restartable
  withinMs?: number;                   // default 1000 (badge within one second)
  appAction?: 'stop' | 'quit' | 'resume' | 'restart' | 'typeAnswer' | 'crash' | 'relaunch'; // what the harness does at this point
}
```

Order within one expectation: wait for `afterStep`; then `advanceTimer`; then check `state`, `stuckReason`, `notices`, `notification`, `resumable` and `restartable` within `withinMs`; then perform `appAction`. `restart` calls `session_start` on an ended or failed card; `crash` calls `AppCore::crash_for_test`; `relaunch` opens a new `AppCore` on the same data directory (`commands.md` §5).

Step semantics:

- Steps run strictly in order. `afterMs` is measured from the end of the previous step, so the timeline is deterministic. A `hook` step ends when the relay process exits, which is how the real CLI behaves for synchronous hooks.
- `hook` builds the body as: common fields (`session_id`, `transcript_path`, `cwd`, `hook_event_name`, `permission_mode` except on `SessionStart`), then the `fixture` body if given (with `session_id`, `transcript_path`, `cwd` rewritten), then `fields` merged on top. Fixture paths are relative to the repository's `fixtures/`.
- `hook` with `token: "previousLaunch"`: the fake does not run the relay. It POSTs the body itself to the hook URL from the settings file, with header `X-Switchyard-Token` set to the token of the previous launch of this CLI session (the second-to-last entry of `tokens` in the state file), and compares the HTTP status with `expectStatus` (default 401). On a mismatch, or if no previous token exists, it prints `fake-cli: expected HTTP <n>, got <m>` and exits 3, which fails the scenario's final expectation.
- `transcript` appends one line; with `fixture` and `index` it takes element `index` of a fixture array (e.g. `spike/2.1.326/transcript/interrupt-and-deny-records.json`), rewriting `sessionId`/`session_id`.
- `statusLine` fills `session_id`, `transcript_path`, `model`, `cost.total_cost_usd` (running total), `version`, `workspace.added_dirs` (from `--add-dir`), and runs the configured status line command.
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

| Scenario | What it scripts | Rows |
| --- | --- | --- |
| `happy-path` | SessionStart startup, prompt, Bash fails once (PostToolUseFailure), batch, Stop, idle_prompt, second prompt, Read succeeds, Stop, `/exit`, SessionEnd (in waitingForMe), costState, exit 0. Replays `fixtures/spike/2.1.326/hooks/main/*` | T01, T02, T10, T11, T12, T13, T14, T17, T45, T47, T22, T26, T28b |
| `no-prompt` | Launch with an empty draft: SessionStart, no prompt, `/exit` | T03 |
| `permission-approve` | §4 | T15, T35, T37 |
| `permission-deny` | PermissionRequest, wait Esc, transcript denial pair (`toolDenialBeforeRun: true`), status line 160 ms later, no hook | T36, T47 |
| `permission-next-events` | One file per variant: after PermissionRequest comes PreToolUse / Stop / a second PermissionRequest / PermissionDenied (with `tool_use_id`) / UserPromptSubmit / StopFailure / a `Notification` `permission_prompt`; plus a variant where PermissionRequest arrives while waiting for me | T38, T39, T40, T41, T42, T43, T44, T46 |
| `interrupt-tool` | Approved tool, spinner, Esc, transcript interrupt pair with `interruptedMessageId`, silence | T21, T11 |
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
| `restart-after-decline` | As `trust-declined`; then `appAction: restart`; the new launch has a new `--session-id`, SessionStart, prompt, Stop | T52, T02, T17 |
| `no-hooks` | No hook and no status line ever (as with `disableAllHooks`, which also disables the status line, D); harness advances `startupNotice` and `degraded` while the terminal is quiet (→ `waitingForMe`); spinner then quiet, twice. Final: `restartable: true` | T05, T06, T31, T30 |
| `degraded-statusline` | No hook, but status line payloads (with `transcript_path`); harness advances `startupNotice` and `degraded` (→ `waitingForMe`); spinner (→ `running`); transcript interrupt pair during the spinner; exit 0. Final: `resumable: true` (status line evidence) | T06, T31, T34 |
| `late-session-start` | As `no-hooks` until degraded mode (→ `waitingForMe`), then SessionStart arrives: hooks mode, `running` (draft prompt present), notices empty | T06, T33 |
| `lost-session-start` | No SessionStart; UserPromptSubmit arrives first | T04 |
| `bad-resume` | First launch as `happy-path`; then resume: SessionEnd `other`, exit 1, no SessionStart (replays `fixtures/spike/hooks/failed-bad-resume/`). Final: `failed`, `resumable: true`, `restartable: true` | T52, T08, T28c |
| `killed` | SessionStart, `killSelf SIGKILL` | T28a |
| `app-stop` | SessionStart, prompt, `hang`; harness calls `session_stop`; default SIGTERM handler: SessionEnd `other` (in running), exit 143 | T27, T26, T28 |
| `app-quit` | Two cards with `hang`; harness quits with confirmation (`quit`), then `relaunch`; both `ended` and resumable. Variant `app-quit-crash`: `crash` instead of quit, then `relaunch`; both `ended` with `sessionEndReason: 'appExited'` | T27, T28, T29 |
| `resume` | First run of `happy-path`, then resume: SessionStart `resume` without `model`, status line with model, prompt, Stop. Checks `--resume`, `--add-dir` re-passed, `--model` only when the card has one, `--permission-mode` per adapter.md §6 | T52, T02 |
| `clear` (docs only) | SessionEnd `clear`, SessionStart `clear` with a new `session_id` | T32 |
| `cost` | Status line costs 0.01, 0.02; costState twice with 0.025; assistant records sharing a `message.id`. Checks card cost 0.025 final, tokens deduplicated | metadata, not a row |
| `untested-version` | Run with a copied fake whose sidecar `version` is `2.1.400` (§2) | notice `cliVersionUntested` |
| `shared-dir` | Two cards in one in-place directory, both `hang` | notice `sharedWorkingDirectory` |
| `stale-hook` | First launch ends cleanly; on resume, a `hook` step with `token: "previousLaunch"`, `expectStatus: 401`; the state does not change | 401, no transition |
| `generic-shell` | Generic adapter: output bursts and pauses, exit 3 | T01b, T07, T30, T31, T28c |
| `generic-relaunch` | Generic: exit 0, then `session_start` again (`restart`) | T01b, T52b |

**Unit-test only** (no reliable end-to-end trigger, or a timing race): T04b, T06b, T28d, T29b, T32b, T33b, T35b (the 50 ms guard cannot be hit reliably through real processes), T44b, T44c, T47b, T48c, T49 with `toolBatchFinished`, T51e, T53, T54 (stale generation), T55.

## 6. Recording and isolation rules

The fake never contacts a network service other than the loopback hook endpoint. It never reads or writes `~/.claude` or `~/.claude.json`. The harness gives every test its own temporary directory and passes, through `AppCoreConfig.parent_env`, `HOME=<tmp>/home` and `TMPDIR=<tmp>/tmp`, which the allowlist forwards to the fake; it asserts afterwards that nothing outside `<tmp>` was written by the fake.

## 7. End-to-end harness (`core/crates/e2e`)

- **Crate:** `switchyard-e2e` in `core/crates/e2e`, `publish = false`, owner test-engineer. It holds the harness library (`src/`) and the end-to-end tests (`tests/`). It depends on `switchyard-app` with the `test-clock` feature and on `switchyard-model`. It does not depend on `tauri` and starts no webview.
- **Binaries:** it runs the built `switchyard-fake-cli` and `switchyard-relay` executables, found in `SWITCHYARD_E2E_BIN_DIR` if set, else in the Cargo target directory of the current profile. CI builds both (`cargo build -p switchyard-fake-cli -p switchyard-relay`) before `cargo test -p switchyard-e2e`.
- **Per test:** a fresh temporary directory holding `data/` (`AppCoreConfig.data_dir`; never the per-user app data dir), `home/`, `tmp/`, the repositories the scenario needs (created with `git init`), and, when needed, a copy of the fake with its sidecar.
- **`AppCoreConfig`:** `agent_policy: TestOnly { fake_cli }`; `clock: ClockSource::Test(clock)`; `relay_program` = the built relay; `parent_env` as in §6; `path_override` = a PATH holding only the directory of `git` and the system directories (`/usr/bin:/bin` on Unix); `events` = a collecting `EventSink` with `wait_for(predicate, timeout)`; `notifier` = a recorder; `dialogs` = scripted.
- **No real `claude`:** before the first test, the harness resolves `claude` on `path_override` and fails the run if it is found. Together with `TestOnly`, no step of a test can start the real CLI, even on a machine where it is installed.
- **Relaunch:** drop the `AppCore` and call `AppCore::open` again on the same `data_dir`, with a new `TestClock` whose offset continues from the old one.
