//! `switchyard-platform`: the only crate with platform-specific code (paths, environment,
//! pseudo-terminal, process groups, shell quoting).
//!
//! Contract: `docs/contracts/adapter.md` section 9 and `docs/contracts/README.md` section 4.
//! Owner: core-engineer.
//!
//! SKELETON: signatures only. Items that need feature logic return
//! [`PlatformError::NotImplemented`]. No `portable-pty` or `libc` dependency yet.

pub mod env;
pub mod paths;
pub mod process;
pub mod pty;
pub mod shell;

/// Error type shared by the platform module.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    /// The skeleton has no implementation for this function yet.
    #[error("not implemented: {0}")]
    NotImplemented(&'static str),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Result alias of the platform module.
pub type Result<T> = std::result::Result<T, PlatformError>;
