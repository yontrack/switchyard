# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Version 0.1.4 is being released (2026-11-30): Shift+Enter newline in the terminal (issue #7) and the compact board repository list.** Version 0.1.3 (2026-11-30) added board repositories (issue #4). Install or upgrade with `brew install yontrack/switchyard/switchyard` or `brew upgrade`. It is the first installable version: `brew install yontrack/switchyard/switchyard`. Tags `v0.1.0` and `v0.1.1` exist but never became installable (see `docs/decisions.md`).

## Done

- Phases 0 to 4, Gates 0 to 3.
- Release 0.1.2: tag `v0.1.2` on 1bc6dc8, release run 46368664859 green on every job. The bottle is on GitHub Packages, the tap `yontrack/homebrew-switchyard` serves the 0.1.2 formula, and the release run installed it with brew from the bottle and launched it on clean macOS 15 and macOS 26 runners.
- Issue #1, Switchyard in Yontrack (2026-11-30, 3bb8528): computed versions, CI and security stamps, the BRONZE/SILVER/GOLD/RELEASE ladder, and a release dispatched by GOLD. First runs on `main` green: ci 46422305675 (6 min 39 s wall, the release build took 382 s) and security 46422305798; every stamp recorded on build `20261130124928-59` (`0.2.0-rc.59`). Release dry run 46423902678 green: `resolve` found that build SILVER, `sign` checked CI's app, `bottle` installed and launched it.
- Issue #4, board repositories: contract revision 4, migration 0002, core, UI, unit and fake-CLI end-to-end tests (2026-11-30). Released in 0.1.3 (tag `v0.1.3` on f900206, release run 46387967552 green on every job). Not yet checked by the owner in the app or with the real CLI.

- Issue #14, GitHub issues imported as cards: contract revision 5, migration 0003, core, UI, unit, integration and fake-CLI end-to-end tests (2026-11-30). Not yet checked by the owner in the app, nor against the real `gh` (only its error messages were captured by hand, gh 2.102.0).

- Issue import dialog enhancements (2026-12-01): issues already on the board are no longer listed, Select all ticks the listed issues, a milestone filter (any, none, one milestone), and a wider dialog (820 px). Contract revision `commands.md` 8 (`github_milestones_list`, the milestone filter, `GitHubIssue.milestone`). Not yet checked by the owner in the app.

- Issue #13, README help and screenshots (2026-11-30): a *Using Switchyard* section with three screenshots taken by `scripts/screenshots.mjs` from an isolated test-mode app; contract revisions `commands.md` 6 (start-up scene, SIGTERM as a clean quit) and `fake-cli.md` 4 (`promptScenarios`); CLAUDE.md rules "Launch the app only in isolation" and "Keep the user docs current". SIGTERM was checked on the real debug binary (each shot quits it that way); not yet checked on a release build.

- Issue #6, attachments on the draft prompt (2026-12-01): contract revisions `commands.md` 7, `schema.md` 6, `adapter.md` 4; migration 0004; attach by picker, drop or pasted image; copies under `<data dir>/attachments/<card id>/`; the `Attached files:` block on fresh launches and `--add-dir` of the folder on every launch. Unit, integration and fake-CLI end-to-end tests. Not yet checked in the built app (drag and drop through Tauri, the native multi-file picker), nor with the real CLI.

- Issue #21, links in the terminal (2026-12-04): Cmd+click opens plain URLs and OSC 8 hyperlinks in the default browser through the new `url_open` command (contract revision `commands.md` 9); `http://` URLs are openable, issue links stay `https://` only. Unit and core integration tests. Not yet checked in the built app.
- Issue #22, pipelines on pull requests (2026-12-04): `ci.yml` and `security.yml` also run on `pull_request` against `main`, with no Yontrack build, no secret and no release artefact. Proven on the open Dependabot pull requests after `@dependabot rebase`.
- Issue #15, open the worktree in a terminal (2026-12-04): the worktree path is shown once, in the drawer header, with Copy path and **Open in terminal**; `Settings.terminalApp` (Terminal when empty) under a new External tools section of Settings. Contract revision `commands.md` 11 (`card_open_terminal`, `pathMissing`, `openFailed`, `Dialogs::app_exists` and `Dialogs::open_in_terminal`). Unit and integration tests with a recording `Dialogs`; the platform opener tested against `/usr/bin/true` and `/usr/bin/false`. Not yet checked in the built app: no terminal has actually been opened by Switchyard, with Terminal or another app.

- Issue #20, Claude profiles (2026-12-04): a `CLAUDE_CONFIG_DIR` per board, an app-wide default, the directory recorded on each session and reused on resume, status line chaining from the profile's `settings.json`. Contract revisions `adapter.md` 5, `schema.md` 7, `commands.md` 10, `fake-cli.md` 5; migration 0005; core, adapter, fake CLI and UI, with unit, integration and fake-CLI tests. Not yet checked in the built app, nor with the real CLI under a profile directory (login, transcript path, status line chaining).

- Issue #23, app-taken screenshots (2026-12-05): in test mode the app renders its own web view with WKWebView `takeSnapshot` (no Screen Recording permission, window transparent and off screen), the scene's `webStorage`, and a non-persistent web data store in test mode (it had been reading the installed app's `localStorage`). README images retaken. Not checked: the shots with the display asleep.
- Issue #11, keep the computer awake (2026-12-05): `Settings.keepAwake` (off by default), an idle-sleep IOKit assertion while a session is starting, running or stuck, `AppSnapshot.keepAwakeSessions` and `sy:keep-awake` for the sidebar's coffee-cup indicator. Contract revisions `commands.md` 13 (`PowerControl`, `AppCoreConfig.power`) and `events.md` 4. Unit, core integration (a recording `PowerControl`) and UI tests; the real assertion checked once by hand with an ignored platform test (`pmset -g assertions` lists it, and it is gone once dropped). Not yet checked in the built app.

- Issue #25, cards wrongly in Waiting for me while background agents work (2026-12-05): the main `Stop` payload's `background_tasks` (subagents, workflows and shells) gives `turnStopped.backgroundTasks`; while it is above 0 the card stays Running without a notification, and the badge reads "Running · N background tasks". Rows T17b, T39b, T39c, T47c, T51f; `SessionStatus.backgroundTasks`; contract revisions `state-machine.md` 4, `commands.md` 14 and 17, `fake-cli.md` 6 and 8, adapter §5.5, `schema.md` §5 event-log key. Unit, store, fake-CLI end-to-end and UI tests. Not yet checked with the real CLI: a non-empty `background_tasks`, its `status` values, and the `UserPromptSubmit` fired when a background task reports back are taken from the hooks docs only.
- Issue #10, global and board instructions (2026-12-05; absorbs #8 and #9): text added to every Claude Code session's system prompt with `--append-system-prompt-file`, set globally and per board, inline or from a git repository (a file, or a folder of `.md` files) fetched with the system git into bare caches under `<data dir>/instruction-sources/`; a per-board "Ignore global instructions" switch, the board preview, the `instructionsStale` notice, and the 32 KB warning and 256 KB limit. The Settings dialog is now in tabs. Contract revisions `commands.md` 15, `adapter.md` 6, `schema.md` 8, `fake-cli.md` 7; migration 0006; new crate `switchyard-instructions`. Unit, integration (real git on `file://` repositories) and fake-CLI end-to-end tests. Not yet checked: in the built app, with the real CLI (that the flag applies on launch and on `--resume`), and against a real remote over https or ssh with the owner's credentials.

- Issue #17, removing worktrees when a card is archived or deleted (2026-12-05): an **Also remove its worktrees** checkbox on card Archive (unticked), card Delete (ticked) and Archive board (unticked), and **Remove worktrees…** in the board and column menus. Branches are kept; uncommitted changes need a second confirmation (remove anyway, keep them, cancel); a failure leaves the card or board unchanged. Contract revision `commands.md` 16 (`worktrees_remove`). Core tests against real git, UI and mock tests. Not yet checked in the built app.

- Issue #26, spaces with fixed state columns (2026-12-05): boards are called spaces in the UI; five fixed columns by state group (Draft, Working, Needs me, Stopped, Ended) in creation order; the new `stopped` state for an app quit or a crash (T28e, T29); custom columns, card drag and drop and custom views removed; six built-in views with a shared Spaces filter; flags with an optional message and 10 recent messages; the collapsible left panel (icon rail, ⌘\); one column at a time with a card open (⌥⌘←/→); Full/Reduced card faces. Contract revisions `commands.md` 20, `state-machine.md` 5, `schema.md` 10, `events.md` 6, `fake-cli.md` 10, `adapter.md` 9; migration 0008 with a `VACUUM INTO` backup before any pending migration. Unit, integration, fake-CLI end-to-end and UI tests; independent review, findings fixed. Not yet checked: in the built app by the owner (⌥⌘←/→ and ⌘\ reaching the web view, the panel and flag popover by hand), and migration 0008 on the owner's real database (the backup is written first).
- Issue #32, notes on a card (2026-12-11): a Notes pane in the drawer (button and ⌥⌘N), plain-text notes saved as you type, edited at any time, deleted inline, with the count on the Full card face, in the Archived list and in the delete confirmation. Never sent to Claude, never logged. Contract revisions `commands.md` 22, `schema.md` 12, `events.md` 7; migration 0010. Unit, integration and UI tests; independent review, findings fixed; README section and `card-notes.png`. Not yet checked: in the built app by the owner (autosave and ⌥⌘N in WebKit, the pane resize with a live terminal), and migration 0010 on the owner's real database.

- Favourite cards (2026-12-17): a star on a card, from its **⋯** menu or the card panel's **Favourite** button, a seventh view, **Favourites**, and a **Favourites** filter toggle. Contract revisions `commands.md` 23 (§4.18, `card_set_favourite`, `CardSummary.favourite`, `CardFilter.favourite`, `builtin:favourites`) and `schema.md` 13; migration 0011. Store, core integration and UI tests; README section, screenshots `space.png` and `rail.png` retaken. Not yet checked: in the built app by the owner, and migration 0011 on the owner's real database (the backup is written first).

- Notes on a space (2026-12-17): a Notes column left of Draft on a space's board, plain text saved as you type, ordered by dragging (or ⌥↑/↓), Start task turns a note into a Draft card titled by a one-shot `claude -p --model haiku` run (first-line fallback), and a card note can move to its space's notes. The owner chose proposal A of three mock-ups. Contracts `commands.md` 24 (§4.19), `schema.md` 14 (migration 0012), `events.md` 8, `adapter.md` 10 (§5.10), `fake-cli.md` 11; unit, integration, fake-CLI end-to-end and UI tests; independent review, findings fixed; README section and `space-notes.png`. Not yet checked: the title run with the real CLI (`adapter.md` §11), pointer dragging and ⌥⌘J in the built app, and migration 0012 on the owner's real database.

- Issue #37, a shell in a card's worktree (2026-12-18): a plain login shell in the card's primary folder, in a resizable pane under the session terminal (the owner chose proposal B of three mock-ups), opened from a terminal button on the card face, **Shell** in the card panel or ⌥⌘T, on cards in Working or Needs me. It is not a session: no state, notification, cost, log or database row; it outlives the session and closes on archive, delete, worktree removal and quit (a busy shell asks first). Contract revisions `commands.md` 25 (§4.20) and `events.md` 9. Unit, core integration (real `/bin/sh`) and UI tests; independent review, findings fixed; README section and `card-shell.png`. Not yet checked: in the built app by the owner (⌥⌘T and focus in WebKit, the drag handle, the two terminals resizing together), and with the owner's real login `$SHELL -l` (tests use `/bin/sh -i`).

## In progress

- Switchyard as a regular application (2026-12-18): Homebrew ships a cask that installs `Switchyard.app` into `/Applications`, from an archive attached to the GitHub release, and removes the quarantine attribute (ad hoc signature). The tap's formula is removed and mapped to the cask in `tap_migrations.json`. `release.yml` jobs `cask`, `publish`, `tap`, `verify`, `migrate`; `packaging/homebrew/render-cask.sh` with its tests; README and `docs/development.md`; decision "Homebrew ships a cask". Release dry run 50266822835 green on `0.2.11-rc.111`: `brew style` and `brew audit --strict` clean, the cask moved the app into `/Applications`, the download was quarantined and the app was not, the CDHash matched, the app started and uninstalled. Not yet proved: a real release (publishing the asset, the tap, `verify` and `migrate`); the first release after this is the first cask. Not tested at all: the Developer ID branch (no secrets).



- Issue #12, Remote Control per card (2026-12-05): contracts (`adapter.md` 8, `commands.md` 19, `events.md` 5, `schema.md` 9 with migration 0007, `fake-cli.md` 9), relay, adapter, core, UI, README section, fake CLI and four end-to-end scenarios done and green. Not done: the README screenshot of the badge (needs a seeded live card with the switch on), and the gate's manual check with the real CLI (adapter.md §5.9: hooks for prompts sent from the phone or web, the bridge variable seen by hooks, the `=` form of the flag, Enter after the typed commands, the flag on resume). If hooks do not fire for remote prompts, stop and report before release.

## Next

1. The owner grants GOLD to a SILVER build to make the first release from Yontrack (0.2.0), and checks the list below.
2. The owner installs with brew on their own Mac and reports.
3. The owner checks the items under "Not verified by anyone yet".
4. The owner tries Import issues in the app with their own `gh` (issue #14), milestones and Select all included.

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
- Issue #6 with the real CLI: an attached image path in the first prompt is read with no permission prompt (`adapter.md` §5.3, U). Check at the next gate's manual run and record it in `docs/spike-report.md`.
- Issue #6 in the built app: dropping files on the prompt, the multi-file picker, pasting an image.
- Issue #14 with the real `gh`: listing, labels, the 30 s limit, and the issue link opening in the browser.
- Issue #21 in the built app: Cmd+click on a URL that Claude Code prints, plain or OSC 8, opens the default browser.
- Issue #20 with the real CLI: a session under a Claude profile directory uses that directory's login, settings and transcripts, and its status line is chained.
- Issue #10 with the real CLI: `--append-system-prompt-file` applies on a fresh launch and on `--resume` (`adapter.md` §11). Check at the next gate's manual run and record it in `docs/spike-report.md`.
- Issue #10 against real remotes: a private repository over ssh (agent) and https (credential helper or `gh auth setup-git`), a fetch failure falling back to the cached copy, in the built app.
- The milestone filter with the real `gh` in the app (the gh commands were checked by hand on a public repository with gh 2.102.0).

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
