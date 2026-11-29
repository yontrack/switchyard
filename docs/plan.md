# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 3: integration.** Gate 2 was passed on 2026-11-29: `main` green in CI, and two independent reviews (Rust side, front end) reported no blocker.

## Done

- Phase 0 and Phase 1: spike, delivery proof, scaffold, CI, contracts, fake CLI. Gates 0 and 1 approved.
- Phase 2: platform, model, store, state machine, adapters, relay, worktrees, `AppCore` (55 commands), Tauri wrapper, front end, contract fixtures, independent state and replay tests, end-to-end suite (49 scenarios against the real core with the fake CLI).
- Gate 2 reviews. The front end findings are fixed and on `main`.

## In progress

- core-engineer: fixes from the Rust review (blocking PTY writes, panic containment, whitespace prompt, redacted `Debug`, single instance, probe cache), plus finding F1 from the end-to-end suite (an empty Generic working directory is deleted when the session ends).
- release-engineer: bundle `switchyard-relay` into the app (`bundle.externalBin`), for build and dev.

## Next

1. When the core fixes land: delete the test `known_finding_f1` in `core/crates/e2e/tests/cross_cutting.rs` and the `.keep` workaround in the harness's `Rig::work_dir`.
2. Run the built app with the real UI on the real core, driven by the fake CLI, and fix what breaks. No such run has happened yet.
3. One manual check with the real CLI (`docs/contracts/adapter.md` section 11 lists what to verify: trust dialog in app-created worktrees, relay timing against its budget, the one-second badge budget, resume after a worktree is recreated, notification clicks).
4. Gate 3: the owner runs the scenario.
5. Phase 4: custom views, settings screen, desktop notification switches, cost totals polish, release pipeline, first tagged release with brew, README.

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
