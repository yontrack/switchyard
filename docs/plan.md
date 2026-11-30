# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Version 0.1.4 is being released (2026-11-30): Shift+Enter newline in the terminal (issue #7) and the compact board repository list.** Version 0.1.3 (2026-11-30) added board repositories (issue #4). Install or upgrade with `brew install yontrack/switchyard/switchyard` or `brew upgrade`. It is the first installable version: `brew install yontrack/switchyard/switchyard`. Tags `v0.1.0` and `v0.1.1` exist but never became installable (see `docs/decisions.md`).

## Done

- Phases 0 to 4, Gates 0 to 3.
- Release 0.1.2: tag `v0.1.2` on 1bc6dc8, release run 46368664859 green on every job. The bottle is on GitHub Packages, the tap `yontrack/homebrew-switchyard` serves the 0.1.2 formula, and the release run installed it with brew from the bottle and launched it on clean macOS 15 and macOS 26 runners.
- Issue #4, board repositories: contract revision 4, migration 0002, core, UI, unit and fake-CLI end-to-end tests (2026-11-30). Released in 0.1.3 (tag `v0.1.3` on f900206, release run 46387967552 green on every job). Not yet checked by the owner in the app or with the real CLI.

## In progress

- Issue #1, Switchyard in Yontrack (2026-11-30): computed versions (`VERSION` line `0.2`, placeholder `0.0.0-dev` in the manifests), CI and security stamps, the BRONZE/SILVER/GOLD/RELEASE ladder in `.yontrack/ci.yaml`, and a release workflow dispatched by GOLD that republishes the CI build. Committed on the branch `sy/1-yontrack-integration`, not yet on `main`. Not yet run in CI: see "Before the first release from Yontrack".

## Next

1. Push issue #1 to `main` and check the first runs: the `yontrack` job registers build `0.2.0-rc.<run>`; every `ci` and `security` stamp lands with its run time and link; SILVER is granted; the `ci` wall time stays under ten minutes with the release build.
2. A dry run of `release.yml` (Actions, release, Run workflow, `version` = that candidate, `id` = `manual`).
3. The owner installs with brew on their own Mac and reports.
4. The owner checks the items under "Not verified by anyone yet".

## Before the first release from Yontrack

The first GOLD grant is the owner's, and the only proof of the release path. Check after it:

- the release run was dispatched by Yontrack and its `resolve` job found the build;
- tag `0.2.0` on the build's commit, and a GitHub release `0.2.0` with the change log since `v0.1.4`;
- the bottle `0.2.0` on GitHub Packages and the formula in `yontrack/homebrew-switchyard`;
- the `verify` jobs installed and launched it with brew on macOS 15 and 26;
- the build is renamed `0.2.0` in Yontrack and promoted RELEASE.

## Verified by the owner in the built app (2026-11-29)

- The app opens; a real Claude Code session starts from a card and can be used in its terminal.
- Quit, relaunch, resume: the card shows Ended, Resume brings the earlier conversation back.
- Quitting with a live session asks for confirmation (after the fix of the same day).

## Not verified by anyone yet

- Desktop notifications in the built app, and clicking one to focus the card.
- The native folder picker in the new-card dialog.
- The Needs me view with cards from two boards in the real app (covered by tests against the mocked core, and by a real-core test being added).
- Installing with brew on the owner's own Mac. The release run proved it on clean CI runners only.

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
- Organisation variable `YONTRACK_URL` and secret `YONTRACK_TOKEN` (set by the owner). The Yontrack server has a GitHub configuration `github.com` able to dispatch workflows on `yontrack/switchyard` (owner, 2026-11-30, not yet exercised).
