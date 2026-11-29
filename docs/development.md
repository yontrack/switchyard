# Development

## Prerequisites

- Rust from rustup. The pinned toolchain (1.100.1, with rustfmt and clippy) is in `rust-toolchain.toml` and installs itself on first use. On this Mac rustup is keg-only: prefix cargo commands with `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
- Node 22.12 or newer (Node 24 LTS recommended) and npm. Use npm, not pnpm or yarn.
- Platform libraries for Tauri 2: Xcode command line tools on macOS. See https://v2.tauri.app/start/prerequisites/ for Linux and Windows.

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
- `bundle.macOS.signingIdentity` is `-` (ad hoc), so Tauri signs the relay and then the whole bundle. `codesign --verify --deep --strict` on the `.app` passes, and CI checks it. Developer ID signing and notarization are Phase 4: they take the identity from the `APPLE_*` environment variables.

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

Two workflows run on every push to `main` (and by hand with `workflow_dispatch`). `security.yml` also runs every Monday at 05:23 UTC. Both start with `permissions: {}` and give each job only `contents: read` (CodeQL adds `security-events`). Every third-party action is pinned to a commit SHA with its version in a comment. Dependabot (`.github/dependabot.yml`) opens weekly pull requests for cargo, npm (`/` and `/ui`) and GitHub Actions: the only pull requests this repository accepts.

A red `main` stops the line. Run the Checks above locally before every push.

### `ci.yml`

| Job | Runs | Warm / cold |
| --- | --- | --- |
| `frontend` | version check, lint, format check, type check, unit tests in `ui/` | 1 to 2 min |
| `rust` | `cargo fmt --check`, `clippy -D warnings`, `cargo test` on Linux | 3 / 7 min |
| `build` | `tauri build --debug` on macOS arm64 (also bundles `Switchyard.app`), Linux and Windows | 2 to 4 / 6 to 9 min |
| `e2e` | runs `npm run e2e` when the root `package.json` has that script | under 1 min while a placeholder |

The jobs run in parallel, so the wall time is the slowest job: about 4 minutes warm and under 10 minutes cold. Caching: `Swatinem/rust-cache` keeps the cargo registry and `target/` (keyed per job and per platform, from `Cargo.lock` and the toolchain), and `actions/setup-node` caches the npm download cache from both lockfiles. A newer push to the same ref cancels a superseded run.

The `e2e` job is a placeholder. Until the test engineer adds an `e2e` script it prints a notice and a job summary saying that no end-to-end test ran. It does not count as a passing suite.

The Rust toolchain comes from `rust-toolchain.toml` through `rustup toolchain install`. Linux jobs install the webkit2gtk packages listed in the Tauri 2 prerequisites.

### `security.yml`

| Job | Tool | Fails on |
| --- | --- | --- |
| `cargo-deny` | cargo-deny 0.22.2 with `deny.toml` | any RustSec vulnerability, yanked crate, licence outside the allowlist, non-crates.io source, wildcard version |
| `npm-audit` | `npm audit --audit-level=high` in `/` and `ui/` | high or critical advisory, dev dependencies included |
| `npm-licenses` | license-checker-rseidelsohn 5.0.1 | licence outside the allowlist (production dependencies are held to a stricter list than build tooling) |
| `gitleaks` | gitleaks 8.30.1, checksum pinned, full history | any secret |
| `codeql` and `codeql-gate` | CodeQL for `actions`, `javascript-typescript` and `rust` | any open high or critical alert on the ref |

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

Not changeable from a workflow. In Settings, Advanced Security: enable secret scanning and push protection, Dependabot alerts and Dependabot security updates, and leave code scanning "default setup" off.

## Rust on the PATH

rustup installed through Homebrew is keg-only, so a plain shell has no `cargo`. The npm scripts that need Rust (`npm run tauri`, `npm run relay`) look in `~/.cargo/bin` and the Homebrew rustup folder and add the first one that has `cargo`. For direct `cargo` commands, add it yourself: `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.
