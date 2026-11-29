//! Login PATH, program resolution and the child environment allowlist (`adapter.md` section 9, `env`).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::{PlatformError, Result};

/// STUB: PATH captured from the user's login shell.
pub fn login_path(_home: &Path) -> Result<OsString> {
    Err(PlatformError::NotImplemented("env::login_path"))
}

/// STUB: finds `name` on `path` (PATHEXT on Windows).
pub fn resolve_program(_name: &str, _path: &OsStr) -> Option<PathBuf> {
    None
}

/// STUB: applies the allowlist to `parent_env`, with `PATH` set to `path`.
pub fn child_env(_parent_env: &[(OsString, OsString)], _path: &OsStr) -> Vec<(OsString, OsString)> {
    Vec::new()
}
