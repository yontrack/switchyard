# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 4: views, worktrees, packaging. Releasing 0.1.2 (0.1.0 and 0.1.1 were tagged but never became installable: see `docs/decisions.md`).** The owner passed Gate 3 on 2026-11-29 and approved cutting the release once the final review's findings are fixed and `main` is green.

## Done

- Phases 0 to 3, Gates 0 to 3.
- Phase 4: saved views, settings screen, cost and token details, trust-question guidance, repositories in the new-card dialog, quit confirmation on every interceptable path, archived columns, the "exited before it started" marker, the new icon, the release pipeline (dry run green), the README, CodeQL back on every push.
- Final independent review: no product defect blocks the tag. Its findings are being fixed.

## In progress

- release-engineer: the CodeQL Rust scope must ignore cancelled analyses; README and development doc corrections; the release `verify` job runs the exact README command.
- core-engineer: a real-core test of the built-in views across two boards; stale contract-gap markers.

## Next

1. Merge those, then run `security.yml` by hand so the Rust code on the release commit is analysed, and confirm the gate is clean.
2. Tag `v0.1.2` on the green commit (approved by the owner) and watch the release run: bottle upload, tap update, brew install and launch on clean macOS 15 and 26 runners.
3. After the release: the owner installs with brew on their own Mac.

## Verified by the owner in the built app (2026-11-29)

- The app opens; a real Claude Code session starts from a card and can be used in its terminal.
- Quit, relaunch, resume: the card shows Ended, Resume brings the earlier conversation back.
- Quitting with a live session asks for confirmation (after the fix of the same day).

## Not verified by anyone yet

- Desktop notifications in the built app, and clicking one to focus the card.
- The native folder picker in the new-card dialog.
- The Needs me view with cards from two boards in the real app (covered by tests against the mocked core, and by a real-core test being added).
- Installing with brew from the tap on a clean Mac: only the real release run proves it.

## Open questions

None open.

Resolved:

- 2026-11-29: every phase is pushed to `main` without asking, with `git push origin HEAD:main` from a worktree branch.
- 2026-11-29: tap `yontrack/homebrew-switchyard` approved and created. `yontrack/switchyard` is public.
- 2026-11-29: delivery workflow approved and run. Package `ghcr.io/yontrack/switchyard/switchyard` is public.
- 2026-11-29: macOS on Intel dropped.
- 2026-11-29: Gate 0 approved, seven decisions, see `docs/decisions.md`.
- 2026-11-29: Gates 2 and 3 passed; release 0.1.0 approved once all checks are green.
- 2026-11-29: Gate 1 approved: separate relay binary, recreated worktrees reuse their folder, file-based managed settings only.

## Environment recorded

- Claude Code CLI: 2.1.326 (2.1.273 for the first spike), on macOS 26.7.3 (Darwin 25.6.0), arm64.
- Rust 1.100.1 from rustup (Homebrew, keg-only): add `/opt/homebrew/opt/rustup/bin` to `PATH`. Node 23.7.0, npm 10.9.2.
- Organization setting changed by the owner: public packages are allowed in `yontrack`.
- Repository secret: `TAP_PUSH_TOKEN`, a fine-grained token with Contents write on the tap only.
