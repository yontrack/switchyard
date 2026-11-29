# Phase 3: the one manual check with the real CLI

CLI: `claude` **2.1.326** (Claude Code), macOS arm64, 2026-11-29. Model `haiku`, which the CLI resolved to `claude-haiku-5-5` ("Haiku 5.5").
Harness: `core/crates/e2e/examples/real_cli_check.rs` (needs `SWITCHYARD_REAL_CLI_CHECK=1`; never runs in `cargo test` or CI). It drives a real `AppCore` with `AgentPolicy::Production`, the Claude Code adapter, the relay server, the **release** `switchyard-relay` binary and the state machine. The data directory and every working directory were under a throwaway folder. `parent_env` was an explicit set (`HOME USER PATH TERM LANG TMPDIR SHELL`), asserted free of `CLAUDE*`, `ANTHROPIC*` and `SWITCHYARD*`. No terminal content was captured: the harness reads only state names, event types and the numbers below. Evidence rows are `session_events` rows (`row_id` = state-machine row).

## Sessions and spend

| Run | Model call? | Purpose |
| --- | --- | --- |
| relay bench | no | `switchyard-relay` against a local listener |
| s0 (6 runs) | no | no-prompt launches: trust dialogs, argv, environment, chaining, `/exit` |
| s1, first attempt | no (stuck at a trust dialog, stopped) | harness answered one dialog where two were needed |
| s1 | yes (1) | happy path, `-` prompt, two extra directories |
| s2, first run | yes (2) | wrong test commands (`echo`, `sleep`) raised no dialog |
| s2 | yes (3) | permission dialogs, Esc |
| s3 | yes (4) | resume of the s1 session |
| s4 | yes (5) | worktree, trust, remove, recreate, resume (the resume had no prompt: no call) |

Five sessions made model calls (limit 6). **No run was interrupted by the owner's side**; no stray `claude` or harness process remained (`orphanClaudeProcesses: []`, `ps` empty). API-equivalent estimate from the CLI's own `cost-state` / status line: s1+s3 one session 0.0131 USD, s2 first run about 0.0069, s2 0.0045, s4 under 0.005 (its final figure was not captured: the metadata call preceded `/exit`; the status line showed 0.0). **About 0.03 USD API-equivalent estimate in total**, not a bill. The status line reported the account's five-hour usage at 83 to 85 % during the run (the owner's own load, not ours).

## Verdicts

| # | Item | Verdict |
| --- | --- | --- |
| 1 | Happy path, metadata, badge latency | **Works** |
| 2 | Relay timing | **Works with caveat** (server and relay measured; the CLI's own wait only for `Stop`, n=3) |
| 3 | Permission flow: dialog, approve, deny, auto mode | **Works with caveat** (one approve keystroke lost; see below) |
| 4 | Esc interrupt of a running tool | **Works** |
| 5 | Resume | **Works with caveat** (trust dialogs per added directory again) |
| 6 | Worktrees: trust, notice, remove, recreate, resume | **Works with caveat** (trust dialog confirmed; the recreated path resumes) |
| 7 | `--` prompt, two `--add-dir` | **Works with caveat** (dialog per added directory) |
| 8 | Status line chaining, "don't ask again" | **Works** for chaining (project lookup); "don't ask again": **not tested** |

### 1. Happy path (s1)

Draft prompt through `session_start`; second prompt typed through `session_write`; `/exit`.
Sequence (ms from launch; the first 16 s are the trust dialogs, see 6/7): `sessionStarted` T02 starting to running (hook), `promptSubmitted` +250 ms later, `turnStopped` T17 running to waiting for me (hook), second prompt: `promptSubmitted` T45 waiting to running, `toolStarted`/`toolSucceeded` for two `Read` and one `Bash` (T11/T12/T14), `turnStopped` T17, `sessionEnded` `prompt_input_exit` T26, `processExited` code 0 T28b, Ended. After exit the card was `ended`, `resumable: true`.
Metadata versus the CLI's own figures (transcript `cost-state`, last record, two written per exit as the contract says):

| | Card | CLI |
| --- | --- | --- |
| model | `claude-haiku-5-5` / "Haiku 5.5" | same (status line `model`) |
| final cost | 0.01233794 (`costState`, final) | `totalCostUSD` 0.01233794 |
| live cost at the last turn | 0.01186531 (`statusLine`) | lower than final by the background call, as spike §4 says |
| tokens | in 8, out 426, cache read 118374, cache creation 54702, thinking 34 (`costState`) | `modelUsage` identical; also equal to the sum over distinct assistant `message.id` |
| mid-session tokens | `transcript` source, in 6 / out 423 | consistent, before the last background call |
| permission mode | observed `auto` | no dialog for `Bash echo` and `Read` in the added directories |

Badge latency. Time from the machine input to the emission of `sy:card-status` (sink wall clock minus the event's `at`): **0 to 3 ms** over about 50 events (hook median 0 to 1 ms, status line 1 to 2, transcript 1). Typed Enter to `Running` (the `UserPromptSubmit` hook): about 30 ms. Esc to Waiting for me: 201 to 226 ms (the 200 ms transcript poll). Approve key to leaving Needs permission: 27 ms (status line). All far inside one second. What is *not* measured: hook fire time inside the CLI to receipt at the server (the server logs no timestamps and the adapter passes no `--debug`); the relay's own cost is item 2.

### 2. Relay timing

- Bundled-style (release) relay against a local listener, spawn to receipt at the endpoint / spawn to exit: `hook` small payload n=40: median **2.2 / 2.5 ms**, p95 3.3 / 3.8 ms, max 280 ms (the very first spawn after the build, a cold start; every other run was under 4 ms). `hook` 200 KB payload n=10: median 2.0 / 2.3 ms. `statusline` without chain n=20: median 1.8 / 2.1 ms; with a chain command (`true` through `/bin/sh -c`) n=20: receipt 2.0 ms, exit 7.5 ms. Budget (median 30 ms, p95 100 ms): **met by a factor of 10 or more**, except the single cold first run.
- As the CLI experiences it: the transcript's `stop_hook_summary` records the `Stop` hook duration, **8, 16 and 17 ms** (n=3, our relay through a real CLI). No other event's duration is persisted, and `--debug hooks` is not supported by the adapter, so the other eleven events were not measured inside the CLI. Exec-form hooks for events other than `SessionStart` **are verified working**: `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolBatch`, `PermissionRequest`, `Stop`, `SessionEnd` and `Notification` (`idle_prompt`) were all delivered through the exec-form relay. `PermissionDenied`, `PostToolUseFailure` and `StopFailure` did not fire in this run.

### 3. Permission flow

`default` permission mode set on the card (`--permission-mode default` appears in the argv).
- Dialog: `touch` and `ping` raise `PermissionRequest` (T15, Needs permission); a notification was emitted. Note `echo` and `sleep` raised none: `echo` is allowed without a dialog in default mode, and a standalone `sleep 25` was refused by the CLI as a rejected call (`PostToolBatch` `rejectedCalls: 1`, no dialog).
- A status line payload arrives 20 to 40 ms *after* `PermissionRequest` while the dialog is up (T35b, no state change: handled).
- Approve (key `1`): in the resume run (key sent 1.5 s after the dialog) the state left Needs permission **27 ms later, on the status line** (T35), then `Running`. In the s2 `touch` run it left through `PostToolUse` 248 ms after the key (the tool is instant, so the status line cannot be separated). **One approve keystroke, sent about 3 ms after the `PermissionRequest` hook, was not honoured** (the dialog stayed up for 24 s): the dialog is probably not yet reading input at that instant. Humans are slower; the card stayed Needs permission correctly. No product defect.
- Deny with Esc on the dialog: two observations. (a) Esc 24 s after the dialog: `transcriptRejected` T36 (needs permission to waiting for me) **226 ms** after the key, with a `transcriptInterrupted` marker `hasInterruptedMessageId: true`. (b) Esc on a fresh dialog: status line T35 after 78 ms (to Running), then `transcriptRejected` `beforeRun: true` T21 (to Waiting for me) about 40 ms later; marker `hasInterruptedMessageId: false`. This matches the contract's "denial versus interrupt" description for 2.1.326.
- Auto mode (the default, s1): no dialog for `Read` in added directories nor `Bash echo`.

### 4. Esc during a running tool (resume run, `ping -c 40` approved, Esc 4 s later)

State before Esc: Running with the tool in flight. Esc: `transcriptRejected` T21 running to waiting for me **201 ms** after the key; `transcriptInterrupted` `hasInterruptedMessageId: true`. No `Stop` hook. Works. (Esc while text streams: not tested.)

### 5. Resume (s3)

The harness dropped the `AppCore` after s1 and reopened the same data directory in a new process: the card was `ended`, `resumable: true`, model `haiku`. The card model was then cleared and the permission mode set to `default`; `session_resume` with a prompt passed, in this order, `--settings … --resume <same uuid> --permission-mode default --add-dir <b> <c> -n <name> <prompt>`: **no `--model`**, as contracted. The CLI session ID was the same, `sessionStarted` carried `source: resume`, the model stayed `claude-haiku-5-5` (status line), cost and active time accumulated (0.01309 final). The `Read` of a file in the added directory ran with no dialog, so the re-passed directory is usable. Caveat: the **two trust dialogs for the added directories appeared again** on the resume (10 s notice, two answers).

### 6. Worktrees (s4)

Card with a new worktree: `session_start` created it at `<data>/worktrees/wt-source-<hash>/sy-real-check` (folder under the data dir, branch `sy/real-check`). The CLI showed its **trust dialog** (no hook, terminal busy then quiet); the card stayed Starting and the notice `answerPromptInTerminal` plus its notification appeared at **10.0 s** (T05, startup timer), as designed. The answer keys went through `session_write`. Which key: see the first mismatch below. After one answer: `sessionStarted` at 10.4 s, turn, `/exit`. The folder stayed clean (`changedFiles: 0`, no `.claude` entry). `worktree_remove` asked for confirmation (`removeWorktree`, then the token call removed it); the folder was gone and the card became restart-only. `worktree_create` recreated it **at the same path**; the card was `resumable` again. `session_resume` from the recreated folder, no prompt: `sessionStarted` with `source: resume` in **0.3 s**, same CLI session ID, **no trust dialog the second time** (trust is remembered per path). **adapter §11 "`--resume` from a recreated worktree": verified.**

### 7. `--` and two `--add-dir`

Argv as seen in `ps` (prompt redacted): `claude --settings <run>/settings.json --session-id <uuid> --model haiku --add-dir <b> <c> -n Switchyard: <title> -- <prompt>`. The prompt `-reply with only: SYHI1` was accepted and run: **`--` verified**. Two directories after one `--add-dir` flag, with `-n` ending the list: **verified**. Caveat (new): see mismatch 1.

### 8. Extras

- Status line chaining: the owner has no `statusLine` key in `~/.claude/settings.json` (checked for key presence only), so the owner's own command could not be exercised. Instead a project-local status line was put in a throwaway repo's `.claude/settings.local.json` (adapter §5.7 lookup 2): `statusline-chain.json` was written in the run directory and the chained command **ran** (its marker file appeared). The project settings lookup is **verified**. Status line payloads were accepted (T22/T47) and the metadata used them.
- Environment of the real child process (`ps eww`, names only): `COLORTERM HOME LANG PATH SHELL SWITCHYARD_CARD_ID TERM TMPDIR USER`. The allowlist holds; no `CLAUDE*` or `ANTHROPIC*`.
- Run directory contents: `settings.json`, `token` (and the chain file); cleaned after exit.
- "Don't ask again" was never chosen, so the CLI's writes in that case are **not tested**.
- Idle: a `Notification` `idle_prompt` hook arrived 60 s after each `Stop` (T47, no transition).

## Guard: owner's files

| File | Before | After |
| --- | --- | --- |
| `~/.claude/settings.json` | `96a1d70341104e3c1e505a3a428a9b1a597d348ef5684443dc3c2b0faa1c41ec` | identical |
| `~/.claude/settings.local.json` | absent | absent |
| `~/.config/git/ignore` | `764da66f337badf2c8e94b7df44b39c90a9de5d35cc807dadbd9ecb736abf95a` | identical |
| `~/.claude.json` | `a55591e4…0c3b` | `53203996…73bc` (changed: expected; the CLI and the parent Claude Code session both write it; never read) |

Throwaway repos got no `.claude/settings*.json` from the CLI except the one the harness wrote itself. Nothing under `~/.claude` was written by the harness. **Project folders the CLI created under `~/.claude/projects/`** (the owner may delete them; names end with the throwaway path under the session scratchpad, `…-scratchpad-rc-work-…`):
- `…-scratchpad-rc-work-repos-main`
- `…-scratchpad-rc-work-repos-wt-source`
- `…-scratchpad-rc-work-data-worktrees-wt-sourc-d5619t` (the worktree)

Trust entries for the throwaway directories were also added by the CLI inside `~/.claude.json`.

## Mismatches between the contracts and reality

1. **`--add-dir` raises one trust dialog per added directory, on every launch and resume** (adapter §5.3 line 255, §6 line 357, §8 line 453; the spec only expects trust for the primary folder). Observed: with two never-seen directories two answers were needed; with one, one; directories already answered earlier asked again on the next launch (s1 after s0, s3 after s1). No hook fires until all are answered, so a card with several added directories sits in Starting; the T05 notice after 10 s is the only cue. Recommendation: say in §5.3 and §6 that each `--add-dir` can cost a dialog per launch; consider a UI hint listing the added directories next to the notice; consider a shorter notice timer when the launch has added directories (`settings.startupNoticeSeconds` default 10 s) (core-engineer/UI decision).
2. **Trust dialog default is "No, exit"** (spike line 100 listed it first; adapter §8 and state-machine T05 assume the user will answer). Observed: Enter alone exited the CLI with code 1 (the card went Failed, restartable); Down then Enter accepted. The digit `1` did nothing. So a user pressing Enter at once ends the session: the notice text should say so. Recommendation: wording of `answerPromptInTerminal` in `commands.md`/UI.
3. **State-machine T05 evidence column** (state-machine.md line 233): now observed for real on 2.1.326 (previously the spike's untrusted folder run). No change needed beyond the evidence mark.
4. **adapter §11, "trust of a worktree under `<app data>/worktrees/`"**: verified, the dialog appears once per new path; remembered afterwards.
5. **Permission-mode `default` and tools**: `echo` is allowed and a bare `sleep` is rejected without a dialog; not a contract matter, but test authors must use `touch` or `ping` to get a dialog (README errata 35 style note).
6. **Hook durations** (adapter §4, "required measurement"): the CLI persists only the `Stop` summary; the contract's "wall time the CLI waits per synchronous hook" can be measured for `Stop` only without `--debug`. Recommendation: accept the relay micro-benchmark above as the Phase 3 figure, report in `spike-report.md`.
7. **Status line before `SessionStart`/after `PermissionRequest`**: a status line payload arrives 20 to 40 ms after `PermissionRequest` (T35b ignores it correctly); the spike only saw ~100 ms after approval. Both now observed.

No defect was found in the product code; nothing in `core/crates/{agent,relay,worktree,state}` was changed.

## Adapter §11 items now verified (2.1.326)

- Exec-form hooks for events other than `SessionStart`: **verified** for `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolBatch`, `PermissionRequest`, `Stop`, `SessionEnd`, `Notification`.
- Relay timing budget: **verified** (micro-benchmark and `Stop` hook summaries).
- `--add-dir` with two directories: **verified** (with the trust-dialog caveat).
- `--` before a prompt starting with `-`: **verified**.
- Trust of a worktree under `<app data>/worktrees/`: **verified** (dialog shown; remembered).
- `--resume` from a worktree recreated at the same path: **verified**.
- Project settings lookup for chaining (lookup 2): **verified** (status lines set by MDM, registry or server-managed settings: not tested).
- Esc while a tool runs: verified; **Esc while text streams: still open**.
- Still open: `PermissionDenied` and `StopFailure` payloads, `agent_id` in subagent hooks, `/clear`, proxy and certificate pass-through, the bundle location of the relay (this run used the build output directory, not an app bundle), Linux and Windows.
