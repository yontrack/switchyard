# Changelog

All notable changes to Switchyard are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [semantic versioning](https://semver.org/).

## [Unreleased]

## [0.1.4] - 2026-11-30

### Changed

- Board settings and the new board dialog show repositories as a compact list. Each row has a drag handle, the name with a "Default" badge, the path cut at its start so the folder name stays visible, and the branch prefix and starting point as tags. Edit, make default, move up, move down and remove sit in one ⋯ menu per row, in place of the star, the arrows and the text buttons. The explanation of worktrees moves under the Repositories heading. The base ref field is now labelled "New branches start from". In the UI, the board's primary repository is called its default, on the card dialog too.

### Fixed

- Shift+Enter in a card's terminal inserts a newline in the Claude Code prompt instead of submitting it (issue #7). The terminal sends ESC CR, the CLI's Meta+Enter newline, because xterm.js has no kitty keyboard protocol and sends a plain CR for Shift+Enter.

## [0.1.3] - 2026-11-30

### Added

- Board repositories (issue #4): each board keeps an ordered list of git repositories (display name, base ref, branch prefix `sy/`, an optional primary), managed in a new Board settings dialog and in board creation. A card only checks which of them it uses; its working directory is the board's primary if checked, else the first checked. Every checked repository gets a new worktree on a branch named from the card title, frozen at the first start, with `-2`, `-3` appended when the branch exists. The branch shows on the card face, at the top of the drawer with the worktree path and a copy button, and in the terminal header. Schema migration 0002; contract revision 4. Cards created before this change keep their directories and offer "Use board repositories".

## [0.1.2] - 2026-11-30

The first published release. Versions 0.1.0 and 0.1.1 were tagged but never became installable. This version is the same application with the release workflow fixed.

### Fixed

- The release workflow passes the tap token to git through a credential helper. The 0.1.1 run encoded the token into a header, which broke on the Linux runner, failed the push to the tap and printed part of the token in the run log. The token has been replaced and that log deleted.

## [0.1.1] - 2026-11-29

Tagged, not installable: its bottle was uploaded, but the push to the tap failed, so no formula points at it. Version 0.1.0 was tagged but never published: its release run stopped at its first check, before anything was built, because that check lacked a read-only permission.

### Fixed

- The release check can read the code scanning results it needs.

## [0.1.0] - 2026-11-29

Tagged, not published. Everything below shipped for the first time in 0.1.2.

The first release. Switchyard is a macOS desktop app that manages AI coding sessions as cards on kanban boards. It is a front end for the Claude Code CLI installed on your machine and never calls a model API itself.

### Added

- **Boards, columns and cards.** Create, rename, reorder and archive boards, columns and cards. Drag cards between columns, move them between boards, and restore archived items from the Archived dialog.
- **Tags and colours.** Tags have a name and a colour. A card carries several tags and one card colour.
- **Filter and search** by text, tag, state, model and repository.
- **Sessions in a real terminal.** A card starts in Draft, where its prompt can be written and refined. Starting it launches the real `claude` CLI in a pseudo-terminal, with the chosen model, permission mode and prompt. The card drawer shows the live terminal with keyboard input, scrollback, resize, copy and paste. Several cards run at once, and closing a card's view never stops its session.
- **Session state on every card**: Draft, Starting, Running, Needs permission, Waiting for me, Stuck, Failed and Ended. The state comes from Claude Code hooks, with the session transcript, the status line and the process exit as fallbacks. A silent session turns Stuck after a configurable time, and so does one with repeated tool failures.
- **Desktop notifications** when a card needs permission, waits for you, gets stuck or fails. Each kind can be switched off.
- **Cost and metadata.** Model, start time, active duration, token counts and cost on each card, with totals per board and per view. The cost is the CLI's own figure and is always labelled "API-equivalent estimate". It is not a bill.
- **Repositories and worktrees.** A card has one working directory and any number of additional directories. Each one is used in place or in a new git worktree on a new branch that Switchyard creates under its own data directory. Two active cards sharing a directory without worktrees get a warning. Removing a worktree asks for confirmation, and asks a second time when it has uncommitted changes.
- **Cross-board views.** Built-in views for All running, Needs me and Recently ended, and custom views saved from any filter, shown as a list or as a board grouped by state.
- **Quit and resume.** Quitting with sessions running asks first, then stops them. After a relaunch each card offers to resume its session by ID.
- **Another agent.** A Generic terminal adapter runs any command on a card and derives its state from the process and its terminal activity.
- **Settings**: the Stuck and tool timeouts, the repeated-failure threshold, the notification switches, the default agent, model and permission mode, and the path of the `claude` binary.
- **Install with Homebrew** from the tap `yontrack/switchyard`, with a prebuilt bottle for Apple silicon. See the README.

### Privacy and safety

- Switchyard never edits your Claude settings. Per-session configuration is passed to the CLI at launch, and your `settings*.json` files stay byte-identical.
- Hook events reach the app through a loopback endpoint that requires a per-launch token.
- Prompts and terminal content stay in the local database and out of the logs. Terminal scrollback is not saved.
- Switchyard never reads, stores or transmits your Claude credentials.

### Known limits

- macOS 15 or later on Apple silicon only.
- The app is signed ad hoc, not notarized.
- Quitting from the Dock, logging out or shutting down stops the sessions without asking. They can be resumed afterwards.
- The Claude Code CLI asks whether to trust a folder: once for a new working directory or worktree, and at every start for each additional directory. Its default answer exits the session.
- Tested with Claude Code CLI 2.1.273 to 2.1.326. Other versions run with a notice on the card.
