//! THROWAWAY SPIKE CODE for Switchyard Phase 0. Not feature code: nothing in
//! `core/` may import or copy it.
//!
//! Proves what `portable-pty` 0.9.0 does on this machine:
//!
//! - `pty-smoke shell`  : plain commands only, no `claude`, no subscription use.
//! - `pty-smoke claude` : one launch of the real `claude` with no prompt (no
//!   model call): TUI renders, resize redraws, `/exit` gives code 0.
//!
//! Raw terminal bytes go to `spike/work/pty-smoke/`. Results are printed as
//! `RESULT <name>: <value>` lines.

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Child environment allowlist, the same one the Python harness used.
const ENV_ALLOW: &[&str] = &["HOME", "USER", "LOGNAME", "PATH", "SHELL", "LANG", "TMPDIR"];

fn spike_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn work_dir() -> PathBuf {
    let d = spike_dir().join("work").join("pty-smoke");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn result(name: &str, value: impl std::fmt::Display) {
    println!("RESULT {name}: {value}");
}

/// Captured output, shared with the reader thread.
#[derive(Default)]
struct Capture {
    bytes: Vec<u8>,
    chunks: Vec<(Instant, usize)>,
    eof_at: Option<Instant>,
}

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Option<Box<dyn Write + Send>>,
    child: Box<dyn Child + Send + Sync>,
    cap: Arc<Mutex<Capture>>,
    pid: i32,
    spawned: Instant,
    answer_queries: bool,
}

fn allowlisted(cmd: &mut CommandBuilder, card: &str) {
    // CommandBuilder::new copies the WHOLE parent environment (get_base_env).
    // Clear it, then add the allowlist.
    cmd.env_clear();
    for (k, v) in std::env::vars() {
        if ENV_ALLOW.contains(&k.as_str()) || k.starts_with("LC_") {
            cmd.env(k, v);
        }
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("SWITCHYARD_CARD_ID", card);
}

fn spawn(argv: &[&str], cwd: &Path, rows: u16, cols: u16, answer_queries: bool) -> Res<Session> {
    let pair = native_pty_system().openpty(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })?;
    let mut cmd = CommandBuilder::new(argv[0]);
    cmd.args(&argv[1..]);
    cmd.cwd(cwd);
    allowlisted(&mut cmd, "card-pty");
    let spawned = Instant::now();
    let child = pair.slave.spawn_command(cmd)?;
    // Drop our copy of the slave, or the reader never sees EOF after the
    // child exits (checked in `reader_eof`).
    drop(pair.slave);
    let pid = child.process_id().unwrap() as i32;
    let mut reader = pair.master.try_clone_reader()?;
    let writer = pair.master.take_writer()?;
    let cap = Arc::new(Mutex::new(Capture::default()));
    let cap2 = cap.clone();
    thread::spawn(move || {
        let mut buf = [0u8; 65536];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => {
                    cap2.lock().unwrap().eof_at = Some(Instant::now());
                    break;
                }
                Ok(n) => {
                    let mut c = cap2.lock().unwrap();
                    c.bytes.extend_from_slice(&buf[..n]);
                    c.chunks.push((Instant::now(), n));
                }
            }
        }
    });
    Ok(Session {
        master: pair.master,
        writer: Some(writer),
        child,
        cap,
        pid,
        spawned,
        answer_queries,
    })
}

impl Session {
    fn write(&mut self, b: &[u8]) {
        let w = self.writer.as_mut().unwrap();
        w.write_all(b).unwrap();
        w.flush().unwrap();
    }

    fn len(&self) -> usize {
        self.cap.lock().unwrap().bytes.len()
    }

    fn text_from(&self, off: usize) -> String {
        let c = self.cap.lock().unwrap();
        strip_ansi(&c.bytes[off.min(c.bytes.len())..])
    }

    /// Poll until `pred(text since off)` or timeout. Answers DA1 and cursor
    /// position queries the way a real terminal (xterm.js) would.
    fn wait_for(&mut self, off: usize, timeout: Duration, pred: impl Fn(&str) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        let mut answered = 0usize;
        while Instant::now() < deadline {
            if self.answer_queries {
                let raw = { self.cap.lock().unwrap().bytes.clone() };
                let mut i = answered;
                while i + 3 <= raw.len() {
                    if &raw[i..i + 3] == b"\x1b[c" {
                        self.write(b"\x1b[?1;2c");
                    } else if i + 4 <= raw.len() && &raw[i..i + 4] == b"\x1b[6n" {
                        self.write(b"\x1b[1;1R");
                    }
                    i += 1;
                }
                answered = raw.len().saturating_sub(3);
            }
            if pred(&self.text_from(off)) {
                return true;
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn wait_exit(&mut self, timeout: Duration) -> Option<portable_pty::ExitStatus> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Ok(Some(st)) = self.child.try_wait() {
                return Some(st);
            }
            thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn save(&self, name: &str) {
        let c = self.cap.lock().unwrap();
        std::fs::write(work_dir().join(format!("{name}.raw")), &c.bytes).unwrap();
    }
}

fn fmt_status(st: &Option<portable_pty::ExitStatus>) -> String {
    match st {
        None => "still running (timeout)".into(),
        Some(s) => format!(
            "exit_code()={} signal()={:?} success()={} Display=\"{}\"",
            s.exit_code(),
            s.signal(),
            s.success(),
            s
        ),
    }
}

/// Minimal escape-sequence stripper: CSI, OSC, two-byte ESC, C0 controls.
fn strip_ansi(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            match it.next() {
                Some('[') => {
                    while let Some(&n) = it.peek() {
                        it.next();
                        if ('\x40'..='\x7e').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(n) = it.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' {
                            it.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c == '\n' || c == '\r' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

fn longest_rule(t: &str) -> usize {
    let mut best = 0;
    let mut cur = 0;
    for c in t.chars() {
        if c == '─' {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

// ---------------------------------------------------------------------------
// Plain-shell checks (no claude)
// ---------------------------------------------------------------------------
fn shell() -> Res<()> {
    let cwd = work_dir().join("cwd-test");
    std::fs::create_dir_all(&cwd)?;
    let home = std::env::var("HOME")?;

    // 1. cwd + allowlisted environment.
    let mut s = spawn(
        &[
            "/bin/sh",
            "-c",
            "pwd -P; env | cut -d= -f1 | sort | tr '\\n' ' '; echo; echo END",
        ],
        &cwd,
        24,
        80,
        false,
    )?;
    let st = s.wait_exit(Duration::from_secs(5));
    s.wait_for(0, Duration::from_secs(2), |t| t.contains("END"));
    let out = s.text_from(0);
    let mut lines = out.lines().map(str::trim);
    let pwd = lines.next().unwrap_or("");
    let keys: BTreeSet<&str> = lines.next().unwrap_or("").split_whitespace().collect();
    result(
        "cwd.matches_requested",
        pwd == cwd.canonicalize()?.to_str().unwrap(),
    );
    result("env.child_keys", format!("{keys:?}"));
    result("env.cwd_status", fmt_status(&st));
    s.save("env");

    // 2. A cwd that does not exist: the crate silently falls back to $HOME.
    let mut s = spawn(
        &["/bin/sh", "-c", "pwd -P; echo END"],
        &cwd.join("does-not-exist"),
        24,
        80,
        false,
    )?;
    s.wait_exit(Duration::from_secs(5));
    s.wait_for(0, Duration::from_secs(2), |t| t.contains("END"));
    let p = s
        .text_from(0)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let home_real = Path::new(&home).canonicalize()?;
    result(
        "cwd.missing_dir_runs_in",
        if Path::new(&p) == home_real {
            "HOME (silent fallback)".to_string()
        } else {
            "other".to_string()
        },
    );

    // 3. Keystrokes.
    let mut s = spawn(
        &["/bin/sh", "-c", "IFS= read -r line; echo \"got:$line\""],
        &cwd,
        24,
        80,
        false,
    )?;
    thread::sleep(Duration::from_millis(200));
    s.write(b"hello pty\r");
    let ok = s.wait_for(0, Duration::from_secs(3), |t| t.contains("got:hello pty"));
    result("keystrokes.echoed", ok);
    result(
        "keystrokes.status",
        fmt_status(&s.wait_exit(Duration::from_secs(3))),
    );

    // 4. Resize: the child sees the new size (SIGWINCH + stty size).
    let mut s = spawn(
        &[
            "/bin/sh",
            "-c",
            "stty size; trap 'stty size' WINCH; while :; do sleep 0.05; done",
        ],
        &cwd,
        24,
        80,
        false,
    )?;
    let initial = s.wait_for(0, Duration::from_secs(3), |t| t.contains("24 80"));
    let off = s.len();
    let t0 = Instant::now();
    s.master.resize(PtySize {
        rows: 30,
        cols: 100,
        pixel_width: 0,
        pixel_height: 0,
    })?;
    let seen = s.wait_for(off, Duration::from_secs(3), |t| t.contains("30 100"));
    result("resize.initial_24x80_seen", initial);
    result(
        "resize.child_sees_30x100",
        format!("{seen} after {} ms", t0.elapsed().as_millis()),
    );
    result("resize.get_size", format!("{:?}", s.master.get_size()?));
    unsafe { libc::kill(-s.pid, libc::SIGKILL) };
    s.wait_exit(Duration::from_secs(3));

    // 5. Exit codes.
    for code in ["0", "3"] {
        let mut s = spawn(
            &["/bin/sh", "-c", &format!("exit {code}")],
            &cwd,
            24,
            80,
            false,
        )?;
        result(
            &format!("exit.sh_exit_{code}"),
            fmt_status(&s.wait_exit(Duration::from_secs(5))),
        );
    }

    // 6. Signals delivered by us with libc::kill(pid).
    for (name, sig) in [
        ("SIGTERM", libc::SIGTERM),
        ("SIGKILL", libc::SIGKILL),
        ("SIGHUP", libc::SIGHUP),
        ("SIGINT", libc::SIGINT),
    ] {
        let mut s = spawn(&["/bin/sleep", "30"], &cwd, 24, 80, false)?;
        thread::sleep(Duration::from_millis(200));
        unsafe { libc::kill(s.pid, sig) };
        result(
            &format!("signal.{name}"),
            fmt_status(&s.wait_exit(Duration::from_secs(5))),
        );
    }
    // A shell that traps SIGTERM and exits 143 itself (what the CLI did under
    // Python pty): an ordinary exit code, not a signal.
    let mut s = spawn(
        &[
            "/bin/sh",
            "-c",
            "trap 'exit 143' TERM; while :; do sleep 0.05; done",
        ],
        &cwd,
        24,
        80,
        false,
    )?;
    thread::sleep(Duration::from_millis(300));
    unsafe { libc::kill(s.pid, libc::SIGTERM) };
    result(
        "signal.SIGTERM_trapped_exit_143",
        fmt_status(&s.wait_exit(Duration::from_secs(5))),
    );

    // 7. ChildKiller::kill(): SIGHUP to the pid, ~250 ms grace, then SIGKILL.
    let mut s = spawn(&["/bin/sleep", "30"], &cwd, 24, 80, false)?;
    thread::sleep(Duration::from_millis(200));
    let t0 = Instant::now();
    s.child.kill()?;
    result(
        "kill.plain_child",
        format!(
            "{} in {} ms",
            fmt_status(&s.wait_exit(Duration::from_secs(5))),
            t0.elapsed().as_millis()
        ),
    );
    let mut s = spawn(
        &["/bin/sh", "-c", "trap '' HUP; while :; do sleep 0.05; done"],
        &cwd,
        24,
        80,
        false,
    )?;
    thread::sleep(Duration::from_millis(300));
    let t0 = Instant::now();
    s.child.kill()?;
    result(
        "kill.child_ignoring_SIGHUP",
        format!(
            "{} in {} ms",
            fmt_status(&s.wait_exit(Duration::from_secs(5))),
            t0.elapsed().as_millis()
        ),
    );

    // 8. Process group. The crate calls setsid() in the child, so the child
    // is a session and process-group leader (pgid == pid). Grandchildren
    // started by a non-interactive shell stay in that group.
    let mut s = spawn(
        &[
            "/bin/sh",
            "-c",
            "sleep 300 & echo \"GC1=$!\"; sleep 300 & echo \"GC2=$!\"; wait",
        ],
        &cwd,
        24,
        80,
        false,
    )?;
    s.wait_for(0, Duration::from_secs(3), |t| t.contains("GC2="));
    let txt = s.text_from(0);
    let gcs: Vec<i32> = txt
        .lines()
        .filter_map(|l| l.trim().split('=').nth(1)?.parse().ok())
        .collect();
    let pgid = unsafe { libc::getpgid(s.pid) };
    let sid = unsafe { libc::getsid(s.pid) };
    result("pgroup.child_pgid_eq_pid", pgid == s.pid);
    result("pgroup.child_sid_eq_pid", sid == s.pid);
    result(
        "pgroup.grandchildren_in_group",
        gcs.iter().all(|g| unsafe { libc::getpgid(*g) } == s.pid),
    );
    result(
        "pgroup.tcgetpgrp(master)",
        format!(
            "{:?} (child pid {})",
            s.master.process_group_leader(),
            s.pid
        ),
    );
    s.child.kill()?; // pid only
    let st = s.wait_exit(Duration::from_secs(5));
    thread::sleep(Duration::from_millis(200));
    result("pgroup.after_child_kill_status", fmt_status(&st));
    result(
        "pgroup.grandchildren_alive_after_child_kill",
        format!("{:?}", gcs.iter().map(|g| alive(*g)).collect::<Vec<_>>()),
    );
    unsafe { libc::kill(-pgid, libc::SIGKILL) };
    thread::sleep(Duration::from_millis(200));
    result(
        "pgroup.grandchildren_alive_after_killpg",
        format!("{:?}", gcs.iter().map(|g| alive(*g)).collect::<Vec<_>>()),
    );
    // Belt and braces: never leave a sleep 300 behind.
    for g in &gcs {
        unsafe { libc::kill(*g, libc::SIGKILL) };
    }

    // 8b. Grandchildren that ignore SIGHUP (nohup) or leave the group
    // (setpgid). The kernel HUPs the terminal's foreground group when the
    // session leader dies; that is what killed the grandchildren above.
    let mut s = spawn(
        &[
            "/bin/sh",
            "-c",
            "nohup sleep 300 >/dev/null 2>&1 & echo \"GC1=$!\"; \
         python3 -c 'import os,time; os.setpgid(0,0); time.sleep(300)' & echo \"GC2=$!\"; wait",
        ],
        &cwd,
        24,
        80,
        false,
    )?;
    s.wait_for(0, Duration::from_secs(3), |t| t.contains("GC2="));
    thread::sleep(Duration::from_millis(300));
    let gcs: Vec<i32> = s
        .text_from(0)
        .lines()
        .filter_map(|l| l.trim().split('=').nth(1)?.parse().ok())
        .collect();
    let pgid = s.pid;
    result(
        "pgroup2.grandchild_pgids",
        format!(
            "{:?} (child pgid {pgid})",
            gcs.iter()
                .map(|g| unsafe { libc::getpgid(*g) })
                .collect::<Vec<_>>()
        ),
    );
    unsafe { libc::kill(s.pid, libc::SIGKILL) };
    s.wait_exit(Duration::from_secs(5));
    thread::sleep(Duration::from_millis(200));
    result(
        "pgroup2.alive_after_SIGKILL_child [nohup, setpgid]",
        format!("{:?}", gcs.iter().map(|g| alive(*g)).collect::<Vec<_>>()),
    );
    unsafe { libc::kill(-pgid, libc::SIGKILL) };
    thread::sleep(Duration::from_millis(200));
    result(
        "pgroup2.alive_after_killpg [nohup, setpgid]",
        format!("{:?}", gcs.iter().map(|g| alive(*g)).collect::<Vec<_>>()),
    );
    for g in &gcs {
        unsafe { libc::kill(*g, libc::SIGKILL) };
    }
    thread::sleep(Duration::from_millis(100));
    result(
        "pgroup2.alive_after_kill_each_pid",
        format!("{:?}", gcs.iter().map(|g| alive(*g)).collect::<Vec<_>>()),
    );

    // 8c. The signal number is recoverable by downcasting to std's Child,
    // which caches the reaped status.
    let mut s = spawn(&["/bin/sleep", "30"], &cwd, 24, 80, false)?;
    thread::sleep(Duration::from_millis(200));
    unsafe { libc::kill(s.pid, libc::SIGTERM) };
    let st = s.wait_exit(Duration::from_secs(5));
    let dyn_child: &mut dyn Child = &mut *s.child;
    let std_sig = dyn_child
        .downcast_mut::<std::process::Child>()
        .and_then(|c| {
            use std::os::unix::process::ExitStatusExt;
            c.try_wait().ok().flatten().map(|x| (x.code(), x.signal()))
        });
    result(
        "signal.downcast_std_child",
        format!(
            "portable: {} | std (code, signal): {:?}",
            fmt_status(&st),
            std_sig
        ),
    );

    // 9. Dropping the writer types "\n" + VEOF (Ctrl-D) into the child.
    let mut s = spawn(&["/bin/cat"], &cwd, 24, 80, false)?;
    thread::sleep(Duration::from_millis(200));
    drop(s.writer.take());
    result(
        "writer_drop.cat_exits",
        fmt_status(&s.wait_exit(Duration::from_secs(3))),
    );

    // 10. Reader EOF after exit, with our slave handle dropped.
    let mut s = spawn(&["/bin/sh", "-c", "echo bye"], &cwd, 24, 80, false)?;
    s.wait_exit(Duration::from_secs(3));
    let t_exit = Instant::now();
    let mut eof = None;
    for _ in 0..100 {
        if let Some(t) = s.cap.lock().unwrap().eof_at {
            eof = Some(t);
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    result(
        "reader_eof.after_exit",
        match eof {
            Some(t) => format!(
                "EOF within {} ms of exit",
                t.saturating_duration_since(t_exit).as_millis()
            ),
            None => "no EOF within 2 s".into(),
        },
    );
    let _ = s.spawned;
    Ok(())
}

// ---------------------------------------------------------------------------
// One launch of the real claude, no prompt, no model call.
// ---------------------------------------------------------------------------
fn claude() -> Res<()> {
    // Inside this repository, which the owner already trusts: no trust dialog.
    let cwd = spike_dir()
        .join("work")
        .join("2.1.326")
        .join("dirs")
        .join("repo-a");
    if !cwd.is_dir() {
        return Err(
            "run the 2.1.326 main scenario first (needs spike/work/2.1.326/dirs/repo-a)".into(),
        );
    }
    let mut s = spawn(&["claude"], &cwd, 40, 120, true)?;
    let t0 = Instant::now();
    let ready = s.wait_for(0, Duration::from_secs(30), |t| {
        t.contains("for shortcuts") || longest_rule(t) >= 120
    });
    result(
        "claude.tui_rendered",
        format!("{ready} after {} ms", t0.elapsed().as_millis()),
    );
    thread::sleep(Duration::from_millis(2000));
    result("claude.initial_longest_rule", longest_rule(&s.text_from(0)));
    let raw = { s.cap.lock().unwrap().bytes.clone() };
    let q = |needle: &[u8]| raw.windows(needle.len()).filter(|w| *w == needle).count();
    result(
        "claude.queries",
        format!(
            "DA1={} DSR6n={} kitty?u={} XTVERSION={}",
            q(b"\x1b[c"),
            q(b"\x1b[6n"),
            q(b"\x1b[?u"),
            q(b"\x1b[>0q")
        ),
    );
    for (rows, cols) in [(30u16, 100u16), (45, 140), (24, 80)] {
        let off = s.len();
        let t = Instant::now();
        s.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        s.wait_for(off, Duration::from_millis(1500), |_| false);
        let first = {
            let c = s.cap.lock().unwrap();
            c.chunks
                .iter()
                .find(|(ts, _)| *ts >= t)
                .map(|(ts, _)| ts.duration_since(t).as_millis())
        };
        result(
            &format!("claude.resize_{rows}x{cols}"),
            format!(
                "longest_rule={} first_output_after_ms={:?}",
                longest_rule(&s.text_from(off)),
                first
            ),
        );
    }
    for ch in "/exit".chars() {
        s.write(ch.to_string().as_bytes());
        thread::sleep(Duration::from_millis(30));
    }
    thread::sleep(Duration::from_millis(800));
    let t = Instant::now();
    s.write(b"\r");
    let st = s.wait_exit(Duration::from_secs(20));
    result(
        "claude.exit_after_/exit",
        format!("{} in {} ms", fmt_status(&st), t.elapsed().as_millis()),
    );
    if st.is_none() {
        unsafe { libc::kill(-s.pid, libc::SIGTERM) };
        s.wait_exit(Duration::from_secs(5));
    }
    s.save("claude");
    std::fs::write(work_dir().join("claude-screen.txt"), s.text_from(0))?;
    Ok(())
}

fn main() -> Res<()> {
    match std::env::args().nth(1).as_deref() {
        Some("shell") => shell(),
        Some("claude") => claude(),
        _ => Err("usage: pty-smoke shell|claude".into()),
    }
}
