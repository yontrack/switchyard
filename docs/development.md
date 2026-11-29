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
