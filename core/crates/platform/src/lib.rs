//! `switchyard-platform`: the only crate with platform-specific code (paths, environment,
//! pseudo-terminal, process groups, shell quoting).
//!
//! Contract: `docs/contracts/adapter.md` section 9 and `docs/contracts/README.md` section 4.
//! Owner: core-engineer.
//!
//! Unix and Windows branches sit behind `cfg`. The Unix branches are exercised by the tests
//! on macOS (and Linux in CI). The Windows branches (job object, command line length, path
//! prefix handling) are written from the Windows API documentation and have not been run.
//!
//! Logging rule (`README.md` section 6): nothing in this crate logs, and no error message
//! contains argv, environment values or terminal bytes.

pub mod env;
pub mod lock;
pub mod paths;
pub mod power;
pub mod process;
pub mod pty;
pub mod shell;
pub mod signals;
pub mod snapshot;

use std::time::Duration;

/// Error type shared by the platform module.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// The working directory does not exist or is not a directory (`directoryNotFound`).
    #[error("working directory not found or not a directory")]
    DirectoryNotFound,
    /// The program could not be found or is not executable.
    #[error("program not found")]
    ProgramNotFound,
    /// The pseudo-terminal layer failed (open, spawn, resize). The text comes from the
    /// pseudo-terminal crate and never contains argv or environment values.
    #[error("pseudo-terminal error: {0}")]
    Pty(String),
    /// A child did not finish within its timeout and was killed.
    #[error("timed out after {0:?}")]
    Timeout(Duration),
    /// A home or per-user directory could not be determined.
    #[error("directory not available: {0}")]
    DirectoryUnavailable(&'static str),
    /// A path or name is not acceptable (empty, not a single component, and so on).
    #[error("invalid argument: {0}")]
    InvalidArgument(&'static str),
    /// Another process holds the lock of this data directory (`lock::lock_instance`).
    #[error("another instance is using this data directory")]
    AlreadyRunning,
    /// A string cannot be quoted safely for the target shell.
    #[error("cannot quote argument for the shell: {0}")]
    Unquotable(&'static str),
}

/// Result alias of the platform module.
pub type Result<T> = std::result::Result<T, PlatformError>;
