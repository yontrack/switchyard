//! `switchyard-state`: the pure session state machine and the state wire types.
//!
//! Contract: `docs/contracts/state-machine.md` (sections 3 and 4). Owner: adapter-engineer.
//!
//! SKELETON: the wire types and the machine's input and output types are real definitions.
//! `SessionMachine` (the transition table, rule bookkeeping, timers, notifications) is not
//! written yet.

mod machine;
mod wire;

pub use machine::{
    Disposition, Effect, InFlight, MachineConfig, MachineInput, StepOutput, TimerSlot,
};
pub use wire::{
    CardNotice, EpochMs, ExitSummary, MachineEvent, MachineEventType, NotificationKind,
    SessionState, SessionStatus, SignalMode, StopRequester, StuckReason, TimerKind, ToolInFlight,
};
