# Contract: session state machine

Status: draft for Gate 1, revision 5 (the `stopped` state: rows T28 and T28e split on the stop's requester, T29 goes to `stopped`, T27 keeps a user's stop, `StateGroup`, issue #26, 2026-12-05); revision 4 (`turnStopped.backgroundTasks`, rows T17b, T39b, T39c, T47c, T51f, issue #25, 2026-12-05); revision 3 was after the second contract review. Owner of the code: adapter-engineer (`core/crates/state`, crate `switchyard-state`). Tested CLI points: 2.1.273 and 2.1.326 (see `README.md`).

One pure, deterministic machine per card session is the only writer of card state. The core feeds it inputs, keeps its output in memory, emits it, persists it and applies its effects. It never reads a clock, a file or a socket.

## 1. Determinism rules

- The machine is a plain Rust value. `step(input) -> StepOutput` is a total function: every (state, mode, event) combination has exactly one result, given by the evaluation order of section 5.1. Rows are looked up in a fixed order; the first matching row wins; if none matches, the default rule D0 applies.
- Time enters only as data: every input carries `at` (epoch milliseconds, chosen by the caller). The machine compares `at` values but never reads a clock. Timer expiry enters only as a `timerFired` input.
- Timers are requested through effects. Each timer kind has a slot `{ armed: bool, generation: u64 }`, generation starting at 0. `StartTimer` increments the generation, sets `armed` and carries the new generation. `CancelTimer` increments the generation and clears `armed`. A `timerFired` is **current** only if its slot is armed and its generation equals the slot's; otherwise it is stale (row T54). A current fire clears `armed` before its row applies.
- Same input sequence and same config give the same outputs, byte for byte (serialised with `serde_json`). Unit tests replay fixtures (section 8).

## 2. States

The states of `BUILD_PROMPT.md` section 2, plus `stopped` (issue #26). Wire names (camelCase) are used in every contract.

| State | Wire name | Live process | Meaning |
| --- | --- | --- | --- |
| Draft | `draft` | no | No session yet. App-side only. |
| Starting | `starting` | yes | Spawned, no `SessionStart` yet. |
| Running | `running` | yes | The agent is working. Sub-state: tool in flight. |
| Needs permission | `needsPermission` | yes | A permission dialog is on screen. |
| Waiting for me | `waitingForMe` | yes | Turn finished, input expected. |
| Stuck | `stuck` | yes | Running but silent, failing or rate limited. Carries a `StuckReason`. |
| Failed | `failed` | no | Process exited with an error Switchyard did not cause. |
| Ended | `ended` | no | Session closed by the user's decision: the Stop button (`stopRequested{by: user}`), `/exit`, or a normal close by the CLI. |
| Stopped | `stopped` | no | Switchyard caused the end: an app quit (`stopRequested{by: appQuit}`, T28e) or a process found gone at start-up after a crash (`processLost`, T29). Resumable or restartable exactly like `ended` (`commands.md` §4.7). Never notifies. |

State groups used in the tables: **live** = `starting`, `running`, `needsPermission`, `waitingForMe`, `stuck`. **inactive** = `draft`, `ended`, `stopped`, `failed`. **exited** = `ended`, `stopped`, `failed` (inactive after a launch). **Needs me** (views, `commands.md` §3) = `needsPermission`, `waitingForMe`, `stuck`, `failed`; `stopped` is not in it.

**State groups of the UI** (`StateGroup`, `commands.md` §3: the five fixed columns of a space) are not used by the machine. `switchyard-state` defines them next to `SessionState`, with `SessionState::group() -> StateGroup`, so the core and the UI share one mapping.

Signal modes: **hooks** (state from hook events) and **activity** (state from the terminal activity detector). `needsPermission` and `stuck` occur only in hooks mode. `starting` occurs in activity mode only for adapters without hooks (Generic).

## 3. Machine context and API

```rust
pub type EpochMs = i64;

pub struct SessionMachine {
    state: SessionState,
    since: EpochMs,                    // `at` of the last state change
    mode: SignalMode,                  // Hooks | Activity
    restored: bool,                    // built by restore() in a live state, see T29b
    hooks_expected: bool,              // from `launched`
    initial_prompt: bool,              // from `launched`
    session_started: bool,             // a sessionStarted was applied in this launch
    in_flight: Vec<InFlight>,          // main-agent tools, in start order
    in_flight_since: Option<EpochMs>,  // when in_flight last became non-empty, or the approval time (T35)
    tool_progress_at: Option<EpochMs>, // last tool progress, base of the ToolTimeout timer
    permission_at: Option<EpochMs>,    // `at` of the request that entered or renewed needsPermission
    permission_subagent: bool,         // `subagent` flag of that request
    permission_tool: Option<String>,   // `toolName` of that request; always Some in needsPermission
    failures: u32,                     // consecutive tool failures in this turn
    stuck: Option<StuckReason>,
    stop_requested: Option<StopRequester>,
    session_end_reason: Option<String>,
    last_signal_at: Option<EpochMs>,   // last CLI signal (rule B1)
    running_since: Option<EpochMs>,    // activity mode: when running was entered
    terminal_busy: bool,               // last level reported by the activity detector (rule B2)
    timers: [TimerSlot; 4],            // indexed by TimerKind
    notices: Vec<CardNotice>,          // machine-owned kinds only, see §7
    exit: Option<ExitSummary>,
    background_tasks: u32,            // background tasks in flight at the last turnStopped (T17b, T39c); 0 after clear and T10/T45
    config: MachineConfig,
}
pub struct InFlight { pub tool_use_id: Option<String>, pub tool_name: String }
pub struct TimerSlot { pub armed: bool, pub generation: u64 }

pub struct MachineConfig {
    pub silence_ms: u64,               // settings.stuckSilenceMinutes, default 300_000
    pub tool_timeout_ms: u64,          // settings.toolTimeoutMinutes, default 900_000
    pub failure_threshold: u32,        // settings.toolFailureThreshold, default 5
    pub startup_notice_ms: u64,        // settings.startupNoticeSeconds, default 10_000
    pub degraded_after_ms: u64,        // settings.degradedAfterSeconds, default 60_000
}
```

Constants (not settings): `STATUS_LINE_GUARD_MS = 50`, `ACTIVITY_NOTIFY_MIN_RUN_MS = 30_000`. The placeholder in-flight entry inserted by T35 is `InFlight { tool_use_id: Some("permission-approved"), tool_name: permission_tool }` (the tool of the request that was approved).

```rust
impl SessionMachine {
    /// A new card: state draft, mode Hooks, every other field empty.
    pub fn new_draft(since: EpochMs, config: MachineConfig) -> Self;
    /// Rebuild from the persisted status after an app start. Accepts every state.
    /// inactive: behaves exactly like a machine that reached this status.
    /// live: sets `restored = true`; the core must feed `processLost` (T29) next.
    /// Context not in SessionStatus (in_flight, timers, failures, notices) starts empty;
    /// `background_tasks` comes from `status.backgroundTasks`.
    pub fn restore(status: &SessionStatus, config: MachineConfig) -> Self;
    pub fn set_config(&mut self, config: MachineConfig);  // affects timers started afterwards
    pub fn step(&mut self, input: MachineInput) -> StepOutput;
    pub fn status(&self) -> SessionStatus;                // wire type, commands.md §3
    pub fn notices(&self) -> Vec<CardNotice>;             // machine-owned notices, §7
}
pub struct MachineInput { pub at: EpochMs, pub event: MachineEvent }
pub struct StepOutput {
    pub changed: bool,              // status() differs from before the step, ignoring `lastSignalAt`
    pub signal_changed: bool,       // `lastSignalAt` changed
    pub previous: SessionState,
    pub status: SessionStatus,
    pub notices_changed: bool,
    pub effects: Vec<Effect>,       // timer effects in TimerKind order, then at most one Notify
    pub disposition: Disposition,
    pub row: Option<&'static str>,  // id of the row that decided the state, e.g. "T17"; None under D0
    pub via: Option<&'static str>,  // the running→ row or "T33" whose re-scan led to `row`; else None
}
pub enum Disposition { Applied, Ignored, Stale }
pub enum Effect {
    StartTimer { timer: TimerKind, generation: u64, after_ms: u64 },
    CancelTimer { timer: TimerKind, generation: u64 },
    Notify { kind: NotificationKind },
}
pub enum TimerKind { StartupNotice, Degraded, Silence, ToolTimeout }
pub enum StopRequester { User, AppQuit }
pub enum SignalMode { Hooks, Activity }
```

`row` and `via`: a plain row gives `row = Some(id)`, `via = None`. A **running→** row (§5.1) gives `row` = the second row and `via` = the running→ row, e.g. `row: "T12", via: "T37"`. A T33 re-scan gives `row` = the row found and `via = "T33"`; if the re-scan finds no row, or for T33's own `sessionStarted` branch, `row = "T33"`, `via = None`. `session_events.row_id` stores `row` (schema.md).

Serde wire forms (used in fixtures, `session_events.detail_json` and `commands.md` types): every enum of plain values is `#[serde(rename_all = "camelCase")]`, so `TimerKind` is `"startupNotice" | "degraded" | "silence" | "toolTimeout"`, `StopRequester` is `"user" | "appQuit"`, `SignalMode` is `"hooks" | "activity"`, `Disposition` is `"applied" | "ignored" | "stale"`. `MachineInput` serialises as `{ "at": …, "event": { "type": …, …fields } }`.

**Type ownership.** This crate (`switchyard-state`) defines the Rust types `EpochMs`, `SessionState`, `SignalMode`, `StopRequester`, `StuckReason`, `ExitSummary`, `SessionStatus`, `CardNotice`, `NotificationKind`, `TimerKind`, `MachineEvent`, `MachineEventType` and everything in this section. Their TypeScript shapes are in `commands.md` §3 and `events.md` §3. `switchyard-model` re-exports them and never redefines them (`README.md` §2).

## 4. Input alphabet

`MachineEvent` is `#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]`. "Source" says who produces it. Every hook-derived event that names a field `subagent` carries `subagent: bool`, true when the hook payload has a non-empty `agent_id`. **Main** means `subagent == false`; an event without a `subagent` field counts as main.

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
| E9 | `permissionDenied` | `toolName: string`, `toolUseId: string?`, `reason: string?`, `subagent` | adapter: `PermissionDenied` (auto mode) |
| E10 | `turnStopped` | `backgroundTasks: u32` (absent on the wire when 0) | adapter: `Stop` (main agent only). `backgroundTasks` counts the `Stop` payload's `background_tasks` entries of `type` `subagent`, `workflow` or `shell` whose `status` is not a finished one (`adapter.md` §5.5) |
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
| E21 | `stopRequested` | `by: StopRequester` | core, before it signals the process |
| E22 | `processExited` | `code: i32?`, `signal: i32?` | core (platform exit classification) |
| E23 | `processLost` | | core at start-up, after `restore` of a live state |
| E24 | `timerFired` | `timer: TimerKind`, `generation: u64` | core timer service |
| E25 | `transcriptActivity` | | adapter: at least one new complete transcript line was read (any record type); at most one per `poll`, and at most one per 1000 ms |

Event groups used in the tables:

- **HOOK** = E2 to E15.
- **TOOL** = `toolStarted`, `toolSucceeded`, `toolFailed`, `toolBatchFinished`.
- **TRANSCRIPT** = `transcriptRejected`, `transcriptInterrupted`.
- **SIGNAL** (a signal from the CLI for this session) = HOOK, `statusLine`, TRANSCRIPT, `transcriptActivity`. Terminal output is not a signal.
- `*` = every event; `*−{x}` = every event except x.

Not registered (`adapter.md` §4), so never received in production: `SubagentStart`, `SubagentStop`, `InstructionsLoaded`, `MessageDisplay`, `PreCompact`, `PostCompact`, `PostModelSwitch`, `CwdChanged`. If one still arrives it maps to E15.

## 5. Transitions

### 5.1 Evaluation order

`step` does exactly this, in order:

1. **Bookkeeping**, only when the state is live and the machine is not `restored`:
   - **B1.** If the event is in SIGNAL: `last_signal_at = at`.
   - **B2.** `terminalBusy` sets `terminal_busy = true`; `terminalQuiet` sets it false.
   - **B3.** A current `timerFired` clears its slot's `armed` flag.
2. **Rows.** Scan the tables of section 5.3 in document order: the global table (5.3.1), then the state tables 5.3.2 to 5.3.7, each top to bottom, keeping only rows whose States and Mode columns contain the current state and mode (a row may sit in one state's table and name other states, like T32). The first row whose Event and Guard match is applied. A row marked **running→** sets the state to `running` (same mode) and then scans the state tables again (not the global table) for the same input with state `running`; the state is decided by that second row (`StepOutput.row`; the running→ row is `via`, §3). Every running→ row has a matching second row for every event it accepts. Bookkeeping is not repeated.
3. **D0, the default:** if no row matched, nothing changes beyond bookkeeping; disposition `Ignored`.
4. **Timer rule TM** (after the row), for each kind in TimerKind order:
   - **StartupNotice, Degraded:** started only by rows T01 and T52. If armed and the state is no longer `starting` or the mode is no longer hooks: `CancelTimer`.
   - **Silence** must be armed iff state = `running`, mode = hooks and `in_flight` is empty. If it must be armed and (it was not armed, or the input is in SIGNAL): `StartTimer` with `silence_ms`. If it must not be armed and it is: `CancelTimer`.
   - **ToolTimeout** must be armed iff state = `running`, mode = hooks and `in_flight` is non-empty. If it must be armed and (it was not armed, or `tool_progress_at` changed in this step): `StartTimer` with `tool_timeout_ms`. If it must not be armed and it is: `CancelTimer`.
5. **Notification rule N** (section 6): at most one `Notify`, appended after the timer effects.
6. **Disposition:** `Stale` for T54; `Ignored` for D0, T29b, T33b, T53 and T55; `Applied` otherwise.

So the "every signal restarts Silence" rule is B1 plus TM, never a row; the rows never mention Silence or ToolTimeout. Pure timestamp updates do not set `changed` (they set `signal_changed`), so they do not flood the UI: the core emits them at most once per 15 s per card (`events.md` §3).

### 5.2 Notation

**clear** = `in_flight` emptied, `in_flight_since = None`, `tool_progress_at = None`, `failures = 0`, `stuck = None`, `background_tasks = 0`. **N(k)** = the row requests `Notify { kind: k }` (subject to rule N). **+notice**/**−notice** = add or remove a machine notice (§7). **rmStart** = remove notices `answerPromptInTerminal` and `degradedMode`. **remove id** = remove the `in_flight` entry with that `toolUseId`; if the id is absent from the event or not found, remove the placeholder entry if present, else the oldest entry; nothing if empty. When a removal leaves `in_flight` non-empty, set `tool_progress_at = at`; when it empties it, set `in_flight_since = None` and `tool_progress_at = None`.

Evidence column: **O** = observed, with the fixture (paths relative to `fixtures/spike/`); **D** = docs only; **U** = assumption to check in the Phase 3 manual run; **X** = design choice with no external signal to observe (timers, app actions).

### 5.3 Tables

#### 5.3.1 Global rows (looked up first)

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T29 | live | any | `processLost` | — | stopped | clear; rmStart; `session_end_reason = "appExited"` unless set; exit = `{code: null, signal: null, stopRequestedBy: stop_requested, sessionEndReason, at}`; `restored = false` | X |
| T29b | live | any | `*−{processLost}` | `restored` | unchanged | none (the core feeds `processLost` first) | X |
| T54 | any | any | `timerFired` | not current (§1) | unchanged | none | X |
| T53 | inactive | any | `*−{launched}` | — | unchanged | none (late hooks after exit land here) | X |
| T55 | live | any | `launched` | — | unchanged | none (the core never launches a live card; logged as a bug) | X |
| T27 | live | any | `stopRequested` | — | unchanged | `stop_requested = by`, except that a `user` value is never replaced by `appQuit` (the user's Stop stays the cause when the app quits before the process has exited) | X (app action) |
| T28 | live | any | `processExited` | `stop_requested == user` | ended | clear; rmStart; exit from the fields | O: `sequences/failed-sigterm.jsonl` (143) and `sequences/failed-sighup.jsonl` (129) as app-initiated stops |
| T28e | live | any | `processExited` | `stop_requested == appQuit` | stopped | clear; rmStart; exit from the fields; no N | X (app quit; same exits as T28) |
| T28a | live | any | `processExited` | no stop; `signal` set | failed | clear; rmStart; exit; N(failed) | O: `sequences/failed-sigkill.jsonl` (signal 9) |
| T28b | live | any | `processExited` | no stop; no signal; `code == 0` | ended | clear; rmStart; exit | O: `2.1.326/sequences/main.jsonl` |
| T28c | live | any | `processExited` | no stop; no signal; `code != 0` | failed | clear; rmStart; exit; N(failed) | O: `sequences/failed-bad-resume.jsonl` (1), `sequences/failed-sigterm.jsonl` (143, no app request) |
| T28d | live | any | `processExited` | no stop; no signal; no code | failed | clear; rmStart; exit; N(failed) | X (platform could not classify) |
| T08 | starting | any | `sessionEnded` | — | unchanged | `session_end_reason = reason` | O: `sequences/failed-bad-resume.jsonl` |
| T26 | running, needsPermission, waitingForMe, stuck | any | `sessionEnded` | — | unchanged | `session_end_reason = reason` | O in waitingForMe only: `sequences/failed-sighup.jsonl` (`other`, then exit 129), `2.1.326/sequences/main.jsonl` (`prompt_input_exit`). Running, needsPermission, stuck: X (same mapping; the `app-stop` scenario covers running) |
| T33 | starting, running, waitingForMe | activity | `HOOK−{sessionEnded}` | `hooks_expected` | see effects | mode = hooks; rmStart (any hook shows the CLI is past its start-up dialog). Then for `sessionStarted`: state = running if `initial_prompt` else waitingForMe; `session_started = true`; no N. For any other event: scan the state tables again (not the global table) for the same input, with the current state and mode hooks; the row found applies with its effects and its N (rule N, §6), and `StepOutput` reports it as `row` with `via: "T33"`; if none matches, only the mode change applies | X (late `SessionStart` after a trust dialog) |
| T33b | starting, running, waitingForMe | activity | `HOOK−{sessionEnded}` | `!hooks_expected` | unchanged | none (no token is registered for such a launch) | X |

`exit` is `ExitSummary { code, signal, stopRequestedBy: stop_requested, sessionEndReason: session_end_reason, reachedSessionStart, at }`, where `reachedSessionStart = last_signal_at is set || !hooks_expected || the state before the exit is not starting` (a launch that exited while still starting with no hook, status line or transcript signal never started; an activity-only agent has no evidence to wait for). The launch history reads it from `session_launches.session_start_at` (a `SessionStart` was seen), which is narrower; the card's status is the authority. `SessionEnd` alone never ends the card (T08, T26): a failed resume fires `SessionEnd` and then exits 1.

#### 5.3.2 Draft, Ended, Stopped, Failed

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T01 | draft | any | `launched` | `hooksExpected` | starting | mode = hooks; `hooks_expected`, `initial_prompt` from the event; StartTimer StartupNotice (`startup_notice_ms`) and Degraded (`degraded_after_ms`) | O: every `sequences/*.jsonl` is a launch with hooks |
| T01b | draft | any | `launched` | `!hooksExpected` | starting | mode = activity; no timer | X (Generic adapter) |
| T52 | ended, stopped, failed | any | `launched` | `hooksExpected` | starting | reset every field except `config` and the timer generations; remove every machine notice; then as T01 | O: `sequences/resume.jsonl`, `2.1.326/sequences/resume-adddir.jsonl` |
| T52b | ended, stopped, failed | any | `launched` | `!hooksExpected` | starting | reset as T52; then as T01b | X (Generic relaunch) |

The machine does not decide whether a launch is allowed (resume, restart, relaunch). The core checks that before it spawns (`commands.md` §4.7) and feeds `launched` only after a successful spawn.

#### 5.3.3 Starting

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T02 | starting | hooks | `sessionStarted` | `initial_prompt` | running | `session_started = true`; rmStart | O: `2.1.326/sequences/main.jsonl` (SessionStart 611 ms, UserPromptSubmit 818 ms) |
| T03 | starting | hooks | `sessionStarted` | `!initial_prompt` | waitingForMe | as T02; no N | O: `sequences/resize.jsonl`, `sequences/failed-sigterm.jsonl` (SessionStart, no prompt) |
| T04 | starting | hooks | `promptSubmitted`, TOOL, `permissionDenied`, `turnStopped`, `turnFailed`, `idlePrompt` | main | running→ | rmStart; then the Running row | X (lost `SessionStart` relay) |
| T04b | starting | hooks | `permissionRequested` | — | running→ | rmStart; then T15 | X |
| T05 | starting | hooks | `timerFired` | `timer == startupNotice` | starting | +`answerPromptInTerminal`; N(answerPrompt) | O: `sequences/trust.jsonl` (no hook until exit; trust dialog) |
| T06 | starting | hooks | `timerFired` | `timer == degraded`, `!terminal_busy` | waitingForMe | mode = activity; +`degradedMode`; no N | O: `sequences/failed-endpoint-down.jsonl` (no hook received) |
| T06b | starting | hooks | `timerFired` | `timer == degraded`, `terminal_busy` | running | mode = activity; +`degradedMode`; `running_since = at` | X |
| T07 | starting | activity | `terminalBusy` | — | running | `running_since = at` | X (Generic) |

T06 and T06b take the activity detector's current level (`terminal_busy`, rule B2), which the machine tracks in every mode, so a CLI that is already busy or already idle when degraded mode starts is not left in Starting.

#### 5.3.4 Running

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T10 | running | hooks | `promptSubmitted` | main | running | `failures = 0`; `background_tasks = 0`; −`permissionDenied`, −`turnError` | O: `2.1.326/hooks/main/02-UserPromptSubmit.json` |
| T11 | running | hooks | `toolStarted` | main | running | push `{toolUseId, toolName}`; if `in_flight` was empty: `in_flight_since = at`; `tool_progress_at = at` | O: `2.1.326/hooks/main/03-PreToolUse-Bash.json` |
| T12 | running | hooks | `toolSucceeded` | main | running | remove id; `failures = 0` | O: `2.1.326/hooks/main/12-PostToolUse-Read.json` |
| T13 | running | hooks | `toolFailed` | main, `!isInterrupt`, `failures + 1 < failure_threshold` | running | remove id; `failures += 1` | O: `2.1.326/hooks/main/04-PostToolUseFailure-Bash.json` |
| T13c | running | hooks | `toolFailed` | main, `!isInterrupt`, `failures + 1 ≥ failure_threshold` | stuck | remove id; `failures += 1`; `stuck = repeatedToolFailures{count: failures}`; N(stuck) | X (threshold) |
| T13b | running | hooks | `toolFailed` | main, `isInterrupt` | running | remove id; `failures` unchanged | D (`is_interrupt` field, hooks docs) |
| T14 | running | hooks | `toolBatchFinished` | main, `failures + rejectedCalls < failure_threshold` | running | empty `in_flight` (`in_flight_since`, `tool_progress_at` = None); `failures += rejectedCalls` | O: `2.1.326/hooks/main/05-PostToolBatch.json`; rejected call: `hooks/resume/02-PostToolBatch.json` |
| T14c | running | hooks | `toolBatchFinished` | main, `failures + rejectedCalls ≥ failure_threshold` | stuck | as T14; `stuck = repeatedToolFailures{count: failures}`; N(stuck) | X (threshold) |
| T15 | running | hooks | `permissionRequested` | — | needsPermission | `permission_at = at`; `permission_subagent = subagent`; `permission_tool = Some(toolName)`; N(needsPermission) | O: `2.1.326/hooks/interrupt/04-PermissionRequest-Bash.json`, `hooks/main/03-PermissionRequest-Bash.json`. Subagent requests: U (decision: they count) |
| T16 | running | hooks | `permissionDenied` | main | running | remove id (the denied call never runs); +`permissionDenied{toolName, reason, at}` | D (hooks docs: "When auto mode denies a tool call"; input has `tool_use_id`, `reason`) |
| T17 | running | hooks | `turnStopped` | `backgroundTasks == 0` | waitingForMe | clear; N(waitingForMe) | O: `2.1.326/hooks/main/07-Stop.json` |
| T17b | running | hooks | `turnStopped` | `backgroundTasks > 0` | running | clear; `background_tasks = backgroundTasks`; no N (the main agent waits for its background tasks; one reporting back fires a main `UserPromptSubmit`, T10, and that turn's `Stop` counts again). Silence keeps running and every hook of a background agent restarts it (a background shell sends none, so a shell alone for longer than `silence_ms` turns the card stuck) | D (hooks docs: `Stop` `background_tasks` tells "session is done" from "paused waiting for background work"; a background subagent reporting back fires `UserPromptSubmit`). Issue #25 |
| T18 | running | hooks | `turnFailed` | `error == "rate_limit"` | stuck | clear; `stuck = rateLimit`; N(stuck) | D (hooks docs, `StopFailure`) |
| T19 | running | hooks | `turnFailed` | `error != "rate_limit"` | waitingForMe | clear; +`turnError{error, at}`; N(waitingForMe) | D |
| T20 | running | hooks | `idlePrompt` | — | waitingForMe | clear; N(waitingForMe) (backstop for a lost `Stop`) | O event: `2.1.326/hooks/main/09-Notification-idle_prompt.json` (60 s after Stop). Transition: X |
| T21 | running | hooks | TRANSCRIPT | — | waitingForMe | clear; N(waitingForMe) | O: `2.1.326/transcript/interrupt-and-deny-records.json` (interrupt pair), `2.1.326/sequences/interrupt.jsonl` (no hook after Esc) |
| T22 | running | hooks | `statusLine`, `transcriptActivity`, `quotaAutoResumed` | — | running | none (B1 and TM restart Silence) | O: `2.1.326/statusline/main.json` |
| T23 | running | hooks | `promptSubmitted`, TOOL, `permissionDenied` | subagent | running | if `in_flight` non-empty: `tool_progress_at = at` (subagent work inside an in-flight tool is progress) | O: `2.1.326/hooks/main/08-SubagentStop.json` carries `agent_id` (that event itself is not registered) |
| T23b | running | hooks | `otherHook` | — | running | none | O: `hooks/main/04-Notification-permission_prompt.json` |
| T32 | running, waitingForMe, stuck | hooks | `sessionStarted` | `source == "clear"` | waitingForMe | clear; −`permissionDenied`, −`turnError`; no N | D (`/clear` untested) |
| T32b | running, waitingForMe | hooks | `sessionStarted` | `source != "clear"` | unchanged | none (`compact`, in-session `resume`, `fork`) | D |
| T24 | running | hooks | `timerFired` | `timer == silence` | stuck | `stuck = silence{since: last_signal_at}`; N(stuck) | X (timer; D5 amended) |
| T25 | running | hooks | `timerFired` | `timer == toolTimeout` | stuck | `stuck = toolTimeout{toolName: newest in_flight entry, since: in_flight_since}`; N(stuck) | X (timer; D5) |
| T30 | running | activity | `terminalQuiet` | — | waitingForMe | N(waitingForMe) only if `at - running_since ≥ ACTIVITY_NOTIFY_MIN_RUN_MS` | X |
| T34 | running | activity | TRANSCRIPT | — | waitingForMe | N(waitingForMe) | O records (`2.1.326/transcript/interrupt-and-deny-records.json`); path from the status line in degraded mode: U |

T32 and T32b are listed here and apply to every state named in their States column; for a stuck card T32 is found before the Stuck table.

#### 5.3.5 Needs permission (hooks mode only)

D4 as amended: the state ends on the first of the next tool, stop or permission event, the transcript denial record, or a status line payload received at least `STATUS_LINE_GUARD_MS` after the request.

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T35 | needsPermission | hooks | `statusLine` | `at - permission_at ≥ STATUS_LINE_GUARD_MS` | running | (1) only if `in_flight` is empty: push the placeholder (§3, `tool_name: permission_tool`); (2) in every case: `in_flight_since = at` and `tool_progress_at = at`, so the tool's time and the ToolTimeout count from the approval, not from its `PreToolUse` | O: `2.1.326/statusline/interrupt.json` (payload 102 ms after approve) with `2.1.326/sequences/interrupt.jsonl` |
| T35b | needsPermission | hooks | `statusLine` | `at - permission_at < STATUS_LINE_GUARD_MS` | needsPermission | none | X |
| T36 | needsPermission | hooks | TRANSCRIPT | — | waitingForMe | clear; N(waitingForMe) | O: `2.1.326/transcript/interrupt-and-deny-records.json` (denial pair, `toolDenialBeforeRun: true`), `2.1.326/sequences/deny.jsonl` |
| T37 | needsPermission | hooks | `toolSucceeded`, `toolFailed`, `toolBatchFinished` | `subagent == permission_subagent` | running→ | then T12, T13, T13b, T13c, T14, T14c or T23 | O: `sequences/main.jsonl` (PermissionRequest 2646 ms, PostToolUseFailure 8901 ms) |
| T38 | needsPermission | hooks | `toolStarted` | `subagent == permission_subagent` | running→ | then T11 or T23 | X (D4 "next tool") |
| T39 | needsPermission | hooks | `turnStopped` | `backgroundTasks == 0` | waitingForMe | clear; N(waitingForMe) | X (D4) |
| T39b | needsPermission | hooks | `turnStopped` | `backgroundTasks > 0`, `!permission_subagent` | running→ | then T17b | X |
| T39c | needsPermission | hooks | `turnStopped` | `backgroundTasks > 0`, `permission_subagent` | needsPermission | `background_tasks = backgroundTasks`; no N (the dialog belongs to a background agent, which the main `Stop` does not answer; T37 or T38 then returns to running with the count) | X |
| T40 | needsPermission | hooks | `permissionRequested` | — | needsPermission | as T15: `permission_at`, `permission_subagent`, `permission_tool` from this request; N(needsPermission) (a new request) | X (D4) |
| T41 | needsPermission | hooks | `permissionDenied` | main | running→ | then T16 | D |
| T42 | needsPermission | hooks | `promptSubmitted` | main | running→ | then T10 | X |
| T43 | needsPermission | hooks | `turnFailed` | — | running→ | then T18 or T19 | D |
| T44 | needsPermission | hooks | `otherHook`, `idlePrompt`, `quotaAutoResumed`, `sessionStarted`, `transcriptActivity` | — | needsPermission | none | O: `2.1.326/hooks/interrupt/05-Notification-permission_prompt.json` |
| T44b | needsPermission | hooks | TOOL | `subagent != permission_subagent` | needsPermission | none (a background agent's tools do not answer this dialog) | X |
| T44c | needsPermission | hooks | `promptSubmitted`, `permissionDenied` | subagent | needsPermission | none | X |

#### 5.3.6 Waiting for me

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T45 | waitingForMe | hooks | `promptSubmitted` | main | running | `failures = 0`; `background_tasks = 0`; −`permissionDenied`, −`turnError` | O: `2.1.326/hooks/main/10-UserPromptSubmit.json` |
| T46 | waitingForMe | hooks | `permissionRequested` | — | needsPermission | as T15 | X |
| T47 | waitingForMe | hooks | `turnStopped` with `backgroundTasks == 0`, `idlePrompt`, `statusLine`, TOOL, `permissionDenied`, `turnFailed`, `quotaAutoResumed`, `otherHook`, TRANSCRIPT, `transcriptActivity` | — | waitingForMe | none: a turn starts only with a main `promptSubmitted` | O: `2.1.326/hooks/main/09-Notification-idle_prompt.json`, `2.1.326/hooks/main/16-SubagentStop.json` (background work after `Stop`) |
| T47c | waitingForMe | hooks | `turnStopped` | `backgroundTasks > 0` | running→ | then T17b | X |
| T47b | waitingForMe | hooks | `promptSubmitted` | subagent | waitingForMe | none | X |
| T31 | waitingForMe | activity | `terminalBusy` | — | running | `running_since = at` | X |

#### 5.3.7 Stuck (hooks mode only)

| # | States | Mode | Event | Guard | New state | Effects and context | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T51 | stuck | hooks | `turnStopped` with `backgroundTasks == 0`, `idlePrompt` | — | waitingForMe | clear; N(waitingForMe) | X |
| T51f | stuck | hooks | `turnStopped` | `backgroundTasks > 0` | running→ | then T17b (its clear resets `stuck`) | X |
| T51b | stuck | hooks | `permissionRequested` | — | needsPermission | `stuck = None`; as T15 | X |
| T51c | stuck | hooks | TRANSCRIPT | — | waitingForMe | clear; N(waitingForMe) | O (transcript fixtures) |
| T51e | stuck | hooks | `turnFailed` | — | running→ | `stuck = None`; then T18 or T19 | D |
| T49 | stuck | hooks | `toolStarted`, `toolFailed`, `toolBatchFinished` | main, reason `repeatedToolFailures` | stuck | the `in_flight` and `failures` updates of T11, T13/T13b or T14; `stuck.count = failures`; no N | X |
| T49b | stuck | hooks | `toolSucceeded`, `promptSubmitted` | main, reason `repeatedToolFailures` | running→ | `stuck = None`; `failures = 0`; then T12 or T10 | X |
| T50 | stuck | hooks | `promptSubmitted`, `quotaAutoResumed`, TOOL | main, reason `rateLimit` | running→ | `stuck = None`; then the Running row | D (`quota_auto_resume_fired`, hooks docs) |
| T48 | stuck | hooks | `promptSubmitted`, TOOL, `permissionDenied`, `sessionStarted`, `quotaAutoResumed` | main, reason `silence` or `toolTimeout` | running→ | `stuck = None`; then the Running row | X |
| T48b | stuck | hooks | `promptSubmitted`, TOOL, `permissionDenied`, `otherHook` | subagent (for `otherHook`: —), reason `silence` or `toolTimeout` | running | `stuck = None`; then as T23 | X |
| T48c | stuck | hooks | `statusLine`, `transcriptActivity` | reason `silence` | running | `stuck = None` | X (D-g: any CLI signal ends silence) |

Anything else in Stuck falls to D0 and stays Stuck: for example a status line while stuck on `toolTimeout`, or a subagent hook while stuck on `rateLimit`. No timer is armed in Stuck (rule TM), so a second Silence or ToolTimeout cannot fire there.

## 6. Notification rule

1. **Which rows request.** `Notify` is requested only by these rows: T05 (`answerPrompt`); T13c, T14c, T18, T24, T25 (`stuck`); T15, T40, T46, T51b (`needsPermission`); T17, T19, T20, T21, T30 (only with its guard), T34, T36, T39, T51, T51c (`waitingForMe`); T28a, T28c, T28d (`failed`).
2. **Re-scans.** A **running→** row (T04, T04b, T37, T38, T39b, T41, T42, T43, T47c, T48, T49b, T50, T51e, T51f) requests nothing itself; the request of the second row applies (T04b reaches T15, so a permission request in Starting notifies `needsPermission`). A T33 re-scan likewise takes the request of the row it finds: a late `turnStopped` in degraded Running reaches T17 and notifies `waitingForMe`; a late `permissionRequested` reaches T15 or T46 and notifies `needsPermission`. T33's own `sessionStarted` branch never notifies.
3. **Drop rule.** A request is dropped when the state after the step equals the state before it, except for **T05** (the card stays Starting, and the user must answer a dialog in the terminal) and **T40** (a new permission request). The only other same-state case in the list is T18 reached through T51e (`rate_limit` while already Stuck), which is dropped.
4. **Never** on T03, T06, T06b, T33's `sessionStarted` branch, or any row not listed in item 1 (the user just started the card, or nothing new needs them). In particular `stopped` never notifies (T28e, T29): Switchyard caused the end.
5. The core then applies the per-kind switch from `Settings.notifications` (`commands.md` §3).

## 7. Derived status and notices

`status()` returns `SessionStatus` (`commands.md` §3): `state`; `since`; `toolInFlight` (`{toolName, since: in_flight_since}` of the newest entry when `in_flight` is non-empty); `stuckReason`; `mode`; `lastSignalAt` (= `last_signal_at`); `stopRequestedBy`; `exit` (set by T28, T28a, T28b, T28c, T28d, T28e and T29; so non-null in every exited state after a launch); `backgroundTasks` (= `background_tasks` while the state is `running`, else 0). `since` changes only when `state` changes.

`notices()` returns the machine-owned notices in this order of kinds: `answerPromptInTerminal` (added by T05), `degradedMode` (T06, T06b), `permissionDenied` (T16; only the latest is kept), `turnError` (T19). Removal: `answerPromptInTerminal` and `degradedMode` by rmStart (T02, T03, T04, T04b, T28, T28a, T28b, T28c, T28d, T28e, T29, T33); `permissionDenied` and `turnError` by T10, T45, T32 and the `launched` reset (T52, T52b). `StepOutput.notices_changed` is true when the list changed. The core merges these with its own notices (`commands.md` §3, `CardNotice`) into `CardSummary.notices`. Machine notices are not persisted: after `restore` they are empty.

## 8. Required unit tests

Owners and places:

| Items | Owner | Where |
| --- | --- | --- |
| 1 to 3, 6 | test-engineer | `core/crates/state/tests/` (depends on `switchyard-state` only) |
| 4, fixture replay | test-engineer | `core/crates/e2e/tests/replay.rs`: `switchyard-e2e` has `switchyard-agent` and `switchyard-state` as dev-dependencies (`README.md` §2). `switchyard-state` cannot depend on `switchyard-agent`, which depends on it. |
| 5, event-log replay | core-engineer | `core/crates/app/tests/` (needs the store and the machine) |
| Row-level unit tests of the implementation | adapter-engineer | `#[cfg(test)]` in `core/crates/state/src/` |

1. **One test per row**, every row of §5.3 (each ID with its suffix), from synthetic inputs, asserting the new state, the context fields the row names, the effects in order, the disposition, `row` and `via`.
2. **Totality:** for every state, both modes, `restored` true and false, and one representative value of every event, `step` returns without panicking and the result matches the evaluation order of §5.1.
3. **Determinism:** a property test feeds the same random input sequence to two machines and compares the serialised outputs.
4. **Fixture replay**, one test per sequence file, built as follows.

**Replay recipe.** The recordings are incomplete (`docs/spike-report.md` §3, "Fixture limits"), so the test synthesises what is missing and asserts only what the recording can prove: the final state and the ordered list of `Notify` kinds. It uses only the public API of `switchyard-agent` (`adapter.md` §3, §5.6) and `switchyard-state`. It never calls `build_launch` or `poll`, so it writes no file, opens no transcript and starts no process.

1. **Session.** Build a `LaunchRequest` (`adapter.md` §2) with `cli_session_id` = the `body.session_id` of the first hook record, or `00000000-0000-4000-8000-000000000000` if there is none; `kind` = `Resume { prompt: None }` if the table's `resume` is true, else `Fresh { prompt: None }`; `cwd` = a temporary directory; any valid values elsewhere. Build a `LaunchSpec` value directly (`program: "claude"`, empty `args`, `env` and `files_written`, the same `cwd`). Call `ClaudeCodeAdapter::open_session(&req, &spec)`.
2. Feed `launched{resume, initialPrompt, hooksExpected: true}` at `at = 0`, with the values of the table below.
3. **Timeline.** Build one timeline from the sequence's `hook` records (at `t_ms_since_spawn`) and, when the file `statusline/<name>.json` of the same version folder exists, its payloads (at their `t_ms_since_spawn`).
4. Drop hook records whose `hook_event_name` is not registered in production (`InstructionsLoaded`, `MessageDisplay`, `SubagentStop`), as the relay would never deliver them.
5. **Paths.** In every hook and status line body, replace `transcript_path` with `<temporary directory>/replay.jsonl` (never created). The recorded value points into the recording machine's `~/.claude`; it must never be opened.
6. **Transcript pair.** Transcript records carry no spawn-relative time. Add the two records named in the table to the timeline at the stated synthetic time, pair order kept. Each is fed by serialising it to one JSON line and calling `switchyard_agent::claude::parse_transcript_line(&line)` (`adapter.md` §5.6); the returned event goes to `step`. No `transcriptActivity` is fed (it changes no state in these replays).
7. **Order** on equal times: transcript records, then hook records, then status line payloads; each kind in file order.
8. Pass each hook body to `on_hook(body, at)` and each status line body to `on_status_line(body, at)`, and feed every `AdapterOutput::Machine` output to `step` in order; other outputs are ignored. Feed no `timerFired` unless the table says so; its `generation` is the one carried by the `StartTimer` effect for that timer.
9. **Exit.** Let `T` be the `at` of the last input fed so far (timeline item or timer fire), or 0 if only `launched` was fed (`trust`, `failed-endpoint-down`: exit at 1). Feed `processExited{code, signal}` at `T + 1`, with `code` = the `process_exit` record's `exit_code` and `signal` = its `signal`, each `null` when absent. Where the table says "with stop", feed `stopRequested{by: user}` at `T` first.

| Sequence | `resume` | `initialPrompt` | Transcript pair | Final state | Notifications in order |
| --- | --- | --- | --- | --- | --- |
| `sequences/main` | false | true | none | ended | needsPermission, waitingForMe, waitingForMe |
| `sequences/resume` | true | true | none | ended | waitingForMe |
| `sequences/interrupt` | true | true | `transcript/interrupt-and-deny-records.json` items 2 and 3, at last status line time + 1 | ended | needsPermission, waitingForMe |
| `sequences/deny` | true | true | same file, items 4 and 5, at the time of the first status line payload after `PermissionRequest`, − 1 | ended | needsPermission, waitingForMe |
| `sequences/resize` | false | false | none | ended | none |
| `sequences/failed-sigterm`, `failed-sighup` | false | false | none | failed; with stop: ended | failed; with stop: none |
| `sequences/failed-sigkill` | false | false | none | failed | failed |
| `sequences/failed-bad-resume` | true | true | none | failed | failed |
| `sequences/trust`, `failed-endpoint-down` | false | true | none | ended | none. Variant: feed the StartupNotice fire at 10 000 and exit at 10 001: ended, answerPrompt |
| `2.1.326/sequences/main` | false | true | none | ended | waitingForMe, waitingForMe |
| `2.1.326/sequences/interrupt` | true | true | `2.1.326/transcript/interrupt-and-deny-records.json` items 0 and 1, at last status line time + 1 | ended | needsPermission, waitingForMe |
| `2.1.326/sequences/deny` | true | true | same file, items 2 and 3, at the time of the first status line payload after `PermissionRequest`, − 1 | ended | needsPermission, waitingForMe |
| `2.1.326/sequences/resume-adddir` | true | true | none | ended | waitingForMe |

Items are zero-based. A pair is the `tool_result` record then the marker record. If the replay produces a different final state or notification list, the contract or the adapter is wrong: report it, do not edit the expectation.

5. **Event-log replay:** for a card whose whole history happened in one app run (created as a draft, launched, possibly resumed or restarted, no app restart in between), a test replays every `session_events` row of the card (schema.md §5), all its sessions, in `id` order, into `SessionMachine::new_draft(card.created_at, config)` with the `MachineConfig` in force during the run, and checks that the final `status()` equals the persisted `cards.status_json` **with `lastSignalAt` removed from both sides**: `status_json` is rewritten for a signal-only step at most every 15 s (schema.md §4), so its `lastSignalAt` may be older. Every other field is written with the step that changed it and must match exactly. The settings must not change during the recorded run.

6. **The `stopped` state** (issue #26), from synthetic inputs, each asserting the state, `status().exit`, the effects and that no `Notify` is requested:
   - from each live state, `stopRequested{by: appQuit}` then `processExited` (with a code, with a signal, with neither) gives `stopped` (T28e) with `exit.stopRequestedBy = appQuit`; the same with `by: user` gives `ended` (T28);
   - `stopRequested{by: user}`, then `stopRequested{by: appQuit}`, then `processExited` gives `ended`, with `exit.stopRequestedBy = user` (T27); in the other order, `stopped` with `appQuit`;
   - `restore` of each live state, then `processLost`, gives `stopped` (T29) with `exit.sessionEndReason = "appExited"` (or the reason a `SessionEnd` set before), also when a `stopRequested{by: user}` was persisted;
   - `restore` of a `stopped` status behaves as inactive: every input except `launched` is ignored (T53); `launched` with and without `hooksExpected` gives `starting` (T52, T52b) with every machine notice removed and `exit` null;
   - `SessionState::group()` maps every state to the group of `commands.md` §3, `stopped` to `stopped`;
   - a `stopped` status round-trips through `serde_json`, with the state serialised as `"stopped"`.
