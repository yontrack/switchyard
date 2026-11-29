//! Shared helpers for the agent's integration tests: fixture access and a host-independent
//! `PlatformOps`. Nothing here writes an executable.

#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use switchyard_agent::platform_ops::{CommandLineTooLong, PlatformOps};

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/spike")
}

pub fn read_json(path: &Path) -> Value {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A fresh scratch directory, removed by the OS temp cleaner; names never collide.
pub fn scratch(label: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "sy-agent-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Plain-`std` platform: no dependency on the platform crate's stubs.
pub struct TestPlatform {
    pub version_output: Option<String>,
    pub command_line_limit: Option<usize>,
    /// The environment of the last `run_version`.
    pub version_env: std::sync::Mutex<Vec<(OsString, OsString)>>,
}

impl Default for TestPlatform {
    fn default() -> Self {
        Self {
            version_output: Some("2.1.326 (Claude Code)\n".into()),
            command_line_limit: None,
            version_env: std::sync::Mutex::default(),
        }
    }
}

impl PlatformOps for TestPlatform {
    fn write_private_file(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        std::fs::write(path, contents)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn check_command_line(
        &self,
        _program: &Path,
        args: &[OsString],
    ) -> Result<(), CommandLineTooLong> {
        let actual: usize = args.iter().map(|a| a.len() + 1).sum();
        match self.command_line_limit {
            Some(limit) if actual > limit => Err(CommandLineTooLong { limit, actual }),
            _ => Ok(()),
        }
    }

    fn quote_for_shell(&self, arg: &str) -> String {
        if !arg.is_empty()
            && arg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@%+,".contains(&b))
        {
            arg.to_owned()
        } else {
            format!("'{}'", arg.replace('\'', "'\\''"))
        }
    }

    fn run_version(&self, _program: &Path, env: &[(OsString, OsString)]) -> Option<String> {
        *self.version_env.lock().unwrap() = env.to_vec();
        self.version_output.clone()
    }

    fn resolve_program(&self, name: &str, path: &OsStr) -> Option<PathBuf> {
        std::env::split_paths(path)
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    }
}
