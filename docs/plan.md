# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 1: foundations.** Gate 0 was approved on 2026-11-29 with all seven recommendations of `docs/spike-report.md`.

## Done

- Phase 0: CLI spike, delivery spike, independent review. See `docs/spike-report.md` and `docs/spike/delivery.md`.
- Gate 0 decisions recorded in `docs/decisions.md` and applied to `BUILD_PROMPT.md` and `CLAUDE.md`.
- Rust 1.100.1 installed with rustup. CLI upgraded to 2.1.326.

## In progress

- Done in Phase 1: scaffold, CI and security workflows (green on `main`), spike recheck on CLI 2.1.326, `portable-pty` smoke test, first draft of the contracts in `docs/contracts/`.
- architect: fixing the contracts after the independent review (4 blockers, see `docs/decisions.md`).
- test-engineer: fake CLI in `core/crates/fake-cli/` and scenarios.
- Owner action pending: enable secret scanning, push protection and Dependabot alerts in the repository settings.

## Next

1. Second review of the fixed contracts, then Gate 1: the owner reviews `docs/contracts/`, starting with README section 9.
2. Phase 2: core-engineer, adapter-engineer and ui-engineer build in parallel against the contracts. The core-engineer's first commit creates every crate skeleton.

## Open questions

None open.

Resolved:

- 2026-11-29: every phase is pushed to `main` without asking, with `git push origin HEAD:main` from a worktree branch.
- 2026-11-29: tap `yontrack/homebrew-switchyard` approved and created. `yontrack/switchyard` is public.
- 2026-11-29: delivery workflow approved and run. Package `ghcr.io/yontrack/switchyard/switchyard` is public.
- 2026-11-29: macOS on Intel dropped.
- 2026-11-29: Gate 0 approved, seven decisions, see `docs/decisions.md`.

## Environment recorded

- Claude Code CLI: 2.1.326 (2.1.273 for the first spike), on macOS 26.7.3 (Darwin 25.6.0), arm64.
- Rust 1.100.1 from rustup (Homebrew, keg-only): add `/opt/homebrew/opt/rustup/bin` to `PATH`. Node 23.7.0, npm 10.9.2.
- Organization setting changed by the owner: public packages are allowed in `yontrack`.
- Repository secret: `TAP_PUSH_TOKEN`, a fine-grained token with Contents write on the tap only.
