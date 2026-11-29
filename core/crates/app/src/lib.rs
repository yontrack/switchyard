//! `switchyard-app`: `AppCore` (session manager, timers and `TestClock`, quit flow, notices).
//! Does not depend on `tauri`.
//!
//! Contract: `docs/contracts/commands.md` section 5 (and sections 1 to 4 for the commands).
//! Owner: core-engineer.
//!
//! STATE: the configuration types, the sink traits, `CoreEvent` and `FrameSinkClosed` are
//! real definitions. The one-method-per-command API (`commands.rs`) is declared with the
//! contract's request and result types, but every body is a stub that returns the
//! "not implemented" `CoreError`, and so are `AppCore::open` and the other methods of `core.rs`.
//! Round 2 of Phase 2 writes the behaviour.

mod clock;
mod commands;
mod config;
mod core;
mod events;

pub use clock::ClockSource;
#[cfg(feature = "test-clock")]
pub use clock::TestClock;
pub use config::{AgentPolicy, AppCoreConfig};
pub use core::AppCore;
#[cfg(feature = "test-clock")]
pub use core::DeliveryCounts;
pub use events::{CoreEvent, Dialogs, EventSink, FrameSink, FrameSinkClosed, SystemNotifier};
