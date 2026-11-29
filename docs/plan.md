# Plan

A fresh session resumes from this file. Specification: `BUILD_PROMPT.md`. Rules: `CLAUDE.md`.

## Current phase

**Phase 0: setup and spike.** Step 1 of 4 is done. Waiting for the owner to restart the session so the agents load.

## Done

- `CLAUDE.md` with the shared rules from sections 6 and 7 of the build prompt.
- Seven agent files in `.claude/agents/`.
- `docs/plan.md` and `docs/decisions.md`.

## In progress

Nothing. Blocked on the session restart.

## Next

1. Brief the architect for the spike, in throwaway code under `spike/`: pseudo-terminal launch, per-session hook injection, every state signal, model and cost extraction, additional directories, resume by ID.
2. Prove the delivery path with a placeholder app: published by CI, installed with brew on a clean macOS runner, launched. The tap is `yontrack/homebrew-switchyard`.
3. Write `docs/spike-report.md`.
4. Gate 0: the owner reviews the spike report.

## Open questions

- Resolved 2026-11-29: the owner wants every phase pushed to `main` without asking. Sessions may run in a worktree branch and push with `git push origin HEAD:main`.
- Resolved 2026-11-29: the owner approved the tap. `yontrack/homebrew-switchyard` exists, public, with a README only.
- Resolved 2026-11-29: `yontrack/switchyard` is public, so brew needs no token for GitHub Packages.

## Environment recorded

- Claude Code CLI: 2.1.273, on macOS (Darwin 25.6.0).
