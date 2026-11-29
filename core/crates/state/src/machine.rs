//! Machine input, output and configuration types (`state-machine.md` section 3).

use serde::{Deserialize, Serialize};

use crate::wire::{
    EpochMs, MachineEvent, NotificationKind, SessionState, SessionStatus, TimerKind,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlight {
    pub tool_use_id: Option<String>,
    pub tool_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimerSlot {
    pub armed: bool,
    pub generation: u64,
}

/// Defaults are those of the settings in `commands.md` section 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineConfig {
    pub silence_ms: u64,
    pub tool_timeout_ms: u64,
    pub failure_threshold: u32,
    pub startup_notice_ms: u64,
    pub degraded_after_ms: u64,
}

impl Default for MachineConfig {
    fn default() -> Self {
        Self {
            silence_ms: 300_000,
            tool_timeout_ms: 900_000,
            failure_threshold: 5,
            startup_notice_ms: 10_000,
            degraded_after_ms: 60_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineInput {
    pub at: EpochMs,
    pub event: MachineEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Disposition {
    Applied,
    Ignored,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Effect {
    StartTimer {
        timer: TimerKind,
        generation: u64,
        after_ms: u64,
    },
    CancelTimer {
        timer: TimerKind,
        generation: u64,
    },
    Notify {
        kind: NotificationKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepOutput {
    pub changed: bool,
    pub signal_changed: bool,
    pub previous: SessionState,
    pub status: SessionStatus,
    pub notices_changed: bool,
    pub effects: Vec<Effect>,
    pub disposition: Disposition,
    pub row: Option<&'static str>,
    pub via: Option<&'static str>,
}
