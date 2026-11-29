//! `switchyard-app`: `AppCore` (session manager, timers and `TestClock`, quit flow, notices).
//! Does not depend on `tauri`.
//!
//! Contract: `docs/contracts/commands.md` section 5 (and sections 1 to 4 for the commands).
//! Owner: core-engineer.
//!
//! SKELETON: the configuration types, the sink traits, `CoreEvent` and `FrameSinkClosed` are
//! real definitions. `AppCore::open` and the other methods are stubs. The one-method-per-command
//! API of `commands.md` section 4 is not declared yet, because its request types (in
//! `switchyard-model`) do not exist yet.

mod clock;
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
