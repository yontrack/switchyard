# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 1: foundations. Waiting at Gate 1** for the owner to review the contracts in `docs/contracts/`, starting with README section 9.

## Done

- Phase 0: CLI spike, delivery spike, independent review, Gate 0 approved. Spike rechecked on CLI 2.1.326, `portable-pty` proven.
- Scaffold: Tauri 2 app, Rust core in `core/`, React front end in `ui/`. Builds and opens an empty window.
- CI (`ci.yml`) and security scans (`security.yml`), green on `main`. Dependabot configured.
- Contracts, revision 3, after two independent reviews. The second review found no blocker.
- Fake CLI in `core/crates/fake-cli/` with scenarios in `fixtures/scenarios/`, aligned with the contracts. `npm run e2e` runs its own suite. There is no app end-to-end test yet.

## In progress

Nothing. Stopped at Gate 1.

## Next (Phase 2, after Gate 1 approval)

1. core-engineer first: one commit that creates every crate skeleton of `docs/contracts/README.md` section 2. It is integrated before the others start.
2. Then in parallel, each in a git worktree on a branch, committing there and never pushing: core-engineer (platform, store, app core, PTY, commands), adapter-engineer (state machine, adapters, relay, worktrees), ui-engineer (front end against the mocked core). The orchestrator rebases each branch onto `main`, adds the changelog line, runs the checks and pushes.
3. test-engineer: state machine tests, replay tests and the end-to-end harness in `core/crates/e2e`.
4. Gate 2: `main` green in CI, and the reviewer reports on each area.

## Open questions

For the owner, at Gate 1:

- Confirm the separate `switchyard-relay` binary. It changes Gate 0 decision 4, "the app binary in relay mode". Until confirmed, `CLAUDE.md` and `BUILD_PROMPT.md` still say the app binary.
- Recreating a removed worktree: reuse the old folder path, so resume is likely to work, or always use a new folder. Recommended: reuse. Costly to change once migration 0001 is on `main`.
- Status line chaining reads only file-based managed settings. A status line set by device management would be missed. Recommended: accept for version 1.
- Enable secret scanning, push protection and Dependabot alerts in the repository settings. Still disabled.

Resolved:

- 2026-11-29: every phase is pushed to `main` without asking, with `git push origin HEAD:main` from a worktree branch.
- 2026-11-29: tap `yontrack/homebrew-switchyard` approved and created. `yontrack/switchyard` is public.
- 2026-11-29: delivery workflow approved and run. Package `ghcr.io/yontrack/switchyard/switchyard` is public.
- 2026-11-29: macOS on Intel dropped.
- 2026-11-29: Gate 0 approved, seven decisions, see `docs/decisions.md`.

## Environment recorded

- Claude Code CLI: 2.1.326 (2.1.273 for the first spike), on macOS 26.7.3 (Darwin 25.6.0), arm64.
- Rust 1.100.1 from rustup (Homebrew, keg-only): add `/opt/homebrew/opt/rustup/bin` to `PATH`. Node 23.7.0, npm 10.9.2.
- Organization setting changed by the owner: public packages are allowed in `yontrack`.
- Repository secret: `TAP_PUSH_TOKEN`, a fine-grained token with Contents write on the tap only.
