# Contracts

Status: **draft for Gate 1, revision 3** (after the second independent review), 2026-11-29; amended for issue #26 on 2026-12-05 (§2 `StateGroup`, §6, §7, §11). Only the orchestrator changes a contract after the gate. An engineer who finds one wrong stops and reports it.

| File | Contract | Code owner |
| --- | --- | --- |
| [`commands.md`](commands.md) | UI-to-core command API, shared wire types, error envelope, the `AppCore` API without Tauri | core-engineer (UI consumes) |
| [`events.md`](events.md) | Core-to-UI events, the live-status sequence and the terminal stream | core-engineer (UI consumes) |
| [`schema.md`](schema.md) | SQLite schema, migrations 0001 to 0008, the backup before migrating, ordering and archive rules | core-engineer |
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
| `switchyard-e2e` | app (feature `test-clock`), model; dev-dependencies: agent, state (fixture replay, `state-machine.md` §8) |
| `switchyard-fake-cli` | none |

Only `switchyard` depends on `tauri`. The binaries `switchyard-relay` and `switchyard-fake-cli` are run by path, never linked.

**Type ownership.** Each shared type has one Rust definition, in one crate, and one TypeScript definition, in one contract section. Other crates import it; other contract files reference it by name.

| Types | Rust crate | Contract section |
| --- | --- | --- |
| `EpochMs`, `SessionState`, `StateGroup`, `SignalMode`, `StopRequester`, `StuckReason`, `ExitSummary`, `SessionStatus`, `CardNotice`, `NotificationKind`, `TimerKind`, `MachineEvent`, `MachineEventType` | `switchyard-state` (re-exported by `switchyard-model`) | TS: `commands.md` §3 (`MachineEventType`: `events.md` §3); Rust and alphabet: `state-machine.md` §3, §4 |
| `AgentKind`, `PermissionMode`, `ModelInfo`, `TokenCounts`, `AdapterCapabilities`, `CostEstimate`, `CardSummary`, `CardDetail`, `CardDirectory`, `CardFilter`, `SessionMetadata`, `WorktreeInfo`, `WorktreeStatus`, `Settings`, `SettingsPatch`, `CoreError` and every other request/response type | `switchyard-model` | `commands.md` §2, §3, §4 |
| Event payloads, `TerminalFrame` | `switchyard-model` | `events.md` §3, §4 |
| `ToolInFlight` | `switchyard-state` | `commands.md` §1 (inline types) |
| Every request type (`<Command>Request`, derivable, `commands.md` §1), `TerminalAttachResult`, `NotificationSwitches`, `NotificationSwitchesPatch` and the other inline types named in `commands.md` §1 | `switchyard-model` | `commands.md` §1, §4 |
| `AgentProbe`, `ProbeContext`, `LaunchRequest`, `SettingsLookup`, `LaunchSpec`, `RelayRegistration`, `MetadataUpdate`, `AdapterOutput`, `AdapterNotice`, `SessionEvidence`, `parse_transcript_line` | `switchyard-agent` (internal, never on the wire) | `adapter.md` §2, §5.6 |
| `GitStatus`, `RepoInfo`, `CreateWorktree`, `CreatedWorktree`, `GitWorktree` | `switchyard-worktree` (internal) | `adapter.md` §8 |
| `AppCore`, `AppCoreConfig`, `AgentPolicy`, `ClockSource`, `TestClock`, `EventSink`, `CoreEvent`, `FrameSink`, `FrameSinkClosed`, `SystemNotifier`, `Dialogs`, `PowerControl`, `SystemPower`, `DeliveryCounts` | `switchyard-app` | `commands.md` §5 |

## 3. File ownership in Phase 2

Nobody edits another owner's files. Shared files have one owner; others ask the orchestrator.

| Owner | Files |
| --- | --- |
| core-engineer | `core/src/**`, `core/Cargo.toml`, `core/tauri.conf.json`, `core/capabilities/**`, `core/icons/**`, `core/build.rs`, `core/crates/{app,platform,model,store}/**`; `core/gen/**` is generated by the Tauri build and git-ignored (`.gitignore`): never edited by hand, never committed |
| adapter-engineer | `core/crates/{state,agent,relay,worktree}/**` |
| ui-engineer | `ui/**` except `ui/tests/contract/**` |
| test-engineer | `core/crates/{fake-cli,e2e}/**`, `core/crates/state/tests/**`, `fixtures/scenarios/**`, `fixtures/contract/**`, `ui/tests/contract/**` |
| orchestrator | `docs/**` (contracts included), `CLAUDE.md`, `VERSION`, the root `Cargo.toml`, the root `package.json` and `package-lock.json`, `deny.toml`, `rust-toolchain.toml`, `scripts/**`, `packaging/**`, `.github/**`; `Cargo.lock` at integration (below) |

Rules:
- Unit tests inside a crate's `src/` (`#[cfg(test)]`) belong to the crate's owner. Integration tests under another owner's crate (`core/crates/<x>/tests/`) are written only where the table says so (`state/tests` for the test-engineer).
- **Branches and commits.** Each engineer works in their own git worktree, on their own branch, and commits there in small logical commits, one logical change each, with format, lint, type check and unit tests green before each commit. Engineers never push and never merge.
- **Integration is the orchestrator's.** For each green unit of work the orchestrator rebases the engineer's branch onto `main`, writes the commit message as the change log line (release notes come from the commit messages), runs the local checks, and pushes to `main`. Engineers never edit `VERSION`.
- **Dependencies.** An engineer may add a third-party dependency to the `Cargo.toml` of a crate they own (so `Cargo.lock` changes in their branch) and, for the ui-engineer, to `ui/package.json` (with `ui/package-lock.json`). A version shared by two or more crates goes in `[workspace.dependencies]` of the root `Cargo.toml`, which only the orchestrator edits: the engineer requests it in the return with the exact line and uses a local version until then. Every new dependency must pass `deny.toml` (MIT-compatible licence, crates.io source only), checked with `cargo deny check` before the commit. A `Cargo.lock` conflict during the rebase is resolved by the orchestrator by regenerating it (`cargo update -w`), never by a hand merge.
- **First commit of Phase 2:** the core engineer adds every crate above as an empty skeleton (`Cargo.toml` + `lib.rs`/`main.rs`) that builds, except `fake-cli` (already started by the test engineer). The orchestrator integrates it before the other engineers start. After that, only the owning engineer edits a crate's `Cargo.toml`.

## 4. Platform module

`core/crates/platform` (`adapter.md` §9) is the only place for: app data, log, runtime and worktree paths (all under the data dir, which tests always override); the home and managed-settings directories (read only by the app binary, which passes them in `AppCoreConfig`; tests pass their own); private files and directories; the login-shell PATH and program resolution; the child environment allowlist; the pseudo-terminal (`portable-pty` 0.9 stays behind it so it can be swapped); process-group termination and the Windows job object; exit classification; the command-line length limit; shell quoting and the chained status line shell. No other crate uses `cfg(target_os)` except for tests.

## 5. Mocked core, the Phase 3 flag and the test clock

- The UI talks to the core only through `ui/src/core/api.ts`, one `CoreApi` interface with one method per command in `commands.md` §4 and one subscription per event in `events.md` §3, using the TypeScript types of `commands.md` §3 copied verbatim into `ui/src/core/types.ts`.
- Two implementations: `ui/src/core/tauri.ts` (`invoke`, `listen`, `Channel`) and `ui/src/core/mock/` (in-memory, with seeded boards, a scripted fake session that moves through every state and streams terminal frames, the confirmation errors and worktree removal tokens of `commands.md`, and `liveSeq` on every card).
- **Flag:** the build-time variable `VITE_SWITCHYARD_CORE` = `mock` | `tauri`. It is `mock` by default through Phase 2. Phase 3 wires the real core behind it and flips the default to `tauri` only once the fake-CLI end-to-end scenarios pass. Rust registers its commands regardless.
- **Test clock:** the `test-clock` Cargo feature of `switchyard-app` (`commands.md` §5). Only `switchyard-e2e` enables it; the app package never does, so no release build contains it.
- **Test split:** end-to-end tests run at the Rust level against `AppCore` with the fake CLI, no webview (`fake-cli.md` §7). UI tests run against the mocked core.
- **Contract fixtures:** `fixtures/contract/<TypeName>.json` holds a valid example of each wire type of `commands.md` §2 to §4 and `events.md` §3, §4 (requests, results, events, frames, `CoreError`); a tagged union has one file per variant, `<TypeName>.<kind>.json` (`TerminalFrame.snapshot.json`, `StuckReason.silence.json`). The **test-engineer** writes the files from the contract text, not from code output, in Phase 2, and owns both tests: the Rust test `core/crates/e2e/tests/contract_fixtures.rs` (crate `switchyard-e2e`, which depends on `switchyard-model`) deserialises each file into its `switchyard-model` type, re-serialises it, and compares the JSON values; the UI test in `ui/tests/contract/` type-checks the same files against `types.ts` and checks the mock core returns values of the same shape. A failure means the code or the fixture disagrees with the contract: report it, do not edit the fixture to match the code. This catches drift between the two halves without them talking.

## 6. Logging

- `tracing` in Rust, to a file in `<data dir>/logs` (`platform::paths`), rotated at 5 MB, 5 files kept. The UI logs through a core command only if needed (none in version 1).
- **Never logged:** prompts and draft prompts, card titles, flag messages, note bodies (card and space notes), generated note titles and one-shot run output, terminal bytes, hook bodies, status line bodies, transcript records or any field of them, tool inputs and outputs, `last_assistant_message`, permission denial reasons, launch argv, environment values, tokens (hook tokens and worktree confirmation tokens), settings file contents, the user's status line command.
- Allowed: IDs (card, session, launch), event and state names, row IDs, timer kinds, exit codes and signals, durations, byte counts, error codes, CLI version, git exit codes and the first stderr line of git (it names paths and branches, not content).
- `CoreError.message` follows the same rules.

## 7. Traceability: `BUILD_PROMPT.md` section 2

| Requirement | Covered by |
| --- | --- |
| Create, rename, reorder, archive boards (spaces in the UI), cards | commands §4.2, §4.4; schema §3, §3g (`boards`, `cards`), §4 |
| A space's fixed columns, one per state group, cards by creation order (issue #26; replaces user columns and dragging cards) | commands §3 (`StateGroup`, card order); `BoardView` |
| Move between boards | `card_move` (commands §4.4) |
| Archive all ended cards of a space (issue #26) | `cards_archive` (commands §4.4) |
| Flags with an optional message and recent messages (issue #26) | `CardSummary.flagged`, `flagMessage`, `card_set_flag`, `flag_messages_list`, `flag_message_remove` (commands §4.16); schema §3g |
| Favourite cards, with a star on the card and a Favourites view | `CardSummary.favourite`, `CardFilter.favourite`, `card_set_favourite` (commands §4.18), `builtin:favourites`; schema §3j |
| Notes on a space, ordered by dragging, turned into a Draft card titled by a one-shot Haiku run; a card note can move to its space (2026-12-17) | `BoardNote`, `board_notes_list`, `board_note_create`, `board_note_update`, `board_note_delete`, `board_note_move`, `board_note_start`, `card_note_move_to_board` (commands §4.19, §4.17); schema §3k; adapter §5.10 |
| Notes on a card, editable at any time, never sent to the agent (issue #32) | `CardNote`, `CardSummary.noteCount`, `card_notes_list`, `card_note_create`, `card_note_update`, `card_note_delete` (commands §4.17); schema §3i |
| Tags with name and colour; several tags and one colour per card | commands §4.5, `card_set_tags`, `card_set_color`; schema `tags`, `card_tags`, `cards.color` |
| Card face: title, badge, agent, model, tags, elapsed time | `CardSummary` (`title`, `status`, `agent`, `model`, `resolvedModel`, `tagIds`, `status.since`, `sessionStartedAt`, `status.lastSignalAt`, `status.toolInFlight`) |
| Filter and search by text, tag, state, model, repository | `CardFilter`, `cards_search` |
| Sidebar: boards with counts, views with highlighted Needs me count, New board; collapsible to an icon rail (issue #26) | `Board.cardCount`, `View.count`, `View.highlight`, `board_create`, `views_list`, `Settings.panelCollapsed` |
| Board: title, tag filters, search, New card, columns side by side; Full or Reduced card face (issue #26) | `board_get` (`BoardView`), `cards_search`, `card_create`, `Settings.cardDetail` |
| Drawer: title, badge, model, start time, estimated cost, repositories with worktrees, live terminal | `card_get` (`CardDetail.directories[].worktree`), `session_metadata`, `terminal_attach` |
| Drawer resizable and full window; dark theme | UI only; no contract needed |
| Draft state with no process, prompt refined freely | state `draft`; `card_update` `draftPrompt`; schema `cards.draft_prompt` |
| Start launches the CLI in a PTY with directory, model, draft prompt | `session_start`; adapter §5.3; state T01 |
| Live terminal: keyboard, scrollback, resize, copy, paste | `terminal_attach`, `session_write`, `session_resize`; events §4 |
| Several cards at once; closing the view never stops the session | one session task per card (adapter §3); `terminal_detach`; events §4 rule 3 |
| Quit stops processes after confirmation; resume by ID on relaunch | `app_quit`, `sy:quit-requested`, `session_resume`, resumable/restartable (commands §4.7); adapter §6; state T27, T28, T29, T52 |
| State Draft | state T01, T53 |
| State Starting, with the "answer the prompt in the terminal" timeout | T01, T01b, T52, T52b, and every row of state-machine §5.3.3 (T02, T03, T04, T04b, T05, T06, T06b, T07); notice `answerPromptInTerminal`, notification `answerPrompt` |
| State Running | every row of state-machine §5.3.4 (T10, T11, T12, T13, T13c, T13b, T14, T14c, T15, T16, T17, T18, T19, T20, T21, T22, T23, T23b, T32, T32b, T24, T25, T30, T34), T31, T45 |
| State Needs permission and its exit signals | T15, T46, T51b, and every row of state-machine §5.3.5 (T35, T35b, T36, T37, T38, T39, T40, T41, T42, T43, T44, T44b, T44c) |
| State Waiting for me (Stop, transcript interrupt or denial) | T17, T19, T20, T21, T30, T34, T36, T39, and every row of state-machine §5.3.6 (T45, T46, T47, T47b, T31) |
| State Stuck (silence, tool timeout, repeated failures, rate limit) | T13c, T14c, T18, T24, T25, and every row of state-machine §5.3.7 (T51, T51b, T51c, T51e, T49, T49b, T50, T48, T48b, T48c) |
| State Failed | T28a, T28c, T28d |
| State Ended (session end, clean exit, the user's stop) | T28, T28b |
| State Stopped (app quit, or the process lost in a crash; issue #26) | T28e, T29 |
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
| Built-in views Needs me, Working, Stopped, Recently ended, Drafts, Flagged (issue #26; replaces All running), Favourites (2026-12-17) | commands §3 built-in views table, `views_list`, `view_cards` |
| One space filter shared by every view, remembered (issue #26) | `view_cards.boardIds`, `Settings.viewSpaceFilter` |
| Custom views | Removed by issue #26 (owner's decision, 2026-12-05) |
| Adapter interface | adapter §2, §3 |
| Claude Code adapter complete; Generic terminal adapter on process and terminal activity | adapter §5; adapter §7; state activity-mode rows T07, T30, T31, T34 |

## 8. Self-check performed

A script (kept out of the repository) parses the six files and checks:

- **Rows:** every row ID referenced anywhere (contracts and `fixtures/scenarios/*.json` `rows`) is defined in `state-machine.md` §5.3; IDs retired in revision 2 appear nowhere.
- **Coverage:** every defined row is listed by at least one required scenario in `fake-cli.md` §5 or in its unit-test-only list.
- **Alphabet:** the event names of `state-machine.md` §4 equal `MachineEventType` in `events.md` §3, and every event name used in a table row is in the alphabet or a defined group.
- **Determinism:** each row is expanded into (state, mode, event, guard) tuples, groups and `*` included; no two rows share a tuple. Overlaps between rows with different guards are resolved by the evaluation order of `state-machine.md` §5.1 (global rows first, then table order) and are listed for review.
- **Types:** each shared type name of §2 has exactly one TypeScript definition (`interface X`/`type X =`) and at most one Rust definition (`pub struct X`/`pub enum X`) across the contracts, in the file the table names.
- **Notifications:** a re-implementation of the machine replays every sequence of `state-machine.md` §8 (rule N with the T05 and T40 exemptions) and must give the table's final state and notification list, the StartupNotice variant included.
- **Parser constraints:** every line of `state-machine.md` that starts with `| T` is a row; the §5 table of `fake-cli.md` and its "Unit-test only" line keep the shape `core/crates/fake-cli/tests/scenarios.rs` reads, and that test passes.
- State wire names are identical in `commands.md`, the latest `cards.state` `CHECK` constraint of `schema.md` (§3g since issue #26) and `state-machine.md`; every settings field has a default and a range; every timer the machine uses is backed by a setting.

## 9. Decisions to review first at Gate 1

**Approved by the owner at Gate 1 on 2026-11-29.** The list below is kept as a record; items 10, 28 and 30 carry the owner's three Gate 1 decisions.

**The relay is a separate binary, decided at Gate 1 (2026-11-29).** Item 10 replaces Gate 0 decision 4, "Every hook goes through a relay: the app binary in relay mode" (`docs/decisions.md`, "Gate 0 approved, with seven decisions"). The relay is the separate `switchyard-relay` binary (`adapter.md` §4), for start-up cost, the Windows console subsystem and testability.

**Decided by the orchestrator after the first review** (recorded in `docs/decisions.md`, 2026-11-29; listed so the owner sees them):

1. **Worktrees under the app data dir** (`<data>/worktrees/<repo slug>-<hash>/<branch slug>`); no Switchyard write in the user's repository (adapter §8). Trust of such folders: checked in the Phase 3 manual run.
2. **No dead cards:** a Claude card whose launch never produced session evidence restarts fresh with a new session ID; a card with evidence resumes (commands §4.7).
3. **Model on resume:** `--model` only when the card has one; a deliberate deviation from `BUILD_PROMPT.md` §3 (adapter §6).
4. **Repeated tool failures:** Stuck after 5 consecutive failures in one turn, setting `toolFailureThreshold` 2 to 20 (state T13c, T14c).
5. **Subagent permission requests** count as Needs permission (unverified; T15).
6. **Degraded mode** takes `transcript_path` from the status line (adapter §5.6). The docs say `disableAllHooks` also disables the status line, so in that case the card runs on terminal activity only.
7. **Silence** is reset by any CLI signal (hook, status line, new transcript line), never by terminal output (state rule B1, TM).
8. **End-to-end tests without the webview**, against `AppCore` with its own data dir, a test clock and an agent guard (commands §5, fake-cli §7).
9. **Shared files** are integrated by the orchestrator (§3).

**Decided by the orchestrator after the second review:** the **Phase 2 workflow**: each engineer commits on their own branch in their own worktree and never pushes; the orchestrator rebases, adds the changelog line, runs the checks and pushes; engineers may add dependencies to their own crates (`deny.toml` applies), shared versions go through the orchestrator (§3).

**Made in revision 2, for the owner to confirm:**

10. **The hook relay is a separate small binary** (`switchyard-relay`), shipped next to the app, not a mode of the Tauri binary: the app binary loads WebKit before `main`, and every synchronous hook pays its start-up (adapter §4). Its timing is measured in Phase 3 against a budget. **Decided at Gate 1 (2026-11-29).**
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

**Made in revision 3, for the owner to confirm:**

27. **A hook other than `SessionEnd` is session evidence** (a lost `SessionStart` still makes the card resumable); `SessionEnd` is not, because a refused `--resume` sends it (commands §4.7).
28. **A removed worktree makes the card restart-only until it is recreated;** recreation re-adds it on the kept branch at the same folder path and revives the same `worktrees` row, so the session's directories are unchanged and resume is expected to work (unverified until the Phase 3 manual run). An occupied folder gives `worktreePathOccupied`, a deleted branch `branchNotFound` unless the user asks to recreate it at its recorded base (commands §4.7, §4.9, adapter §6, §8). **Decided at Gate 1 (2026-11-29),** replacing "re-add at a new folder and repoint the session".
29. **Late hooks in degraded mode notify** according to the row they reach (a late `Stop` notifies Waiting for me, a late permission request notifies Needs permission), and any late hook clears the start-up notices (state T33, §6).
30. **Status line chaining reads only file-based managed settings,** not MDM, registry or server-managed ones (adapter §5.7), and the project-local file at the repository root, as the CLI docs now describe. **Decided at Gate 1 (2026-11-29)** for version 1.

## 10. Errata after the crate skeletons (2026-11-29)

Rulings by the orchestrator on points the skeleton work found. They override the text above where they differ.

1. `CoreError.details` is `Option<Box<ErrorDetails>>` in Rust. The wire form is unchanged.
2. `DataDir::resolve`, `home_dir` and `managed_settings_dir` return a `Result`, because the per-user directory can be missing.
3. `PtySize` is defined once, in `switchyard-platform` (`platform::pty::PtySize`). `switchyard-agent` re-exports it and does not define its own.
4. `CoreEvent` derives `Serialize` only. It is an untagged union that is never read back.
5. `switchyard-e2e` enables `test-clock` on `switchyard-app`, so any `--workspace` build compiles the test clock. The app is always built for release with `-p switchyard` (which `tauri build` does), never with `--workspace`.
6. The end-to-end harness finds `switchyard-fake-cli` and `switchyard-relay` as `fake-cli.md` section 7 says: `SWITCHYARD_E2E_BIN_DIR`, else the target directory. `cargo test --workspace` builds both.
7. The skeleton's `[lints.cargo]` allow-table in each crate is temporary. The crate's owner deletes it once the crate has real code.
8. `bundle.externalBin` for `switchyard-relay` is not set yet. Phase 3 adds it, with the step that copies the built relay to `core/binaries/switchyard-relay-<target triple>`.
9. The UI contract test is `ui/src/core/contract.test.ts`, not `ui/tests/contract/`. A fixture file is an array of `{name, value}` cases. `fixtures/contract/invalid/` holds cases that must be rejected.
10. `NotificationSwitchesPatch` has no `null` on the wire: a switch is absent or a boolean.
11. Counts, positions, sequence numbers and epoch times are integers. Money and percentages are `f64`.
12. `exit` is always present for a card in `ended` or `failed`, also after `processLost`.
13. Unknown fields are rejected in requests and in the patch objects nested in them.
14. `branchNotFound` and `worktreePathOccupied` carry `details: { kind: "directory", directoryId }`, so the UI knows which directory is blocked without probing. `session_start` on a restart does the same.
15. `CancelTimer` carries the slot's generation after the increment. The timer rule TM is skipped while the machine is `restored`.
16. A `Stop` hook with a non-empty `agent_id` is a subagent's and maps to `otherHook`, not `turnStopped`. Untested against the real CLI.
17. The card's model comes from the status line and `SessionStart`. The model ID in transcript `assistant` records fills it only when neither has given one.
18. `RelayServer::start(registry, sink, clock)` calls the sink before answering 204, so order per card holds. It exposes `local_addr`, `rejected_total`, `counts_for(card)` and `shutdown`. The chained status line command gets 5 s. The relay exits 0 on bad arguments, with one line on stderr.
19. `AppCore::open` creates the database file with mode 0600 through the platform module before the store opens it, creates the runtime directory with mode 0700 before `build_launch`, and trims names with Rust's `trim` before writing. The store never reads a clock or creates IDs.
20. `worktree_list` for a card returns the worktrees the card created and those its directories point at. A move into an archived column, or of an archived card, is `notFound`. A move into an archived board is `notFound` too, checked by the core.
21. On Windows the status line command runs through `cmd /C`. Windows-only environment variables pass on Windows only, and `LC_*` on Unix only.
22. `ErrorDetails::Confirmation` must not print its token in `Debug` output. The core-engineer gives it a hand-written `Debug`.
23. `status.since` changes only when the state after a step differs from the state before it. A running-arrow row that ends back in the state it started from (for example stuck to stuck through T48 then T14c, or T51e then T18) keeps `since`. Every such case drops its notification, not only T18 through T51e as `state-machine.md` section 6 says.
24. On `session_resume`, `initialPrompt` is true when a resume prompt is given and false otherwise. The card's machine is reused across launches, so a resume starts at T52, not T01.
25. `WorktreeError` has `BranchNotFound`. `create` with `existing_branch` returns it when the branch is gone. The core maps it to `branchNotFound` and `PathTaken` to `worktreePathOccupied`. `GitWorktreeOps` is built with `GitWorktreeOps::new(parent_env, path_env)`.
26. A worktree registration that git lists but whose folder is missing is stale, whether git marks it `prunable` or only `locked`. Clearing a locked one fails in git and gives `gitFailed`.
27. `ProbeContext` carries the allowlisted base environment as well as `path_env`, and the probe runs `--version` with it. A child with `PATH` only may not start on Windows.
28. Test harnesses find `switchyard-fake-cli` and `switchyard-relay` through `SWITCHYARD_E2E_BIN_DIR`, else by walking up from the test executable to the nearest directory that holds the binary.
29. The fake CLI creates its transcript file, empty, at start-up, as the real CLI's file exists long before the first prompt. The scenario `resume` covers rows T52, T03 and T45, because the chain resumes without a prompt.
30. macOS on Apple silicon is the only target (owner's decision, 2026-11-29). Every Windows and Linux statement in these contracts is suspended: no engineer writes, lints or tests code for them. A path that is not macOS may return a clear "unsupported platform" error.
31. `ErrorDetails` has a fifth variant, `{ kind: "directory", directoryId }`, used by errata 14. Adapters and the worktree layer are injected through `AppCore::open_with(config, AppDeps)`. `AppDeps.worktrees` is optional and defaults to `GitWorktreeOps` built from the configured environment.
32. `cards_search` and view filters reject a text over 1,000 characters and a list over 1,000 entries. An empty list means no constraint. `agents_list` reports the Generic agent as always available, since its command is checked at launch.
33. (Resolved by item 46.) Open for Phase 4: no command lists archived columns, so the UI can restore archived boards and cards but not columns. `board_get` gets an `includeArchived` option then. Until then `card_unarchive` on a card whose board is archived is not offered by the UI.
34. A card's cost is the sum over its distinct CLI sessions and comes from card reads. `sy:session-metadata` carries only the current session's figure, so the UI re-reads the card, throttled, after a metadata event.
35. End-to-end harness rules, as built: a step that an expectation checks follows its predecessor by at least 350 ms, or 1150 ms when the check is "no notification". State and notice checks get 4 s of slack beyond `withinMs` on a loaded machine, so the suite does not enforce the one-second badge budget; the Phase 3 manual run does. An `afterStep` on an `output` step waits for the terminal view to show output. A scenario may take up to 90 s.
36. The core persists `StepOutput.row` only. The `via` rows of a step are recovered by replaying the session's event log through the machine, which the end-to-end suite does and checks against the log.
37. `session_write` returns `invalidState` when the process is not reading its input (the 1 MiB input queue is full) and while a start is still in progress. `session_stop` during a start returns `invalidState` too. A card whose start is in progress counts as live.
38. `AppCore::open` returns `storage` when another instance holds the data directory. The app then prints a message and exits with code 1. Focusing the first window is not implemented.
39. The `cliVersionUntested` notice is also raised when the version cannot be read, with `found: "unknown"`.
40. A session's exit removes only the launch's runtime directory. It never touches the working directory.
41. Verified with the real CLI 2.1.326 (`docs/phase3-real-cli-check.md`): exec-form hooks, the relay budget, `--add-dir` with two directories, `--` before a prompt starting with `-`, trust in app-created worktrees, `--resume` from a worktree recreated at the same path, and the project settings lookup for status line chaining.
42. The CLI shows one trust dialog per additional directory, on every launch and resume, and its default answer is "No, exit": Enter alone ends the CLI with code 1. No hook fires until every dialog is answered. The `answerPromptInTerminal` notice must say that the terminal needs an answer and that the default choice exits.
43. A status line payload can arrive 20 to 40 ms after `PermissionRequest`, which the 50 ms guard of row T35b covers. An approval key sent within a few milliseconds of the request is not read by the CLI.
44. Quit paths on macOS: Cmd-Q, the app menu's Quit item and the window's close button go through the quit confirmation. The Dock's Quit and a log-out or shutdown cannot be intercepted with the current framework: the app exits without asking, after stopping the live sessions as `appQuit`.
45. `ExitSummary` has `reachedSessionStart: boolean` (state-machine.md section 5.3, exit record): false when the launch exited while still `starting` with no hook, status line or transcript signal, typically after the trust question was answered "No"; true otherwise, and for statuses persisted before the field existed. The UI explains a failed or ended card with it, not with a heuristic. A launch record read from the history derives it from `session_start_at`, which is narrower than the card status.
46. Errata 33 resolved. `BoardGetRequest` has `includeArchived?: boolean` (default false): `BoardView.columns` then also holds the archived columns after the active ones, newest archive first, with no cards and `cardCount` 0; `column_unarchive` appends the column last among the active ones and does not restore archived cards; `card_unarchive` returns `invalidState` while the card's board is archived.
47. Issue #25: `turnStopped` carries `backgroundTasks` (`adapter.md` §5.5), and `SessionStatus` carries `backgroundTasks` (0 outside `running`; statuses persisted before it read as 0). A `Stop` with background tasks in flight (subagents, workflows, shells) keeps the card running without a notification (T17b, reached from needs permission, waiting for me and stuck through T39b, T47c and T51f; a dialog raised by a background agent stays up, T39c). The event log allows the `backgroundTasks` key.

## 11. Issue #26: spaces with fixed state columns (2026-12-05)

Decided with the owner in issue #26 and recorded in `docs/decisions.md`. It overrides the text above where they differ:

- Errata 33 and 46 no longer apply: there are no columns, so no archived columns, and `BoardGetRequest.includeArchived` is removed. `card_unarchive` still returns `invalidState` while the card's board is archived.
- Errata 20: "a move into an archived column" no longer applies; a move of an archived card, or into an archived board, is still `notFound`.
- Positions now exist only for boards and board repositories; cards are ordered by creation (`commands.md` §3, `schema.md` §4).
- Item 22 of §9: All running is replaced by the six built-in views of `commands.md` §3; Recently ended now holds `ended` cards only (failed cards are in Needs me, stopped ones in Stopped); boards are archived, never deleted.
- The UI calls a board a **space**; every identifier keeps `board` (`commands.md` §1).
