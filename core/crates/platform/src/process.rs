//! Process helpers: exit classification, captured runs, command-line limit
//! (`adapter.md` section 9, `process`).

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::{PlatformError, Result};

/// How a process ended. A signal takes precedence over a code (PTY rule 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct CapturedOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit: ExitInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandLineTooLong {
    pub limit: usize,
    pub actual: usize,
}

/// STUB: runs a program with a cleared environment, capturing output.
pub fn run_capture(
    _program: &Path,
    _args: &[OsString],
    _env: &[(OsString, OsString)],
    _cwd: Option<&Path>,
    _timeout: Duration,
) -> Result<CapturedOutput> {
    Err(PlatformError::NotImplemented("process::run_capture"))
}

/// STUB: inherited environment and stderr, given stdin, captured stdout (relay chaining).
pub fn run_inherit(
    _program: &Path,
    _args: &[OsString],
    _stdin: &[u8],
    _timeout: Duration,
) -> Result<(ExitInfo, Vec<u8>)> {
    Err(PlatformError::NotImplemented("process::run_inherit"))
}

/// STUB: always accepts. The 30,000 UTF-16 unit Windows limit is not enforced yet.
pub fn check_command_line(
    _program: &Path,
    _args: &[OsString],
) -> std::result::Result<(), CommandLineTooLong> {
    Ok(())
}
