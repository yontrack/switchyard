# switchyard

Switchyard is a desktop app that manages AI coding sessions as cards on kanban boards. It is a front end for the locally installed Claude Code CLI and never calls a model API itself.

- Full specification: `BUILD_PROMPT.md`. Read the sections your brief points to.
- Current state of the work: `docs/plan.md`. Read it first in any fresh session.
- Decisions made between gates: `docs/decisions.md`.
- Contracts: `docs/contracts/`. Spike findings: `docs/spike-report.md`.

## Stack and layout

- Tauri 2 shell, Rust core, React front end in strict TypeScript, built with Vite.
- xterm.js for terminals, `portable-pty` for pseudo-terminals, SQLite with versioned migrations.
- `core/` holds Rust, `ui/` holds the front end, plus `docs/` and `fixtures/`.
- macOS on Apple silicon is the only target for now. Linux and Windows are not built, linted or tested, by the owner's decision of 2026-11-29.

## Working rules

These rules bind every agent, the orchestrator included.

- **Verify, don't assume.** CLI flags, hook event names and payload fields change between versions. Check each against `claude --help` and https://code.claude.com/docs before building on it. Record the CLI version tested. Do not rely on memory.
- **Contracts first.** Engineers code against `docs/contracts/`. Only the orchestrator changes a contract. If a contract looks wrong, stop and report it instead of working around it.
- **Protect the subscription.** Automated tests use the fake CLI only. The real `claude` binary runs in the Phase 0 spike and in one manual check per gate, nowhere else. At most three subagents run in parallel.
- **Protect the machine.** Never modify files outside this repository, except app data in the standard per-user directory and worktrees the app creates. Switchyard itself never writes under `~/.claude` or to `~/.claude.json`, and every `settings*.json` file stays byte-identical. The CLI that Switchyard launches writes its own transcripts and state there, which is expected. Reading the settings and the session transcript is allowed, read-only. Never edit global or project Claude settings: per-session configuration is injected at launch through CLI flags or environment.
- **Never handle credentials.** The app never reads, stores or transmits Claude credentials or tokens.
- **Keep the platform seam.** Paths, shells and pseudo-terminal handling go through one platform module, so other platforms can be added later. Do not spend time writing or testing Linux or Windows code now.
- **Report honestly.** No stubs presented as finished. Say what is untested or incomplete.
- **Decide and record.** Between gates, make reasonable decisions without asking, and log each in `docs/decisions.md` with its reason. Escalate only a choice that is costly to reverse.
- **Keep state on disk.** `docs/plan.md` always shows the phase, what is done, what is in progress, what is next and the open questions.
- **Keep it local and private.** The hook endpoint binds to loopback or a local socket and requires a per-launch token. Prompts and terminal content stay in the local database and out of the logs.
- **Confirm destructive actions.** Deleting a card that has a session, or removing a worktree, always asks first. A worktree with uncommitted changes needs a second confirmation.
- **Stay in your lane.** Edit only the files your brief says you own.
- **Launch the app only in isolation.** An agent may launch Switchyard only as a debug build in test mode: `SWITCHYARD_TEST_MODE=1`, the fake CLI, and a fresh temporary `SWITCHYARD_DATA_DIR`. Never the real data directory, never the real `claude`. Screenshots come only from the app snapshotting its own web view (the start-up scene's `snapshot`, which needs no Screen Recording permission), never from capturing the screen or other windows, and never drive the desktop with synthetic clicks or keystrokes: set the scene with the seeder and the start-up scene instead. Quit it cleanly with SIGTERM to the PID you launched, never by killing it or by bundle identifier (the owner's app shares it), then delete the temporary directory. `scripts/screenshots.mjs` does all of this. Tests that launch the real app run only when `SWITCHYARD_GUI_TESTS=1` is set, which only CI does.
- **Keep the user docs current.** A change to user-visible behaviour also updates the *Using Switchyard* section of `README.md`, and re-takes the affected screenshots with `node scripts/screenshots.mjs`. Reviewers check for it.

## Toolchain

- Rust comes from rustup, installed with Homebrew and keg-only. Prefix shell commands that need `cargo` or `rustc` with `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
- Node 24 (as in CI) and npm 11 are installed. Use npm, not pnpm or yarn.
- The tested Claude Code CLI version is recorded in `docs/spike-report.md`.

## Architecture invariants

- The session runs the real `claude` binary interactively in a pseudo-terminal. No print mode, no Agent SDK.
- All CLI-specific behaviour sits behind the agent adapter interface.
- One pure, deterministic state machine in the core is the only writer of card state. It is unit-tested from recorded event fixtures.
- State derives from hook events first. The session transcript, the status line payload and process exit are fallbacks. Terminal output is not a state signal.
- Every hook is a command hook that runs `switchyard-relay`, a small separate binary shipped with the app. The app binary is not used, because it loads WebKit before `main`. `disableAllHooks` is never forced off.
- The child environment is built from an allowlist. The model and the additional directories are passed again on every resume.
- Every launched session is tagged with its card ID.
- Model and cost come from the CLI's own data. Cost is always labelled "API-equivalent estimate", never presented as a bill.
- Terminal scrollback is not persisted in version 1.

## Commits and continuous integration

- Trunk-based. Commit small, one logical change per commit, straight to `main`. No long-lived branches. No pull requests apart from automated dependency updates.
- Every commit leaves `main` buildable. Unfinished features hide behind a flag, not on a branch.
- Run format, lint, type check and unit tests locally before each push.
- GitHub Actions validates every push to `main` and every pull request against it: format, lint, type check, unit tests, end-to-end tests with the fake CLI, a build on macOS, and the security scans.
- A red `main` stops the line. Whoever broke it fixes or reverts it before any new work starts.
- Engineers working in parallel may use local worktrees. Each rebases on `main` and pushes after every green unit of work.
- The pipeline stays under ten minutes, with caching.
- Third-party actions are pinned to a commit SHA. Each workflow gets the least permissions it needs.
- There is no `CHANGELOG.md`. Release notes come from Yontrack's change log of the conventional commit messages, so write each commit message as its change log line.

## Security scans

On every push to `main`, on every pull request against it, and on a weekly schedule:

- vulnerability audits of the Rust and npm dependency trees;
- CodeQL static analysis for each of our languages it supports;
- secret scanning on the repository and in CI. Push protection is not required for now, by the owner's decision of 2026-11-29;
- a licence and source check on dependencies.

A high or critical finding fails the pipeline. Never silence a finding without a written reason in `docs/decisions.md`. Check each tool's current language support before choosing it.

## Versioning

- Semantic versioning. Releases up to 0.1.4 were tagged `vX.Y.Z`; from 0.2.0 tags are bare, `X.Y.Z`.
- Nothing is committed to make a release. The `VERSION` file names the line (`0.2`) and changes only to start a new minor or major version. `scripts/version.mjs` computes each build's version from it and the git tags; the manifests keep the placeholder `0.0.0-dev`.
- A release is the owner's GOLD promotion, in Yontrack, of a SILVER build of `main`. Only the owner grants GOLD. The release workflow creates the tag.

## Delivery

- Publish through GitHub Releases, GitHub Packages or GitHub Pages only.
- macOS installs with Homebrew from our own tap, and upgrades with `brew upgrade`.
- A cask in the tap repository installs `Switchyard.app` into `/Applications`, from an archive attached to the GitHub release, by the owner's decision of 2026-12-18. Apple silicon only; Intel Macs are not supported. Until notarization exists, the cask removes the quarantine attribute after installing.
- GOLD triggers a release workflow that publishes the build CI already made, updates the tap and creates the tag and the GitHub release, with no manual step.
- CI proves each release by installing it with brew on a clean macOS runner and launching it.
- Sign ad hoc until Developer ID secrets exist. The workflow switches to Developer ID signing and notarization when they are added.
- Creating the tap repository, or any other repository or package, needs the owner's approval first.
- Homebrew's rules for third-party taps and unsigned apps changed during 2026. Check https://docs.brew.sh before building on any of them.
- Linux and Windows are out of scope for version 1.

## Return format for subagents

End every task with these five parts:

1. Summary
2. Files changed
3. Test output, as run, including failures
4. Deviations from the brief or the contracts
5. Open questions

## Agent skills

### Issue tracker

Issues and specs live as GitHub issues in `yontrack/switchyard`, managed via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five canonical triage roles, with label strings equal to their names. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
