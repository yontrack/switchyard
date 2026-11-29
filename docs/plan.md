# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 0: setup and spike. Waiting at Gate 0** for the owner to review `docs/spike-report.md` and answer its open questions.

## Done

- `CLAUDE.md`, seven agent files in `.claude/agents/`, `docs/plan.md`, `docs/decisions.md`.
- CLI spike against the real CLI 2.1.273: `spike/`, `fixtures/spike/`, `docs/spike-report.md`. All seven points proven, three with caveats.
- Delivery spike: `packaging/placeholder/`, `.github/workflows/spike-delivery.yml`, `docs/spike/delivery.md`. Run 46243392921 was green: bottle on GitHub Packages, formula in `yontrack/homebrew-switchyard`, install and launch on clean macOS runners.
- Independent review of both spikes. No blocker. Its findings are folded into the two documents.
- Intel support dropped on the owner's decision.

## In progress

Nothing. Stopped at Gate 0.

## Next (Phase 1, after Gate 0 approval)

1. architect: project scaffold that builds and opens an empty window, then the contracts in `docs/contracts/`: UI-to-core command API, event protocol, database schema, adapter interface, state transition table.
2. test-engineer: fake CLI driven by a scenario file. The scenario format must carry hooks, transcript records, status line payloads, spawn and exit with timestamps, and app-initiated stops.
3. release-engineer: CI pipeline from section 7 with the security scans, green on `main`. Includes a real Tauri bundle through the brew path.
4. First task of Phase 1: prove `portable-pty` with the real CLI. It was not exercised in Phase 0.
5. Gate 1: the owner reviews the contracts.

## Open questions

For the owner, at Gate 0. Details and recommendations are in `docs/spike-report.md`.

- Install a Rust toolchain on this machine? Phase 1 cannot start without one. The agents did not install it because it writes outside the repository.
- May Switchyard pass `"disableAllHooks": false` in its per-session settings?
- Hook transport: HTTP hooks plus a relay for `SessionStart`, or the relay for every event.
- Accept the session transcript as an official state signal source, although its record types are undocumented?
- Which signal ends Needs permission after an approval, and what Stuck means while a tool is in flight.
- Upgrade the CLI before Phase 1? The documentation is ahead of 2.1.273.
- Reword "never touch `~/.claude`": the CLI itself writes there. Proposed: Switchyard never writes there, and all `settings*.json` stay byte-identical.

Resolved:

- 2026-11-29: every phase is pushed to `main` without asking, with `git push origin HEAD:main` from a worktree branch.
- 2026-11-29: tap `yontrack/homebrew-switchyard` approved and created. `yontrack/switchyard` is public.
- 2026-11-29: delivery workflow approved and run. Package `ghcr.io/yontrack/switchyard/switchyard` is public.
- 2026-11-29: macOS on Intel dropped.

## Environment recorded

- Claude Code CLI: 2.1.273, on macOS 26.7.3 (Darwin 25.6.0), arm64.
- No Rust toolchain installed.
- Organization setting changed by the owner: public packages are allowed in `yontrack`.
- Repository secret: `TAP_PUSH_TOKEN`, a fine-grained token with Contents write on the tap only.
