# Contract: fake CLI and its scenario format

Status: draft for Gate 1. Owner of the code: test-engineer (`core/crates/fake-cli`, `fixtures/scenarios/`). Every automated test that needs an agent uses the fake. The real `claude` never runs in tests.

## 1. What the fake is

A Rust binary, `switchyard-fake-cli`, built in the workspace so it runs on macOS, Linux and Windows (a script would not satisfy Windows exec-form hooks, which need a real `.exe`; adapter.md §4). The core launches it through the **unchanged** Claude Code adapter path: same argv, same per-launch settings file, same relay, same transcript tailing. Only the program path differs.

It behaves like the CLI as observed in the spike:

| Real CLI behaviour (evidence) | Fake |
| --- | --- |
| Parses `--settings`, `--session-id`/`--resume`, `--model`, `--permission-mode`, `--add-dir…`, `-n`, `--`, positional prompt (adapter.md §5.3) | Parses the same; rejects unknown flags with exit 2 so argv drift is caught |
| `--version` prints `2.1.326 (Claude Code)` | Prints the configured version (§3) |
| Runs every `type: "command"` hook in the settings file, exec form, payload on stdin, honours `timeout` (spike §2) | Same: spawns the real relay (`<app> relay hook …`), the body on stdin |
| Runs `statusLine.command` through the shell with the payload on stdin and renders its stdout (spike §4) | Same, and writes the output to the terminal |
| Writes the transcript at `transcript_path` | Writes JSON lines to `<TMPDIR>/switchyard-fake-cli/<cli-session-id>.jsonl`, and reports that path in every payload. Never writes under `~/.claude`. |
| Puts the terminal in raw mode and reads keystrokes | Same; `waitInput` steps match raw bytes |
| SIGTERM: `SessionEnd` `other`, then exit 143; SIGHUP: exit 129 (O) | Default signal handlers do exactly that; scenarios may override |

## 2. Selecting the fake

- The core uses `settings.claudePath` (commands.md §3) when set. End-to-end tests set it to the fake's absolute path through `settings_update` before creating cards. No special build of the app and no extra environment variable is needed, and the env allowlist stays as it is.
- The scenario is chosen by the launch, in this order:
  1. a positional prompt of the form `@scenario <name>` (the card's draft prompt in tests);
  2. on `--resume <id>`: the `resume` field of the scenario that first launched that session, remembered in `<TMPDIR>/switchyard-fake-cli/<id>.state.json`; a resume prompt `@scenario <name>` overrides it;
  3. for the Generic adapter: the argv `switchyard-fake-cli --generic --scenario <name>` (the card's `genericCommand`).
- Scenario lookup: `<scenario dir>/<name>.json`. The scenario dir comes from the sidecar file `<fake executable path>.config.json` (`{"scenarioDir": "...", "version": "2.1.326"}`), written by the test harness; default `fixtures/scenarios/` resolved at compile time from the crate's manifest directory.
- Unknown scenario: print `fake-cli: unknown scenario <name>` and exit 1.

## 3. Scenario file format: JSON

**JSON, not YAML.** Reasons: every payload it carries (hook bodies, status line payloads, transcript records) is JSON already and can be pasted from `fixtures/spike/` unchanged; `serde_json` is already a dependency, with no YAML parser to add, audit and licence-check; JSON has no implicit typing traps (`no`, `1.10`, `on`). The one drawback, no comments, is handled by a `note` field on every step.

```ts
interface Scenario {
  name: string;                       // equals the file name without .json
  description: string;
  rows: string[];                     // state-machine.md rows this scenario covers, e.g. ["T01","T02","T17"]
  version?: string;                   // overrides --version output, e.g. "2.1.400" for the untested-version case
  model?: { id: string; displayName: string }; // default { id: "fake-model", displayName: "Fake" }; never a real ID
  permissionMode?: string;            // value put in hook payloads, default "auto"
  resume?: string;                    // scenario name used when this session is resumed
  signals?: { SIGTERM?: Step[]; SIGHUP?: Step[]; SIGINT?: Step[] }; // replaces the default handler; must end with exit
  steps: Step[];
  expect: Expectation[];              // read by the test harness, not by the fake
}

type Step = { id?: string; afterMs?: number; note?: string } & (   // afterMs: delay after the previous step ends, default 0
  | { do: 'hook'; event: string; fields?: object; fixture?: string }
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
  appAction?: 'stop' | 'quit' | 'resume' | 'typeAnswer'; // what the harness does at this point
  state?: SessionState;
  stuckReason?: StuckReason['kind'];
  notices?: CardNotice['kind'][];
  notification?: NotificationKind | null;
  withinMs?: number;                   // default 1000 (badge within one second)
  advanceTimer?: 'startupNotice' | 'degraded' | 'silence' | 'toolTimeout'; // harness fires the timer instead of waiting
}
```

Step semantics:

- Steps run strictly in order. `afterMs` is measured from the end of the previous step, so the timeline is deterministic. A `hook` step ends when the relay process exits, which is how the real CLI behaves for synchronous hooks.
- `hook` builds the body as: common fields (`session_id`, `transcript_path`, `cwd`, `hook_event_name`, `permission_mode` except on `SessionStart`), then the `fixture` body if given (with `session_id`, `transcript_path`, `cwd` rewritten), then `fields` merged on top. Fixture paths are relative to the repository's `fixtures/`.
- `transcript` appends one line; with `fixture` and `index` it takes element `index` of a fixture array (e.g. `spike/2.1.326/transcript/interrupt-and-deny-records.json`), rewriting `sessionId`/`session_id`.
- `statusLine` fills `session_id`, `model`, `cost.total_cost_usd` (running total), `version`, `workspace.added_dirs` (from `--add-dir`), and runs the configured status line command.
- Timers in tests: the harness uses a test clock in the core (`advanceTimer`) for the silence (5 min) and tool (15 min) timers, so no test sleeps for minutes. The core exposes the test clock only in builds with the `test-clock` Cargo feature, never in release builds.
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
    { "state": "ended" }
  ]
}
```

`typeAnswer` means the harness writes the bytes the next `waitInput` expects through `session_write`, as a user would.

## 5. Required scenarios

Every row of `state-machine.md` §5 is covered by at least one scenario (state-machine unit tests cover each row too; these prove the end-to-end path). Files go in `fixtures/scenarios/`.

| Scenario | What it scripts | Rows |
| --- | --- | --- |
| `happy-path` | SessionStart startup, prompt, Bash fails once (PostToolUseFailure), batch, Stop, idle_prompt, second prompt, Read succeeds, Stop, `/exit`, SessionEnd, costState, exit 0. Replays `fixtures/spike/2.1.326/hooks/main/*` | T01, T02, T10, T11, T12, T13 (below threshold), T14, T17, T45, T47, T23, T22, T26, T28b |
| `no-prompt` | Launch with an empty draft: SessionStart, no prompt, `/exit` | T03 |
| `permission-approve` | §4 | T15, T35, T37 |
| `permission-guard` | status line 10 ms after PermissionRequest, then a real one after approval | T35b, T35 |
| `permission-deny` | PermissionRequest, wait Esc, transcript denial pair (`toolDenialBeforeRun: true`), status line 160 ms later, no hook | T36, T47 |
| `permission-next-events` | One file per variant: after PermissionRequest comes PreToolUse / Stop / a second PermissionRequest / PermissionDenied / UserPromptSubmit / StopFailure; plus a variant where PermissionRequest arrives while waiting for me | T38, T39, T40, T41, T42, T43, T44, T46 |
| `interrupt-tool` | Approved tool, spinner, Esc, transcript interrupt pair with `interruptedMessageId`, silence | T21, T11 |
| `subagent-noise` | Stop, then hooks with `agent_id` (PreToolUse, PostToolUse) and an `otherHook` | T23, T47 |
| `repeated-failures` | One PostToolUseFailure with `is_interrupt: true` (not counted), then three ordinary ones in one turn, then a fourth PreToolUse, then PostToolUse success | T13b, T13 (threshold), T49, T49b |
| `rejected-calls` | PostToolBatch with two `<tool_use_error>` calls without PreToolUse, then one failure | T14 (threshold via rejected calls) |
| `silence` | Prompt, then nothing; harness advances `silence`; then a hook arrives | T24, T48 |
| `tool-timeout` | PreToolUse, spinner, harness advances `silence` (must stay running) then `toolTimeout`; then PostToolUse | T11, T54 (silence timer stale), T25, T48 |
| `stuck-subagent` | Stuck on silence, then a subagent hook | T48b |
| `stuck-exits` | Stuck, then Stop / PermissionRequest / transcript interrupt / timer, one variant each | T51, T51b, T51c, T51d |
| `rate-limit` (docs only) | StopFailure `rate_limit`, then Notification `quota_auto_resume_fired`; variant with UserPromptSubmit | T18, T50 |
| `turn-error` (docs only) | StopFailure `server_error` | T19 |
| `auto-denied` (docs only) | PermissionDenied while running, with `reason` | T16 |
| `idle-backstop` | UserPromptSubmit, no Stop, Notification `idle_prompt` | T20 |
| `trust-dialog` | Output the trust dialog text, no hook; harness advances `startupNotice`; `waitInput "\r"`; then SessionStart and a prompt | T05, T02, T33 |
| `trust-declined` | Trust dialog, `waitInput "\u001b"`, exit 0 with no hook | T05, T09, T28b |
| `no-hooks` | No hook ever (as with `disableAllHooks`); harness advances `startupNotice` and `degraded`; spinner then quiet, twice | T05, T06, T07, T30, T31, T34 |
| `late-session-start` | As `no-hooks` but SessionStart arrives after the degraded timer | T06, T33 |
| `lost-session-start` | No SessionStart; UserPromptSubmit arrives first | T04 |
| `bad-resume` | Resume launch: SessionEnd `other`, exit 1, no SessionStart (replays `fixtures/spike/hooks/failed-bad-resume/`) | T52, T08, T28c |
| `killed` | SessionStart, `killSelf SIGKILL` | T28a |
| `app-stop` | SessionStart, prompt, `hang`; harness calls `session_stop`; default SIGTERM handler: SessionEnd `other`, exit 143 | T27, T28 |
| `app-quit` | Two cards with `hang`; harness quits with confirmation; relaunch app; both `ended` and resumable | T27, T28, T29 (relaunch after a simulated crash variant) |
| `resume` | First run of `happy-path`, then resume: SessionStart `resume` without `model`, status line with model, prompt, Stop. Checks `--resume`, `--add-dir` re-passed, `--model` and `--permission-mode` per adapter.md §6 | T52, T02 |
| `clear` (docs only) | SessionEnd `clear`, SessionStart `clear` with a new `session_id` | T32 |
| `cost` | Status line costs 0.01, 0.02; costState twice with 0.025; assistant records sharing a `message.id`. Checks card cost 0.025 final, tokens deduplicated | metadata, not a row |
| `untested-version` | `version: "2.1.400"` | notice `cliVersionUntested` |
| `shared-dir` | Two cards in one in-place directory, both `hang` | notice `sharedWorkingDirectory` |
| `stale-hook` | A hook posted with the previous launch's token after a resume | 401, no transition |
| `generic-shell` | Generic adapter: output bursts and pauses, exit 3 | T01b, T07, T30, T31, T28c |
| `generic-relaunch` | Generic: exit 0, then `session_start` again | T52 |

Rows with no external trigger (T53 and T54 in other combinations) are covered by state-machine unit tests only.

## 6. Recording rule

The fake never contacts a network service other than the loopback relay. It never reads or writes `~/.claude` or `~/.claude.json`. The test harness asserts this by running every end-to-end test with `HOME` pointing to a temporary directory, which the core's allowlist passes to the fake.
