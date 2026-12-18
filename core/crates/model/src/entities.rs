//! Entities and results of `commands.md` sections 3 and 4 (boards, cards, directories,
//! sessions, views, agents, totals). Request types are in `requests.rs`.
//!
//! Every struct is `camelCase`; `T | null` fields are plain `Option<T>` and always
//! serialised (`commands.md` section 1). Types that also appear in requests
//! (`CardDirectoryInput`, `CardFilter`, `WorktreeRemoveConfirmation`, `CostScope`) reject
//! unknown fields.

use std::ops::Deref;

use serde::{Deserialize, Serialize};
use switchyard_state::{CardNotice, EpochMs, ExitSummary, SessionStatus};

use crate::error::GitHubProblem;
use crate::ids::{
    AttachmentId, BoardId, BoardNoteId, CardId, ClaudeProfileId, Color, DirectoryId, LaunchId,
    NoteId, RepositoryId, SessionId, TagId, ViewId, WorktreeId,
};
use crate::settings::Settings;
use crate::types::{AdapterCapabilities, AgentKind, ModelInfo, PermissionMode, WorktreeInfo};
use switchyard_state::SessionState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub id: BoardId,
    pub name: String,
    pub position: u32,
    pub archived_at: Option<EpochMs>,
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
    /// Non-archived cards.
    pub card_count: u32,
    /// By position (`commands.md` section 4.2).
    pub repositories: Vec<BoardRepository>,
    /// `None`: the app default (`Settings.default_claude_profile_id`), `commands.md` 4.14.
    pub claude_profile_id: Option<ClaudeProfileId>,
    /// `commands.md` section 4.15.
    pub instructions: Instructions,
    /// `true`: `Settings.instructions` is not used for this board's sessions.
    pub ignore_global_instructions: bool,
    /// One or two characters shown on the space's icon; `None`: derived from the name
    /// (`commands.md` section 4.2, "Space icon").
    pub icon_text: Option<String>,
    /// The icon's background, lowercase `#rrggbb`; `None`: derived from the ID.
    pub icon_color: Option<Color>,
}

/// Instructions of one level (`commands.md` section 4.15): inline text, a git repository
/// source, or both.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Instructions {
    /// Inline Markdown, stored as given; at most 262144 UTF-8 bytes.
    pub text: String,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub source: Option<InstructionSource>,
}

/// A git repository source (`commands.md` section 4.15). `ref` on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstructionSource {
    pub url: String,
    /// A branch or tag; `None`: the remote's default branch.
    #[serde(
        rename = "ref",
        deserialize_with = "crate::serde_helpers::required_option::deserialize"
    )]
    pub r#ref: Option<String>,
    /// Relative to the repository root, `/`-separated; `''` is the root.
    pub path: String,
}

/// `Instructions` levels of a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstructionLevel {
    Global,
    Board,
}

/// `instructions_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstructionsPreview {
    pub text: String,
    pub bytes: u64,
    /// More than 32768 bytes.
    pub over_warning: bool,
    /// More than 262144 bytes: a launch would be refused.
    pub over_limit: bool,
    pub sources: Vec<InstructionSourceStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstructionSourceStatus {
    pub level: InstructionLevel,
    pub url: String,
    #[serde(rename = "ref")]
    pub r#ref: Option<String>,
    pub path: String,
    pub commit: Option<String>,
    pub fetched_at: Option<EpochMs>,
    pub error: Option<String>,
}

/// One source of a launch's instructions, as recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchInstructionSource {
    pub level: InstructionLevel,
    pub url: String,
    #[serde(rename = "ref")]
    pub r#ref: Option<String>,
    pub path: String,
    pub commit: Option<String>,
}

/// Recorded per launch; the text itself is not stored (`schema.md` section 3e).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchInstructions {
    /// Lowercase hex SHA-256 of the composed text's UTF-8 bytes.
    pub sha256: String,
    pub bytes: u64,
    pub sources: Vec<LaunchInstructionSource>,
}

/// A repository configured on a board (`commands.md` section 4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardRepository {
    pub id: RepositoryId,
    pub board_id: BoardId,
    /// Dense from 0 within the board.
    pub position: u32,
    /// The repository top level (`git rev-parse --show-toplevel`).
    pub path: String,
    /// `None`: the UI shows the folder name.
    pub display_name: Option<String>,
    /// `None`: the repository HEAD when the worktree is created.
    pub base_ref: Option<String>,
    /// Default `sy/`; may be empty.
    pub branch_prefix: String,
    /// At most one per board.
    pub primary: bool,
}

/// An entry of `board_create.repositories` and `board_repository_add`. No tri-state field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardRepositoryInput {
    /// Any folder inside a git repository; stored as its top level.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    /// Absent = `sy/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_prefix: Option<String>,
    /// Absent = `false`; `true` moves the flag to this repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
}

/// Tri-state per `commands.md` section 1 (absent = unchanged, `null` = clear, value = set).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardRepositoryPatch {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub display_name: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub base_ref: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_helpers::not_null::deserialize"
    )]
    pub branch_prefix: Option<String>,
}

/// A named Claude configuration directory (`commands.md` section 4.14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeProfile {
    pub id: ClaudeProfileId,
    /// Trimmed, 1 to 100 characters, unique ignoring case.
    pub name: String,
    /// Absolute, `~` expanded, not canonicalised.
    pub config_dir: String,
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
}

/// `claude_profile_update`: no nullable field, absent = unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaudeProfilePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: TagId,
    pub name: String,
    pub color: Color,
}

/// The board's non-archived cards, in card order (`commands.md` section 3); the UI groups
/// them into the five state columns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardView {
    pub seq: u64,
    pub board: Board,
    pub cards: Vec<CardSummary>,
}

/// A command the core will type once the card waits for me (`commands.md` section 4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteControlPending {
    Connect,
    OpenPanel,
}

/// Remote Control as computed by the core (`commands.md` section 4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteControlStatus {
    /// The card's switch.
    pub requested: bool,
    /// The CLI said Remote Control is connected; false when not live.
    pub active: bool,
    /// Live cards only.
    pub pending: Option<RemoteControlPending>,
}

/// Everything the card face and filters need.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSummary {
    pub id: CardId,
    pub board_id: BoardId,
    pub title: String,
    pub color: Option<Color>,
    pub tag_ids: Vec<TagId>,
    /// `commands.md` section 4.16; never changed by the state machine, archive or move.
    pub flagged: bool,
    /// `None` when not flagged, or flagged without a message. User text: never logged.
    pub flag_message: Option<String>,
    /// `commands.md` section 4.18; never changed by the state machine, archive or move.
    pub favourite: bool,
    pub agent: AgentKind,
    /// The requested alias or ID; `None` is the CLI default.
    pub model: Option<String>,
    /// Last seen from the CLI.
    pub resolved_model: Option<ModelInfo>,
    pub status: SessionStatus,
    /// Machine notices and core notices.
    pub notices: Vec<CardNotice>,
    /// Remote Control (`commands.md` section 4.7).
    pub remote_control: RemoteControlStatus,
    /// First launch of the current session.
    pub session_started_at: Option<EpochMs>,
    /// The effective working directory.
    pub primary_path: Option<String>,
    /// The primary directory's branch (`commands.md` section 4.4 branch rule); `None` when it
    /// has none.
    pub branch_name: Option<String>,
    /// The GitHub issue the card was imported from (`commands.md` section 4.12); `None` for
    /// cards created by hand.
    pub issue: Option<CardIssue>,
    /// How many files are attached to the draft prompt (`commands.md` section 4.13).
    pub attachment_count: u32,
    /// How many notes the card has, archived cards included (`commands.md` section 4.17).
    pub note_count: u32,
    /// Repository roots or directories of all card directories.
    pub repository_paths: Vec<String>,
    /// An API-equivalent estimate (`commands.md` section 4.10 rule), never a bill.
    pub cost_usd: Option<f64>,
    pub has_session: bool,
    pub resumable: bool,
    /// For an ended, stopped or failed card, `resumable || restartable`.
    pub restartable: bool,
    /// `seq` of the last `sy:card-status` or `sy:card-notices` for this card in this app run;
    /// 0 if none (`events.md` section 2).
    pub live_seq: u64,
    pub archived_at: Option<EpochMs>,
    /// The card's order key (`commands.md` section 3); never changes.
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
}

/// Set by `issues_import` only, never changed afterwards (`commands.md` section 4.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardIssue {
    /// `owner/name`, as gh returned it.
    pub repo: String,
    pub number: u64,
    pub url: String,
}

/// `CardDetail extends CardSummary`: the summary's fields sit at the top level on the wire.
/// In Rust they are in `summary`, which `Deref` exposes, so `detail.title` reads as it
/// would on a flat struct.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDetail {
    #[serde(flatten)]
    pub summary: CardSummary,
    pub draft_prompt: String,
    /// `None` is the CLI default.
    pub permission_mode: Option<PermissionMode>,
    /// The argv for the Generic adapter.
    pub generic_command: Option<Vec<String>>,
    /// A draft that follows its board: computed from the board (`commands.md` section 4.4).
    pub directories: Vec<CardDirectory>,
    /// `false`: explicit directories (cards created before revision 4).
    pub uses_board_repositories: bool,
    /// Files attached to the draft prompt, in the order they were added (`commands.md`
    /// section 4.13).
    pub attachments: Vec<CardAttachment>,
    /// The current session's recorded profile directory (`commands.md` 4.14); `None`: no
    /// session, or the Default profile.
    pub claude_config_dir: Option<String>,
}

// Written by hand: the draft prompt, the generic command and the title are user content and
// must not reach a log through `{:?}`.
impl std::fmt::Debug for CardDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardDetail")
            .field("id", &self.summary.id)
            .field("board_id", &self.summary.board_id)
            .field("title_len", &self.summary.title.len())
            .field("draft_prompt_len", &self.draft_prompt.len())
            .field(
                "generic_command_args",
                &self.generic_command.as_ref().map(Vec::len),
            )
            .field("directories", &self.directories.len())
            .field("attachments", &self.attachments.len())
            .finish_non_exhaustive()
    }
}

impl Deref for CardDetail {
    type Target = CardSummary;
    fn deref(&self) -> &CardSummary {
        &self.summary
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryMode {
    InPlace,
    NewWorktree,
}

/// `CardDirectory.role` and `CardDirectoryInput.role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryRole {
    Primary,
    Additional,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDirectory {
    pub id: DirectoryId,
    pub role: DirectoryRole,
    /// 0 for primary; additional from 0 in order.
    pub position: u32,
    /// What the user chose (a directory or repository).
    pub path: String,
    pub mode: DirectoryMode,
    /// `newWorktree` only.
    pub branch_name: Option<String>,
    /// `newWorktree` only; `None` is the repository HEAD at creation.
    pub base_ref: Option<String>,
    /// Set once created.
    pub worktree: Option<WorktreeInfo>,
    /// The worktree path if created, else `path`.
    pub effective_path: String,
    /// The board repository it comes from; `None` for explicit directories.
    pub board_repository_id: Option<RepositoryId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardDirectoryInput {
    pub role: DirectoryRole,
    pub path: String,
    pub mode: DirectoryMode,
    /// Required for `newWorktree`; validated with `git check-ref-format`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
}

/// `SessionRecord.cliSessionConfirmedBy` (first session evidence, `commands.md` section 4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EvidenceKind {
    SessionStart,
    Hook,
    StatusLine,
    Transcript,
}

/// `LaunchRecord.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchRecordKind {
    Fresh,
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRecord {
    pub id: LaunchId,
    pub kind: LaunchRecordKind,
    pub spawned_at: EpochMs,
    pub session_start_at: Option<EpochMs>,
    pub exited_at: Option<EpochMs>,
    pub exit: Option<ExitSummary>,
    pub degraded: bool,
    pub cli_version: Option<String>,
    /// `commands.md` section 4.15; `None`: no instructions were passed.
    pub instructions: Option<LaunchInstructions>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub id: SessionId,
    pub card_id: CardId,
    pub agent: AgentKind,
    pub cli_session_id: Option<String>,
    pub cli_session_confirmed_by: Option<EvidenceKind>,
    pub created_at: EpochMs,
    pub ended_at: Option<EpochMs>,
    /// Recorded at creation (`commands.md` 4.14); `None`: Default profile or Generic.
    pub claude_config_dir: Option<String>,
    pub launches: Vec<LaunchRecord>,
}

/// `CardFilter.tagMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TagMode {
    Any,
    All,
}

/// Every field is optional.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardFilter {
    /// Case-insensitive substring of title or draft prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_ids: Option<Vec<TagId>>,
    /// Default `any`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_mode: Option<TagMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub states: Option<Vec<SessionState>>,
    /// Matches `card.model` or `resolvedModel.id`, exact, case-insensitive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    /// Matches any of `repositoryPaths`, exact path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_ids: Option<Vec<BoardId>>,
    /// Only ended, stopped or failed cards whose `status.since` is within this window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_within_ms: Option<u64>,
    /// `true`: flagged cards only; `false`: unflagged cards only; absent: both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flagged: Option<bool>,
    /// `true`: favourite cards only; `false`: the others only; absent: both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favourite: Option<bool>,
    /// Default false; archived boards' cards count as archived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_archived: Option<bool>,
}

/// Every view is built in and shown as a list (`commands.md` sections 3 and 4.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// One of the six built-in IDs (`builtin:needsMe`, ...).
    pub id: ViewId,
    pub name: String,
    pub filter: CardFilter,
    pub position: u32,
    /// Cards matching now, over every board (never limited by `Settings.viewSpaceFilter`).
    pub count: u32,
    /// True for `builtin:needsMe` when `count > 0`.
    pub highlight: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub kind: AgentKind,
    pub display_name: String,
    /// The program was found.
    pub available: bool,
    pub program_path: Option<String>,
    pub version: Option<String>,
    pub version_tested: bool,
    /// For example `2.1.273 – 2.1.326`.
    pub tested_range: Option<String>,
    pub capabilities: AdapterCapabilities,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostTotal {
    pub usd: f64,
    pub card_count: u32,
    pub cards_with_cost: u32,
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CostScope {
    Board {
        board_id: BoardId,
    },
    /// `board_ids`: as `view_cards` (`commands.md` section 4.6).
    View {
        view_id: ViewId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        board_ids: Option<Vec<BoardId>>,
    },
}

/// A tab of the Settings dialog, as the start-up scene names it (`commands.md` section 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsTab {
    General,
    Profiles,
    Instructions,
    Notifications,
    Tools,
}

/// The dialog the UI opens once the snapshot is applied (`commands.md` section 4.1, issue #10).
/// Test mode only, from the start-up scene's `openDialog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum StartupDialog {
    Settings {
        tab: SettingsTab,
    },
    BoardSettings {
        board_id: BoardId,
    },
    /// Board settings with its "Preview effective instructions" dialog open.
    InstructionsPreview {
        board_id: BoardId,
    },
}

impl StartupDialog {
    /// The board the dialog names, if any.
    #[must_use]
    pub fn board_id(&self) -> Option<&BoardId> {
        match self {
            Self::Settings { .. } => None,
            Self::BoardSettings { board_id } | Self::InstructionsPreview { board_id } => {
                Some(board_id)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    /// The last event `seq` assigned before the snapshot (`events.md` section 2).
    pub seq: u64,
    /// Non-archived, by position.
    pub boards: Vec<Board>,
    /// The six built-ins, by position, counts over every board.
    pub views: Vec<View>,
    pub tags: Vec<Tag>,
    pub settings: Settings,
    /// By name, case-insensitive; the built-in Default is not listed (`commands.md` 4.14).
    pub claude_profiles: Vec<ClaudeProfile>,
    pub agents: Vec<AgentInfo>,
    /// The card the UI opens once the snapshot is applied. `AppCore` always answers `None`; the
    /// app binary fills it from the test-mode start-up scene (`commands.md` section 5).
    pub startup_card: Option<CardId>,
    /// The dialog the UI opens after `startup_card`. `AppCore` always answers `None`; the app
    /// binary fills it from the test-mode start-up scene's `openDialog` (`commands.md` section 5).
    pub startup_dialog: Option<StartupDialog>,
    /// Sessions keeping the computer awake now (`Settings.keepAwake`); `0` while it is off.
    pub keep_awake_sessions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStartResult {
    pub session_id: SessionId,
    pub launch_id: LaunchId,
    /// `starting`.
    pub status: SessionStatus,
    /// `sharedWorkingDirectory`, `cliVersionUntested`; also delivered by `sy:card-notices`.
    pub warnings: Vec<CardNotice>,
}

/// The inline result of `terminal_attach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalAttachResult {
    pub attachment_id: String,
    pub launch_id: LaunchId,
}

/// A card's shell (`commands.md` section 4.20): a plain interactive shell in its primary
/// directory, not a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellInfo {
    pub card_id: CardId,
    /// Absolute path of the directory the shell started in.
    pub cwd: String,
    /// The shell's file name, for display.
    pub program: String,
    pub started_at: EpochMs,
}

/// The inline result of `shell_attach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellAttachResult {
    pub attachment_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryInfo {
    pub path: String,
    pub exists: bool,
    pub is_directory: bool,
    pub git_root: Option<String>,
    pub current_branch: Option<String>,
    pub is_worktree: bool,
}

/// `WorktreeRemoveConfirmation.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorktreeConfirmationKind {
    RemoveWorktree,
    RemoveDirtyWorktree,
}

/// A confirmation token is a secret of the call: never log it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorktreeRemoveConfirmation {
    pub kind: WorktreeConfirmationKind,
    pub token: String,
}

impl std::fmt::Debug for WorktreeRemoveConfirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeRemoveConfirmation")
            .field("kind", &self.kind)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// `WorktreesRemoveConfirmation.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorktreesConfirmationKind {
    RemoveWorktrees,
    RemoveDirtyWorktrees,
}

/// A confirmation token is a secret of the call: never log it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorktreesRemoveConfirmation {
    pub kind: WorktreesConfirmationKind,
    pub token: String,
}

impl std::fmt::Debug for WorktreesRemoveConfirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreesRemoveConfirmation")
            .field("kind", &self.kind)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// The worktrees of which cards `worktrees_remove` removes (`commands.md` section 4.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum WorktreesScope {
    Card {
        card_id: CardId,
    },
    /// 1 to 1,000 IDs, archived or not (issue #26; replaced the `column` scope).
    Cards {
        card_ids: Vec<CardId>,
    },
    Board {
        board_id: BoardId,
    },
}

/// One worktree `worktrees_remove` lists or removes. The path is never logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRemovalItem {
    pub worktree_id: WorktreeId,
    pub card_id: CardId,
    pub path: String,
    pub branch: String,
    pub dirty: bool,
    pub changed_files: u32,
}

impl std::fmt::Debug for WorktreeRemovalItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeRemovalItem")
            .field("worktree_id", &self.worktree_id)
            .field("card_id", &self.card_id)
            .field("dirty", &self.dirty)
            .field("changed_files", &self.changed_files)
            .finish_non_exhaustive()
    }
}

/// A worktree `worktrees_remove` could not remove.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRemovalFailure {
    pub worktree_id: WorktreeId,
    pub path: String,
    pub message: String,
}

impl std::fmt::Debug for WorktreeRemovalFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeRemovalFailure")
            .field("worktree_id", &self.worktree_id)
            .finish_non_exhaustive()
    }
}

/// The result of `worktrees_remove`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreesRemoveResult {
    pub removed: Vec<WorktreeId>,
    pub kept_dirty: Vec<WorktreeId>,
    pub skipped_card_ids: Vec<CardId>,
    pub failed: Vec<WorktreeRemovalFailure>,
}

// ---- 4.12 GitHub issues imported as cards ---------------------------------------------

/// One board repository resolved to GitHub (`github_repositories_list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepository {
    pub repository_id: RepositoryId,
    /// `owner/name`; `None` when it does not resolve.
    pub repo: Option<String>,
    /// Non-null iff `repo` is null: `notGitHub` or `failed`.
    pub problem: Option<GitHubProblem>,
}

/// `github_issues_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubIssuePage {
    /// `owner/name`.
    pub repo: String,
    /// Open issues only, never pull requests, newest first.
    pub issues: Vec<GitHubIssue>,
    /// More issues match than `limit`.
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubIssue {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// Label names.
    pub labels: Vec<String>,
    /// The milestone title; `None` without one.
    pub milestone: Option<String>,
    pub created_at: EpochMs,
    /// A card of the repository's board, archived included, has this issue.
    pub on_board: bool,
}

/// An open milestone of `github_milestones_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubMilestone {
    /// What `github_issues_list` takes as `milestone`.
    pub number: u64,
    pub title: String,
}

/// `issues_import_options`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuesImportOptions {
    /// The template history, most recent first; never empty.
    pub templates: Vec<String>,
}

/// `issues_import`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuesImportResult {
    /// Created, in request order.
    pub cards: Vec<CardSummary>,
    /// Issue numbers already on the board, in request order.
    pub skipped: Vec<u64>,
}

// ---- 4.13 Attachments on the draft prompt ----------------------------------------------

/// `CardAttachment.kind`: by extension, case-insensitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentKind {
    Image,
    Pdf,
    Other,
}

/// `CardAttachment.warning`: the file is attached anyway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentWarning {
    /// A binary the agent's Read tool refuses (a NUL byte in the first 8 KiB).
    UnreadableFormat,
    /// A text file over 256 KiB.
    TextTooLarge,
}

/// A private note on a card (`commands.md` section 4.17). The body is user text: `Debug` prints
/// its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardNote {
    pub id: NoteId,
    pub card_id: CardId,
    /// As typed, not trimmed.
    pub body: String,
    pub created_at: EpochMs,
    /// Equal to `created_at` until the body changes.
    pub updated_at: EpochMs,
}

impl std::fmt::Debug for CardNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardNote")
            .field("id", &self.id)
            .field("card_id", &self.card_id)
            .field("body_len", &self.body.len())
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// A note on a space (`commands.md` section 4.19). The body is user text: `Debug` prints its
/// length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardNote {
    pub id: BoardNoteId,
    pub board_id: BoardId,
    /// As typed, not trimmed.
    pub body: String,
    /// Dense from 0 within the space.
    pub position: u32,
    pub created_at: EpochMs,
    /// Equal to `created_at` until the body changes.
    pub updated_at: EpochMs,
}

impl std::fmt::Debug for BoardNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardNote")
            .field("id", &self.id)
            .field("board_id", &self.board_id)
            .field("body_len", &self.body.len())
            .field("position", &self.position)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// Where the title of a card made from a note came from (`commands.md` section 4.19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleSource {
    /// The one-shot Haiku run wrote it.
    Agent,
    /// The run failed, timed out, was unavailable or said nothing usable: the note's first line.
    FirstLine,
}

/// `board_note_start`: the new Draft card and where its title came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardNoteStartResult {
    pub card: CardSummary,
    pub title_source: TitleSource,
}

/// One file attached to a card's draft prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardAttachment {
    pub id: AttachmentId,
    /// File name of the copy, unique on the card (ignoring case).
    pub name: String,
    /// Absolute path of the copy: `<data dir>/attachments/<card id>/<name>`.
    pub path: String,
    pub size_bytes: u64,
    pub kind: AttachmentKind,
    pub warning: Option<AttachmentWarning>,
    pub created_at: EpochMs,
}

/// Where an attachment comes from.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AttachmentSource {
    /// File picker and drag and drop: the core copies the file.
    Path { path: String },
    /// Clipboard paste: base64 bytes.
    Bytes { name: String, data: String },
}

// The bytes are user content.
impl std::fmt::Debug for AttachmentSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AttachmentSource::Path { .. } => f.debug_struct("Path").finish_non_exhaustive(),
            AttachmentSource::Bytes { data, .. } => f
                .debug_struct("Bytes")
                .field("data_len", &data.len())
                .finish_non_exhaustive(),
        }
    }
}

/// `card_attachment_preview`: the bytes of an image attachment, for its thumbnail.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentPreview {
    pub mime_type: String,
    /// Base64.
    pub data: String,
}

impl std::fmt::Debug for AttachmentPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentPreview")
            .field("mime_type", &self.mime_type)
            .field("data_len", &self.data.len())
            .finish()
    }
}
