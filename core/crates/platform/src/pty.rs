//! Pseudo-terminal behind the platform module (`adapter.md` section 9, `pty`).
//! `portable-pty` is not a dependency yet.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::{PlatformError, Result};

/// Window size in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

/// What to spawn: the complete child environment, nothing inherited (PTY rule 1).
#[derive(Debug, Clone)]
pub struct PtySpawnSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub cwd: PathBuf,
    pub size: PtySize,
}

/// A running pseudo-terminal session. The members (`reader`, `writer`, `resize`, `pid`,
/// `process_group`, `wait`) are the core engineer's to add.
#[derive(Debug)]
pub struct PtySession {
    _private: (),
}

/// STUB.
pub fn spawn(_spec: PtySpawnSpec) -> Result<PtySession> {
    Err(PlatformError::NotImplemented("pty::spawn"))
}
