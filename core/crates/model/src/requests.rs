//! One `<Command>Request` per command with input (`commands.md` section 1: the command name
//! in PascalCase plus `Request`; fields in the order of the request column of section 4).
//!
//! Every request is `camelCase` and rejects unknown fields. `?: T` is
//! `#[serde(default, skip_serializing_if = "Option::is_none")] Option<T>`; `: T | null`
//! (required, `null` meaningful) uses `required_option`; the tri-state fields exist only in
//! `CardPatch`, `SettingsPatch` and `BoardRepositoryPatch` and use `double_option`.
//!
//! Indices, sizes and counts are `u32`: a negative or oversized value from the UI fails to
//! deserialise, which the Tauri wrapper reports as `invalidArgument` (`commands.md` section 1,
//! unknown fields). The range checks (`1..1000` for terminal sizes) are the core's.
//!
//! Requests that carry prompt text or terminal input (`CardCreateRequest`, `CardPatch`,
//! `SessionResumeRequest`, `SessionWriteRequest`) print only lengths in `Debug`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::entities::{
    AttachmentSource, BoardRepositoryInput, BoardRepositoryPatch, CardDirectoryInput, CardFilter,
    ClaudeProfilePatch, CostScope, Instructions, WorktreeRemoveConfirmation,
    WorktreesRemoveConfirmation, WorktreesScope,
};
use crate::ids::{
    AttachmentId, BoardId, BoardNoteId, CardId, ClaudeProfileId, Color, DirectoryId, NoteId,
    RepositoryId, TagId, ViewId, WorktreeId,
};
use crate::settings::SettingsPatch;
use crate::types::{AgentKind, PermissionMode};

macro_rules! request {
    ($(#[$meta:meta])* $name:ident { $( $(#[$fmeta:meta])* $field:ident : $ty:ty ),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $name {
            $( $(#[$fmeta])* pub $field: $ty, )*
        }
    };
}

// ---- 4.1 App ---------------------------------------------------------------------------

request!(
    /// `app_quit`.
    AppQuitRequest { confirmed: bool }
);
request!(
    /// `dialog_pick_directory`.
    DialogPickDirectoryRequest {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    }
);
request!(
    /// `dialog_pick_files`.
    DialogPickFilesRequest {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    }
);
request!(
    /// `url_open`: a web link clicked in a terminal (issue #21).
    UrlOpenRequest { url: String }
);

// ---- 4.2 Boards ------------------------------------------------------------------------

request!(
    /// `boards_list`.
    BoardsListRequest {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_archived: Option<bool>,
    }
);
request!(
    /// `board_get`.
    BoardGetRequest { board_id: BoardId }
);
request!(BoardCreateRequest {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repositories: Option<Vec<BoardRepositoryInput>>,
});
request!(BoardRenameRequest {
    board_id: BoardId,
    name: String
});
request!(BoardReorderRequest {
    board_id: BoardId,
    to_index: u32
});
request!(BoardArchiveRequest { board_id: BoardId });
request!(BoardUnarchiveRequest { board_id: BoardId });
request!(BoardRepositoryAddRequest {
    board_id: BoardId,
    repository: BoardRepositoryInput,
});
request!(BoardRepositoryUpdateRequest {
    repository_id: RepositoryId,
    patch: BoardRepositoryPatch,
});
request!(BoardRepositoryRemoveRequest {
    repository_id: RepositoryId
});
request!(BoardRepositoryReorderRequest {
    repository_id: RepositoryId,
    to_index: u32,
});
/// `repository_id` is required and nullable: `null` clears the primary flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardRepositorySetPrimaryRequest {
    pub board_id: BoardId,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub repository_id: Option<RepositoryId>,
}

/// `profile_id` is required and nullable: `null` follows the app default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardSetClaudeProfileRequest {
    pub board_id: BoardId,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub profile_id: Option<ClaudeProfileId>,
}

/// `text` and `color` are required and nullable: `null` returns to the derived value
/// (`commands.md` section 4.2, "Space icon").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardSetIconRequest {
    pub board_id: BoardId,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub text: Option<String>,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub color: Option<Color>,
}

/// `ignore_global_instructions` is required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardSetInstructionsRequest {
    pub board_id: BoardId,
    pub instructions: Instructions,
    pub ignore_global_instructions: bool,
}

// ---- 4.4 Cards -------------------------------------------------------------------------

request!(CardGetRequest { card_id: CardId });

/// `card_create`. No tri-state field. `model` and `permission_mode` are required and
/// nullable: a missing key is an error, `null` is the CLI default.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardCreateRequest {
    pub board_id: BoardId,
    pub title: String,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub model: Option<String>,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub permission_mode: Option<PermissionMode>,
    /// Absent = `''`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_prompt: Option<String>,
    /// Absent = `settings.defaultAgent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    /// Required and non-empty when the agent is `generic`; ignored otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generic_command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_ids: Option<Vec<TagId>>,
    /// Default: the board's primary repository, if any. Every ID must be on `board_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_ids: Option<Vec<RepositoryId>>,
    /// Legacy explicit directories, at most one `primary`; with it `repository_ids` must be
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directories: Option<Vec<CardDirectoryInput>>,
    /// Absent = `settings.defaultRemoteControl` for Claude Code, false for Generic; true with
    /// Generic is `invalidArgument`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_control: Option<bool>,
}

impl fmt::Debug for CardCreateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardCreateRequest")
            .field("board_id", &self.board_id)
            .field("title_len", &self.title.len())
            .field("agent", &self.agent)
            .field(
                "draft_prompt_len",
                &self.draft_prompt.as_ref().map(String::len),
            )
            .finish_non_exhaustive()
    }
}

/// Tri-state per `commands.md` section 1 (absent = unchanged, `null` = clear, value = set).
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardPatch {
    /// Any time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Draft, or ended/stopped/failed and restartable; else `invalidState`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_prompt: Option<String>,
    /// No session yet, else `invalidState`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    /// No session yet.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub generic_command: Option<Option<Vec<String>>>,
    /// No live process; applies to the next launch or resume.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub model: Option<Option<String>>,
    /// No live process; applies to the next launch or resume.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub permission_mode: Option<Option<PermissionMode>>,
    /// Any time (`commands.md` section 4.7); true on a Generic card is `invalidArgument`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_control: Option<bool>,
}

impl fmt::Debug for CardPatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardPatch")
            .field("title", &self.title.as_ref().map(|_| "<set>"))
            .field("draft_prompt", &self.draft_prompt.as_ref().map(|_| "<set>"))
            .field("agent", &self.agent)
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("remote_control", &self.remote_control)
            .finish_non_exhaustive()
    }
}

request!(CardUpdateRequest {
    card_id: CardId,
    patch: CardPatch
});
request!(CardSetRepositoriesRequest {
    card_id: CardId,
    repository_ids: Vec<RepositoryId>,
});
request!(CardSetDirectoriesRequest {
    card_id: CardId,
    directories: Vec<CardDirectoryInput>,
});
request!(
    /// `card_move`: to another board; the card keeps its creation-time place (`commands.md` 4.4).
    CardMoveRequest {
        card_id: CardId,
        to_board_id: BoardId,
    }
);
request!(CardArchiveRequest { card_id: CardId });
request!(
    /// `cards_archive`: 1 to 1,000 IDs, all archived or none (`commands.md` 4.4).
    CardsArchiveRequest { card_ids: Vec<CardId> }
);
request!(
    /// `card_unarchive`: restores the card in its creation-time place.
    CardUnarchiveRequest { card_id: CardId }
);
request!(CardDeleteRequest {
    card_id: CardId,
    confirmed: bool
});
request!(CardSetTagsRequest { card_id: CardId, tag_ids: Vec<TagId> });

/// `card_set_color`: `color` is required, `null` clears it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardSetColorRequest {
    pub card_id: CardId,
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub color: Option<Color>,
}

request!(CardsSearchRequest { filter: CardFilter });

// ---- 4.5 Tags --------------------------------------------------------------------------

request!(TagCreateRequest {
    name: String,
    color: Color
});
request!(
    /// Not tri-state: neither field is nullable.
    TagUpdateRequest {
        tag_id: TagId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<Color>,
    }
);
request!(TagDeleteRequest { tag_id: TagId });

// ---- 4.6 Views -------------------------------------------------------------------------

request!(
    /// `view_cards`. `board_ids` absent or empty: every board (`commands.md` 4.6).
    ViewCardsRequest {
        view_id: ViewId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        board_ids: Option<Vec<BoardId>>,
    }
);

// ---- 4.7 Sessions ----------------------------------------------------------------------

request!(SessionStartRequest {
    card_id: CardId,
    cols: u32,
    rows: u32,
});

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionResumeRequest {
    pub card_id: CardId,
    pub cols: u32,
    pub rows: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

impl fmt::Debug for SessionResumeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionResumeRequest")
            .field("card_id", &self.card_id)
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .field("prompt_len", &self.prompt.as_ref().map(String::len))
            .finish()
    }
}

request!(SessionStopRequest { card_id: CardId });

/// `data` is base64 (RFC 4648, padded) of the bytes xterm.js produced. It can hold typed
/// text, so `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionWriteRequest {
    pub card_id: CardId,
    pub data: String,
}

impl fmt::Debug for SessionWriteRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionWriteRequest")
            .field("card_id", &self.card_id)
            .field("data_len", &self.data.len())
            .finish()
    }
}

request!(SessionResizeRequest {
    card_id: CardId,
    /// 1..=1000, checked by the core.
    cols: u32,
    /// 1..=1000, checked by the core.
    rows: u32,
});
request!(SessionMetadataRequest { card_id: CardId });
request!(SessionHistoryRequest { card_id: CardId });

// ---- 4.8 Terminal ----------------------------------------------------------------------

request!(
    /// The first argument of `terminal_attach`; the channel is the second.
    TerminalAttachRequest {
        card_id: CardId,
        cols: u32,
        rows: u32,
    }
);
request!(TerminalDetachRequest {
    attachment_id: String
});
request!(TerminalAckRequest {
    attachment_id: String,
    seq: u64,
});

// ---- 4.20 A shell in a card's worktree ---------------------------------------------------

request!(ShellOpenRequest {
    card_id: CardId,
    cols: u16,
    rows: u16,
});
request!(
    /// The first argument of `shell_attach`; the channel is the second.
    ShellAttachRequest {
        card_id: CardId,
        cols: u16,
        rows: u16,
    }
);
request!(ShellDetachRequest {
    attachment_id: String
});
request!(ShellAckRequest {
    attachment_id: String,
    seq: u64,
});
/// `shell_write`: `data` is base64 terminal input, so `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShellWriteRequest {
    pub card_id: CardId,
    pub data: String,
}

impl fmt::Debug for ShellWriteRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShellWriteRequest")
            .field("card_id", &self.card_id)
            .field("data_len", &self.data.len())
            .finish()
    }
}
request!(ShellResizeRequest {
    card_id: CardId,
    cols: u16,
    rows: u16,
});
request!(ShellCloseRequest {
    card_id: CardId,
    confirmed: bool,
});

// ---- 4.9 Repositories and worktrees ---------------------------------------------------

request!(DirectoryInspectRequest { path: String });
request!(WorktreeListRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repo_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card_id: Option<CardId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    include_removed: Option<bool>,
});
request!(WorktreeStatusRequest {
    worktree_id: WorktreeId
});
request!(WorktreeCreateRequest {
    card_id: CardId,
    directory_id: DirectoryId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recreate_branch: Option<bool>,
});
request!(WorktreeRemoveRequest {
    worktree_id: WorktreeId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    confirmation: Option<WorktreeRemoveConfirmation>,
});
request!(WorktreesRemoveRequest {
    scope: WorktreesScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    confirmation: Option<WorktreesRemoveConfirmation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keep_dirty: Option<bool>,
});

// ---- 4.10 Costs and 4.11 Settings ------------------------------------------------------

request!(CostsTotalsRequest { scope: CostScope });
request!(SettingsUpdateRequest {
    patch: SettingsPatch
});

// ---- 4.12 GitHub issues imported as cards ---------------------------------------------

request!(GithubRepositoriesListRequest { board_id: BoardId });
request!(GithubLabelsListRequest {
    repository_id: RepositoryId
});
request!(GithubMilestonesListRequest {
    repository_id: RepositoryId
});
request!(
    /// `limit` absent = 100; 1..=1000, checked by the core. `milestone` (a milestone number)
    /// and `no_milestone` exclude each other.
    GithubIssuesListRequest {
        repository_id: RepositoryId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        milestone: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        no_milestone: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        search: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    }
);
request!(IssuesImportOptionsRequest { board_id: BoardId });
request!(CardIssueOpenRequest { card_id: CardId });
// card_open_terminal (section 4.9): the core resolves the primary directory itself.
request!(CardOpenTerminalRequest { card_id: CardId });

/// One issue of `IssuesImportRequest`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssueToImport {
    pub number: u64,
    pub title: String,
    pub url: String,
}

impl fmt::Debug for IssueToImport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssueToImport")
            .field("number", &self.number)
            .field("title_len", &self.title.len())
            .finish_non_exhaustive()
    }
}

/// `issues_import`. No tri-state field. The template is prompt text: `Debug` prints lengths.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IssuesImportRequest {
    pub board_id: BoardId,
    /// The board repository the issues come from.
    pub repository_id: RepositoryId,
    /// `owner/name` from `github_repositories_list`.
    pub repo: String,
    /// 1..=100, in the order the cards are created.
    pub issues: Vec<IssueToImport>,
    /// The prompt template (`commands.md` section 4.12).
    pub template: String,
}

impl fmt::Debug for IssuesImportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuesImportRequest")
            .field("board_id", &self.board_id)
            .field("repository_id", &self.repository_id)
            .field("issues", &self.issues.len())
            .field("template_len", &self.template.len())
            .finish_non_exhaustive()
    }
}

// ---- 4.13 Attachments ---------------------------------------------------------------------

/// `card_attachments_add`. The pasted bytes are user content: `Debug` prints counts.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardAttachmentsAddRequest {
    pub card_id: CardId,
    pub files: Vec<AttachmentSource>,
}

impl fmt::Debug for CardAttachmentsAddRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardAttachmentsAddRequest")
            .field("card_id", &self.card_id)
            .field("files", &self.files.len())
            .finish()
    }
}

request!(
    /// `card_attachment_remove`.
    CardAttachmentRemoveRequest {
        card_id: CardId,
        attachment_id: AttachmentId,
    }
);
request!(
    /// `card_attachment_preview`.
    CardAttachmentPreviewRequest {
        card_id: CardId,
        attachment_id: AttachmentId,
    }
);

// ---- 4.14 Claude profiles ---------------------------------------------------------------

request!(ClaudeProfileCreateRequest {
    name: String,
    config_dir: String,
});
request!(ClaudeProfileUpdateRequest {
    profile_id: ClaudeProfileId,
    patch: ClaudeProfilePatch,
});
request!(ClaudeProfileDeleteRequest {
    profile_id: ClaudeProfileId
});

// ---- 4.15 Instructions -----------------------------------------------------------------

/// `instructions_preview`: `board_id` is required and nullable (`null`: the global level alone).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstructionsPreviewRequest {
    #[serde(deserialize_with = "crate::serde_helpers::required_option::deserialize")]
    pub board_id: Option<BoardId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
}

// ---- 4.16 Flags ------------------------------------------------------------------------

/// `card_set_flag`. `message` absent and `null` mean the same: no message (`commands.md`
/// 4.16). The message is user text: `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardSetFlagRequest {
    pub card_id: CardId,
    pub flagged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl fmt::Debug for CardSetFlagRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardSetFlagRequest")
            .field("card_id", &self.card_id)
            .field("flagged", &self.flagged)
            .field("message_len", &self.message.as_ref().map(String::len))
            .finish()
    }
}

/// `flag_message_remove`. The message is user text: `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlagMessageRemoveRequest {
    pub message: String,
}

impl fmt::Debug for FlagMessageRemoveRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FlagMessageRemoveRequest")
            .field("message_len", &self.message.len())
            .finish()
    }
}

// ---- 4.18 Favourite cards ---------------------------------------------------------------

/// `card_set_favourite` (`commands.md` 4.18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardSetFavouriteRequest {
    pub card_id: CardId,
    pub favourite: bool,
}

/// `card_notes_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardNotesListRequest {
    pub card_id: CardId,
}

/// `card_note_delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardNoteDeleteRequest {
    pub note_id: NoteId,
}

/// `card_note_create`. The body is user text: `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardNoteCreateRequest {
    pub card_id: CardId,
    pub body: String,
}

impl fmt::Debug for CardNoteCreateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardNoteCreateRequest")
            .field("card_id", &self.card_id)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// `card_note_update`. The body is user text: `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardNoteUpdateRequest {
    pub note_id: NoteId,
    pub body: String,
}

impl fmt::Debug for CardNoteUpdateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardNoteUpdateRequest")
            .field("note_id", &self.note_id)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// `card_note_move_to_board`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardNoteMoveToBoardRequest {
    pub note_id: NoteId,
}

/// `board_notes_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardNotesListRequest {
    pub board_id: BoardId,
}

/// `board_note_create`. The body is user text: `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardNoteCreateRequest {
    pub board_id: BoardId,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_index: Option<u32>,
}

impl fmt::Debug for BoardNoteCreateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoardNoteCreateRequest")
            .field("board_id", &self.board_id)
            .field("body_len", &self.body.len())
            .field("to_index", &self.to_index)
            .finish()
    }
}

/// `board_note_update`. The body is user text: `Debug` prints its length only.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardNoteUpdateRequest {
    pub note_id: BoardNoteId,
    pub body: String,
}

impl fmt::Debug for BoardNoteUpdateRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoardNoteUpdateRequest")
            .field("note_id", &self.note_id)
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// `board_note_delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardNoteDeleteRequest {
    pub note_id: BoardNoteId,
}

/// `board_note_move`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardNoteMoveRequest {
    pub note_id: BoardNoteId,
    pub to_index: u32,
}

/// `board_note_start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardNoteStartRequest {
    pub note_id: BoardNoteId,
}
