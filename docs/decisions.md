# Decisions

Decisions made between gates, newest last. Each has a date and a reason.

## 2026-11-29: agent tool sets

Engineers get `Read, Grep, Glob, Bash, Write, Edit`. The architect, the adapter engineer and the release engineer also get web access, because they must check the CLI and Homebrew documentation. The reviewer gets `Read, Grep, Glob, Bash` only, so it cannot edit code. Bash stays on the reviewer because it has to build and run tests.

Reason: the build prompt asks that each agent get only the tools it needs.

## 2026-11-29: agent file format checked against the documentation

Frontmatter fields `name`, `description`, `model` and `tools` were checked against https://code.claude.com/docs/en/sub-agents with CLI 2.1.273. The aliases `opus` and `sonnet` are valid. The tool names `WebFetch` and `WebSearch` were not confirmed from the page text, which was truncated. They match the names this CLI exposes.

The same page says agent files in `.claude/agents/` are picked up without a restart. The build prompt asks for a restart anyway, so the plan keeps it.

## 2026-11-29: spike code lives in `spike/`

Throwaway code from Phase 0 goes under `spike/`, apart from `core/` and `ui/`, so it cannot be mistaken for feature code.

## 2026-11-29: push to `main` after each phase without asking

The owner's instruction. Work done in a worktree branch is pushed with `git push origin HEAD:main`. Tags, new repositories and packages still need approval.

## 2026-11-29: tap repository created

`yontrack/homebrew-switchyard`, public, approved by the owner. Public because `yontrack/switchyard` is public and a public tap lets brew install without a token.

## 2026-11-29: delivery spike uses a formula with bottles, and a C placeholder

The Phase 0 delivery proof follows the default path: a formula in `yontrack/homebrew-switchyard` with bottles on ghcr.io. The placeholder is a minimal C `.app`, not Tauri, because the properties under test (bundle, ad hoc signature, bottle, quarantine, launch) do not depend on the framework. A real Tauri build is checked in Phase 1. Details: `docs/spike/delivery.md`.

## 2026-11-29: owner approved running the delivery workflow

The owner approved running `spike-delivery`, which creates the package `ghcr.io/yontrack/switchyard/switchyard` and pushes the formula to the tap. The workflow stays manual-trigger only. The tap push needs the secret `TAP_PUSH_TOKEN`, which only the owner can create.

## 2026-11-29: macOS on Intel is dropped

The owner's decision. Bottles are built for Apple silicon only, and CI builds and verifies on arm64 macOS runners only. `BUILD_PROMPT.md` section 7 and `CLAUDE.md` are updated. The first delivery run had proven the Intel bottle too, so this is a scope choice, not a technical limit. It also removes the question of Intel runners ending in 2027.

## 2026-11-29: spike choices

- The CLI spike used Python's `pty` module, not `portable-pty`, because no Rust toolchain is installed and installing one writes outside the repository. `portable-pty` is checked first thing in Phase 1.
- Spike sessions used the `haiku` alias and trivial prompts, to spare the subscription.
- The spike launches the CLI with an allowlisted environment. Inheriting the environment of a parent Claude Code session contaminated the first run.

## 2026-11-29: reviewer findings at Gate 0

The reviewer found no blocker. Its should-fix items were folded into `docs/spike-report.md` and `docs/spike/delivery.md`. The fixture sequences are kept as recorded. Phase 1 enriches the fake CLI scenario format instead of rewriting them.

## 2026-11-29: Gate 0 approved, with seven decisions

The owner approved Gate 0 and every recommendation in `docs/spike-report.md`:

1. Rust is installed with rustup through Homebrew (1.100.1). It is keg-only, so commands add `/opt/homebrew/opt/rustup/bin` to `PATH`. The owner's shell profile is not edited.
2. The CLI is upgraded from 2.1.273 to 2.1.326. The `main`, `interrupt` and `deny` spike scenarios are rerun on it.
3. Switchyard never forces `disableAllHooks` off. Missing hooks give a degraded mode.
4. Every hook goes through a relay: the app binary in relay mode. No HTTP hooks.
5. The adapter may tail the session transcript, read-only, within a tested CLI version range.
6. Needs permission ends on the first of: the next hook, the transcript denial record, or a status line payload after the request.
7. The Stuck silence timer pauses while a tool is in flight. A separate tool timeout, 15 minutes by default, raises Stuck.

`BUILD_PROMPT.md` (state table, CLI integration contract, working rules) and `CLAUDE.md` are updated to match. The `~/.claude` rule now covers what Switchyard writes, not what the CLI writes.

## 2026-11-29: scaffold choices

- Tauri 2.13 stable, not the 3.0 alpha. React 19, Vite 8, Vitest 5.
- The version's single source is `[workspace.package]` in the root `Cargo.toml`. `tauri.conf.json` has no version. `scripts/sync-version.mjs` copies it into the `package.json` files and checks them in CI. *Superseded on 2026-11-30: the version is computed from `VERSION` and the tags, see "Yontrack, and releases from a GOLD promotion".*
- TypeScript stays on 6.0 because typescript-eslint does not support 7 yet.
- `ui/.npmrc` sets `legacy-peer-deps=true` to work around an npm 10.9 crash while resolving Vitest's optional peers.
- CI uses Node 24. Node 23 on the owner's machine works but is outside Vitest's supported range.

## 2026-11-29: CI and security scan choices

- `ci.yml` validates every push to `main`: checks on Linux, Tauri builds on macOS arm64, Linux and Windows, and an end-to-end job that says plainly when no suite exists.
- `security.yml` runs on every push and weekly: cargo-deny, `npm audit`, an npm licence check, gitleaks over the full history, and CodeQL for Actions, JavaScript/TypeScript and Rust. A `codeql-gate` job fails on open alerts of high or critical severity, because CodeQL alone does not fail a run.
- cargo-deny fails on a vulnerability of any severity, stricter than the rule, because most RustSec records carry no severity score.
- The minimum Rust version is raised to 1.100, the pinned toolchain, so `time` can move to 0.3.55 and clear RUSTSEC-2026-0009.

### Findings silenced, with reasons

- **RUSTSEC-2026-0194 and RUSTSEC-2026-0195** (`quick-xml` 0.38, denial of service on untrusted XML), ignored in `deny.toml`. The crate comes only through `plist`, a Tauri dependency that pins it, so it cannot be upgraded here. Tauri parses only the app's own bundle metadata, never untrusted XML. Remove both entries when `plist` allows `quick-xml` 0.41 or later. Revisit if the app ever parses plists from untrusted input.
- **MPL-2.0 exceptions** in `deny.toml` for `selectors`, `cssparser`, `cssparser-macros`, `dtoa-short` and `option-ext`: unmodified transitive Tauri dependencies. MPL-2.0 is file-level copyleft, compatible with shipping an MIT app. Exceptions are per crate, so a new MPL crate shows up for review.
- **npm build-tool licences**: MPL-2.0 (`lightningcss`) and CC-BY-4.0 (`caniuse-lite`) are allowed for `ui` development dependencies only. Neither ships in `dist/`.
- **CodeQL path exclusions**: `spike/**` is throwaway Phase 0 code that never ships, and `fixtures/**` is recorded data. Python is not scanned for the same reason. gitleaks has no exclusion.

## 2026-11-29: findings of the recheck on CLI 2.1.326

- **Permission mode.** Since 2.1.283 the CLI starts in auto mode where the model supports it, so permission dialogs are rare and a resume keeps the previous launch's mode. Decision: the card has an optional permission mode. When it is unset, Switchyard passes no `--permission-mode` on the first launch, so the owner's own settings and the CLI default apply. On resume it passes the mode last seen in the session's hook payloads, so a resumed session behaves like the original. Switchyard never picks a more permissive mode by itself. Reason: least surprise, and it is cheap to change later.
- **`PermissionDenied`**, the auto-mode denial event, joins the state machine's inputs. It was not observed, so its transition is marked as documented only.
- **Model IDs are not stable.** `haiku` resolved to Haiku 4.5 on 2.1.273 and to Haiku 5.5 on 2.1.326. Tests and fixtures never depend on a model ID.
- **Transcript privacy.** The transcript now has a `session-owner` record with account and organisation identifiers. The adapter reads only the record types it needs and never stores or logs that one.
- **`portable-pty` 0.9.0 works** on macOS with the real CLI. Its six rules for the session contract are in `docs/spike-report.md`: clear the environment, check the working directory, keep the writer, drop the slave handle, read `signal()` before `exit_code()`, and kill the process group, not the child.

## 2026-11-29: decisions after the Gate 1 contract review

The reviewer found four blockers and about twenty smaller items in the first draft of the contracts. The architect fixes them. These choices were made on the way:

- **Worktree location.** Worktrees live under the app data directory, not inside the user's repository. The first draft put them in `<repo>/.switchyard/worktrees/` and added a line to `.git/info/exclude`, which writes in the owner's repository. Whether the CLI shows its trust dialog in such a folder is checked in the Phase 3 manual run.
- **Cards that never started.** A Claude card whose launch produced no session can be started again with a new session ID, so no card becomes dead.
- **Model on resume.** `--model` is passed when the card has a model. When it has none it is omitted, and the CLI keeps the session's saved model, as observed on 2.1.326. This deviates from "pass the model again on every resume".
- **Repeated tool failures.** Stuck after 5 consecutive failures in a turn, a setting. Three would flag an ordinary test-and-fix loop.
- **Subagent permission requests** count as Needs permission. Unverified.
- **Degraded mode** takes the transcript path from the status line payload when no hook gave it.
- **Silence timer.** Any signal from the CLI resets it: hook events, status line payloads and new transcript records. Terminal output still does not. Hook events alone would turn a long thinking phase into Stuck. This corrects decision 6 of Gate 0, whose wording "the next hook" was also looser than the contract: Needs permission ends on the next tool, stop or permission event.
- **End-to-end tests run against the core without the webview.** Tauri commands are thin wrappers over a plain core API. Tests build that core with their own data directory, an injected clock and a guard that refuses any agent binary but the fake. This keeps the real CLI and the owner's database out of every test.
- **Shared files.** The orchestrator integrates `CHANGELOG.md`, the root manifests, `.github/` and `docs/`. Engineers return a changelog line instead of editing the file.

## 2026-11-29: two CodeQL alerts dismissed as test code

CodeQL raised `rust/cleartext-logging` (high) twice in `core/crates/fake-cli/tests/scenarios.rs`, on assertion messages that print the fake CLI's stderr when a test fails. Alerts 1 and 2 are dismissed as "used in tests". The only secrets in reach are per-test tokens that the harness generates for a loopback server and discards. The diagnostic is worth keeping, and no production code is involved. The rule stays active for all other code.

## 2026-11-29: decisions after the second contract review

The second review found no blocker and judged the contracts ready for Gate 1. Its text fixes are applied in revision 3.

- **Who commits in Phase 2.** Each engineer works in a git worktree on a branch and commits there, never pushing. The orchestrator rebases the branch onto `main`, adds the changelog line, runs the checks and pushes. This keeps `main` buildable while three people build in parallel, and keeps one writer for the shared files.
- **Resume after a worktree is recreated** resolves the session's directories to the card's current worktree. A removed worktree that is not recreated makes the card restart-only.
- **End-to-end tests get a home override**, so they never read the owner's real Claude settings or run the owner's status line command.
- **The orchestrator made one small test change itself**: two optional fields on the fake CLI's `Expectation` type and the two scenario files that use them, as the contract revision required.

## 2026-11-29: Gate 1 approved

The owner approved the contracts (revision 3) and three recommendations:

1. **The hook relay is a separate binary**, `switchyard-relay`, shipped with the app. This replaces Gate 0 decision 4, "the app binary in relay mode". `CLAUDE.md` and `BUILD_PROMPT.md` are updated.
2. **A recreated worktree reuses its old folder path**, so a resume is likely to keep working. The contracts are amended.
3. **Status line chaining reads only file-based managed settings** in version 1.

## 2026-11-29: front end choices

- Drag and drop uses `@dnd-kit/core` and `@dnd-kit/sortable`: MIT, React 19, with a keyboard sensor. Their successor `@dnd-kit/react` is still below 1.0.
- The model on a card is free text with `sonnet`, `opus` and `haiku` as suggestions. No command lists the models the CLI offers, and model IDs are never hard-coded.
- A card with no live process shows no terminal content once its drawer was closed, because scrollback is not persisted in version 1.
- Columns and boards reorder through menu items, not drag and drop. Cards use drag and drop.
- The mocked core ships in the production bundle behind a dynamic import. It costs size only.

## 2026-11-29: scan findings after the first build round

- **0BSD is allowed** in the npm licence list. `tslib` uses it. It is a public-domain-equivalent licence, more permissive than MIT, so this is a correction of the list, not an exception.
- **gitleaks allowlist for `fixtures/contract/`**, rule `generic-api-key` only, in `.gitleaks.toml`. The contract fixtures contain made-up 32-character confirmation tokens as example payloads. No real secret exists there. Every other path and rule stays scanned.
- **Cross-platform lint.** A lint error in Linux-only code reached `main` because local checks ran on macOS only. From now on the orchestrator runs clippy for the Linux and Windows targets before each push. CI itself lints on Linux only.

## 2026-11-29: macOS only for now

The owner's decision, to save time: Windows and Linux are not targets. CI drops the Linux and Windows builds, and the Rust checks and the fake CLI suite move from a Linux runner to a macOS one, so that Linux-only failures no longer stop the line. The security scans and the front end checks stay on Linux runners, because they only run tools. The platform module stays as the single place for platform-specific code. Existing Linux and Windows branches are left as they are, unmaintained and untested. The contracts' Windows and Linux statements are no longer requirements.

## 2026-11-29: Gate 2 reviews, and what was decided from them

Two independent reviews, one of the Rust side and one of the front end, found no blocker. Their findings are being fixed before Gate 3. Decisions taken from their open questions:

- **Production builds default to the real core** (`VITE_SWITCHYARD_CORE` unset means `tauri`); development and tests default to the mock. The first plan was to keep the mock as default through Phase 2, but the bundle cannot be tried by the owner on a mock.
- **Archive gets a way back now**, not in Phase 4: an Archived dialog restores boards and cards. Without it, archiving a card worked like a delete without confirmation. Columns cannot be restored yet, because no command lists archived columns.
- **The card face names the agent on every card**, as the requirement says, not only for the Generic terminal.
- **One app instance per data directory.** A second instance would mark the first one's live cards as lost and delete their runtime files.
- **The `claude --version` probe is cached** for the app run, per program path.
- **A panic in a session task ends the card as Failed through the state machine** and kills the process group. The terminal emulator parses raw CLI output and is the likeliest source.
- **The mocked core is asynchronous like the real one.** Every UI defect the review found had been hidden by the mock answering synchronously.

## 2026-11-29: CodeQL suspended on push

The owner's decision, to save time. CodeQL for Rust takes about 9.5 minutes per push, close to the ten-minute pipeline target, and growing. CodeQL and its gate job now run on the weekly schedule and on manual dispatch only. The dependency audits, licence checks and secret scan still run on every push.

This departs from the rule "static analysis on every push to `main`" until it is restored. It must be restored, run and clean before release 0.1.0, because the definition of done requires `main` green with the security scans and no open finding of high severity. The reminder is in `docs/plan.md`.

## 2026-11-29: nothing launches the app on the owner's desktop

Agents and tests had been launching the built app on the owner's machine to check that it starts, then killing it. macOS records each kill as a crash and shows a "reopen windows" alert at the next launch. The orchestrator also took one screen capture to look at the window, which captured the owner's screen; it was deleted at once.

From now on no agent launches the app, captures the screen or drives the desktop. The tests in `core/tests/binary_startup.rs` that spawn the real binary run only with `SWITCHYARD_GUI_TESTS=1`, which CI sets. Test launches also pass `-ApplePersistenceIgnoreState YES`, so macOS keeps no window state for them. What the window looks like is checked by the owner at Gate 3.

## 2026-11-29: secret scanning on, push protection not required

The owner enabled GitHub secret scanning on the repository and decided that push protection is not required for now. When checked, the repository reported both as enabled, and direct pushes to `main` went through. Secrets are still caught before they reach `main` in two places: the orchestrator's pre-push gate runs gitleaks over the history to be pushed, and `security.yml` runs it on every push. `CLAUDE.md` and `BUILD_PROMPT.md` are updated.

Push protection only rejects a push that contains a detected secret. It does not require pull requests and does not stop direct pushes to `main`, so it can be turned on later without changing how the work is pushed.

## 2026-11-29: release pipeline choices

- **Formula with a bottle**, not a cask. Homebrew quarantines cask downloads, so an app that is not notarized would hit Gatekeeper at first launch. A bottle is poured without a quarantine attribute, as the Phase 0 spike showed. The cask stays the fallback for when notarization exists.
- **The formula installs a prebuilt, signed app.** The bottle is built in the workflow from the signed app archive. The published formula's `url` is the tag's source archive on github.com, used only as metadata: a source build stops with a clear message. Hosting the archive elsewhere would need GitHub Pages.
- **One bottle, `arm64_sequoia`**, built on `macos-15` and verified on `macos-15` and `macos-26`. The formula requires macOS 15 or later on Apple silicon.
- **A `switchyard` launcher** on the PATH opens the app, prints the version, and can run the app in the foreground, which is how CI launches it.
- **No GitHub Release page.** Nothing is attached anywhere but GitHub Packages and the tap.
- **Secrets are split by job.** Signing secrets are seen only by the signing job, the packages token only by the upload job, and the tap token only by a job that runs no Homebrew code. `skopeo` is not pinned, because homebrew-core serves one version; the job isolation limits what it could reach.
- **Developer ID and notarization** switch on when `MACOS_CERTIFICATE_P12_BASE64`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY`, `NOTARY_APPLE_ID`, `NOTARY_TEAM_ID` and `NOTARY_PASSWORD` exist. Release 0.1.0 ships ad hoc signed.
- **CodeQL is back on every push.** The Rust analysis runs only when Rust sources, manifests or its configuration changed since the last analysed commit, and always weekly. This replaces the suspension of the same day and keeps the pipeline under ten minutes on most pushes.
- **The spike workflow and placeholder app are removed.** `docs/spike/delivery.md` stays as the record.

## 2026-11-29: Gate 3 passed, on the owner's run

The owner built the app from `main` and ran it. What the owner reported:

- A session could be started from a card and used in its terminal.
- After quitting and relaunching, the card showed Ended, and Resume brought the earlier conversation back. This is the intended behaviour: quitting stops the processes, and sessions resume by ID.
- Quitting with a session running did not ask for confirmation. This was a defect: the framework's default Quit menu item terminates the app without telling it. It was fixed the same day with the app's own Quit item, and the owner confirmed that the confirmation now appears.
- The owner could not find where repositories are set. The new-card dialog now asks for the working directory, and Settings says that repositories are chosen per card.

Not reported on by the owner: desktop notifications, the native folder picker, and the Needs me view with cards from two boards.

## 2026-11-29: release 0.1.0 approved

The owner approved cutting release 0.1.0 "when all OK". The orchestrator takes that to mean: the final review's must-fix findings are fixed, the changelog has its 0.1.0 section, the version copies agree, and CI and the security workflow, with CodeQL for Rust actually run on the release commit, are green with no open high or critical alert. The orchestrator then creates and pushes the tag `v0.1.0`.

## 2026-11-29: findings of the final review

No product defect blocked the tag. Fixed before it:

- The CodeQL scope job counted a cancelled Rust analysis as a completed one, so Rust changes after it were never analysed. It now counts only completed analyses, and the full analysis is run by hand on the release commit.
- The README said archived columns could not be restored, described the cost as calculated from token counts, and did not say that quitting from the Dock stops sessions without asking. Corrected.
- The changelog was a development log. It is rewritten as release notes for 0.1.0.
- `docs/plan.md` had not recorded Gate 3. Recorded above.

Accepted as they are:

- `SWITCHYARD_TEST_MODE` stays in release builds. It only lets the environment choose the agent binary, which needs local control of the environment anyway, and the CI start-up tests rely on it.
- The tap serves the Phase 0 placeholder formula until the first release replaces it.

## 2026-11-29: the first release run stopped at its check, nothing was published

The tag `v0.1.0` was pushed on `f1b3708` and the release run failed in its first job, before anything was built. The check added the same day, which asks the code scanning API whether a completed CodeQL Rust analysis covers the release commit, got HTTP 403: the `check` job had no `security-events: read` permission. The dry run had not shown it, because that check was added after the dry run. The job now has the permission, read-only.

A workflow runs from the workflow file at the tagged commit, so the fix cannot reach the existing tag. The owner chose to leave the `v0.1.0` tag where it is and to publish the fix as 0.1.1, so that no pushed tag is rewritten. Version 0.1.0 is therefore tagged but never published, and 0.1.1 is the first published release. The definition of done names 0.1.0; it is met by 0.1.1.

## 2026-11-29: the 0.1.1 release run uploaded the bottle, then failed at the tap, and exposed part of a token

The run for `v0.1.1` built, signed and bottled the app and uploaded the bottle to GitHub Packages. The job that pushes the formula to the tap then failed, so the tap still serves the Phase 0 placeholder and the install check did not run.

Cause: the tap job built an HTTP authorization header by base64-encoding the tap token. On the Linux runner `base64` wraps its output at 76 characters. The header was therefore broken, the clone failed, and the workflow's own masking covered only the first line: the second line of the encoded value was printed in the public log of that run. That line decodes to roughly the last half of the token. The Phase 0 spike used the same code on a macOS runner, where `base64` does not wrap, which is why it had worked.

Response:

- The token `TAP_PUSH_TOKEN` is to be treated as compromised. Only the owner can revoke it and create a new one. Its scope was limited to writing contents of the tap repository.
- The tap job no longer computes or prints anything derived from the token. git gets it through a credential helper that reads the environment.
- The log of the failed run should be deleted by the owner's decision.
- The bottle for 0.1.1 is on GitHub Packages without a formula pointing at it. The upload step refuses to overwrite a bottle, and a release runs from the workflow at its tag, so the fix ships as 0.1.2.

## 2026-11-30: 0.1.2 released; the token replaced and the log deleted

- The owner asked for the log of the failed 0.1.1 run (46306181774) to be deleted. Done: the run and each of its jobs return 404 for logs.
- The owner revoked `TAP_PUSH_TOKEN` and stored a new one.
- Version 0.1.2 was tagged on 1bc6dc8 after green CI and security runs, with the CodeQL Rust analysis completed on that commit. Release run 46368664859 passed every job, including the push to the tap through the credential helper and the brew install and launch on macOS 15 and 26.
- The 0.1.1 bottle stays on GitHub Packages, unreferenced. Deleting a package version is the owner's call; it harms nothing where it is.

## 2026-11-30: board repositories (issue #4), contract revision 4

The grilling session of 2026-11-29 fixed the behaviour (issue #4, decisions 1 to 20). Contract revision 4 (`commands.md` §3, §4.2, §4.4, §4.7; `schema.md` §3a) records it. Choices made while writing it:

- **The explicit directory input stays, as a legacy path.** `card_create` with `directories` and `card_set_directories` are kept and marked legacy, and the UI no longer offers them. Cards created before this change need the same core path to start, and the end-to-end scenarios and the real-CLI check run in place in plain folders, which a board repository refuses. Rewriting them on git worktrees would change what 49 scenarios test. `card_set_repositories` is the new card-side command and also implements "Use board repositories".
- **A draft that follows its board stores only its selection** (`card_repositories`). Its directories are computed at each read, so a change to the board's repositories, or to the title, reaches it with no propagation step. They are stored at `session_start` step 3, with the branch collisions resolved, and are frozen from then on.
- **A stored path is the repository's top level.** A folder picked inside a repository is replaced by `git rev-parse --show-toplevel`, so the session's working directory is the worktree root, as for any other worktree.
- **A card moved to another board** that still follows its board and has no session gets the new board's primary repository as its selection. The old selection names repositories of another board and would otherwise be silently empty.
- **The board repository commands return the whole `Board`**, and `Board` carries its repositories, so the UI never holds a board without them.
- **Branch name length:** the slug is cut at the last `-` within the first 51 characters, so a cut never ends inside a word unless one word is longer than 50 characters.

## 2026-11-30: 0.1.3 released

- The owner asked for issue #4 to be pushed to `main` and released as 0.1.3.
- Version 0.1.3 was tagged on f900206 after green CI (46385965932) and security (46385965934) runs and a local dry run of `scripts/release-check.mjs`. Release run 46387967552 passed every job, including the brew install and launch on macOS 15 and 26.
- Known gaps at release: board repositories have not been tried in the built app or with the real CLI. Two end-to-end scenarios of the issue (title change, board with no repositories) are covered by app-level tests only. The review's code smells (the primary rule written in four places, a duplicated `require_board`) are left for a later cleanup.

## 2026-11-30: Shift+Enter newline (issue #7)

- **Sequence: ESC CR (`\x1b\r`).** xterm.js 6.0.0 has no kitty keyboard protocol, so it sends CR for Shift+Enter and the CLI cannot tell it from Enter. ESC CR is what a terminal sends for Meta+Enter, which the Claude Code docs list as a newline (Option+Enter). `\x1b[13;2u` is not used: the kitty protocol is never negotiated. Fallback if the real CLI rejects ESC CR: `\n`, the default `chat:newline` binding. Both break if the user rebinds the CLI's newline.
- **Hard-coded in the UI** (`ui/src/terminal/keys.ts`), although it is Claude-specific. Claude is the only agent; the sequence moves behind the agent adapter when a second one arrives. No contract change.
- **Only Shift+Enter** is remapped. Option+Enter and Cmd+Enter keep xterm's behaviour.
- **Manual check (2026-11-30):** the owner confirmed in a local dev build that Shift+Enter inserts a newline and Enter still submits, with the real CLI.

## 2026-11-30: board settings repository list redesigned

The owner found the repository rows hard to read and chose proposal A of three (compact rows with one menu per row, over a list beside a detail panel and a table edited in place).

- **The UI says "default", the code and contracts keep "primary".** A star with a tooltip did not say what it meant. "Default", with "Preselected on new cards" as its tooltip, names what the user sees happen. The contracts are unchanged.
- **Move up and move down live in the row menu**, as the keyboard way to reorder; the drag handle keeps dnd-kit's keyboard sensor too. A board with one repository shows no move actions.
- **The last of several rows opens its menu upward**, so the menu stays inside the dialog instead of making it scroll.
- **The path is cut at its start with CSS** (`direction: rtl` around an isolated `<bdi>`), and the full path is in the tooltip. The UI has no home directory to shorten it to `~`.

## 2026-11-30: Yontrack, and releases from a GOLD promotion (issue #1)

The owner settled the design in a grilling session (issue #1) and asked to align the release process with yontrack/yontrack's own (its `release.yml`, `scripts/release.sh`, ADR 0006 and ADR 0020). Decisions taken there:

- **The version is computed, never committed per release.** `VERSION` holds the line, `0.2` (started at 0.2 so that no version collides with the `v0.1.x` tags). `scripts/version.mjs` gives `X.Y.Z-rc.<run>` on `main`, the next patch of the line by the tags. The manifests hold `0.0.0-dev`; the CI `build` job injects the base version, and the full one as `CFBundleVersion`.
- **Tags are bare** (`0.2.0`) and created by the release workflow; the `v0.1.x` tags stay.
- **Build once.** CI builds the release app on every push and keeps it 90 days. The release downloads it from the build's CI run, signs it and bottles it; it never rebuilds.
- **One Yontrack build per commit.** `ci.yml` registers it; `security.yml` and `release.yml` find it by commit. Its display name is the `release` property: the candidate version, then the base version once released. `rc-version` keeps the candidate.
- **Ladder:** BRONZE (`FRONTEND`, `RUST`, `BUILD`, `E2E`), SILVER (BRONZE and `CARGO_DENY`, `NPM_AUDIT`, `NPM_LICENCES`, `GITLEAKS`, `CODEQL`), GOLD (manual, `dependsOn: SILVER`, dispatches the release), RELEASE (GOLD and `GHCR.BOTTLE`, `HOMEBREW.TAP`, `BREW.INSTALL`, `GITHUB.RELEASE`).
- **Reporting never turns `main` red**; a release fails if Yontrack fails.
- **No `CHANGELOG.md`.** Release notes are Yontrack's change log since the last RELEASE build, in the GitHub release; the first release falls back to the git log since `v0.1.4`.
- **Out of scope:** auto-versioning of the tap, the agent-conduct `AGENTS.md`, alpha and beta lines, release branches, notifications.

Choices made while implementing it:

- **Linking goes through a local action**, `.github/actions/yontrack`, not `ontrack-cli-workflow-build`. That action installs the CLI through a nested action referenced by a movable tag (`ontrack-github-actions-cli-install@v1.1.0`) and checks no checksum, which the "pin every action to a SHA" rule forbids. The local action downloads CLI 6.1.0 from yontrack/yontrack-cli, checks it against the release's `checksums.txt` values, and searches the build by commit across the project, as the upstream action does. Registration still uses `nemerosa/ontrack-github-actions-cli-config` v2.0.1, pinned to its SHA: it is one self-contained action, but it does not check the CLI's checksum either.
- **Security stamps use Yontrack's neutral findings format**, not SARIF: `--format sarif` needs a Yontrack licence feature. `scripts/findings.mjs` converts cargo-deny's JSON diagnostics (errors only), gitleaks' JSON report and the open code scanning alerts. npm audit sends CHML counts. Stamps are `security-findings`/`chml` typed with HIGH failing and MEDIUM warning without blocking SILVER, the same line as the scans' own gates.
- **`CODEQL` reports the open code scanning alerts of the branch**, not the SARIF of the run: the Rust analysis is skipped when Rust did not change, and its alerts still count, as they do in the `codeql gate` job.
- **A scan that did not succeed is stamped FAILED** with a plain status, whatever its report says, so that a scan that crashed never passes SILVER.
- **`security.yml` waits up to 10 minutes for the build**: it starts alongside `ci.yml`, whose `yontrack` job registers the build within about a minute.
- **Rust tests run through cargo-nextest 0.9.152 in CI** (installed by `taiki-e/install-action`, which checks the checksum), for its JUnit report; doctests run separately with `cargo test --doc`. Locally, `cargo test` and `npm run e2e` are unchanged. Both runners counted the same tests (835 in the workspace, 192 end-to-end) on 2026-11-30.
- **`CFBundleVersion` is the run number, not the candidate string** (deviation from the issue, which asked for `0.2.0-rc.412`). Apple defines the key as period-separated integers, and LaunchServices compares it numerically. The About panel shows "Version 0.2.0 (412)"; the candidate stays on the build in Yontrack (`rc-version`), and `release.yml` checks that the app it downloads carries that run number.
- **CI jobs link to their build by name**, the one their `yontrack` job registered, so that a second run on the same commit (a manual dispatch) never stamps the first run's build. `security.yml` cannot know the name and links by commit, to the most recent build Yontrack returns.
- **A failed scan still sends its findings** when its report has any, so the stamp shows what was found; a failed scan with an empty report is stamped FAILED with a plain status.
- **The CI `build` job is now a release build**, not a debug build: it is the app a release ships. It is slower; the pipeline time must be checked on the first run.
- **The tag is created before the bottle**, because the published formula names the tag's source archive and its checksum. A run that fails after it leaves the tag; `resolve` accepts a tag that sits on the build's own commit while the bottle is not published yet, so granting GOLD again resumes the release. A tag on another commit, a `v` tag, or a published bottle is still refused.
- **A manual dispatch is always a dry run**: the `id` input stays `manual`; only Yontrack sets another one. No other input can make a manual run publish.
- **`scripts/release-check.mjs` is removed.** `scripts/release.mjs resolve` replaces it; GOLD's `dependsOn: SILVER`, checked again by `resolve`, replaces its green-CI and CodeQL checks.
- **Not verified before the first run** (no Yontrack token is available outside CI): that the server accepts `security-findings` (it needs Yontrack 6.0), the exact JSON shape of `yontrack build search --output json`, and the GOLD dispatch, which needs a `github.com` GitHub configuration on the server allowed to dispatch workflows on `yontrack/switchyard` (the owner says it is in place).

## 2026-11-30: GitHub issues imported as cards (issue #14)

The owner settled the design in a grilling session (issue #14). Contract revision 5 (`commands.md` §4.12, `schema.md` §3b). Choices made while writing the contract:

- **GitHub only through the user's `gh`**, with an allowlisted environment and a 30 s limit per call. Switchyard never reads a token, which keeps the "never handle credentials" rule. `GitHubOps` is injected in `AppCoreConfig`; under the test-mode policy, no injection means GitHub is unavailable, so tests never run the real `gh`.
- **The issue context is added on a restart too**, not only on the first start. The issue says "first start only, a resumed or restarted session doesn't get it again", but the reason given in the session was that a *resumed* conversation already has it; a restart begins a new conversation that has not seen it. Resumes never get it.
- **An imported card is a Claude Code card when the default agent is Generic**: a generic card needs a command, which an import has no way to ask for.
- **`card_move` refuses to bring an issue to a board that already has it** (`invalidArgument`, `issueAlreadyOnBoard`), so the rule "at most once per board, archived included" holds on every path, backed by a unique index.
- **The issue link opens through `Dialogs::open_url`**, with the platform's `open`, rather than a new Tauri plugin: one dependency less, and tests record the call instead of opening a browser.
- **Load more** asks gh for a larger `limit` rather than a page offset: `gh issue list` has no offset, and the lists are small.
- **No `CHANGELOG.md`** entry, although the issue's work list asks for one: the file was removed with issue #1, and the commit message is the change log line.

Choices made while implementing it:

- **The end-to-end tests wrap the fake CLI** (`Rig::with_argv_recorder`): the fake accepts only a prompt that is exactly `@scenario <name>` (`fake-cli.md` §2), so a bash wrapper records each launch's argv and strips the `Issue:` line before running the fake. The fake and its contract are unchanged.
- **The core sorts issues newest first itself** (`createdAt`, then number) before cutting to `limit`, rather than trusting gh's order with and without `--search`.
- **The history holds only templates that were used**; the default is offered only while it is empty. `{{title}}` is the trimmed issue title.
- **A gh run that fails to start or times out is `failed`**, with a synthetic first line ("gh did not answer within 30 seconds").
- **`gh repo view` is classified from its messages** (gh 2.102.0): "no git remotes found", "none of the git remotes … known GitHub host" and "Could not resolve to a Repository" are `notGitHub`; the second one also names `gh auth login` and must not read as `notAuthenticated`. Anything else is `failed`, so a network error is not reported as "not on GitHub" (found in review; contract amended).
- **Resolved repositories are cached in memory** by path, refreshed by `github_repositories_list`, resolved concurrently, so a search or Load more runs one gh call, not two (found in review; contract amended).
- **Labels are passed as CSV fields**: gh splits `--label` values as CSV, so a label with a comma would become two.
- **The request types are `Github…Request`**, the mechanical PascalCase of the command names, as the IPC contract test requires; the response types keep `GitHub…`.
- **`open_url`** is `switchyard_platform::process::open_url`: `https://` only, checked in the platform and the app, `/usr/bin/open` with a minimal environment and a 10 s limit.
- **The import dialog stays open after an import** and reports "N imported, M already on this board" in a live region, so the user can read it and import more.
- **The Import issues button uses `aria-disabled`** with its reason as tooltip and description, and stays focusable, so a keyboard or screen reader user learns why it is unavailable.

## 2026-11-30: terminal first in the card drawer, icons on its buttons (issue #16)

The owner settled the design in a grilling session (issue #16). UI only, no contract change. Choices made while implementing it:

- **The details stay mounted and are hidden with the `hidden` attribute**, not unmounted, so an open fold, an unsaved setup edit and the scroll position survive a flip of the Details switch.
- **The flip is keyed on the card and on whether a terminal is shown**, the same derive-in-render pattern as the terminal counter, so it resets on another card or when the terminal comes or goes, with no effect.
- **The header's Restart session is left out when the "failed before start" notice shows**, because the notice carries its own Restart button and two would sit on screen.
- **The reason Start is disabled stays as a line under the header**, as well as being the button's tooltip, so it is readable without hovering.
- **The icons are drawn for this app** in one 24-unit, 1.8-stroke style, not copied from an icon set, so no licence notice is needed.
- **`.btn:has(> .icon)` makes an icon button an inline flex box**; other buttons keep their layout. WebKit supports `:has` since Safari 15.4.

## 2026-11-30: README help and screenshots (issue #13)

The owner settled the design in a grilling session (issue #13). Contract revisions: `commands.md` 6, `fake-cli.md` 4.

- **The "stay off the owner's desktop" rule is replaced** by "launch the app only in isolation" and a new "keep the user docs current" rule (CLAUDE.md), by the owner's decision: the docs and screenshots will be updated with every user-visible change, so agents must be able to take them.
- **The scene is set without synthetic input**: a seeder writes the data headless, and a test-mode-only start-up scene (`SWITCHYARD_SCENE`) starts the live cards and names the card the UI opens (`AppSnapshot.startupCard`). Live cards must be started by the launched app, because a relaunch ends every live session.
- **SIGTERM is a clean quit**, like the Dock's Quit, so the script can quit the app it launched by PID without leaving "reopen windows" alerts. Quitting by bundle identifier would reach the owner's own app, which shares it.
- **The fake CLI maps realistic prompts to scenarios** (sidecar `promptScenarios`), so the cards show real-looking prompts instead of `@scenario <name>`.
- **The readme scenarios report the model alias `opus`**, shown as "Opus", rather than `fake-model`. It is an alias, not a model ID, so fixtures still pin no real model ID.
- **The screenshots are dark, not light** as the issue asked: the app has a dark theme only (`ui/src/index.css`).
- **The launched app gets `HOME` and `TMPDIR` inside the temporary directory**, so the fake's state files and the web view's storage stay out of the owner's.
- **The capture needs the Screen Recording permission** for the app that hosts the agent's session. The owner granted it on 2026-11-30 to the installed Switchyard. Because releases are signed ad hoc, macOS may ask again after an upgrade.
- **The `readme-*` scenarios cover no state-machine rows** and are exempt from the required-scenario table (`fake-cli.md` §5), though their `expect` lists run in the end-to-end suite.

## 2026-11-30: attachments on the draft prompt (issue #6)

The owner settled the design in a grilling session (issue #6). Contract revisions: `commands.md` 7, `schema.md` 6, `adapter.md` 4.

- **Paths in the prompt, not `@` mentions.** The CLI has no flag to attach a file to the first prompt. The docs describe Read returning images and PDFs, and reads inside `--add-dir` directories needing no permission; they say nothing of `@` expansion in the positional prompt. The real-CLI check is left to the next gate's manual run.
- **The core composes the `Attached files:` block**, next to the issue context of issue #14, rather than the adapter as the issue text says. It is a plain list of paths, not CLI syntax, and composing it in one place keeps the `promptTooLong` check on the whole passed prompt. The adapter only adds `attachments_dir` to `--add-dir`, which is CLI-specific.
- **The attachments are listed on `CardDetail`, with a count on `CardSummary`**, instead of a separate list command: the drawer already loads `CardDetail`, and the count lets the delete confirmation mention them from the board.
- **Thumbnails come from `card_attachment_preview`** (base64 bytes), not from the asset protocol, so the web view gets no file-system scope.
- **The warning is computed once, from the copy**: a NUL byte in the first 8 KiB marks a binary the Read tool refuses, without keeping a list of extensions.
- **Copies are not encrypted.** They sit in the per-user app data directory with mode 0600, like the database that holds the prompts.

## 2026-12-01: issue import dialog: imported issues hidden, Select all, milestone filter, wider

The owner asked for the four changes and chose layout A of three proposed (the current single column, wider, with the search, Labels and Milestone filters on one row and Select all over the list). Contract revision: `commands.md` 8.

- **Milestones need a contract change**: `github_milestones_list` (new, `gh api --paginate --slurp repos/<repo>/milestones?state=open&per_page=100`), `milestone` and `noMilestone` on `github_issues_list`, and `GitHubIssue.milestone` (the title). Checked against gh 2.102.0 on a public repository: `--milestone <number>` and `--json milestone` work, alone and with `--search`.
- **The filter takes the milestone number, not its title**, because gh reads a numeric value as a number, so a milestone titled `2026` would otherwise be ambiguous.
- **No milestone is `no:milestone` in the search query**, since `--milestone` has no "none" value. `milestone` and `noMilestone` are two fields rather than one tri-state field (§1), and both at once is `invalidArgument`.
- **Imported issues are filtered out in the UI, not by gh**: gh cannot exclude a list of numbers. They still count against the page of 100, so a page can show fewer rows; the count line says how many were left out, and Load more fetches further.
- **Select all ticks the issues listed, never issues not yet loaded**, by the owner's choice: nothing is imported that the user has not seen.
- **`Dialog` takes `size: 'wide' | 'large'`** instead of the `wide` flag; the import dialog is `large`, 820 px.
- **No screenshot is re-taken**: none of the README screenshots shows the import dialog.


## 2026-12-04: links in the terminal open on Cmd+click (issue #21)

Diagnosed with a failing test: `TerminalView` loaded no link addon, so plain URLs were never links, and set no `linkHandler`, so an OSC 8 hyperlink fell back to xterm's default (`confirm()`, then `window.open()`), which does not reach the system browser from the webview. The UI also had no command to open an arbitrary URL. Contract revision: `commands.md` 9.

- **A new command, `url_open { url }`**, rather than widening `card_issue_open` or adding Tauri's opener plugin: it goes through the same `Dialogs::open_url` and platform module as the issue link, so there is one opener and one place that checks URLs.
- **`http://` is now openable** in the platform module, for the local servers a session prints (`http://localhost:3000`). Issue URLs stay `https://` only: `valid_issue_url` checks the scheme itself.
- **Cmd+click, not a plain click**, the macOS terminal convention (Terminal, iTerm2, VS Code): a plain click still focuses the terminal and starts a selection without opening anything.
- **One handler for both kinds of link**, `ui/src/terminal/links.ts`: `@xterm/addon-web-links` 0.12.0 (the release for xterm 6) for plain URLs, and `linkHandler` with `allowNonHttpProtocols: false` for OSC 8. The UI refuses anything but `https://` and `http://` before calling the core, which checks again.
- **No screenshot is re-taken**: a Cmd+click leaves nothing on screen to show.

## 2026-12-04: pipelines on pull requests (issue #22)

Dependabot's pull requests had no checks: `ci.yml` and `security.yml` ran only on pushes to `main`. Both now also run on `pull_request` against `main`. The owner settled the choices beforehand, in issue #22.

- **Plain `pull_request`, never `pull_request_target`**: the run gets a read-only token and no Actions secrets, which Dependabot's runs never get anyway.
- **Every job runs, the security scans included.** A dependency bump is exactly where a vulnerability or licence regression appears. CodeQL analyses every language on a pull request, because the "unchanged since the last analysis" shortcut is computed for `main` only, and the gate reads the pull request's own alerts (`refs/pull/<n>/merge`).
- **No Yontrack on a pull request.** A Yontrack build is a release candidate and a pull request head never is. The `yontrack` job still runs, because it computes the version the `build` job stamps, but skips registration. Every link step is skipped, and with it every Validate step, as is the report job of `security.yml`. This was preferred to skipping the job, which would have skipped every job that needs it.
- **The `build` job runs but uploads no `app-adhoc`**: the run proves the app builds and bundles, and leaves nothing a release could pick up. A release resolves its CI run through Yontrack, which never sees a pull request run, so this is a second barrier.
- **Concurrency is unchanged**: a pull request's ref is `refs/pull/<n>/merge`, so its runs only cancel each other, never a run of `main`.
- **No branch protection or ruleset.** The checks are informative and the owner merges on green. Trunk-based pushes to `main` are untouched.

## 2026-12-04: Claude profiles (issue #20)

The owner settled the design in a grilling session on issue #20. Contract revisions: `adapter.md` 5, `schema.md` 7 (migration 0005), `commands.md` 10 (§4.14), `fake-cli.md` 5.

- **A profile is a `CLAUDE_CONFIG_DIR`, not an extra `--settings` file.** The docs (env-vars, claude-directory, authentication, checked 2026-12-04) say the variable moves every `~/.claude` path, `.claude.json`, the transcripts and the login, the Keychain entry included. That is what "an installation with its own settings" means in practice. A second settings file layered on `~/.claude` is out of scope. The docs say nothing on whether `--settings` may be repeated.
- **Per board, with an app-wide default and no per-card override.** `boards.claude_profile_id` is null to follow `Settings.defaultClaudeProfileId`. It has no foreign key, because it may hold `builtin:default`.
- **The directory is recorded on the session, not on the card.** A restart creates a new session, which is a new conversation, so it takes the board's current profile. A resume always reuses the recorded directory, because the transcript and the login live there.
- **A copy of the path, not a profile reference**, in `sessions.claude_config_dir`. Editing or deleting a profile therefore never strands a session. Deleting a profile that a board (archived ones included) or the app default names is refused.
- **The parent environment's `CLAUDE_CONFIG_DIR` stays dropped.** The allowlist already drops it. A profile is the only way to set it, so what the board shows is what the session gets.
- **The status line chaining follows the profile.** It reads `<profile>/settings.json` instead of `~/.claude/settings.json`, the same file the CLI reads. Every profile directory is read-only to Switchyard, like `~/.claude`.
- **Validation:** the path must be absolute after `~` expansion and an existing directory. It is not created, not canonicalised and not inspected. A profile with no login shows the CLI's own login flow, and Switchyard does nothing about credentials.

## 2026-12-04: open the worktree in a terminal (issue #15)

The owner settled the design in a grilling session (issue #15). Contract revision: `commands.md` 11.

- **macOS has no default terminal setting**, so the app is chosen in Settings (`terminalApp`, a name or a bundle ID), with Terminal.app when it is empty. Detecting the terminal Switchyard was started from (`TERM_PROGRAM`) was rejected: the app is usually started from the Dock or Finder.
- **The path is shown once**, in the drawer header with Copy path and Open in terminal. The worktree row keeps its branch and Remove worktree.
- **The core resolves the folder from the card ID**; the UI never sends a path, so the command cannot be used to open an arbitrary folder. A `newWorktree` directory opens only while its worktree exists and is not removed; the repository is never opened in its place.
- **The installed check has no side effect.** The issue named `open -Ra`, but `-R` reveals the app in Finder. Instead a name is looked for as `<name>.app` in `/Applications`, `/Applications/Utilities`, `/System/Applications`, `/System/Applications/Utilities` and `~/Applications`, then asked of Spotlight as an application bundle of that file name; a bundle ID is asked of Spotlight (`mdfind kMDItemCFBundleIdentifier`, case-insensitive like `open -b`). With Spotlight indexing off, an app outside those folders is refused although `open -a` would find it.
- **The button shows for an in-place directory without checking the folder**: `CardDirectory` carries no `exists` flag for it, and adding one is a contract change for a legacy mode the UI no longer offers. A missing folder gives `pathMissing` and the inline message.
- **A bundle ID opens with `open -b`, a name with `open -a`.** A value is a bundle ID when it is dotted, made of letters, digits and hyphens, and does not end in `.app`. Names that start with `-`, contain `/` or a control character are refused before anything runs.
- **In test mode no terminal is launched**: the app's `Dialogs` answers true and logs that it did not open one, so a test build never opens an app outside its own window.
- **No screenshot is re-taken**: none of the README screenshots shows the details of a card whose worktree exists.

## 2026-12-04: screenshots taken by the app itself (issue #23)

`screencapture -l` needs Screen Recording permission for the app owning the terminal, which fails from a Switchyard session. In test mode the scene's `snapshot` (`commands.md` section 5, revision 11) now makes the app render its own web view with `WKWebView takeSnapshot` and quit. The macOS code is `core/crates/platform/src/snapshot.rs`; the Tauri side (`core/src/lib.rs`, `spawn_snapshot`) only hands over the `WKWebView` and `NSWindow` pointers from `with_webview`.

**Experiment: where can the window sit and still paint?** Each placement was run on the `terminal` shot (xterm canvas text is the test), debug build, 1280 x 800 window, Retina display. Findings:

- **Ordered out (`orderOut`)**: the page and its DOM render, but the xterm canvas is blank. Occlusion throttling stops it. Rejected.
- **Left where it opens, unchanged**: the canvas was blank too, because other windows covered it (occluded). Rejected, and it would also show on screen.
- **Origin at (-30000, -30000)**: macOS clamps it to (-1240, -768), which keeps a 40 x 32 pt corner on the screen, so it does not stay fully off screen. It painted, canvas included. Calling `orderBack` is not what clamps it: `setFrameOrigin` alone is clamped too.
- **`alphaValue = 0`**: fully transparent, painted, canvas included, even at the default position.
- **Chosen: `alphaValue = 0`, `setIgnoresMouseEvents(true)` and the far origin together.** Nothing is drawn (alpha 0), nothing can be clicked, and even the clamped corner is transparent. The window stays ordered in so WebKit keeps painting. The window exists for a few milliseconds before set-up places it; it is not shown by the app after that.
- **A sleeping display breaks both painting and the scale.** With the display asleep, WebKit treats the page as hidden (xterm's canvas stays blank, the DOM still renders) and the window reports a 1x backing scale (an early `card-terminal.png` came out 1280 x 768). Two measures, both in `snapshot.rs`: the web view's occlusion detection is switched off with the private `_setWindowOcclusionDetectionEnabled:` (called only if the view answers the selector, only in a test-mode snapshot run), and the snapshot width is set to `2 x width / backingScaleFactor` points so the image is always 2x. If the PNG is not exactly 2x the width, the snapshot fails (exit 3) rather than writing an inconsistent image.
- **The image is 2x** (2560 x 1536 for the 1280 x 800 window), whatever the display reports. No image is downscaled; sizes are listed in the report of the issue.
- **The web view is 32 pt taller than the laid-out page** (`contentLayoutRect` 768 against 800): the snapshot is cropped to the laid-out part, so there is no blank strip at the bottom.
- **The images have no title bar or shadow**, as the contract says.
- **Web storage is isolated in test mode.** The narrow board column in the first retaken images was not a UI change: the card panel's width comes from `localStorage`, WebKit keys that to the bundle identifier, and the test-mode app read the owner's installed app's value. In test mode the config's windows are now `incognito` (a non-persistent data store), set in `build_app` because the window comes from `tauri.conf.json`; `commands.md` section 5 states the rule. A unit test covers the config change.

Other choices: the page-load flag comes from `on_page_load`; a page that never loads fails the snapshot after 120 s (exit 3). Exit goes through `AppExit::exit(code)`, the SIGTERM path. `scripts/screenshots.mjs` gives the seeder `--snapshot` and `--settle-ms`, and `scripts/window-id.swift` is deleted.

- **`webStorage` in the scene** (`commands.md` section 5). With the owner's `localStorage` no longer leaking in, the card panel opens at its 560 px default, about 70 columns, and the fake CLI's 100-column output wraps. The scene may therefore carry `webStorage` (at most 32 entries, keys and values at most 1024 characters), written into `localStorage` before the page's scripts run, and the seeder sets `switchyard.drawerWidth` to 920 for the `terminal` and `permission` shots. Config windows cannot take an initialisation script, so in test mode with a non-empty `webStorage` the config windows are created in `setup` (after the core is open) with `WebviewWindowBuilder::from_config(...).initialization_script(...)`. Keys and values are encoded as one JSON array, so no character can break out of the script. The fake CLI's longest line is about 111 columns: at 880 px the pane held about 109 and it wrapped, at 920 px about 114. The panel's maximum is the window width minus 320, which is 960 at 1280 px.

## 2026-12-05: keep the computer awake (issue #11)

The owner settled the design in a grilling session (issue #11). Contract revisions: `commands.md` 13, `events.md` 4.

- **Working sessions are `starting`, `running` and `stuck`.** `needsPermission` and `waitingForMe` wait on the user, so nothing is lost if the Mac sleeps then, and it saves battery. `stuck` counts because a silent session may still be working.
- **Idle system sleep only** (`PreventUserIdleSystemSleep`, like `caffeinate -i`). The display may sleep and lock, and closing the lid still sleeps.
- **A native IOKit assertion, not a `caffeinate` child.** It lives behind the platform seam (`switchyard-platform::power`), needs no process to supervise, and macOS releases it if the app exits or crashes. Its name carries the count, so `pmset -g assertions` explains it. When the count changes, the new assertion is taken before the old one is released, so there is no gap.
- **The live hub decides.** Every status change already goes through one critical section of the hub. At the end of each one the hub recounts, and on a change it emits `sy:keep-awake` in the same section, so the event follows the `sy:card-status` that caused it in `seq` order. The OS call is made after the lock is released (rule 5 of `events.md` section 2), under a second small lock, and it re-reads the latest count, so concurrent sections cannot apply counts out of order. A `PowerControl` trait in `AppCoreConfig.power` is the seam. Production uses `SystemPower`, test mode uses a no-op, and tests use a recorder. Tests never take a real assertion.
- **The indicator is driven by the core, not derived in the UI.** The issue first had the UI derive it from the setting and the card states. But the UI holds only the cards of the board or view on screen, so it cannot count sessions on other boards. The core therefore reports the count: `AppSnapshot.keepAwakeSessions` at start-up, then `sy:keep-awake`. The indicator also shows what the core asked the OS for, not a guess. It does not show whether macOS accepted the assertion: a refusal (never seen) keeps any held one and is not reported.
- **The setting takes effect when Settings is saved**, like every other setting there, with no restart. Switching it off releases the assertion at once.
- **No screenshot was retaken.** No README screenshot shows Settings, and the seeded scenes keep the setting off, so the sidebar in `board.png` is unchanged.
- **Local test runs in a git worktree under a path with a space, on Node 23.7**, hit two problems that CI (Node 24, a normal checkout) does not. jsdom 31 pulls in undici 8, which needs `zlib.createZstdDecompress` (Node ≥ 22.15/23.8). Vite 8 also allows only `ui/` for `?raw` imports, because a worktree's `.git` is a file, so the root is not found. Locally, the UI suite was run with a scratch shim and config. Nothing in the repository was changed for this.

## 2026-12-05: `fable` in the model suggestions

`fable` joins the suggestions for a card's model, now ordered `haiku`, `sonnet`, `opus`, `fable` (the owner's choice), so it shows in the new card dialog, the card panel and the Settings default. `claude --help` on CLI 2.1.326 names `fable` as an alias for `--model`. It stays a suggestion: the field is still free text, and no model ID is hard-coded.

## 2026-12-05: background agents keep a card Running (issue #25)

The main agent's `Stop` fires as soon as it hands work to background agents (`Agent` with `run_in_background`), so T17 moved the card to Waiting for me, with a notification, while two agents were still working.

- **`background_tasks` on `Stop`, not `SubagentStart` and `SubagentStop`.** The issue first proposed registering the two subagent hooks and tracking agent IDs. The hooks docs show that `Stop` already carries `background_tasks`, the in-flight tasks, "to distinguish 'session is done' from 'session is paused waiting for background work to wake it back up'", and that a background subagent reporting back fires `UserPromptSubmit`. That needs no new hook registration, no relay spawn per subagent, and no per-agent bookkeeping that a lost `SubagentStop` could leave stuck. Every `Stop` recounts, so the state corrects itself. Chosen with the owner's agreement.
- **Only `subagent` and `workflow` entries count.** Background shells and monitors are left out: a dev server or a `tail -f` can run for the whole session, and a card waiting for the user must not look Running because of it. Teammates, cloud sessions and MCP tasks are left out too, for lack of evidence that the main agent waits on them.
- **Finished statuses are excluded by a list** (`completed`, `failed`, `killed`, `stopped`, `cancelled`, `canceled`), because the docs do not list the status values; an unknown status counts as in flight. Only `type` and `status` of each entry are parsed; `description` and `command` are never read.
- **Silence still runs while the card waits on background agents.** Each hook of a background agent restarts it, so the card turns Stuck only after 5 minutes (default) without any hook from any agent, and a later hook brings it back (T48b). A background agent sitting in one long tool for longer than that will show Stuck; accepted over a card that could stay Running forever.
- **The count resets on a main `UserPromptSubmit`** (T10, T45): the turn of an agent reporting back recounts at its own `Stop`. Meanwhile the badge reads plain Running.
- **`SessionStatus.backgroundAgents` is 0 outside Running**, so a permission dialog raised by a background agent shows plain Needs permission, and the count reappears when the card returns to Running.
- **The event log allows the key `backgroundAgents`.** The end-to-end scenario found that the store refused such a `turnStopped`, so the event was missing from the replay log.
- **A dialog raised by a background agent survives the main `Stop`** (T39c, found in review): the card stays Needs permission and keeps the count, which shows again when the agent's next tool event returns it to Running.
- **T39b, T39c, T47c and T51f are unit-test only**: a `Stop` with background agents while a dialog is up, while already waiting, or while stuck needs a CLI race to reproduce end to end.
- **No screenshot is retaken**: none of the README images shows a card waiting on background agents.
- **Local UI tests need Node 22.22+ or 24.15+** since the jsdom 31 bump; this machine has Node 23.7, so they were run with `npx -p node@24` and `LC_ALL=en_US.UTF-8` (two tests format numbers with the system locale). CI uses Node 24.

## 2026-12-05: instructions at global and board level (issue #10)

The owner settled the design in a grilling session on issue #10, which absorbs #8 and #9. Contract revisions: `commands.md` 15 (§4.15), `adapter.md` 6, `schema.md` 8 (migration 0006), `fake-cli.md` 7.

- **`--append-system-prompt-file`, not CLAUDE.md and not `--system-prompt`.** It keeps the CLI's own prompt and its CLAUDE.md loading, leaves the worktree clean, and follows the rule that per-session configuration goes in through flags. A file, not `--append-system-prompt <text>`, so the text never shows in `ps` and never meets the command-line limit.
- **Composed again at every resume**, from the instructions as they are then. A running session keeps what it started with.
- **Layered, global then board, each repo then inline**, with a per-board "Ignore global instructions" switch. One header line tells the model that board instructions win on conflict.
- **A bare cache repository per URL, a ref per branch or tag.** `git fetch --depth 1` into `refs/switchyard/<hash>` and reads with `git ls-tree`/`git cat-file`: no working tree to keep clean, and two levels pointing at the same URL with different refs share one clone. This is the first remote git access in Switchyard; it lives apart from the worktree crate, which stays local-only.
- **Credentials stay with git.** System `git`, `GIT_TERMINAL_PROMPT=0`, no stdin, `SSH_AUTH_SOCK` passed through for the SSH agent. URLs with a password are refused. Only `https`, `ssh`, scp-style and `file` URLs are accepted; `http`, `git://` and `ext::` are not.
- **10 s per fetch, in parallel, then the cached copy.** A failure gives the `instructionsStale` notice; with no cache the source is skipped. In test mode only `file://` is fetched, so tests never reach the network.
- **Limits:** a warning over 32 KB, a refused launch over 256 KB.
- **Recorded per launch, not per session**, because a resume can carry different instructions: the SHA-256 of the text, its size and each source's commit. The text itself is not stored.
- **No feature flag**, by the owner's decision: the feature ships enabled.
- **The Settings dialog moves to tabs** at the same time, by the owner's request, because it had become too long.

Amended after the implementation and its review (2026-12-05):

- **Fetches into one cache repository are serialised.** Two fetches into the same bare repository collide on git's `shallow.lock`. A launch whose two levels use one URL with different refs can therefore wait about 20 s, not 10. That case is rare and the result is correct, so it was accepted.
- **No `GIT_SSH_COMMAND='ssh -o BatchMode=yes'`.** It would override a `core.sshCommand` the user has set. The packaged app has no controlling terminal, so ssh cannot prompt for a host key or a passphrase: it fails, and the 10 s timeout covers the rest. Only a development build started from a terminal could hang until that timeout.
- **`https://host:port/` is accepted**, for self-hosted servers. The first contract text left the port out by omission.
- **scp-style addresses are never refused as `credentialsInUrl`.** Their user part ends at `@` and cannot hold a password, and an `@` in the path is legitimate.
- **`GIT_ALLOW_PROTOCOL=file:https:ssh`** is set on every fetch, as a second barrier behind URL validation.
- **The `instructionsStale` notice covers content errors too**, such as a deleted path, with neutral wording, because the notice cannot tell a failed fetch from a missing file.

## 2026-12-05: removing worktrees when a card, a column or a board is cleared (issue #17)

The behaviour was settled with the owner in issue #17; these are the choices made in implementing it. Contract revision: `commands.md` 16.

- **One bulk command, composed by the UI.** `worktrees_remove` takes a scope (card, column, board) and does the removal with its own two-step token protocol. `card_archive`, `card_delete` and `board_archive` are unchanged: the UI calls `worktrees_remove` first and the archive or delete only when nothing failed. Adding a removal option to three commands would have repeated the token protocol three times. The cost is that the two calls are not one transaction: a card started between them makes the archive or delete refuse with `sessionActive`, the worktrees already removed stay removed, and they are recreated by the next start, as after **Remove worktree**.
- **The first token is a preview.** The first call lists the worktrees, their dirtiness and the live cards that will be skipped. The archive and delete dialogs already hold the user's first confirmation, so the UI presents T1 straight away; only the dirty step shows a second dialog, as the working rules require. The bulk **Remove worktrees…** shows the list in its own first dialog.
- **Archive board stops on a live card** before removing anything: the preview's `cardIds` is checked, because `board_archive` would refuse afterwards.
- **"Keep the dirty worktrees"** removes the clean ones and still archives or deletes the card. A deleted card's kept worktree stays on disk and in `worktree_list`, as every worktree did before this change.
- **Dirtiness is read again at removal time**: a worktree that became dirty after the first step is kept, never forced without the second step.
- **The second token is bound to the worktrees it listed** (found in implementation): a worktree dirtied between the two steps is kept, not forced, because the user never saw it in the second dialog.
- **A card whose worktree another live card uses is listed in `skippedCardIds`** (found in review), and the card Archive and Delete treat a non-empty `skippedCardIds` like a failure, so the card is never cleared while its worktree is left behind unannounced. Archive board stops on it too, so a live card on another board sharing a worktree also stops it; this needs a session pointed at another card's worktree and is rare.
- **"Keep them" on a card shows a short notice** that the dirty worktrees stay on disk.
- **Locally, the UI suite has three environmental failures** on the owner's machine: two number formats follow the system locale (they pass with `LC_ALL=en_US.UTF-8`) and `tauri.test.ts` cannot load `docs/contracts/commands.md?raw` with Node 23.7 against the jsdom 31 bump (#2), which needs Node 22.22, 24.15 or 26. CI passes them; the local Node is the owner's to upgrade.

## 2026-12-05: background shells count too (issue #25, owner's decision)

The owner decided that a background shell still running when the main agent stops keeps the card Running, like a background agent. This reverses "Only `subagent` and `workflow` entries count" above.

- **Counted types: `subagent`, `workflow`, `shell`.** Monitors, teammates, cloud sessions and MCP tasks still do not count.
- **The trade-off, accepted:** a shell that never ends (`npm run dev`, `tail -f`) keeps its card Running for as long as it runs, and no Waiting for me notification fires. A background shell sends no hook, so after `silence_ms` (5 minutes by default) with no other signal the card turns Stuck, which at least flags it.
- **The field is renamed `backgroundTasks`** (`turnStopped.backgroundTasks`, `SessionStatus.backgroundTasks`, the event-log key), and the badge reads "Running · N background tasks". The old name was on `main` for under an hour and in no release, so no alias reads it.
- **Unverified:** the hooks docs list a background subagent reporting back among the turns that fire `UserPromptSubmit`, but not a background shell finishing. The design does not depend on that hook: any main turn ends with a `Stop` that recounts. It does depend on the CLI waking the main agent when a background shell finishes, which the docs' "paused waiting for background work to wake it back up" suggests but no recording shows yet.
- **The end-to-end scenario is renamed `background-tasks`** and adds a phase where only the shell is left.

## 2026-12-05: screenshots of the instructions (issue #10)

Contract revision `commands.md` 18: `AppSnapshot.startupDialog` and the scene's `openDialog`, test mode only, so a shot can open Settings on a tab, Board settings, or a board's instructions preview without synthetic input.

- **The Settings dialog and the preview are 820 px wide** (`size="large"`). At 560 px the five tabs wrapped onto two rows and pushed Save off a 768 px window, and the preview's `Source:` lines wrapped.
- **Dialogs no longer give initial focus to an element with `tabindex="-1"`.** The first focus landed on an unselected tab, which showed a focus ring on General while Instructions was selected. Every dialog uses the same rule.
- **Each shot's temporary directory is `/tmp/sy-XXXXXX`**, falling back to the system temporary directory, so the `file://` URLs shown stay short. It is still fresh per shot and deleted afterwards.
- The seeder makes a local `handbook` repository with `file://` sources (the only scheme test mode fetches) and fetches them through `instructions_preview` before the app starts, so the shots show real commits.

## 2026-12-05: Remote Control per card (issue #12)

The owner settled the design in a grilling session (issue #12). Contract revisions: `adapter.md` 7, `commands.md` 19, `events.md` 5, `schema.md` 9 (migration 0007), `fake-cli.md` 9. CLI checked: 2.1.326 (`claude --help`, `claude remote-control --help`) and https://code.claude.com/docs/en/remote-control, read 2026-12-05.

- **Approved exception to the scope of version 1.** `BUILD_PROMPT.md` §2 lists "remote sessions" as out of scope. The owner ruled that this feature is different: the session still runs locally, in Switchyard's terminal, and can also be reached from claude.ai/code or the Claude app.
- **The launch flag and the in-session command only.** The `claude remote-control` server mode spawns sessions that no card owns, so it is not used.
- **Turning it on for a live card types `/remote-control <name>`** into the terminal, only while the card is waiting for me, so it never cuts into a turn. **Turning it off only opens the CLI's panel**, because the CLI has no plain off command and a resume reconnects by itself.
- **The relay reports whether `CLAUDE_CODE_BRIDGE_SESSION_ID` is set**, never its value, in a header, from both hooks and the status line. The status line matters because typing a slash command may fire no hook. The badge comes from this and not from the switch, so a `/rc` typed by hand shows too.
- **The flag is passed as `--remote-control=<name>`**, because its value is optional and a separate argument could swallow the prompt. Unverified until the gate's manual run.
- **"Requested but not active" waits 30 s** after the spawn or the typed command, then shows at the next hook or status line. Switchyard does not try to find the cause: the CLI prints it in the terminal.
- **Known limits.** The badge lags until the next hook or status line. Text already typed at the prompt is not cleared before the command is typed.
- **The gate's manual run with the real CLI must confirm** that hooks fire for prompts sent from the phone or web, that hook commands see the bridge variable, the `=` form of the flag, Enter after the typed commands, and what the flag does on a resume. If hooks do not fire for remote prompts, the work stops and is reported before it ships.
- **Control characters in the Remote Control name become spaces**, in the launch flag and in the typed command, so a card title cannot type an early Enter or other keys into the session (adapter engineer's choice, kept).
- **`remote-control-resume` belongs to the `remote-control-launch` row** of `fake-cli.md` §5, as the later scenario of its chain.
- **The adapter reports Remote Control on every hook and status line, repeats included** (`adapter.md` revision 8). Reporting only changes made the "requested but not active" notice impossible: the first report, a few milliseconds after the spawn, came before the grace period, and no later one followed. The test engineer found it as finding RC-1 in the end-to-end suite. The core already ignores values that change nothing.

## 2026-12-05: spaces with fixed state columns, a stopped state and flags (issue #26), contracts

The behaviour was decided with the owner in issue #26. These are the contract choices, made by the orchestrator and the architect. Revisions: `commands.md` 20, `state-machine.md` 5, `schema.md` 10, `events.md` 6, `fake-cli.md` 10, `adapter.md` 9, and `README.md` §11 (renumbered when main's issue #12 revisions were merged first).

- **Space in the UI, board in the code.** The UI, the README and `GLOSSARY.md` say "space"; commands, types, events and tables keep `board`. A full rename is out of scope for the issue, and costs a migration and every contract for no user-visible gain. The mismatch is stated in `commands.md` §1 and the glossary.
- **`stopped` is a new state, not a flag on `ended`.** Wire name `stopped`. T28 now needs `stopRequestedBy == user` and still gives `ended`; the new row T28e (`appQuit`) gives `stopped`; T29 (`processLost`) gives `stopped` whatever was requested. A new state, rather than a reading of `exit.stopRequestedBy`, keeps the column a pure function of the state, which the UI groups on. `ExitSummary` is unchanged. `stopped` is resumable and restartable exactly like `ended`: every rule of `commands.md` §4.7, the `draftPrompt` patch and attachments accept it. It never notifies and does not keep the computer awake.
- **A user's Stop is never overwritten by a quit** (T27). If the user pressed Stop and the app quits before the process has exited, the card ends `ended`, because the user decided. Without this, the latest requester would win and a user's Stop could show as Stopped.
- **Existing cards are not converted.** Cards that ended through a quit or a crash before this version stay `ended`. Rewriting their state in a migration would make the migration a second writer of card state, which the architecture forbids; they are still resumable as before.
- **The five column groups are a named definition, `StateGroup`,** in `commands.md` §3 and in `switchyard-state` (`SessionState::group()`), so the core and the UI share one mapping. It is not on the wire; the UI groups `BoardView.cards`.
- **Card order is `createdAt`, then `id`, everywhere** (spaces, views, search, import). Cards already have `created_at` (migration 0001), so nothing is back-filled. The ID tie-break needs a monotonic UUID v7 generator, now required by `commands.md` §1, so cards created in the same millisecond (an import) keep their order. `CardSummary` gains `createdAt` (it was on `CardDetail` only) so the UI can place a card whose state changes.
- **Columns retired.** `column_*` commands, `Column`, `BoardView.columns`, `columnId`/`position`/`toIndex` on cards, the import column, `columnNotEmpty`, and `BoardGetRequest.includeArchived` (it only listed archived columns). `card_move` keeps `{ cardId, toBoardId }`; a moved card keeps `createdAt`, so it takes its creation-time place.
- **Bulk actions on the Ended column.** `worktrees_remove` gets a `cards` scope (a list of card IDs) in place of `column`, because a column is no longer an entity; the UI passes the Ended column's cards. Live cards in a `cards` scope are skipped, as on a board. A new `cards_archive { cardIds }` serves "Archive all": all or nothing, refusing with `sessionActive` if any card is live, so a card resumed after the dialog opened is never archived by surprise.
- **Views are the six built-ins** (Needs me, Working, Stopped, Recently ended, Drafts, Flagged); custom views and `boardByState` are removed, and `View` loses `builtIn` and `display`. Recently ended holds `ended` only: failed cards are already in Needs me.
- **The space filter goes to `view_cards { viewId, boardIds? }`,** rather than having the UI call `cards_search` with a copy of each view's filter. The core stays the one owner of the built-in filters, and the UI cannot drift from them. `costs_totals` with a view scope takes the same `boardIds`, so the total matches the list shown. `views_list` counts ignore the filter, so a filtered view never hides a Needs me card from the badge.
- **New settings** `cardDetail` (`full`/`reduced`), `panelCollapsed`, `viewSpaceFilter`, stored as `settings` rows like the others. `viewSpaceFilter` rejects unknown boards on write and leaves out archived ones on read, so an archived space never filters a view to nothing by surprise.
- **Flags.** `CardSummary.flagged` and `flagMessage`, `card_set_flag`, `flag_messages_list`, `flag_message_remove`, `CardFilter.flagged`, and a `flagMessages` data entity with no IDs (a message is content, not an ID). The message is trimmed, empty means none, over 200 characters is refused. The recent list keeps 10 distinct messages, compared exactly, and is stored in a table `flag_messages` (the issue said `flag_templates`; "messages" matches the commands). A flag can be set on any card, archived or live, because it never touches the session.
- **One migration, 0008,** drops `columns`, `views`, `cards.column_id`, `cards.position` and `boards.import_column_id`, and adds the flag columns and `flag_messages`. `boards` must be rebuilt too, because SQLite cannot drop a column used by a foreign key, and `session_launches` is rebuilt so its `outcome` can be `stopped`. The rebuilds follow SQLite's documented procedure, with foreign keys off around one transaction and `foreign_key_check` before the commit; the runner switches foreign keys off only for a file that starts with a marker line.
- **Backup before any migration.** Before applying a pending migration to an existing database, the store writes `switchyard.sqlite3.pre-<NNNN>.bak` (the real file is `switchyard.sqlite3`, not `switchyard.db` as the issue wrote) with `VACUUM INTO`, because a plain copy of a WAL database can miss committed data. An existing backup is never overwritten. A failed backup stops the start with an error and no migration runs. The rule covers every later migration too, not only 0008.

## 2026-12-05: spaces, stopped and flags (issue #26), implementation

Choices made by the engineers while implementing the issue #26 contracts, accepted by the orchestrator.

- **The store does not depend on the platform crate.** The backup's 0600 mode goes through a callback: `Store::open_with(path, make_private)`, which the app calls with the platform module's `ensure_private_file`. `README.md` §2 forbids a store → platform dependency. `Store::open(path)`, used by tests and the e2e harness, skips the mode step.
- **The backup's `.tmp` file is created empty at 0600 before `VACUUM INTO`,** and set to 0600 again after, so the copy is never readable by others, not even for a moment.
- **Reasons the contract left unnamed:**
  - `viewSpaceFilter` with more than 1000 entries gives `invalidArgument` with reason `tooMany`.
  - `cardIds` that is empty or over 1000 (`cards_archive`, the `cards` scope) gives `field: 'cardIds'`.
  - `boardIds` over 1000 gives `field: 'boardIds'`.
- **Creating a card on an archived or missing board** is refused in the store too, not only in the app.
- **`SessionState::is_exited()`** (`ended`, `stopped`, `failed`) replaces every `ended | failed` check in the app, so `stopped` is resumed, restarted, and has its draft prompt and attachments edited exactly like `ended`. `ExitOutcome::of_state` gives `stopped` for a launch that ended that way.
- **The UI's card menu is new.** "Flag…" lives in a ⋯ menu on each card, shown on hover or focus, since cards had no menu. A card is a `div role="button"` in spaces and views so that the menu button can sit inside it.
- **Archive all and Remove worktrees… on the Ended column act on the cards the column shows.** With a filter active, that is only the matching cards, and the confirmation says so.
- **Views have the same filter row as spaces** (search, Model, Repository, Tags, Flagged), without the State filter, because the state is the view itself. The search intersects `cards_search` with the view's cards.
- **⌥⌘←/→ and ⌘\ are handled on `window` in the capture phase,** and the xterm key handler lets them through, so they work with the focus in the terminal.
- **`@dnd-kit` stays,** for the reordering of board repositories. Only card drag and drop is gone.
- **Layout limits (UI fixes after review):**
  - Space columns are `minmax(176px, 1fr)`, so all five fit at 1280 px with the expanded panel; below that the space scrolls sideways.
  - With a card open, the single-column strip keeps at least 300 px. The card panel's displayed width is clamped to keep it, but the saved width changes only when the user resizes.
  - The strip's header turns compact under 640 px.
- **Monogram colours** start at `hsl(h 52% 34%)` and are darkened until white text reaches 4.6:1, for every hue.
- **Shortcuts are ignored while a modal dialog is open.**
- **The start-up scene finishes starting its cards before it reports the start-up card.** The "never follow" rule fixes the open card's column when its summary first arrives, so a scene card read while still a draft would stay on Draft. Test mode only.
- **The Spaces filter keeps archived spaces on write** (commands.md §3, amended). Reads leave them out, so without this a toggle in the UI would drop them for good.
- **The start-up scene waits for the opened card to settle.** Finishing the starts was not enough: a started card is `running` until its first hook events arrive, and the scene card was read in Working. The scene therefore waits until the opened card's state has stayed the same for 1.5 s (at most 10 s), and `app_snapshot` holds `startupCard` back until then (at most 30 s). Test mode only; written into `commands.md` §5.
- **Terminal screenshots use the collapsed rail,** so the card panel keeps about 884 px at 1280 px and the fake CLI's 100-column output fits.

## 2026-12-05: Remote Control (issue #12) merged into spaces (issue #26)

Issue #12 reached `main` while issue #26 was on its branch. Choices made in the merge:

- **#12 keeps migration 0007; #26's rebuild becomes 0008** (`schema.md` §3g, backup `pre-0008`). Migrations already on `main` are never renumbered. The rebuild of `cards` carries `remote_control` with 0007's definition, and the migration test starts from a version-7 database with the switch on for one card.
- **Contract revisions in landing order:** #12's revisions stay as `main` shipped them, and #26's follow: `commands.md` 20, `schema.md` 10, `events.md` 6, `fake-cli.md` 10, `adapter.md` 9.
- **The Remote badge shows in Reduced as well as Full.** Issue #12 asks for the badge on the card with no exception, and like the state badge it is live state that the user acts on. It sits in the status row beside the state badge in both faces.
- **The generic-card rule on `remote_control` stays in the store,** not as a `CHECK` in the rebuilt table, so the 0008 rebuild only drops and adds what issue #26 decided.

## 2026-12-07: `origin/main` as the default "start from" of a new repository

- **Adding a repository to a space pre-fills its base ref with `origin/main`,** in Space settings and in the New space dialog. The UI sends it explicitly with `board_repository_add` / `board_create`, so the contract's own default (none, the repository `HEAD`, `commands.md` §4) is unchanged and other callers are unaffected. Clearing the field still means `HEAD`. A repository with no `origin/main` fails at worktree creation with `gitFailed` until the field is edited.

## 2026-12-09: two-letter space icons, with a custom text and colour

- **The default icon shows two characters,** so spaces that share a first letter differ: the initials of the first two words of the name, else the first two letters of a one-word name ("Sw"). Words split on spaces, `-`, `_`, `.`, `/` and camel case, so `yontrack-switchyard` and `YontrackSwitchyard` both give "YS". The single-word form keeps the second letter lower case so it reads as a name, not as initials.
- **Text and colour can be set per space** in Space settings (`board_set_icon`, migration 0009). Null in either keeps the derived value, so existing spaces look as before apart from the second letter. One command sets both, since the dialog edits them together and a reset clears both.
- **The custom text is limited to 2 Unicode scalar values,** checked the same way in the core and in SQLite's `length`. An emoji made of several code points (a flag, a family) is refused rather than measured in graphemes, which neither side can count consistently.
- **The text colour follows the background:** white, or near-black `#1a1a1a` when white would not reach 4.5:1 on a custom colour. Derived colours are always dark enough for white.

## 2026-12-11: notes on a card (issue #32)

Decided with the owner in a grilling session; contracts `commands.md` 22, `schema.md` 12, `events.md` 7.

- **A Notes pane in the drawer, toggled like Details** (of three proposals: a pane, a side column, a floating sheet). It keeps the terminal and the notes visible together without reflowing the PTY's width, and matches an existing pattern.
- **Plain text, saved as you type** (debounced about 400 ms, flushed on blur and close), not Markdown: rendering would break the "click and type" feel.
- **No empty notes are stored.** The core refuses a body that is empty after trim, and the UI deletes a note emptied by the user instead of saving it.
- **64 KB per note, in UTF-8 bytes,** enforced by the core and by a `CHECK`: far above any real note, low enough to keep `card_notes_list` cheap.
- **Writes are refused on an archived card** (`notFound`, the existing convention for "archived when the command needs it active"); archived cards cannot be opened, so the Archived list only shows the count.
- **An edit does not bump the card's `updatedAt`, nor emit a `card` upsert**: only create and delete change `noteCount`. This avoids re-rendering the board on every keystroke save.
- **The pane's open state (per card) and height (global) live in `localStorage`,** as viewer conveniences like the drawer width.
- **Implementation choices** (after the independent review):
  - ⌘-click on a URL opens the URL under the caret in the plain textarea through `url_open`. There is no separate linkified layer, so click-and-type stays seamless.
  - Opening the pane focuses the single empty field, or **+ New note** when notes exist, so a keystroke cannot edit the newest note. A pane restored open from storage takes no focus.
  - Without a terminal, the pane sits above the Details region, so above *Prompt and setup* on a draft.
  - The pane does not list again after its own writes (§4.17). Each successful write expects one `cardNotes` event, which expires after 2 s, and a write generation discards stale list responses. An external event is merged and never overwrites unsaved text. If an external change and one of the pane's own writes land in the same instant, the external one can be missed until the next change, because the two cannot be told apart on the wire.
  - Writes still in flight when the pane unmounts keep updating its item state, so a close during a create cannot create the note twice. A failure after unmount shows a toast.
  - The screenshot seeder backdates note times by writing to the closed database with `rusqlite`, now a workspace dependency shared with the store. The store has no API to backdate, and adding one only for screenshots was not worth it.
  - At most 200 card IDs are remembered in `switchyard.notesOpen`.

## 2026-12-17: favourite cards

Asked by the owner: a star on a card, like the flag, and a view of the favourite cards only. Contracts `commands.md` 23, `schema.md` 13; migration 0011.

- **A favourite is its own mark, not a kind of flag.** A flag says "look at this", with a message; a favourite says "I come back to this". Keeping them apart lets a card be both, and leaves the Flagged view and the recent flag messages unchanged.
- **A boolean with no message**, set by `card_set_favourite { cardId, favourite }`, one idempotent command. Setting the value a card already has is not an error, so a double click cannot fail.
- **The Favourites view comes last (position 6),** after Flagged, so the positions of the six existing views, and the README screenshots built on them, do not move.
- **It behaves like a flag everywhere else:** it survives every state change, archive, unarchive and move; it can be set on an archived or live card; an archived card leaves the view and comes back on unarchive.
- **The UI mirrors the flag:** an item in the card's **⋯** menu (Add to / Remove from favourites) and a **Favourite** toggle in the card panel's header, a filled gold star by the title on the face (Full and Reduced), and a **Favourites** toggle in the filter bar. A star button laid over the card face was not added: the face is a single button and cannot hold another control, and the hover-only ⋯ menu already holds the card's actions.
- **British spelling** ("favourite"), as in the rest of the app ("colour") and the owner's request.

## 2026-12-17: notes on a space

Decided with the owner from three clickable UI proposals; contracts `commands.md` 24, `schema.md` 14, `events.md` 8, `adapter.md` 10, `fake-cli.md` 11.

- **Proposal A, "sticky notes"** (of A sticky notes, B a folding rail with a review dialog, C an inbox with drag to Draft): a Notes column in a warm tint to the left of Draft, edited in place and saved as you type, with Start task and Delete on hover, each with Undo.
- **The Notes column shows on a space's board only** (owner): not in the cross-space views, and not one of the columns ⌥⌘←/→ steps through when a card is open.
- **Plain text, ordered by dragging, no mention when a space is archived** (owner). Hence a `position` per note, dense from 0, like board repositories; new notes go to the top.
- **Print mode, for the title only** (owner, 2026-12-17). The architecture invariant "no print mode" is about sessions. The one-shot title run (`claude -p --model haiku`, `adapter.md` §5.10) is not a session: no PTY, no hooks of ours, no card tag, never a state signal. It has no tools, no MCP and no slash commands, saves no transcript, gets the note on standard input, and runs in an empty folder of the data directory. `--bare` was rejected because it never reads the OAuth login.
- **The click on Start is the consent to send the note to Claude** (owner); no extra warning. Card notes stay never sent.
- **The note's text becomes the draft prompt verbatim, and the note is deleted** (owner). No "keep the note" option.
- **If the run fails, times out (30 s), or Claude Code is unavailable, the title falls back to the note's first line** (80 characters), and the UI says so. A failure never loses the note or blocks the card.
- **The card is always a Claude Code card**, whatever the default agent: a Generic card would need a command, and Haiku titled it for Claude. Model, permission mode, Remote Control and repositories follow the New card defaults.
- **The run uses the space's Claude profile**, so it bills and logs in the same account as the space's sessions.
- **A card note can move to its space's notes** (owner's extra requirement), in one transaction, keeping its body and times; the card note is deleted. It lands at the top. Undo is offered for Start and Delete of a space note; the move offers none, since nothing is lost (the note is in the space's notes).
- **While a note is starting it cannot be edited or deleted** (`invalidState`); the mark lives in memory, so a quit leaves the note as it was.

UI decisions for the Notes column (ui-engineer, 2026-12-17):

- **Pointer events, not HTML5 drag and drop, for reordering notes.** Tauri's native drag-drop handling (`dragDropEnabled` is on, and `ui/src/core/dragdrop.ts` takes files through it) swallows the webview's HTML5 drag events, so a note is dragged with pointer events (pointer capture, a 5 px threshold so a click still edits, a drop line showing where it lands). dnd-kit is used elsewhere for handles; here the whole note is the target of a click, so a small own implementation is simpler and testable. The keyboard alternatives are Alt+Up and Alt+Down on a focused note and Move up / Move down in the note's menu.
- **New note is ⌥⌘J, not the mock-up's ⌥⌘M**: macOS reserves ⌥⌘M ("Minimize All"). ⌥⌘J does not clash with `domain/shortcuts.ts` (⌘\, ⌥⌘←/→, ⌥⌘N) or the menu (⌘Q). It only acts on a space's board with no card open.
- **The Notes column keeps its subscription to `boardNotes` in the column's own hook**, as the Notes pane of a card does for `cardNotes`, and not in the global reducer: only the column shows the notes, and its own writes must not trigger a re-read (`WriteTracker`, `domain/boardNotes.ts`). The reducer gained what other screens need: toasts with an action (`Undo`) and the highlighted card.
- **The six columns fit at 1280 px with 150 px state columns and a 160 px Notes column** (`domain/layout.ts`, `.columns--notes`): 160 + 5 x 150 + 5 x 14 = 980, within the 992 px a 1280 px window leaves beside the expanded panel. Without the Notes column (cards open do not show it; views have their own lists) the state columns keep their 176 px.
- **Undo of a delete or a start is a plain command sequence in the UI** (`board_note_create` at the former index, and `card_delete` first for a start), as the contract says; the recreated note is shown with a brief highlight since it is new to the list.
- **Move to space notes offers no undo and no confirmation** (the owner's decision above); a card note with unsaved text is saved first so that the text on screen moves.
- **A note emptied by the user is deleted without a toast**, like an emptied card note; Delete (the button) has the Undo toast.


Core decisions for notes on a space (core-engineer, 2026-12-17):

- **The run goes through a new platform function, `process::run_capture_with_stdin`**, and its folder is `DataDir::title_run_dir()` (`<data>/title-run`, created 0700 on first use and left empty). `run_capture` closes stdin and `run_inherit` inherits the environment and stderr, and neither fits a run with an allowlisted environment and the note on standard input. It is blocking, so `board_note_start` runs it in `spawn_blocking`.
- **Every way the title run cannot start is the same fallback as a failed run**: the probe finds no program, the adapter returns no run or an error, the test policy refuses the program (checked again by canonical path, besides the probe's own check), the space's profile directory no longer exists, or the `title-run` folder cannot be created. The log records only the note ID, the outcome label (`agent`, `unavailable`, `timeout`, `exit <code>`, `empty`, `failed`) and the duration.
- **The 30 s timeout is the adapter's (`OneShotSpec.timeout`)**; tests shorten it with `AppCore::set_title_timeout_for_test`, behind the `test-clock` feature like the other test seams. Not a contract change.
- **The start commit is one store transaction** (`Store::board_note_start_commit`): it re-reads the note, sets `draftPrompt` to the body as stored in that transaction, inserts the card like `card_create` does for a card that follows its board (the board's primary repository checked), deletes the note and renumbers. A note deleted meanwhile, or a board archived meanwhile, is `notFound` and changes nothing; the starting mark is an RAII guard, so it is cleared in every outcome, a cancelled command included.
- **The first-line fallback drops control characters and splits on `\r\n`, `\r` and `\n`** (review fix; it was first left as the contract words it). A pasted note can hold escape sequences or a bare `\r`, which would otherwise end up in a card title.
- **`Rig::with_sidecar`** (e2e) builds a private copy of the fake with any sidecar, for `titleRun`; `Rig::new(Some(version))` is now a shorthand for it.

Core review fixes for notes on a space (core-engineer, 2026-12-17):

- **In-flight title runs are tracked in the platform seam** (`process::RunningGroups`, passed to `run_capture_with_stdin`; the run registers its process group after spawn and removes it however it ends). `AppCore::app_quit` kills every registered group before it stops the sessions. The Dock quit, log-out and SIGTERM paths all end in `on_exit`, which calls `app_quit`, so they are covered. The interrupted start finishes with the first-line fallback.
- **The starting check and the write are atomic** (`Inner::unless_starting`): `board_note_update` and `board_note_delete` run their check and their store write while holding the starting-marks lock, so a start cannot set its mark in between. Lock order is marks then store, and nothing holds the store lock while taking the marks. The lock is never held across the title run.
- **The starting check comes before the body check** on an update, so the result for a starting note is `invalidState` whatever the body.
- **The fake CLI's `is_print` stops at `--` and skips the value of every flag that takes one** (the title run's and the session launch's), so a prompt or a `-n` value of `-p` is not print mode.
- **The log test sets a global subscriber**: a per-thread one is ignored once another test of the binary has made the callsite uninteresting. `tracing-subscriber` (`fmt`, `std`) is now a dev-dependency of `switchyard-app`, the same version the core already uses.

## 2026-12-18: Homebrew ships a cask, from GitHub release assets

The owner wanted Switchyard installed as a regular application, in `/Applications`, and chose a cask that removes the quarantine attribute, with the archive as a GitHub release asset. This replaces the formula with a bottle (2026-11-29, "delivery spike uses a formula with bottles") and amends the delivery rule in `CLAUDE.md`, which allowed only GitHub Packages or GitHub Pages.

- **Why not the formula.** A formula installs only into Homebrew's prefix, and its `post_install` runs in a sandbox, so it cannot place the app in `/Applications`. A symbolic link is not listed reliably by Spotlight or Launchpad.
- **Quarantine, checked in Homebrew 7.0.21's source.** Every cask download is quarantined; `--no-quarantine` was deprecated in Homebrew 5.0.0. With no Developer ID secrets, the cask's `postflight_steps` runs `/usr/bin/xattr -dr com.apple.quarantine {{appdir}}/Switchyard.app`. The steps sandbox allows writes to the app directory (`cask/artifact/install_steps.rb`), and `{{appdir}}` is expanded in `run` arguments (`install_steps.rb`, `CONTENT_PATH_TOKENS`). The signing audit runs only for official taps or with `--signing`. Homebrew's Acceptable Casks forbid bypassing Gatekeeper in official taps; this tap is not official. When notarization exists, `render-cask.sh` drops the step and CI checks Gatekeeper instead.
- **Structured steps.** Homebrew 7.0.0 deprecated Ruby flight blocks in third-party taps (warnings until 2027-12-11), so the cask uses `preflight_steps` and `postflight_steps` only.
- **Moving formula users.** `tap_migrations.json` maps `switchyard` to `yontrack/switchyard`, and the formula is deleted from the tap. Homebrew's update reporter (`cmd/update_report/reporter.rb`) then installs the cask itself when it is trusted, or prints the commands. The formula's README had users install by full name, which trusts the formula only, so most will see the commands; the README gives them. The formula's caveats suggested a link at `/Applications/Switchyard.app`; the cask's `preflight_steps` removes that path only when it is a link whose target contains `/switchyard/`. The `migrate` job of `release.yml` runs this path on every release.
- **Stamps.** `GHCR.BOTTLE` is gone. RELEASE needs `GITHUB.RELEASE` (the release and its asset), `HOMEBREW.TAP` and `BREW.INSTALL` (install and migration), with `BREW.INSTALL` recorded last. `resolve` refuses a version that has a GitHub release, and still one with a bottle on GitHub Packages.
- **`zap` keeps the data directory**, which holds the cards' worktrees and so possibly uncommitted work (the rule "Confirm destructive actions").
- **No `switchyard` command.** The cask installs the app only. The formula's launcher (`--version`, `--foreground`) is gone; CI launches the app's executable directly (`packaging/macos/launch-check.sh`).
- **The bottles stay** on GitHub Packages, for the formula's releases, which the `migrate` job installs.

## A shell in a card's worktree (issue #37, 2026-12-18)

Decided with the owner, who chose proposal B (a split pane in the drawer) from three mock-ups (tabs in the drawer, split, an app-wide dock):

- **The shell is not a session.** No launch, no state-machine input, no event log, no database row. It lives in memory, beside the sessions, and ends with the app. A shell outlives its card's session, so a command keeps running when Claude finishes.
- **It opens only in the active states** (Working and Needs me, `failed` and `stuck` included), and one per card. An already-running shell can be shown in any state.
- **Its environment is the app's minus what Switchyard or Claude Code own** (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTHROPIC_*`, `CLAUDE_CONFIG_DIR`, `SWITCHYARD_*`), not the session allowlist: it is the user's own terminal, and the login shell rebuilds the environment from their profile. `ANTHROPIC_*` is stripped too, so nothing the app inherited about credentials reaches it; a profile that sets them sets them again.
- **Test mode runs `/bin/sh -i` with `PS1='$ '`**, never the user's shell, so screenshots show no private prompt and tests depend on no startup file.
- **Archive, delete, space archive and worktree removal close the shell without refusing**; the UI's own confirmation says so. Only a busy shell asks before ✕ and before quit, since an idle prompt loses nothing.
- **The quit confirmation is reused** (`quitWithLiveSessions`) rather than a second dialog, with the busy shells listed in `sy:quit-requested.busyShellCardIds`.
- **The shell stream reuses the session terminal protocol** (`TerminalFrame`, snapshot, flow control) with its own commands, so the UI's terminal view and the core's screen model serve both.
- **⌥⌘T** shows or hides the pane; it was free in `ui/src/domain/shortcuts.ts`.

UI decisions for the shell (ui-engineer, 2026-12-18):

- **The card's shell button is a sibling of the card's button, not a child of the face.** The card is a `role="button"` element, so a button inside it would be nested interactive content (as for the issue chip and the card menu, which are siblings too). `CardCell` lays it over the card's top right corner; `CardFace` only keeps the room (`shellSlot`: a right padding on the heading), on the Full and the Reduced faces. Being outside the card's own button, a click cannot open the card twice. The card's `⋯` menu steps 30 px left on a card that has the button.
- **Start, show and focus are one app action, `showShell(cardId)`**, used by the card button, the toolbar button and ⌥⌘T alike: open the card, mark the pane shown, ask for the focus, and call `shell_open` when no shell runs. The pane appears with the `sy:shell` event, not with the command's result, so a result arriving after the shell's own exit cannot bring a dead shell back. A failure is an error toast, and the pane stays hidden.
- **App state holds `shells` (from `shells_list` after the snapshot, then `sy:shell`), `shellShown` (per card, in memory, dropped with the shell, default shown) and `shellFocus`.** A `shells_list` read ignores the cards a `sy:shell` event settled while it ran, so an old list cannot undo a newer event.
- **The pane's height is kept in `localStorage` (`switchyard.shellHeight`) for every card**, like the Notes pane's, between 96 px and 70% of the drawer (the session terminal keeps the rest). The handle resizes by drag and by ArrowUp and ArrowDown (Shift for larger steps). Full height hides the session terminal rather than unmounting it, so its attachment stays.
- **Same terminal view, parametrised**: `TerminalView` takes `kind: 'shell'` and the protocol client takes a `TerminalTarget` (`sessionTarget` or `shellTarget`) instead of the core, so the frames, flow control, links and font are one code path. The shell variant has no Shift+Enter mapping, no branch header and no status line.
- **⌥⌘T is in `isAppShortcut`**, so it works in both terminals, and does nothing while a dialog is open or no card is open. The Shell toolbar button is disabled (with the reason in its tooltip) on a card with no running shell that is not in an active state.
- **Archive on a card with a running shell now asks**, as it already did with a worktree: the confirmation is where "Its shell will be closed." is said. Archive all, Archive space and Remove worktrees… count the shells of their cards ("1 shell will be closed." / "N shells will be closed.").
- **The quit dialog keeps the session text and adds one sentence for busy shells.** With no live session its button reads "Close shells and quit".
- **Contract fixtures touched outside `ui/`:** `fixtures/contract/ConfirmationKind.json` and `QuitRequestedEvent.json` gained `closeBusyShell` and `busyShellCardIds`, because the UI contract test needs them to compile and pass. The core engineer added the fixtures of the shell types, and `contract.test.ts` has their schemas.

## Core decisions for the shell (core-engineer, 2026-12-18)

Small choices inside `commands.md` §4.20, issue #37:

- **A shell is its own small task, not a session task.** `core/crates/app/src/shell.rs` owns one task per shell (screen model, attachment, exit) and reuses the session's PTY reader and writer threads, output budget, `Attachment` and `ScreenModel`. The session task is entangled with the machine, the adapter and the database, so extracting a common task would have destabilised the session path. Shell attachment IDs live in the shell registry, so `terminal_ack` never reaches a shell and `shell_ack` never reaches a session.
- **Closing also signals the foreground job's group.** Job control puts a command in a process group of its own, so a SIGHUP to the shell's group alone leaves a command that ignores SIGHUP (`nohup`, `trap '' HUP`) running when the shell has gone. `platform::process::hangup` reads the terminal's foreground group before signalling and sends the same SIGHUP, then the same SIGKILL after 1 s, to that group too. The contract's behaviour (SIGHUP to the shell's group, SIGKILL after 1 s) is unchanged for the shell's own group.
- **Busy is read with `tcgetpgrp` on the master** (`portable-pty`'s `process_group_leader`), when asked: `shell_close` and the quit flow. A shell whose terminal cannot be read (gone) is not busy.
- **`shell_open` is serialised** by one async lock, so two opens of the same card start one shell and the second returns it. The idempotent check comes before the state check, so a running shell is returned in any state.
- **The archive family closes shells after its checks and before its write**, so a refused archive (`sessionActive`) leaves the shell running. Worktree removal closes a shell after the confirmation steps, just before git removes the worktree, and only the shells whose `cwd` equals that worktree's path.
- **`AppCore::quit_blocker_count`** (live sessions plus busy shells of cards with no live session) feeds the app's quit gate in place of `live_session_count`, which stays. A quit with only idle shells exits through `RunEvent::Exit`, whose confirmed `app_quit` closes them; the SIGTERM path ends the same way.
- **Test mode drops `PS1`, `ENV` and `BASH_ENV`** from the shell's environment before setting `PS1='$ '`, so a variable of the machine running the tests cannot reach `sh -i`.
- **`AppCoreConfig.shell_program`** needed `shell_program: None` in the other struct literals of the repository (the e2e rig, the screenshot seeder, the real-CLI example and the app tests), a mechanical edit.
