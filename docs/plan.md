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
2. Prove the delivery path with a placeholder app: published by CI, installed with brew on a clean macOS runner, launched. This needs a tap repository, which needs the owner's approval.
3. Write `docs/spike-report.md`.
4. Gate 0: the owner reviews the spike report.

## Open questions

- The Phase 0 setup was committed on the branch `claude/phase-0-setup-f55a31`, in a worktree, not on `main`. The build prompt asks for trunk-based commits on `main`. The owner decides how it lands, and where later sessions run.
- The delivery spike needs a tap repository, for example `yontrack/homebrew-switchyard`. Approval pending.
- Is the `yontrack/switchyard` repository public? Bottles on GitHub Packages need a token when it is private.

## Environment recorded

- Claude Code CLI: 2.1.273, on macOS (Darwin 25.6.0).
