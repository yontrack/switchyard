//! The single-instance lock of a data directory.
//!
//! A second app on the same data directory would feed `processLost` to the first one's live
//! cards and delete their runtime directories at start-up, so the core takes this lock before
//! it touches anything else. It is an advisory `flock` on a file inside the directory: the
//! kernel drops it when the process exits, however it exits, so a crash never leaves a stale
//! lock behind. Dropping the guard releases it.
//!
//! macOS and Linux only. Windows (not run) uses `LockFileEx` the same way, through
//! `std::fs::File::try_lock`, which is stable and portable, so there is one code path.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::{PlatformError, Result};

/// The file inside the data directory. Its content is irrelevant.
pub const LOCK_FILE_NAME: &str = "instance.lock";

/// Held for as long as the instance lives.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

/// How long a held lock is waited for before it counts as another instance. The previous
/// instance may be a moment from exiting, and a child forked by another thread of this process
/// holds a copy of the descriptor until it execs.
const GRACE: Duration = Duration::from_millis(1000);

/// Takes the exclusive lock of `data_dir`, waiting up to one second for a holder that is on
/// its way out. [`PlatformError::AlreadyRunning`] if another process still holds it.
pub fn lock_instance(data_dir: &Path) -> Result<InstanceLock> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(data_dir.join(LOCK_FILE_NAME))?;
    let deadline = Instant::now() + GRACE;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(InstanceLock { _file: file }),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Err(PlatformError::AlreadyRunning),
            Err(TryLockError::Error(e)) => return Err(PlatformError::Io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_lock_on_the_same_directory_is_refused_until_the_first_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let first = lock_instance(dir.path()).unwrap();
        assert!(matches!(
            lock_instance(dir.path()),
            Err(PlatformError::AlreadyRunning)
        ));
        drop(first);
        // The file stays behind; the lock does not: no stale lock after a release or a crash.
        assert!(dir.path().join(LOCK_FILE_NAME).exists());
        lock_instance(dir.path()).unwrap();
    }

    #[test]
    fn other_directories_are_independent() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let _la = lock_instance(a.path()).unwrap();
        let _lb = lock_instance(b.path()).unwrap();
    }
}
