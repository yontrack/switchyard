# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 3: integration. Waiting at Gate 3** for the owner to run the scenario in the built app.

## Done

- Phases 0 to 2, Gates 0 to 2.
- Phase 3: fixes from the two Gate 2 reviews; `switchyard-relay` bundled in the app and signed ad hoc; tests of the Tauri wrapper through its real IPC path; the end-to-end suite (49 scenarios, real core, fake CLI); one manual check with the real CLI 2.1.326 (`docs/phase3-real-cli-check.md`).
- Phase 4, started early: saved views, the settings screen, cost and token details, the trust-question notice.

## In progress

Nothing. Stopped at Gate 3.

## Not verified by anyone yet

- The app window on the real webview: the UI has only run against the mocked core in a browser, and the core has only been driven by tests. No agent may launch the app on the owner's desktop (`CLAUDE.md`, "Stay off the owner's desktop").
- Window close and Cmd-Q reaching the quit flow, desktop notifications, the native folder picker.

## How the owner runs Gate 3

1. `git pull origin main`, then `npm ci` at the root and `npm ci --prefix ui`.
2. `npm run tauri -- build --debug --bundles app`, then open `target/debug/bundle/macos/Switchyard.app`. A production build talks to the real core. `npm run tauri -- dev` uses the mocked core unless `VITE_SWITCHYARD_CORE=tauri` is set.
3. Scenario: create a board with columns, a card with a draft prompt and a working directory, start it, watch the badge, answer a permission prompt, stop, quit, relaunch, resume.

## Next (Phase 4, after Gate 3)

1. Fix what the owner's run finds.
2. Contract gaps: list archived columns (errata 33); a reliable "never started" marker for a session that failed before its first hook.
3. Release pipeline: the tag triggers a workflow that builds the app, bottles it, publishes to GitHub Packages and updates the tap, then installs it with brew on a clean runner and launches it. Developer ID signing switches on with secrets.
4. Restore CodeQL on every push, run it, clear any high or critical alert.
5. README with install steps and known limits. Tag v0.1.0, which the owner creates or approves.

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
