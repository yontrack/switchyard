# Phase 0 spike report

The spike used the real CLI and throwaway code to test whether Switchyard can drive Claude Code the way section 3 of `BUILD_PROMPT.md` requires. Rerun it from `spike/README.md`. Raw payloads are in `fixtures/spike/` (CLI 2.1.273) and `fixtures/spike/2.1.326/` (the recheck). The run folders `spike/work/<run>/`, `spike/work/2.1.326/<run>/` and `spike/work/pty-smoke/` hold the full evidence: summaries, raw terminal bytes, terminal chunk timing and debug logs. They are git-ignored.

Sections 1 to 7 describe the first run on 2.1.273. Where the recheck on 2.1.326 changed a fact, the section says so and points to "Recheck on 2.1.326". The `portable-pty` results are in "`portable-pty` smoke test".

## Decisions taken at Gate 0

The owner accepted all seven recommendations on 2026-11-29. Each row gives the decision as accepted, then its status after the 2.1.326 recheck and the `portable-pty` smoke test. Amendments are factual updates. Flags A and B below mark new evidence that undermines an assumption behind a decision.

| # | Decision (accepted 2026-11-29) | Status after the recheck |
| --- | --- | --- |
| D1 | Do not force `disableAllHooks: false` through `--settings`. Detect "no `SessionStart` within N seconds", show a degraded-mode notice on the card, and fall back to transcript and process signals. | **Unchanged.** Not retested. |
| D2 | Use the command relay for every hook event: one code path, immune to `allowedHttpHookUrls` and `httpHookAllowedEnvVars`. The relay is the app binary in relay mode, one process spawn per event (13 ms measured). | **Holds, amended.** Register only the events the state machine reads. 2.1.326 fired `InstructionsLoaded` at every launch and `MessageDisplay` once per turn in these runs (the docs say it "runs while an assistant message streams"). Neither carries state, and through the relay each would cost a spawn. |
| D3 | The adapter tails the session transcript (`transcript_path`) read-only, behind the adapter, with a pinned tested version range. | **Holds, strengthened.** The interrupt and denial records are unchanged on 2.1.326. A new field, `toolDenialBeforeRun: true`, now separates a denied permission from an interrupted tool. Amendments: (1) the tested points are 2.1.273 and 2.1.326, not every version in between; (2) the transcript now also holds `session-owner` records with account and organisation UUIDs, and `api-request-blob` records. The adapter must parse only the record types it needs. It must never copy, log or store a whole record. |
| D4 | Needs permission ends on the first of: the next `PostToolUse`, `PostToolUseFailure`, `Stop` or `PermissionRequest`; the transcript denial record; a status line payload received after the `PermissionRequest`. The card then moves to a "Running, tool in flight" sub-state. | **Holds, amended, scope undermined (flag A).** The status line payload came 102 ms after approval and 161 ms after denial, as on 2.1.273. Approving a permission writes **no** transcript record (now checked), so the transcript ends the state only on denial. Under the new default auto mode, permission dialogs are rare, and auto-mode denials (`PermissionDenied`, never observed) become the main "blocked" path. D4 does not cover them yet. |
| D5 | Pause the hook-silence timer while a tool is in flight. Show "tool running for N min" on the card. A separate, longer, configurable tool timeout (default 15 min) raises Stuck. | **Unchanged.** On 2.1.326, no hook fires while a tool runs, and the spinner still writes about 13 chunks per second. |
| D6 | Upgrade the CLI, then rerun `main`, `interrupt` and `deny` before freezing contracts. | **Done.** CLI 2.1.326. All three hook gaps are confirmed. The approval and interrupt reruns needed `--permission-mode default` to show a dialog at all (flag A). |
| D7 | Install a Rust toolchain and run a `portable-pty` smoke test before freezing the session contract. | **Done.** `portable-pty` 0.9.0 drives plain commands and the real CLI on macOS: spawn, keystrokes, resize, exit codes, signals, process group. The session contract must state six rules that the crate does not apply by default ("`portable-pty` smoke test"). Linux and Windows are still unexercised. |

**Flag A. Auto mode is now the default permission mode. This affects D4 and D5 and needs an owner decision before the session contract freezes.**

- **Observed.** On 2.1.326, the `main` prompt (`touch spike_marker.txt && cat does_not_exist.txt`) ran with no permission dialog. Every event carried `permission_mode: "auto"`, and the debug log says `Skipping auto mode classifier for Bash: would be allowed in acceptEdits mode`.
- **On 2.1.273.** The same prompt raised a dialog. `haiku` then resolved to Haiku 4.5, which auto mode does not support, so the mode fell back to `default` after the first event.
- **Docs (permission-modes page).** "With Claude Code v2.1.283 or later, auto mode is the built-in starting permission mode for interactive terminal and VS Code sessions on every plan and provider." Auto mode requires "Claude Opus 4.6 or later, Sonnet 4.6 or later, Haiku 5.5, or a Fable model" on the Anthropic API. Older models are not supported. `manual` is accepted as an alias of `default`.

Consequences:

1. Needs permission is far rarer than D4 and D5 assume.
2. The auto-mode denial path is now the common blocked case, and it was never observed. The docs route it to `PermissionDenied`: "When auto mode denies a tool call".
3. A card's permission behaviour depends on the model it uses, because auto mode only runs on supported models.
4. A resume launched without `--permission-mode` kept the previous launch's mode (`default`), not the built-in `auto`. The mode is therefore not deterministic unless it is passed on every launch.

**Decided** (`docs/decisions.md`, "findings of the recheck on CLI 2.1.326"): the card has an optional permission mode. When it is unset, Switchyard passes no `--permission-mode` on the first launch, so the owner's settings and the CLI default apply. On resume it passes the card's mode if set, else the mode last seen in the session's hook payloads. Switchyard never picks a more permissive mode by itself. `PermissionDenied` joins the state machine as a Running signal, with the denial shown on the card (documented only; to observe with the real CLI at a gate check). The spike's recommendation, an explicit mode on every launch with `auto` as the default, was not taken.

**Flag B. The `haiku` alias moved.** It resolved to `claude-haiku-4-5-20251001` on 2.1.273 and to `claude-haiku-5-5` (Haiku 5.5, 1,000,000-token context window) on 2.1.326. Fixtures and tests must not hard-code model IDs. The cost figures of the two runs are not comparable.

## Environment

| Item | Value |
| --- | --- |
| Date | 2026-11-29. First run 08:35 to 08:52 UTC on 2.1.273. Recheck 10:39 to 10:46 UTC on 2.1.326. `portable-pty` smoke test 10:47 to 10:51 UTC. |
| Claude Code CLI | First run: `2.1.273 (Claude Code)`, Homebrew cask at `/opt/homebrew/Caskroom/claude-code/2.1.273/claude`. Recheck: `2.1.326 (Claude Code)`, Homebrew cask at `/opt/homebrew/Caskroom/claude-code/2.1.326/claude`, upgraded with the owner's approval. |
| OS | macOS 26.7.3 (build 25G342), Darwin 25.6.0, arm64 |
| Model | `--model haiku`. It resolved to `claude-haiku-4-5-20251001` on 2.1.273 and to `claude-haiku-5-5` on 2.1.326 (flag B). |
| PTY driver | First run and recheck: Python 3.15.2 `pty` module (`spike/harness.py`). Smoke test: Rust 1.100.1 (cargo 1.100.1, rustup through Homebrew) with `portable-pty` 0.9.0, the latest release on crates.io (published 2025-02-11). |
| Docs checked | `hooks`, `statusline`, `settings`, `settings-reference`, `cli-reference`, `permissions`, `claude-directory`, `env-vars`, `model-config`, `interactive-mode` under https://code.claude.com/docs/en/, fetched the same day. The `hooks`, `permission-modes` and `model-config` pages were fetched again for the recheck. |

Every flag used below appears in `claude --help` for 2.1.273, and again for 2.1.326: `--model`, `--settings`, `--debug [filter]`, `--debug-file`, `--session-id`, `--add-dir`, `-n/--name`, `--resume`, plus `--permission-mode`, which only the recheck used. The 2.1.326 help lists `--permission-mode` choices as `acceptEdits`, `auto`, `bypassPermissions`, `manual`, `dontAsk` and `plan`. `default` is not listed but was accepted: the `interrupt` and `deny` reruns used it, and their events carried `permission_mode: "default"`. The docs list `default` as the mode and `manual` as its alias. Every hook event name and payload field below was observed in a real payload unless it is marked *docs only*.

**Docs and CLI skew.** The current hooks page cites versions up to v2.1.332 (`PreSkillShellCommand` "requires this or later"). It also documents a v2.1.319 change: "Before v2.1.319, the hooks didn't start after you interrupted the turn with a message". The spike tested 2.1.273. A *docs only* claim may describe behaviour newer than the tested version. Examples are `StopFailure` with `error: "rate_limit"`, the `quota_auto_resume_*` notifications and the `fork` source. The Phase 1 contracts must name a pinned tested version range, and the adapter must check `claude --version` against it at launch.

Spend: 6 sessions made model calls. The launches without model calls are trust (2 runs), resize, bad resume, SIGTERM, SIGKILL, SIGHUP and endpoint down. Five of the six model-call sessions (main, resume, two interrupt runs, deny) are one card-A conversation, totalling **$0.133 API-equivalent estimate** (final `cost-state` `totalCostUSD` 0.1332988). The sixth is a discarded first main run (see "Environment hygiene"), which added about $0.083 (last status line value 0.0832).

Recheck spend: 4 sessions made model calls (`main`, `interrupt`, `deny`, `resume-adddir`). They are one new conversation, totalling **$0.0105 API-equivalent estimate** (final `cost-state` `totalCostUSD` 0.01053). The cost is lower than the first run's because `haiku` now resolves to a different model (flag B). The `portable-pty` launch of `claude` sent no prompt.

## Verdicts

| # | Point | Verdict |
| --- | --- | --- |
| 1 | Pseudo-terminal launch, keystrokes, resize, clean exit | **Works with caveat**: proven on macOS with Python `pty` and with `portable-pty` 0.9.0, including one launch of the real CLI. Linux and Windows ConPTY were not exercised. The child environment must be an allowlist, and `portable-pty` needs the six rules in its section. |
| 2 | Per-session hook injection without touching settings | **Works with caveat**: `SessionStart` accepts no `http` hook, so it needs a command relay. The CLI itself rewrites `~/.claude.json` on every run. Windows exec-form hooks were not exercised. Reconfirmed on 2.1.326. |
| 3 | Every state signal in section 2 | **Works with caveat**: interrupt, permission denial and permission approval fire no hook, on 2.1.273 and on 2.1.326. The transcript is the fallback for the first two. Approval writes no transcript record, so only the status line payload or a later hook ends Needs permission. Rate limit and auto-mode denial (`PermissionDenied`) were not observed. Since v2.1.283, sessions start in auto mode by default (flag A). |
| 4 | Model and cost extraction | **Works**: status line for live values, transcript `cost-state` for the final figure and cumulative tokens. Reconfirmed on 2.1.326. |
| 5 | Additional directories | **Works**: `--add-dir`, proven with one additional directory. It is **not restored on resume**. Passed again on a resume, it works (2.1.326). |
| 6 | Resume by session ID | **Works**: `--session-id <uuid>` at first launch, `--resume <uuid>` later. The adapter must pass `--add-dir` again on every resume. Without `--model`, a resume kept the session's saved model (2.1.326). The adapter passes `--model` on resume only when the card has a model, and passes the permission mode last seen in the session (`docs/decisions.md`). |
| 7 | Session-to-card tagging | **Works**: card ID in the hook URL path, plus the pre-assigned session ID. |

**Carried into Phase 1 as a risk: portability is only half exercised.** `portable-pty` now runs on macOS ("`portable-pty` smoke test"). Linux, Windows ConPTY (terminal queries, resize, signals, exit codes, killing a process tree) and Windows exec-form hooks (`command` must be a real `.exe`, per the docs) have never been run. The Windows notes in the smoke test section come from the crate source, not from a run.

## 1. Pseudo-terminal launch

**Verdict: works with caveat.**

Command used for the main scenario (working directory `spike/work/dirs/repo-a`, window 40x120):

```sh
claude --model haiku \
  --settings <run>/session-settings.json \
  --debug hooks --debug-file <run>/debug.log \
  --session-id <uuid> \
  --add-dir <spike/work/dirs/repo-b> \
  -n "switchyard spike card-A" \
  "Use the Bash tool to run exactly this one command: touch spike_marker.txt && cat does_not_exist.txt . After it runs, reply with the single word: done"
```

Resume runs used `claude --model haiku --settings … --debug hooks --debug-file … --resume <uuid> "<prompt>"`, with **no** `--add-dir`.

Observed:

- The positional `prompt` argument is submitted as the first turn of the interactive session (`UserPromptSubmit` 540 ms after spawn). This is the draft-prompt path.
- Keystrokes written to the PTY master work: typed prompt plus `\r`, `1` on a permission dialog, `Esc`, `Ctrl-C`, and `/exit` + `\r`.
- Resize: `TIOCSWINSZ` on the master. The CLI redrew within 18 to 20 ms, and its horizontal rule matched the new width exactly: 100, 140 and 80 columns (`spike/work/resize/summary.json`).
- Clean exit: `/exit` + Enter gives `SessionEnd` (`reason: "prompt_input_exit"`) 22 ms later and process exit code 0 at 335 ms. `Ctrl-C` twice also gives `prompt_input_exit` and exit code 0.
- Terminal queries the CLI sends at startup: DA1 `ESC [ c`, kitty keyboard `ESC [ ? u` and XTVERSION `ESC [ > 0 q`. The spike answered only DA1. The CLI started fine. xterm.js answers these itself.
- Terminal output rate:
  - Idle at the prompt: nothing, 0 chunks in 58 s (main).
  - Permission dialog on screen: one chunk of about 48 bytes every 0.6 s (interrupt run, 12 chunks in 6.0 s).
  - Tool running: the spinner writes about 13 chunks per second, with a maximum gap of 0.23 s (interrupt run, 52 chunks in 4.0 s).
- In a folder that is not trusted, the CLI shows the workspace trust dialog ("Quick safety check: Is this a project you created or one you trust?", options `No, exit` / `Yes, I trust this folder`) and fires **no hook** until it is answered. Esc exits with code 0. The debug log then says `Skipping SessionEnd:other hook execution - workspace trust not accepted`, so not even `SessionEnd` fires. The spike never accepted the dialog.

**Environment hygiene (finding).** The first main run inherited the environment of the Claude Code session that ran the harness. It included `CLAUDECODE`, `CLAUDE_CODE_CHILD_SESSION=1`, `CLAUDE_CODE_ENTRYPOINT=claude-desktop`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_MESSAGING_SOCKET` and `CLAUDE_CODE_MESSAGING_TOKEN`. With `CLAUDE_CODE_CHILD_SESSION=1` the child **wrote no transcript at all**, although hooks reported a `transcript_path`, and the parent's token reached the child. That run is discarded. Every reported run uses an allowlist: `HOME USER LOGNAME PATH SHELL LANG LC_* TMPDIR`, plus `TERM=xterm-256color`, `COLORTERM=truecolor` and `SWITCHYARD_CARD_ID`.

**Draft prompt on the command line.** The positional prompt is part of argv. Two consequences:

- Any local user can read it in the process list (`ps`) for the life of the process.
- Windows caps a command line at about 32,767 characters, so a long draft would fail to launch there. This was not tested.

Production code must never log the argv of a launch. A long or sensitive draft may need another path, for example typing it into the PTY after start. That path was not tested.

**Not tested:** Linux and Windows, paste, copy, scrollback, xterm.js answering terminal queries, and a GUI-launched process whose `PATH` lacks `/opt/homebrew/bin`. `portable-pty` on macOS has since been tested ("`portable-pty` smoke test").

## 2. Per-session hook injection

**Verdict: works with caveat.**

Flag: `--settings <file-or-json>` ("Path to a settings JSON file or a JSON string to load additional settings from"). The docs place it above user, project and local settings and below managed settings. Hook lists merge across sources. A scalar such as `statusLine` is overridden.

The injected file is written per launch with mode 0600. A redacted copy is `fixtures/spike/settings/session-settings.example.json`. Its shape:

```json
{
  "hooks": {
    "SessionStart": [{ "hooks": [{ "type": "command", "command": "<abs path to python3>",
        "args": ["<abs>/spike/relay.py", "http://127.0.0.1:<port>/hook/<card-id>", "<abs>/token"], "timeout": 5 }] }],
    "Stop": [{ "hooks": [{ "type": "http", "url": "http://127.0.0.1:<port>/hook/<card-id>", "timeout": 5,
        "headers": { "X-Switchyard-Token": "<per-launch-token>", "X-Switchyard-Card": "$SWITCHYARD_CARD_ID" },
        "allowedEnvVars": ["SWITCHYARD_CARD_ID"] }] }]
  },
  "statusLine": { "type": "command",
    "command": "<python3> <abs>/spike/statusline.py http://127.0.0.1:<port>/statusline/<card-id> <abs>/token '<user status line command>'" }
}
```

The same `http` entry as `Stop` is registered for `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PermissionDenied`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch`, `Notification`, `StopFailure`, `SubagentStart`, `SubagentStop`, `PreCompact`, `PostCompact`, `PostModelSwitch`, `CwdChanged` and `SessionEnd`.

Observed:

- **`SessionStart` accepts only `command` and `mcp_tool` hooks.** The hooks docs, `SessionStart` section: "Only `type: "command"` and `type: "mcp_tool"` hooks are supported." A relay process is therefore required. The relay ran in exec form (`command` + `args`, no shell), read the token from a 0600 file and POSTed the payload. It took 13 ms from relay start to receipt. Exec form is portable, but on Windows `command` must be a real `.exe` (docs, not tested).
- `http` hooks POST the payload as `Content-Type: application/json`. A `200` with an empty body counts as success with no decision. The debug log shows `HTTP hook returned empty body, treating as empty JSON object`.
- Env interpolation in headers works: `X-Switchyard-Card: $SWITCHYARD_CARD_ID` with `allowedEnvVars` arrived as `card-A` on every `http` event.
- Loopback endpoint `127.0.0.1:<random>` with token check: a forged request with a wrong token got HTTP 401.
- **Hung endpoint** (`failed-endpoint-down`). The harness called `httpd.shutdown()` without `server_close()`, so the socket was still bound and listening but nothing accepted connections. This is a hung endpoint, not a refused connection. Observed:
  - The session still started, worked and exited with code 0. Hook failures are non-blocking.
  - The relay logged `relay error: timed out` (its own 2 s timeout), and the status line tap logged `statusline tap error: timed out`.
  - The `SessionEnd` HTTP POST was sent at 08:40:13.564 and logged `cancelled` at 08:40:18.566. That is the full 5 s hook `timeout`, so **a slow or hung endpoint delays process exit by up to the `SessionEnd` hook timeout**. The terminal printed `SessionEnd hook [...] failed: Hook cancelled`.
  - The connection-refused path (nothing listening on the port) was **not tested**.
  - Production must keep the `SessionEnd` timeout short, and the endpoint must answer fast.
- **Your own settings still apply alongside.** Three pieces of evidence:
  - A simulated project file `repo-a/.claude/settings.json` (a throwaway inside `spike/work/`) had `command` hooks on `UserPromptSubmit` and `Stop`. They fired on every turn alongside the injected ones (`project_hook_log` in `spike/work/main/summary.json`), and the transcript `stop_hook_summary` shows `hookCount: 2`.
  - The status line payload carried `output_style.name: "Concise"`, which comes from your user settings. API requests were tagged `source=repl_main_thread:outputStyle:Concise`.
  - The CLI loaded your user plugins (debug log).
- The injected `statusLine` replaced the project's `statusLine`, as the precedence rules predict. Chaining restored it: `statusline.py` ran `echo SIMULATED-USER-STATUSLINE` with the same stdin, and that text was rendered in the terminal (`chained_statusline_seen_on_screen: true`).
- Workspace trust: hooks from `--settings` and from project files ran without a dialog, because the folders sit inside a repository you already trust. In an untrusted folder nothing runs until the dialog is answered (point 1).

**Token threat model.** The per-launch token sits in 0600 files (the settings file and the relay's token file). Mode 0600 protects against **other local users**. It does not protect against the session itself. The session's Bash tool runs as you. It can read the files whose paths appear on the CLI argv (`--settings <path>`), in the relay `args` and in the status line command, and it can read those paths from `ps`. A prompt-injected model could therefore read the token and POST forged hook events to the loopback endpoint, for example a fake `Stop` that moves the card to Waiting for me. The impact is limited to wrong card state on your own machine: the endpoint is loopback-only and accepts only state signals. The risk is low. The contract should say so and not claim the token defends against the session. Keeping the token out of the environment is still required (section 7).

### Settings hashes before and after

From `spike/hash_settings.sh`. Before: just ahead of the first launch at 2026-11-29T08:35:39Z. After the last run: 2026-11-29T08:51:56Z.

| File | Before | After |
| --- | --- | --- |
| `~/.claude/settings.json` | `96a1d703…c41ec` | `96a1d703…c41ec` (**identical**) |
| `<main checkout>/.claude/settings.json` | absent | absent |
| `<main checkout>/.claude/settings.local.json` | absent | absent |
| `<this worktree>/.claude/settings.json` | absent | absent |
| `<this worktree>/.claude/settings.local.json` | absent | absent |
| `~/.claude.json` | `f31f61b8…428a0` | `9489a5f0…b671b` (**changed**) |

`~/.claude/settings.json` is the only `settings*.json` file under `~/.claude`. Full hashes:

- `~/.claude/settings.json`: `96a1d70341104e3c1e505a3a428a9b1a597d348ef5684443dc3c2b0faa1c41ec` before and after.
- `~/.claude.json` before: `f31f61b84b0919fb23b47c591a4b7de9df38ad7fa83fe41fcdbc781c782428a0`.
- `~/.claude.json` after: `9489a5f06aba8709a1018ad6c5ff0514aec5c25b835963124bca8443ff9b671b`.

`~/.claude.json` is not a settings file. The docs call it the file Claude Code "writes for itself": account details, per-project state, trust decisions. The debug logs show `File /Users/USER/.claude.json written atomically` 7 to 9 times per session (main 9, deny 8, resume 7, interrupt 7). Its mtime matched the exit of the last spike session. No spike code opens it except to hash it. The Claude Code session that ran the spike writes it too. So **any `claude` launch rewrites `~/.claude.json`**, and byte-identity of that file is not achievable while running the CLI. The CLI also writes transcripts under `~/.claude/projects/`. The debug log went to `--debug-file` inside `spike/work/`, not to `~/.claude/debug/`.

**Disclosures.**

- **Declined trust dialog.** It is unknown what the declined trust dialog wrote to `~/.claude.json`. The trust run's debug log records no write to that file, but the file was hashed only before and after the whole spike, so a write for the temp folder cannot be ruled out. The spike did not read the file's content and will not.
- **Temp folders left behind.** The two trust runs left two empty folders, `switchyard-spike-trust-0gjbe2dn` and `switchyard-spike-trust-3qi88xud`, in the system temp directory (`$TMPDIR`). They were created by `tempfile.mkdtemp` in `scenario_trust` and never removed. Both were removed with `rmdir` during review. Nothing else outside the repository was created by spike code.

## 3. State signals

**Verdict: works with caveat.**

Every row below was observed unless it says *docs only*. Times are measured at the spike endpoint. The rows hold for 2.1.326 as well, with the changes listed after the table.

| State | Concrete signal | Observed | Notes |
| --- | --- | --- | --- |
| Draft | App-side only | n/a | No process |
| Starting | From spawn until `SessionStart` (via command relay). `source` observed: `startup`, `resume`. `clear`, `compact` and `fork` are *docs only* | `SessionStart` 378 to 527 ms after spawn (9 launches) | `SessionStart` arrives without a prompt too (SIGTERM, SIGKILL and SIGHUP runs). In an untrusted folder the trust dialog blocks `SessionStart` indefinitely. |
| Running | `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch` | `UserPromptSubmit` 26 ms after Enter | The first `UserPromptSubmit` showed `permission_mode: "auto"`; every later event showed `"default"`. Do not rely on that field there. |
| Needs permission | `PermissionRequest`, immediate. `Notification` with `notification_type: "permission_prompt"` arrives about 6 s later | `PermissionRequest` within 1 ms of the dialog text; `Notification` 6.003 to 6.008 s after it | **Leaving the state has no reliable hook**: approval fires nothing (gap 2), denial fires nothing (gap 1). |
| Waiting for me | `Stop`, main agent only. `Notification` `idle_prompt` about 60 s later is a backstop | `Stop` about 1.5 s after the last tool; `idle_prompt` 60.01 s after `Stop` | **Ignore `SubagentStop`**: a background `prompt_suggestion` call fired one after every turn with empty `agent_type` and no `SubagentStart`. |
| Stuck: silence | App timer on **hook-event** silence while Running, **paused while a tool is in flight** (gap 3) | n/a (timer) | Terminal output cannot measure silence: the spinner writes about 13 chunks/s for as long as a tool runs, even if the API stalls. |
| Stuck: repeated tool failure | Count `PostToolUseFailure` per turn. Fields: `error` (first line `Exit code N`), `is_interrupt`, `duration_ms` | One observed: `error: "Exit code 1\ncat: does_not_exist.txt: No such file or directory"` | Validation-rejected calls (Bash blocked `sleep 30`) fire **neither** `PreToolUse` nor `PostToolUseFailure`. They appear only in `PostToolBatch.tool_calls[].tool_response` as `<tool_use_error>…`. |
| Stuck: rate limit | `StopFailure` with `error: "rate_limit"` (*docs only*). Usage-limit auto-continue sends `Notification` `quota_auto_resume_fired`, `quota_auto_resume_stale` or `quota_auto_resume_disabled` (*docs only*). Status line `rate_limits.five_hour.used_percentage` and `rate_limits.seven_day.used_percentage` give early warning (observed: 11 and 3) | **Not observed** (deliberately not triggered) | Not verified: whether a claude.ai usage limit fires `StopFailure` at all on 2.1.273, or only the on-screen "Usage limit reached" lines. See "Docs and CLI skew". |
| Failed | Process exit with a non-zero code that Switchyard did not cause | `--resume <unknown-id>`: exit 1, prints `No conversation found with session ID: …`, `SessionEnd` (`other`) with **no** `SessionStart`. SIGKILL: signal 9, no `SessionEnd` | `SessionEnd` alone does not mean Ended. Decide at process exit. |
| Ended | `SessionEnd` then exit code 0 | `/exit` or Ctrl-C twice: `reason: "prompt_input_exit"`, exit 0. SIGTERM: `reason: "other"`, exit 143. SIGHUP: `other`, exit 129 | When Switchyard stops a session on quit (SIGTERM or SIGHUP), the non-zero code must map to Ended, not Failed. |

Changes on 2.1.326 (details in "Recheck on 2.1.326"):

- **Needs permission.** It is entered on `PermissionRequest` exactly as before, but in the default auto mode it is rarely entered at all (flag A). An auto-mode denial should fire `PermissionDenied` (*docs only*, not observed). It belongs in Running, with the denial shown on the card.
- **Leaving Needs permission.** Approval still fires no hook and writes no transcript record. The status line payload 102 ms after the approve key is the earliest signal. Denial still writes the transcript pair. The `tool_result` record now carries `toolDenialBeforeRun: true` on a denial and not on an interrupt.
- **Starting.** `InstructionsLoaded` (`load_reason: "session_start"`) arrives 130 to 200 ms after `SessionStart`. It carries no state and should not be registered (D2 amendment).
- **Waiting for me.** `MessageDisplay` (`final: true`) arrived at the same millisecond as `Stop`, or just after it. It is not a state signal.
- **Failed and Ended with `portable-pty`.** A child killed by a signal reports `exit_code() == 1` with `signal() == Some("<strsignal text>")`. The CLI's own SIGTERM exit (143) is an ordinary exit code. The contract must test `signal()` before `exit_code()` ("`portable-pty` smoke test").

### Gap 1: interrupt and denial fire nothing

Two cases leave the session waiting for you with no hook:

- Esc while a tool is running ("Interrupted · What should Claude do instead?").
- Esc on a permission dialog.

After each, no `Stop`, `PostToolUse`, `PostToolUseFailure`, `PermissionDenied` or `idle_prompt` arrived in about 75 s (`interrupt` and `deny` runs; the `interrupt-1` run waited only 12 s). The docs confirm it twice: `Stop` "does not run if the stoppage occurred due to a user interrupt", and for `PostToolUseFailure`, "Cancelling a running tool does not fire this hook".

Terminal output after the Esc:

- Interrupt: a redraw of 6 chunks within 81 ms, then nothing until the exit keys at 75 s.
- Denial: a redraw of 4 chunks within 90 ms, then a single 118-byte chunk 7.5 s later (the `Update available! Run: brew upgrade claude-code` banner), then nothing until `/exit` at 75 s.

The only reliable signal is the transcript. After the Esc, it gets a `user` record with a `tool_result` that has `is_error: true`, `toolUseResult: "User rejected tool use"`, `toolDenialKind: "user-rejected"` and the text "The user doesn't want to proceed with this tool use…". A `user` text record `[Request interrupted by user for tool use]` with `interruptedMessageId` follows 1 ms later (`fixtures/spike/transcript/interrupt-and-deny-records.json`). Both cases write the same pair of records. Esc while the model is streaming text, not running a tool, was **not tested**.

**Correction from the recheck.** The pairs are not identical. On both versions, the marker record after a **denial** has no `interruptedMessageId`. Only the marker after an interrupted running tool has one (`fixtures/spike/transcript/interrupt-and-deny-records.json`, third pair). On 2.1.326, the denial's `tool_result` record also carries `toolDenialBeforeRun: true`, which the interrupt's record lacks (`fixtures/spike/2.1.326/transcript/interrupt-and-deny-records.json`). Either difference tells a denial from an interrupt. Both are undocumented.

A status line payload also arrived 155 ms after the denial Esc. After the interrupt Esc, none arrived. On 2.1.326: 161 ms after the denial Esc, and again none after the interrupt Esc.

**2.1.326 confirms gap 1.** No hook of any registered kind arrived in 75 s after either Esc, including the eight extra events the recheck registered. The terminal wrote nothing after the redraw: 0 chunks in 73 s for both, because the update banner is gone. The docs' v2.1.319 change concerns **interrupting with a message** (`Ctrl+Enter` or a queued `Enter`), after which `PostToolUse` hooks now run. For `Esc`, the hooks page says "you cancel the hooks at once". Interrupting with a message was not tested.

### Gap 2: approving a permission prompt fires no hook

Evidence: `fixtures/spike/sequences/interrupt.jsonl` and `spike/work/interrupt/summary.json`.

| t since spawn | Event |
| --- | --- |
| 1787 ms | `PermissionRequest` |
| 7790 ms | `Notification` `permission_prompt`, then the approve key `1` at 7790 ms |
| 7790 to 11796 ms | **no hook**; the tool (`ping -c 20`) runs; spinner at 13 chunks/s |
| 11796 ms | Esc (interrupt) |
| 87247 ms | `SessionEnd` |

The first hook after approval is `PostToolUse` or `PostToolUseFailure`, and only when the tool finishes. In `main` that took 247 ms because the tool was short. For a long tool, Needs permission cannot end on a hook. If the tool is then interrupted, no hook ever comes.

Candidate fallback signals for "permission answered":

| Signal | Status | Evidence |
| --- | --- | --- |
| A status line payload received after `PermissionRequest` | **Observed, trigger undocumented** | It arrived 98, 101 and 103 ms after the approve key in all 3 approvals (`main`, `interrupt-1`, `interrupt`), and 155 ms after the denial. No payload arrived while a dialog was on screen. The docs say the status line is hidden during permission dialogs (*docs only*), which fits. The status line also refreshes for other reasons, so this means "dialog closed", not "approved". |
| Terminal output rate jumps from about 1.6 chunks/s (dialog) to about 13 chunks/s (spinner) | **Observed once, proposed as a signal** | Interrupt run: 12 chunks in the 6 s dialog window, then 52 chunks in the 4 s after approval. A rate heuristic is fragile and terminal-version-specific. |
| Transcript `tool_result` record for the tool | **Observed, no use on approval** | It ends the state when the tool ends or is denied. **Approval itself writes no transcript record** (checked on 2.1.326). Between the approve key and the Esc 4 s later, the session's transcript gained no record; the last one was the `assistant` `tool_use` record written before the dialog. |
| Next `PostToolUse`, `PostToolUseFailure`, `Stop` or `PermissionRequest` | **Observed** | Correct but late: it fires only when the tool finishes. |

Proposal for the contract: on the status line payload after a `PermissionRequest`, move to "Running, tool in flight". Confirm with the transcript or the next hook. Accepted as D4.

**2.1.326 confirms gap 2** (`fixtures/spike/2.1.326/sequences/interrupt.jsonl`): `PermissionRequest` at 1903 ms, `Notification` `permission_prompt` and the approve key at 7905 ms, a status line payload at 8007 ms (102 ms later), then no hook until `SessionEnd` at 87344 ms. The Esc came at 11915 ms.

### Gap 3: Stuck on silence while a tool is in flight

Between `PreToolUse` (or the approval) and `PostToolUse`/`PostToolUseFailure`, nothing fires. Gap 2 shows 4 s of silence while `ping` ran, and a build or test run can be silent for many minutes. Terminal output during that time is a constant spinner, so it carries no information either. A hook-silence timer therefore gives false positives on every long tool.

Proposed policy: treat "tool in flight" as a sub-state of Running, entered on `PreToolUse` or on the status line payload after approval. Pause the silence timer while in it. Show elapsed tool time on the card. Raise Stuck only after a separate, longer, configurable tool timeout. Accepted as D5. On 2.1.326, the spinner rate while `ping` ran was again 13.2 chunks per second, with a maximum gap of 0.23 s.

### Latency

Every hook arrived within about 30 ms of the action that caused it, which leaves room for a badge update within 1 s. The exceptions are `SessionStart` (378 to 527 ms after spawn) and the deliberately delayed `Notification` types (6 s and 60 s).

| Action to signal | Latency |
| --- | --- |
| spawn → `SessionStart` | 378 to 527 ms over 9 launches (main 398 ms, relay 13 ms of that) |
| Enter → `UserPromptSubmit` | 26 ms |
| permission dialog on screen → `PermissionRequest` | about 1 ms |
| approve key → status line payload | 98 to 103 ms (3 approvals) |
| approve key → `PostToolUseFailure` | 247 ms (includes the tool run) |
| `/exit` Enter → `SessionEnd` | 22 ms; process exit at 335 ms |
| SIGTERM → `SessionEnd` | 31 ms |
| Esc (deny or interrupt) → first transcript record | 61 to 87 ms (deny 61, interrupt 72, interrupt-1 87) |

The 2.1.326 values are in the difference table under "Recheck on 2.1.326". All of them are within the same ranges or a few tens of milliseconds outside.

### Payload fields

Payload fields observed, beyond the common `session_id`, `transcript_path`, `cwd`, `scratchpad_dir` and `hook_event_name`:

- `SessionStart`: `source` and `session_title`. `model` was present on `startup` and **absent on `resume`**. On `resume` it also carried `seconds_since_last_response`, `context_tokens`, `prompt_cache_likely_expired` and `estimated_cache_write_usd`. It had no `prompt_id` and no `permission_mode`.
- `prompt_id` was present on every other event, except on 3 of 9 `SessionEnd` payloads. Treat it as optional.
- `UserPromptSubmit`: `permission_mode`, `prompt`, `session_title`.
- `PreToolUse`: `permission_mode`, `tool_name`, `tool_input`, `tool_use_id`.
- `PermissionRequest`: `permission_mode`, `tool_name`, `tool_input`, `permission_suggestions[]` (seen: `addDirectories`, `setMode`). No `tool_use_id`.
- `Notification`: `message` ("Claude needs your permission", "Claude is waiting for your input") and `notification_type`.
- `PostToolUse`: `tool_name`, `tool_input`, `tool_use_id`, `tool_response`, `duration_ms`.
- `PostToolUseFailure`: `tool_name`, `tool_input`, `tool_use_id`, `error`, `is_interrupt`, `duration_ms`.
- `PostToolBatch`: `tool_calls[]` with `tool_name`, `tool_input`, `tool_use_id` and `tool_response`.
- `Stop`: `stop_hook_active`, `last_assistant_message`, `background_tasks[]`, `session_crons[]`.
- `SubagentStop`: `agent_id`, `agent_type` (empty), `agent_transcript_path`, `last_assistant_message`, plus the `Stop` fields.
- `SessionEnd`: `reason`.
- `PermissionDenied`, `StopFailure`, `SubagentStart`, `PreCompact`, `PostCompact`, `PostModelSwitch` and `CwdChanged` were registered but never fired.

The full payloads are under `fixtures/spike/hooks/<scenario>/`. The 2.1.326 field changes are in "Recheck on 2.1.326": `effort` was added to seven events, and `InstructionsLoaded` and `MessageDisplay` were registered there for the first time. The 2.1.326 payloads are under `fixtures/spike/2.1.326/hooks/<scenario>/`.

### Fixture limits

Ordered streams for state-machine tests are under `fixtures/spike/sequences/<scenario>.jsonl`. They are useful but incomplete, and they will not be regenerated. What they contain:

- `hook` records with `t_ms_since_spawn`, `transport` (`http` or `command-relay`), `card_from_path`, `card_from_header` and `body`.
- A final `process_exit` record with `exit_code` or `signal`.

What they do not carry:

- the transcript interrupt and denial records (they are only in `fixtures/spike/transcript/`, without spawn-relative times);
- any record that Switchyard itself requested a stop (SIGTERM, SIGHUP, `/exit`), which is what separates Ended from Failed;
- a timestamp on `process_exit`;
- a spawn record;
- status line payloads (they are in `fixtures/spike/statusline/<scenario>.json`, with `t_ms_since_spawn`, as a separate stream);
- keystrokes such as approve, Esc and Ctrl-C (they are in `spike/work/<run>/summary.json` marks only);
- the `interrupt-1` run.

Phase 1's fake-CLI scenario format must carry every source on one timeline: spawn, hook events, transcript records, status line payloads, terminal activity, app-initiated stop requests and a timed process exit. Otherwise the state machine cannot be tested for the gaps above.

## 4. Model and cost

**Verdict: works.**

**Status line** (`statusLine.type: "command"`, injected per session). Observed: it ran at session start and after each assistant message, and once about 100 ms after each permission dialog closed. The docs also say it is debounced at 300 ms and hidden during permission dialogs (both *docs only*). Fields observed:

- `model.id` (`claude-haiku-4-5-20251001`) and `model.display_name` (`Haiku 4.5`).
- `cost.total_cost_usd`, `cost.total_duration_ms`, `cost.total_api_duration_ms`, `cost.total_lines_added`, `cost.total_lines_removed`.
- `context_window.total_input_tokens`, `total_output_tokens`, `context_window_size`, `used_percentage`, `remaining_percentage`, and `current_usage.{input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens}`.
- `rate_limits.five_hour.{used_percentage, resets_at}` and `rate_limits.seven_day.{…}`.
- `session_id`, `session_name`, `prompt_id`, `transcript_path`, `version` (`2.1.273`).
- `workspace.{current_dir, project_dir, added_dirs, git_worktree, repo.{host, owner, name}}`.
- `prompt_cache.*`, `thinking.enabled`, `fast_mode`, `exceeds_200k_tokens`, `output_style.name`.

The cost accumulates across resume. Each resumed session's first payload starts from the previous session's `cost-state` total, not from its last status line value:

| Run | First status line value | Last status line value | `cost-state` at exit |
| --- | --- | --- | --- |
| main | $0 | $0.0867 | $0.0928 |
| resume | $0.0928 | $0.1052 | $0.1129 |
| interrupt-1 | $0.1129 | $0.1221 | $0.1221 |
| interrupt | $0.1221 | $0.1276 | $0.1276 |
| deny | $0.1276 | $0.1333 | $0.1333 |

The token fields describe the **current context window only**, not cumulative usage. Fixtures: `fixtures/spike/statusline/*.json`.

**Transcript** (`~/.claude/projects/<project>/<session_id>.jsonl`, at `transcript_path`):

- `assistant` records carry `message.model`, `message.usage.{input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens, output_tokens_details.thinking_tokens, …}`, `requestId` and `message.id`. There is **no `costUSD` field** on the record (`fixtures/spike/transcript/assistant-record.json`). **One API response is written as several records, one per content block (`apiBlockIndex`), each repeating the same `usage`.** Sums must deduplicate by `message.id` or `requestId`.
- A `cost-state` record is written at each session exit. It holds `totalCostUSD`, `totalDuration`, `totalAPIDuration`, `totalAPIDurationWithoutRetries`, `totalToolDuration`, `totalLinesAdded`, `totalLinesRemoved`, `startTime`, `hasUnknownModelCost`, and `modelUsage.<model>.{inputTokens, outputTokens, thinkingTokens, cacheReadInputTokens, cacheCreationInputTokens, webSearchRequests, costUSD}`. The figures are cumulative across resumes, and `startTime` stays the first launch's.
- **It is written twice per exit**: 10 records for 5 exits. Each pair is identical except `totalDuration`, which differs by 5 to 19 ms. Consumers must deduplicate, for example by keeping the last `cost-state` record.
- `cost-state` came out higher than the last status line value after `main` ($0.0928 against $0.0867) and `resume` ($0.1129 against $0.1052), because it includes background calls (`prompt_suggestion`) made after the last status line refresh. Fixtures: `fixtures/spike/transcript/`.

**Recommendation:**

- Live model, cost, context and rate-limit figures: the status line payload.
- Final cost and cumulative token counts: the last transcript `cost-state` record at exit.
- Live cumulative tokens, if wanted: sum `assistant` usage deduplicated by `message.id`.
- The model on resume: the status line `model.id`, because `SessionStart` on resume has no `model`.

**On 2.1.326** the shapes are the same, with additions:

- The status line gained `effort.level` (`"medium"`). `model.id` is now `claude-haiku-5-5` and `context_window_size` is 1000000 (flag B).
- `cost-state` has the same keys and is still written twice per exit: 8 records for 4 exits.
- `assistant` records still have no `costUSD`, and one API response can still span several records. One `message.id` had 2 records, so deduplication is still needed.
- `assistant` records gained `advisorModel`, `effort`, `madeBy`, `promptCacheRequested`, `requestRef`, `requestedModel`, `serverClassifierRequest`, `toolInputStreamMs`, `wireToolInputs` and `message.usage.fallback_credit`.
- New transcript record types: `api-request`, `api-request-blob`, `api-request-shape`, `session-owner` (account and organisation UUIDs) and `tools-used`.
- The cost continued across the resumes as before. The `resume-adddir` run started at $0.00835, the previous `cost-state` total.

Label cost as an "API-equivalent estimate". The docs say `total_cost_usd` is "computed client-side at list price".

**Chaining:** the injected status line runs your original status line command with the same stdin and environment, and prints its output. To find that command, Switchyard has to **read** (never write) the effective `statusLine` the CLI would otherwise use: from local, then project, then user settings, after managed settings. Under managed `allowManagedHooksOnly`, the CLI narrows `statusLine` to managed settings (docs), and the tap would not run.

## 5. Additional directories

**Verdict: works.**

Flag: `--add-dir <directories...>` ("Additional directories to allow tool access to"). It was proven with `repo-a` as the working directory and `--add-dir repo-b`:

- the status line `workspace.added_dirs` listed `repo-b`;
- a `Read` of `repo-b/b.txt` ran with **no** `PermissionRequest` and returned `switchyard-additional-dir-ok`.

Several directories are passed as `--add-dir A B` (variadic, per `--help` and the CLI reference example `claude --add-dir ../apps ../lib`). The spike passed one additional directory; parsing with two or more was not run. Because the flag is variadic, the positional prompt must not directly follow its values, or it may be read as a directory. In the spike, `-n <name>` sat between them. The docs say `--add-dir` grants file access but does not load most `.claude/` configuration from those directories. The debug log shows the CLI probing `repo-b/.claude/settings.json`.

**Not restored on resume.** The resume runs passed no `--add-dir`, and every resume status line payload showed `workspace.added_dirs: []` (`fixtures/spike/statusline/resume.json`, `interrupt.json`, `deny.json`). The CLI does not persist additional directories with the session. The adapter must pass the card's `--add-dir` list on every resume. 2.1.326 confirms this: the `interrupt` and `deny` resumes again showed `added_dirs: []`.

**Re-passed on resume, it works** (2.1.326, `resume-adddir` run). The command was `claude --settings … --resume <uuid> --add-dir <repo-b> -n <name> "<prompt>"`, with no `--model`. The status line showed `workspace.added_dirs: [<repo-b>]`. A `Read` of `repo-b/b.txt` ran with no `PermissionRequest` and returned `switchyard-additional-dir-ok`.

## 6. Resume by session ID

**Verdict: works.**

- The session ID can be **chosen by Switchyard**: `--session-id <uuid>` ("must be a valid UUID"). The assigned `69adf508-…` came back as `session_id` on every hook, in the status line and in the transcript file name. It is also in every hook payload, so it never has to be scraped.
- Resume: `--resume <uuid>` plus an optional positional prompt. Four resumes (resume, interrupt-1, interrupt, deny) all produced `SessionStart` with `source: "resume"` and the same `session_id`. Prior context loaded (`context_tokens: 36847`), and cost continued from the earlier total.
- Unknown ID: exit code 1, `No conversation found with session ID: <id>`.
- **What resume does not restore:**
  - Additional directories: not restored (section 5).
  - Model: on 2.1.273, every resume passed `--model haiku` again, so this was unknown. **On 2.1.326, a resume without `--model` kept the session's saved model.** The status line and every API call in the debug log showed `claude-haiku-5-5`. A fresh launch with no `--model` showed your default model for new sessions, a different one, in the TUI header (`portable-pty` run). This matches the model-config docs: "A session you resume with `claude --resume` or `--continue` keeps the model it was saved on". The docs list exceptions where the priority order applies instead, for example a `model: haiku` setting, alias environment variables, or a retired model. `SessionStart` on resume still has no `model` field.
  - Permission mode: a resume without `--permission-mode` kept the previous launch's mode (`default`), not the built-in `auto` (flag A).
  - Rule: the adapter passes `--add-dir` on every resume. The adapter passes `--model` on resume only when the card has a model, and passes the permission mode last seen in the session (`docs/decisions.md`).
- The docs say `--fork-session` would create a new ID instead. It was not tested.
- Resume found the session from its original working directory. Resuming from another directory was not tested; the docs say the ID search covers every project since v2.1.223.

## 7. Session-to-card tagging

**Verdict: works.**

Three mechanisms were proven on every event:

1. **URL path**: `http://127.0.0.1:<port>/hook/<card-id>`, written as a literal into the per-launch settings file. It works for `http` hooks and for the relay, which receives the URL as an argument.
2. **Header from the environment**: `X-Switchyard-Card: $SWITCHYARD_CARD_ID` with `allowedEnvVars`. It works for `http` hooks. It is absent from `SessionStart` because the relay did not forward it.
3. **Pre-assigned session ID**: `--session-id`. The session ID is known before spawn, and every payload carries it.

Recommendation: card ID in the URL path, the token as a literal header in the 0600 settings file (the relay reads it from a 0600 file), and the session ID cross-checked against the card's record. Keep the token **out of the session environment**, where every tool would inherit it without effort. That does not make it secret from the session (see "Token threat model" in section 2). The `SWITCHYARD_CARD_ID` variable is harmless but is also visible to tools.

## Requirements in BUILD_PROMPT.md that have to change or be made precise

1. **"Never touch `~/.claude`"** (`CLAUDE.md` and section 3) cannot hold literally for the CLI that Switchyard launches. The CLI writes transcripts under `~/.claude/projects/` and rewrites `~/.claude.json` on every run. Proposed wording: Switchyard itself never writes there, and user, project and local `settings*.json` stay byte-identical. Avoiding the writes entirely would need `CLAUDE_CONFIG_DIR`, which would also drop your settings and login, so it is not proposed.
2. **Session state, Waiting for me**: "Stop event" is not enough. An interrupt or a permission denial fires no hook. Add the transcript as a signal source. The interrupt marker record means Waiting for me.
3. **Session state, Stuck (silence)**: "No event **or output**" must become "no hook event, outside a tool in flight". Terminal output is continuous while a tool runs, and no hook fires while a tool is in flight. The timer pauses while a tool runs; a separate tool timeout applies (D5).
4. **Session state, Needs permission**: enter on `PermissionRequest`, which is immediate. The `Notification` is delayed by about 6 s. Whether it is suppressed while you type was not tested. Leaving the state needs a non-hook signal, because approval and denial fire no hook (D4). In the default auto mode the state is rare, and auto-mode denials go to `PermissionDenied` instead (flag A).
5. **Session state, Failed and Ended**: decide on process exit and on who stopped it. A stop caused by Switchyard (SIGTERM gives 143, SIGHUP gives 129) is Ended. `SessionEnd` also fires on a failed resume. Under `portable-pty`, a signalled child reports `exit_code() == 1` plus `signal()`, so a real exit 1 and a kill can only be told apart through `signal()`.
6. **Session state, Starting**: an untrusted folder holds the session at the trust dialog with no events, not even `SessionEnd` if it is declined. Starting should time out into a "needs me" signal, or the UI should say "answer the prompt in the terminal".
7. **Worktrees**: every worktree the app creates is a new folder. It may show the trust dialog and block in Starting with no hook. This is untested: the spike's folders were inside an already-trusted repository, and the only untrusted folder tested was outside any repository. The worktree requirement must cover this, for example by creating worktrees under a path the user has trusted, or by showing the terminal for a card in Starting.
8. **Section 3, "hooks that send events to a local endpoint"**: `SessionStart` cannot use an HTTP hook. Switchyard needs a small relay executable (for example the app binary in a relay mode) that is portable and needs no `curl` or shell.
9. **Section 3, status line chaining**: this requires reading your settings files, read-only, to find your status line command. State that reading is allowed and writing is not.
10. **Cost and metadata, "token counts"**: the status line has no cumulative tokens. They come from the transcript, and `cost-state` must be deduplicated.
11. **Sessions, "launches the CLI"**: the child environment must be built from an allowlist, and `claude` must be resolved on `PATH` when the app is launched from Finder.
12. **Sessions, resume**: resume must pass `--add-dir` again, because the CLI does not restore additional directories. Re-passing works (2.1.326). The CLI keeps the saved model, and the previous permission mode, without flags. The adapter passes `--model` on resume only when the card has a model, and passes the permission mode last seen in the session (`docs/decisions.md`).
13. **Draft prompt**: passing it as argv exposes it in the process list and hits the Windows command-line limit. Launches must not be logged with their argv.
14. **Sessions, permission mode** (new, flag A): since v2.1.283, interactive sessions start in auto mode on supported models. The requirements must say whether a card sets its permission mode, and the adapter must pass it on every launch and resume.
15. **Sessions, spawn** (new, `portable-pty`): the session module must clear the inherited environment, check that the working directory exists, keep the PTY writer open for the life of the session, and kill the whole process group. The crate does none of these by default ("`portable-pty` smoke test").

## Risks for the Phase 1 contracts

- **Portability is half exercised.** `portable-pty` 0.9.0 now runs on macOS, including one launch of the real CLI. Linux, Windows ConPTY and Windows exec-form hooks (`command` must be a `.exe`) have never been run. The session contract must not assume that macOS exit codes and signals (143, 129, signal 9) hold on Windows. There, the crate's `kill()` is `TerminateProcess` on the single process with exit code 1 (crate source, not run). It does not kill the CLI's child processes.
- **Auto mode by default** (flag A). Permission dialogs are now rare, and the auto-mode denial path (`PermissionDenied`) is unobserved. A card's behaviour depends on its model and on the permission mode passed at launch.
- **`portable-pty` maintenance.** 0.9.0 is the latest release, published 2025-02-11, as part of wezterm. The contract should keep the crate behind the platform module so that it can be swapped.
- **Process trees can escape the group kill.** A grandchild that calls `setpgid` survived `killpg` in the smoke test. Whether the CLI's tool subprocesses (Bash tool, MCP servers) leave the session's process group was not checked.
- **Your configuration can disable Switchyard's hooks.**
  - `disableAllHooks: true` in user or project settings turns off injected hooks too, unless `--settings` sets it to `false`, which would also re-enable your own hooks.
  - `allowedHttpHookUrls` or `httpHookAllowedEnvVars` in any file can block or empty the HTTP hooks.
  - Managed `allowManagedHooksOnly` blocks everything.
  - The adapter must detect "no `SessionStart` within N seconds" and degrade to process and terminal signals. Decided as D1.
- **Transport choice.** Decided as D2: the relay for every event. It spawns a process per event, so the contract registers only the events the state machine reads.
- **No hook ends Needs permission after approval** (gap 2, confirmed on 2.1.326). The status line signal is observed but undocumented, and approval writes no transcript record. The fallback order is D4.
- **Stuck false positives while a tool runs** (gap 3). The "tool in flight" sub-state and its timeout are D5.
- **Transcript format is not a documented API.** The record types `cost-state`, the interrupt marker text, `toolDenialKind`, `toolDenialBeforeRun` and `apiBlockIndex` were observed, not documented. The adapter must tolerate their absence. The transcript also holds account identifiers (`session-owner`), so the adapter reads only the record types it needs and never persists or logs raw records.
- **Docs and CLI skew.** The docs describe versions up to v2.1.332. 2.1.273 and 2.1.326 were tested. Contracts must state the tested versions, and the adapter must check `claude --version` at launch. *Docs only* behaviour must not be relied on until it is observed.
- **`transcript_path` may not exist.** It did not in a child session, and the docs say it is written asynchronously.
- **Resume drops additional directories**, and `SessionStart` on resume has no model. The adapter re-passes `--add-dir`. The adapter passes `--model` on resume only when the card has a model, and passes the permission mode last seen in the session (`docs/decisions.md`).
- **Background helpers emit `SubagentStop`** (`prompt_suggestion`) after `Stop`, again on 2.1.326. The state machine must key on main-agent events only, which have no `agent_id`.
- **`permission_mode` depends on version and model.** On 2.1.273 it was `auto` on the first `UserPromptSubmit` and `default` after it. On 2.1.326 it stayed `auto` throughout (flag A). Do not use it as state.
- **The trust dialog and the first-run login** both appear inside the terminal with no hook. App-created worktrees may hit the trust dialog (requirement 7). The UI must make the terminal visible for a card in Starting.
- **A slow endpoint delays exit** by up to the `SessionEnd` hook timeout (5 s observed with a hung endpoint).
- **The token does not defend against the session's own tools.** A prompt-injected model could read it and forge hook events. The risk is low and local only (section 2).
- **Fixtures cover hooks only.** The fake-CLI scenario format must carry every signal source (see "Fixture limits").
- **Multiple sessions run concurrently**, each with its own port and token in the spike. The production contract should use one endpoint and route by card ID in the path, with a per-launch token per session or per app run.

## Not tested

- Windows ConPTY, Windows exec-form hooks, Linux (`portable-pty` was tested on macOS only).
- Two or more `--add-dir` directories.
- Whether the CLI's tool subprocesses (Bash tool, MCP servers) stay in the session's process group, and killing a session while a tool runs through `portable-pty`.
- The auto-mode denial path (`PermissionDenied`) and the auto-mode classifier in general.
- Interrupting a running tool with a message (`Ctrl+Enter` or a queued `Enter`, the docs' v2.1.319 change).
- `--fork-session`, and resume from another directory.
- A real rate limit or usage limit, `StopFailure`, and the `quota_auto_resume_*` notifications.
- Esc while text is streaming, and `/clear` (`SessionEnd` `clear` followed by `SessionStart` `clear`).
- Whether the `permission_prompt` `Notification` is suppressed while you type.
- The connection-refused endpoint path (only a hung endpoint was tested).
- The trust dialog in an app-created worktree, and accepting the trust dialog at all.
- A long draft prompt on the command line.
- Compaction, subagents started by the main agent (`SubagentStart`), `/model` switches (`PostModelSwitch`).
- Login and logout inside a session.
- Your real status line command (your user settings were never read), and behaviour when your settings set `disableAllHooks` or HTTP hook allowlists.
- Any CLI version other than 2.1.273 and 2.1.326. On 2.1.326, only `main`, `interrupt`, `deny` and `resume-adddir` were rerun. The trust, resize, failed-exit, signal and endpoint-down scenarios were not rerun with the Python harness. Resize and `/exit` were rerun through `portable-pty`.

## Recheck on 2.1.326

**What ran.** The `main`, `interrupt` and `deny` scenarios of `spike/harness.py` ran unchanged, plus one extra session, `resume-adddir`. Settings were as before: the allowlisted environment, model `haiku`, the same 17 `http` hooks and the `SessionStart` command relay. Three harness switches were added (`spike/README.md`):

- `SPIKE_WORK` writes the runs to `spike/work/2.1.326/`.
- `SPIKE_EXTRA_EVENTS=1` also registers eight `http`-capable events from the current docs: `MessageDisplay`, `PreModelSwitch`, `DirectoryAdded`, `InstructionsLoaded`, `ConfigChange`, `UserPromptExpansion`, `TaskCreated` and `TaskCompleted`. `WorktreeCreate` was left out because such a hook replaces git worktree creation.
- `SPIKE_PERMISSION_MODE=default` passes `--permission-mode default`. `main` ran without it and got no dialog (flag A). `interrupt` and `deny` ran with it.

`main` therefore did not exercise a permission dialog on 2.1.326. The approval evidence comes from `interrupt`, which approves `ping` and then interrupts it.

**Comparison** (`python3 spike/recheck_compare.py`; fixtures in `fixtures/spike/2.1.326/`, same layout and redaction as `fixtures/spike/`):

| Check | 2.1.273 | 2.1.326 | Verdict |
| --- | --- | --- | --- |
| Hook on approving a permission | none | none (approve at 7905 ms, next hook `SessionEnd` at 87344 ms) | **Same: gap 2 stands** |
| Status line after approval | 98 to 103 ms (3 approvals) | 102 ms (1 approval) | Same |
| Transcript record on approval | not checked | **none**: no record between the approve key and the Esc 4 s later | New fact: D4 cannot use the transcript for approval |
| Hook after Esc on a running tool | none in 75 s | none in 75 s, of the 25 registered events | **Same: gap 1 stands** |
| Hook after Esc on a permission dialog | none in 75 s | none in 75 s | **Same: gap 1 stands** |
| Status line after denial Esc | 155 ms | 161 ms | Same |
| Status line after interrupt Esc | none | none | Same |
| Transcript after Esc | `tool_result` (`is_error`, `toolUseResult: "User rejected tool use"`, `toolDenialKind: "user-rejected"`) + marker `[Request interrupted by user for tool use]`, 61 to 87 ms | same pair, 63 ms (deny) and 73 ms (interrupt). Denial's `tool_result` adds `toolDenialBeforeRun: true` | Same, plus one field |
| `interruptedMessageId` on the marker | interrupt only | interrupt only | Same (the first report said both; corrected in gap 1) |
| Terminal after Esc | redraw, then silence (deny: one update-banner chunk) | redraw, then 0 chunks in 73 s | Same |
| Spinner while a tool runs | about 13 chunks/s, max gap 0.23 s | 13.2 chunks/s, max gap 0.23 s | Same |
| spawn → `SessionStart` | 378 to 527 ms (9 launches) | 363 to 611 ms (4 launches) | Same order |
| `PermissionRequest` → `Notification` `permission_prompt` | 6.003 to 6.008 s | 6.002 s | Same |
| `Stop` → `Notification` `idle_prompt` | 60.01 s | 60.017 s and 60.014 s | Same |
| Enter → `UserPromptSubmit` | 26 ms | 35 ms | Same order |
| `/exit` Enter → `SessionEnd`, process exit | 22 ms, 335 ms, exit 0 | 53 ms, 368 ms, exit 0 | Same order |
| `SubagentStop` after `Stop` (background helper) | yes | yes, 0.8 to 1.2 s after `Stop` | Same |
| Default permission mode | `auto` on first event, then `default` (Haiku 4.5 does not support auto) | `auto` throughout; no dialog for `touch`/`cat` | **Changed (flag A)** |
| `haiku` resolves to | `claude-haiku-4-5-20251001` | `claude-haiku-5-5`, 1M context | **Changed (flag B)** |
| New hook events seen | n/a (not registered) | `InstructionsLoaded` after every `SessionStart` (`file_path`, `load_reason: "session_start"`, `memory_type: "Project"`); `MessageDisplay` once per turn (`delta`, `final`, `index`, `message_id`, `turn_id`), at the `Stop` millisecond or just after | New, not state signals |
| Renamed or removed hook fields | n/a | none: every 2.1.273 key is still present on the same events | Same |
| Added hook fields | n/a | `effort` (`{"level": "medium"}`) on `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PostToolUseFailure`, `PostToolBatch`, `Stop`, `SubagentStop` | Additive |
| `SessionStart` on resume | no `model`; `seconds_since_last_response`, `context_tokens`, `prompt_cache_likely_expired`, `estimated_cache_write_usd` | identical key set | Same |
| Status line fields | as section 4 | all present, plus `effort.level`; `version: "2.1.326"` | Additive |
| `cost-state` fields | as section 4 | identical key set; still 2 records per exit | Same |
| Transcript record types | 12 types | adds `api-request`, `api-request-blob`, `api-request-shape`, `session-owner`, `tools-used` | Additive (privacy note in D3) |
| Flags in `claude --help` | all present | all present; `-d, --debug [filter]` unchanged; `--permission-mode` lists `manual`, not `default` | Same |
| Resume with `--add-dir`, no `--model` | not run | `added_dirs: [repo-b]`, `Read` without a dialog, model `claude-haiku-5-5` (saved model) | New: works |
| Resume without `--permission-mode` | n/a | kept the previous launch's `default` | New (flag A) |

**Settings hashes** (`spike/hash_settings.sh`; before at 10:39:29Z, after the last recheck run at 10:46:00Z, and again after the `portable-pty` launch at 10:50:47Z):

| File | Before | After recheck | After `portable-pty` |
| --- | --- | --- | --- |
| `~/.claude/settings.json` | `96a1d703…c41ec` | `96a1d703…c41ec` (**identical**) | `96a1d703…c41ec` (**identical**) |
| `<main checkout>/.claude/settings.json`, `settings.local.json` | absent | absent | absent |
| `<this worktree>/.claude/settings.json`, `settings.local.json` | absent | absent | absent |
| `~/.claude.json` | `d99a4e69…f049c` | `1ca4cb32…1af78` (changed) | `3e2cce26…30971` (changed) |

`~/.claude/settings.json` is still the only `settings*.json` under `~/.claude`, and its full hash `96a1d70341104e3c1e505a3a428a9b1a597d348ef5684443dc3c2b0faa1c41ec` matches the first run. `~/.claude.json` changed as before: the debug logs record 8 to 16 atomic writes per session. Its "before" hash differs from the first run's "after", because other Claude Code sessions wrote it in between. The recheck read only the transcript of its own session, at its `transcript_path`. The comparison script prints record types and keys, not content. The `session-owner` record was inspected for its keys only.

## `portable-pty` smoke test

**Verdict: works on macOS, with six rules the session contract must state.** Linux and Windows were not run.

Code: `spike/pty-smoke/` (throwaway, a standalone crate outside the root workspace), `portable-pty = "=0.9.0"` and `libc`. The API was checked against the 0.9.0 source in the cargo registry, not from memory. Run `cargo run -- shell` for plain commands and `cargo run -- claude` for the one CLI launch. Raw output is in `spike/work/pty-smoke/`. API used: `native_pty_system().openpty(PtySize)`, `CommandBuilder::{new, args, cwd, env_clear, env}`, `slave.spawn_command`, `master.{try_clone_reader, take_writer, resize, get_size, process_group_leader}`, `Child::{try_wait, process_id, kill}`.

**Plain commands** (no subscription use):

| Check | Result |
| --- | --- |
| Spawn in a chosen cwd | `pwd -P` printed the requested folder. |
| Explicit environment | After `env_clear()` and the allowlist, the child saw `COLORTERM HOME LOGNAME PATH SHELL SWITCHYARD_CARD_ID TERM TMPDIR USER`, plus `PWD SHLVL _` from `sh`. **Without `env_clear()`, `CommandBuilder::new` copies the whole parent environment** (source: `get_base_env`). The crate always sets `SHELL`. |
| Missing cwd | **Silent fallback to `$HOME`**: a cwd that does not exist ran the child in the home folder, with no error (source: `as_command` filters with `is_dir()`). |
| Keystrokes | Writing `hello pty\r` to the writer reached `read` in the child. |
| Resize | `master.resize(30x100)`: the child's `trap 'stty size' WINCH` printed `30 100` within 60 ms. `get_size()` returned the new size. |
| `sh -c 'exit 0'`, `sh -c 'exit 3'` | `exit_code()` 0 and `success()`; `exit_code()` 3, `signal()` `None`. |
| SIGTERM, SIGKILL, SIGHUP, SIGINT sent by us | **`exit_code()` is 1 for all four**, with `signal()` `Some("Terminated: 15")`, `Some("Killed: 9")`, `Some("Hangup: 1")`, `Some("Interrupt: 2")`. The string comes from `strsignal`, so it is platform text, not a number. Downcasting the `Child` to `std::process::Child` and calling `try_wait()` again returns `ExitStatusExt::signal() == Some(15)`. |
| Child that traps SIGTERM and exits 143 (as the CLI does) | `exit_code()` 143, `signal()` `None`: an ordinary exit code. |
| `Child::kill()` | Sends **SIGHUP to the pid only**, polls for 250 ms, then SIGKILL. A plain child ended by HUP in about 55 ms. A child ignoring HUP ended by KILL in about 255 ms. |
| Process group | The crate calls `setsid()` and `TIOCSCTTY`, so the child leads its session and process group (`pgid == pid`), and `process_group_leader()` (`tcgetpgrp`) returns its pid. Background grandchildren of `sh` stay in that group. |
| Killing the child only | Ordinary grandchildren died too, because the kernel HUPs the foreground group when the session leader exits. A `nohup` grandchild and a `setpgid` grandchild **survived** a SIGKILL of the child. |
| `killpg(pgid, SIGKILL)` | Killed the `nohup` grandchild. The `setpgid` grandchild **survived**; only a per-pid kill removed it. No process was left behind. |
| Dropping the writer | **Types `\n` + VEOF (Ctrl-D) into the child** (source: `Drop for UnixMasterWriter`). `cat` exited 0. |
| Reader EOF | With the slave handle dropped right after spawn, the reader thread saw EOF at once when the child exited. |

**One launch of the real `claude`**, with no prompt and no model call. It ran in `spike/work/2.1.326/dirs/repo-a`, with an allowlisted environment and a 40x120 window. The harness answered DA1 the way xterm.js would.

| Check | Result |
| --- | --- |
| TUI renders | The header, prompt box and status line were on screen 525 ms after spawn. The longest rule was 120 columns. The CLI sent DA1, kitty `ESC [ ? u` and XTVERSION, as under Python `pty`. The status line showed `⏵⏵ auto mode on`. |
| Resize redraws | 30x100 → longest rule 100; 45x140 → 140; 24x80 → 80. Output started within 2 ms of each resize. |
| `/exit` | `exit_code()` 0, `success()`, 574 ms after Enter. |

**Rules for the session contract**, from the results above:

1. Call `env_clear()`, then add the allowlist.
2. Check that the cwd exists before spawning, and fail the launch if it does not. The crate silently falls back to `$HOME`.
3. Keep the writer for the life of the session. Dropping it sends Ctrl-D.
4. Drop the slave handle after spawn, so the reader sees EOF.
5. Classify an exit by `signal()` first, then by `exit_code()`. Record which stop Switchyard itself requested, for Ended against Failed. If a number is needed, take it from the downcast `std::process::Child`. Never parse the `strsignal` text.
6. Do not use `Child::kill()` to stop a session. It sends SIGHUP to the pid only. Send SIGTERM (or SIGHUP) to the process group, wait, then SIGKILL the group. Whether the CLI's own subprocesses leave the group is untested, so the contract should also say what happens to survivors.

**Windows ConPTY: crate source and docs only, not run.**

- ConPTY needs Windows 10 October 2018 or newer. The crate prefers a side-loaded `conpty.dll` (and `OpenConsole.exe`) next to the app over the system one.
- The pseudo-console is created with `PSUEDOCONSOLE_INHERIT_CURSOR | PSEUDOCONSOLE_RESIZE_QUIRK | PSEUDOCONSOLE_WIN32_INPUT_MODE`. Microsoft's `CreatePseudoConsole` page documents only the first flag: the caller "should be prepared to respond to the request for the cursor state in an asynchronous fashion on a background thread … Failure to do so may cause the calling application to hang". The reader thread must therefore never block on the UI, and the terminal (xterm.js) must answer the cursor position request. The other two flags are undocumented there. Win32 input mode can make ConPTY ask the terminal for win32-input-mode key encoding. Whether xterm.js handles either was not checked.
- `kill()` is `TerminateProcess(handle, 1)` on the single process. There is no job object, so the CLI's child processes survive. Exit status comes from `GetExitCodeProcess` with no signal. A Switchyard-initiated stop shows as exit code 1.
- The environment is passed as a Unicode block. The command line is built with Windows quoting. The executable is resolved through `PATHEXT`. The 32,767-character command-line limit applies (requirement 13).

## Delivery path

The delivery proof is documented separately in [`docs/spike/delivery.md`](spike/delivery.md).
