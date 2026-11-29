# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 2: parallel build.** Gate 1 was approved on 2026-11-29.

## Done

- Phase 0: CLI spike, delivery spike, independent review, Gate 0 approved. Spike rechecked on CLI 2.1.326, `portable-pty` proven.
- Scaffold: Tauri 2 app, Rust core in `core/`, React front end in `ui/`. Builds and opens an empty window.
- CI (`ci.yml`) and security scans (`security.yml`), green on `main`. Dependabot configured.
- Contracts, revision 3, after two independent reviews. The second review found no blocker.
- Fake CLI in `core/crates/fake-cli/` with scenarios in `fixtures/scenarios/`, aligned with the contracts. `npm run e2e` runs its own suite. There is no app end-to-end test yet.

## In progress

Phase 2, round 2. Each agent works in its own git worktree and commits on its own branch. The orchestrator cherry-picks onto `main`, adds the changelog line, runs the checks (including clippy for the Linux and Windows targets, cargo-deny and gitleaks) and pushes.

- core-engineer: `switchyard-app` (`AppCore`: every command, session manager, timers, terminal channel) and the Tauri wrapper in `core/src`.
- adapter-engineer: adapters wired to the real platform crate, integration tests through the fake CLI and the real relay, `switchyard-worktree`.
- test-engineer: Rust round-trip of `fixtures/contract/`, independent state-machine table tests, replay of the recorded sequences.

Done in Phase 2 so far, all on `main`: crate skeletons; front end against the mocked core (871 tests); shared contract fixtures; platform, model and store crates; state machine (79 rows), adapters, relay server and relay binary.

## Next

1. test-engineer: the end-to-end scenario harness in `core/crates/e2e` against `AppCore`, running every scenario of `fixtures/scenarios/`. `npm run e2e` then runs it.
2. Reviewer reports on each area. Gate 2: `main` green in CI.
3. Phase 3: wire the UI to the core behind `VITE_SWITCHYARD_CORE`, bundle `switchyard-relay` as an external binary, run the scenario with the fake CLI and once by hand with the real CLI.

## Open questions

- **To restore before release 0.1.0:** CodeQL on every push to `main`. It is suspended by the owner to save time and runs weekly and on manual dispatch only. Remove the two `if: github.event_name != 'push'` lines in `.github/workflows/security.yml`, run it, and clear any high or critical alert.
- Owner action pending: enable secret scanning, push protection and Dependabot alerts in the repository settings.

Resolved:

- 2026-11-29: every phase is pushed to `main` without asking, with `git push origin HEAD:main` from a worktree branch.
- 2026-11-29: tap `yontrack/homebrew-switchyard` approved and created. `yontrack/switchyard` is public.
- 2026-11-29: delivery workflow approved and run. Package `ghcr.io/yontrack/switchyard/switchyard` is public.
- 2026-11-29: macOS on Intel dropped.
- 2026-11-29: Gate 0 approved, seven decisions, see `docs/decisions.md`.
- 2026-11-29: Gate 1 approved: separate relay binary, recreated worktrees reuse their folder, file-based managed settings only.

## Environment recorded

- Claude Code CLI: 2.1.326 (2.1.273 for the first spike), on macOS 26.7.3 (Darwin 25.6.0), arm64.
- Rust 1.100.1 from rustup (Homebrew, keg-only): add `/opt/homebrew/opt/rustup/bin` to `PATH`. Node 23.7.0, npm 10.9.2.
- Organization setting changed by the owner: public packages are allowed in `yontrack`.
- Repository secret: `TAP_PUSH_TOKEN`, a fine-grained token with Contents write on the tap only.
