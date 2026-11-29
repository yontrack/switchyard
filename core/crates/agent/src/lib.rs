//! `switchyard-agent`: the agent adapter traits and data types, the Claude Code and Generic
//! adapters, the relay server and the `ActivityDetector`.
//!
//! Contract: `docs/contracts/adapter.md` sections 2 to 7. Owner: adapter-engineer.
//!
//! Round 1 delivered everything that needs no running process: settings file, argument
//! vector, hook, status line and transcript parsing, the relay server and token registry,
//! the activity detector and the Generic adapter. Platform services (private files, the
//! command-line limit, quoting, `--version`, PATH lookup) come through [`PlatformOps`], so
//! the crate builds and is tested while `switchyard-platform` is still being written.

pub mod activity;
pub mod claude;
pub mod generic;
pub mod platform_ops;
pub mod relay_server;
mod traits;
mod types;
mod urlenc;

use std::ffi::OsString;

pub use activity::{ActivityDetector, ActivityEdge, ECHO_GRACE_MS, QUIET_MS};
pub use claude::{ClaudeCodeAdapter, ClaudeSession, TESTED_RANGE, parse_transcript_line};
pub use generic::{GenericAdapter, GenericSession};
pub use platform_ops::{CommandLineTooLong, PlatformOps, SystemPlatform};
pub use relay_server::{
    CardCounts, ClockFn, Delivery, DeliveryKind, DeliverySink, RelayServer, TokenRegistry,
};
pub use traits::{AgentAdapter, AgentSession};
pub use types::{
    AdapterError, AdapterNotice, AdapterOutput, AgentProbe, LaunchKind, LaunchRequest, LaunchSpec,
    MetadataSource, MetadataUpdate, ProbeContext, PtySize, RelayRegistration, SessionEvidence,
    SettingsLookup,
};

/// The complete child environment: `base_env` plus `TERM`, `COLORTERM` and
/// `SWITCHYARD_CARD_ID` (`adapter.md` section 5.4). Any earlier value of those three is
/// replaced. The token is never in the environment.
pub(crate) fn launch_env(
    base_env: &[(OsString, OsString)],
    card_id: &str,
) -> Vec<(OsString, OsString)> {
    const OURS: [&str; 3] = ["TERM", "COLORTERM", "SWITCHYARD_CARD_ID"];
    let mut env: Vec<(OsString, OsString)> = base_env
        .iter()
        .filter(|(k, _)| !OURS.iter().any(|o| k == std::ffi::OsStr::new(o)))
        .cloned()
        .collect();
    env.push(("TERM".into(), "xterm-256color".into()));
    env.push(("COLORTERM".into(), "truecolor".into()));
    env.push(("SWITCHYARD_CARD_ID".into(), card_id.into()));
    env
}

/// Remove `files_written` and their directory (the runtime dir) if it is then empty.
/// Idempotent. Touches nothing outside the files the launch wrote.
pub(crate) fn remove_launch_files(spec: &LaunchSpec) -> Result<(), AdapterError> {
    let mut dir = None;
    for f in &spec.files_written {
        match std::fs::remove_file(f) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        dir = dir.or_else(|| f.parent().map(std::path::Path::to_path_buf));
    }
    if let Some(dir) = dir {
        match std::fs::remove_dir(&dir) {
            Ok(()) => {}
            // Gone already, or something we did not write is still in it: leave it.
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
