# Phase 0 spike report

The spike used the real CLI and throwaway code to test whether Switchyard can drive Claude Code the way section 3 of `BUILD_PROMPT.md` requires. Rerun it from `spike/README.md`. Raw payloads are in `fixtures/spike/`. The run folders `spike/work/<run>/` hold the full evidence: summaries, raw terminal bytes, terminal chunk timing and debug logs. They are git-ignored.

## Open questions for the owner

These need your decision before the Phase 1 contracts are frozen. Each has a recommendation.

| # | Question | Recommendation |
| --- | --- | --- |
| Q1 | `disableAllHooks: true` in your settings also turns off Switchyard's injected hooks. May Switchyard force `disableAllHooks: false` through `--settings`? | No. Forcing it would also turn your own hooks back on. Detect "no `SessionStart` within N seconds", show a degraded-mode notice on the card, and fall back to transcript and process signals. |
| Q2 | Hook transport: HTTP hooks for 17 events plus a command relay for `SessionStart` (proven), or the command relay for every event? | Use the relay for every event. That gives one code path, and it is immune to `allowedHttpHookUrls` and `httpHookAllowedEnvVars`. The relay is the app binary in relay mode. It costs one process spawn per event (13 ms measured). |
| Q3 | May the adapter tail the session transcript (`transcript_path`) as an official signal source, even though its format is undocumented? | Yes, read-only, behind the adapter, with a pinned tested version range. Without it, interrupt and denial cannot be detected at all (section 3). |
| Q4 | Which signal ends Needs permission after you approve? No hook fires on approval (section 3, gap 2). | End it on the first of: the next `PostToolUse`, `PostToolUseFailure`, `Stop` or `PermissionRequest`; the transcript denial record; or a status line payload received after the `PermissionRequest`. The status line payload was observed but its trigger is undocumented. Move to a "Running, tool in flight" sub-state. |
| Q5 | Stuck policy while a tool is in flight. No hook fires between approval (or `PreToolUse`) and the end of the tool, so a silence timer gives false positives on long tools. | Pause the hook-silence timer while a tool is in flight. Show "tool running for N min" on the card instead of Stuck. Apply a separate, longer, configurable tool timeout (default 15 min) that raises Stuck. |
| Q6 | Upgrade the CLI before Phase 1? 2.1.273 was tested. The CLI reported `Update available 2.1.273 -> 2.1.326`, and the hooks docs now cite versions up to v2.1.332, including a v2.1.319 change to `PostToolUse` after an interrupt. | Yes. Upgrade, then rerun only the `interrupt`, `deny` and `main` scenarios (about $0.13) to confirm the hook gaps on the new version before freezing contracts. `brew upgrade` changes the machine outside the repository, so it needs your go-ahead. |
| Q7 | Install a Rust toolchain? `portable-pty` and every Rust path are unexercised because Rust is not installed. | Yes, with rustup. It writes to `~/.rustup` and `~/.cargo`, outside the repository, so it needs your approval. Phase 1 cannot build without it. Run a `portable-pty` smoke test (spawn, resize, exit code, signal) before freezing the session contract. |

## Environment

| Item | Value |
| --- | --- |
| Date | 2026-11-29, runs between 08:35 and 08:52 UTC |
| Claude Code CLI | `2.1.273 (Claude Code)`, Homebrew cask at `/opt/homebrew/Caskroom/claude-code/2.1.273/claude`. The debug log of one run shows `Update available 2.1.273 -> 2.1.326`. |
| OS | macOS 26.7.3 (build 25G342), Darwin 25.6.0, arm64 |
| Model | `--model haiku`, which resolved to `claude-haiku-4-5-20251001` |
| PTY driver | Python 3.15.2 `pty` module. **Rust is not installed**, so `portable-pty` was not exercised. |
| Docs checked | `hooks`, `statusline`, `settings`, `settings-reference`, `cli-reference`, `permissions`, `claude-directory`, `env-vars`, `model-config`, `interactive-mode` under https://code.claude.com/docs/en/, fetched the same day. The `hooks` page was fetched again during review. |

Every flag used below appears in `claude --help` for 2.1.273. Every hook event name and payload field below was observed in a real payload unless it is marked *docs only*.

**Docs and CLI skew.** The current hooks page cites versions up to v2.1.332 (`PreSkillShellCommand` "requires this or later"). It also documents a v2.1.319 change: "Before v2.1.319, the hooks didn't start after you interrupted the turn with a message". The spike tested 2.1.273. A *docs only* claim may describe behaviour newer than the tested version. Examples are `StopFailure` with `error: "rate_limit"`, the `quota_auto_resume_*` notifications and the `fork` source. The Phase 1 contracts must name a pinned tested version range, and the adapter must check `claude --version` against it at launch.

Spend: 6 sessions made model calls. The launches without model calls are trust (2 runs), resize, bad resume, SIGTERM, SIGKILL, SIGHUP and endpoint down. Five of the six model-call sessions (main, resume, two interrupt runs, deny) are one card-A conversation, totalling **$0.133 API-equivalent estimate** (final `cost-state` `totalCostUSD` 0.1332988). The sixth is a discarded first main run (see "Environment hygiene"), which added about $0.083 (last status line value 0.0832).

## Verdicts

| # | Point | Verdict |
| --- | --- | --- |
| 1 | Pseudo-terminal launch, keystrokes, resize, clean exit | **Works with caveat**: proven with Python `pty` on macOS only. `portable-pty` and Windows ConPTY were not exercised. The child environment must be an allowlist. |
| 2 | Per-session hook injection without touching settings | **Works with caveat**: `SessionStart` accepts no `http` hook, so it needs a command relay. The CLI itself rewrites `~/.claude.json` on every run. Windows exec-form hooks were not exercised. |
| 3 | Every state signal in section 2 | **Works with caveat**: interrupt, permission denial and permission approval fire no hook. The transcript is the fallback for the first two. No hook-based signal ends Needs permission after approval. Rate limit was not observed. |
| 4 | Model and cost extraction | **Works**: status line for live values, transcript `cost-state` for the final figure and cumulative tokens. |
| 5 | Additional directories | **Works**: `--add-dir`, proven with one additional directory. It is **not restored on resume** and must be passed again. |
| 6 | Resume by session ID | **Works**: `--session-id <uuid>` at first launch, `--resume <uuid>` later. The adapter must pass `--add-dir` and `--model` again on every resume. |
| 7 | Session-to-card tagging | **Works**: card ID in the hook URL path, plus the pre-assigned session ID. |

**Carried into Phase 1 as a risk: portability is entirely unexercised.** No Rust code ran. `portable-pty`, Windows ConPTY (terminal queries, resize, signals, exit codes) and Windows exec-form hooks (`command` must be a real `.exe`, per the docs) have never been run. Every pseudo-terminal and hook finding in this report comes from Python `pty` on macOS. Linux was not run either.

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

**Not tested:** `portable-pty` (no Rust toolchain; installing one would write outside the repository), Linux and Windows, paste, copy, scrollback, xterm.js answering terminal queries, and a GUI-launched process whose `PATH` lacks `/opt/homebrew/bin`.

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

Every row below was observed unless it says *docs only*. Times are measured at the spike endpoint.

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

### Gap 1: interrupt and denial fire nothing

Two cases leave the session waiting for you with no hook:

- Esc while a tool is running ("Interrupted · What should Claude do instead?").
- Esc on a permission dialog.

After each, no `Stop`, `PostToolUse`, `PostToolUseFailure`, `PermissionDenied` or `idle_prompt` arrived in about 75 s (`interrupt` and `deny` runs; the `interrupt-1` run waited only 12 s). The docs confirm it twice: `Stop` "does not run if the stoppage occurred due to a user interrupt", and for `PostToolUseFailure`, "Cancelling a running tool does not fire this hook".

Terminal output after the Esc:

- Interrupt: a redraw of 6 chunks within 81 ms, then nothing until the exit keys at 75 s.
- Denial: a redraw of 4 chunks within 90 ms, then a single 118-byte chunk 7.5 s later (the `Update available! Run: brew upgrade claude-code` banner), then nothing until `/exit` at 75 s.

The only reliable signal is the transcript. After the Esc, it gets a `user` record with a `tool_result` that has `is_error: true`, `toolUseResult: "User rejected tool use"`, `toolDenialKind: "user-rejected"` and the text "The user doesn't want to proceed with this tool use…". A `user` text record `[Request interrupted by user for tool use]` with `interruptedMessageId` follows 1 ms later (`fixtures/spike/transcript/interrupt-and-deny-records.json`). Both cases write the same pair of records. Esc while the model is streaming text, not running a tool, was **not tested**.

A status line payload also arrived 155 ms after the denial Esc. After the interrupt Esc, none arrived.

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
| Transcript `tool_result` record for the tool | **Proposed** | It ends the state when the tool ends (or is denied). Whether approval itself writes a transcript record was not checked. |
| Next `PostToolUse`, `PostToolUseFailure`, `Stop` or `PermissionRequest` | **Observed** | Correct but late: it fires only when the tool finishes. |

Proposal for the contract: on the status line payload after a `PermissionRequest`, move to "Running, tool in flight". Confirm with the transcript or the next hook. See Q4.

### Gap 3: Stuck on silence while a tool is in flight

Between `PreToolUse` (or the approval) and `PostToolUse`/`PostToolUseFailure`, nothing fires. Gap 2 shows 4 s of silence while `ping` ran, and a build or test run can be silent for many minutes. Terminal output during that time is a constant spinner, so it carries no information either. A hook-silence timer therefore gives false positives on every long tool.

Proposed policy: treat "tool in flight" as a sub-state of Running, entered on `PreToolUse` or on the status line payload after approval. Pause the silence timer while in it. Show elapsed tool time on the card. Raise Stuck only after a separate, longer, configurable tool timeout. This is an open question for you (Q5).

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

The full payloads are under `fixtures/spike/hooks/<scenario>/`.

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

Label cost as an "API-equivalent estimate". The docs say `total_cost_usd` is "computed client-side at list price".

**Chaining:** the injected status line runs your original status line command with the same stdin and environment, and prints its output. To find that command, Switchyard has to **read** (never write) the effective `statusLine` the CLI would otherwise use: from local, then project, then user settings, after managed settings. Under managed `allowManagedHooksOnly`, the CLI narrows `statusLine` to managed settings (docs), and the tap would not run.

## 5. Additional directories

**Verdict: works.**

Flag: `--add-dir <directories...>` ("Additional directories to allow tool access to"). It was proven with `repo-a` as the working directory and `--add-dir repo-b`:

- the status line `workspace.added_dirs` listed `repo-b`;
- a `Read` of `repo-b/b.txt` ran with **no** `PermissionRequest` and returned `switchyard-additional-dir-ok`.

Several directories are passed as `--add-dir A B` (variadic, per `--help` and the CLI reference example `claude --add-dir ../apps ../lib`). The spike passed one additional directory; parsing with two or more was not run. Because the flag is variadic, the positional prompt must not directly follow its values, or it may be read as a directory. In the spike, `-n <name>` sat between them. The docs say `--add-dir` grants file access but does not load most `.claude/` configuration from those directories. The debug log shows the CLI probing `repo-b/.claude/settings.json`.

**Not restored on resume.** The resume runs passed no `--add-dir`, and every resume status line payload showed `workspace.added_dirs: []` (`fixtures/spike/statusline/resume.json`, `interrupt.json`, `deny.json`). The CLI does not persist additional directories with the session. The adapter must pass the card's `--add-dir` list on every resume. `--resume` together with `--add-dir` was not run.

## 6. Resume by session ID

**Verdict: works.**

- The session ID can be **chosen by Switchyard**: `--session-id <uuid>` ("must be a valid UUID"). The assigned `69adf508-…` came back as `session_id` on every hook, in the status line and in the transcript file name. It is also in every hook payload, so it never has to be scraped.
- Resume: `--resume <uuid>` plus an optional positional prompt. Four resumes (resume, interrupt-1, interrupt, deny) all produced `SessionStart` with `source: "resume"` and the same `session_id`. Prior context loaded (`context_tokens: 36847`), and cost continued from the earlier total.
- Unknown ID: exit code 1, `No conversation found with session ID: <id>`.
- **What resume does not restore:**
  - Additional directories: not restored (section 5).
  - Model: every resume passed `--model haiku` again, so whether resume keeps the model without it is unknown. `SessionStart` on resume has no `model` field.
  - Rule: the adapter passes `--model` and `--add-dir` on every resume.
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
3. **Session state, Stuck (silence)**: "No event **or output**" must become "no hook event, outside a tool in flight". Terminal output is continuous while a tool runs, and no hook fires while a tool is in flight. The timer pauses while a tool runs; a separate tool timeout applies (Q5).
4. **Session state, Needs permission**: enter on `PermissionRequest`, which is immediate. The `Notification` is delayed by about 6 s. Whether it is suppressed while you type was not tested. Leaving the state needs a non-hook signal, because approval and denial fire no hook (Q4).
5. **Session state, Failed and Ended**: decide on process exit and on who stopped it. A stop caused by Switchyard (SIGTERM gives 143, SIGHUP gives 129) is Ended. `SessionEnd` also fires on a failed resume.
6. **Session state, Starting**: an untrusted folder holds the session at the trust dialog with no events, not even `SessionEnd` if it is declined. Starting should time out into a "needs me" signal, or the UI should say "answer the prompt in the terminal".
7. **Worktrees**: every worktree the app creates is a new folder. It may show the trust dialog and block in Starting with no hook. This is untested: the spike's folders were inside an already-trusted repository, and the only untrusted folder tested was outside any repository. The worktree requirement must cover this, for example by creating worktrees under a path the user has trusted, or by showing the terminal for a card in Starting.
8. **Section 3, "hooks that send events to a local endpoint"**: `SessionStart` cannot use an HTTP hook. Switchyard needs a small relay executable (for example the app binary in a relay mode) that is portable and needs no `curl` or shell.
9. **Section 3, status line chaining**: this requires reading your settings files, read-only, to find your status line command. State that reading is allowed and writing is not.
10. **Cost and metadata, "token counts"**: the status line has no cumulative tokens. They come from the transcript, and `cost-state` must be deduplicated.
11. **Sessions, "launches the CLI"**: the child environment must be built from an allowlist, and `claude` must be resolved on `PATH` when the app is launched from Finder.
12. **Sessions, resume**: resume must pass `--model` and `--add-dir` again. The CLI does not restore additional directories.
13. **Draft prompt**: passing it as argv exposes it in the process list and hits the Windows command-line limit. Launches must not be logged with their argv.

## Risks for the Phase 1 contracts

- **Portability is entirely unexercised.** No Rust ran. `portable-pty`, Windows ConPTY and Windows exec-form hooks (`command` must be a `.exe`) have never been run, and neither has Linux. Every terminal and hook finding comes from Python `pty` on macOS. Phase 1 must run a `portable-pty` smoke test early (Q7), and the session contract must not assume that macOS exit codes and signals (143, 129, signal 9) hold on Windows.
- **Your configuration can disable Switchyard's hooks.**
  - `disableAllHooks: true` in user or project settings turns off injected hooks too, unless `--settings` sets it to `false`, which would also re-enable your own hooks.
  - `allowedHttpHookUrls` or `httpHookAllowedEnvVars` in any file can block or empty the HTTP hooks.
  - Managed `allowManagedHooksOnly` blocks everything.
  - The adapter must detect "no `SessionStart` within N seconds" and degrade to process and terminal signals. Escalated as Q1.
- **Transport choice.** HTTP hooks for 17 events plus a relay for `SessionStart`, as proven, keep two code paths. Routing every event through the relay is uniform and avoids the HTTP allowlists, but it spawns a process per event. The contract should pick one (Q2). Both were measured well under 1 s.
- **No hook ends Needs permission after approval** (gap 2). The proposed status line signal is observed but undocumented. The contract must define the fallback and its order (Q4).
- **Stuck false positives while a tool runs** (gap 3). The contract must define the "tool in flight" sub-state and its timeout (Q5).
- **Transcript format is not a documented API.** The record types `cost-state`, the interrupt marker text, `toolDenialKind` and `apiBlockIndex` were observed in 2.1.273, not documented. The adapter must tolerate their absence.
- **Docs and CLI skew.** The docs describe versions up to v2.1.332; 2.1.273 was tested. Contracts must state a pinned tested version range, and *docs only* behaviour must not be relied on until it is observed (Q6).
- **`transcript_path` may not exist.** It did not in a child session, and the docs say it is written asynchronously.
- **Resume drops additional directories**, and `SessionStart` on resume has no model. The adapter re-passes `--add-dir` and `--model`.
- **Background helpers emit `SubagentStop`** (`prompt_suggestion`) after `Stop`. The state machine must key on main-agent events only, which have no `agent_id`.
- **`permission_mode` differs between events** (`auto` on the first `UserPromptSubmit`, `default` elsewhere). Do not use it as state.
- **The trust dialog and the first-run login** both appear inside the terminal with no hook. App-created worktrees may hit the trust dialog (requirement 7). The UI must make the terminal visible for a card in Starting.
- **A slow endpoint delays exit** by up to the `SessionEnd` hook timeout (5 s observed with a hung endpoint).
- **The token does not defend against the session's own tools.** A prompt-injected model could read it and forge hook events. The risk is low and local only (section 2).
- **Fixtures cover hooks only.** The fake-CLI scenario format must carry every signal source (see "Fixture limits").
- **Multiple sessions run concurrently**, each with its own port and token in the spike. The production contract should use one endpoint and route by card ID in the path, with a per-launch token per session or per app run.

## Not tested

- `portable-pty`, Windows ConPTY, Windows exec-form hooks, Linux.
- Two or more `--add-dir` directories, and `--resume` together with `--add-dir`.
- Resume without `--model`.
- `--fork-session`, and resume from another directory.
- A real rate limit or usage limit, `StopFailure`, and the `quota_auto_resume_*` notifications.
- Esc while text is streaming, and `/clear` (`SessionEnd` `clear` followed by `SessionStart` `clear`).
- Whether the `permission_prompt` `Notification` is suppressed while you type.
- Whether approving a permission writes a transcript record.
- The connection-refused endpoint path (only a hung endpoint was tested).
- The trust dialog in an app-created worktree, and accepting the trust dialog at all.
- A long draft prompt on the command line.
- Compaction, subagents started by the main agent (`SubagentStart`), `/model` switches (`PostModelSwitch`).
- Login and logout inside a session.
- Your real status line command (your user settings were never read), and behaviour when your settings set `disableAllHooks` or HTTP hook allowlists.
- Any CLI version other than 2.1.273.

## Delivery path

The delivery proof is documented separately in [`docs/spike/delivery.md`](spike/delivery.md).
