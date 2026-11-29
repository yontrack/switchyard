# Crates

One line per crate: package, owner, contract. Dependency edges and type ownership: `docs/contracts/README.md` section 2.

- `core/` (`switchyard`): Tauri shell over `AppCore`. core-engineer. `commands.md`, `events.md`.
- `crates/app` (`switchyard-app`): `AppCore`, session manager, timers, `TestClock` (feature `test-clock`). core-engineer. `commands.md` 5.
- `crates/platform` (`switchyard-platform`): paths, env, PTY, processes, shell. core-engineer. `adapter.md` 9.
- `crates/model` (`switchyard-model`): wire DTOs, `CoreError`. core-engineer. `commands.md`, `events.md`.
- `crates/store` (`switchyard-store`): SQLite, migrations. core-engineer. `schema.md`.
- `crates/state` (`switchyard-state`): pure state machine, state wire types. adapter-engineer. `state-machine.md`.
- `crates/agent` (`switchyard-agent`): adapters, relay server, transcript tailer, activity detector. adapter-engineer. `adapter.md`.
- `crates/relay` (`switchyard-relay`): hook relay binary. adapter-engineer. `adapter.md` 4.
- `crates/worktree` (`switchyard-worktree`): `WorktreeOps` over git. adapter-engineer. `adapter.md` 8.
- `crates/fake-cli` (`switchyard-fake-cli`): fake Claude Code CLI. test-engineer. `fake-cli.md`.
- `crates/e2e` (`switchyard-e2e`): end-to-end harness and tests. test-engineer. `fake-cli.md` 7.

Items marked STUB in a crate's source return a "not implemented" error and are not finished.
