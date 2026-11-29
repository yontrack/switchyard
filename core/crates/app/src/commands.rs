//! One async method per command of `commands.md` section 4, with the request and result
//! types of `switchyard-model`.
//!
//! STUB: every body returns the "not implemented" `CoreError` (code `internal`). The
//! signatures are the contract; they exist so the end-to-end harness compiles against them.
//! Commands without input take no argument; `terminal_attach` takes the frame sink as its
//! second argument (`commands.md` section 5). `AppCore::open`, `request_quit`,
//! `window_focus_changed` and the test-only methods are in `core.rs`.

use switchyard_model::{
    AgentInfo, AppQuitRequest, AppSnapshot, Board, BoardArchiveRequest, BoardCreateRequest,
    BoardGetRequest, BoardRenameRequest, BoardReorderRequest, BoardUnarchiveRequest, BoardView,
    BoardsListRequest, CardArchiveRequest, CardCreateRequest, CardDeleteRequest, CardDetail,
    CardDirectory, CardGetRequest, CardMoveRequest, CardSetColorRequest, CardSetDirectoriesRequest,
    CardSetTagsRequest, CardSummary, CardUnarchiveRequest, CardUpdateRequest, CardsSearchRequest,
    Column, ColumnArchiveRequest, ColumnCreateRequest, ColumnRenameRequest, ColumnReorderRequest,
    ColumnUnarchiveRequest, CoreError, CostTotal, CostsTotalsRequest, DialogPickDirectoryRequest,
    DirectoryInfo, DirectoryInspectRequest, SessionHistoryRequest, SessionMetadata,
    SessionMetadataRequest, SessionRecord, SessionResizeRequest, SessionResumeRequest,
    SessionStartRequest, SessionStartResult, SessionStopRequest, SessionWriteRequest, Settings,
    SettingsUpdateRequest, Tag, TagCreateRequest, TagDeleteRequest, TagUpdateRequest,
    TerminalAckRequest, TerminalAttachRequest, TerminalAttachResult, TerminalDetachRequest, View,
    ViewCardsRequest, ViewCreateRequest, ViewDeleteRequest, ViewReorderRequest, ViewUpdateRequest,
    WorktreeCreateRequest, WorktreeInfo, WorktreeListRequest, WorktreeRemoveRequest,
    WorktreeStatus, WorktreeStatusRequest,
};

use crate::core::AppCore;
use crate::events::FrameSink;

impl AppCore {
    /// `app_snapshot`. STUB: not implemented.
    pub async fn app_snapshot(&self) -> Result<AppSnapshot, CoreError> {
        Err(CoreError::not_implemented("AppCore::app_snapshot"))
    }

    /// `app_quit`. STUB: not implemented.
    pub async fn app_quit(&self, _req: AppQuitRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::app_quit"))
    }

    /// `dialog_pick_directory`. STUB: not implemented.
    pub async fn dialog_pick_directory(
        &self,
        _req: DialogPickDirectoryRequest,
    ) -> Result<Option<String>, CoreError> {
        Err(CoreError::not_implemented("AppCore::dialog_pick_directory"))
    }

    /// `boards_list`. STUB: not implemented.
    pub async fn boards_list(&self, _req: BoardsListRequest) -> Result<Vec<Board>, CoreError> {
        Err(CoreError::not_implemented("AppCore::boards_list"))
    }

    /// `board_get`. STUB: not implemented.
    pub async fn board_get(&self, _req: BoardGetRequest) -> Result<BoardView, CoreError> {
        Err(CoreError::not_implemented("AppCore::board_get"))
    }

    /// `board_create`. STUB: not implemented.
    pub async fn board_create(&self, _req: BoardCreateRequest) -> Result<Board, CoreError> {
        Err(CoreError::not_implemented("AppCore::board_create"))
    }

    /// `board_rename`. STUB: not implemented.
    pub async fn board_rename(&self, _req: BoardRenameRequest) -> Result<Board, CoreError> {
        Err(CoreError::not_implemented("AppCore::board_rename"))
    }

    /// `board_reorder`. STUB: not implemented.
    pub async fn board_reorder(&self, _req: BoardReorderRequest) -> Result<Vec<Board>, CoreError> {
        Err(CoreError::not_implemented("AppCore::board_reorder"))
    }

    /// `board_archive`. STUB: not implemented.
    pub async fn board_archive(&self, _req: BoardArchiveRequest) -> Result<Board, CoreError> {
        Err(CoreError::not_implemented("AppCore::board_archive"))
    }

    /// `board_unarchive`. STUB: not implemented.
    pub async fn board_unarchive(&self, _req: BoardUnarchiveRequest) -> Result<Board, CoreError> {
        Err(CoreError::not_implemented("AppCore::board_unarchive"))
    }

    /// `column_create`. STUB: not implemented.
    pub async fn column_create(&self, _req: ColumnCreateRequest) -> Result<Column, CoreError> {
        Err(CoreError::not_implemented("AppCore::column_create"))
    }

    /// `column_rename`. STUB: not implemented.
    pub async fn column_rename(&self, _req: ColumnRenameRequest) -> Result<Column, CoreError> {
        Err(CoreError::not_implemented("AppCore::column_rename"))
    }

    /// `column_reorder`. STUB: not implemented.
    pub async fn column_reorder(
        &self,
        _req: ColumnReorderRequest,
    ) -> Result<Vec<Column>, CoreError> {
        Err(CoreError::not_implemented("AppCore::column_reorder"))
    }

    /// `column_archive`. STUB: not implemented.
    pub async fn column_archive(&self, _req: ColumnArchiveRequest) -> Result<Column, CoreError> {
        Err(CoreError::not_implemented("AppCore::column_archive"))
    }

    /// `column_unarchive`. STUB: not implemented.
    pub async fn column_unarchive(
        &self,
        _req: ColumnUnarchiveRequest,
    ) -> Result<Column, CoreError> {
        Err(CoreError::not_implemented("AppCore::column_unarchive"))
    }

    /// `card_get`. STUB: not implemented.
    pub async fn card_get(&self, _req: CardGetRequest) -> Result<CardDetail, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_get"))
    }

    /// `card_create`. STUB: not implemented.
    pub async fn card_create(&self, _req: CardCreateRequest) -> Result<CardDetail, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_create"))
    }

    /// `card_update`. STUB: not implemented.
    pub async fn card_update(&self, _req: CardUpdateRequest) -> Result<CardDetail, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_update"))
    }

    /// `card_set_directories`. STUB: not implemented.
    pub async fn card_set_directories(
        &self,
        _req: CardSetDirectoriesRequest,
    ) -> Result<CardDetail, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_set_directories"))
    }

    /// `card_move`. STUB: not implemented.
    pub async fn card_move(&self, _req: CardMoveRequest) -> Result<CardSummary, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_move"))
    }

    /// `card_archive`. STUB: not implemented.
    pub async fn card_archive(&self, _req: CardArchiveRequest) -> Result<CardSummary, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_archive"))
    }

    /// `card_unarchive`. STUB: not implemented.
    pub async fn card_unarchive(
        &self,
        _req: CardUnarchiveRequest,
    ) -> Result<CardSummary, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_unarchive"))
    }

    /// `card_delete`. STUB: not implemented.
    pub async fn card_delete(&self, _req: CardDeleteRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::card_delete"))
    }

    /// `card_set_tags`. STUB: not implemented.
    pub async fn card_set_tags(&self, _req: CardSetTagsRequest) -> Result<CardSummary, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_set_tags"))
    }

    /// `card_set_color`. STUB: not implemented.
    pub async fn card_set_color(
        &self,
        _req: CardSetColorRequest,
    ) -> Result<CardSummary, CoreError> {
        Err(CoreError::not_implemented("AppCore::card_set_color"))
    }

    /// `cards_search`. STUB: not implemented.
    pub async fn cards_search(
        &self,
        _req: CardsSearchRequest,
    ) -> Result<Vec<CardSummary>, CoreError> {
        Err(CoreError::not_implemented("AppCore::cards_search"))
    }

    /// `tags_list`. STUB: not implemented.
    pub async fn tags_list(&self) -> Result<Vec<Tag>, CoreError> {
        Err(CoreError::not_implemented("AppCore::tags_list"))
    }

    /// `tag_create`. STUB: not implemented.
    pub async fn tag_create(&self, _req: TagCreateRequest) -> Result<Tag, CoreError> {
        Err(CoreError::not_implemented("AppCore::tag_create"))
    }

    /// `tag_update`. STUB: not implemented.
    pub async fn tag_update(&self, _req: TagUpdateRequest) -> Result<Tag, CoreError> {
        Err(CoreError::not_implemented("AppCore::tag_update"))
    }

    /// `tag_delete`. STUB: not implemented.
    pub async fn tag_delete(&self, _req: TagDeleteRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::tag_delete"))
    }

    /// `views_list`. STUB: not implemented.
    pub async fn views_list(&self) -> Result<Vec<View>, CoreError> {
        Err(CoreError::not_implemented("AppCore::views_list"))
    }

    /// `view_cards`. STUB: not implemented.
    pub async fn view_cards(&self, _req: ViewCardsRequest) -> Result<Vec<CardSummary>, CoreError> {
        Err(CoreError::not_implemented("AppCore::view_cards"))
    }

    /// `view_create`. STUB: not implemented.
    pub async fn view_create(&self, _req: ViewCreateRequest) -> Result<View, CoreError> {
        Err(CoreError::not_implemented("AppCore::view_create"))
    }

    /// `view_update`. STUB: not implemented.
    pub async fn view_update(&self, _req: ViewUpdateRequest) -> Result<View, CoreError> {
        Err(CoreError::not_implemented("AppCore::view_update"))
    }

    /// `view_reorder`. STUB: not implemented.
    pub async fn view_reorder(&self, _req: ViewReorderRequest) -> Result<Vec<View>, CoreError> {
        Err(CoreError::not_implemented("AppCore::view_reorder"))
    }

    /// `view_delete`. STUB: not implemented.
    pub async fn view_delete(&self, _req: ViewDeleteRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::view_delete"))
    }

    /// `agents_list`. STUB: not implemented.
    pub async fn agents_list(&self) -> Result<Vec<AgentInfo>, CoreError> {
        Err(CoreError::not_implemented("AppCore::agents_list"))
    }

    /// `session_start`. STUB: not implemented.
    pub async fn session_start(
        &self,
        _req: SessionStartRequest,
    ) -> Result<SessionStartResult, CoreError> {
        Err(CoreError::not_implemented("AppCore::session_start"))
    }

    /// `session_resume`. STUB: not implemented.
    pub async fn session_resume(
        &self,
        _req: SessionResumeRequest,
    ) -> Result<SessionStartResult, CoreError> {
        Err(CoreError::not_implemented("AppCore::session_resume"))
    }

    /// `session_stop`. STUB: not implemented.
    pub async fn session_stop(&self, _req: SessionStopRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::session_stop"))
    }

    /// `session_write`. STUB: not implemented.
    pub async fn session_write(&self, _req: SessionWriteRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::session_write"))
    }

    /// `session_resize`. STUB: not implemented.
    pub async fn session_resize(&self, _req: SessionResizeRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::session_resize"))
    }

    /// `session_metadata`. STUB: not implemented.
    pub async fn session_metadata(
        &self,
        _req: SessionMetadataRequest,
    ) -> Result<Option<SessionMetadata>, CoreError> {
        Err(CoreError::not_implemented("AppCore::session_metadata"))
    }

    /// `session_history`. STUB: not implemented.
    pub async fn session_history(
        &self,
        _req: SessionHistoryRequest,
    ) -> Result<Vec<SessionRecord>, CoreError> {
        Err(CoreError::not_implemented("AppCore::session_history"))
    }

    /// `terminal_attach`. STUB: not implemented.
    pub async fn terminal_attach(
        &self,
        _req: TerminalAttachRequest,
        _on_frame: Box<dyn FrameSink>,
    ) -> Result<TerminalAttachResult, CoreError> {
        Err(CoreError::not_implemented("AppCore::terminal_attach"))
    }

    /// `terminal_detach`. STUB: not implemented.
    pub async fn terminal_detach(&self, _req: TerminalDetachRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::terminal_detach"))
    }

    /// `terminal_ack`. STUB: not implemented.
    pub async fn terminal_ack(&self, _req: TerminalAckRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::terminal_ack"))
    }

    /// `directory_inspect`. STUB: not implemented.
    pub async fn directory_inspect(
        &self,
        _req: DirectoryInspectRequest,
    ) -> Result<DirectoryInfo, CoreError> {
        Err(CoreError::not_implemented("AppCore::directory_inspect"))
    }

    /// `worktree_list`. STUB: not implemented.
    pub async fn worktree_list(
        &self,
        _req: WorktreeListRequest,
    ) -> Result<Vec<WorktreeInfo>, CoreError> {
        Err(CoreError::not_implemented("AppCore::worktree_list"))
    }

    /// `worktree_status`. STUB: not implemented.
    pub async fn worktree_status(
        &self,
        _req: WorktreeStatusRequest,
    ) -> Result<WorktreeStatus, CoreError> {
        Err(CoreError::not_implemented("AppCore::worktree_status"))
    }

    /// `worktree_create`. STUB: not implemented.
    pub async fn worktree_create(
        &self,
        _req: WorktreeCreateRequest,
    ) -> Result<CardDirectory, CoreError> {
        Err(CoreError::not_implemented("AppCore::worktree_create"))
    }

    /// `worktree_remove`. STUB: not implemented.
    pub async fn worktree_remove(&self, _req: WorktreeRemoveRequest) -> Result<(), CoreError> {
        Err(CoreError::not_implemented("AppCore::worktree_remove"))
    }

    /// `costs_totals`. STUB: not implemented.
    pub async fn costs_totals(&self, _req: CostsTotalsRequest) -> Result<CostTotal, CoreError> {
        Err(CoreError::not_implemented("AppCore::costs_totals"))
    }

    /// `settings_get`. STUB: not implemented.
    pub async fn settings_get(&self) -> Result<Settings, CoreError> {
        Err(CoreError::not_implemented("AppCore::settings_get"))
    }

    /// `settings_update`. STUB: not implemented.
    pub async fn settings_update(
        &self,
        _req: SettingsUpdateRequest,
    ) -> Result<Settings, CoreError> {
        Err(CoreError::not_implemented("AppCore::settings_update"))
    }
}
