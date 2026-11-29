//! `switchyard-model`: every wire DTO of `commands.md` and `events.md`, and `CoreError`.
//! Re-exports the state types of `switchyard-state` and never redefines them.
//!
//! Contract: `docs/contracts/commands.md` sections 1 to 4, `docs/contracts/events.md`
//! sections 3 and 4. Owner: core-engineer.
//!
//! SKELETON: only the types below are defined. The board, column, card, tag, view and
//! settings DTOs, every `<Command>Request` type and `TerminalAttachResult` are not
//! written yet (core-engineer, Phase 2).

pub mod error;
pub mod events;
pub mod ids;
pub mod types;

pub use error::{ConfirmationKind, CoreError, ErrorCode, ErrorDetails};
pub use events::{
    CardNoticesEvent, CardStatusEvent, CauseSource, DataChange, DataChangeOp, DataChangedEvent,
    DataEntity, DetachReason, ExitOutcome, FocusCardEvent, FocusReason, NotificationEvent,
    QuitRequestedEvent, SessionExitedEvent, SessionMetadataEvent, StatusCause, TerminalFrame,
};
pub use ids::{
    BoardId, CardId, Color, ColumnId, DirectoryId, LaunchId, SessionId, TagId, ViewId, WorktreeId,
};
pub use types::{
    AdapterCapabilities, AgentKind, ContextUsage, CostEstimate, CostSource, ModelInfo,
    PermissionMode, RateLimitUsage, SessionMetadata, TokenCounts, TokenSource, WorktreeInfo,
    WorktreeStatus,
};

pub use switchyard_state::{
    CardNotice, EpochMs, ExitSummary, MachineEvent, MachineEventType, NotificationKind,
    SessionState, SessionStatus, SignalMode, StopRequester, StuckReason, TimerKind, ToolInFlight,
};
