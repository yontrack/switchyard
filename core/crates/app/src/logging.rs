//! The log file: `<data dir>/logs/switchyard.log`, rotated at 5 MB with 5 files kept
//! (`README.md` section 6).
//!
//! The app package installs it as the `tracing` writer. What is logged is decided at each
//! call site: IDs, event and state names, durations, exit codes, error codes. Never prompts,
//! card titles, terminal bytes, hook or status line bodies, transcript content, tool data,
//! argv, environment values, tokens, settings file contents.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Rotate when the live file reaches this size.
pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// The live file plus this many rotated ones are kept.
pub const KEPT_FILES: usize = 5;
const FILE_NAME: &str = "switchyard.log";

struct State {
    dir: PathBuf,
    file: File,
    size: u64,
    max_bytes: u64,
    kept: usize,
}

/// A cloneable size-rotating log writer. Rotation renames `switchyard.log` to
/// `switchyard.log.1`, `.1` to `.2`, and so on, and drops the oldest.
#[derive(Clone)]
pub struct RotatingLog {
    state: Arc<Mutex<State>>,
}

fn open(dir: &Path) -> io::Result<(File, u64)> {
    let path = dir.join(FILE_NAME);
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    let size = file.metadata()?.len();
    Ok((file, size))
}

impl RotatingLog {
    /// Opens (creating) the log in `dir`, with the contract's limits.
    pub fn open(dir: &Path) -> io::Result<RotatingLog> {
        Self::open_with(dir, MAX_LOG_BYTES, KEPT_FILES)
    }

    /// [`RotatingLog::open`] with explicit limits, for tests.
    pub fn open_with(dir: &Path, max_bytes: u64, kept: usize) -> io::Result<RotatingLog> {
        std::fs::create_dir_all(dir)?;
        let (file, size) = open(dir)?;
        Ok(RotatingLog {
            state: Arc::new(Mutex::new(State {
                dir: dir.to_path_buf(),
                file,
                size,
                max_bytes,
                kept: kept.max(1),
            })),
        })
    }
}

impl State {
    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        let numbered = |n: usize| self.dir.join(format!("{FILE_NAME}.{n}"));
        // The oldest of the kept rotated files goes; the others move up by one.
        let _ = std::fs::remove_file(numbered(self.kept - 1));
        for n in (1..self.kept - 1).rev() {
            let _ = std::fs::rename(numbered(n), numbered(n + 1));
        }
        if self.kept > 1 {
            let _ = std::fs::rename(self.dir.join(FILE_NAME), numbered(1));
        } else {
            let _ = std::fs::remove_file(self.dir.join(FILE_NAME));
        }
        let (file, size) = open(&self.dir)?;
        self.file = file;
        self.size = size;
        Ok(())
    }
}

impl Write for RotatingLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.size >= state.max_bytes {
            state.rotate()?;
        }
        let written = state.file.write(buf)?;
        state.size += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .file
            .flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_at_the_limit_and_keeps_a_fixed_number_of_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = RotatingLog::open_with(dir.path(), 100, 3).unwrap();
        for i in 0..12 {
            log.write_all(format!("{i:0>60}\n").as_bytes()).unwrap();
        }
        log.flush().unwrap();
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec!["switchyard.log", "switchyard.log.1", "switchyard.log.2"]
        );
        // The newest lines are in the live file.
        let live = std::fs::read_to_string(dir.path().join("switchyard.log")).unwrap();
        assert!(live.contains("00000000000000000000000000000000000000000000000000000000011"));
    }

    #[cfg(unix)]
    #[test]
    fn the_log_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let _log = RotatingLog::open(dir.path()).unwrap();
        let mode = std::fs::metadata(dir.path().join("switchyard.log"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
}
