//! Real pseudo-terminal tests against plain shell commands (no agent, no `claude`).
//! macOS and Linux only; the Windows ConPTY path is not exercised (`adapter.md` section 9).
//!
//! Synchronisation is by output markers and process exit, never by sleeping: every wait is
//! a blocking receive with a generous deadline that only matters when something is broken.
#![cfg(unix)]

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use switchyard_platform::PlatformError;
use switchyard_platform::process::{ExitInfo, terminate};
use switchyard_platform::pty::{PtySession, PtySize, PtySpawnSpec, spawn};

const DEADLINE: Duration = Duration::from_secs(60);

fn os(s: &str) -> OsString {
    OsString::from(s)
}

fn base_env() -> Vec<(OsString, OsString)> {
    vec![(os("PATH"), os("/usr/bin:/bin")), (os("TERM"), os("xterm"))]
}

fn spec(program: &str, args: &[&str], cwd: &Path) -> PtySpawnSpec {
    PtySpawnSpec {
        program: program.into(),
        args: args.iter().map(|a| os(a)).collect(),
        env: base_env(),
        cwd: cwd.to_path_buf(),
        size: PtySize { cols: 80, rows: 24 },
    }
}

/// The terminal output, read on its own thread as the session manager will.
struct Output {
    rx: Receiver<Vec<u8>>,
    seen: Vec<u8>,
    eof: bool,
}

impl Output {
    fn attach(session: &PtySession) -> Output {
        let mut reader = session.take_reader().expect("reader");
        assert!(
            session.take_reader().is_none(),
            "the reader can be taken once"
        );
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Output {
            rx,
            seen: Vec::new(),
            eof: false,
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.seen).into_owned()
    }

    /// Reads until `done(text so far)`; panics with the output if the deadline passes or the
    /// stream ends first.
    fn until(&mut self, done: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if done(&self.text()) {
                return self.text();
            }
            assert!(
                !self.eof,
                "stream ended before the marker; output: {:?}",
                self.text()
            );
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(remaining) {
                Ok(chunk) => self.seen.extend(chunk),
                Err(mpsc::RecvTimeoutError::Disconnected) => self.eof = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    panic!("timed out; output so far: {:?}", self.text())
                }
            }
        }
    }

    fn until_eof(&mut self) -> String {
        let deadline = Instant::now() + DEADLINE;
        while !self.eof {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(remaining) {
                Ok(chunk) => self.seen.extend(chunk),
                Err(mpsc::RecvTimeoutError::Disconnected) => self.eof = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    panic!("no EOF; output so far: {:?}", self.text())
                }
            }
        }
        self.text()
    }
}

fn group_gone(pgid: u32) -> bool {
    // SAFETY: signal 0 only probes.
    let rc = unsafe { libc::killpg(pgid as libc::pid_t, 0) };
    rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

fn pid_gone(pid: i32) -> bool {
    // SAFETY: signal 0 only probes.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[test]
fn rule_1_environment_is_cleared_and_only_the_spec_is_passed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = spec("/bin/sh", &["-c", "env; echo END"], tmp.path());
    s.env.push((os("ONLY_THIS"), os("value-1")));
    let session = spawn(s).unwrap();
    let mut out = Output::attach(&session);
    let text = out.until(|t| t.contains("END"));
    assert!(text.contains("ONLY_THIS=value-1"), "{text:?}");
    assert!(text.contains("PATH=/usr/bin:/bin"), "{text:?}");
    // This process has HOME (and CARGO_*, and more); none of it may reach the child.
    for leaked in ["HOME=", "USER=", "CARGO", "RUST", "SSH_", "LOGNAME="] {
        assert!(
            !text.lines().any(|l| l.trim_start().starts_with(leaked)),
            "{leaked} leaked: {text:?}"
        );
    }
}

#[test]
fn rule_2_missing_or_non_directory_cwd_is_refused_not_replaced_by_home() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("nope");
    assert!(matches!(
        spawn(spec("/bin/sh", &["-c", "pwd"], &missing)),
        Err(PlatformError::DirectoryNotFound)
    ));
    let file = tmp.path().join("file");
    std::fs::write(&file, b"x").unwrap();
    assert!(matches!(
        spawn(spec("/bin/sh", &["-c", "pwd"], &file)),
        Err(PlatformError::DirectoryNotFound)
    ));
}

#[test]
fn the_child_runs_in_the_requested_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let session = spawn(spec("/bin/sh", &["-c", "pwd -P; echo END"], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    let text = out.until(|t| t.contains("END"));
    let real = std::fs::canonicalize(tmp.path()).unwrap();
    assert!(text.contains(real.to_str().unwrap()), "{text:?}");
}

#[test]
fn a_missing_program_is_reported_as_such() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("no-such-program");
    let result = spawn(spec(missing.to_str().unwrap(), &[], tmp.path()));
    assert!(matches!(result, Err(PlatformError::ProgramNotFound)));
}

#[test]
fn rule_3_the_writer_lives_as_long_as_the_session() {
    let tmp = tempfile::tempdir().unwrap();
    let session = spawn(spec("/bin/cat", &[], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    session.write_all(b"hi\n").unwrap();
    // The terminal echoes the line, then cat prints it: two copies.
    out.until(|t| t.matches("hi").count() >= 2);
    // A dropped writer would have typed "\n" + Ctrl-D by now and ended cat.
    assert_eq!(session.try_wait(), None);
    session.write_all(&[0x04]).unwrap(); // Ctrl-D at the start of a line: EOF
    let exit = session.wait();
    assert_eq!(
        exit,
        ExitInfo {
            code: Some(0),
            signal: None
        }
    );
}

#[test]
fn rule_4_the_reader_sees_eof_after_the_child_exits() {
    let tmp = tempfile::tempdir().unwrap();
    let session = spawn(spec("/bin/sh", &["-c", "echo bye"], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    let text = out.until_eof();
    assert!(text.contains("bye"), "{text:?}");
    assert_eq!(
        session.wait(),
        ExitInfo {
            code: Some(0),
            signal: None
        }
    );
}

#[test]
fn rule_5_exit_codes_are_codes() {
    let tmp = tempfile::tempdir().unwrap();
    for code in [0, 3, 143, 255] {
        let session = spawn(spec(
            "/bin/sh",
            &["-c", &format!("exit {code}")],
            tmp.path(),
        ))
        .unwrap();
        assert_eq!(
            session.wait(),
            ExitInfo {
                code: Some(code),
                signal: None
            },
            "exit {code}"
        );
        // Waiting again returns the same answer.
        assert_eq!(
            session.try_wait(),
            Some(ExitInfo {
                code: Some(code),
                signal: None
            })
        );
    }
}

#[test]
fn rule_5_a_signalled_child_reports_the_signal_not_a_code() {
    let tmp = tempfile::tempdir().unwrap();
    for signal in [libc::SIGTERM, libc::SIGKILL, libc::SIGHUP, libc::SIGINT] {
        let session = spawn(spec("/bin/sleep", &["300"], tmp.path())).unwrap();
        // SAFETY: signals our own child; a signal sent before exec has the same default
        // effect, so no readiness marker is needed.
        unsafe { libc::kill(session.pid() as libc::pid_t, signal) };
        assert_eq!(
            session.wait(),
            ExitInfo {
                code: None,
                signal: Some(signal)
            },
            "signal {signal}"
        );
    }
}

#[test]
fn rule_5_a_shell_that_traps_term_and_exits_143_is_a_code() {
    let tmp = tempfile::tempdir().unwrap();
    let script = "trap 'exit 143' TERM; echo ready; while :; do sleep 1; done";
    let session = spawn(spec("/bin/sh", &["-c", script], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    out.until(|t| t.contains("ready"));
    unsafe { libc::kill(session.pid() as libc::pid_t, libc::SIGTERM) };
    assert_eq!(
        session.wait(),
        ExitInfo {
            code: Some(143),
            signal: None
        }
    );
}

#[test]
fn the_child_leads_its_own_session_and_process_group() {
    let tmp = tempfile::tempdir().unwrap();
    let session = spawn(spec("/bin/sleep", &["300"], tmp.path())).unwrap();
    let pid = session.pid() as libc::pid_t;
    assert_eq!(session.process_group(), Some(session.pid()));
    // SAFETY: queries on our own child.
    assert_eq!(unsafe { libc::getpgid(pid) }, pid);
    assert_eq!(unsafe { libc::getsid(pid) }, pid);
    terminate(&session, Duration::from_secs(5)).unwrap();
}

#[test]
fn resize_reaches_the_child() {
    let tmp = tempfile::tempdir().unwrap();
    // The marker comes after the trap is installed: a SIGWINCH sent earlier is lost.
    let script = "stty size; trap 'stty size' WINCH; echo ready; while :; do sleep 0.05; done";
    let session = spawn(spec("/bin/sh", &["-c", script], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    out.until(|t| t.contains("24 80") && t.contains("ready"));
    assert_eq!(session.size(), PtySize { cols: 80, rows: 24 });

    let seen = out.text().len();
    session
        .resize(PtySize {
            cols: 100,
            rows: 30,
        })
        .unwrap();
    out.until(|t| t[seen..].contains("30 100"));
    assert_eq!(
        session.size(),
        PtySize {
            cols: 100,
            rows: 30
        }
    );

    assert!(matches!(
        session.resize(PtySize { cols: 0, rows: 30 }),
        Err(PlatformError::InvalidArgument(_))
    ));
    terminate(&session, Duration::from_secs(5)).unwrap();
}

#[test]
fn rule_6_terminate_takes_the_whole_group_including_a_grandchild() {
    let tmp = tempfile::tempdir().unwrap();
    let script = "sleep 300 & echo GC=$!; wait";
    let session = spawn(spec("/bin/sh", &["-c", script], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    let text = out.until(|t| t.contains("GC=") && t.contains('\n'));
    let grandchild: i32 = text
        .split("GC=")
        .nth(1)
        .unwrap()
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap();
    assert!(!pid_gone(grandchild));
    let pgid = session.process_group().unwrap();

    let exit = terminate(&session, Duration::from_secs(5)).unwrap();
    assert_eq!(
        exit,
        ExitInfo {
            code: None,
            signal: Some(libc::SIGTERM)
        }
    );
    assert!(group_gone(pgid));
    assert!(pid_gone(grandchild), "the grandchild survived the stop");

    // Stopping a stopped session is harmless and answers the same.
    assert_eq!(terminate(&session, Duration::from_secs(5)).unwrap(), exit);
}

#[test]
fn rule_6_a_child_that_ignores_sigterm_gets_sigkill_after_the_grace_period() {
    let tmp = tempfile::tempdir().unwrap();
    let script = "trap '' TERM; echo ready; while :; do sleep 1; done";
    let session = spawn(spec("/bin/sh", &["-c", script], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    out.until(|t| t.contains("ready"));
    let pgid = session.process_group().unwrap();

    let grace = Duration::from_millis(300);
    let started = Instant::now();
    let exit = terminate(&session, grace).unwrap();
    assert!(
        started.elapsed() >= grace,
        "SIGKILL came before the grace period ended"
    );
    assert_eq!(
        exit,
        ExitInfo {
            code: None,
            signal: Some(libc::SIGKILL)
        }
    );
    assert!(group_gone(pgid));
}

#[test]
fn rule_6_a_grandchild_that_ignores_sigterm_is_killed_after_the_leader_left() {
    let tmp = tempfile::tempdir().unwrap();
    // The subshell ignores TERM and HUP (the kernel sends HUP to the terminal's foreground
    // group when the session leader dies) and execs sleep, which keeps both dispositions.
    // The leader has no trap, so it dies of SIGTERM at once and the straggler stays.
    let script = "(trap '' TERM HUP; echo ready; exec sleep 300) & wait";
    let session = spawn(spec("/bin/sh", &["-c", script], tmp.path())).unwrap();
    let mut out = Output::attach(&session);
    out.until(|t| t.contains("ready"));
    let pgid = session.process_group().unwrap();

    let grace = Duration::from_millis(300);
    let started = Instant::now();
    let exit = terminate(&session, grace).unwrap();
    assert_eq!(
        exit,
        ExitInfo {
            code: None,
            signal: Some(libc::SIGTERM)
        }
    );
    assert!(
        started.elapsed() >= grace,
        "the straggler was not given the grace period"
    );
    assert!(group_gone(pgid), "the straggler survived");
}

#[test]
fn terminate_on_a_session_that_already_exited_returns_its_exit() {
    let tmp = tempfile::tempdir().unwrap();
    let session = spawn(spec("/bin/sh", &["-c", "exit 5"], tmp.path())).unwrap();
    assert_eq!(
        session.wait(),
        ExitInfo {
            code: Some(5),
            signal: None
        }
    );
    assert_eq!(
        terminate(&session, Duration::from_secs(5)).unwrap(),
        ExitInfo {
            code: Some(5),
            signal: None
        }
    );
}

#[test]
fn wait_timeout_gives_up_while_the_child_runs() {
    let tmp = tempfile::tempdir().unwrap();
    let session = spawn(spec("/bin/sleep", &["300"], tmp.path())).unwrap();
    assert_eq!(session.wait_timeout(Duration::from_millis(50)), None);
    assert_eq!(session.try_wait(), None);
    terminate(&session, Duration::from_secs(5)).unwrap();
    assert!(session.wait_timeout(Duration::from_millis(1)).is_some());
}

#[test]
fn several_sessions_run_at_once_and_stop_independently() {
    let tmp = tempfile::tempdir().unwrap();
    let a = spawn(spec("/bin/cat", &[], tmp.path())).unwrap();
    let b = spawn(spec("/bin/cat", &[], tmp.path())).unwrap();
    let mut out_a = Output::attach(&a);
    let mut out_b = Output::attach(&b);
    a.write_all(b"from-a\n").unwrap();
    b.write_all(b"from-b\n").unwrap();
    out_a.until(|t| t.matches("from-a").count() >= 2);
    out_b.until(|t| t.matches("from-b").count() >= 2);
    assert!(!out_a.text().contains("from-b"));
    terminate(&a, Duration::from_secs(5)).unwrap();
    // Stopping one leaves the other alive.
    assert_eq!(b.try_wait(), None);
    b.write_all(b"still\n").unwrap();
    out_b.until(|t| t.matches("still").count() >= 2);
    terminate(&b, Duration::from_secs(5)).unwrap();
}
