#!/usr/bin/env python3
"""THROWAWAY SPIKE CODE for Switchyard Phase 0. Not feature code.

Drives the real interactive `claude` CLI in a pseudo-terminal (Python `pty`,
because Rust is not installed on the spike machine), injects per-session hooks
and a status line through `--settings <file>`, and records every event the CLI
sends to a loopback HTTP endpoint guarded by a per-launch token.

Usage: python3 spike/harness.py <scenario> [...]
Scenarios: main, resume, interrupt, deny, resize, failed, trust (see README.md).
`failed` writes several run folders (failed-bad-resume, failed-sigterm,
failed-sigkill, failed-sighup, failed-endpoint-down). Other scenarios write
spike/work/<scenario>/.
"""
import json
import os
import pty
import re
import fcntl
import secrets
import shlex
import signal
import struct
import sys
import tempfile
import termios
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SPIKE = os.path.dirname(os.path.abspath(__file__))
# SPIKE_WORK redirects the run folders, e.g. spike/work/2.1.326 for the
# recheck on a newer CLI, so the earlier runs stay untouched.
WORK = os.environ.get("SPIKE_WORK") or os.path.join(SPIKE, "work")
STATE_FILE = os.path.join(WORK, "state.json")
MODEL = "haiku"  # cheapest alias that proves the point
CLAUDE = "claude"

# Events that accept `http` handlers (hooks doc, "Prompt-based hooks" section).
HTTP_EVENTS = [
    "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PermissionDenied",
    "PostToolUse", "PostToolUseFailure", "PostToolBatch", "Notification",
    "Stop", "StopFailure", "SubagentStart", "SubagentStop", "PreCompact",
    "PostCompact", "PostModelSwitch", "CwdChanged", "SessionEnd",
]
# SPIKE_EXTRA_EVENTS=1 (recheck on 2.1.326) also registers http-capable events
# the 2.1.326 docs list that the first run did not register. Not registered:
# WorktreeCreate/WorktreeRemove (a WorktreeCreate hook replaces git worktree
# creation), Elicitation*, FileChanged, PreSkillShellCommand (v2.1.332+).
EXTRA_HTTP_EVENTS = ["MessageDisplay", "PreModelSwitch", "DirectoryAdded", "InstructionsLoaded",
                     "ConfigChange", "UserPromptExpansion", "TaskCreated", "TaskCompleted"]
if os.environ.get("SPIKE_EXTRA_EVENTS") == "1":
    HTTP_EVENTS = HTTP_EVENTS + EXTRA_HTTP_EVENTS
# SessionStart accepts only `command` and `mcp_tool` handlers.
COMMAND_EVENTS = ["SessionStart"]

ANSI = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[@-Z\\-_]|[\x00-\x08\x0b-\x1f]")


def now():
    return time.time()


def log(msg):
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


# --------------------------------------------------------------------------
# Loopback endpoint
# --------------------------------------------------------------------------
class Endpoint:
    def __init__(self, token, outdir):
        self.token = token
        self.events = []          # hook events
        self.statusline = []      # status line payloads
        self.rejected = []
        self.cond = threading.Condition()
        self.outdir = outdir
        ep = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                t = now()
                n = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(n)
                ok = secrets.compare_digest(self.headers.get("X-Switchyard-Token", ""), ep.token)
                parts = self.path.strip("/").split("/")
                rec = {
                    "recv_ts": t,
                    "path": self.path,
                    "kind": parts[0] if parts else "",
                    "card_from_path": parts[1] if len(parts) > 1 else None,
                    "card_from_header": self.headers.get("X-Switchyard-Card"),
                    "relay_started": self.headers.get("X-Switchyard-Relay-Started"),
                    "user_agent": self.headers.get("User-Agent"),
                }
                if not ok:
                    rec["reason"] = "bad token"
                    with ep.cond:
                        ep.rejected.append(rec)
                    self.send_response(401)
                    self.end_headers()
                    return
                try:
                    rec["body"] = json.loads(raw or b"{}")
                except ValueError:
                    rec["body_raw"] = raw.decode("utf-8", "replace")
                # 200 with empty body = success, no decision (hooks doc,
                # "HTTP response handling").
                self.send_response(200)
                self.send_header("Content-Length", "0")
                self.end_headers()
                with ep.cond:
                    if rec["kind"] == "statusline":
                        ep.statusline.append(rec)
                    else:
                        ep.events.append(rec)
                        b = rec.get("body", {})
                        log(f"EVENT {b.get('hook_event_name')} "
                            f"{b.get('notification_type') or b.get('tool_name') or b.get('source') or b.get('reason') or ''}"
                            f" card={rec['card_from_path']}/{rec['card_from_header']}")
                    ep.cond.notify_all()

        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def wait(self, name, timeout, since=0, pred=None):
        """Wait for a hook event with hook_event_name == name, index >= since."""
        deadline = now() + timeout
        with self.cond:
            while True:
                for i, e in enumerate(self.events[since:], start=since):
                    b = e.get("body", {})
                    if b.get("hook_event_name") == name and (pred is None or pred(b)):
                        return i, e
                left = deadline - now()
                if left <= 0:
                    return None, None
                self.cond.wait(left)

    def count(self):
        with self.cond:
            return len(self.events)

    def dump(self):
        with open(os.path.join(self.outdir, "events.json"), "w") as fh:
            json.dump(self.events, fh, indent=2)
        with open(os.path.join(self.outdir, "statusline.json"), "w") as fh:
            json.dump(self.statusline, fh, indent=2)
        with open(os.path.join(self.outdir, "rejected.json"), "w") as fh:
            json.dump(self.rejected, fh, indent=2)

    def close(self):
        self.httpd.shutdown()


# --------------------------------------------------------------------------
# Per-launch settings injected with --settings <file>
# --------------------------------------------------------------------------
def write_settings(outdir, port, card, token_file, chained_statusline):
    base = f"http://127.0.0.1:{port}"
    hooks = {}
    for ev in HTTP_EVENTS:
        hooks[ev] = [{
            "hooks": [{
                "type": "http",
                "url": f"{base}/hook/{card}",
                "timeout": 5,
                # Token as a literal header (file is 0600, never on argv);
                # card ID via env interpolation to prove allowedEnvVars works.
                "headers": {
                    "X-Switchyard-Token": open(token_file).read().strip(),
                    "X-Switchyard-Card": "$SWITCHYARD_CARD_ID",
                },
                "allowedEnvVars": ["SWITCHYARD_CARD_ID"],
            }]
        }]
    for ev in COMMAND_EVENTS:
        hooks[ev] = [{
            "hooks": [{
                "type": "command",
                "command": sys.executable,
                "args": [os.path.join(SPIKE, "relay.py"), f"{base}/hook/{card}", token_file],
                "timeout": 5,
            }]
        }]
    sl_cmd = " ".join(shlex.quote(x) for x in [
        sys.executable, os.path.join(SPIKE, "statusline.py"),
        f"{base}/statusline/{card}", token_file] + ([chained_statusline] if chained_statusline else []))
    settings = {"hooks": hooks, "statusLine": {"type": "command", "command": sl_cmd}}
    path = os.path.join(outdir, "session-settings.json")
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as fh:
        json.dump(settings, fh, indent=2)
    return path


# --------------------------------------------------------------------------
# Pseudo-terminal session
# --------------------------------------------------------------------------
class PtySession:
    def __init__(self, argv, cwd, env, outdir, rows=40, cols=120):
        self.outdir = outdir
        self.chunks = []  # (t, bytes)
        self.lock = threading.Lock()
        self.queries = {}
        self.exit_status = None
        self.spawn_ts = now()
        pid, fd = pty.fork()
        if pid == 0:
            try:
                os.chdir(cwd)
                os.execvpe(argv[0], argv, env)
            finally:
                os._exit(127)
        self.pid, self.fd = pid, fd
        self.resize(rows, cols)
        self.raw = open(os.path.join(outdir, "pty.raw"), "wb")
        self.timing = open(os.path.join(outdir, "pty.timing"), "w")  # "<epoch> <bytes>" per read
        threading.Thread(target=self._reader, daemon=True).start()
        log(f"spawned pid={pid}: {' '.join(shlex.quote(a) for a in argv)}")

    def _reader(self):
        while True:
            try:
                data = os.read(self.fd, 65536)
            except OSError:
                break
            if not data:
                break
            t = now()
            with self.lock:
                self.chunks.append((t, data))
            self.raw.write(data)
            self.raw.flush()
            self.timing.write(f"{t:.4f} {len(data)}\n")
            self.timing.flush()
            self._answer_queries(data)

    def _answer_queries(self, data):
        # A real terminal (xterm.js) answers these. Record which ones the CLI sends.
        answers = {
            b"\x1b[c": b"\x1b[?1;2c",          # DA1
            b"\x1b[0c": b"\x1b[?1;2c",
            b"\x1b[6n": b"\x1b[1;1R",          # cursor position report
            b"\x1b[?u": None,                   # kitty keyboard query: ignore
            b"\x1b]11;?": b"\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\",  # background colour
            b"\x1b]10;?": b"\x1b]10;rgb:dddd/dddd/dddd\x1b\\",
            b"\x1b[>0q": None,                  # XTVERSION
            b"\x1b[>q": None,
        }
        for q, a in answers.items():
            if q in data:
                self.queries[repr(q)] = self.queries.get(repr(q), 0) + 1
                if a:
                    self.write(a)

    def write(self, b):
        os.write(self.fd, b)

    def type(self, text, delay=0.02):
        for ch in text:
            self.write(ch.encode())
            time.sleep(delay)

    def key(self, b):
        self.write(b)

    def resize(self, rows, cols):
        # TIOCSWINSZ on the master delivers SIGWINCH to the foreground group.
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def text_since(self, t0):
        with self.lock:
            data = b"".join(c for t, c in self.chunks if t >= t0)
        return ANSI.sub(b"", data).decode("utf-8", "replace")

    def first_match_ts(self, pattern, t0=0):
        rx = re.compile(pattern)
        with self.lock:
            for t, c in self.chunks:
                if t >= t0 and rx.search(ANSI.sub(b"", c).decode("utf-8", "replace")):
                    return t
        return None

    def wait_text(self, pattern, timeout, t0=0):
        deadline = now() + timeout
        while now() < deadline:
            if self.first_match_ts(pattern, t0):
                return True
            time.sleep(0.2)
        return False

    def alive(self):
        if self.exit_status is not None:
            return False
        pid, st = os.waitpid(self.pid, os.WNOHANG)
        if pid == 0:
            return True
        self._set_status(st)
        return False

    def _set_status(self, st):
        self.exit_ts = now()
        if os.WIFEXITED(st):
            self.exit_status = {"exit_code": os.WEXITSTATUS(st)}
        elif os.WIFSIGNALED(st):
            self.exit_status = {"signal": os.WTERMSIG(st)}
        else:
            self.exit_status = {"raw": st}
        log(f"process exited: {self.exit_status}")

    def wait_exit(self, timeout):
        deadline = now() + timeout
        while now() < deadline:
            if not self.alive():
                return self.exit_status
            time.sleep(0.1)
        return None

    def output_gaps(self, t0, t1):
        """Largest silence between output chunks in [t0, t1]."""
        with self.lock:
            ts = [t for t, _ in self.chunks if t0 <= t <= t1]
        if not ts:
            return {"chunks": 0, "max_gap_s": round(t1 - t0, 3)}
        ts = [t0] + ts + [t1]
        gaps = [b - a for a, b in zip(ts, ts[1:])]
        return {"chunks": len(ts) - 2, "max_gap_s": round(max(gaps), 3),
                "chunks_per_s": round((len(ts) - 2) / max(t1 - t0, 0.001), 2)}

    def close(self):
        try:
            os.close(self.fd)
        except OSError:
            pass
        self.raw.close()
        self.timing.close()


# --------------------------------------------------------------------------
# Scenario plumbing
# --------------------------------------------------------------------------
class Run:
    def __init__(self, name, card):
        self.name, self.card = name, card
        self.outdir = os.path.join(WORK, name)
        os.makedirs(self.outdir, exist_ok=True)
        self.token = secrets.token_urlsafe(32)
        self.token_file = os.path.join(self.outdir, "token")
        fd = os.open(self.token_file, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as fh:
            fh.write(self.token)
        self.ep = Endpoint(self.token, self.outdir)
        self.marks = {}
        self.notes = []

    def mark(self, k, t=None):
        self.marks[k] = t or now()

    def note(self, s):
        log("NOTE " + s)
        self.notes.append(s)

    def env(self):
        # Allowlist, not inherit. When the harness runs inside another Claude
        # Code session, inherited CLAUDECODE / CLAUDE_CODE_CHILD_SESSION /
        # CLAUDE_CODE_MESSAGING_* etc. change the child's behaviour (first
        # spike run: CLAUDE_CODE_CHILD_SESSION=1 disabled transcript
        # persistence) and would leak a parent token.
        keep = ("HOME", "USER", "LOGNAME", "PATH", "SHELL", "LANG", "TMPDIR")
        env = {k: v for k, v in os.environ.items() if k in keep or k.startswith("LC_")}
        env["SWITCHYARD_CARD_ID"] = self.card
        env["TERM"] = "xterm-256color"
        env["COLORTERM"] = "truecolor"
        return env

    def finish(self, sess=None, extra=None):
        self.ep.dump()
        summary = {
            "scenario": self.name, "card": self.card, "port": self.ep.port,
            "marks": self.marks, "notes": self.notes,
            "events": [
                {"t_rel": round(e["recv_ts"] - (sess.spawn_ts if sess else 0), 3),
                 "event": e.get("body", {}).get("hook_event_name"),
                 "card_path": e["card_from_path"], "card_header": e["card_from_header"],
                 "session_id": e.get("body", {}).get("session_id")}
                for e in self.ep.events],
            "statusline_count": len(self.ep.statusline),
            "rejected": len(self.ep.rejected),
            "child_env_keys": sorted(self.env().keys()),
        }
        if sess:
            summary["exit"] = sess.exit_status
            summary["terminal_queries_seen"] = sess.queries
            summary["spawn_ts"] = sess.spawn_ts
        if extra:
            summary.update(extra)
        with open(os.path.join(self.outdir, "summary.json"), "w") as fh:
            json.dump(summary, fh, indent=2, default=str)
        if sess:
            with open(os.path.join(self.outdir, "screen.txt"), "w") as fh:
                fh.write(sess.text_since(0))
            sess.close()
        self.ep.close()
        log(f"wrote {self.outdir}")


def forged_request(run):
    """Prove the endpoint rejects a request without the per-launch token."""
    import urllib.request
    import urllib.error
    req = urllib.request.Request(f"http://127.0.0.1:{run.ep.port}/hook/{run.card}",
                                 data=b'{"hook_event_name":"Stop"}', method="POST",
                                 headers={"Content-Type": "application/json",
                                          "X-Switchyard-Token": "wrong"})
    try:
        urllib.request.urlopen(req, timeout=2)
        return "accepted (BAD)"
    except urllib.error.HTTPError as e:
        return f"rejected with HTTP {e.code}"


def save_state(d):
    os.makedirs(WORK, exist_ok=True)
    st = {}
    if os.path.exists(STATE_FILE):
        st = json.load(open(STATE_FILE))
    st.update(d)
    json.dump(st, open(STATE_FILE, "w"), indent=2)


def load_state():
    return json.load(open(STATE_FILE)) if os.path.exists(STATE_FILE) else {}


def make_dirs():
    """Primary working dir A (simulated user project with its own hooks and
    status line) and additional dir B. Inside this repo, so the folder trust
    the owner already gave the repository covers them (no trust dialog)."""
    a = os.path.join(WORK, "dirs", "repo-a")
    b = os.path.join(WORK, "dirs", "repo-b")
    os.makedirs(os.path.join(a, ".claude"), exist_ok=True)
    os.makedirs(b, exist_ok=True)
    with open(os.path.join(b, "b.txt"), "w") as fh:
        fh.write("switchyard-additional-dir-ok\n")
    with open(os.path.join(a, "a.txt"), "w") as fh:
        fh.write("primary\n")
    proj_log = os.path.join(WORK, "dirs", "project-hook.log")
    # Simulated *project* settings standing in for "the user's own" hooks and
    # status line. Throwaway file inside spike/work, not a real project.
    proj = {
        "hooks": {
            "UserPromptSubmit": [{"hooks": [{"type": "command",
                "command": f"echo \"$(date +%s) project-hook UserPromptSubmit\" >> {shlex.quote(proj_log)}"}]}],
            "Stop": [{"hooks": [{"type": "command",
                "command": f"echo \"$(date +%s) project-hook Stop\" >> {shlex.quote(proj_log)}"}]}],
        },
        "statusLine": {"type": "command", "command": "echo SIMULATED-USER-STATUSLINE"},
    }
    with open(os.path.join(a, ".claude", "settings.json"), "w") as fh:
        json.dump(proj, fh, indent=2)
    return a, b, proj_log, proj["statusLine"]["command"]


def base_argv(run, settings_path, extra, model=True):
    # SPIKE_PERMISSION_MODE (recheck on 2.1.326): since v2.1.283 interactive
    # sessions start in `auto`, and `haiku` now resolves to a model that
    # supports it, so permission dialogs no longer appear for the spike's
    # commands. `default` brings the dialog back for interrupt and deny.
    pm = os.environ.get("SPIKE_PERMISSION_MODE")
    return [CLAUDE] + (["--model", MODEL] if model else []) + (
        ["--permission-mode", pm] if pm else []) + ["--settings", settings_path,
            "--debug", "hooks", "--debug-file", os.path.join(run.outdir, "debug.log")] + extra


def approve_permission(run, sess, since, label):
    """Wait for PermissionRequest; stay idle so Notification(permission_prompt)
    can fire (~6 s); then press 1 (= 'Yes', once). Never option 2, which
    would save an allow rule to .claude/settings.local.json."""
    i, ev = run.ep.wait("PermissionRequest", 90, since)
    if not ev:
        run.note(f"{label}: no PermissionRequest within 90 s")
        return since
    run.mark(f"{label}.permission_request", ev["recv_ts"])
    t_dialog = sess.first_match_ts(r"Do you want|Allow|proceed\?", ev["recv_ts"] - 5)
    if t_dialog:
        run.mark(f"{label}.permission_dialog_on_screen", t_dialog)
    j, n = run.ep.wait("Notification", 15, i, lambda b: b.get("notification_type") == "permission_prompt")
    if n:
        run.mark(f"{label}.notification_permission_prompt", n["recv_ts"])
    else:
        run.note(f"{label}: no permission_prompt Notification within 15 s of PermissionRequest")
    run.mark(f"{label}.approve_key")
    sess.key(b"1")
    return i + 1


# --------------------------------------------------------------------------
# Scenarios
# --------------------------------------------------------------------------
def scenario_main():
    a, b, proj_log, chained = make_dirs()
    card = "card-A"
    run = Run("main", card)
    sid = str(uuid.uuid4())
    save_state({"session_id": sid, "card": card, "dir_a": a, "dir_b": b})
    settings = write_settings(run.outdir, run.ep.port, card, run.token_file, chained)
    run.note("forged request: " + forged_request(run))
    prompt1 = ("Use the Bash tool to run exactly this one command: "
               "touch spike_marker.txt && cat does_not_exist.txt . "
               "After it runs, reply with the single word: done")
    argv = base_argv(run, settings, ["--session-id", sid, "--add-dir", b,
                                     "-n", f"switchyard spike {card}", prompt1])
    sess = PtySession(argv, a, run.env(), run.outdir)
    try:
        i, ev = run.ep.wait("SessionStart", 60)
        if not ev:
            run.note("no SessionStart in 60 s; screen tail: " + sess.text_since(0)[-600:])
            raise SystemExit
        run.mark("session_start", ev["recv_ts"])
        _, ev = run.ep.wait("UserPromptSubmit", 60)
        if ev:
            run.mark("prompt1.user_prompt_submit", ev["recv_ts"])
        nxt = approve_permission(run, sess, 0, "prompt1")
        _, ev = run.ep.wait("PostToolUseFailure", 60, nxt)
        if ev:
            run.mark("prompt1.post_tool_use_failure", ev["recv_ts"])
        _, ev = run.ep.wait("Stop", 90, nxt)
        if ev:
            run.mark("prompt1.stop", ev["recv_ts"])
        time.sleep(1.5)
        # Resize while idle at the prompt.
        run.mark("resize1"); sess.resize(30, 100); time.sleep(1.5)
        run.mark("resize2"); sess.resize(45, 140); time.sleep(1.5)
        # Prompt 2: read a file that lives only in the additional directory.
        n0 = run.ep.count()
        run.mark("prompt2.typed_start")
        sess.type(f"Read the file {b}/b.txt and reply with only its exact contents.")
        time.sleep(0.5)
        run.mark("prompt2.enter"); sess.key(b"\r")
        _, ev = run.ep.wait("UserPromptSubmit", 30, n0)
        if ev:
            run.mark("prompt2.user_prompt_submit", ev["recv_ts"])
        _, ev = run.ep.wait("Stop", 90, n0)
        if ev:
            run.mark("prompt2.stop", ev["recv_ts"])
            run.note("prompt2 last_assistant_message: " + str(ev["body"].get("last_assistant_message"))[:200])
        perm = [e for e in run.ep.events[n0:] if e["body"].get("hook_event_name") == "PermissionRequest"]
        run.note(f"prompt2 PermissionRequest count (expect 0 for --add-dir read): {len(perm)}")
        # Idle: wait for idle_prompt (~60 s after the turn, no typing).
        t_idle0 = now()
        _, ev = run.ep.wait("Notification", 80, n0, lambda b: b.get("notification_type") == "idle_prompt")
        if ev:
            run.mark("idle.notification_idle_prompt", ev["recv_ts"])
        run.marks["idle.output_while_idle"] = sess.output_gaps(t_idle0 + 2, now())
        # Clean exit.
        n0 = run.ep.count()
        sess.type("/exit"); time.sleep(0.8)
        run.mark("exit.enter"); sess.key(b"\r")
        _, ev = run.ep.wait("SessionEnd", 20, n0)
        if ev:
            run.mark("exit.session_end", ev["recv_ts"])
        sess.wait_exit(20)
        run.mark("exit.process_exit", getattr(sess, "exit_ts", None))
    finally:
        if sess.alive():
            run.note("still alive at teardown; sending SIGTERM")
            os.kill(sess.pid, signal.SIGTERM)
            sess.wait_exit(10)
        extra = {"session_id_assigned": sid, "dir_a": a, "dir_b": b,
                 "project_hook_log": open(proj_log).read() if os.path.exists(proj_log) else None,
                 "marker_file_created": os.path.exists(os.path.join(a, "spike_marker.txt")),
                 "chained_statusline_seen_on_screen": "SIMULATED-USER-STATUSLINE" in sess.text_since(0)}
        run.finish(sess, extra)


def scenario_resume(name="resume", prompt=None):
    st = load_state()
    sid, card, a = st["session_id"], st["card"], st["dir_a"]
    run = Run(name, card)
    settings = write_settings(run.outdir, run.ep.port, card, run.token_file, "echo SIMULATED-USER-STATUSLINE")
    prompt = prompt or ("What single word did you reply with at the end of your first answer in this "
                        "conversation? Then use the Bash tool to run exactly: sleep 30")
    argv = base_argv(run, settings, ["--resume", sid, prompt])
    sess = PtySession(argv, a, run.env(), run.outdir)
    try:
        i, ev = run.ep.wait("SessionStart", 60)
        if not ev:
            run.note("no SessionStart in 60 s; screen tail: " + sess.text_since(0)[-600:])
            raise SystemExit
        run.mark("session_start", ev["recv_ts"])
        run.note(f"resume SessionStart source={ev['body'].get('source')} "
                 f"session_id_matches={ev['body'].get('session_id') == sid}")
        # sleep 30 may or may not need permission; handle either.
        j, pre = run.ep.wait("PreToolUse", 90, 0, lambda b: b.get("tool_name") == "Bash")
        if pre:
            run.mark("pretooluse_bash", pre["recv_ts"])
        k, pr = run.ep.wait("PermissionRequest", 8, j or 0)
        if pr:
            approve_permission(run, sess, k, "sleep")
        time.sleep(4)
        # Interrupt the running tool with Esc.
        n0 = run.ep.count()
        run.mark("interrupt.esc"); sess.key(b"\x1b")
        wait_after = 75 if name == "interrupt" else 12
        _, ev = run.ep.wait("Notification", wait_after, n0,
                            lambda b: b.get("notification_type") == "idle_prompt")
        if ev:
            run.mark("interrupt.idle_prompt_after_esc", ev["recv_ts"])
        evs = [e["body"].get("hook_event_name") for e in run.ep.events[n0:]]
        run.note(f"events within {wait_after} s after Esc interrupt: {evs}")
        run.marks["output_while_tool_ran"] = sess.output_gaps(
            run.marks.get("sleep.approve_key", run.marks["interrupt.esc"] - 4), run.marks["interrupt.esc"])
        run.marks["output_after_interrupt"] = sess.output_gaps(run.marks["interrupt.esc"] + 2, now())
        run.marks["interrupt.screen_shows_interrupted"] = bool(sess.first_match_ts(r"[Ii]nterrupted", run.marks["interrupt.esc"]))
        # Exit with Ctrl-C twice.
        n0 = run.ep.count()
        run.mark("exit.ctrl_c"); sess.key(b"\x03"); time.sleep(0.4); sess.key(b"\x03")
        _, ev = run.ep.wait("SessionEnd", 20, n0)
        if ev:
            run.mark("exit.session_end", ev["recv_ts"])
        sess.wait_exit(20)
    finally:
        if sess.alive():
            run.note("still alive at teardown; sending SIGTERM")
            os.kill(sess.pid, signal.SIGTERM)
            sess.wait_exit(10)
        run.finish(sess, {"session_id_resumed": sid})


def scenario_failed():
    """No model calls: error exits and signals."""
    st = load_state()
    a = st.get("dir_a") or make_dirs()[0]
    results = {}
    # F1: resume an ID that does not exist.
    run = Run("failed-bad-resume", "card-F1")
    settings = write_settings(run.outdir, run.ep.port, run.card, run.token_file, "")
    sess = PtySession(base_argv(run, settings, ["--resume", str(uuid.uuid4())]), a, run.env(), run.outdir)
    results["bad_resume"] = sess.wait_exit(30)
    if results["bad_resume"] is None:
        run.note("bad resume did not exit in 30 s; screen: " + sess.text_since(0)[-400:])
        os.kill(sess.pid, signal.SIGTERM); sess.wait_exit(5)
    run.finish(sess)
    # F2: SIGTERM after SessionStart (no prompt => no model call).
    for sig, name in [(signal.SIGTERM, "sigterm"), (signal.SIGKILL, "sigkill"), (signal.SIGHUP, "sighup")]:
        run = Run(f"failed-{name}", f"card-{name}")
        settings = write_settings(run.outdir, run.ep.port, run.card, run.token_file, "")
        sess = PtySession(base_argv(run, settings, []), a, run.env(), run.outdir)
        _, ev = run.ep.wait("SessionStart", 60)
        if ev:
            run.mark("session_start", ev["recv_ts"])
        time.sleep(2)
        run.mark("signal_sent"); os.kill(sess.pid, sig)
        n0 = run.ep.count()
        _, ev = run.ep.wait("SessionEnd", 8, 0)
        if ev:
            run.mark("session_end", ev["recv_ts"])
        results[name] = sess.wait_exit(15)
        run.finish(sess)
    # F3: endpoint down. Session must still start and exit cleanly.
    run = Run("failed-endpoint-down", "card-down")
    settings = write_settings(run.outdir, run.ep.port, run.card, run.token_file, "")
    run.ep.close()  # nothing listens on that port any more
    sess = PtySession(base_argv(run, settings, []), a, run.env(), run.outdir)
    time.sleep(10)
    run.marks["prompt_box_visible"] = bool(sess.first_match_ts(r"for shortcuts|>|❯"))
    sess.type("/exit"); time.sleep(0.8); sess.key(b"\r")
    results["endpoint_down"] = sess.wait_exit(20)
    if results["endpoint_down"] is None:
        os.kill(sess.pid, signal.SIGTERM); sess.wait_exit(5)
    run.ep.close = lambda: None
    run.finish(sess, {"results": results})
    log(json.dumps(results))


def scenario_deny():
    """Resume, trigger a permission prompt, decline it with Esc at once
    (before the 6 s Notification), then watch which events follow."""
    st = load_state()
    sid, card, a = st["session_id"], st["card"], st["dir_a"]
    run = Run("deny", card)
    settings = write_settings(run.outdir, run.ep.port, card, run.token_file, "")
    argv = base_argv(run, settings, ["--resume", sid,
                                     "Use the Bash tool to run exactly: touch denied_marker.txt"])
    sess = PtySession(argv, a, run.env(), run.outdir)
    try:
        run.ep.wait("SessionStart", 60)
        i, ev = run.ep.wait("PermissionRequest", 90)
        if not ev:
            run.note("no PermissionRequest")
            raise SystemExit
        run.mark("permission_request", ev["recv_ts"])
        time.sleep(1.0)
        n0 = run.ep.count()
        run.mark("deny.esc"); sess.key(b"\x1b")
        _, ev = run.ep.wait("Notification", 75, n0, lambda b: b.get("notification_type") == "idle_prompt")
        if ev:
            run.mark("deny.idle_prompt", ev["recv_ts"])
        run.note("events after Esc on permission dialog: " + str(
            [(e["body"].get("hook_event_name"), round(e["recv_ts"] - run.marks["deny.esc"], 3))
             for e in run.ep.events[n0:]]))
        run.marks["screen_after_deny"] = sess.text_since(run.marks["deny.esc"])[:400]
        run.marks["output_after_deny"] = sess.output_gaps(run.marks["deny.esc"] + 2, now())
        sess.type("/exit"); time.sleep(0.8); sess.key(b"\r")
        sess.wait_exit(20)
    finally:
        if sess.alive():
            os.kill(sess.pid, signal.SIGTERM); sess.wait_exit(10)
        run.finish(sess, {"marker_created": os.path.exists(os.path.join(a, "denied_marker.txt"))})


def scenario_resume_adddir():
    """Recheck on 2.1.326: resume WITH --add-dir and WITHOUT --model. Does the
    re-passed additional directory work, and which model does a resume use
    when none is passed? One trivial Read of a file in repo-b, then /exit."""
    st = load_state()
    sid, card, a, b = st["session_id"], st["card"], st["dir_a"], st["dir_b"]
    run = Run("resume-adddir", card)
    settings = write_settings(run.outdir, run.ep.port, card, run.token_file, "")
    argv = base_argv(run, settings, ["--resume", sid, "--add-dir", b, "-n", f"switchyard spike {card}",
                                     f"Read the file {b}/b.txt and reply with only its exact contents."],
                     model=False)
    sess = PtySession(argv, a, run.env(), run.outdir)
    try:
        _, ev = run.ep.wait("SessionStart", 60)
        if not ev:
            run.note("no SessionStart in 60 s; screen tail: " + sess.text_since(0)[-600:])
            raise SystemExit
        run.mark("session_start", ev["recv_ts"])
        run.note(f"SessionStart source={ev['body'].get('source')} model={ev['body'].get('model')}")
        _, ev = run.ep.wait("Stop", 90)
        if ev:
            run.mark("stop", ev["recv_ts"])
            run.note("last_assistant_message: " + str(ev["body"].get("last_assistant_message"))[:200])
        perm = [e for e in run.ep.events if e["body"].get("hook_event_name") == "PermissionRequest"]
        run.note(f"PermissionRequest count (expect 0 if --add-dir works on resume): {len(perm)}")
        if perm:
            run.note("declining the permission prompt with Esc")
            sess.key(b"\x1b"); time.sleep(2)
        time.sleep(1.5)
        sess.type("/exit"); time.sleep(0.8); sess.key(b"\r")
        sess.wait_exit(20)
    finally:
        if sess.alive():
            os.kill(sess.pid, signal.SIGTERM); sess.wait_exit(10)
        run.finish(sess, {"session_id_resumed": sid, "argv_has_model": False})


def scenario_resize():
    """No model call. Resize the PTY twice and measure the redraw: the
    longest run of box-drawing rule characters after each resize should
    match the new column count."""
    st = load_state()
    a = st.get("dir_a") or make_dirs()[0]
    run = Run("resize", "card-R")
    settings = write_settings(run.outdir, run.ep.port, run.card, run.token_file, "")
    sess = PtySession(base_argv(run, settings, []), a, run.env(), run.outdir, rows=40, cols=120)
    run.ep.wait("SessionStart", 60)
    time.sleep(2)
    res = {}
    for rows, cols in [(30, 100), (45, 140), (24, 80)]:
        t0 = now()
        sess.resize(rows, cols)
        time.sleep(1.5)
        txt = sess.text_since(t0)
        runs = [len(m) for m in re.findall("─+", txt)]
        first = sess.first_match_ts(".", t0)
        res[f"{rows}x{cols}"] = {"longest_rule": max(runs) if runs else 0,
                                 "first_output_after_ms": round((first - t0) * 1000) if first else None}
    run.marks["resize"] = res
    sess.type("/exit"); time.sleep(0.8); sess.key(b"\r")
    sess.wait_exit(20)
    run.finish(sess)
    log(json.dumps(res))


def scenario_trust():
    """Fresh directory outside any repository: observe the trust dialog,
    then decline (Esc) so nothing is written to the user's trust list."""
    d = tempfile.mkdtemp(prefix="switchyard-spike-trust-")
    run = Run("trust", "card-T")
    settings = write_settings(run.outdir, run.ep.port, run.card, run.token_file, "")
    sess = PtySession(base_argv(run, settings, []), d, run.env(), run.outdir)
    time.sleep(8)
    screen = sess.text_since(0)
    run.marks["trust_dialog_seen"] = bool(re.search(r"trust", screen, re.I))
    run.marks["events_before_trust_answer"] = [e["body"].get("hook_event_name") for e in run.ep.events]
    run.mark("esc"); sess.key(b"\x1b")
    st = sess.wait_exit(15)
    if st is None:
        run.note("Esc did not exit; sending Ctrl-C")
        sess.key(b"\x03"); time.sleep(0.5); sess.key(b"\x03")
        sess.wait_exit(10)
    if sess.alive():
        os.kill(sess.pid, signal.SIGTERM); sess.wait_exit(5)
    run.finish(sess, {"dir": d})


if __name__ == "__main__":
    which = sys.argv[1] if len(sys.argv) > 1 else "main"
    # `interrupt`: second resume whose tool really runs for ~20 s, so Esc
    # lands while the tool is executing (Bash rejects a standalone `sleep`).
    interrupt = lambda: scenario_resume(
        "interrupt", "Use the Bash tool, in the foreground, to run exactly: ping -c 20 127.0.0.1")
    {"main": scenario_main, "resume": scenario_resume, "interrupt": interrupt,
     "resume-adddir": scenario_resume_adddir, "resize": scenario_resize, "deny": scenario_deny,
     "failed": scenario_failed, "trust": scenario_trust}[which]()
