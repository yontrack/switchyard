//! App data, log, runtime and worktree paths (`adapter.md` section 9, `paths`).

use std::path::{Path, PathBuf};

use crate::{PlatformError, Result};

/// The app data directory and the paths derived from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// The override if given. `None` (the per-user directory for
    /// `io.github.yontrack.switchyard`) is NOT implemented in the skeleton.
    ///
    /// Deviation: the contract gives `-> DataDir`; the per-user lookup can fail, so this returns a `Result`.
    pub fn resolve(override_dir: Option<PathBuf>) -> Result<DataDir> {
        match override_dir {
            Some(root) => Ok(DataDir { root }),
            None => Err(PlatformError::NotImplemented(
                "paths::DataDir::resolve per-user dir",
            )),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `<data>/switchyard.sqlite3` (`schema.md` section 1).
    pub fn db_file(&self) -> PathBuf {
        self.root.join("switchyard.sqlite3")
    }

    pub fn log_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// `<data>/run/<launch_id>`; creating it with mode 0700 is the caller's job for now.
    pub fn runtime_dir(&self, launch_id: &str) -> PathBuf {
        self.root.join("run").join(launch_id)
    }

    pub fn worktrees_dir(&self) -> PathBuf {
        self.root.join("worktrees")
    }
}

/// STUB: mode 0600 file write (ACL on Windows).
pub fn write_private_file(_path: &Path, _contents: &[u8]) -> Result<()> {
    Err(PlatformError::NotImplemented("paths::write_private_file"))
}

/// STUB: resolves symlinks, case-folds on case-insensitive volumes.
pub fn canonical_for_compare(_path: &Path) -> Result<PathBuf> {
    Err(PlatformError::NotImplemented(
        "paths::canonical_for_compare",
    ))
}

/// STUB: called only by the app binary.
pub fn home_dir() -> Result<PathBuf> {
    Err(PlatformError::NotImplemented("paths::home_dir"))
}

/// STUB: called only by the app binary.
pub fn managed_settings_dir() -> Result<PathBuf> {
    Err(PlatformError::NotImplemented("paths::managed_settings_dir"))
}
