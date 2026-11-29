# Contracts

Status: **draft for Gate 1, revision 2** (after the first independent review), 2026-11-29. Only the orchestrator changes a contract after the gate. An engineer who finds one wrong stops and reports it.

| File | Contract | Code owner |
| --- | --- | --- |
| [`commands.md`](commands.md) | UI-to-core command API, shared wire types, error envelope, the `AppCore` API without Tauri | core-engineer (UI consumes) |
| [`events.md`](events.md) | Core-to-UI events, the live-status sequence and the terminal stream | core-engineer (UI consumes) |
| [`schema.md`](schema.md) | SQLite schema, migration 0001, ordering and archive rules | core-engineer |
| [`adapter.md`](adapter.md) | Agent adapter traits, Claude Code and Generic adapters, hook relay binary, worktrees, platform and PTY rules | adapter-engineer; platform module: core-engineer |
| [`state-machine.md`](state-machine.md) | States, input alphabet, evaluation order, full transition table, replay recipe | adapter-engineer |
| [`fake-cli.md`](fake-cli.md) | Fake CLI, scenario format, required scenarios, end-to-end harness | test-engineer |

Evidence base: `docs/spike-report.md`, `fixtures/spike/**`, `docs/decisions.md`. Every CLI-specific statement is marked observed (with its fixture), docs only, or unverified.

## 1. Tested CLI version range

**Claude Code 2.1.273 to 2.1.326 inclusive**, macOS 26.7.3 arm64. Only those two points were run. The adapter checks `claude --version` at each launch; outside the range the launch proceeds with the `cliVersionUntested` notice (`adapter.md` §5.2). Linux and Windows are untested.

## 2. Crates, dependencies and type ownership

The state machine, the adapters and the whole core build and test without Tauri.

```
Cargo.toml                 workspace: members = ["core", "core/crates/*"] (a new crate directory joins automatically)
core/                      `switchyard` (Tauri app): #[tauri::command] wrappers over AppCore, the Tauri EventSink, main
core/crates/app/           `switchyard-app`: AppCore (commands.md §5), session manager, timers and TestClock, quit flow, notices
core/crates/platform/      `switchyard-platform`: paths, env allowlist, login PATH, PTY, process groups, exit info, command-line limit, shell quoting
core/crates/state/         `switchyard-state`: the pure state machine and the state wire types
core/crates/model/         `switchyard-model`: every other wire DTO of commands.md/events.md, CoreError; re-exports the state types
core/crates/store/         `switchyard-store`: SQLite, migrations/*.sql, queries
core/crates/agent/         `switchyard-agent`: AgentAdapter, Claude Code + Generic, relay server, transcript tailer, ActivityDetector
core/crates/relay/         `switchyard-relay`: the hook relay binary (adapter.md §4)
core/crates/worktree/      `switchyard-worktree`: WorktreeOps over the git CLI
core/crates/fake-cli/      `switchyard-fake-cli`: the fake CLI binary
core/crates/e2e/           `switchyard-e2e`: end-to-end harness and tests (fake-cli.md §7)
```

Dependency graph (an arrow means "depends on"; no cycles):

| Crate | Depends on (workspace crates) |
| --- | --- |
| `switchyard-state` | none (`serde` only) |
| `switchyard-platform` | none |
| `switchyard-model` | state |
| `switchyard-store` | model, state |
| `switchyard-worktree` | platform |
| `switchyard-agent` | state, model, platform |
| `switchyard-relay` | platform |
| `switchyard-app` | state, model, store, agent, worktree, platform |
| `switchyard` (`core/`) | app, model; plus `tauri` |
| `switchyard-e2e` | app (feature `test-clock`), model |
| `switchyard-fake-cli` | none |

Only `switchyard` depends on `tauri`. The binaries `switchyard-relay` and `switchyard-fake-cli` are run by path, never linked.

**Type ownership.** Each shared type has one Rust definition, in one crate, and one TypeScript definition, in one contract section. Other crates import it; other contract files reference it by name.

| Types | Rust crate | Contract section |
| --- | --- | --- |
| `EpochMs`, `SessionState`, `SignalMode`, `StopRequester`, `StuckReason`, `ExitSummary`, `SessionStatus`, `CardNotice`, `NotificationKind`, `TimerKind`, `MachineEvent`, `MachineEventType` | `switchyard-state` (re-exported by `switchyard-model`) | TS: `commands.md` §3 (`MachineEventType`: `events.md` §3); Rust and alphabet: `state-machine.md` §3, §4 |
| `AgentKind`, `PermissionMode`, `ModelInfo`, `TokenCounts`, `AdapterCapabilities`, `CostEstimate`, `CardSummary`, `CardDetail`, `CardDirectory`, `CardFilter`, `SessionMetadata`, `WorktreeInfo`, `WorktreeStatus`, `Settings`, `SettingsPatch`, `CoreError` and every other request/response type | `switchyard-model` | `commands.md` §2, §3, §4 |
| Event payloads, `TerminalFrame` | `switchyard-model` | `events.md` §3, §4 |
| `AgentProbe`, `LaunchRequest`, `LaunchSpec`, `RelayRegistration`, `MetadataUpdate`, `AdapterOutput`, `AdapterNotice`, `SessionEvidence` | `switchyard-agent` (internal, never on the wire) | `adapter.md` §2 |
| `GitStatus`, `RepoInfo`, `CreateWorktree`, `GitWorktree` | `switchyard-worktree` (internal) | `adapter.md` §8 |
| `AppCore`, `AppCoreConfig`, `AgentPolicy`, `ClockSource`, `TestClock`, `EventSink`, `CoreEvent`, `FrameSink` | `switchyard-app` | `commands.md` §5 |

## 3. File ownership in Phase 2

Nobody edits another owner's files. Shared files have one owner; others ask the orchestrator.

| Owner | Files |
| --- | --- |
| core-engineer | `core/src/**`, `core/Cargo.toml`, `core/tauri.conf.json`, `core/capabilities/**`, `core/build.rs`, `core/crates/{app,platform,model,store}/**` |
| adapter-engineer | `core/crates/{state,agent,relay,worktree}/**` |
| ui-engineer | `ui/**` except `ui/tests/contract/**` |
| test-engineer | `core/crates/{fake-cli,e2e}/**`, `core/crates/state/tests/**`, `fixtures/scenarios/**`, `fixtures/contract/**`, `ui/tests/contract/**` |
| orchestrator | `docs/**` (contracts included), `CLAUDE.md`, `CHANGELOG.md`, the root `Cargo.toml` and `Cargo.lock`, the root `package.json` and its lockfile, `.github/**` |

Rules:
- Unit tests inside a crate's `src/` (`#[cfg(test)]`) belong to the crate's owner. Integration tests under another owner's crate (`core/crates/<x>/tests/`) are written only where the table says so (`state/tests` for the test-engineer).
- **Shared files are integrated by the orchestrator.** Engineers do not edit `CHANGELOG.md`: each return includes the changelog line, and the orchestrator commits it with the change. A new workspace dependency or any change to the root `Cargo.toml` or root `package.json` is requested in the return, with the exact line. `Cargo.lock` and lockfiles may change locally while building; the engineer reports it and the orchestrator commits the regenerated lockfile with the change (`cargo update -w` / `npm install` on conflict, never a hand merge).
- **First commit of Phase 2:** the core engineer adds every crate above as an empty skeleton (`Cargo.toml` + `lib.rs`/`main.rs`) that builds, except `fake-cli` (already started by the test engineer). After that, only the owning engineer edits a crate's `Cargo.toml`.

## 4. Platform module

`core/crates/platform` (`adapter.md` §9) is the only place for: app data, log, runtime and worktree paths (all under the data dir, which tests always override); private files and directories; the login-shell PATH and program resolution; the child environment allowlist; the pseudo-terminal (`portable-pty` 0.9 stays behind it so it can be swapped); process-group termination and the Windows job object; exit classification; the command-line length limit; shell quoting and the chained status line shell. No other crate uses `cfg(target_os)` except for tests.

## 5. Mocked core, the Phase 3 flag and the test clock

- The UI talks to the core only through `ui/src/core/api.ts`, one `CoreApi` interface with one method per command in `commands.md` §4 and one subscription per event in `events.md` §3, using the TypeScript types of `commands.md` §3 copied verbatim into `ui/src/core/types.ts`.
- Two implementations: `ui/src/core/tauri.ts` (`invoke`, `listen`, `Channel`) and `ui/src/core/mock/` (in-memory, with seeded boards, a scripted fake session that moves through every state and streams terminal frames, the confirmation errors and worktree removal tokens of `commands.md`, and `liveSeq` on every card).
- **Flag:** the build-time variable `VITE_SWITCHYARD_CORE` = `mock` | `tauri`. It is `mock` by default through Phase 2. Phase 3 wires the real core behind it and flips the default to `tauri` only once the fake-CLI end-to-end scenarios pass. Rust registers its commands regardless.
- **Test clock:** the `test-clock` Cargo feature of `switchyard-app` (`commands.md` §5). Only `switchyard-e2e` enables it; the app package never does, so no release build contains it.
- **Test split:** end-to-end tests run at the Rust level against `AppCore` with the fake CLI, no webview (`fake-cli.md` §7). UI tests run against the mocked core.
- **Contract fixtures:** `fixtures/contract/<TypeName>.json` holds a valid example of each wire type, events and frames included. A Rust test deserialises and re-serialises each into its `switchyard-model` type and compares the JSON. A UI test type-checks the same files against `types.ts` and checks the mock core returns values of the same shape. This catches drift between the two halves without them talking.

## 6. Logging

- `tracing` in Rust, to a file in `<data dir>/logs` (`platform::paths`), rotated at 5 MB, 5 files kept. The UI logs through a core command only if needed (none in version 1).
- **Never logged:** prompts and draft prompts, card titles, terminal bytes, hook bodies, status line bodies, transcript records or any field of them, tool inputs and outputs, `last_assistant_message`, permission denial reasons, launch argv, environment values, tokens (hook tokens and worktree confirmation tokens), settings file contents, the user's status line command.
- Allowed: IDs (card, session, launch), event and state names, row IDs, timer kinds, exit codes and signals, durations, byte counts, error codes, CLI version, git exit codes and the first stderr line of git (it names paths and branches, not content).
- `CoreError.message` follows the same rules.

## 7. Traceability: `BUILD_PROMPT.md` section 2

| Requirement | Covered by |
| --- | --- |
| Create, rename, reorder, archive boards, columns, cards | commands §4.2 to §4.4; schema §3 (`boards`, `columns`, `cards`), §4 |
| Drag cards between columns, move between boards | `card_move` (commands §4.4) |
| Tags with name and colour; several tags and one colour per card | commands §4.5, `card_set_tags`, `card_set_color`; schema `tags`, `card_tags`, `cards.color` |
| Card face: title, badge, agent, model, tags, elapsed time | `CardSummary` (`title`, `status`, `agent`, `model`, `resolvedModel`, `tagIds`, `status.since`, `sessionStartedAt`, `status.lastSignalAt`, `status.toolInFlight`) |
| Filter and search by text, tag, state, model, repository | `CardFilter`, `cards_search` |
| Sidebar: boards with counts, views with highlighted Needs me count, New board | `Board.cardCount`, `View.count`, `View.highlight`, `board_create`, `views_list` |
| Board: title, tag filters, search, New card, columns side by side | `board_get` (`BoardView`), `cards_search`, `card_create` |
| Drawer: title, badge, model, start time, estimated cost, repositories with worktrees, live terminal | `card_get` (`CardDetail.directories[].worktree`), `session_metadata`, `terminal_attach` |
| Drawer resizable and full window; dark theme | UI only; no contract needed |
| Draft state with no process, prompt refined freely | state `draft`; `card_update` `draftPrompt`; schema `cards.draft_prompt` |
| Start launches the CLI in a PTY with directory, model, draft prompt | `session_start`; adapter §5.3; state T01 |
| Live terminal: keyboard, scrollback, resize, copy, paste | `terminal_attach`, `session_write`, `session_resize`; events §4 |
| Several cards at once; closing the view never stops the session | one session task per card (adapter §3); `terminal_detach`; events §4 rule 3 |
| Quit stops processes after confirmation; resume by ID on relaunch | `app_quit`, `sy:quit-requested`, `session_resume`, resumable/restartable (commands §4.7); adapter §6; state T27, T28, T29, T52 |
| State Draft | state T01, T53 |
| State Starting, with the "answer the prompt in the terminal" timeout | T01 to T07, notice `answerPromptInTerminal`, notification `answerPrompt` |
| State Running | T10 to T25, T30, T31, T45 |
| State Needs permission and its exit signals | T15, T35 to T44c |
| State Waiting for me (Stop, transcript interrupt or denial) | T17, T19 to T21, T36, T39, T45 to T47b |
| State Stuck (silence, tool timeout, repeated failures, rate limit) | T13c, T14c, T18, T24, T25, T48 to T51e |
| State Failed | T28a, T28c, T28d |
| State Ended (session end, clean exit, app stop) | T28, T28b, T29 |
| Badge within one second | events §2 |
| Notification on Needs permission, Waiting for me, Stuck, Failed, switchable per state | state §6; `Settings.notifications`; `sy:notification`; `sy:focus-card` |
| Cost details on demand: model, start time, active duration, tokens, cost | `session_metadata` (`SessionMetadata`); adapter §5.6 to §5.8; schema `cost_snapshots` |
| Cost labelled API-equivalent estimate | commands §1; `CostEstimate`; adapter §5.8 |
| Totals per board and per view | `costs_totals` (commands §4.10) |
| Primary and additional directories, possibly different repositories | `CardDirectoryInput`; adapter §5.3 `--add-dir`, §6 |
| In place or new worktree on a new branch | `DirectoryMode`, `worktree_create`; adapter §8 |
| Several cards in different worktrees of one repository | schema `worktrees.path UNIQUE`; adapter §8 location rule |
| Warn when two active cards share a directory without worktrees | notice `sharedWorkingDirectory`; events §3 rule |
| Worktree removal confirmation, second confirmation when dirty | `worktree_remove` token protocol (commands §4.9) |
| Built-in views All running, Needs me, Recently ended | commands §3 built-in views table |
| Custom views from any filter, as a list or a board by state | `view_create`, `ViewDisplay` |
| Adapter interface | adapter §2, §3 |
| Claude Code adapter complete; Generic terminal adapter on process and terminal activity | adapter §5; adapter §7; state activity-mode rows T07, T30, T31, T34 |

## 8. Self-check performed

A script (kept out of the repository) parses the six files and checks:

- **Rows:** every row ID referenced anywhere (contracts and `fixtures/scenarios/*.json` `rows`) is defined in `state-machine.md` §5.3; IDs retired in revision 2 appear nowhere.
- **Coverage:** every defined row is listed by at least one required scenario in `fake-cli.md` §5 or in its unit-test-only list.
- **Alphabet:** the event names of `state-machine.md` §4 equal `MachineEventType` in `events.md` §3, and every event name used in a table row is in the alphabet or a defined group.
- **Determinism:** each row is expanded into (state, mode, event, guard) tuples, groups and `*` included; no two rows share a tuple. Overlaps between rows with different guards are resolved by the evaluation order of `state-machine.md` §5.1 (global rows first, then table order) and are listed for review.
- **Types:** each shared type name of §2 has exactly one TypeScript definition (`interface X`/`type X =`) and at most one Rust definition (`pub struct X`/`pub enum X`) across the contracts, in the file the table names.
- State wire names are identical in `commands.md`, `schema.md` `CHECK` constraints and `state-machine.md`; every settings field has a default and a range; every timer the machine uses is backed by a setting.

## 9. Decisions to review first at Gate 1

**Decided by the orchestrator after the review** (recorded in `docs/decisions.md`, 2026-11-29; listed so the owner sees them):

1. **Worktrees under the app data dir** (`<data>/worktrees/<repo slug>-<hash>/<branch slug>`); no Switchyard write in the user's repository (adapter §8). Trust of such folders: checked in the Phase 3 manual run.
2. **No dead cards:** a Claude card whose launch never produced session evidence restarts fresh with a new session ID; a card with evidence resumes (commands §4.7).
3. **Model on resume:** `--model` only when the card has one; a deliberate deviation from `BUILD_PROMPT.md` §3 (adapter §6).
4. **Repeated tool failures:** Stuck after 5 consecutive failures in one turn, setting `toolFailureThreshold` 2 to 20 (state T13c, T14c).
5. **Subagent permission requests** count as Needs permission (unverified; T15).
6. **Degraded mode** takes `transcript_path` from the status line (adapter §5.6). The docs say `disableAllHooks` also disables the status line, so in that case the card runs on terminal activity only.
7. **Silence** is reset by any CLI signal (hook, status line, new transcript line), never by terminal output (state rule B1, TM).
8. **End-to-end tests without the webview**, against `AppCore` with its own data dir, a test clock and an agent guard (commands §5, fake-cli §7).
9. **Shared files** are integrated by the orchestrator (§3).

**Made in this revision, for the owner to confirm:**

10. **The hook relay is a separate small binary** (`switchyard-relay`), shipped next to the app, not a mode of the Tauri binary: the app binary loads WebKit before `main`, and every synchronous hook pays its start-up (adapter §4). Its timing is measured in Phase 3 against a budget.
11. **Live status comes from memory with a per-card `liveSeq`**, so a read never shows an older state than an event already applied (events §2).
12. **Worktree removal uses single-use confirmation tokens**, so the core enforces both prompts (commands §4.9).
13. **Notification clicks on the desktop** are inferred from the window gaining focus within 60 s of a notification, because the Tauri plugin reports actions on mobile only (events `sy:focus-card`, unverified).

**Unchanged from the first draft, still for the owner:**

14. **An untested CLI version warns but does not block** the launch (adapter §5.2).
15. **Starting timers:** "answer the prompt in the terminal" after 10 s; degraded mode after 60 s, which follows the terminal activity until a hook arrives (state T05, T06, T06b, T33).
16. **A 50 ms guard** on the status-line exit from Needs permission (T35).
17. **Waiting for me is left only by a prompt or a permission request**; tool hooks after `Stop` are ignored (T47).
18. **StopFailure (docs only):** `rate_limit` → Stuck; any other error → Waiting for me with a `turnError` notice (T18, T19).
19. **Directories lock at first launch;** model and permission mode stay editable for the next resume or restart.
20. **Child environment adds proxy and certificate variables** (not spike-tested); `ANTHROPIC_*`, `CLAUDE_CODE_*` and `SWITCHYARD_*` are never passed (adapter §9).
21. **The draft prompt stays on argv** in version 1 (visible in `ps`, spike §1); a 30,000-unit command-line limit on Windows only.
22. **Views:** All running = every live state; Recently ended = Ended or Failed in the last 24 h; tags are global; boards and columns are archived, never deleted.
23. **Terminal transport:** base64 JSON frames over a Tauri channel, an in-memory screen model with 5,000 lines of scrollback for re-attach, a 2 MiB lag limit then a fresh snapshot (events §4).
24. **Activity-mode notifications** fire for Waiting for me only after a run of 30 s or more (T30).
25. **One hook server per app run, one token per launch;** events from an earlier launch are rejected with 401.
26. **`bypassPermissions` is selectable** on a card, never chosen by Switchyard itself.
