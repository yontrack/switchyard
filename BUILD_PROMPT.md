# Build prompt: Switchyard

## 1. Mission and product

You are the orchestrator for building `Switchyard`, a desktop app that manages AI coding sessions as cards on kanban boards. Build it with the team of subagents defined in section 4.

The app is a front end for the Claude Code CLI already installed on my machine. It never calls a model API itself. It uses my existing Claude subscription login through the CLI.

Core concepts:

- **Board**: a named set of ordered columns. Boards are independent of repositories, and I create as many as I want.
- **Column**: a workflow stage that I define and reorder. Columns belong to me, not to the session state.
- **Card**: one coding session. It holds a title, a draft prompt, tags, a colour, an agent, a model, its repositories and its session history.
- **Session state**: a live, machine-driven badge on the card. It is separate from the column.
- **View**: a saved filter across all boards, such as "everything running".

Opening a card expands it into a real terminal running the CLI. I interact with it exactly as I would in my own terminal.

macOS on Apple silicon is the only target for now. Windows and Linux are out of scope for version 1. Platform-specific code still goes through one platform module.

## 2. Requirements

### Boards and cards

- Create, rename, reorder and archive boards, columns and cards.
- Drag cards between columns and move them between boards.
- Tags have a name and a colour. A card can carry several tags and one card colour.
- The card face shows title, state badge, agent, model, tags and elapsed time.
- Filter and search cards by text, tag, state, model and repository.

### Layout

The main window has three areas. A reference image of the approved mockup is at `docs/design/layout-a.png`.

- **Sidebar**, on the left: the boards with their card counts, then the cross-board views with a highlighted count on Needs me, then New board.
- **Board**, in the centre: the board title, tag filters, search and New card on top. Below, my columns sit side by side with their cards, and scroll sideways when they overflow.
- **Card drawer**, on the right: it opens when I select a card and keeps the board visible. It shows title, state badge, model, start time and estimated cost, then the repositories with their worktrees, then the live terminal, which takes most of the height.

The drawer is resizable and can expand to the full window for long terminal work. The theme is dark by default.

### Sessions

- A card starts in the Draft state with no process. I can write and refine its prompt there for as long as I like.
- Starting a card launches the CLI in a pseudo-terminal, in the card's working directory, with the chosen model and the draft prompt.
- The expanded card shows the live terminal with full keyboard input, scrollback, resize, copy and paste.
- Several cards run at once. Closing a card's view never stops its session.
- Quitting the app stops the processes after a confirmation. On relaunch, each card offers to resume its session by ID.

### Session state

| State | Meaning | Signal |
| --- | --- | --- |
| Draft | Prompt being written, no process | App-side only |
| Starting | Process launched, not ready yet | From spawn until the session start event. If none arrives within a timeout, for example because the CLI waits at its folder trust dialog, the card says to answer the prompt in the terminal |
| Running | The agent is working | Prompt submitted, or tool activity |
| Needs permission | The agent waits for me to approve an action | Permission request event. It ends on the first of: the next tool, stop or permission event, the transcript denial record, or a status line payload received after the request |
| Waiting for me | The turn finished and my input is expected | Stop event, or the transcript record of an interrupt or a denied permission, which fire no hook |
| Stuck | Running, but silent or failing repeatedly | No signal from the CLI (hook event, status line payload or new transcript record) for a configurable time (default 5 minutes), repeated tool failures (default 5 in a turn), or a rate limit. Terminal output is not a signal, because it never goes quiet during a turn. While a tool is in flight the silence timer pauses, and a separate tool timeout (default 15 minutes) applies |
| Failed | The process exited with an error | Exit code |
| Ended | The session closed normally | Session end event, clean exit, or a stop requested by the app |

The badge updates within one second of the signal. A change to Needs permission, Waiting for me, Stuck or Failed raises a desktop notification, which I can switch off per state.

### Cost and metadata

- Card details show on demand: model, start time, active duration, token counts and cost.
- I am on a subscription, so label cost as an "API-equivalent estimate". Never present it as a bill.
- Show totals per board and per view.

### Repositories and worktrees

- A card has one primary working directory and any number of additional directories, which may be different repositories.
- For each repository, a card either works in place or in a new git worktree on a new branch that the app creates.
- Several cards can use different worktrees of the same repository at the same time.
- Warn when two active cards share one working directory without worktrees.
- Removing a worktree needs confirmation. If it has uncommitted changes, refuse unless I confirm a second time.

### Cross-board views

- Built-in views: All running, Needs me (Needs permission, Waiting for me, Stuck, Failed) and Recently ended.
- Custom views saved from any filter, shown as a list or as a board grouped by state.

### Other agents

- All CLI-specific behaviour sits behind an agent adapter interface.
- Version 1 ships two adapters. Claude Code is complete. Generic terminal runs any command and derives state from the process and terminal activity only. The second adapter proves the interface.

### Out of scope for version 1

Team sharing, remote sessions, a diff review screen, issue-tracker imports, auto-update and a custom chat renderer.

## 3. Architecture and stack

These decisions are fixed unless Phase 0 proves one unworkable. In that case, stop and ask me.

- **Shell**: Tauri 2, with a Rust core and a web front end.
- **Front end**: React, strict TypeScript, Vite, xterm.js for terminals, and a maintained drag-and-drop library.
- **Core**: Rust, with `portable-pty` for pseudo-terminals and SQLite with versioned migrations for persistence.
- **Layout**: `core/` for Rust, `ui/` for the front end, plus `docs/` and `fixtures/`.

### CLI integration contract

- Launch the real `claude` binary interactively in a pseudo-terminal. Do not use print mode or the Agent SDK for the session itself.
- Never edit my global or project Claude settings. Inject per-session configuration at launch, through CLI flags or environment, such as a settings file passed on the command line.
- Receive lifecycle signals through Claude Code hooks that send events to a local endpoint owned by the app. Bind it to loopback or a local socket, and require a per-launch token. Every hook is a command hook that runs `switchyard-relay`, a small separate binary shipped with the app, which forwards the event to the endpoint.
- Never force `disableAllHooks` off. If no session start event arrives, show a degraded-mode notice on the card and fall back to the transcript and process signals.
- The adapter may tail the session transcript, read-only, as a signal source. Its format is undocumented, so the adapter names a tested CLI version range and checks `claude --version` at launch.
- Build the child environment from an allowlist, and resolve `claude` on `PATH` even when the app is launched from Finder.
- Tag every launched session with its card ID, so events map to cards.
- Derive state from hook events first. Use terminal activity and process exit only as fallbacks.
- Take model and cost from the CLI's own data, such as the status line payload or the session transcript. Prefer the CLI's own cost figure over a price table of ours.
- If the status line becomes a data source, keep my existing status line output by chaining to it.
- Pass additional repositories with the CLI's additional-directory option.
- Choose the session ID at first launch, and resume with the CLI's resume-by-session-ID option. Pass the model and the additional directories again on every resume.
- The app never reads, stores or transmits my credentials or tokens.

CLI flags, hook event names and payload fields change between versions. Verify each one against `claude --help` and the current documentation at https://code.claude.com/docs before coding. Record the CLI version tested. Do not rely on memory.

### State machine

One pure state machine in the core maps events to the states in section 2. It is deterministic, unit-tested from recorded event fixtures, and the only writer of card state.

### Data

Persist boards, columns, cards, tags, views and session records: session ID, agent, model, directories, worktrees, timestamps and cost snapshots. Keep an event log per session. Do not persist terminal scrollback in version 1, since the CLI's own transcript is the record.

## 4. Agent team and models

You, the orchestrator, run on Opus. You plan, write briefs, own the contracts, integrate and decide. You do not write feature code yourself.

Create these subagents as files in `.claude/agents/`. Set the `model` alias in each file's frontmatter, and give each agent only the tools it needs.

| Agent | Model | Owns |
| --- | --- | --- |
| architect | opus | The Phase 0 spike, decision records, and the contracts in `docs/contracts/`. Writes no feature code. |
| core-engineer | sonnet | Rust core: pseudo-terminal manager, process lifecycle, persistence, commands exposed to the UI. |
| adapter-engineer | sonnet | Agent adapters: launch configuration, hook receiver, state machine, model and cost extraction, worktrees. |
| ui-engineer | sonnet | Front end: boards, cards, drag and drop, terminal view, views, notifications. |
| test-engineer | sonnet | Fake CLI, fixtures, unit and end-to-end tests. |
| reviewer | opus | Independent review at each gate. Read, search and test tools only. Never edits code. |
| release-engineer | sonnet | GitHub Actions pipeline, security scans, release workflow and the Homebrew tap. |

The reviewer sees only the repository and the contracts, never the engineers' reasoning. That keeps the review independent.

Every brief you send states:

- the goal, in one or two sentences;
- the files the agent owns, and the files it must not touch;
- the contracts to follow, by path;
- the acceptance tests;
- the return format: summary, files changed, test output, deviations, open questions.

Subagents start with no memory of this prompt. Put shared rules in `CLAUDE.md`, and reference everything else by path.

## 5. Phases and gates

Work through the phases in order. At each gate, run the reviewer, fix what it finds, update `docs/plan.md`, then stop and wait for my approval.

### Phase 0: setup and spike (architect)

1. Write `CLAUDE.md` with the rules from sections 6 and 7, and the agent files from section 4. Then ask me to restart the session so the agents load.
2. Prove these with the real CLI, in throwaway code: pseudo-terminal launch, per-session hook injection without touching my settings, every state signal in section 2, model and cost extraction, additional directories, and resume by ID.
3. Prove the delivery path from section 7 with a placeholder app: published by CI, then installed with brew on a clean macOS runner and launched.
4. Write `docs/spike-report.md`: what works, the CLI version, the exact flags and payloads observed, and any requirement that has to change.

**Gate 0**: I review the spike report.

### Phase 1: foundations (architect, then test-engineer and release-engineer)

- A project scaffold that builds and opens an empty window.
- Contracts: the UI-to-core command API, the event protocol, the database schema, the adapter interface and the state transition table.
- A fake CLI: a script that stands in for the agent and emits the same hook events from a scenario file.
- The CI pipeline from section 7, green on main, with its security scans.

**Gate 1**: I review the contracts.

### Phase 2: parallel build (three engineers, each in a local git worktree, integrating into main several times a day)

- core-engineer: pseudo-terminal manager, persistence, commands.
- adapter-engineer: Claude Code and Generic adapters, hook receiver, state machine, cost.
- ui-engineer: boards, columns, cards, tags and terminal view, against a mocked core that follows the contract.
- test-engineer writes tests against the contracts while they build.

**Gate 2**: main is green in CI, and the reviewer reports on each area.

### Phase 3: integration

- Wire the UI to the core on main, behind a flag until it works end to end.
- Run the end-to-end scenario with the fake CLI, then once by hand with the real CLI.

**Gate 3**: I run the scenario myself.

### Phase 4: views, worktrees, packaging

- Cross-board views, notifications, worktree management, cost totals and resume on relaunch.
- The release pipeline from section 7, a first tagged release that installs with brew, and a README with install steps and known limits.

**Gate 4**: the definition of done in section 8.

## 6. Working rules

- **Verify, don't assume.** Check CLI behaviour against the installed version before building on it.
- **Contracts first.** Engineers code against `docs/contracts/`. Only you change a contract, and you tell every affected agent.
- **Protect my subscription.** Automated tests use the fake CLI only. The real CLI runs in the Phase 0 spike and in one manual check per gate. Run at most three subagents in parallel.
- **Protect my machine.** Never modify files outside this repository, except app data in the standard per-user directory and worktrees the app creates. Switchyard itself never writes under `~/.claude` or to `~/.claude.json`, and every `settings*.json` file stays byte-identical. The CLI that Switchyard launches writes its own transcripts and state there, which is expected. Reading the settings and the session transcript is allowed, read-only.
- **Keep the platform seam.** Paths, shells and pseudo-terminal handling go through one platform module. No time is spent on Linux or Windows code for now.
- **Report honestly.** No stubs presented as finished. Say what is untested or incomplete.
- **Decide and record.** Between gates, make reasonable decisions without asking, and log each in `docs/decisions.md` with its reason. Ask me only when a choice is costly to reverse.
- **Keep state on disk.** `docs/plan.md` always shows the phase, what is done, what is in progress, what is next and the open questions. A fresh session must be able to resume from it.
- **Commit small.** One logical change per commit, pushed straight to main once the local checks pass. Section 7 has the full rules.
- **Keep it local and private.** The hook endpoint is local only and token-protected. Prompts and terminal content stay in the local database and out of the logs.
- **Confirm destructive actions.** Deleting a card that has a session, or removing a worktree, always asks first.

## 7. Continuous integration, security, delivery and versioning

### Continuous integration

- Work trunk-based. Commit small and often, straight to `main`. No long-lived branches, and no pull requests in this repository apart from automated dependency updates.
- Every commit leaves `main` buildable. Hide unfinished features behind a flag, not on a branch.
- Run format, lint, type check and unit tests locally before each push.
- GitHub Actions validates every push to `main`: format, lint, type check, unit tests, end-to-end tests with the fake CLI, a build on macOS, and the security scans below.
- A red `main` stops the line. Whoever broke it fixes or reverts it before any new work starts.
- Parallel engineers may use local worktrees for isolation. Each one rebases on `main` and pushes after every green unit of work, several times a day.
- Keep the pipeline under ten minutes with caching, so frequent pushes stay practical.
- Pin third-party actions to a commit SHA, and give each workflow the least permissions it needs.

### Security scans

Run these in CI on every push to `main`, and again on a weekly schedule:

- vulnerability audits of the Rust and npm dependency trees;
- static analysis with CodeQL, for each of our languages it supports;
- secret scanning on the repository and in CI. Push protection is not required for now;
- a licence and source check on dependencies.

A finding of high or critical severity fails the pipeline. Never silence a finding without a written reason in `docs/decisions.md`. Check each tool's current language support before choosing it.

### Versioning

- Use semantic versioning, starting at 0.1.0. Nothing more elaborate is needed.
- Keep one source of truth for the version. The build copies it wherever else it is needed.
- A release is a tag `vX.Y.Z` on a green commit of `main`. I create or approve every tag.
- Keep a `CHANGELOG.md`, updated in the same commit as the change it describes.

### Delivery

- Publish through GitHub Packages or GitHub Pages only.
- On macOS the app installs with Homebrew from our own tap, and upgrades with `brew upgrade`.
- Default path: a formula in a tap repository, with prebuilt bottles for Apple silicon stored on GitHub Packages. Intel Macs are not supported. Fallback: a cask whose installer is served from GitHub Pages.
- The tag triggers a release workflow that builds, publishes and updates the tap, with no manual step.
- CI proves each release by installing it with brew on a clean macOS runner and launching it.
- Without an Apple Developer ID, sign ad hoc. Structure the workflow so that Developer ID signing and notarization switch on when I add the secrets. Document any first-launch step in the README.
- Creating the tap repository, or any other repository or package, needs my approval first.
- The tap repository may follow Homebrew's own pull-request flow for bottles.
- Homebrew's rules for third-party taps and for unsigned apps changed during 2026. Check https://docs.brew.sh before building on any of them.
- Linux and Windows are out of scope for version 1. They are not built or tested.

## 8. Definition of done for version 1

Version 1 is done when I can do all of the following on macOS.

- [ ] Install the app with brew on a clean Mac and launch it.
- [ ] Create two boards with different columns, and tags with colours.
- [ ] Draft a prompt on a card, leave it in Draft, come back later and start it.
- [ ] Open the card and get a real Claude Code terminal, where slash commands, permission prompts and interrupts work as in my own terminal.
- [ ] Watch the badge move through Running, Needs permission and Waiting for me within one second, with notifications.
- [ ] See a silent running session turn Stuck after the configured time.
- [ ] Read model, start time, tokens and estimated cost on a card, matching the CLI's own figures.
- [ ] Run one card across two repositories, and two other cards in separate worktrees of one repository.
- [ ] Find the right cards from both boards in the Needs me view.
- [ ] Quit, relaunch and resume a session from its card.
- [ ] Confirm my Claude `settings*.json` files are byte-identical before and after.
- [ ] Run another CLI on a card through the Generic terminal adapter.
- [ ] See all tests pass in CI without any call to the real CLI.
- [ ] See `main` green in GitHub Actions, security scans included, with no open finding of high severity.
- [ ] Find release 0.1.0 tagged, published and described in the changelog.

## Open decisions (notes for you)

The prompt assumes the middle column. Change the prompt wherever you pick the alternative.

| Decision | The prompt assumes | Alternative |
| --- | --- | --- |
| App name | `Switchyard`, decided | None needed |
| UI layout | Proposal A, the classic board, decided | None needed |
| Shell | Tauri 2 with a Rust core | Electron with node-pty: one language end to end, but a heavier app. Edit section 3 and the core-engineer row. |
| Sessions when the app quits | Stop, then resume by ID on relaunch | Keep them alive through tmux or a helper process: sessions survive, at the cost of more complexity. |
| Cost display | API-equivalent estimate | Tokens only |
| Stuck threshold | 5 minutes without activity | Any value; it is a setting in the app |
| Parallel subagents | 3 - must be configurable | 1 or 2, to spare subscription limits |
| Repository visibility | Public | Private: brew then needs a token to pull from GitHub Packages |
| Artifact hosting | Homebrew bottles on GitHub Packages | An installer on GitHub Pages behind a cask. GitHub Releases is the usual home for installers, if you allow it. |
| Signing and notarization | Ad hoc signing, no Apple Developer account | A Developer ID with notarization in CI: a paid Apple account, and no Gatekeeper warning |
| Licence | MIT | Add one to section 1 if you plan to publish |

Three assumptions carry the most risk, and the Phase 0 spike exists to test them: that hooks can be injected per session without editing your settings, that the CLI exposes a usable cost figure to a wrapper, and that an app without Apple notarization installs and opens cleanly through brew.
