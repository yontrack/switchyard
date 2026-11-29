# Changelog

All notable changes to Switchyard are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [semantic versioning](https://semver.org/).

## [Unreleased]

### Added

- UI: the Archived dialog lists and restores archived columns, and the "failed before it started" explanation follows the exit summary, so it survives an app restart and shows on the card face.
- `ExitSummary.reachedSessionStart` tells the UI that a launch exited before it started, typically because the trust question was answered "No".
- `board_get` takes `includeArchived` and lists archived columns, which can be restored with `column_unarchive`.
- Release pipeline: a tag `vX.Y.Z` builds the release app, signs it (ad hoc, or Developer ID and notarization when the secrets exist), bottles it for Apple silicon, uploads the bottle to GitHub Packages, updates the Homebrew tap, then installs it with brew on clean macOS 15 and 26 runners and launches it. A manual dry run does everything except publish.
- `README.md`: install, first launch, upgrade, uninstall, data location, privacy and known limits.
- UI: the New card dialog takes the working directory (prefilled per board, checked for missing folders and non-git paths). The drawer shows "Set working directory" and explains a disabled Start, directories show as locked after launch, and Settings and empty boards say where repositories are set.
- UI: the card says plainly when its session waits for an answer in the terminal (usually a folder trust question, once per additional directory), warns that the default choice exits, offers Go to terminal, and explains a session that failed before it started.
- UI: saved views (create from the filter row, edit, reorder, delete, shown as a list or as a board by state) with live counts and totals; a settings screen for every setting, with range validation; session cost and token details with their sources.
- Tests of the Tauri wrapper through its real IPC path on Tauri's mock runtime (commands, fixtures, error envelope, events, terminal channel, a full session, the quit flow), and of the real binary's start-up.
- Phase 3 manual check with the real CLI 2.1.326: a gated harness (`core/crates/e2e/examples/real_cli_check.rs`, never run by tests or CI) and `docs/phase3-real-cli-check.md`. Hooks, resume, worktrees and the relay timing hold; `--add-dir` folders raise a trust dialog on every launch.
- The app bundle embeds `switchyard-relay` (in `Contents/MacOS`), built by `scripts/build-relay.mjs` and signed ad hoc with a verified seal. CI checks the relay and the bundle signature.
- One app instance per data directory, and a cached CLI version probe.
- End-to-end suite (`core/crates/e2e`): every file in `fixtures/scenarios/` runs against a real `AppCore` with the fake CLI as the agent, plus cross-cutting tests. `npm run e2e` runs it.
- UI: an Archived dialog to restore boards and cards, one clear sentence per error code, long-text wrapping, badge colours that meet WCAG AA, and the agent name on every card. The mocked core is asynchronous like the real one.
- `AppCore` is real: all 55 commands, session manager with PTY, screen model, timers and test clock, worktrees with confirmation tokens, quit flow. The Tauri package is a thin wrapper with permissions for exactly those commands. The worktree layer is the real `GitWorktreeOps`.
- UI: a restart blocked by a removed worktree uses the directory named in the error to open the right dialog.
- Adapters launch for real: the fake CLI runs through the Claude Code and Generic adapters, the PTY, the real relay and the state machine in tests. Git worktrees (create, list, status, remove, recreate at the same path) over the git CLI. Relay start-up measured at about 2 ms per hook on macOS arm64.
- Tests written from the contract text: Rust round trip of the contract fixtures, a 388-case state-machine table with property and restore suites, and a replay of the recorded real-CLI sequences.
- Core foundations: platform module (PTY, env, paths, process groups), every wire type and request of the command API, and the SQLite store with versioned migrations.
- Session state machine (79 transitions), Claude Code and Generic adapters, loopback hook relay server and the `switchyard-relay` binary. Not yet wired to a real process.
- UI: a removed worktree is recreated at the same path on its kept branch. A deleted branch asks before it is recreated, and an occupied folder is reported without touching it.
- Shared contract fixtures in `fixtures/contract/`, with a UI test that checks every wire type against `ui/src/core/types.ts`.
- Front end (`ui/`): contract-typed core client with mocked and Tauri implementations, boards, columns, cards, tags and drag and drop, card drawer with live terminal, built-in cross-board views, and destructive-action confirmations, tested against the mocked core.
- Rust workspace skeleton: every crate of the contracts (platform, state, model, store, agent, worktree, app, relay, e2e) with shared types, traits and workspace dependencies, and no feature logic.
- Fake CLI (`core/crates/fake-cli/`) with 48 scenario files in `fixtures/scenarios/`. `npm run e2e` runs its suite.
- Contracts in `docs/contracts/`: command API, event protocol, database schema, adapter interface, state transition table and fake CLI scenario format.
- Continuous integration: `ci.yml` and `security.yml` workflows, Dependabot configuration and `deny.toml`.
- Project scaffold: Tauri 2 app with a Rust core in `core/` and a React, TypeScript and Vite front end in `ui/`. It builds and opens an empty window. The version lives in the root `Cargo.toml`.
- Phase 0 CLI spike: throwaway harness in `spike/`, recorded hook, status line and transcript fixtures in `fixtures/spike/`, and `docs/spike-report.md`.
- Phase 0 delivery spike: a placeholder app, the manual `spike-delivery` workflow and `docs/spike/delivery.md`. The placeholder installs with brew from `yontrack/homebrew-switchyard`, from a bottle on GitHub Packages.

### Fixed

- Quitting with Cmd-Q or the Quit menu item no longer exits at once with sessions running: it goes through the confirmation, and the window is brought back if hidden. Sessions still live when the process ends by a path that cannot be intercepted (Dock Quit, log-out) are stopped first.
- `npm run tauri` and `npm run relay` find Rust when `cargo` is not on the PATH, as with rustup from Homebrew.
- An unusable data directory makes the app exit with one clear line, not a panic. A missing request argument is `invalidArgument`.
- Session lifecycle: PTY writes and output are bounded and off the session task, stop and quit always end the process, a task panic fails the card cleanly, a whitespace-only prompt is not a prompt, and a session end no longer deletes an empty working directory.
- Types that hold prompts, tokens or terminal content print only ids and lengths in debug output.
- UI defects that the synchronous mocked core hid: stale board reads overwriting a live status, view lists not following state changes, notifications for cards on another board, Start racing the prompt autosave, card cost after a restart, drop position under a filter, start-up event buffering, terminal ack order and sizes.
- The fake CLI creates its transcript file, empty, at start-up, as the real CLI does. The `resume` scenario claims rows T52, T03 and T45.
- A state-machine step that ends in the state it started from keeps the card's "since" time, so a stuck card that passes through a running row no longer shows a fresh time.

### Changed

- `card_unarchive` on a card whose board is archived returns `invalidState`, where it used to unarchive the card into a hidden board.
- New app icon, in the Indigo palette, for the bundle, the sidebar and the page icon. Its source is `docs/design/icon.svg`.
- CodeQL runs on every push. The Rust analysis, the slowest part, runs only when Rust sources, manifests or its configuration changed since the last analysed commit, and always in the weekly run.
- macOS is the only target for now. CI no longer builds on Linux or Windows, and the Rust checks run on macOS.
- macOS on Intel is not supported. Bottles are built for Apple silicon only.
