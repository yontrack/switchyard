# Phase 0 spike (throwaway)

Throwaway code that proves how Switchyard can drive the real `claude` CLI. It is not feature code: nothing in `core/` or `ui/` may import or copy it. Findings are in `docs/spike-report.md`.

## What it does

`harness.py` starts a loopback HTTP endpoint on `127.0.0.1:<random port>` with a per-launch token. It writes a per-session settings file (mode 0600) that injects hooks and a status line, then launches the interactive `claude` in a pseudo-terminal with `--settings <file>`. It drives the session with keystrokes and records every event.

- `relay.py`: the command-hook relay for `SessionStart`, which does not accept `http` hooks.
- `statusline.py`: the status line tap. It forwards the payload, then runs the user's own status line command and prints its output.
- `hash_settings.sh`: SHA-256 of every Claude settings file, taken before and after a run.
- `extract_fixtures.py`: copies payloads from `spike/work/` into `fixtures/spike/`, with the home path redacted and tokens removed.

The pseudo-terminal uses Python's `pty` module because Rust is not installed on the spike machine. `portable-pty` is untested (see the report).

## Requirements

- macOS or Linux, Python 3.10 or later (stdlib only), `claude` on `PATH`, signed in.
- Run from a folder Claude Code already trusts. The scenarios create their working folders under `spike/work/`, inside this repository, so the repository's trust covers them. If the trust dialog appears, the run stops at `SessionStart`. Do not accept the dialog from the harness.

## Rerun

From the repository root:

```sh
spike/hash_settings.sh > spike/work/hashes-before.txt   # create spike/work first if needed
python3 spike/harness.py trust      # no model call: trust dialog in a fresh temp folder, declined
python3 spike/harness.py failed     # no model call: bad resume ID, SIGTERM/SIGKILL/SIGHUP, endpoint down
python3 spike/harness.py main       # model calls (haiku): permission, tool failure, --add-dir, idle, /exit
python3 spike/harness.py resume     # model call: --resume <id> from main, Ctrl-C twice
python3 spike/harness.py interrupt  # model call: --resume, run ping, Esc mid-tool, wait 75 s
python3 spike/harness.py deny       # model call: --resume, decline a permission prompt with Esc, wait 75 s
python3 spike/harness.py resize     # no model call: resize redraw widths
spike/hash_settings.sh > spike/work/hashes-after.txt
diff spike/work/hashes-before.txt spike/work/hashes-after.txt
python3 spike/extract_fixtures.py
```

`resume`, `interrupt` and `deny` need `main` first, because they resume the session ID that `main` stores in `spike/work/state.json`.

Each scenario writes `spike/work/<scenario>/`: `events.json` (hook payloads with receive time), `statusline.json`, `summary.json` (timing marks, exit status), `pty.raw` (raw terminal bytes), `screen.txt` (escape codes stripped), `debug.log` (from `--debug hooks --debug-file`), `session-settings.json`, and `token`. `spike/work/` is git-ignored. Never commit it.

Cost: one `main` + `resume` + `interrupt` + `deny` pass is about $0.13, an API-equivalent estimate on Haiku 4.5.

## Safety

- Writes only under `spike/work/`, `fixtures/spike/` and one temp folder (`trust`).
- Never writes to `~/.claude` or any settings file. The CLI itself still writes its transcripts under `~/.claude/projects/` and rewrites `~/.claude.json` (see the report).
- The child environment is an allowlist (`HOME USER LOGNAME PATH SHELL LANG LC_* TMPDIR` plus `TERM`, `COLORTERM` and `SWITCHYARD_CARD_ID`). Inheriting the parent's environment from inside another Claude Code session changes the child's behaviour and leaks that session's variables.
- Permission prompts are answered with `1` (Yes, once), never with option 2, which would save an allow rule into `.claude/settings.local.json`.
