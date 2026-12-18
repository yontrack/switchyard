# Switchyard

Switchyard is a desktop app that manages AI coding sessions as cards on kanban spaces. Each card holds a prompt, a working directory and a live terminal running the Claude Code CLI. The badge on a card shows what its session is doing: running, needs permission, waiting for you, stuck, ended.

It is a front end for the Claude Code CLI that is already installed on your Mac. It never calls a model API itself.

![A Switchyard space with the Notes column on the left and cards in all five state columns, Draft, Working, Needs me, Stopped and Ended, with the left panel expanded](docs/images/space.png)

## Requirements

- macOS 15 or later on Apple silicon. Intel Macs are not supported.
- The [Claude Code](https://code.claude.com/docs) CLI (`claude`) installed and logged in. Switchyard starts it; it does not install it or log it in.
- [Homebrew](https://brew.sh) to install.

## Install

```sh
brew install --cask yontrack/switchyard/switchyard
```

Use the full name. Since Homebrew 6, a tap that is not official is not trusted by default. Installing by the fully qualified name trusts this one cask only. If you prefer the short name, run `brew trust yontrack/switchyard` first.

The cask installs a prebuilt, signed `Switchyard.app` into `/Applications`, from the GitHub release of that version. It does not compile anything on your machine.

### Moving from the formula

Up to 0.2.10, Switchyard was a Homebrew formula: the app stayed in Homebrew's Cellar and started with the `switchyard` command. If you installed it that way, move to the cask once:

```sh
brew update
brew uninstall --formula switchyard
brew install --cask yontrack/switchyard/switchyard
```

Quit Switchyard first. `brew upgrade` cannot make this move, since the cask is not installed yet: it stops with `Cask 'switchyard' is not installed`. `brew update` reports that the formula has become a cask; if you trust the whole tap, it installs the cask itself, and the next two commands only tidy up. If you had linked the app into `/Applications`, the cask replaces the link with the app. Your spaces, cards and settings stay where they are. The `switchyard` command goes away with the formula.

## First launch

Open Switchyard from Launchpad, Spotlight or the `/Applications` folder, like any other app.

The first time Switchyard shows a desktop notification, macOS asks whether to allow notifications from it.

The app is signed ad hoc, not with an Apple Developer ID, and it is not notarized. Homebrew marks everything a cask downloads with the quarantine flag, which would make Gatekeeper refuse the app at its first launch, so the cask removes that flag from `Switchyard.app` right after installing it (its caveats say so). The CI that releases each version installs the cask on clean runners and checks that the flag is absent and that the app starts. If macOS does show a warning anyway, open System Settings, Privacy & Security, and choose Open Anyway for Switchyard.

Because the signature is ad hoc, it changes with every release. macOS may ask again for permissions it had granted, after `brew upgrade`.

## Using Switchyard

### Spaces, columns and repositories

A **space** groups the cards of one project. The left panel lists your spaces, then the views across spaces, with **New space**, **Archived** and **Settings** at the bottom.

1. Press **New space**, name it, and add one or more git repositories with **+ Add repository**. One of them is the default, preselected on new cards.
2. **Space settings** edits the repositories: display name, the branch prefix (`sy/` by default) and where new branches start (`origin/main` for a newly added repository; clear the field to start from the repository's `HEAD`).

Each space has an **icon**: two characters on a colour, in the left panel and on its cards in views. By default the characters are the initials of the space's first two words (`Mobile app` gives **MA**, `yontrack-switchyard` gives **YS**) or the first two letters of a one-word name (`Switchyard` gives **Sw**), and the colour is picked from the space. To tell apart spaces that still look alike, set the **Letters** (one or two) and the **colour** under **Icon** in Space settings. **Reset** returns to the defaults.

![Space settings with the Icon section at the top: the preview, the Letters field set to SF and the colour, here a light amber with dark letters, above the repositories](docs/images/space-icon.png)

Every space has the same five columns, in this order: **Draft**, **Working** (starting, running), **Needs me** (needs permission, waiting for me, stuck, failed), **Stopped** and **Ended**. They cannot be added, renamed or reordered. A card sits in the column of its session state, and the badge on it still shows the exact state. Only a change of state moves a card. There is no dragging of cards, and inside a column, and in every view, cards are in creation order, oldest first, so they never jump around. A new card lands at the bottom of Draft.

**Stopped** and **Ended** both mean the session is over, for different reasons:

- **Stopped**: Switchyard ended it, because you quit the app or it crashed. Nothing was decided, so the card waits in Stopped and **Resume session** continues the same conversation.
- **Ended**: you decided it: the **Stop** button, `/exit`, or the CLI closing normally.

The **Ended** column has **Archive all**, which asks first and gives the count, and **Remove worktrees…** for the cards in it.

All five columns, and the **Notes** column of the space (see [Notes on a space](#notes-on-a-space)) to their left, fit side by side at a window width of 1280 px, even with the left panel expanded. A narrower window scrolls the space sideways.

![The same space with the left panel collapsed to its icon rail: the space monograms, the view icons with their counts, and the New space, Archived and Settings icons](docs/images/rail.png)

The left panel collapses to a narrow rail of icons with the button at its top, with the logo when collapsed, or with **⌘\**. The rail keeps the counts, and the amber badge of Needs me. Every icon has a tooltip. The panel remembers its state.

### Claude profiles

Some setups keep a separate Claude configuration, for example a work profile with its own settings, login and history, in a folder such as `~/.claude-work`. That folder is what Claude Code calls `CLAUDE_CONFIG_DIR`. Switchyard can run a space's sessions under it:

1. In **Settings**, on the **Claude profiles** tab, add a profile: a name and its folder. The folder must already exist. Switchyard never creates it and never writes in it.
2. In **Space settings**, pick the space's **Claude profile**. **App default** follows the **Default Claude profile** chosen in Settings. **Default** is your usual `~/.claude`.
3. A space that uses a profile shows its name in the header. An open card shows the profile its session runs under.

A card keeps the profile it was first started with: resuming it always uses that folder, even after the space's profile changes, because the conversation and the login live there. Restarting a card starts a new conversation under the space's current profile. A profile used by a space, or chosen as the app default, cannot be deleted.

Log a new profile in once, from a terminal: `CLAUDE_CONFIG_DIR=~/.claude-work claude`, then `/login`. A card started under a profile with no login shows Claude Code's own login prompt in its terminal instead. Switchyard never handles credentials.

### Instructions

Instructions are text that Switchyard adds to Claude's system prompt in every session it starts or resumes, for example house rules shared by a team. They come on top of Claude Code's own prompt and of your `CLAUDE.md` files, and nothing is written to the repository.

- **Global instructions** are on the **Instructions** tab of **Settings**. **Space instructions** are in **Space settings**, under **Instructions**.
- At each level, type the text in the box, point to a git repository, or both. A repository source is a URL (`https://`, `ssh://`, `git@host:owner/repo.git` or `file:///…`), an optional branch or tag (the default branch when empty) and a path: a Markdown file, or a folder whose `.md` files are joined in name order (the repository root when empty).
- The order is: global repository, global text, space repository, space text. Claude is told that space instructions win where they conflict. Tick **Ignore global instructions** for a space where the global rules do not fit.
- **Preview effective instructions**, in Space settings, shows exactly what a session on that space receives, with each repository's commit.

![The Instructions tab of Settings: a repository URL, the default branch and the team-rules folder, the commit fetched under a minute ago, and one line of inline text](docs/images/settings-instructions.png)

![The effective instructions of the Storefront space: the global part from the team-rules folder and the inline text, then the space part from backend.md, and the two sources with their commits](docs/images/instructions-preview.png)

Switchyard fetches a repository when you save it, when you press **Refresh**, and each time a card starts or resumes, with your own git and its credentials (SSH agent, credential helper or `gh auth setup-git`). It never asks for or stores a password, and refuses a URL that contains one. A fetch that takes more than 10 seconds or fails falls back to the last copy fetched, and the card says so. With no copy yet, the session starts without that source.

Changes apply to new sessions and to resumes. A running session keeps the instructions it started with. Instructions are sent with every request, so keep them short: the editor warns above 32 KB, and a session does not start above 256 KB. Anyone who can push to the source repository can change what your sessions are told; point to a tag for a fixed version.

### Cards

Press **New card** (or **+ Add card** at the bottom of the Draft column) and fill in:

- **Title**. It also names the branch: the branch prefix plus the title, until the card first starts.
- **Agent**: Claude Code, or Generic terminal with a command of your choice.
- **Model** and **Permission mode**: leave them empty to use the CLI's defaults. Settings holds the defaults for new cards.
- **Repositories**: the space's repositories this card works on. Each checked one gets its own git worktree, on the card's branch, created when the card starts. The first is the session's working directory; the others are added with `--add-dir`.
- **Draft prompt**: optional, and editable until you start. It is saved as you type.
- **Attachments**: images, PDFs or any other file, added under the prompt with **Attach files**, by dropping files on the prompt, or by pasting an image into it. Each file is copied into Switchyard's data directory, at most 20 files of 20 MiB each per card. When the card starts, the list of their paths is added below the prompt and Claude may read them without asking. A warning marks a file Claude cannot read, such as a `.zip` or `.heic`, or a text file over 256 KiB; only its path is passed. Attachments can be changed while the card is a draft, or when it can be restarted.

![A draft card's panel: under the prompt, a sketch with its thumbnail, a PDF spec and a .zip marked with a warning, and the Attach files button](docs/images/draft-attachments.png)

Creating a card does not start it. Press **Start** in the header of the card's panel. Switchyard creates the worktrees and launches `claude` in a terminal inside the panel, with your prompt.

![An open card: its live Claude Code terminal fills the panel](docs/images/card-terminal.png)

Click a card, or press Enter on it, to open its panel on the right. In a space, the other columns then give way: the space shows one column at a time, with a switch above it (`Draft 2 · Needs me 3 · Working 2 · Stopped 1 · Ended 2`) that starts on the card's column. Click a name in the switch, or press **⌥⌘←** and **⌥⌘→**, which work in the terminal too. The column does not follow the card if its state changes, so the screen stays still; click the state under the card's title in the panel to go to the column it is in now. Closing the panel, or clicking the space's name above the columns, brings the five columns back.

![A card opened from a space: the space is a single column, Needs me, under its switch, and the card's panel shows the flag message under the title](docs/images/card-open.png)

The panel never takes more width than leaves the column strip 300 px. A card's flag message sits under its title in the panel. While a session runs, its live terminal fills the panel. The header keeps the title, the badge and the session button that applies (Start, Stop, Resume session or Restart session). **Details** in the header shows the rest on demand: the model, the start time, the API-equivalent cost estimate, the branch and worktree, the repositories, the prompt and setup, tags and colour, session details, and the Move to space, Archive and Delete buttons. A card with no terminal shows its details by default. Every button has a tooltip.

You type in the terminal exactly as in your own: Switchyard does not answer anything for you. Shift+Enter adds a new line to the prompt instead of sending it. Cmd+click a link in the terminal to open it in your default browser; only `https://` and `http://` links open. The panel can be widened by dragging its left edge, or expanded to the full window with **Expand**.

### Notes on a card

A card can hold any number of private notes, at any moment of its life: in Draft, while it works, once it ended. Press **Notes** in the card panel's header (it shows the count, `Notes 3`) or **⌥⌘N**, which also works in the terminal. The pane opens under the header, above the terminal, and ⌥⌘N puts the cursor in it. The pane remembers, card by card, whether it was open, and you can drag its bottom edge to resize it, up to 40% of the panel, for every card.

![An open card whose Notes button, showing 3, is pressed: the Notes pane lists three notes, newest first, each with its time, one marked edited and one containing a link, and the card's face in the space shows a note icon with the count 3](docs/images/card-notes.png)

- **+ New note**, or **⌘↩** in the pane, adds a field at the top and puts the cursor in it. A card with no notes shows one empty field: just type. A note is only stored once it has text.
- Notes are plain text and saved as you type, and when you leave the field or close the pane. Each note shows Saving… then Saved, and a failed save shows its error under the note and keeps your text. A note is capped at 64 KB.
- Each note shows when it was written, and "edited" with its time when you changed it afterwards. Notes are listed newest first, and an edit does not move a note. **⌘-click** a link in a note to open it in your default browser.
- Clear a note's text and leave the field to delete it. The trash icon deletes it too, after an inline **Delete note? Delete / Cancel**.
- A card in Full shows a note icon with its count. The Archived list shows the count of each archived card, and the notes come back editable when you restore it. Moving a card to another space keeps its notes. Deleting a card deletes its notes, and its confirmation says how many.
- Notes are private. They are never sent to Claude, never put in the prompt or the session, and never written to the logs.

### Notes on a space

![The Storefront space with a Notes column of four notes to the left of Draft, and a + New note button at the top of the column](docs/images/space-notes.png)

A space has its own **Notes** column, in a warm tint to the left of Draft, for the things you have not turned into cards yet: an idea, a bug seen in passing, a question. It shows on the space's board only, not in the views across spaces, and not while a card is open (the panel then shows one column, and ⌥⌘← and ⌥⌘→ never step to Notes).

- **+ New note** at the top of the column, or **⌥⌘J**, adds a note and puts the cursor in it. The note is only stored once it has text; leave it empty and it disappears.
- **Click a note** to edit it in place. Notes are plain text, saved as you type and when you leave the field (**Esc** or a click elsewhere finishes). Clear a note's text and leave it to delete it. A note is capped at 64 KB.
- **Reorder** by dragging a note up or down, or with **⌥↑** and **⌥↓** on a focused note, or **Move up** and **Move down** in its **⋯** menu. New notes go to the top.
- **Delete** (the trash icon, shown when you hover or focus a note) deletes at once and offers **Undo** in a toast.
- **Start task** (also shown on hover or focus, or **⌘↩** while editing) turns the note into a Draft card. A one-shot run of Claude Code on Haiku writes the card's title from the note, shown on the note as "Haiku is naming the card…" while it works (up to about 30 seconds, and the note cannot be edited meanwhile). The note's text becomes the card's prompt, unchanged, and the note is deleted. The new card is a Claude Code card with the default model, permission mode and Remote Control of **Settings**, in the space's default repository, and it lands in Draft with a brief highlight. A toast says "<title> is in Draft" with **Undo**, which deletes the card and puts the note back where it was. If Haiku does not answer in time, or Claude Code is not available, the title is the note's first line and the toast says so.
- A **card's note** can move to its space: the **Move to space notes** button beside the trash icon in the card's Notes pane takes the note off the card and puts it at the top of the space's notes, with its text and times. It offers no undo, since nothing is lost.
- Space notes are private, with one exception: pressing **Start task** sends that note's text to Claude Code for the title, and the run is billed to your Claude account like any use of the CLI. Switchyard does not track or show its cost. Archiving a space keeps its notes.

### A shell in a card's worktree

A card that is working or needs you can open a plain shell in its folder (its worktree, or the existing folder it uses), without leaving Switchyard and without a second terminal window. Press the terminal button at the top right of the card's face, **Shell** in the card panel's header, or **⌥⌘T**, which also works inside the terminals. The shell opens in a pane under Claude's terminal, so you can watch Claude work while you run your own commands. A teal dot on the card's button means its shell is running.

![An open running card: Claude's terminal above, and below it the shell pane, in the card's worktree, showing the output of git status and ls; the card's terminal button carries a teal dot](docs/images/card-shell.png)

- The shell is your own: your `$SHELL`, started as a login shell, in the card's primary folder only. Claude's variables (the card ID, the hook token, the profile folder) are not passed on, so a `claude` you run in it uses your default profile.
- **It is not linked to the card's session.** It is not a session, it never changes the card's state, sends no notification, keeps no cost and writes nothing to the logs or the database. It keeps running when Claude finishes, and the card's button stays on an ended card while it does.
- A card has one shell, at most, and each card can have its own. Drag the handle above the pane to resize it (the height is remembered for every card, like Notes), and **⇱** gives the shell the whole panel and **⇲** gives the split back. **Terminal app** in the pane's header opens the same folder in the terminal application chosen in Settings.
- **Hide and close are different.** The chevron, **Shell** and **⌥⌘T** hide the pane and the shell keeps running; Switchyard remembers, card by card until you quit, whether its pane was shown. **✕** ends the shell, and asks first only when a command is running in it. Typing `exit` ends it too, and the pane closes by itself.
- Archiving or deleting the card, archiving its space and removing its worktree end its shell without refusing; the confirmation says "Its shell will be closed." Quitting asks when a shell is running a command, and ends every shell. Nothing comes back after a restart.
- A shell opens only while the card is in Working or Needs me. A card in another state can show a shell that is still running, but cannot start one.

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
| Stopped | Switchyard ended the session: you quit the app, or it crashed. Resumable. |
| Ended | The session closed normally, or you stopped it. |

![A card whose badge reads Needs permission, with the permission question in its terminal](docs/images/needs-permission.png)

Needs permission, Waiting for me, Stuck and Failed also show a desktop notification and a toast in the app; clicking the toast opens the card. Each kind can be turned off in Settings, where the thresholds of Stuck are set too. The **Needs me** view gathers the cards that wait for you, across all spaces.

### Stopping, resuming and finishing

- **Stop** ends a live session. **Resume session** continues it later, with the same conversation, model and directories. If it cannot be resumed (for example the CLI never really started), **Restart session** starts a new one from the draft prompt.
- **Move to space** sends a card to another space. It is the only way to move a card by hand.
- **Archive** hides a card or a space. **Archive all** in the Ended column archives its cards at once. The **Archived** dialog restores them. **Delete** removes a card with its session history and cost record, after asking. The Archive and Delete dialogs of a card that has a worktree carry an **Also remove its worktrees** checkbox: ticked by default on Delete, unticked on Archive. A card without a worktree is archived at once, as before. Branches are always kept.
- A worktree is removed from the card's details, with **Remove worktree**. Its branch is kept. If it has uncommitted changes, Switchyard asks a second time.
- The **⋯** menu of a space has **Remove worktrees…** for every card of the space, archived cards included. The **Ended** column has it for the cards currently in it. The dialog lists the worktrees (their paths, how many have uncommitted changes) and nothing is archived. The **Archive space** dialog has the same **Also remove its worktrees** checkbox, unticked by default.
- When any worktree about to be removed has uncommitted changes, a second dialog lists them with their changed-file counts and offers **Remove anyway**, **Keep them** (the clean worktrees go, the dirty ones stay on disk, and the card or space is still archived or deleted) or **Cancel** (nothing is removed and the card or space stays as it was). Worktrees are removed first: if a removal fails, the card is not archived or deleted and the error is shown. A card with a running session is skipped and reported; archiving a space stops if one of its cards is running.
- Unarchiving a card keeps its worktrees removed. The next **Start** or **Restart session** creates them again on the kept branch, at the same path.
- The card's details show the path of its worktree once, at the top, with **Copy path** and **Open in terminal**. Open in terminal opens that folder in Terminal, or in the terminal application set in Settings, under External tools (an application name such as iTerm or Ghostty, or a bundle ID). It appears once the worktree exists, and not after it is removed.

### Keeping the Mac awake

Turn on **Keep the computer awake while a session is working** in Settings, on the **Notifications and timers** tab under Power, and the Mac does not go to sleep on its own while a session is starting, running or stuck. Sessions that wait for you do not count, so once every session waits for you the Mac may sleep again. The display still turns off and locks as usual, and closing the lid still puts the Mac to sleep. While it is in effect, a coffee cup with **Awake** shows at the bottom of the sidebar; its tooltip says how many sessions are working. `pmset -g assertions` lists it as `Switchyard: N sessions running`. It is off by default.

### Remote Control

A Claude Code card can also be watched and driven from claude.ai or the Claude app, with Claude Code's own Remote Control. The session still runs on your Mac, in the card's terminal; Remote Control only lets you reach it from elsewhere. It needs Claude Code signed in with a claude.ai subscription: an API key, a long-lived token, Bedrock, Vertex or Foundry, or a policy that turns Remote Control off does not work, and the CLI says so in the terminal.

- **The switch.** The New card dialog and the card's details have a **Remote Control** switch (Claude Code cards only). It is off by default; **Turn on Remote Control for new cards** in Settings, on the **Notifications and timers** tab, sets the default for new cards. When the switch is on, the session starts, and resumes, with Remote Control requested, named after the card.
- **A card that is already running.** Switch it on or off at any time, and nothing is stopped or restarted. Switchyard waits until the card is **Waiting for me**, so it never cuts into a turn, and then types `/remote-control` for you. The details say "Will turn on when the card is waiting for you."
- **Turning it off.** The CLI has no plain off command. Switching it off on a connected card opens the CLI's Remote Control panel in the terminal once the card waits for you, and you disconnect there. The details say so.
- **The badge.** A small **Remote** badge shows on the card, in Full and in Reduced, and in the terminal header while Remote Control is connected. It follows what the CLI reports, so it also shows when you typed `/remote-control` yourself, and it updates at the CLI's next hook event or status line, not instantly.
- **Requested but not active.** If the switch is on and the CLI has still not connected after about half a minute, the card shows "Remote Control requested but not active. See the CLI's message in the terminal."

![An open card whose terminal header shows the Remote badge: its session can also be driven from claude.ai or the Claude app](docs/images/remote-control.png)

### Views, filters, flags and favourites

The left panel lists seven **views** that span every space, always the same. Each is a list in creation order, oldest first, with its count. Needs me turns amber while its count is above 0. Each card in a view shows its space's name after the space's icon, the same as in the left panel.

| View | Cards |
| --- | --- |
| Needs me | Needs permission, waiting for me, stuck or failed. |
| Working | Starting or running. |
| Stopped | Stopped. |
| Recently ended | Ended in the last 24 hours. |
| Drafts | Not started yet. |
| Flagged | Every flagged card. |
| Favourites | Every favourite card. |

Each view has a **Spaces** filter to list the cards of some spaces only. One filter is shared by all the views and remembered between launches. The counts in the left panel ignore it, so a filtered view never hides a card from the Needs me badge.

The filter bar, in spaces and in views, searches the cards and filters them by state, model, repository and tag, and has a **Flagged** toggle that keeps the flagged cards and a **Favourites** toggle that keeps the favourite cards. Tags are created with the space's **Tags** button and set on a card in its panel.

The **Full / Reduced** switch in the header of spaces and views picks the card face: Full is the whole card, Reduced only the title (with the space's icon and name, in views), the state badge and, while Remote Control is connected, the Remote badge. It applies to every space and view, with or without an open card, and is remembered. Full is the default.

**Flags** mark a card you want to find again. Flag a card with the **Flag** button in its panel, or **Flag…** in its **⋯** menu. The popover takes an optional message of up to 200 characters, and lists the 10 messages you used last, shared by all cards: pick one to fill the field, edit it if you like, then press **Flag**. **Clear flag** removes it. A flagged card shows a flag icon by its title, with the message under it in Full (see Test the coupon rules in the first screenshot). A flag never moves the card, and stays through state changes, archiving and moving to another space. It sends no notification and is never sent to the session.

**Favourites** keep the cards you come back to often in one place, across every space. Press **Favourite** in a card's panel, or choose **Add to favourites** in its **⋯** menu; the same places remove it (**Remove from favourites**). A favourite card shows a gold star by its title, in Full and in Reduced, and is listed in the **Favourites** view. Like a flag, a favourite never moves the card, stays through state changes, archiving and moving to another space, and is never sent to the session. A card can be both flagged and a favourite.

### Importing GitHub issues

**Import issues** on a space lists the open issues of its repositories that are on GitHub, through your own `gh` CLI (installed and logged in with `gh auth login`). Narrow the list by title, labels or milestone (or issues with no milestone), then tick issues one by one or with **Select all**, which ticks every issue listed. Issues already on the space are left out of the list; the count line says how many. Then pick a prompt template (placeholders `{{number}}`, `{{title}}`, `{{url}}`, `{{repo}}`). Each issue becomes a card in Draft titled `#<number> <title>`, at most once per space. When the card starts, the issue link is added above its prompt, so Claude can read the issue itself.

## Upgrade

```sh
brew update
brew upgrade --cask switchyard
```

Homebrew quits Switchyard before replacing it. Quitting stops running sessions, which stay resumable (see Quitting below).

## Uninstall

```sh
brew uninstall --cask switchyard
brew untap yontrack/switchyard       # optional
```

This leaves your data in place, and so does `brew uninstall --zap --cask switchyard`, which also trashes the app's caches and preferences: the data directory holds the git worktrees of your cards, which can carry uncommitted work. To delete your data too, remove the data directory below.

## Where your data lives

In the per-user data directory: `~/Library/Application Support/io.github.yontrack.switchyard`. It holds the SQLite database (spaces, cards, prompts, settings, instructions), the copies of files attached to prompts, the cached copies of instruction repositories, the log files, and the git worktrees the app creates for cards.

Switchyard writes nothing under `~/.claude`, or in the folder of a Claude profile, and never edits your Claude settings. Each session gets its configuration through command-line flags and environment variables at launch. The Claude Code CLI writes its own transcripts and state, as it always does.

## Privacy

- The app listens for the CLI's hook events on the loopback interface only, and each launch uses a new token. Other machines cannot reach it.
- Prompts, notes and terminal content stay in the local database and out of the logs. Card notes are never sent to Claude, and a space note only when you press Start task on it.
- Switchyard does not read, store or send your Claude credentials or tokens.

## Cost figures

The cost on a card is an **API-equivalent estimate**. It is the CLI's own figure, read from its status line and its cost record. Switchyard has no price table and calculates nothing itself. It is not a bill. A subscription plan is not charged per token.

## Quitting

- Cmd-Q, the Quit item of the app menu and the window's close button ask for confirmation when sessions are running. The confirmation also lists the shells that are running a command, and confirming stops the sessions and ends those commands. Shells sitting idle at their prompt close silently, and no shell comes back at the next launch.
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
- Spaces and cards can be archived and restored from the Archived dialog.

## Development

Build, test and release instructions are in [docs/development.md](docs/development.md). The full specification is `BUILD_PROMPT.md`, and the plan and decisions are in `docs/`.

`spike/` and `fixtures/spike/` are kept as the evidence of the Phase 0 spike. They are not part of the app.

## Licence

MIT. See [LICENSE](LICENSE).
