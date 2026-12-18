//! Event payloads and terminal frames (`events.md` sections 3 and 4).

use serde::{Deserialize, Serialize};
use switchyard_state::{
    CardNotice, EpochMs, ExitSummary, MachineEventType, NotificationKind, SessionState,
    SessionStatus,
};

use crate::entities::{RemoteControlStatus, ShellInfo};
use crate::ids::{CardId, LaunchId, SessionId};
use crate::types::SessionMetadata;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CauseSource {
    Hook,
    StatusLine,
    Transcript,
    Terminal,
    Process,
    Timer,
    App,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCause {
    pub event: MachineEventType,
    pub source: CauseSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardStatusEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub session_id: SessionId,
    pub launch_id: LaunchId,
    pub previous_state: SessionState,
    pub status: SessionStatus,
    pub cause: StatusCause,
    pub at: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardNoticesEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub notices: Vec<CardNotice>,
    pub at: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRemoteControlEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub remote_control: RemoteControlStatus,
    pub at: EpochMs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMetadataEvent {
    pub seq: u64,
    pub metadata: SessionMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExitOutcome {
    Ended,
    /// An app quit (T28e) or a process lost at start-up (T29), issue #26.
    Stopped,
    Failed,
}

impl ExitOutcome {
    /// The outcome of a launch whose card is now in `state` (`events.md` `sy:session-exited`,
    /// `schema.md` section 3g): `failed`, `stopped`, else `ended`.
    pub fn of_state(state: switchyard_state::SessionState) -> ExitOutcome {
        match state {
            switchyard_state::SessionState::Failed => ExitOutcome::Failed,
            switchyard_state::SessionState::Stopped => ExitOutcome::Stopped,
            _ => ExitOutcome::Ended,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionExitedEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub session_id: SessionId,
    pub launch_id: LaunchId,
    pub outcome: ExitOutcome,
    pub exit: ExitSummary,
    pub resumable: bool,
    pub restartable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub shown_by_system: bool,
    pub at: EpochMs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FocusReason {
    NotificationActivated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusCardEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub reason: FocusReason,
    pub at: EpochMs,
}

/// `sy:keep-awake`: the number of sessions keeping the computer awake changed
/// (`Settings.keepAwake`, issue #11). `0` while the setting is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepAwakeEvent {
    pub seq: u64,
    pub sessions: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataEntity {
    Board,
    Card,
    Tag,
    Settings,
    Worktree,
    ClaudeProfile,
    /// The recent flag messages changed; always `ids: []` (`commands.md` section 4.16).
    FlagMessages,
    /// A card's notes changed; `ids` is `[cardId]` (`commands.md` section 4.17).
    CardNotes,
    /// A space's notes changed; `ids` is `[boardId]` (`commands.md` section 4.19).
    BoardNotes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataChangeOp {
    Upsert,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataChange {
    pub entity: DataEntity,
    pub ids: Vec<String>,
    pub op: DataChangeOp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataChangedEvent {
    pub seq: u64,
    pub changes: Vec<DataChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuitRequestedEvent {
    pub seq: u64,
    pub live_session_count: u32,
    pub card_ids: Vec<CardId>,
    /// The cards whose shell is running a command (`commands.md` section 4.20), possibly also
    /// in `card_ids`.
    pub busy_shell_card_ids: Vec<CardId>,
}

/// `sy:shell`: a card's shell started (`Some`) or ended (`None`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellEvent {
    pub seq: u64,
    pub card_id: CardId,
    pub shell: Option<ShellInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DetachReason {
    Replaced,
    Requested,
    SessionGone,
}

/// `data` fields are base64 (RFC 4648, padded).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TerminalFrame {
    Snapshot {
        seq: u64,
        cols: u16,
        rows: u16,
        data: String,
    },
    Output {
        seq: u64,
        data: String,
    },
    Resized {
        seq: u64,
        cols: u16,
        rows: u16,
    },
    Exited {
        seq: u64,
        exit: ExitSummary,
    },
    Detached {
        seq: u64,
        reason: DetachReason,
    },
}

// Written by hand: `data` is terminal content (what the CLI printed, with prompts and replies)
// and must not reach a log. Lengths only.
impl std::fmt::Debug for TerminalFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TerminalFrame::Snapshot {
                seq,
                cols,
                rows,
                data,
            } => f
                .debug_struct("Snapshot")
                .field("seq", seq)
                .field("cols", cols)
                .field("rows", rows)
                .field("data_len", &data.len())
                .finish(),
            TerminalFrame::Output { seq, data } => f
                .debug_struct("Output")
                .field("seq", seq)
                .field("data_len", &data.len())
                .finish(),
            TerminalFrame::Resized { seq, cols, rows } => f
                .debug_struct("Resized")
                .field("seq", seq)
                .field("cols", cols)
                .field("rows", rows)
                .finish(),
            TerminalFrame::Exited { seq, exit } => f
                .debug_struct("Exited")
                .field("seq", seq)
                .field("exit", exit)
                .finish(),
            TerminalFrame::Detached { seq, reason } => f
                .debug_struct("Detached")
                .field("seq", seq)
                .field("reason", reason)
                .finish(),
        }
    }
}
