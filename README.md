# Switchyard

Switchyard is a desktop app that manages AI coding sessions as cards on kanban boards. Each card holds a prompt, a working directory and a live terminal running the Claude Code CLI. The badge on a card shows what its session is doing: running, needs permission, waiting for you, stuck, ended.

It is a front end for the Claude Code CLI that is already installed on your Mac. It never calls a model API itself.

![A Switchyard board with cards in several columns: some running, one needing permission, one waiting for you, some ended](docs/images/board.png)

## Requirements

- macOS 15 or later on Apple silicon. Intel Macs are not supported.
- The [Claude Code](https://code.claude.com/docs) CLI (`claude`) installed and logged in. Switchyard starts it; it does not install it or log it in.
- [Homebrew](https://brew.sh) to install.

## Install

```sh
brew install yontrack/switchyard/switchyard
```

Use the full name. Since Homebrew 6, a tap that is not official is not trusted by default. Installing by the fully qualified name trusts this one formula only. If you prefer the short name, run `brew trust yontrack/switchyard` first.

The formula installs a prebuilt, signed `Switchyard.app` from a bottle on GitHub Packages. It does not compile anything on your machine. The app lives in Homebrew's Cellar, and `switchyard` is put on your `PATH`.

## First launch

Run:

```sh
switchyard
```

This opens the app. `switchyard --version` prints the installed version.

The `switchyard` command is the way that is certain to work. If you also want to find the app in Finder, link it into `/Applications`:

```sh
ln -sf "$(brew --prefix switchyard)/Switchyard.app" /Applications/Switchyard.app
```

The link makes `Switchyard.app` appear in the `/Applications` folder in Finder. Whether Launchpad or Spotlight list an app that is a symbolic link has not been verified, and Launchpad may not show it.

The first time Switchyard shows a desktop notification, macOS asks whether to allow notifications from it.

The app is signed ad hoc, not with an Apple Developer ID, and it is not notarized. Homebrew does not set the quarantine flag on a bottle, so Gatekeeper normally does not ask anything. The CI that releases each version installs it on clean runners and checks that the flag is absent. If macOS does show a warning anyway (for example because you copied the app by other means), open System Settings, Privacy & Security, and choose Open Anyway for Switchyard.

Because the signature is ad hoc, it changes with every release. macOS may ask again for permissions it had granted, after `brew upgrade`.

## Using Switchyard

### Boards, columns and repositories

The sidebar lists your boards, then the views across boards (Needs me, All running, Recently ended), then your saved views. Its bottom buttons are New board, Archived and Settings.

1. Press **New board**, name it, and add one or more git repositories with **+ Add repository**. One of them is the default, preselected on new cards.
2. A new board has no columns. Add them with **+ New column**, for example To do, Doing, Review and Done. Columns are yours: moving a card between them starts or stops nothing.
3. **Board settings** edits the repositories: display name, the branch prefix (`sy/` by default) and where new branches start (the repository's `HEAD` by default, or for example `origin/main`).

Boards and columns are renamed, reordered and archived from their **⋯** menus.

### Claude profiles

Some setups keep a separate Claude configuration, for example a work profile with its own settings, login and history, in a folder such as `~/.claude-work`. That folder is what Claude Code calls `CLAUDE_CONFIG_DIR`. Switchyard can run a board's sessions under it:

1. In **Settings**, on the **Claude profiles** tab, add a profile: a name and its folder. The folder must already exist. Switchyard never creates it and never writes in it.
2. In **Board settings**, pick the board's **Claude profile**. **App default** follows the **Default Claude profile** chosen in Settings. **Default** is your usual `~/.claude`.
3. A board that uses a profile shows its name in the header. An open card shows the profile its session runs under.

A card keeps the profile it was first started with: resuming it always uses that folder, even after the board's profile changes, because the conversation and the login live there. Restarting a card starts a new conversation under the board's current profile. A profile used by a board, or chosen as the app default, cannot be deleted.

Log a new profile in once, from a terminal: `CLAUDE_CONFIG_DIR=~/.claude-work claude`, then `/login`. A card started under a profile with no login shows Claude Code's own login prompt in its terminal instead. Switchyard never handles credentials.

### Instructions

Instructions are text that Switchyard adds to Claude's system prompt in every session it starts or resumes, for example house rules shared by a team. They come on top of Claude Code's own prompt and of your `CLAUDE.md` files, and nothing is written to the repository.

- **Global instructions** are on the **Instructions** tab of **Settings**. **Board instructions** are in **Board settings**, under **Instructions**.
- At each level, type the text in the box, point to a git repository, or both. A repository source is a URL (`https://`, `ssh://`, `git@host:owner/repo.git` or `file:///…`), an optional branch or tag (the default branch when empty) and a path: a Markdown file, or a folder whose `.md` files are joined in name order (the repository root when empty).
- The order is: global repository, global text, board repository, board text. Claude is told that board instructions win where they conflict. Tick **Ignore global instructions** for a board where the global rules do not fit.
- **Preview effective instructions**, in Board settings, shows exactly what a session on that board receives, with each repository's commit.

![The Instructions tab of Settings: a repository URL, the default branch and the team-rules folder, the commit fetched under a minute ago, and one line of inline text](docs/images/settings-instructions.png)

![The effective instructions of the Storefront board: the global part from the team-rules folder and the inline text, then the board part from backend.md, and the two sources with their commits](docs/images/instructions-preview.png)

Switchyard fetches a repository when you save it, when you press **Refresh**, and each time a card starts or resumes, with your own git and its credentials (SSH agent, credential helper or `gh auth setup-git`). It never asks for or stores a password, and refuses a URL that contains one. A fetch that takes more than 10 seconds or fails falls back to the last copy fetched, and the card says so. With no copy yet, the session starts without that source.

Changes apply to new sessions and to resumes. A running session keeps the instructions it started with. Instructions are sent with every request, so keep them short: the editor warns above 32 KB, and a session does not start above 256 KB. Anyone who can push to the source repository can change what your sessions are told; point to a tag for a fixed version.

### Cards

Press **New card** (or **+ Add card** at the bottom of a column) and fill in:

- **Title**. It also names the branch: the branch prefix plus the title, until the card first starts.
- **Agent**: Claude Code, or Generic terminal with a command of your choice.
- **Model** and **Permission mode**: leave them empty to use the CLI's defaults. Settings holds the defaults for new cards.
- **Repositories**: the board's repositories this card works on. Each checked one gets its own git worktree, on the card's branch, created when the card starts. The first is the session's working directory; the others are added with `--add-dir`.
- **Draft prompt**: optional, and editable until you start. It is saved as you type.
- **Attachments**: images, PDFs or any other file, added under the prompt with **Attach files**, by dropping files on the prompt, or by pasting an image into it. Each file is copied into Switchyard's data directory, at most 20 files of 20 MiB each per card. When the card starts, the list of their paths is added below the prompt and Claude may read them without asking. A warning marks a file Claude cannot read, such as a `.zip` or `.heic`, or a text file over 256 KiB; only its path is passed. Attachments can be changed while the card is a draft, or when it can be restarted.

![A draft card's panel: under the prompt, a sketch with its thumbnail, a PDF spec and a .zip marked with a warning, and the Attach files button](docs/images/draft-attachments.png)

Creating a card does not start it. Press **Start** in the header of the card's panel. Switchyard creates the worktrees and launches `claude` in a terminal inside the panel, with your prompt.

![An open card: its live Claude Code terminal fills the panel](docs/images/card-terminal.png)

Click a card, or press Enter on it, to open its panel on the right. While a session runs, its live terminal fills the panel. The header keeps the title, the badge and the session button that applies (Start, Stop, Resume session or Restart session). **Details** in the header shows the rest on demand: the model, the start time, the API-equivalent cost estimate, the branch and worktree, the repositories, the prompt and setup, tags and colour, session details, and the Move to board, Archive and Delete buttons. A card with no terminal shows its details by default. Every button has a tooltip.

You type in the terminal exactly as in your own: Switchyard does not answer anything for you. Shift+Enter adds a new line to the prompt instead of sending it. Cmd+click a link in the terminal to open it in your default browser; only `https://` and `http://` links open. The panel can be widened by dragging its left edge, or expanded to the full window with **Expand**.

### What the badge says

The badge comes from the CLI's own hook events, not from reading the terminal.

| Badge | Meaning |
| --- | --- |
| Draft | Not started yet. |
| Starting | Launched, the CLI has not reported its start yet. If it says "Waiting for your answer in the terminal", see [The folder trust question](#the-folder-trust-question). |
| Running | Claude is working. When Claude has handed work to background agents or background shell commands and waits for them, the badge counts them, for example "Running · 3 background tasks"; the card turns to Waiting for me only once they have reported back and Claude has finished. |
| Needs permission | Claude asks for permission to use a tool. Answer in the card's terminal. |
| Waiting for me | Claude finished its turn and waits for your next message. |
| Stuck | Running but silent for a while (5 minutes by default), a tool running too long, repeated tool failures, or a rate limit. |
| Failed | The CLI exited with an error that Switchyard did not cause. |
| Ended | The session closed normally, or you stopped it. |

![A card whose badge reads Needs permission, with the permission question in its terminal](docs/images/needs-permission.png)

Needs permission, Waiting for me, Stuck and Failed also show a desktop notification and a toast in the app; clicking the toast opens the card. Each kind can be turned off in Settings, where the thresholds of Stuck are set too. The **Needs me** view gathers the cards that wait for you, across all boards.

### Stopping, resuming and finishing

- **Stop** ends a live session. **Resume session** continues it later, with the same conversation, model and directories. If it cannot be resumed (for example the CLI never really started), **Restart session** starts a new one from the draft prompt.
- **Move to board** sends a card to another board. Cards are dragged between columns of one board, with the mouse or with Space and the arrow keys.
- **Archive** hides a card, a column or a board. The **Archived** dialog restores them. **Delete** removes a card with its session history and cost record, after asking. The Archive and Delete dialogs of a card that has a worktree carry an **Also remove its worktrees** checkbox: ticked by default on Delete, unticked on Archive. A card without a worktree is archived at once, as before. Branches are always kept.
- A worktree is removed from the card's details, with **Remove worktree**. Its branch is kept. If it has uncommitted changes, Switchyard asks a second time.
- The **⋯** menu of a board has **Remove worktrees…** for every card of the board, archived cards included. The menu of a column has it for the cards currently in that column. The dialog lists the worktrees (their paths, how many have uncommitted changes) and nothing is archived. The **Archive board** dialog has the same **Also remove its worktrees** checkbox, unticked by default.
- When any worktree about to be removed has uncommitted changes, a second dialog lists them with their changed-file counts and offers **Remove anyway**, **Keep them** (the clean worktrees go, the dirty ones stay on disk, and the card or board is still archived or deleted) or **Cancel** (nothing is removed and the card or board stays as it was). Worktrees are removed first: if a removal fails, the card is not archived or deleted and the error is shown. A card with a running session is skipped and reported; archiving a board stops if one of its cards is running.
- Unarchiving a card keeps its worktrees removed. The next **Start** or **Restart session** creates them again on the kept branch, at the same path.
- The card's details show the path of its worktree once, at the top, with **Copy path** and **Open in terminal**. Open in terminal opens that folder in Terminal, or in the terminal application set in Settings, under External tools (an application name such as iTerm or Ghostty, or a bundle ID). It appears once the worktree exists, and not after it is removed.

### Keeping the Mac awake

Turn on **Keep the computer awake while a session is working** in Settings, on the **Notifications and timers** tab under Power, and the Mac does not go to sleep on its own while a session is starting, running or stuck. Sessions that wait for you do not count, so once every session waits for you the Mac may sleep again. The display still turns off and locks as usual, and closing the lid still puts the Mac to sleep. While it is in effect, a coffee cup with **Awake** shows at the bottom of the sidebar; its tooltip says how many sessions are working. `pmset -g assertions` lists it as `Switchyard: N sessions running`. It is off by default.

### Remote Control

A Claude Code card can also be watched and driven from claude.ai or the Claude app, with Claude Code's own Remote Control. The session still runs on your Mac, in the card's terminal; Remote Control only lets you reach it from elsewhere. It needs Claude Code signed in with a claude.ai subscription: an API key, a long-lived token, Bedrock, Vertex or Foundry, or a policy that turns Remote Control off does not work, and the CLI says so in the terminal.

- **The switch.** The New card dialog and the card's details have a **Remote Control** switch (Claude Code cards only). It is off by default; **Turn on Remote Control for new cards** in Settings, on the **Notifications and timers** tab, sets the default for new cards. When the switch is on, the session starts, and resumes, with Remote Control requested, named after the card.
- **A card that is already running.** Switch it on or off at any time, and nothing is stopped or restarted. Switchyard waits until the card is **Waiting for me**, so it never cuts into a turn, and then types `/remote-control` for you. The details say "Will turn on when the card is waiting for you."
- **Turning it off.** The CLI has no plain off command. Switching it off on a connected card opens the CLI's Remote Control panel in the terminal once the card waits for you, and you disconnect there. The details say so.
- **The badge.** A small **Remote** badge shows on the card and in the terminal header while Remote Control is connected. It follows what the CLI reports, so it also shows when you typed `/remote-control` yourself, and it updates at the CLI's next hook event or status line, not instantly.
- **Requested but not active.** If the switch is on and the CLI has still not connected after about half a minute, the card shows "Remote Control requested but not active. See the CLI's message in the terminal."

![An open card whose terminal header shows the Remote badge: its session can also be driven from claude.ai or the Claude app](docs/images/remote-control.png)

### Views and filters

The filter bar above a board searches its cards and filters them by state, model, repository and tag. **Save as view** keeps a filter as a view across boards, shown as a list or as a board grouped by state. Tags are created with the board's **Tags** button and set on a card in its panel.

### Importing GitHub issues

**Import issues** on a board lists the open issues of its repositories that are on GitHub, through your own `gh` CLI (installed and logged in with `gh auth login`). Narrow the list by title, labels or milestone (or issues with no milestone), then tick issues one by one or with **Select all**, which ticks every issue listed. Issues already on the board are left out of the list; the count line says how many. Then pick a column and a prompt template (placeholders `{{number}}`, `{{title}}`, `{{url}}`, `{{repo}}`). Each issue becomes a draft card titled `#<number> <title>`, at most once per board. When the card starts, the issue link is added above its prompt, so Claude can read the issue itself.

## Upgrade

```sh
brew update
brew upgrade yontrack/switchyard/switchyard
```

Quit Switchyard first. Quitting stops running sessions, which stay resumable (see Quitting below).

## Uninstall

```sh
brew uninstall switchyard
rm -f /Applications/Switchyard.app   # only if you made the link above
brew untap yontrack/switchyard       # optional
```

This leaves your data in place. To delete it too, remove the data directory below.

## Where your data lives

In the per-user data directory: `~/Library/Application Support/io.github.yontrack.switchyard`. It holds the SQLite database (boards, cards, prompts, settings, instructions), the copies of files attached to prompts, the cached copies of instruction repositories, the log files, and the git worktrees the app creates for cards.

Switchyard writes nothing under `~/.claude`, or in the folder of a Claude profile, and never edits your Claude settings. Each session gets its configuration through command-line flags and environment variables at launch. The Claude Code CLI writes its own transcripts and state, as it always does.

## Privacy

- The app listens for the CLI's hook events on the loopback interface only, and each launch uses a new token. Other machines cannot reach it.
- Prompts and terminal content stay in the local database and out of the logs.
- Switchyard does not read, store or send your Claude credentials or tokens.

## Cost figures

The cost on a card is an **API-equivalent estimate**. It is the CLI's own figure, read from its status line and its cost record. Switchyard has no price table and calculates nothing itself. It is not a bill. A subscription plan is not charged per token.

## Quitting

- Cmd-Q, the Quit item of the app menu and the window's close button ask for confirmation when sessions are running. Confirming stops them.
- Quitting from the Dock, logging out and shutting down stop the sessions **without asking**: macOS gives the app no chance to ask.
- Either way, the sessions stay resumable. On the next launch you resume a session from its card, by its CLI session ID.

## The folder trust question

The Claude Code CLI asks whether you trust a folder. Switchyard cannot answer it for you. The CLI asks it:

- for the card's primary working directory, and for every new worktree, the first time;
- for each additional directory (`--add-dir`), at every start and every resume.

No hook fires until it is answered, so the card stays in Starting and shows "Waiting for your answer in the terminal". The question's default answer is "No, exit", which ends the session. Choose the option that accepts, and do not just press Enter.

## Known limits

- macOS on Apple silicon only. Linux and Windows are not supported.
- Terminal scrollback is not saved. After a restart the terminal shows what the session prints from then on.
- Tested with Claude Code CLI 2.1.273 to 2.1.326. Outside that range the session still launches, with a notice on the card that the version is untested. It may behave differently.
- Boards, columns and cards can be archived and restored from the Archived dialog.

## Development

Build, test and release instructions are in [docs/development.md](docs/development.md). The full specification is `BUILD_PROMPT.md`, and the plan and decisions are in `docs/`.

`spike/` and `fixtures/spike/` are kept as the evidence of the Phase 0 spike. They are not part of the app.

## Licence

MIT. See [LICENSE](LICENSE).
