//! One `#[tauri::command]` per command of `commands.md` section 4, each delegating to the
//! `AppCore` method of the same name. No behaviour lives here.
//!
//! Every command with input takes one argument, `req` (`commands.md` section 1). It arrives as
//! raw JSON and is deserialised here, so a malformed request or an unknown field is rejected
//! with a `CoreError` of code `invalidArgument` like every other error, not with Tauri's own
//! argument error string. The message never echoes the request (it may hold a prompt).

use serde::de::DeserializeOwned;
use switchyard_app::AppCore;
use switchyard_model::*;
use tauri::State;
use tauri::ipc::Channel;

use crate::frames::ChannelSink;

/// The commands the core registers, exactly the list of `commands.md` section 4. The build
/// script lists the same names for the permission files, and a test checks the three agree.
pub const COMMANDS: &[&str] = &[
    "app_snapshot",
    "app_quit",
    "dialog_pick_directory",
    "dialog_pick_files",
    "url_open",
    "boards_list",
    "board_get",
    "board_create",
    "board_rename",
    "board_reorder",
    "board_archive",
    "board_unarchive",
    "board_repository_add",
    "board_repository_update",
    "board_repository_remove",
    "board_repository_reorder",
    "board_repository_set_primary",
    "board_set_claude_profile",
    "board_set_icon",
    "board_set_instructions",
    "card_get",
    "card_create",
    "card_update",
    "card_set_repositories",
    "card_set_directories",
    "card_move",
    "card_archive",
    "cards_archive",
    "card_unarchive",
    "card_delete",
    "card_set_tags",
    "card_set_color",
    "cards_search",
    "tags_list",
    "tag_create",
    "tag_update",
    "tag_delete",
    "views_list",
    "view_cards",
    "agents_list",
    "session_start",
    "session_resume",
    "session_stop",
    "session_write",
    "session_resize",
    "session_metadata",
    "session_history",
    "terminal_attach",
    "terminal_detach",
    "terminal_ack",
    "directory_inspect",
    "worktree_list",
    "worktree_status",
    "worktree_create",
    "worktree_remove",
    "worktrees_remove",
    "card_open_terminal",
    "shells_list",
    "shell_open",
    "shell_attach",
    "shell_detach",
    "shell_ack",
    "shell_write",
    "shell_resize",
    "shell_close",
    "costs_totals",
    "settings_get",
    "settings_update",
    "claude_profiles_list",
    "claude_profile_create",
    "claude_profile_update",
    "claude_profile_delete",
    "instructions_preview",
    "github_repositories_list",
    "github_labels_list",
    "github_milestones_list",
    "github_issues_list",
    "issues_import_options",
    "card_issue_open",
    "issues_import",
    "card_attachments_add",
    "card_attachment_remove",
    "card_attachment_preview",
    "card_set_flag",
    "flag_messages_list",
    "flag_message_remove",
    "card_notes_list",
    "card_note_create",
    "card_note_update",
    "card_note_delete",
    "card_note_move_to_board",
    "board_notes_list",
    "board_note_create",
    "board_note_update",
    "board_note_delete",
    "board_note_move",
    "board_note_start",
    "card_set_favourite",
];

/// A missing `req` is `None` (Tauri would otherwise answer with its own argument error string)
/// and fails like any other malformed request.
fn parse<T: DeserializeOwned>(req: Option<serde_json::Value>) -> Result<T, CoreError> {
    serde_json::from_value(req.unwrap_or(serde_json::Value::Null)).map_err(|_| CoreError {
        code: ErrorCode::InvalidArgument,
        message: "the request does not match the command's shape".to_string(),
        details: Some(Box::new(ErrorDetails::Validation {
            field: "req".to_string(),
            reason: "malformed request".to_string(),
        })),
    })
}

/// A command with a request object.
macro_rules! command {
    ($name:ident, $req:ty => $res:ty) => {
        #[tauri::command]
        pub async fn $name(
            core: State<'_, AppCore>,
            req: Option<serde_json::Value>,
        ) -> Result<$res, CoreError> {
            core.$name(parse::<$req>(req)?).await
        }
    };
    ($name:ident => $res:ty) => {
        #[tauri::command]
        pub async fn $name(core: State<'_, AppCore>) -> Result<$res, CoreError> {
            core.$name().await
        }
    };
}

// 4.1 App
/// `app_snapshot`: the core's snapshot, with `startupCard` and `startupDialog` from the start-up
/// scene (test mode).
#[tauri::command]
pub async fn app_snapshot(
    core: State<'_, AppCore>,
    scene: State<'_, crate::startup::Scene>,
    started: State<'_, std::sync::Arc<crate::SceneStarted>>,
) -> Result<AppSnapshot, CoreError> {
    // A scene card is reported only once the scene has started its cards (it is a draft before),
    // so the UI places it in its own column. Outside test mode the scene is empty: no wait.
    if scene.open_card.is_some() {
        let started = std::sync::Arc::clone(&started);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            started.wait(std::time::Duration::from_secs(30));
        })
        .await;
    }
    let mut snapshot = core.app_snapshot().await?;
    snapshot.startup_card.clone_from(&scene.open_card);
    snapshot.startup_dialog.clone_from(&scene.open_dialog);
    Ok(snapshot)
}

/// `app_quit`: the core stops every session, then this wrapper exits the process
/// (`commands.md` section 4.1).
#[tauri::command]
pub async fn app_quit(
    exit: State<'_, crate::AppExit>,
    gate: State<'_, std::sync::Arc<crate::quit::QuitGate>>,
    core: State<'_, AppCore>,
    req: Option<serde_json::Value>,
) -> Result<(), CoreError> {
    let req = parse::<AppQuitRequest>(req)?;
    // From here on a second quit request must neither bypass the stop nor start another.
    let confirmed = req.confirmed;
    if confirmed {
        gate.begin_stop();
    }
    if let Err(e) = core.app_quit(req).await {
        if confirmed {
            gate.cancel_stop();
        }
        return Err(e);
    }
    exit.exit(0);
    Ok(())
}
command!(dialog_pick_directory, DialogPickDirectoryRequest => Option<String>);
command!(dialog_pick_files, DialogPickFilesRequest => Vec<String>);
command!(url_open, UrlOpenRequest => ());
// 4.2 Boards
command!(boards_list, BoardsListRequest => Vec<Board>);
command!(board_get, BoardGetRequest => BoardView);
command!(board_create, BoardCreateRequest => Board);
command!(board_rename, BoardRenameRequest => Board);
command!(board_reorder, BoardReorderRequest => Vec<Board>);
command!(board_archive, BoardArchiveRequest => Board);
command!(board_unarchive, BoardUnarchiveRequest => Board);
command!(board_repository_add, BoardRepositoryAddRequest => Board);
command!(board_repository_update, BoardRepositoryUpdateRequest => Board);
command!(board_repository_remove, BoardRepositoryRemoveRequest => Board);
command!(board_repository_reorder, BoardRepositoryReorderRequest => Board);
command!(board_repository_set_primary, BoardRepositorySetPrimaryRequest => Board);
// 4.4 Cards
command!(card_get, CardGetRequest => CardDetail);
command!(card_create, CardCreateRequest => CardDetail);
command!(card_update, CardUpdateRequest => CardDetail);
command!(card_set_repositories, CardSetRepositoriesRequest => CardDetail);
command!(card_set_directories, CardSetDirectoriesRequest => CardDetail);
command!(card_move, CardMoveRequest => CardSummary);
command!(card_archive, CardArchiveRequest => CardSummary);
command!(cards_archive, CardsArchiveRequest => Vec<CardSummary>);
command!(card_unarchive, CardUnarchiveRequest => CardSummary);
command!(card_delete, CardDeleteRequest => ());
command!(card_set_tags, CardSetTagsRequest => CardSummary);
command!(card_set_color, CardSetColorRequest => CardSummary);
command!(cards_search, CardsSearchRequest => Vec<CardSummary>);
// 4.5 Tags
command!(tags_list => Vec<Tag>);
command!(tag_create, TagCreateRequest => Tag);
command!(tag_update, TagUpdateRequest => Tag);
command!(tag_delete, TagDeleteRequest => ());
// 4.6 Views
command!(views_list => Vec<View>);
command!(view_cards, ViewCardsRequest => Vec<CardSummary>);
// 4.7 Sessions
command!(agents_list => Vec<AgentInfo>);
command!(session_start, SessionStartRequest => SessionStartResult);
command!(session_resume, SessionResumeRequest => SessionStartResult);
command!(session_stop, SessionStopRequest => ());
command!(session_write, SessionWriteRequest => ());
command!(session_resize, SessionResizeRequest => ());
command!(session_metadata, SessionMetadataRequest => Option<SessionMetadata>);
command!(session_history, SessionHistoryRequest => Vec<SessionRecord>);
// 4.8 Terminal view
command!(terminal_detach, TerminalDetachRequest => ());
command!(terminal_ack, TerminalAckRequest => ());
// 4.9 Repositories and worktrees
command!(directory_inspect, DirectoryInspectRequest => DirectoryInfo);
command!(worktree_list, WorktreeListRequest => Vec<WorktreeInfo>);
command!(worktree_status, WorktreeStatusRequest => WorktreeStatus);
command!(worktree_create, WorktreeCreateRequest => CardDirectory);
command!(worktree_remove, WorktreeRemoveRequest => ());
command!(worktrees_remove, WorktreesRemoveRequest => WorktreesRemoveResult);
command!(card_open_terminal, CardOpenTerminalRequest => ());
// 4.10 Costs and 4.11 Settings
command!(costs_totals, CostsTotalsRequest => CostTotal);
command!(settings_get => Settings);
command!(settings_update, SettingsUpdateRequest => Settings);
// 4.12 GitHub issues imported as cards
command!(github_repositories_list, GithubRepositoriesListRequest => Vec<GitHubRepository>);
command!(github_labels_list, GithubLabelsListRequest => Vec<String>);
command!(github_milestones_list, GithubMilestonesListRequest => Vec<GitHubMilestone>);
command!(github_issues_list, GithubIssuesListRequest => GitHubIssuePage);
command!(issues_import_options, IssuesImportOptionsRequest => IssuesImportOptions);
command!(card_issue_open, CardIssueOpenRequest => ());
command!(issues_import, IssuesImportRequest => IssuesImportResult);
// 4.13 Attachments
command!(board_set_claude_profile, BoardSetClaudeProfileRequest => Board);
command!(board_set_icon, BoardSetIconRequest => Board);
command!(board_set_instructions, BoardSetInstructionsRequest => Board);
command!(card_attachments_add, CardAttachmentsAddRequest => Vec<CardAttachment>);
command!(card_attachment_remove, CardAttachmentRemoveRequest => Vec<CardAttachment>);
command!(card_attachment_preview, CardAttachmentPreviewRequest => AttachmentPreview);
// 4.16 Flags
command!(card_set_flag, CardSetFlagRequest => CardSummary);
command!(flag_messages_list => Vec<String>);
command!(flag_message_remove, FlagMessageRemoveRequest => Vec<String>);
// 4.17 Notes on a card
command!(card_notes_list, CardNotesListRequest => Vec<CardNote>);
command!(card_note_create, CardNoteCreateRequest => CardNote);
command!(card_note_update, CardNoteUpdateRequest => CardNote);
command!(card_note_delete, CardNoteDeleteRequest => ());
// 4.18 Favourite cards
command!(card_set_favourite, CardSetFavouriteRequest => CardSummary);
// 4.19 Notes on a space
command!(card_note_move_to_board, CardNoteMoveToBoardRequest => BoardNote);
command!(board_notes_list, BoardNotesListRequest => Vec<BoardNote>);
command!(board_note_create, BoardNoteCreateRequest => BoardNote);
command!(board_note_update, BoardNoteUpdateRequest => BoardNote);
command!(board_note_delete, BoardNoteDeleteRequest => ());
command!(board_note_move, BoardNoteMoveRequest => Vec<BoardNote>);
command!(board_note_start, BoardNoteStartRequest => BoardNoteStartResult);
// 4.14 Claude profiles
command!(claude_profiles_list => Vec<ClaudeProfile>);
command!(claude_profile_create, ClaudeProfileCreateRequest => ClaudeProfile);
command!(claude_profile_update, ClaudeProfileUpdateRequest => ClaudeProfile);
command!(claude_profile_delete, ClaudeProfileDeleteRequest => ());
// 4.15 Instructions
command!(instructions_preview, InstructionsPreviewRequest => InstructionsPreview);

/// `terminal_attach`: the request plus the ordered `Channel` the frames go to
/// (`commands.md` section 4.8). JS: `invoke('terminal_attach', { req, onFrame: channel })`.
#[tauri::command]
pub async fn terminal_attach(
    core: State<'_, AppCore>,
    req: Option<serde_json::Value>,
    on_frame: Channel<TerminalFrame>,
) -> Result<TerminalAttachResult, CoreError> {
    core.terminal_attach(
        parse::<TerminalAttachRequest>(req)?,
        Box::new(ChannelSink(on_frame)),
    )
    .await
}

// 4.20 A shell in a card's worktree
command!(shells_list => Vec<ShellInfo>);
command!(shell_open, ShellOpenRequest => ShellInfo);
command!(shell_detach, ShellDetachRequest => ());
command!(shell_ack, ShellAckRequest => ());
command!(shell_write, ShellWriteRequest => ());
command!(shell_resize, ShellResizeRequest => ());
command!(shell_close, ShellCloseRequest => ());

/// `shell_attach`: like `terminal_attach`, the request plus the ordered `Channel` the frames go
/// to (`commands.md` section 4.20). JS: `invoke('shell_attach', { req, onFrame: channel })`.
#[tauri::command]
pub async fn shell_attach(
    core: State<'_, AppCore>,
    req: Option<serde_json::Value>,
    on_frame: Channel<TerminalFrame>,
) -> Result<ShellAttachResult, CoreError> {
    core.shell_attach(
        parse::<ShellAttachRequest>(req)?,
        Box::new(ChannelSink(on_frame)),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_request_is_an_invalid_argument_that_does_not_echo_it() {
        let secret = serde_json::json!({"cardId": "x", "cols": "my secret prompt", "rows": 24});
        let err = parse::<SessionStartRequest>(Some(secret)).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        assert!(!err.message.contains("secret") && !format!("{err:?}").contains("secret"));
        let unknown = serde_json::json!({"cardId": "x", "cols": 80, "rows": 24, "extra": 1});
        assert_eq!(
            parse::<SessionStartRequest>(Some(unknown))
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
        let ok = serde_json::json!({"cardId": "x", "cols": 80, "rows": 24});
        assert!(parse::<SessionStartRequest>(Some(ok)).is_ok());
        assert_eq!(
            parse::<SessionStartRequest>(None).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }

    #[test]
    fn the_command_list_is_exhaustive_and_unique() {
        let mut names: Vec<&str> = COMMANDS.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        assert_eq!(COMMANDS.len(), 98);
    }

    /// The same names are in the build script (which generates `allow-<command>` permissions)
    /// and in the capability file, and nothing else is.
    #[test]
    fn build_script_and_capability_list_exactly_the_commands() {
        let build = include_str!("../build.rs");
        let capability = include_str!("../capabilities/default.json");
        let value: serde_json::Value = serde_json::from_str(capability).unwrap();
        let mut allowed: Vec<String> = value["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p.as_str())
            .filter_map(|p| p.strip_prefix("allow-"))
            .map(|p| p.replace('-', "_"))
            .collect();
        allowed.sort();
        let mut expected: Vec<String> = COMMANDS.iter().map(|c| (*c).to_string()).collect();
        expected.sort();
        assert_eq!(allowed, expected);
        for name in COMMANDS {
            assert!(
                build.contains(&format!("\"{name}\"")),
                "{name} missing from build.rs"
            );
        }
        // And every name in build.rs is a command.
        let list = build
            .split("const COMMANDS")
            .nth(1)
            .unwrap()
            .split("];")
            .next()
            .unwrap();
        assert_eq!(list.matches('"').count() / 2, COMMANDS.len());
    }
}
