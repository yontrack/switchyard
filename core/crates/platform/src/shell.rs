//! Shell quoting and the chained status line shell (`adapter.md` section 9, `shell`).

use std::ffi::OsString;

use crate::{PlatformError, Result};

/// STUB.
pub fn quote_for_shell(_arg: &str) -> Result<String> {
    Err(PlatformError::NotImplemented("shell::quote_for_shell"))
}

/// STUB: `("/bin/sh", ["-c", cmd])` or `("cmd", ["/C", cmd])`.
pub fn chain_command(_cmd: &str) -> Result<(OsString, Vec<OsString>)> {
    Err(PlatformError::NotImplemented("shell::chain_command"))
}
