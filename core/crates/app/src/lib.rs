//! `switchyard-app`: `AppCore` (session manager, timers and `TestClock`, quit flow, notices).
//! Does not depend on `tauri`.
//!
//! Contract: `docs/contracts/commands.md` section 5 (and sections 1 to 4 for the commands),
//! `events.md`, `schema.md`, `state-machine.md` sections 1 to 4 and 6 to 8, `adapter.md`
//! sections 2, 3, 6, 7 and 10. Owner: core-engineer.
//!
//! Layout: `core.rs` opens and restores; `commands/` has one method per command;
//! `session/` is the session manager (one task per live session owning the pseudo-terminal,
//! the screen model, the adapter session and the machine); `hub.rs` is the one lock of live
//! status and `seq`; `timers.rs` and `clock.rs` are the clock seam; `screen.rs` is the
//! in-memory terminal model; `worktree.rs` is worktree creation, recreation and removal.

mod assemble;
mod attachments;
mod awake;
mod board_dirs;
mod clock;
mod commands;
mod config;
mod core;
mod error;
mod events;
mod github;
mod hub;
mod inner;
mod instructions;
pub mod logging;
mod remote_control;
mod screen;
mod session;
mod shell;
mod timers;
mod worktree;

pub use awake::SystemPower;
pub use clock::ClockSource;
#[cfg(feature = "test-clock")]
pub use clock::TestClock;
pub use config::{AgentPolicy, AppCoreConfig};
pub use core::{AppCore, AppDeps};
#[cfg(feature = "test-clock")]
pub use core::{DeliveryCounts, TestFault};
pub use events::{
    CoreEvent, Dialogs, EventSink, FrameSink, FrameSinkClosed, PowerControl, SystemNotifier,
};
pub use github::{GhRunner, GitHubError, GitHubIssueData, GitHubOps, IssueFilter, MilestoneFilter};
pub use remote_control::REMOTE_CONTROL_GRACE_MS;
