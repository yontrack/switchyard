//! The seam between the adapters and `switchyard-platform`.
//!
//! The adapters need five platform services: private files, the command-line limit, shell
//! quoting, running `--version`, and finding a program on the PATH. The platform crate is
//! written in parallel (round 1 has stubs), so the adapters take these through a trait.
//! [`SystemPlatform`] forwards to the platform crate and is what the app uses; tests supply
//! their own implementation, which keeps them independent of the host.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use switchyard_platform::{env, paths, process, shell};

/// `check_command_line` found the command line too long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandLineTooLong {
    pub limit: usize,
    pub actual: usize,
}

pub trait PlatformOps: Send + Sync + 'static {
    /// Create or replace a file readable by the owner only (0600).
    fn write_private_file(&self, path: &Path, contents: &[u8]) -> io::Result<()>;
    /// `platform::process::check_command_line`.
    fn check_command_line(
        &self,
        program: &Path,
        args: &[OsString],
    ) -> Result<(), CommandLineTooLong>;
    /// Quote one argument for the status line command string (a platform shell string).
    fn quote_for_shell(&self, arg: &str) -> String;
    /// Run `<program> --version` with exactly `env`, 5 s at most; the captured stdout.
    fn run_version(&self, program: &Path, env: &[(OsString, OsString)]) -> Option<String>;
    /// Find `name` on `path`.
    fn resolve_program(&self, name: &str, path: &OsStr) -> Option<PathBuf>;
}

/// Forwards to `switchyard-platform`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPlatform;

impl PlatformOps for SystemPlatform {
    fn write_private_file(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        paths::write_private_file(path, contents).map_err(|e| io::Error::other(e.to_string()))
    }

    fn check_command_line(
        &self,
        program: &Path,
        args: &[OsString],
    ) -> Result<(), CommandLineTooLong> {
        process::check_command_line(program, args).map_err(|e| CommandLineTooLong {
            limit: e.limit,
            actual: e.actual,
        })
    }

    fn quote_for_shell(&self, arg: &str) -> String {
        // The platform call can only fail while it is a stub; an unquoted fallback would be
        // wrong for paths with spaces, so fall back to a POSIX single-quoted form.
        shell::quote_for_shell(arg).unwrap_or_else(|_| posix_quote(arg))
    }

    fn run_version(&self, program: &Path, env: &[(OsString, OsString)]) -> Option<String> {
        let out = process::run_capture(
            program,
            &[OsString::from("--version")],
            env,
            None,
            Duration::from_secs(5),
        )
        .ok()?;
        String::from_utf8(out.stdout).ok()
    }

    fn resolve_program(&self, name: &str, path: &OsStr) -> Option<PathBuf> {
        env::resolve_program(name, path)
    }
}

/// POSIX single-quote form: safe words stay bare, anything else is wrapped in `'...'`.
pub fn posix_quote(arg: &str) -> String {
    let safe = !arg.is_empty()
        && arg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@%+,".contains(&b));
    if safe {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_quote_leaves_safe_words_and_wraps_the_rest() {
        assert_eq!(posix_quote("/opt/sy/relay"), "/opt/sy/relay");
        assert_eq!(posix_quote("/Users/a b/relay"), "'/Users/a b/relay'");
        assert_eq!(posix_quote("it's"), "'it'\\''s'");
        assert_eq!(posix_quote(""), "''");
    }
}
