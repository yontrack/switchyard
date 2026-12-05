# Contract fixtures

Literal wire JSON for every type of `docs/contracts/commands.md` (sections 2 to 4) and `docs/contracts/events.md` (sections 3, 4). Both halves of the product are checked against these same bytes, so they cannot drift apart:

- Rust: `core/crates/e2e/tests/contract_fixtures.rs` deserialises each case into its `switchyard-model` type, re-serialises it and compares the JSON values.
- UI: `ui/src/core/contract.test.ts` checks each case against `ui/src/core/types.ts`, exactly (no missing, unknown or mistyped field), and fails when a union member or enum value has no fixture.

## The rule

The files are written from the contract text, never from code output. They change only when the contract changes. When a test fails, the code or the contract reading is wrong: report it, do not edit the fixture to match the code.

## Layout

- One file per wire type: `<TypeName>.json`. The type name is the Rust and TypeScript name (`CardSummary`, `CardCreateRequest`, `SessionStatus`). Requests use the derived name of `commands.md` section 1 (`board_get` is `BoardGetRequest`).
- A tagged union has one file per variant: `<TypeName>.<kind>.json` (`TerminalFrame.snapshot.json`, `StuckReason.silence.json`). There is no `<TypeName>.json` for a union.
- A plain-value enum (`SessionState`, `ErrorCode`, ...) has one file with one case per value.
- Each file is an array of cases: `{ "name": "<what the case shows>", "value": <the wire JSON> }`. Names are unique within a file.
- To read a file: the type is the part of the file name before the first `.`. A runner that maps type names to Rust types loads `<Type>.json` and `<Type>.*.json`.
- `invalid/<TypeName>.json`: cases of `{ "name", "value", "reason" }` that must be **rejected** (unknown field in a request, a required nullable field left out, an unknown enum value, a snake_case name).

## Conventions the cases rely on

- Field names are camelCase, tags are `kind`, times are integer epoch milliseconds, bytes are padded base64.
- An optional field is shown absent in one case and present in another. A required nullable field is always present, as `null`. Tri-state patches (`CardPatch`, `SettingsPatch`) show absent, `null` and a value.
- Every `f64` field (`costUsd`, `usd`, percentages) holds a non-integer, so that `serde_json` compares `1.25` with `1.25`, not `1` with `1.0`. Do not add `0`, `1` or `100` for those fields.
- `null` is not used for a switch of `NotificationSwitchesPatch`: the contract says it is treated as absent, which does not round-trip.
- `null` is not used for `CardSetFlagRequest.message` either: the contract says absent and `null` mean the same (no message), so `null` does not round-trip.
- IDs are lowercase UUIDs, colours `#rrggbb` lowercase, worktree tokens 32 lowercase hex digits.
