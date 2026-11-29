//! The seam between the adapters and `switchyard-platform`.
//!
//! The adapters need five platform services: private files, the command-line limit, shell
//! quoting, running `--version`, and finding a program on the PATH. They take them through
//! a trait so unit tests stay independent of the host. [`SystemPlatform`] forwards to
//! `switchyard-platform` and is what the app uses.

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
        // The platform call refuses only a NUL byte, which no launch argument contains (paths
        // and URLs cannot). Refusing to guess, an unquotable argument becomes an empty word.
        shell::quote_for_shell(arg)
            .or_else(|_| shell::quote_for_shell(""))
            .unwrap_or_default()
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
