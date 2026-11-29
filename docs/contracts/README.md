# Contracts

Status: **draft for Gate 1**, written 2026-11-29. Only the orchestrator changes a contract after the gate. An engineer who finds one wrong stops and reports it.

| File | Contract | Code owner |
| --- | --- | --- |
| [`commands.md`](commands.md) | UI-to-core command API, shared wire types, error envelope | core-engineer (UI consumes) |
| [`events.md`](events.md) | Core-to-UI events and the terminal stream | core-engineer (UI consumes) |
| [`schema.md`](schema.md) | SQLite schema, migration 0001, ordering and archive rules | core-engineer |
| [`adapter.md`](adapter.md) | Agent adapter traits, Claude Code and Generic adapters, hook relay, worktrees, platform and PTY rules | adapter-engineer; platform module: core-engineer |
| [`state-machine.md`](state-machine.md) | States, input alphabet, full transition table | adapter-engineer |
| [`fake-cli.md`](fake-cli.md) | Fake CLI and scenario format, required scenarios | test-engineer |

Evidence base: `docs/spike-report.md`, `fixtures/spike/**`, `docs/decisions.md`. Every CLI-specific statement is marked observed (with its fixture), docs only, or unverified.

## 1. Tested CLI version range

**Claude Code 2.1.273 to 2.1.326 inclusive**, macOS 26.7.3 arm64. Only those two points were run. The adapter checks `claude --version` at each launch; outside the range the launch proceeds with the `cliVersionUntested` notice (`adapter.md` §5.2). Linux and Windows are untested.

## 2. Crates and modules

The state machine and the adapters build and test without Tauri.

```
Cargo.toml                       workspace: members = ["core", "core/crates/*"]
core/                            package `switchyard` (Tauri app): commands, events, session manager, timers, quit flow
core/crates/platform/            `switchyard-platform`: paths, env allowlist, login PATH, PTY, process groups, exit info, shell quoting
core/crates/state/               `switchyard-state`: pure state machine + SessionState, SessionStatus, StuckReason, ExitSummary, CardNotice, NotificationKind, MachineEvent
core/crates/model/               `switchyard-model`: wire DTOs of commands.md/events.md, CoreError; re-exports the state types
core/crates/store/               `switchyard-store`: SQLite, migrations/*.sql, queries
core/crates/agent/               `switchyard-agent`: AgentAdapter, Claude Code + Generic, relay server + relay client, transcript tailer, ActivityDetector
core/crates/worktree/            `switchyard-worktree`: WorktreeOps over the git CLI
core/crates/fake-cli/            `switchyard-fake-cli`: the fake CLI binary
```

Dependency direction (no cycles): `state` ← `model` ← `store`; `platform` ← `agent`, `worktree`; `state` ← `agent`; `core` depends on all except `fake-cli`. `state` depends only on `serde`. Nothing but `core` depends on `tauri`.

## 3. File ownership in Phase 2

Nobody edits another owner's files. Shared files have one owner; others ask the orchestrator.

| Owner | Files |
| --- | --- |
| core-engineer | `core/src/**`, `core/Cargo.toml`, `core/tauri.conf.json`, `core/capabilities/**`, `core/build.rs`, `core/crates/{platform,model,store}/**`, root `Cargo.toml` (members and workspace dependencies) |
| adapter-engineer | `core/crates/{state,agent,worktree}/**` |
| ui-engineer | `ui/**` except `ui/tests/contract/**` |
| test-engineer | `core/crates/fake-cli/**`, `fixtures/scenarios/**`, `fixtures/contract/**`, `ui/tests/contract/**`, `e2e/**`, integration tests in `core/tests/**` and `core/crates/*/tests/**` |
| orchestrator | `docs/contracts/**`, `docs/plan.md`, `docs/decisions.md`, `CLAUDE.md` |

Rules:
- Unit tests inside a crate's `src/` (`#[cfg(test)]`) belong to the crate's owner.
- **First commit of Phase 2:** the core engineer adds every crate above as an empty skeleton (`Cargo.toml` + `lib.rs`/`main.rs`) and the workspace members, before the others start. After that, only the owning engineer edits a crate's `Cargo.toml`.
- `Cargo.lock` and `ui/package-lock.json` change with dependencies; on a rebase conflict, regenerate them with `cargo update -w` / `npm install`, never hand-merge.
- `core/src/main.rs` (core-engineer) calls `switchyard_agent::relay_client::run` when `argv[1] == "relay"` (`adapter.md` §4). That line is the only coupling.

## 4. Platform module

`core/crates/platform` (`adapter.md` §9) is the only place for: app data, log and runtime paths; private files and directories; the login-shell PATH and program resolution; the child environment allowlist; the pseudo-terminal (`portable-pty` 0.9 stays behind it so it can be swapped); process-group termination and the Windows job object; exit classification; shell quoting and the chained status line shell. No other crate uses `cfg(target_os)` except for tests.

## 5. Mocked core and the Phase 3 flag

- The UI talks to the core only through `ui/src/core/api.ts`, one `CoreApi` interface with one method per command in `commands.md` §4 and one subscription per event in `events.md` §3, using the TypeScript types of `commands.md` §3 copied verbatim into `ui/src/core/types.ts`.
- Two implementations: `ui/src/core/tauri.ts` (`invoke`, `listen`, `Channel`) and `ui/src/core/mock/` (in-memory, with seeded boards, a scripted fake session that moves through every state and streams terminal frames, and the confirmation errors of `commands.md`).
- **Flag:** the build-time variable `VITE_SWITCHYARD_CORE` = `mock` | `tauri`. It is `mock` by default through Phase 2. Phase 3 wires the real core behind it and flips the default to `tauri` only once the fake-CLI end-to-end scenario passes. Rust registers its commands regardless; nothing on the Rust side is behind a flag except `test-clock` (`fake-cli.md` §3).
- **Contract fixtures:** `fixtures/contract/<TypeName>.json` holds a valid example of each wire type, events and frames included. A Rust test deserialises and re-serialises each into its `switchyard-model` type and compares the JSON. A UI test type-checks the same files against `types.ts` and checks the mock core returns values of the same shape. This catches drift between the two halves without them talking.

## 6. Logging

- `tracing` in Rust, to a file in `platform::paths::app_log_dir()`, rotated at 5 MB, 5 files kept. The UI logs through a core command only if needed (none in version 1).
- **Never logged:** prompts and draft prompts, card titles, terminal bytes, hook bodies, status line bodies, transcript records or any field of them, tool inputs and outputs, `last_assistant_message`, launch argv, environment values, tokens, settings file contents, the user's status line command.
- Allowed: IDs (card, session, launch), event and state names, timer kinds, exit codes and signals, durations, byte counts, error codes, CLI version, git exit codes and the first stderr line of git (it names paths and branches, not content).
- `CoreError.message` follows the same rules.

## 7. Traceability: `BUILD_PROMPT.md` section 2

| Requirement | Covered by |
| --- | --- |
| Create, rename, reorder, archive boards, columns, cards | commands §4.2 to §4.4; schema §3 (`boards`, `columns`, `cards`), §4 |
| Drag cards between columns, move between boards | `card_move` (commands §4.4) |
| Tags with name and colour; several tags and one colour per card | commands §4.5, `card_set_tags`, `card_set_color`; schema `tags`, `card_tags`, `cards.color` |
| Card face: title, badge, agent, model, tags, elapsed time | `CardSummary` (`title`, `status`, `agent`, `model`, `resolvedModel`, `tagIds`, `status.since`, `sessionStartedAt`, `status.lastHookAt`, `status.toolInFlight`) |
| Filter and search by text, tag, state, model, repository | `CardFilter`, `cards_search` |
| Sidebar: boards with counts, views with highlighted Needs me count, New board | `Board.cardCount`, `View.count`, `View.highlight`, `board_create`, `views_list` |
| Board: title, tag filters, search, New card, columns side by side | `board_get` (`BoardView`), `cards_search`, `card_create` |
| Drawer: title, badge, model, start time, estimated cost, repositories with worktrees, live terminal | `card_get` (`CardDetail.directories[].worktree`), `session_metadata`, `terminal_attach` |
| Drawer resizable and full window; dark theme | UI only; no contract needed |
| Draft state with no process, prompt refined freely | state `draft`; `card_update` `draftPrompt`; schema `cards.draft_prompt` |
| Start launches the CLI in a PTY with directory, model, draft prompt | `session_start`; adapter §5.3; state T01 |
| Live terminal: keyboard, scrollback, resize, copy, paste | `terminal_attach`, `session_write`, `session_resize`; events §4 |
| Several cards at once; closing the view never stops the session | one session task per card (adapter §3); `terminal_detach`; events §4 rule 3 |
| Quit stops processes after confirmation; resume by ID on relaunch | `app_quit`, `sy:quit-requested`, `session_resume`; adapter §6; state T27, T28, T29, T52 |
| State Draft | state T01, T53 |
| State Starting, with the "answer the prompt in the terminal" timeout | T01 to T09, notice `answerPromptInTerminal`, notification `answerPrompt` |
| State Running | T10 to T14, T22, T23, T45 |
| State Needs permission and its exit signals | T15, T35 to T44 |
| State Waiting for me (Stop, transcript interrupt or denial) | T17, T20, T21, T36 |
| State Stuck (silence, tool timeout, repeated failures, rate limit) | T13, T14, T18, T24, T25, T48 to T51d |
| State Failed | T28a, T28c |
| State Ended (session end, clean exit, app stop) | T28, T28b, T29 |
| Badge within one second | events §2 |
| Notification on Needs permission, Waiting for me, Stuck, Failed, switchable per state | state §6; `Settings.notifications`; `sy:notification` |
| Cost details on demand: model, start time, active duration, tokens, cost | `session_metadata` (`SessionMetadata`); adapter §5.6 to §5.8; schema `cost_snapshots` |
| Cost labelled API-equivalent estimate | commands §1; `CostEstimate`; adapter §5.8 |
| Totals per board and per view | `costs_totals` (commands §4.10) |
| Primary and additional directories, possibly different repositories | `CardDirectoryInput`; adapter §5.3 `--add-dir`, §6 |
| In place or new worktree on a new branch | `DirectoryMode`, `worktree_create`; adapter §8 |
| Several cards in different worktrees of one repository | schema `worktrees.path UNIQUE`; adapter §8 location rule |
| Warn when two active cards share a directory without worktrees | notice `sharedWorkingDirectory`; events §3 rule |
| Worktree removal confirmation, second confirmation when dirty | `worktree_remove` confirmation table (commands §4.9) |
| Built-in views All running, Needs me, Recently ended | commands §3 built-in views table |
| Custom views from any filter, as a list or a board by state | `view_create`, `ViewDisplay` |
| Adapter interface | adapter §2, §3 |
| Claude Code adapter complete; Generic terminal adapter on process and terminal activity | adapter §5; adapter §7; state Activity mode T30, T31 |

## 8. Self-check performed

- Every type name used in more than one file (`SessionState`, `SessionStatus`, `StuckReason`, `ExitSummary`, `CardNotice`, `NotificationKind`, `StopRequester`, `SignalMode`, `MachineEvent`/`MachineEventType`, `CardSummary`, `CardDetail`, `CardDirectory`, `CardFilter`, `TokenCounts`, `CostEstimate`, `SessionMetadata`, `WorktreeInfo`, `WorktreeStatus`, `AdapterCapabilities`, `PermissionMode`, `AgentKind`, `TerminalFrame`) is defined once (in `commands.md` §3, `events.md` §4 or `state-machine.md` §3 and §4) and referenced elsewhere with the same spelling.
- State wire names are identical in `commands.md`, `schema.md` `CHECK` constraints, `state-machine.md` and `fake-cli.md`.
- Every machine event in `state-machine.md` §4 appears in `MachineEventType` (events.md) and has a producer in `adapter.md` §5.5 to §5.7, §7 or the core.
- Every state-machine row appears in at least one fake-CLI scenario or is stated as unit-test only (`fake-cli.md` §5).
- Every settings field has a default and a range, and every timer the machine uses is backed by a setting or a named constant.

## 9. Decisions to review first at Gate 1

1. **Worktree location inside the repository** (`<repo>/.switchyard/worktrees/…`) with a line added to `.git/info/exclude`. Needs approval because it writes a file in the user's repository; the fallback is stated (adapter §8).
2. **An untested CLI version warns but does not block** the launch (adapter §5.2).
3. **Starting timers:** "answer the prompt in the terminal" after 10 s; degraded mode after 60 s, which switches the card to terminal-activity heuristics until a `SessionStart` arrives (state T05, T06, T33).
4. **A 50 ms guard** on the status-line exit from Needs permission (T35), so a status line already in flight when the dialog appears does not end the state. D4 is otherwise applied as accepted.
5. **Repeated tool failures:** 3 consecutive failures in one turn, counting validation-rejected calls from `PostToolBatch`; a new setting `toolFailureThreshold` (T13, T14).
6. **Waiting for me is left only by a prompt or a permission request**; tool hooks after `Stop` are ignored (T47). Avoids false Running from background work.
7. **StopFailure (docs only):** `rate_limit` → Stuck; any other error → Waiting for me with a `turnError` notice (T18, T19).
8. **A Claude card starts once;** afterwards it resumes. Its directories lock at first launch. Model and permission mode stay editable for the next resume. Generic cards may relaunch.
9. **Child environment adds proxy and certificate variables** (not spike-tested); `ANTHROPIC_*` and `CLAUDE_CODE_*` are never passed (adapter §9).
10. **The draft prompt stays on argv** in version 1 (visible in `ps`, spike §1); a 30,000-character limit on Windows only.
11. **Views:** All running = every live state; Recently ended = Ended or Failed in the last 24 h; tags are global; boards and columns are archived, never deleted.
12. **Terminal transport:** base64 JSON frames over a Tauri channel, an in-memory screen model with 5,000 lines of scrollback for re-attach, a 2 MiB lag limit then a fresh snapshot (events §4).
13. **Activity-mode notifications** (Generic, degraded) fire for Waiting for me only after a run of 30 s or more (T30).
14. **One hook server per app run, one token per launch;** events from an earlier launch are rejected with 401.
15. **`bypassPermissions` is selectable** on a card, never chosen by Switchyard itself.
