# Switchyard

Switchyard is a desktop app that manages AI coding sessions as cards on kanban boards. Each card holds a prompt, a working directory and a live terminal running the Claude Code CLI. The badge on a card shows what its session is doing: running, needs permission, waiting for you, stuck, ended.

It is a front end for the Claude Code CLI that is already installed on your Mac. It never calls a model API itself.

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

In the per-user data directory: `~/Library/Application Support/io.github.yontrack.switchyard`. It holds the SQLite database (boards, cards, prompts, settings), the log files, and the git worktrees the app creates for cards.

Switchyard writes nothing under `~/.claude` and never edits your Claude settings. Each session gets its configuration through command-line flags and environment variables at launch. The Claude Code CLI writes its own transcripts and state, as it always does.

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
