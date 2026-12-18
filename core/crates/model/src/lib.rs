//! `switchyard-model`: every wire DTO of `commands.md` and `events.md`, and `CoreError`.
//! Re-exports the state types of `switchyard-state` and never redefines them.
//!
//! Contract: `docs/contracts/commands.md` sections 1 to 4, `docs/contracts/events.md`
//! sections 3 and 4. Owner: core-engineer.
//!
//! Wire format (`commands.md` section 1): `camelCase` fields, string enums, tagged unions
//! with a `kind` tag, epoch milliseconds, requests reject unknown fields.

pub mod entities;
pub mod error;
pub mod events;
pub mod ids;
pub mod requests;
pub mod serde_helpers;
pub mod settings;
pub mod types;

pub use entities::*;
pub use requests::*;
pub use settings::{
    CardDetailMode, DEFAULT_TERMINAL_APP, NotificationSwitches, NotificationSwitchesPatch,
    Settings, SettingsPatch, VIEW_SPACE_FILTER_MAX,
};

pub use error::{ConfirmationKind, CoreError, ErrorCode, ErrorDetails, GitHubProblem};
pub use events::{
    CardNoticesEvent, CardRemoteControlEvent, CardStatusEvent, CauseSource, DataChange,
    DataChangeOp, DataChangedEvent, DataEntity, DetachReason, ExitOutcome, FocusCardEvent,
    FocusReason, KeepAwakeEvent, NotificationEvent, QuitRequestedEvent, SessionExitedEvent,
    SessionMetadataEvent, ShellEvent, StatusCause, TerminalFrame,
};
pub use ids::{
    AttachmentId, BUILTIN_DEFAULT_PROFILE, BoardId, BoardNoteId, CardId, ClaudeProfileId, Color,
    DirectoryId, LaunchId, NoteId, RepositoryId, SessionId, TagId, ViewId, WorktreeId,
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
