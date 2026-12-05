//! `switchyard-state`: the pure session state machine and the state wire types.
//!
//! Contract: `docs/contracts/state-machine.md`. Owner: adapter-engineer.
//!
//! The machine reads no clock, file or socket: time enters only through `MachineInput::at`
//! and `timerFired` inputs. Each transition row of section 5.3 is one entry of `rows.rs`,
//! identified by its contract ID; `StepOutput::row` and `via` report those IDs.

mod machine;
mod rows;
mod session;
mod wire;

#[cfg(test)]
mod machine_tests;

pub use machine::{
    Disposition, Effect, InFlight, MachineConfig, MachineInput, StepOutput, TimerSlot,
};
pub use rows::implemented_row_ids;
pub use session::{
    ACTIVITY_NOTIFY_MIN_RUN_MS, PLACEHOLDER_TOOL_USE_ID, STATUS_LINE_GUARD_MS, SessionMachine,
};
pub use wire::{
    CardNotice, EpochMs, ExitSummary, MachineEvent, MachineEventType, NotificationKind,
    SessionState, SessionStatus, SignalMode, StateGroup, StopRequester, StuckReason, TimerKind,
    ToolInFlight,
};
