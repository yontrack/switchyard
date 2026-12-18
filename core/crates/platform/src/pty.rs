//! Pseudo-terminal behind the platform module (`adapter.md` section 9, `pty`).
//!
//! `portable-pty` 0.9 stays behind this module so it can be swapped. The six PTY rules of
//! the contract are applied here, each with a test (`tests/pty_unix.rs`):
//!
//! 1. `env_clear()` on the command, then exactly the spec's environment.
//! 2. The working directory is checked before spawning ([`PlatformError::DirectoryNotFound`]).
//! 3. The writer is kept for the life of the session.
//! 4. The slave handle is dropped right after spawn, so the reader sees EOF at exit.
//! 5. The exit is classified by signal first, then by code, from the downcast
//!    `std::process::Child`, never from the `strsignal` text.
//! 6. A stop is [`crate::process::terminate`], never `Child::kill()`.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, native_pty_system};

use crate::process::ExitInfo;
use crate::{PlatformError, Result};

/// Window size in cells. Defined once, here (`core/crates/README.md` errata 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

/// What to spawn: the complete child environment, nothing inherited (PTY rule 1).
/// Never logged: `args` holds the draft prompt and `env` holds values.
#[derive(Clone)]
pub struct PtySpawnSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub cwd: PathBuf,
    pub size: PtySize,
}

// Written by hand so argv and environment values can never reach a log.
impl std::fmt::Debug for PtySpawnSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PtySpawnSpec")
            .field("program", &self.program)
            .field("args", &self.args.len())
            .field("env", &self.env.len())
            .field("cwd", &self.cwd)
            .field("size", &self.size)
            .finish()
    }
}

/// Published once by the thread that reaps the child.
struct ExitCell {
    state: Mutex<Option<ExitInfo>>,
    changed: Condvar,
}

impl ExitCell {
    fn lock(&self) -> MutexGuard<'_, Option<ExitInfo>> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// A running pseudo-terminal session. `Send + Sync`: the session manager shares it between
/// its reader thread, the thread that writes keystrokes, and the one that stops it.
///
/// Dropping it closes the master side, which sends SIGHUP to the child's session; the
/// thread that reaps the child ends when the child has exited. On Windows, dropping also
/// closes the job object, which kills the tree.
pub struct PtySession {
    pid: u32,
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    reader: Mutex<Option<Box<dyn Read + Send>>>,
    size: Mutex<PtySize>,
    exit: Arc<ExitCell>,
    #[cfg(windows)]
    job: Option<job::Job>,
    #[cfg(windows)]
    killer: Mutex<Box<dyn portable_pty::ChildKiller + Send + Sync>>,
}

impl std::fmt::Debug for PtySession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PtySession")
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

fn pty_err(e: impl std::fmt::Display) -> PlatformError {
    PlatformError::Pty(e.to_string())
}

fn to_portable(size: PtySize) -> portable_pty::PtySize {
    portable_pty::PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn check_size(size: PtySize) -> Result<()> {
    if size.cols == 0 || size.rows == 0 {
        return Err(PlatformError::InvalidArgument(
            "terminal size must be at least 1x1",
        ));
    }
    Ok(())
}

/// Opens a pseudo-terminal of `spec.size` and runs the program in it, in a new session and
/// process group (the child is the leader: its pgid is its pid; O on macOS).
pub fn spawn(spec: PtySpawnSpec) -> Result<PtySession> {
    check_size(spec.size)?;
    // Rule 2: the crate silently falls back to $HOME for a missing directory.
    if !spec.cwd.is_dir() {
        return Err(PlatformError::DirectoryNotFound);
    }

    if spec.program.components().count() > 1 && !spec.program.is_file() {
        return Err(PlatformError::ProgramNotFound);
    }

    let pair = native_pty_system()
        .openpty(to_portable(spec.size))
        .map_err(pty_err)?;

    let mut cmd = CommandBuilder::new(&spec.program);
    cmd.args(&spec.args);
    cmd.cwd(&spec.cwd);
    // Rule 1: `CommandBuilder::new` copies the whole parent environment. Clear it, then add
    // exactly the spec's.
    cmd.env_clear();
    for (key, value) in &spec.env {
        cmd.env(key, value);
    }

    let mut child = spawn_retrying(&*pair.slave, cmd)?;
    // Rule 4: without this the reader never sees EOF after the child exits.
    drop(pair.slave);

    let pid = child
        .process_id()
        .ok_or_else(|| PlatformError::Pty("child has no process id".into()))?;
    let reader = pair.master.try_clone_reader().map_err(pty_err)?;
    // Rule 3: kept in the session. Dropping it types "\n" and Ctrl-D into the child.
    let writer = pair.master.take_writer().map_err(pty_err)?;

    #[cfg(windows)]
    let job = job::Job::create_and_assign(pid).ok();
    #[cfg(windows)]
    let killer = Mutex::new(child.clone_killer());

    let exit = Arc::new(ExitCell {
        state: Mutex::new(None),
        changed: Condvar::new(),
    });
    let cell = Arc::clone(&exit);
    std::thread::Builder::new()
        .name("pty-reaper".into())
        .spawn(move || {
            let info = classify_exit(&mut child);
            *cell.lock() = Some(info);
            cell.changed.notify_all();
        })
        .map_err(PlatformError::Io)?;

    Ok(PtySession {
        pid,
        master: Mutex::new(pair.master),
        writer: Mutex::new(writer),
        reader: Mutex::new(Some(reader)),
        size: Mutex::new(spec.size),
        exit,
        #[cfg(windows)]
        job,
        #[cfg(windows)]
        killer,
    })
}

/// Spawns, retrying a few times when the kernel answers ETXTBSY (see
/// `process::spawn_with_retry`; the PTY crate reports it inside an `anyhow` error).
fn spawn_retrying(
    slave: &dyn portable_pty::SlavePty,
    cmd: CommandBuilder,
) -> Result<Box<dyn Child + Send + Sync>> {
    let mut attempts = 0;
    loop {
        match slave.spawn_command(cmd.clone()) {
            Ok(child) => return Ok(child),
            Err(e) if attempts < 20 && is_busy(AsRef::<dyn std::error::Error>::as_ref(&e)) => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(pty_err(e)),
        }
    }
}

fn is_busy(e: &(dyn std::error::Error + 'static)) -> bool {
    #[cfg(unix)]
    {
        let mut current = Some(e);
        while let Some(err) = current {
            if err
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.raw_os_error() == Some(libc::ETXTBSY))
            {
                return true;
            }
            current = err.source();
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

/// Rule 5. Waits for the child, then reads the signal number from the downcast
/// `std::process::Child`, which caches the reaped status. `portable-pty` reports
/// `exit_code() == 1` for every signalled child and the signal only as `strsignal` text.
fn classify_exit(child: &mut Box<dyn Child + Send + Sync>) -> ExitInfo {
    let waited = child.wait();
    #[cfg(unix)]
    {
        let dyn_child: &mut dyn Child = &mut **child;
        if let Some(std_child) = dyn_child.downcast_mut::<std::process::Child>()
            && let Ok(Some(status)) = std_child.try_wait()
        {
            return ExitInfo::from_std(status);
        }
        // Not a std child: take the code only if the crate says it was not a signal.
        match waited {
            Ok(status) if status.signal().is_none() => ExitInfo {
                code: i32::try_from(status.exit_code()).ok(),
                signal: None,
            },
            _ => ExitInfo {
                code: None,
                signal: None,
            },
        }
    }
    #[cfg(not(unix))]
    {
        match waited {
            // Windows has no signals. A Switchyard stop shows as code 1 (adapter.md rule 6).
            Ok(status) => ExitInfo {
                code: Some(status.exit_code() as i32),
                signal: None,
            },
            Err(_) => ExitInfo {
                code: None,
                signal: None,
            },
        }
    }
}

impl PtySession {
    /// The child's process id.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The child's process group: on Unix the child is a session leader, so its pgid is its
    /// pid (O). `None` on Windows, which has job objects instead.
    pub fn process_group(&self) -> Option<u32> {
        cfg!(unix).then_some(self.pid)
    }

    /// The terminal's foreground process group (`tcgetpgrp` on the master), or `None` when it
    /// cannot be read (the child is gone) or on a platform without process groups.
    pub fn foreground_process_group(&self) -> Option<u32> {
        #[cfg(unix)]
        {
            let master = self.master.lock().unwrap_or_else(|p| p.into_inner());
            master
                .process_group_leader()
                .and_then(|pgid| u32::try_from(pgid).ok())
                .filter(|pgid| *pgid > 0)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    /// The reader of the terminal output. It can be taken once; the caller runs it on its
    /// own thread (events.md section 4, rule 3). At EOF (child gone, slave closed) reads
    /// return `Ok(0)`, or an error on some platforms: treat both as the end.
    pub fn take_reader(&self) -> Option<Box<dyn Read + Send>> {
        self.reader.lock().unwrap_or_else(|p| p.into_inner()).take()
    }

    /// Writes all of `bytes` to the terminal input and flushes.
    pub fn write_all(&self, bytes: &[u8]) -> std::io::Result<()> {
        let mut writer = self.writer.lock().unwrap_or_else(|p| p.into_inner());
        writer.write_all(bytes)?;
        writer.flush()
    }

    /// Resizes the terminal; the child gets SIGWINCH.
    pub fn resize(&self, size: PtySize) -> Result<()> {
        check_size(size)?;
        self.master
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .resize(to_portable(size))
            .map_err(pty_err)?;
        *self.size.lock().unwrap_or_else(|p| p.into_inner()) = size;
        Ok(())
    }

    /// The last size set (at spawn or by [`PtySession::resize`]).
    pub fn size(&self) -> PtySize {
        *self.size.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Blocks until the child has exited and returns how.
    pub fn wait(&self) -> ExitInfo {
        let mut guard = self.exit.lock();
        loop {
            if let Some(info) = *guard {
                return info;
            }
            guard = self
                .exit
                .changed
                .wait(guard)
                .unwrap_or_else(|p| p.into_inner());
        }
    }

    /// Like [`PtySession::wait`], giving up after `timeout`.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<ExitInfo> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.exit.lock();
        loop {
            if let Some(info) = *guard {
                return Some(info);
            }
            let remaining = deadline.checked_duration_since(Instant::now())?;
            let (next, _) = self
                .exit
                .changed
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|p| p.into_inner());
            guard = next;
        }
    }

    /// The exit, if the child has already exited.
    pub fn try_wait(&self) -> Option<ExitInfo> {
        *self.exit.lock()
    }

    /// Windows: terminates the job object (the whole tree), or the leader alone when it
    /// could not be assigned to one.
    #[cfg(windows)]
    pub(crate) fn terminate_tree(&self) {
        match &self.job {
            Some(job) => job.terminate(),
            None => {
                let _ = self.killer.lock().unwrap_or_else(|p| p.into_inner()).kill();
            }
        }
    }
}

/// Windows job object with kill-on-close (U, not run: written from the Win32 documentation).
#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    pub struct Job(HANDLE);

    // SAFETY: a job handle is a kernel object handle; any thread may use it.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// Creates a job object that kills its processes when the last handle closes, and
        /// assigns `pid` to it. A grandchild started before the assignment is not covered.
        pub fn create_and_assign(pid: u32) -> std::io::Result<Job> {
            // SAFETY: plain Win32 calls with valid arguments; every handle is closed on the
            // error paths.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return Err(std::io::Error::last_os_error());
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    std::ptr::addr_of!(info).cast::<c_void>(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
                if process.is_null() {
                    return Err(std::io::Error::last_os_error());
                }
                let assigned = AssignProcessToJobObject(job.0, process);
                let err = std::io::Error::last_os_error();
                CloseHandle(process);
                if assigned == 0 {
                    return Err(err);
                }
                Ok(job)
            }
        }

        pub fn terminate(&self) {
            // SAFETY: valid job handle. Exit code 1, as a Switchyard stop shows on Windows.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: closing our own handle once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_shows_argv_or_environment_values() {
        let spec = PtySpawnSpec {
            program: PathBuf::from("/bin/claude"),
            args: vec![OsString::from("SECRET-PROMPT")],
            env: vec![(OsString::from("TOKEN"), OsString::from("SECRET-VALUE"))],
            cwd: PathBuf::from("/work"),
            size: PtySize { cols: 80, rows: 24 },
        };
        let text = format!("{spec:?}");
        assert!(!text.contains("SECRET"), "{text}");
        assert!(text.contains("/bin/claude"));
    }

    #[test]
    fn zero_size_is_rejected_before_anything_is_opened() {
        let spec = PtySpawnSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec![],
            env: vec![],
            cwd: std::env::temp_dir(),
            size: PtySize { cols: 0, rows: 24 },
        };
        assert!(matches!(
            spawn(spec),
            Err(PlatformError::InvalidArgument(_))
        ));
    }
}
