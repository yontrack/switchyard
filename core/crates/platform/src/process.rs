//! Process helpers: exit classification, captured runs, process-group termination and the
//! command-line limit (`adapter.md` section 9, `process`).

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::pty::PtySession;
use crate::{PlatformError, Result};

/// The Windows command-line limit the contract enforces, in UTF-16 units. The system limit
/// is 32,767 (U).
pub const WINDOWS_COMMAND_LINE_LIMIT: usize = 30_000;

/// How long [`terminate`] waits for the process to disappear after SIGKILL.
const KILL_WAIT: Duration = Duration::from_secs(5);
#[cfg(unix)]
const POLL: Duration = Duration::from_millis(10);

/// How a process ended. A signal takes precedence over a code (PTY rule 5). Both `None`
/// means neither could be read (state-machine T28d).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl ExitInfo {
    /// `Some(0)` exit code and no signal.
    pub fn success(&self) -> bool {
        self.signal.is_none() && self.code == Some(0)
    }

    /// Classifies a std status: signal first, then code.
    pub fn from_std(status: std::process::ExitStatus) -> ExitInfo {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if let Some(signal) = status.signal() {
                return ExitInfo {
                    code: None,
                    signal: Some(signal),
                };
            }
        }
        ExitInfo {
            code: status.code(),
            signal: None,
        }
    }
}

#[derive(Clone)]
pub struct CapturedOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit: ExitInfo,
}

// Written by hand: the output of a child (git, the CLI probe) can hold paths, branch names
// and anything a program prints. Lengths only.
impl std::fmt::Debug for CapturedOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapturedOutput")
            .field("stdout_len", &self.stdout.len())
            .field("stderr_len", &self.stderr.len())
            .field("exit", &self.exit)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandLineTooLong {
    pub limit: usize,
    pub actual: usize,
}

/// Runs `program` with exactly `env` (the parent environment is cleared), stdin closed,
/// stdout and stderr captured, in `cwd` if given. After `timeout` the child and, on Unix,
/// its process group are killed and [`PlatformError::Timeout`] is returned. Never goes
/// through a shell. Nothing is logged; `args` and `env` are never copied into an error.
pub fn run_capture(
    program: &Path,
    args: &[OsString],
    env: &[(OsString, OsString)],
    cwd: Option<&Path>,
    timeout: Duration,
) -> Result<CapturedOutput> {
    let mut cmd = Command::new(program);
    cmd.args(args).env_clear().envs(env.iter().cloned());
    if let Some(cwd) = cwd {
        if !cwd.is_dir() {
            return Err(PlatformError::DirectoryNotFound);
        }
        cmd.current_dir(cwd);
    }
    run_child(cmd, None, true, timeout)
}

/// Runs `program` with the inherited environment and stderr, the given stdin, and captured
/// stdout. Used by the relay to chain a status line command. Same timeout rule as
/// [`run_capture`]. A child that does not read all of its stdin is not an error.
pub fn run_inherit(
    program: &Path,
    args: &[OsString],
    stdin: &[u8],
    timeout: Duration,
) -> Result<(ExitInfo, Vec<u8>)> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    let out = run_child(cmd, Some(stdin.to_vec()), false, timeout)?;
    Ok((out.exit, out.stdout))
}

fn run_child(
    mut cmd: Command,
    stdin: Option<Vec<u8>>,
    capture_stderr: bool,
    timeout: Duration,
) -> Result<CapturedOutput> {
    cmd.stderr(if capture_stderr {
        Stdio::piped()
    } else {
        Stdio::inherit()
    });
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    cmd.stdout(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group, so a timeout kills the child's tree and never ours.
        cmd.process_group(0);
    }
    let started = Instant::now();
    let mut child = spawn_with_retry(&mut cmd)?;
    let pid = child.id();

    let stdout_rx = child.stdout.take().map(drain_thread);
    let stderr_rx = if capture_stderr {
        child.stderr.take().map(drain_thread)
    } else {
        None
    };
    if let (Some(mut pipe), Some(bytes)) = (child.stdin.take(), stdin) {
        std::thread::spawn(move || {
            // A child that exits early closes the pipe: not an error.
            let _ = pipe.write_all(&bytes);
        });
    }

    let deadline = started + timeout;
    let exit = loop {
        match child.try_wait()? {
            Some(status) => break ExitInfo::from_std(status),
            None if Instant::now() >= deadline => {
                kill_tree(&mut child, pid);
                let _ = child.wait();
                return Err(PlatformError::Timeout(timeout));
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    };

    // The pipes close when the whole tree has let go of them. A grandchild that keeps them
    // open past the deadline is killed with the group.
    let collect = |rx: Option<mpsc::Receiver<Vec<u8>>>| -> Result<Vec<u8>> {
        let Some(rx) = rx else { return Ok(Vec::new()) };
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(bytes) => Ok(bytes),
            Err(_) => {
                kill_group(pid);
                Err(PlatformError::Timeout(timeout))
            }
        }
    };
    let stdout = collect(stdout_rx)?;
    let stderr = collect(stderr_rx)?;
    Ok(CapturedOutput {
        stdout,
        stderr,
        exit,
    })
}

fn drain_thread<R: Read + Send + 'static>(mut pipe: R) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    rx
}

/// `Command::spawn`, retried a few times on ETXTBSY ("text file busy"). Another thread of
/// this process may hold the write end of a script it has just created while this thread
/// forks; the error goes away as soon as that descriptor closes.
fn spawn_with_retry(cmd: &mut Command) -> Result<std::process::Child> {
    let mut attempts = 0;
    loop {
        match cmd.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if is_text_file_busy(&e) && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(PlatformError::ProgramNotFound);
            }
            Err(e) => return Err(e.into()),
        }
    }
}

fn is_text_file_busy(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(libc::ETXTBSY)
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

fn kill_tree(child: &mut std::process::Child, pid: u32) {
    kill_group(pid);
    let _ = child.kill();
}

fn kill_group(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: plain syscall. `pid` is the leader of the group created by
        // `process_group(0)`, so this signals only the child's own tree.
        unsafe {
            libc::killpg(pid as libc::pid_t, libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
    }
}

/// Number of UTF-16 units of the command line Windows would build for `program` and `args`
/// (the `CreateProcess` quoting rules of `CommandLineToArgvW`): arguments separated by a
/// space, quoted when empty or holding a space, tab or double quote, with backslashes
/// before a quote doubled and quotes escaped. Pure, so it is tested on every platform.
pub fn windows_command_line_units(program: &Path, args: &[OsString]) -> usize {
    let mut units = 0;
    let mut first = true;
    for arg in std::iter::once(program.as_os_str()).chain(args.iter().map(OsString::as_os_str)) {
        if !first {
            units += 1;
        }
        first = false;
        units += quoted_units(arg);
    }
    units
}

fn quoted_units(arg: &OsStr) -> usize {
    let text = arg.to_string_lossy();
    let units: Vec<u16> = text.encode_utf16().collect();
    let needs_quotes = units.is_empty()
        || units
            .iter()
            .any(|&u| u == u16::from(b' ') || u == u16::from(b'\t') || u == u16::from(b'"'));
    if !needs_quotes {
        return units.len();
    }
    let mut total = 2; // the surrounding quotes
    let mut backslashes = 0usize;
    for &u in &units {
        if u == u16::from(b'\\') {
            backslashes += 1;
            total += 1;
        } else if u == u16::from(b'"') {
            // Backslashes before a quote are doubled, the quote is escaped.
            total += backslashes + 2;
            backslashes = 0;
        } else {
            backslashes = 0;
            total += 1;
        }
    }
    // Backslashes before the closing quote are doubled.
    total + backslashes
}

/// Windows only: the encoded command line must stay at or under 30,000 UTF-16 units
/// (`WINDOWS_COMMAND_LINE_LIMIT`). No limit on macOS and Linux below `ARG_MAX`.
pub fn check_command_line(
    program: &Path,
    args: &[OsString],
) -> std::result::Result<(), CommandLineTooLong> {
    if cfg!(windows) {
        check_command_line_with_limit(program, args, WINDOWS_COMMAND_LINE_LIMIT)
    } else {
        Ok(())
    }
}

/// The windows rule with an explicit limit, for tests on every platform.
pub fn check_command_line_with_limit(
    program: &Path,
    args: &[OsString],
    limit: usize,
) -> std::result::Result<(), CommandLineTooLong> {
    let actual = windows_command_line_units(program, args);
    if actual > limit {
        Err(CommandLineTooLong { limit, actual })
    } else {
        Ok(())
    }
}

/// Stops a session: on Unix SIGTERM to the process group (`killpg`), then, once the leader
/// has exited and the group is empty, success; if that has not happened after `grace`,
/// SIGKILL to the group and a wait of up to 5 s for the leader (PTY rule 6). Never uses
/// `Child::kill()` (SIGHUP to the pid only). Grandchildren that left the group
/// (`setpgid`) can survive; version 1 does not track them.
///
/// Windows (U, not run): no signals. The process tree is terminated through the job object
/// the session was assigned to at spawn (kill-on-close), or, if the assignment failed, the
/// leader alone is killed. `grace` is unused; a Switchyard stop shows as exit code 1, so the
/// machine relies on `stopRequested` (T28).
///
/// Returns the leader's [`ExitInfo`]. Calling it on a session that has already exited
/// returns that exit (and still clears stragglers in the group).
pub fn terminate(session: &PtySession, grace: Duration) -> Result<ExitInfo> {
    #[cfg(unix)]
    {
        terminate_unix(session, grace)
    }
    #[cfg(windows)]
    {
        let _ = grace;
        session.terminate_tree();
        session
            .wait_timeout(KILL_WAIT)
            .ok_or(PlatformError::Timeout(KILL_WAIT))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (session, grace);
        Err(PlatformError::InvalidArgument("unsupported platform"))
    }
}

#[cfg(unix)]
fn group_alive(pgid: libc::pid_t) -> bool {
    // SAFETY: signal 0 only checks that the group exists.
    let rc = unsafe { libc::killpg(pgid, 0) };
    // EPERM: members exist that we may not signal. Only ESRCH means empty.
    rc == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

#[cfg(unix)]
fn signal_group(pgid: libc::pid_t, signal: libc::c_int) {
    // SAFETY: plain syscall; ESRCH (group already gone) is the expected race and ignored.
    unsafe {
        libc::killpg(pgid, signal);
    }
}

#[cfg(unix)]
fn terminate_unix(session: &PtySession, grace: Duration) -> Result<ExitInfo> {
    let pgid = session
        .process_group()
        .ok_or(PlatformError::InvalidArgument(
            "session has no process group",
        ))? as libc::pid_t;

    // Already gone, group included: nothing to signal (and the pid may be reused).
    if let Some(exit) = session.try_wait()
        && !group_alive(pgid)
    {
        return Ok(exit);
    }

    signal_group(pgid, libc::SIGTERM);
    let deadline = Instant::now() + grace;
    loop {
        if let Some(exit) = session.try_wait() {
            if !group_alive(pgid) {
                return Ok(exit);
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(POLL);
        } else {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let _ = session.wait_timeout(remaining.min(POLL));
        }
    }

    signal_group(pgid, libc::SIGKILL);
    let exit = session
        .wait_timeout(KILL_WAIT)
        .ok_or(PlatformError::Timeout(KILL_WAIT))?;
    // SIGKILL is delivered at once; give the kernel a moment to reap the stragglers.
    let reaped = Instant::now() + Duration::from_secs(1);
    while group_alive(pgid) && Instant::now() < reaped {
        std::thread::sleep(POLL);
    }
    Ok(exit)
}

/// How long [`open_url`] waits for the opener to hand the URL over.
const OPEN_URL_TIMEOUT: Duration = Duration::from_secs(10);

/// Only `https://` and `http://` URLs with no whitespace or control character are opened: never
/// a file, a custom scheme or something the opener could read as an option. `http` is allowed
/// for the local servers a session prints, such as `http://localhost:3000` (issue #21).
pub fn is_openable_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .is_some_and(|rest| !rest.is_empty())
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Opens an `https://` or `http://` URL in the user's default browser (`commands.md` sections
/// 4.1 and 4.12, `Dialogs::open_url`). macOS: `/usr/bin/open <url>`, which returns once Launch Services has
/// the URL. Other platforms are not built for version 1 and get `InvalidArgument`.
pub fn open_url(url: &str) -> Result<()> {
    if !is_openable_url(url) {
        return Err(PlatformError::InvalidArgument(
            "only https and http URLs are opened",
        ));
    }
    open_url_with(Path::new("/usr/bin/open"), url)
}

#[cfg(target_os = "macos")]
fn open_url_with(opener: &Path, url: &str) -> Result<()> {
    let env: Vec<(OsString, OsString)> = ["HOME", "USER", "LANG", "TMPDIR"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(k), v)))
        .collect();
    let out = run_capture(opener, &[OsString::from(url)], &env, None, OPEN_URL_TIMEOUT)?;
    if out.exit.success() {
        Ok(())
    } else {
        Err(PlatformError::Io(std::io::Error::other(
            "the opener failed",
        )))
    }
}

#[cfg(not(target_os = "macos"))]
fn open_url_with(_opener: &Path, _url: &str) -> Result<()> {
    Err(PlatformError::InvalidArgument(
        "opening a URL is only implemented on macOS",
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_urls_are_opened() {
        assert!(is_openable_url("https://github.com/o/r/issues/1"));
        assert!(is_openable_url("http://localhost:3000/"));
        for bad in [
            "",
            "https://",
            "http://",
            "HTTPS://github.com",
            "ssh://host",
            "file:///etc/passwd",
            "-a Calculator",
            "https://x y",
            "https://x\n",
        ] {
            assert!(!is_openable_url(bad), "{bad}");
            // Refused before anything runs.
            assert!(matches!(
                open_url(bad),
                Err(PlatformError::InvalidArgument(_))
            ));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_failing_opener_is_an_error() {
        // `/usr/bin/false` stands for the opener: nothing is opened.
        assert!(open_url_with(Path::new("/usr/bin/false"), "https://example.invalid").is_err());
        assert!(open_url_with(Path::new("/usr/bin/true"), "https://example.invalid").is_ok());
    }

    use super::*;

    #[test]
    fn captured_output_debug_never_shows_the_output() {
        let marker = format!("MARK-{}", std::process::id());
        let out = CapturedOutput {
            stdout: marker.clone().into_bytes(),
            stderr: marker.clone().into_bytes(),
            exit: ExitInfo {
                code: Some(0),
                signal: None,
            },
        };
        let text = format!("{out:?}");
        assert!(
            !text.contains(&marker) && !text.contains("77, 65"),
            "{text}"
        );
    }

    fn os(s: &str) -> OsString {
        OsString::from(s)
    }

    #[test]
    fn command_line_units_follow_the_windows_quoting_rules() {
        let n = |prog: &str, args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(|a| os(a)).collect();
            windows_command_line_units(Path::new(prog), &args)
        };
        assert_eq!(n("claude", &[]), 6);
        assert_eq!(n("claude", &["--model", "x"]), 6 + 1 + 7 + 1 + 1);
        // Empty argument: two quotes.
        assert_eq!(n("a", &[""]), 1 + 1 + 2);
        // A space forces quotes.
        assert_eq!(n("a", &["b c"]), 1 + 1 + 5);
        // A quote forces quotes and is escaped: "a\"b" is 6 units.
        assert_eq!(n("a", &["a\"b"]), 1 + 1 + 6);
        // Backslashes before the closing quote are doubled: "a b\\" is 7 units.
        assert_eq!(n("a", &["a b\\"]), 1 + 1 + 7);
        // Backslashes without a space or quote are literal.
        assert_eq!(n("a", &["C:\\x\\y"]), 1 + 1 + 6);
        // Units, not bytes or chars: a 4-byte character is a surrogate pair.
        assert_eq!(n("a", &["\u{1F600}"]), 1 + 1 + 2);
    }

    #[test]
    fn command_line_limit_is_an_error_with_both_numbers() {
        let long = "x".repeat(100);
        let args = [os(&long)];
        let err = check_command_line_with_limit(Path::new("p"), &args, 50).unwrap_err();
        assert_eq!(
            err,
            CommandLineTooLong {
                limit: 50,
                actual: 102
            }
        );
        assert!(check_command_line_with_limit(Path::new("p"), &args, 102).is_ok());
        // At the limit passes, one over fails.
        assert!(check_command_line_with_limit(Path::new("p"), &args, 101).is_err());
    }

    #[test]
    fn the_real_check_has_no_limit_off_windows() {
        let huge = [os(&"x".repeat(200_000))];
        let r = check_command_line(Path::new("p"), &huge);
        assert_eq!(r.is_err(), cfg!(windows));
    }

    #[test]
    fn exit_info_helpers() {
        assert!(
            ExitInfo {
                code: Some(0),
                signal: None
            }
            .success()
        );
        assert!(
            !ExitInfo {
                code: Some(3),
                signal: None
            }
            .success()
        );
        assert!(
            !ExitInfo {
                code: None,
                signal: Some(15)
            }
            .success()
        );
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use std::path::PathBuf;

        fn sh() -> PathBuf {
            PathBuf::from("/bin/sh")
        }

        fn args(items: &[&str]) -> Vec<OsString> {
            items.iter().map(|s| os(s)).collect()
        }

        #[test]
        fn capture_collects_both_streams_and_the_exit_code() {
            let out = run_capture(
                &sh(),
                &args(&["-c", "echo out; echo err >&2; exit 4"]),
                &[],
                None,
                Duration::from_secs(30),
            )
            .unwrap();
            assert_eq!(out.stdout, b"out\n");
            assert_eq!(out.stderr, b"err\n");
            assert_eq!(
                out.exit,
                ExitInfo {
                    code: Some(4),
                    signal: None
                }
            );
        }

        #[test]
        fn capture_clears_the_environment_and_sets_the_cwd() {
            let tmp = tempfile::tempdir().unwrap();
            let env = [(os("ONLY"), os("this"))];
            let out = run_capture(
                &sh(),
                &args(&["-c", "echo \"$ONLY|${HOME-unset}|$(pwd -P)\""]),
                &env,
                Some(tmp.path()),
                Duration::from_secs(30),
            )
            .unwrap();
            let real = std::fs::canonicalize(tmp.path()).unwrap();
            assert_eq!(
                String::from_utf8(out.stdout).unwrap(),
                format!("this|unset|{}\n", real.display())
            );
        }

        #[test]
        fn capture_reports_a_signal_before_a_code() {
            let out = run_capture(
                &sh(),
                &args(&["-c", "kill -KILL $$"]),
                &[],
                None,
                Duration::from_secs(30),
            )
            .unwrap();
            assert_eq!(
                out.exit,
                ExitInfo {
                    code: None,
                    signal: Some(9)
                }
            );
        }

        #[test]
        fn capture_errors_for_a_missing_program_or_directory() {
            let tmp = tempfile::tempdir().unwrap();
            let missing = tmp.path().join("nope");
            assert!(matches!(
                run_capture(&missing, &[], &[], None, Duration::from_secs(5)),
                Err(PlatformError::ProgramNotFound)
            ));
            assert!(matches!(
                run_capture(&sh(), &[], &[], Some(&missing), Duration::from_secs(5)),
                Err(PlatformError::DirectoryNotFound)
            ));
        }

        #[test]
        fn capture_times_out_and_kills_the_group() {
            // The grandchild shares the group; both must die.
            let started = Instant::now();
            let err = run_capture(
                &sh(),
                &args(&["-c", "sleep 300 & sleep 300"]),
                &[(os("PATH"), os("/usr/bin:/bin"))],
                None,
                Duration::from_millis(300),
            )
            .unwrap_err();
            assert!(matches!(err, PlatformError::Timeout(_)));
            assert!(started.elapsed() < Duration::from_secs(60));
        }

        #[test]
        fn inherit_pipes_large_stdin_through_without_deadlock() {
            let input: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
            let (exit, out) =
                run_inherit(Path::new("/bin/cat"), &[], &input, Duration::from_secs(60)).unwrap();
            assert!(exit.success());
            assert_eq!(out, input);
        }

        #[test]
        fn inherit_tolerates_a_child_that_ignores_stdin() {
            let (exit, out) = run_inherit(
                &sh(),
                &args(&["-c", "echo done; exit 2"]),
                &vec![b'x'; 1_000_000],
                Duration::from_secs(60),
            )
            .unwrap();
            assert_eq!(exit.code, Some(2));
            assert_eq!(out, b"done\n");
        }

        #[test]
        fn inherit_times_out() {
            let err = run_inherit(
                Path::new("/bin/sleep"),
                &args(&["300"]),
                b"",
                Duration::from_millis(200),
            )
            .unwrap_err();
            assert!(matches!(err, PlatformError::Timeout(_)));
        }
    }
}
