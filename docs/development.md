# Development

## Prerequisites

- Rust from rustup. The pinned toolchain (1.100.1, with rustfmt and clippy) is in `rust-toolchain.toml` and installs itself on first use. On this Mac rustup is keg-only: prefix cargo commands with `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
- Node 22.12 or newer (Node 24 LTS recommended) and npm. Use npm, not pnpm or yarn.
- macOS on Apple silicon, with the Xcode command line tools. This is the only supported development and build platform: there are no Linux or Windows builds and no prerequisites for them.
- Tests that launch the real app (`core/tests/binary_startup.rs`) run only with `SWITCHYARD_GUI_TESTS=1`. CI sets it. Nobody launches the app on a developer desktop from tests: killing it makes macOS offer to reopen its windows. Without the variable those tests print `SKIPPED` and pass.

## Layout

- `Cargo.toml` is the workspace root. Its `[workspace.package] version`, like every other copy of the version in the manifests, is the placeholder `0.0.0-dev`. The real version is computed at build time (see Versions below).
- `core/` is the Tauri application crate (`tauri.conf.json`, `build.rs`, `capabilities/`, `icons/`).
- `ui/` is the React, strict TypeScript, Vite front end.
- The root `package.json` holds convenience scripts and `@tauri-apps/cli` only.

## Install

```sh
npm ci              # root: the Tauri CLI
npm ci --prefix ui  # front end
```

`ui/.npmrc` sets `legacy-peer-deps` because npm 10.9 crashes resolving vitest's optional peers. Required peers are declared explicitly in `ui/package.json`.

## Run and build

```sh
npm run dev          # tauri dev: starts Vite on 127.0.0.1:1420 and the app window
npm run build        # tauri build: release bundles
npm run build:debug  # tauri build --debug --bundles app: target/debug/bundle/macos/Switchyard.app
```

### Relay binary

`switchyard-relay` is the small program Claude Code runs as a hook command and that forwards each event to the app (`docs/contracts/adapter.md` section 4). The app looks for it next to its own executable. Without it every session fails with `spawnFailed`.

- `scripts/build-relay.mjs` builds it (`cargo build -p switchyard-relay`, never `--workspace`) and copies it to `core/binaries/switchyard-relay-<host triple>` (ignored by version control), where `bundle.externalBin` expects it. It builds release unless Tauri says the build is a debug one (`TAURI_ENV_DEBUG`) or `--debug` is passed. `npm run relay` runs it by hand.
- `tauri build` runs it from `beforeBuildCommand` and puts the binary at `Switchyard.app/Contents/MacOS/switchyard-relay`.
- `tauri dev` starts `cargo run` at the same time as `beforeDevCommand`, so the relay would not be ready in time. `npm run tauri -- dev` goes through `scripts/tauri.mjs`, which builds a debug relay first. Calling the Tauri CLI directly (`npx tauri dev`) skips that step and fails in the build script until `npm run relay -- --debug` has been run once. In dev the app runs from `target/debug/switchyard`, and the debug relay that Cargo builds sits beside it.
- `bundle.macOS.signingIdentity` is `-` (ad hoc), so Tauri signs the relay and then the whole bundle. `codesign --verify --deep --strict` on the `.app` passes, and CI checks it. Developer ID signing and notarization happen in the release workflow, from the `MACOS_*` and `NOTARY_*` secrets (see Releasing).

## README screenshots

`node scripts/screenshots.mjs [--no-build] [--settle <seconds>] [board|terminal|permission]` re-takes `docs/images/board.png`, `card-terminal.png` and `needs-permission.png`. Re-take the affected ones whenever the UI they show changes.

For each shot it:

1. builds the fake CLI, the relay, the seeder and the debug app (skipped with `--no-build`);
2. runs `target/debug/seed-screenshots` into a fresh temporary directory: sample git repositories, a data directory with two boards and their cards (the two ended ones are run to completion headless with the fake CLI), a copy of the fake with a `promptScenarios` sidecar, and `scene.json`;
3. launches `Switchyard.app/Contents/MacOS/switchyard` with `SWITCHYARD_TEST_MODE=1`, that data directory, the fake, the scene, and `HOME` and `TMPDIR` inside the temporary directory. The scene starts the live cards (`fixtures/scenarios/readme-*.json`) and opens the shot's card;
4. waits for the app to exit. The scene carries a `snapshot` (the output PNG and `settleMs`, 8 s by default): once the page has loaded and the settle time has passed, the app renders its own web view to that PNG with `WKWebView takeSnapshot` (2x, web content only, no title bar or shadow), then quits cleanly. The scene's `webStorage` gives the terminal shots a card panel wide enough for the fake CLI's 100 columns. On a timeout the script sends SIGTERM and fails; an exit code other than 0 fails the shot (3 means the snapshot failed);
5. deletes the temporary directory.

The window is made fully transparent and click-through and moved off screen, so nothing shows, and no Screen Recording permission is needed: the app draws its own content. It never touches the real data directory, never runs the real `claude`, and sends no click or keystroke. In test mode the web view's storage is non-persistent, so the installed app's settings (such as the panel width) never leak in. Keep the display awake while it runs: a sleeping display makes WebKit stop painting xterm's canvas.

## Checks

Rust (from the repository root):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Front end (from `ui/`):

```sh
npm run lint
npm run format:check   # npm run format to fix
npm run typecheck
npm test
npm run build
```

Scripts and version consistency (from the repository root):

```sh
node --test scripts/*.test.mjs         # tests of the version, release and findings scripts
node scripts/sync-version.mjs --check  # exit 1 if a copy of the version differs (CI)
node scripts/version.mjs               # the version this checkout would build as
```

`npm run e2e` runs the end-to-end tests with `cargo test`. CI runs the same tests, and the Rust unit tests, with `cargo-nextest` (profile `ci` in `.config/nextest.toml`) for its JUnit report; locally `cargo test` is enough.

## Versions

Nothing is committed to make a release. The `VERSION` file names the line, `0.2`, and changes only to start a new minor or major version. `scripts/version.mjs` computes the version of a build from it and the git tags:

| Build | Version | Example |
| --- | --- | --- |
| CI on `main` | `X.Y.Z-rc.<run number>`, the candidate a GOLD promotion can release | `0.2.0-rc.412` |
| CI on another branch | `X.Y.Z-<branch>-<sha7>`, never released | `0.2.0-feature-x-0123abc` |
| outside CI | `X.Y.Z-dev` | `0.2.0-dev` |

`X.Y.Z` is the next patch of the line: one above the highest tag `X.Y.N` (or `vX.Y.N`, the 0.1 tags), or `X.Y.0`. Publishing `0.2.0` makes the next build compute `0.2.1`.

The manifests (`Cargo.toml`, `Cargo.lock`, both `package.json` and `package-lock.json`) all hold `0.0.0-dev`. The CI `build` job writes the base version into them in its working copy only (`node scripts/sync-version.mjs --set 0.2.0`) and passes the run number to Tauri as `bundle.macOS.bundleVersion`, so the app has `CFBundleShortVersionString` 0.2.0 and `CFBundleVersion` 412, and its About panel shows "Version 0.2.0 (412)". Apple defines `CFBundleVersion` as period-separated integers, so the candidate string does not go there; Yontrack keeps it as the build's `rc-version`. `tauri.conf.json` has no `version`, so Tauri uses the crate version.

## Continuous integration

Two workflows run on every push to `main`, on every pull request against `main`, and by hand with `workflow_dispatch`. A pull request run is plain validation: the same jobs, but no Yontrack build or stamp, no secret and no `app-adhoc` artefact, so a release can never pick it up. `security.yml` also runs every Monday at 05:23 UTC. Both start with `permissions: {}` and give each job only `contents: read` (CodeQL adds `security-events`; the release workflow adds `packages: write` to one job). Every third-party action is pinned to a commit SHA with its version in a comment. Dependabot (`.github/dependabot.yml`) opens weekly pull requests for cargo, npm (`/` and `/ui`) and GitHub Actions: the only pull requests this repository accepts.

A red `main` stops the line. Run the Checks above locally before every push.

### Yontrack

Every CI run is a build in Yontrack (project `switchyard`, the instance set by the organisation variable `YONTRACK_URL` and secret `YONTRACK_TOKEN`). `.yontrack/ci.yaml` declares its stamps and promotions:

| Promotion | Granted | When |
| --- | --- | --- |
| BRONZE | automatically | `FRONTEND`, `RUST`, `BUILD` and `E2E` passed (`ci.yml`) |
| SILVER | automatically | BRONZE, and `CARGO_DENY`, `NPM_AUDIT`, `NPM_LICENCES`, `GITLEAKS` and `CODEQL` passed (`security.yml`) |
| GOLD | by the owner, by hand, on a SILVER build | starts the release |
| RELEASE | automatically | GOLD, and `GHCR.BOTTLE`, `HOMEBREW.TAP`, `BREW.INSTALL` and `GITHUB.RELEASE` passed (`release.yml`) |

The `yontrack` job of `ci.yml` registers the build (`nemerosa/ontrack-github-actions-cli-config`), sets its `release` property, which is its display name, to the candidate version, and records the same value as the `rc-version` meta-info item. Every other job links to the build through `.github/actions/yontrack`, which installs the pinned Yontrack CLI with its checksum checked and finds the build by commit, and records one stamp, timed over the whole job, with a link back to the run. Tests are typed stamps (JUnit from vitest and nextest); the security scans send their findings in Yontrack's neutral format (`scripts/findings.mjs`) or, for npm audit, CHML counts. `security.yml` starts alongside `ci.yml`, so its last job waits up to 10 minutes for the build to exist.

Reporting never turns `main` red: the Yontrack steps continue on error and show as warnings. A release, on the other hand, fails if Yontrack cannot be reached.

### `ci.yml`

| Job | Runs | Duration |
| --- | --- | --- |
| `yontrack` | computes the version, registers the build in Yontrack | under 30 s, before the others |
| `frontend` | version check, script tests, lint, format check, type check, unit tests in `ui/` (stamp `FRONTEND`) | 1 to 2 min |
| `rust` | `cargo fmt --check`, `clippy -D warnings`, doctests, `cargo nextest run` on macOS 15, with `SWITCHYARD_GUI_TESTS=1` (stamp `RUST`) | about 6 min |
| `build` | the release build of the app with the computed version on macOS arm64, checks the bundle and its seal, and keeps the packed app 90 days for a release (stamp `BUILD`) | not yet measured: a release build is slower than the former debug build |
| `e2e` | the fake CLI suites (`scenarios`, `behaviour`) and the `switchyard-e2e` crate, which drives the core with the fake CLI and no webview, through nextest (stamp `E2E`) | about 2.5 min |

The jobs run in parallel, so the wall time is the slowest job, normally under 10 minutes. The CodeQL Rust analysis (see below) is the longest and is skipped when no Rust input changed. Caching: `Swatinem/rust-cache` keeps the cargo registry and `target/` (keyed per job and per platform, from `Cargo.lock` and the toolchain), and `actions/setup-node` caches the npm download cache from both lockfiles. A newer push to the same ref cancels a superseded run.

The `e2e` job is real: a failing end-to-end test fails the pipeline. It never uses the real `claude` binary.

The Rust toolchain comes from `rust-toolchain.toml` through `rustup toolchain install`.

### `security.yml`

| Job | Tool | Fails on |
| --- | --- | --- |
| `cargo-deny` | cargo-deny 0.22.2 with `deny.toml` | any RustSec vulnerability, yanked crate, licence outside the allowlist, non-crates.io source, wildcard version |
| `npm-audit` | `npm audit --audit-level=high` in `/` and `ui/` | high or critical advisory, dev dependencies included |
| `npm-licenses` | license-checker-rseidelsohn 5.0.1 | licence outside the allowlist (production dependencies are held to a stricter list than build tooling) |
| `gitleaks` | gitleaks 8.30.1, checksum pinned, full history | any secret |
| `codeql` and `codeql-gate` | CodeQL for `actions`, `javascript-typescript` and `rust` | any open high or critical alert on the ref |

CodeQL runs on every push, but the slow Rust analysis (about 9.5 minutes) only when something that it depends on changed. The `codeql-scope` job asks the code scanning API for the last commit with a completed Rust analysis (no error, `rules_count` above 0: a cancelled run leaves an entry with an error and no rules, which does not count) and diffs it against the pushed commit. If `core/`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.github/codeql/` or `security.yml` changed, or the answer is unclear, Rust is analysed; otherwise the earlier result stands and its alerts still count in the gate. Actions and JavaScript/TypeScript are analysed on every push (about 1 to 2 minutes). The weekly run and a manual run analyse everything. CodeQL's Rust extractor has options (`cargo_target_dir` on a persistent directory, `extract_dependencies_as_source`) that may cut the time further. They are not used because they could not be tried without a run.

CodeQL runs as an advanced setup from the workflow, so the repository's "default setup" must stay off. `spike/` and `fixtures/` are excluded in `.github/codeql/codeql-config.yml` (throwaway spike code and recorded test payloads).

Cargo-deny fails on a vulnerability of any severity, because RustSec advisories rarely carry a CVSS score.

Never silence a finding without a written reason. An ignore goes in the tool's config file with its reason in a comment, and in `docs/decisions.md`. Current ignores are in `deny.toml` and `.github/codeql/codeql-config.yml`.

Run the scans locally:

```sh
cargo install cargo-deny --locked   # once
cargo deny check
npm audit --audit-level=high && npm audit --audit-level=high --prefix ui
```

### Repository settings the owner enables

Not changeable from a workflow. In Settings, Advanced Security: enable secret scanning, Dependabot alerts and Dependabot security updates, and leave code scanning "default setup" off. Push protection is recommended but nothing here requires it: the `gitleaks` job scans the full history on every push.

## Releasing

A release is the owner's GOLD promotion of a SILVER build of `main`, in Yontrack. Granting GOLD dispatches `.github/workflows/release.yml`, which publishes that build with no further manual step. Nothing is committed to make a release, and nothing is rebuilt: the app released is the one CI built and tested for that commit. The model is yontrack/yontrack's own (its ADR 0006 and ADR 0020).

### Steps

1. Pick a build of `main` that is SILVER. Its display name is its candidate version, `0.2.0-rc.412`.
2. Optionally rehearse: Actions, release, Run workflow, on `main`, with `version` set to that candidate and `id` left at `manual`. That is a dry run (below).
3. Grant GOLD to the build in Yontrack.

The release ends with the build renamed `0.2.0` and promoted RELEASE, the tag `0.2.0` on its commit, a GitHub release with the change log, the bottle on GitHub Packages, and the formula in the tap.

### What the workflow does

| Job | Runs on | Permissions | Does |
| --- | --- | --- | --- |
| `resolve` | Linux | contents, actions (read) | Uploads the correlation artefact Yontrack waits for, then `scripts/release.mjs resolve`: finds the build by its display name on `main`, and refuses a build that is not SILVER, that records no commit or no CI run, whose app artefact has expired, whose base version is already tagged or already on GitHub Packages, or a version other than its base version. |
| `sign` | macOS 15 arm64 | contents, actions (read) | Downloads the app CI built from the build's CI run, checks its checksum and its two versions, then signs it: the only job that sees the signing secrets. Developer ID signing and notarization when the secrets exist, otherwise the ad hoc seal is kept. Packs `switchyard-X.Y.Z.tar.gz` (the app and the licence) and checks that it unpacks with the same CDHash. |
| `tag` | Linux | contents (write) | Creates the tag `X.Y.Z` on the build's commit: the published formula names the tag's source archive. Skipped in a dry run. |
| `bottle` | macOS 15 arm64 | contents (read) | Audits the published formula, installs a formula whose URL is the signed archive with `--build-bottle`, runs `brew test`, makes the bottle, installs the bottle from the local file, checks the seal and launches the app. |
| `upload` | macOS 15 arm64 | packages (write) | `brew pr-upload` merges the bottle block into the formula and uploads the bottle to `ghcr.io/yontrack/switchyard/switchyard`. Skipped in a dry run. |
| `tap` | Linux | contents (read) | The only job with `TAP_PUSH_TOKEN`. Commits the formula to `yontrack/homebrew-switchyard`. Skipped in a dry run. |
| `verify` | macOS 15 and 26 | contents (read) | On a clean runner: asserts nothing is installed or tapped, runs the README's command `brew install yontrack/switchyard/switchyard` (no prior tap, no `--force-bottle`), asserts from the install receipt that the bottle was poured and not built from source, the seal and CDHash equal the built app's, no quarantine attribute, then launches the app. Skipped in a dry run. |
| `finish` | Linux | contents (write) | Creates the GitHub release with the notes from `scripts/release.mjs notes` (Yontrack's change log since the last RELEASE build, or the git log since the previous tag), renames the build to `X.Y.Z` in Yontrack, then records `GHCR.BOTTLE`, `HOMEBREW.TAP`, `BREW.INSTALL` and, last, `GITHUB.RELEASE`, which grants RELEASE. Skipped in a dry run. |

The app CI keeps for a release expires after 90 days, GitHub's maximum: an older build cannot be released, re-run CI on its commit instead. The workflow artifacts that pass files between jobs expire after three days.

### Decisions behind it

- **Formula and bottle, not a cask.** Homebrew applies quarantine to cask downloads, and official casks must pass Gatekeeper ([Security and Supply Chain](https://docs.brew.sh/Homebrew-Security-and-Supply-Chain), [Cask Cookbook](https://docs.brew.sh/Cask-Cookbook)). An ad hoc signed app in a cask would hit Gatekeeper at the first launch. A bottle is a plain tarball poured by Homebrew, and the spike run showed no quarantine attribute on the result. Nothing read on 2026-11-29 changes that: tap trust (Homebrew 6.0.0) is the one new rule for third-party taps, and installing by the fully qualified name trusts that formula only ([Tap Trust](https://docs.brew.sh/Tap-Trust), [Taps](https://docs.brew.sh/Taps)). The cask on GitHub Pages stays the fallback if bottles stop working; it needs notarization to be usable.
- **The formula installs a prebuilt app.** It never compiles. The bottle is built from `switchyard-X.Y.Z.tar.gz`, which the workflow signed, using a formula with a `file://` URL in a local tap. The published formula has the same body, but its URL is the tag's source archive on github.com and its checksum is that archive's. Homebrew reads that URL only for a source build, and the formula's `install` stops with a clear message if the app is missing, so a brew install never yields a `0.0.0-dev` app. Casks cannot be bottled; formulae cannot install into `/Applications`, so the caveats tell the user to link the app.
- **`switchyard` launcher.** `switchyard` opens the app with `open`. `switchyard --version` prints `switchyard X.Y.Z`, the formula's version. `switchyard --foreground` runs the app in the terminal, with its environment, which is how CI launches it with `SWITCHYARD_DATA_DIR` on a temporary directory and waits for the log line "switchyard started" and the database file.
- **Bottle tag.** One bottle, `arm64_sequoia`, built on `macos-15`. The spike showed it pours on `macos-26`, and the `verify` job checks that each time. The formula needs macOS 15 or later and Apple silicon, so older systems get a clear refusal, not a source build.
- **Upload.** `brew pr-upload` is a developer command of Homebrew, and it needs `skopeo`. Instead of pinning skopeo (homebrew-core serves one current version, and the Homebrew install checks the bottle checksum from its own metadata), the job is isolated: it has `packages: write` and no other secret, the install step has no token in its environment, and the tap token is in a different job that runs no brew. The skopeo version is printed in the log.
- **Signing.** Developer ID signing is inside out (`packaging/macos/sign-app.sh`: nested Mach-O files first, then the bundle, hardened runtime, timestamp), not `--deep`. Secrets: `MACOS_CERTIFICATE_P12_BASE64`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY` (all three switch on signing), and `NOTARY_APPLE_ID`, `NOTARY_TEAM_ID`, `NOTARY_PASSWORD` (all three switch on notarization). With the hardened runtime on, the first Developer ID build must be launched once by hand to confirm it starts; no entitlements are configured.

### If a release run fails

- Before `upload`: nothing was published. Fix the cause, then grant GOLD again or re-run the failed jobs. If the tag was already created, `resolve` sees it on the build's commit with no bottle published, and resumes: the tag is kept as it is.
- After `upload`, before `tap`: the bottle exists on GitHub Packages. `brew pr-upload` refuses a bottle that already exists, so re-run only the jobs after `upload`, or delete that package version in the organisation's package settings first.
- Never move or delete a published tag.

### Dry run

Actions, release, Run workflow, choose `main`, set `version` to the candidate (for example `0.2.0-rc.412`) and leave `id` at `manual`. The run resolves the build (all the refusals apply), downloads and signs its app, bottles it, installs the bottle on the runner and launches it. It creates no tag, publishes nothing and reports nothing to Yontrack. Look at the `bottle` job: its last steps are the proof that the bottle pours and the app starts.

## Rust on the PATH

rustup installed through Homebrew is keg-only, so a plain shell has no `cargo`. The npm scripts that need Rust (`npm run tauri`, `npm run relay`) look in `~/.cargo/bin` and the Homebrew rustup folder and add the first one that has `cargo`. For direct `cargo` commands, add it yourself: `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
