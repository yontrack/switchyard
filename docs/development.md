# Development

## Prerequisites

- Rust from rustup. The pinned toolchain (1.100.1, with rustfmt and clippy) is in `rust-toolchain.toml` and installs itself on first use. On this Mac rustup is keg-only: prefix cargo commands with `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
- Node 22.12 or newer (Node 24 LTS recommended) and npm. Use npm, not pnpm or yarn.
- macOS on Apple silicon, with the Xcode command line tools. This is the only supported development and build platform: there are no Linux or Windows builds and no prerequisites for them.
- Tests that launch the real app (`core/tests/binary_startup.rs`) run only with `SWITCHYARD_GUI_TESTS=1`. CI sets it. Nobody launches the app on a developer desktop from tests: killing it makes macOS offer to reopen its windows. Without the variable those tests print `SKIPPED` and pass.

## Layout

- `Cargo.toml` is the workspace root. `[workspace.package] version` is the single source of truth for the version.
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

Version consistency (from the repository root):

```sh
node scripts/sync-version.mjs          # copy the Cargo version into package.json files
node scripts/sync-version.mjs --check  # exit 1 if a copy differs (CI)
```

`tauri.conf.json` has no `version`, so Tauri uses the crate version.

## Continuous integration

Two workflows run on every push to `main` (and by hand with `workflow_dispatch`). `security.yml` also runs every Monday at 05:23 UTC. Both start with `permissions: {}` and give each job only `contents: read` (CodeQL adds `security-events`; the release workflow adds `packages: write` to one job). Every third-party action is pinned to a commit SHA with its version in a comment. Dependabot (`.github/dependabot.yml`) opens weekly pull requests for cargo, npm (`/` and `/ui`) and GitHub Actions: the only pull requests this repository accepts.

A red `main` stops the line. Run the Checks above locally before every push.

### `ci.yml`

| Job | Runs | Duration |
| --- | --- | --- |
| `frontend` | version check, lint, format check, type check, unit tests in `ui/` | 1 to 2 min |
| `rust` | `cargo fmt --check`, `clippy -D warnings`, `cargo test` on macOS 15, with `SWITCHYARD_GUI_TESTS=1` | about 6 min (one recent run: 352 s) |
| `build` | `tauri build --debug --bundles app` on macOS arm64, then checks the bundle and its signature seal | about 1.5 min (one recent run: 79 s) |
| `e2e` | `npm run e2e`: the fake CLI suites (`scenarios`, `behaviour`) and the `switchyard-e2e` crate, which drives the core with the fake CLI and no webview | about 2.5 min (one recent run: 143 s) |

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

A release is a tag `vX.Y.Z` on a green commit of `main`. Only the owner creates the tag. Everything after it is automatic (`.github/workflows/release.yml`).

### Steps

1. In one commit on `main`: set the version in the root `Cargo.toml`, run `node scripts/sync-version.mjs`, and turn the `[Unreleased]` part of `CHANGELOG.md` into a `## [X.Y.Z] - date` section.
2. Wait until `ci.yml` and `security.yml` are green for that commit. If Rust changed since the last completed CodeQL Rust analysis, the push run of `security.yml` analyses it. If the `check` job still reports that Rust is not covered, run `security.yml` by hand (Actions, security, Run workflow): a manual run analyses every language.
3. Optionally rehearse: Actions, release, Run workflow, on `main`, with `dry_run` left on. It builds, signs, bottles, installs the bottle on the runner and launches it. It publishes nothing.
4. The owner pushes the tag: `git tag vX.Y.Z <commit> && git push origin vX.Y.Z`.

Nothing else is done by hand. The workflow ends with the `verify` jobs, which are the proof that `brew install` works.

### What the workflow does

| Job | Runs on | Permissions | Does |
| --- | --- | --- | --- |
| `check` | Linux | contents, actions (read) | The tag equals `v` plus the Cargo version, all copies of the version agree, `CHANGELOG.md` has the section, the commit is in the history of `main`, `ci.yml` and `security.yml` each have a successful push run for the commit, and the newest completed CodeQL Rust analysis covers the commit's Rust tree (`scripts/release-check.mjs`). |
| `build` | macOS 15 arm64 | contents (read) | `npm run tauri -- build --bundles app` (release relay and front end first), then `packaging/macos/verify-app.sh`: both executables present, arm64 only, version, seal. |
| `sign` | macOS 15 arm64 | contents (read) | The only job that sees the signing secrets. Developer ID signing and notarization when the secrets exist, otherwise the ad hoc seal is kept. Packs `switchyard-X.Y.Z.tar.gz` (the app and the licence) and checks that it unpacks with the same CDHash. |
| `bottle` | macOS 15 arm64 | contents (read) | Audits the published formula, installs a formula whose URL is the signed archive with `--build-bottle`, runs `brew test`, makes the bottle, installs the bottle from the local file, checks the seal and launches the app. |
| `upload` | macOS 15 arm64 | packages (write) | `brew pr-upload` merges the bottle block into the formula and uploads the bottle to `ghcr.io/yontrack/switchyard/switchyard`. Skipped in a dry run. |
| `tap` | Linux | contents (read) | The only job with `TAP_PUSH_TOKEN`. Commits the formula to `yontrack/homebrew-switchyard`. Skipped in a dry run. |
| `verify` | macOS 15 and 26 | contents (read) | On a clean runner: asserts nothing is installed or tapped, runs the README's command `brew install yontrack/switchyard/switchyard` (no prior tap, no `--force-bottle`), asserts from the install receipt that the bottle was poured and not built from source, the seal and CDHash equal the built app's, no quarantine attribute, then launches the app. Skipped in a dry run. |

The artifact is the bottle on GitHub Packages. No GitHub Release is created and nothing is attached to one. The workflow artifacts that pass files between jobs expire after three days.

### Decisions behind it

- **Formula and bottle, not a cask.** Homebrew applies quarantine to cask downloads, and official casks must pass Gatekeeper ([Security and Supply Chain](https://docs.brew.sh/Homebrew-Security-and-Supply-Chain), [Cask Cookbook](https://docs.brew.sh/Cask-Cookbook)). An ad hoc signed app in a cask would hit Gatekeeper at the first launch. A bottle is a plain tarball poured by Homebrew, and the spike run showed no quarantine attribute on the result. Nothing read on 2026-11-29 changes that: tap trust (Homebrew 6.0.0) is the one new rule for third-party taps, and installing by the fully qualified name trusts that formula only ([Tap Trust](https://docs.brew.sh/Tap-Trust), [Taps](https://docs.brew.sh/Taps)). The cask on GitHub Pages stays the fallback if bottles stop working; it needs notarization to be usable.
- **The formula installs a prebuilt app.** It never compiles. The bottle is built from `switchyard-X.Y.Z.tar.gz`, which the workflow made and signed, using a formula with a `file://` URL in a local tap. The published formula has the same body, but its URL is the tag's source archive on github.com and its checksum is that archive's. Homebrew reads that URL only for a source build, and the formula's `install` stops with a clear message if the app is missing. Casks cannot be bottled; formulae cannot install into `/Applications`, so the caveats tell the user to link the app.
- **`switchyard` launcher.** `switchyard` opens the app with `open`. `switchyard --version` prints `switchyard X.Y.Z`. `switchyard --foreground` runs the app in the terminal, with its environment, which is how CI launches it with `SWITCHYARD_DATA_DIR` on a temporary directory and waits for the log line "switchyard started" and the database file.
- **Bottle tag.** One bottle, `arm64_sequoia`, built on `macos-15`. The spike showed it pours on `macos-26`, and the `verify` job checks that each time. The formula needs macOS 15 or later and Apple silicon, so older systems get a clear refusal, not a source build.
- **Upload.** `brew pr-upload` is a developer command of Homebrew, and it needs `skopeo`. Instead of pinning skopeo (homebrew-core serves one current version, and the Homebrew install checks the bottle checksum from its own metadata), the job is isolated: it has `packages: write` and no other secret, the install step has no token in its environment, and the tap token is in a different job that runs no brew. The skopeo version is printed in the log. Unproven: this job has not run yet.
- **Signing.** Developer ID signing is inside out (`packaging/macos/sign-app.sh`: nested Mach-O files first, then the bundle, hardened runtime, timestamp), not `--deep`. Secrets: `MACOS_CERTIFICATE_P12_BASE64`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY` (all three switch on signing), and `NOTARY_APPLE_ID`, `NOTARY_TEAM_ID`, `NOTARY_PASSWORD` (all three switch on notarization). With the hardened runtime on, the first Developer ID build must be launched once by hand to confirm it starts; no entitlements are configured.

### If a release run fails

- Before `upload`: fix, then push a new commit and a new tag, or re-run the workflow. Nothing was published.
- After `upload`, before `tap`: the bottle exists on GitHub Packages. Re-run the failed jobs. `brew pr-upload` refuses a bottle that already exists, so delete that package version in the organisation's package settings first, or release the next patch version.
- Never move or delete a published tag. Release the next version.

### Dry run

Actions, release, Run workflow, choose `main`, keep `dry_run` on. The `check` job reports a missing tag, a missing changelog section or an uncovered Rust analysis as a warning. Look at the `bottle` job: its last steps are the proof that the bottle pours and the app starts.

## Rust on the PATH

rustup installed through Homebrew is keg-only, so a plain shell has no `cargo`. The npm scripts that need Rust (`npm run tauri`, `npm run relay`) look in `~/.cargo/bin` and the Homebrew rustup folder and add the first one that has `cargo`. For direct `cargo` commands, add it yourself: `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
