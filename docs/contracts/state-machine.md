# Contract: session state machine

Status: draft for Gate 1. Owner of the code: adapter-engineer (`core/crates/state`). Tested CLI points: 2.1.273 and 2.1.326 (see `README.md`).

One pure, deterministic machine per card session is the only writer of card state. The core feeds it inputs, persists its output and applies its effects. It never reads a clock, a file or a socket.

## 1. Determinism rules

- The machine is a plain Rust value. `step(input) -> StepOutput` is a total function: every (state, event) pair has a defined result. A pair not listed in section 5 is a no-op with `changed: false`, and the core logs it in the session event log as `ignored`.
- Time enters only as data: every input carries `at` (epoch milliseconds, chosen by the caller). The machine compares `at` values but never reads a clock. Timer expiry enters only as a `timerFired` event.
- Timers are requested through effects. Each `startTimer` carries a generation number. A `timerFired` whose generation is not the current one for that timer is stale and ignored (row T54). Cancelling a timer bumps its generation.
- Same input sequence and same config give the same outputs, byte for byte. Unit tests replay fixtures (`fixtures/spike/**/sequences/*.jsonl` through the adapter, and scenario files from `fake-cli.md`).

## 2. States

Exactly the states of `BUILD_PROMPT.md` section 2. Wire names (camelCase) are used in every contract.

| State | Wire name | Live process | Meaning |
| --- | --- | --- | --- |
| Draft | `draft` | no | No session yet. App-side only. |
| Starting | `starting` | yes | Spawned, no `SessionStart` yet. |
| Running | `running` | yes | The agent is working. Sub-state: tool in flight. |
| Needs permission | `needsPermission` | yes | A permission dialog is on screen. |
| Waiting for me | `waitingForMe` | yes | Turn finished, input expected. |
| Stuck | `stuck` | yes | Running but silent, failing or rate limited. Carries a `StuckReason`. |
| Failed | `failed` | no | Process exited with an error Switchyard did not cause. |
| Ended | `ended` | no | Session closed normally, or Switchyard stopped it. |

"Live" states: `starting`, `running`, `needsPermission`, `waitingForMe`, `stuck`. "Needs me" states: `needsPermission`, `waitingForMe`, `stuck`, `failed`.

## 3. Machine context

```rust
pub struct SessionMachine {
    state: SessionState,
    mode: SignalMode,                 // Hooks | Activity
    hooks_expected: bool,             // adapter capability `hooks`
    initial_prompt: bool,             // launch carried a prompt
    session_started: bool,            // a sessionStarted was seen in this launch
    in_flight: BTreeSet<String>,      // main-agent tool_use_ids (or "permission-approved")
    in_flight_since: Option<EpochMs>,
    in_flight_tool: Option<String>,   // name of the most recent toolStarted
    permission_at: Option<EpochMs>,   // `at` of the permissionRequested that entered needsPermission
    failures: u32,                    // consecutive tool failures in this turn
    stuck: Option<StuckReason>,
    stop_requested: Option<StopRequester>,
    session_end_reason: Option<String>,
    last_hook_at: Option<EpochMs>,
    running_since: Option<EpochMs>,   // for the activity-mode notification rule
    timers: [u64; 4],                 // current generation per TimerKind
    notices: Vec<CardNotice>,         // machine-owned kinds only, see §7
    exit: Option<ExitSummary>,
    config: MachineConfig,
}

pub struct MachineConfig {
    pub silence_ms: u64,              // settings.stuckSilenceMinutes, default 300_000
    pub tool_timeout_ms: u64,         // settings.toolTimeoutMinutes, default 900_000
    pub failure_threshold: u32,       // settings.toolFailureThreshold, default 3
    pub startup_notice_ms: u64,       // settings.startupNoticeSeconds, default 10_000
    pub degraded_after_ms: u64,       // settings.degradedAfterSeconds, default 60_000
}
```

Constants (not settings): `STATUS_LINE_GUARD_MS = 50`, `ACTIVITY_NOTIFY_MIN_RUN_MS = 30_000`.

API:

```rust
impl SessionMachine {
    pub fn new(initial: SessionState, config: MachineConfig) -> Self; // initial ∈ {Draft, Ended, Failed}
    pub fn set_config(&mut self, config: MachineConfig);              // affects timers started afterwards
    pub fn step(&mut self, input: MachineInput) -> StepOutput;
    pub fn status(&self) -> SessionStatus;                            // wire type, see commands.md
}
pub struct MachineInput { pub at: EpochMs, pub event: MachineEvent }
pub struct StepOutput {
    pub changed: bool,                // status() differs from before the step
    pub previous: SessionState,
    pub status: SessionStatus,
    pub notices_changed: bool,
    pub effects: Vec<Effect>,
    pub disposition: Disposition,     // Applied | Ignored | Stale
}
pub enum Effect {
    StartTimer { timer: TimerKind, generation: u64, after_ms: u64 },
    CancelTimer { timer: TimerKind },
    Notify { kind: NotificationKind },
}
pub enum TimerKind { StartupNotice, Degraded, Silence, ToolTimeout }
pub enum StopRequester { User, AppQuit }
pub enum SignalMode { Hooks, Activity }
```

`SessionState`, `StuckReason`, `SessionStatus`, `ExitSummary`, `NotificationKind`, `StopRequester`, `SignalMode` and `CardNotice` are defined in `commands.md` section 3 (the wire types). Their Rust shapes live in this crate (`switchyard-state`) and are re-exported by `switchyard-model`.

## 4. Input alphabet

`MachineEvent` is `#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]`, so it can be recorded in fixtures and the event log. "Source" says who produces it. Every hook-derived event carries `subagent: bool` (true when the hook payload has a non-empty `agent_id`).

| # | Event | Fields | Source |
| --- | --- | --- | --- |
| E1 | `launched` | `resume: bool`, `initialPrompt: bool`, `hooksExpected: bool` | core, after a successful spawn |
| E2 | `sessionStarted` | `source: string` (`startup`, `resume`, `clear`, `compact`, `fork`) | adapter: `SessionStart` |
| E3 | `promptSubmitted` | `subagent` | adapter: `UserPromptSubmit` |
| E4 | `toolStarted` | `toolUseId: string?`, `toolName: string`, `subagent` | adapter: `PreToolUse` |
| E5 | `toolSucceeded` | `toolUseId: string?`, `subagent` | adapter: `PostToolUse` |
| E6 | `toolFailed` | `toolUseId: string?`, `isInterrupt: bool`, `subagent` | adapter: `PostToolUseFailure` |
| E7 | `toolBatchFinished` | `rejectedCalls: u32`, `subagent` | adapter: `PostToolBatch` |
| E8 | `permissionRequested` | `toolName: string`, `subagent` | adapter: `PermissionRequest` |
| E9 | `permissionDenied` | `toolName: string`, `reason: string?`, `subagent` | adapter: `PermissionDenied` (auto mode) |
| E10 | `turnStopped` | `subagent` (always false for `Stop`) | adapter: `Stop` |
| E11 | `turnFailed` | `error: string` (`rate_limit`, `server_error`, …) | adapter: `StopFailure` |
| E12 | `idlePrompt` | | adapter: `Notification` `idle_prompt` |
| E13 | `quotaAutoResumed` | | adapter: `Notification` `quota_auto_resume_fired` |
| E14 | `sessionEnded` | `reason: string` | adapter: `SessionEnd` |
| E15 | `otherHook` | `name: string`, `subagent` | adapter: any other hook (e.g. `Notification` `permission_prompt`) |
| E16 | `statusLine` | | adapter: status line payload |
| E17 | `transcriptRejected` | `beforeRun: bool?` | adapter: transcript `tool_result` with `toolDenialKind: "user-rejected"` |
| E18 | `transcriptInterrupted` | `hasInterruptedMessageId: bool` | adapter: transcript marker `[Request interrupted by user…` |
| E19 | `terminalBusy` | | adapter activity detector (`adapter.md` §7) |
| E20 | `terminalQuiet` | | adapter activity detector |
| E21 | `stopRequested` | `by: "user" \| "appQuit"` | core, before it signals the process |
| E22 | `processExited` | `code: i32?`, `signal: i32?` | core (platform exit classification) |
| E23 | `processLost` | | core at startup: DB says live, no process exists |
| E24 | `timerFired` | `timer: TimerKind`, `generation: u64` | core timer service |

"Hook event" below means E2 to E15. "Main" means `subagent == false`.

Ignored at the source (never registered, `adapter.md` §4): `SubagentStart`, `SubagentStop`, `InstructionsLoaded`, `MessageDisplay`, `PreCompact`, `PostCompact`, `PostModelSwitch`, `CwdChanged`. If one still arrives it maps to E15.

## 5. Transition table

Abbreviations: **S+** = start or restart the Silence timer (`silence_ms`); **S−** = cancel Silence; **T+** / **T−** = same for ToolTimeout (`tool_timeout_ms`); **A−** = cancel StartupNotice and Degraded; **N(k)** = `Notify { kind: k }`; **clear** = empty `in_flight`, `failures = 0`, `stuck = None`. "Running→" means "set state to running, then apply the running row for the same event".

Evidence column: **O** = observed, with the fixture; **D** = docs only; **X** = design choice with no external signal to observe (timers, app actions). Fixture paths are relative to `fixtures/spike/`.

### Draft, Ended, Failed

| # | State | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| T01 | draft | `launched` | `hooksExpected` | starting | mode=Hooks; StartupNotice+ (`startup_notice_ms`); Degraded+ (`degraded_after_ms`) | O: every `sequences/*.jsonl` (spawn) |
| T01b | draft | `launched` | `!hooksExpected` | starting | mode=Activity; no timers | X (Generic adapter) |
| T52 | ended, failed | `launched` | `resume` or agent without resume (Generic relaunch) | starting | as T01/T01b; reset context except `config` | O: `sequences/resume.jsonl`, `2.1.326/sequences/resume-adddir.jsonl` |
| T53 | draft, ended, failed | anything else | | unchanged | ignored (late hooks after exit land here) | X |

### Starting

| # | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- |
| T02 | `sessionStarted` | `initialPrompt` | running | A−; S+; session_started; mode=Hooks; remove notices `answerPromptInTerminal`, `degradedMode` | O: `2.1.326/sequences/main.jsonl` (SessionStart 611 ms, UserPromptSubmit 818 ms) |
| T03 | `sessionStarted` | `!initialPrompt` | waitingForMe | as T02 but S−; **no** notification | O: `sequences/resize.jsonl`, `sequences/failed-sigterm.jsonl` (SessionStart, no prompt) |
| T04 | E3, E4, E8 (main) | no `sessionStarted` yet | running→ | as T02, then the running row for the event | X (lost `SessionStart` relay) |
| T05 | `timerFired StartupNotice` | current gen | starting | add notice `answerPromptInTerminal`; N(answerPrompt) | O: `sequences/trust.jsonl` (no hook until exit; trust dialog) |
| T06 | `timerFired Degraded` | current gen | starting | mode=Activity; add notice `degradedMode` | O: `sequences/failed-endpoint-down.jsonl` (no hook received) |
| T07 | `terminalBusy` | mode=Activity | running | running_since=at | X (Generic, degraded) |
| T08 | `sessionEnded` | | starting | session_end_reason=reason | O: `sequences/failed-bad-resume.jsonl` |
| T09 | `processExited` | | see T28 | | O: `sequences/trust.jsonl` (0 → ended), `sequences/failed-bad-resume.jsonl` (1 → failed) |

### Running (Hooks mode)

| # | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- |
| T10 | `promptSubmitted` | main | running | failures=0; S+ unless in flight | O: `2.1.326/hooks/main/02-UserPromptSubmit.json` |
| T11 | `toolStarted` | main | running | add id to in_flight; in_flight_tool=name; if it was empty: in_flight_since=at, S−, T+ | O: `2.1.326/hooks/main/03-PreToolUse-Bash.json` |
| T12 | `toolSucceeded` | main | running | remove id; failures=0; if empty: T−, S+, in_flight_since=None; else T+ | O: `2.1.326/hooks/main/12-PostToolUse-Read.json` |
| T13 | `toolFailed` | main, `!isInterrupt` | running, or stuck if failures ≥ threshold | remove id; failures+=1; timers as T12. If failures ≥ `failure_threshold`: stuck=`repeatedToolFailures{count}`, S−, T−, N(stuck) | O (one failure): `2.1.326/hooks/main/04-PostToolUseFailure-Bash.json`. Threshold: X |
| T13b | `toolFailed` | main, `isInterrupt` | running | remove id; failures unchanged; timers as T12 | D (`is_interrupt` field, hooks docs) |
| T14 | `toolBatchFinished` | main | running, or stuck as T13 | clear in_flight (keep failures); failures+=rejectedCalls; threshold check as T13; T−; S+ | O: `2.1.326/hooks/main/05-PostToolBatch.json`; rejected call: `hooks/resume/02-PostToolBatch.json` |
| T15 | `permissionRequested` | main | needsPermission | permission_at=at; S−; T−; N(needsPermission) | O: `2.1.326/hooks/interrupt/04-PermissionRequest-Bash.json`, `hooks/main/03-PermissionRequest-Bash.json` |
| T16 | `permissionDenied` | main | running | add notice `permissionDenied{toolName, reason, at}`; S+ | D (hooks docs: "When auto mode denies a tool call") |
| T17 | `turnStopped` | main | waitingForMe | clear; S−; T−; N(waitingForMe) | O: `2.1.326/hooks/main/07-Stop.json` |
| T18 | `turnFailed` | `error == "rate_limit"` | stuck | stuck=`rateLimit`; clear in_flight; S−; T−; N(stuck) | D (hooks docs, `StopFailure`) |
| T19 | `turnFailed` | other error | waitingForMe | clear; add notice `turnError{error}`; S−; T−; N(waitingForMe) | D |
| T20 | `idlePrompt` | | waitingForMe | as T17 (backstop for a lost `Stop`) | O event: `2.1.326/hooks/main/09-Notification-idle_prompt.json` (60 s after Stop). Transition: X |
| T21 | `transcriptInterrupted`, `transcriptRejected` | | waitingForMe | clear; S−; T−; N(waitingForMe) | O: `2.1.326/transcript/interrupt-and-deny-records.json` (interrupt pair), `2.1.326/sequences/interrupt.jsonl` (no hook after Esc) |
| T22 | `statusLine` | | running | none | O: `2.1.326/statusline/main.json` |
| T23 | any hook event | subagent, or E15 | running | last_hook_at=at; S+ unless in flight | O: `2.1.326/hooks/main/08-SubagentStop.json` (subagent), `hooks/main/04-Notification-permission_prompt.json` |
| T24 | `timerFired Silence` | current gen | stuck | stuck=`silence{since: last_hook_at}`; N(stuck) | X (timer; D5) |
| T25 | `timerFired ToolTimeout` | current gen | stuck | stuck=`toolTimeout{toolName, since: in_flight_since}`; N(stuck) | X (timer; D5) |
| T26 | `sessionEnded` | | running | session_end_reason=reason | O: `sequences/failed-sighup.jsonl` |
| T32 | `sessionStarted` | `source ∈ {clear, compact, resume, fork}` | waitingForMe if `clear`, else unchanged | S− if waitingForMe | D (`/clear` and in-session `/resume` untested) |

Every hook event (E2 to E15) also sets `last_hook_at = at` and, in Running without a tool in flight, restarts the Silence timer (S+), in addition to its row. That is the "hook silence" rule of D5.

### Running and Waiting for me (Activity mode)

Activity mode applies to the Generic adapter always, and to Claude Code after T06 until a `sessionStarted` arrives (which returns to Hooks mode, row T33). In Activity mode there is no Silence or ToolTimeout timer and no Stuck.

| # | State | Event | New state | Effects | Evidence |
| --- | --- | --- | --- | --- | --- |
| T30 | running | `terminalQuiet` | waitingForMe | N(waitingForMe) only if `at - running_since ≥ ACTIVITY_NOTIFY_MIN_RUN_MS` | X |
| T31 | waitingForMe | `terminalBusy` | running | running_since=at | X |
| T33 | any live | `sessionStarted` | Starting: as T02/T03. Others: unchanged | mode=Hooks; A−; remove `degradedMode` | X (late `SessionStart` after a trust dialog) |
| T34 | any live | E17, E18 | waitingForMe | as T21 | O (transcript fixtures) |

In Activity mode, hook events other than `sessionStarted` follow the Hooks-mode rows (they can only arrive if hooks partly work).

### Needs permission

D4: the state ends on the first of the next tool, stop or permission event, the transcript denial record, or a status line payload received after the request.

| # | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- |
| T35 | `statusLine` | `at - permission_at ≥ STATUS_LINE_GUARD_MS` | running (tool in flight) | if in_flight empty: insert `"permission-approved"`, in_flight_since=at; T+ | O: `2.1.326/statusline/interrupt.json` (payload 102 ms after approve) with `2.1.326/sequences/interrupt.jsonl` |
| T35b | `statusLine` | guard fails | needsPermission | none | X |
| T36 | E17, E18 | | waitingForMe | clear; N(waitingForMe) | O: `2.1.326/transcript/interrupt-and-deny-records.json` (denial pair, `toolDenialBeforeRun: true`), `2.1.326/sequences/deny.jsonl` |
| T37 | `toolSucceeded`, `toolFailed`, `toolBatchFinished` | main | running→ | then T12/T13/T14 | O: `sequences/main.jsonl` (PermissionRequest 2646 ms → PostToolUseFailure 8901 ms) |
| T38 | `toolStarted` | main | running→ | then T11 | X (D4 "next tool") |
| T39 | `turnStopped` | main | waitingForMe | as T17 | X (D4) |
| T40 | `permissionRequested` | main | needsPermission | permission_at=at; N(needsPermission) (a new request) | X (D4) |
| T41 | `permissionDenied` | main | running | as T16 | D |
| T42 | `promptSubmitted` | main | running→ | then T10 | X |
| T43 | `turnFailed` | | as T18/T19 | | D |
| T44 | `otherHook`, subagent events, `idlePrompt` | | needsPermission | last_hook_at only | O: `2.1.326/hooks/interrupt/05-Notification-permission_prompt.json` |

### Waiting for me

| # | Event | Guard | New state | Effects | Evidence |
| --- | --- | --- | --- | --- | --- |
| T45 | `promptSubmitted` | main | running | failures=0; S+ | O: `2.1.326/hooks/main/10-UserPromptSubmit.json` |
| T46 | `permissionRequested` | main | needsPermission | as T15 | X |
| T47 | `turnStopped`, `idlePrompt`, `statusLine`, tool events, `otherHook`, E17, E18 | | waitingForMe | none (a turn starts only with `promptSubmitted`) | O: `2.1.326/hooks/main/09-Notification-idle_prompt.json`, `hooks/main/16-SubagentStop.json` |

### Stuck

| # | Stuck reason | Event | New state | Effects | Evidence |
| --- | --- | --- | --- | --- | --- |
| T48 | `silence`, `toolTimeout` | any main hook event except E14 | running→ | stuck=None, then the running row | X |
| T48b | `silence`, `toolTimeout` | subagent hook event | running | stuck=None; S+ unless in flight | X |
| T49 | `repeatedToolFailures` | `toolStarted`, `toolFailed`, `toolBatchFinished` | stuck | update in_flight and count; no notification | X |
| T49b | `repeatedToolFailures` | `toolSucceeded`, `promptSubmitted` | running→ | stuck=None, failures=0, then the running row | X |
| T50 | `rateLimit` | `promptSubmitted`, `quotaAutoResumed` | running | stuck=None; S+ | D (`quota_auto_resume_fired`, hooks docs) |
| T51 | any | `turnStopped`, `idlePrompt` | waitingForMe | as T17 | X |
| T51b | any | `permissionRequested` | needsPermission | as T15 | X |
| T51c | any | E17, E18 | waitingForMe | as T21 | O (transcript fixtures) |
| T51d | any | `timerFired` | stuck | ignored | X |

### Any live state

| # | Event | Guard | New state | Effects | Evidence |
| --- | --- | --- | --- | --- | --- |
| T27 | `stopRequested` | | unchanged | stop_requested=by | X (app action) |
| T28 | `processExited` | `stop_requested` set | ended | cancel all timers; clear | O: `sequences/failed-sigterm.jsonl` (143) and `sequences/failed-sighup.jsonl` (129) as app-initiated stops |
| T28a | `processExited` | no stop, `signal` set | failed | cancel all; N(failed) | O: `sequences/failed-sigkill.jsonl` (signal 9) |
| T28b | `processExited` | no stop, `code == 0` | ended | cancel all | O: `2.1.326/sequences/main.jsonl` |
| T28c | `processExited` | no stop, `code != 0` | failed | cancel all; N(failed) | O: `sequences/failed-bad-resume.jsonl` (1), `sequences/failed-sigterm.jsonl` (143, no app request) |
| T29 | `processLost` | | ended | cancel all; session_end_reason=`appExited` | X |
| T54 | `timerFired` | stale generation | unchanged | `Disposition::Stale` | X |

`SessionEnd` alone never ends the card (row T08, T26): a failed resume fires `SessionEnd` and then exits 1.

## 6. Notification rule

`Notify` is emitted only on these rows: T05 (`answerPrompt`), T13 and T18/T24/T25 (`stuck`), T15/T40/T46/T51b (`needsPermission`), T17/T19/T20/T21/T36/T39/T51/T51c and T30 with its guard (`waitingForMe`), T28a/T28c (`failed`). Never on T03 (the user just started the card). The core then applies the per-kind switch from settings (`commands.md` §3, `Settings.notifications`). A transition into a state the card is already in does not notify, except T40 (a new permission request).

## 7. Derived status

`status()` returns `SessionStatus` (`commands.md` §3): `state`, `since` (`at` of the last state change), `toolInFlight` (`{toolName, since}` when in_flight is non-empty), `stuckReason`, `mode` (`hooks`/`activity`), `lastHookAt`, `stopRequestedBy`, `exit` (set on T28/T29 from the `processExited` fields, `stop_requested`, `session_end_reason` and `at`). `since` changes only when `state` changes.

`notices() -> Vec<CardNotice>` returns the machine-owned notices: `answerPromptInTerminal`, `degradedMode`, `permissionDenied` (the latest only; removed on the next `promptSubmitted`), `turnError` (removed on the next `promptSubmitted`). `answerPromptInTerminal` and `degradedMode` are removed on `sessionStarted` and on process exit. `StepOutput` carries `notices_changed: bool`. The core merges these with its own notices (`commands.md` §3, `CardNotice`) into `CardSummary.notices`.

## 8. Required unit tests

The test engineer builds one test per row (T01 to T54) from synthetic inputs, plus a replay test per fixture sequence that asserts the final state and the notifications raised. Replay inputs: the `body` of each `hook` record through the Claude Code adapter's parser (`adapter.md` §5), then `processExited` from the `process_exit` record. Sequences have no stop record, so `failed-sigterm` and `failed-sighup` are replayed twice: without `stopRequested` (expect failed) and with it inserted before exit (expect ended).
