//! Cards (`commands.md` section 4.4).

use std::path::Path;

use switchyard_model::{
    AgentKind, CardArchiveRequest, CardCreateRequest, CardDeleteRequest, CardDetail,
    CardDirectoryInput, CardGetRequest, CardMoveRequest, CardPatch, CardSetColorRequest,
    CardSetDirectoriesRequest, CardSetRepositoriesRequest, CardSetTagsRequest, CardSummary,
    CardUnarchiveRequest, CardUpdateRequest, CardsArchiveRequest, CardsSearchRequest,
    ConfirmationKind, CoreError, DataChangeOp, DataEntity, DirectoryMode, DirectoryRole, ErrorCode,
    ErrorDetails,
};
use switchyard_state::{SessionMachine, SessionState};
use switchyard_store::{CardRow, NewCard, NewDirectory};
use switchyard_worktree::WorktreeError;

use super::common::{check_color, clean_name, valid_branch_name};
use crate::core::AppCore;
use crate::error::{err, from_worktree, invalid, not_found};
use crate::hub::Live;
use crate::inner::{Inner, change, lock, machine_config, new_id};

const TITLE_MAX: usize = 500;

impl Inner {
    /// The card, active (an archived card is `notFound` for the commands that need it active).
    fn active_card(&self, card_id: &str) -> Result<CardRow, CoreError> {
        self.db(|s| s.card_get(card_id))?
            .filter(|c| c.archived_at.is_none())
            .ok_or_else(|| not_found("card"))
    }

    fn live_state_of(&self, card: &CardRow) -> SessionState {
        self.hub
            .read_card(&card.id)
            .map_or(card.status.state, |l| l.status.state)
    }

    /// Validates directory inputs and turns them into rows: at most one primary, each path an
    /// existing directory, a worktree directory inside a git repository with a valid branch.
    fn validate_directories(
        &self,
        inputs: &[CardDirectoryInput],
    ) -> Result<Vec<NewDirectory>, CoreError> {
        if inputs
            .iter()
            .filter(|d| d.role == DirectoryRole::Primary)
            .count()
            > 1
        {
            return Err(invalid("directories", "at most one primary directory"));
        }
        let mut rows = Vec::new();
        for input in inputs {
            if !Path::new(&input.path).is_dir() {
                return Err(err(
                    ErrorCode::DirectoryNotFound,
                    "a directory does not exist or is not a directory",
                ));
            }
            match input.mode {
                DirectoryMode::InPlace => {
                    if input.branch_name.is_some() || input.base_ref.is_some() {
                        return Err(invalid(
                            "directories",
                            "a branch applies to a new-worktree directory only",
                        ));
                    }
                }
                DirectoryMode::NewWorktree => {
                    let branch = input.branch_name.as_deref().ok_or_else(|| {
                        invalid(
                            "directories",
                            "a new-worktree directory needs a branch name",
                        )
                    })?;
                    if !valid_branch_name(branch) {
                        return Err(invalid("branchName", "not a valid git branch name"));
                    }
                    match self.worktrees.inspect(Path::new(&input.path)) {
                        Ok(info) if info.git_root.is_some() => {}
                        Ok(_) | Err(WorktreeError::NotARepository) => {
                            return Err(from_worktree(WorktreeError::NotARepository));
                        }
                        Err(other) => return Err(from_worktree(other)),
                    }
                }
            }
            rows.push(NewDirectory {
                id: new_id(),
                role: input.role,
                path: input.path.clone(),
                mode: input.mode,
                branch_name: input.branch_name.clone(),
                base_ref: input.base_ref.clone(),
                board_repository_id: None,
                worktree_id: None,
            });
        }
        Ok(rows)
    }
}

fn generic_command_ok(command: &Option<Vec<String>>) -> bool {
    command
        .as_ref()
        .is_some_and(|c| !c.is_empty() && c.iter().all(|a| !a.is_empty()))
}

impl AppCore {
    /// `card_get`.
    pub async fn card_get(&self, req: CardGetRequest) -> Result<CardDetail, CoreError> {
        self.inner.detail_of(&req.card_id)
    }

    /// `card_create`: a draft.
    pub async fn card_create(&self, req: CardCreateRequest) -> Result<CardDetail, CoreError> {
        let inner = &self.inner;
        let title = clean_name(&req.title, "title", TITLE_MAX)?;
        let settings = inner.settings_now();
        let agent = req.agent.unwrap_or(settings.default_agent);
        let generic_command = if agent == AgentKind::Generic {
            if !generic_command_ok(&req.generic_command) {
                return Err(invalid(
                    "genericCommand",
                    "a generic card needs a non-empty command",
                ));
            }
            req.generic_command.clone()
        } else {
            None
        };
        if agent == AgentKind::Generic && req.remote_control == Some(true) {
            return Err(invalid(
                "remoteControl",
                "a generic card cannot use Remote Control",
            ));
        }
        let remote_control = agent != AgentKind::Generic
            && req
                .remote_control
                .unwrap_or(settings.default_remote_control);
        if let Some(color) = &req.color {
            check_color(color, "color")?;
        }
        let board = inner
            .db(|s| s.board_get(&req.board_id))?
            .filter(|b| b.archived_at.is_none())
            .ok_or_else(|| not_found("board"))?;
        let tag_ids = req.tag_ids.clone().unwrap_or_default();
        for tag in &tag_ids {
            if inner.db(|s| s.tag_get(tag))?.is_none() {
                return Err(not_found("tag"));
            }
        }
        if req.directories.is_some() && req.repository_ids.is_some() {
            return Err(invalid(
                "repositoryIds",
                "cannot be combined with explicit directories",
            ));
        }
        // Explicit directories are the legacy path; otherwise the card follows its board and
        // starts with the board's primary repository checked.
        let directories = match &req.directories {
            Some(inputs) => Some(inner.validate_directories(inputs)?),
            None => None,
        };
        let repository_ids: Vec<String> = match &req.repository_ids {
            Some(ids) => ids.clone(),
            None => board
                .repositories
                .iter()
                .filter(|r| r.primary)
                .map(|r| r.id.clone())
                .collect(),
        };

        let now = inner.now();
        let id = new_id();
        let machine = SessionMachine::new_draft(now, machine_config(&settings));
        // One transaction: the card, its tags and its directories exist together or not at all.
        // A new card is last in card order: the newest `created_at` and ID (`commands.md` 3).
        let new = NewCard {
            id: id.clone(),
            board_id: req.board_id.clone(),
            title,
            draft_prompt: req.draft_prompt.clone().unwrap_or_default(),
            color: req.color.clone(),
            agent,
            model: req.model.clone(),
            permission_mode: req.permission_mode,
            generic_command,
            status: machine.status(),
            remote_control,
            now,
        };
        let card = inner.db(|s| match &directories {
            Some(directories) => s.card_create_full(&new, &tag_ids, directories),
            None => s.card_create_following(&new, &tag_ids, &repository_ids),
        })?;
        inner
            .hub
            .insert(&id, Live::new(machine.status(), card.remote_control));
        lock(&inner.machines).insert(id.clone(), machine);
        inner.data_changed(vec![change(DataEntity::Card, &[&id], DataChangeOp::Upsert)]);
        let _ = card;
        inner.detail_of(&id)
    }

    /// `card_update`.
    pub async fn card_update(&self, req: CardUpdateRequest) -> Result<CardDetail, CoreError> {
        let inner = &self.inner;
        let card = inner.active_card(&req.card_id)?;
        let patch: &CardPatch = &req.patch;
        let state = inner.live_state_of(&card);
        let live = inner.is_live(&card.id);

        let mut applied = patch.clone();
        if let Some(title) = &patch.title {
            applied.title = Some(clean_name(title, "title", TITLE_MAX)?);
        }
        if (patch.model.is_some() || patch.permission_mode.is_some()) && live {
            return Err(err(ErrorCode::SessionActive, "the card has a live process"));
        }
        if patch.draft_prompt.is_some() {
            let editable = state == SessionState::Draft
                || (state.is_exited() && inner.flags_for(&card.id, state).1);
            if !editable {
                return Err(err(
                    ErrorCode::InvalidState,
                    "the draft prompt cannot be changed now",
                ));
            }
        }
        if (patch.agent.is_some() || patch.generic_command.is_some()) && card.has_session {
            return Err(err(
                ErrorCode::InvalidState,
                "the agent cannot be changed once the card has a session",
            ));
        }
        let agent = patch.agent.unwrap_or(card.agent);
        let command = match &patch.generic_command {
            Some(value) => value.clone(),
            None => card.generic_command.clone(),
        };
        if agent == AgentKind::Generic && !generic_command_ok(&command) {
            return Err(invalid(
                "genericCommand",
                "a generic card needs a non-empty command",
            ));
        }
        // A claude card keeps no command: the database refuses nothing, but it is meaningless.
        if agent != AgentKind::Generic && patch.generic_command.is_some() {
            applied.generic_command = Some(None);
        }
        if agent == AgentKind::Generic {
            if patch.remote_control == Some(true) {
                return Err(invalid(
                    "remoteControl",
                    "a generic card cannot use Remote Control",
                ));
            }
            // Changing the agent to generic switches it off.
            applied.remote_control = Some(false);
        }
        let row = inner.db(|s| s.card_apply_patch(&card.id, &applied, inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&card.id],
            DataChangeOp::Upsert,
        )]);
        if row.remote_control != card.remote_control {
            inner.remote_control_switched(&card.id, row.remote_control);
        }
        inner.detail_of(&card.id)
    }

    /// `card_set_repositories`: until the card has a session. The card follows its board from
    /// now on; explicit directories it had are discarded.
    pub async fn card_set_repositories(
        &self,
        req: CardSetRepositoriesRequest,
    ) -> Result<CardDetail, CoreError> {
        let inner = &self.inner;
        let card = inner.active_card(&req.card_id)?;
        if card.has_session {
            return Err(err(
                ErrorCode::InvalidState,
                "the repositories are locked once the card has a session",
            ));
        }
        inner.db(|s| s.card_set_repositories(&card.id, &req.repository_ids, inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&card.id],
            DataChangeOp::Upsert,
        )]);
        inner.detail_of(&card.id)
    }

    /// `card_set_directories`: until the card has a session.
    pub async fn card_set_directories(
        &self,
        req: CardSetDirectoriesRequest,
    ) -> Result<CardDetail, CoreError> {
        let inner = &self.inner;
        let card = inner.active_card(&req.card_id)?;
        if card.has_session {
            return Err(err(
                ErrorCode::InvalidState,
                "the directories are locked once the card has a session",
            ));
        }
        let rows = inner.validate_directories(&req.directories)?;
        inner.db(|s| s.card_set_explicit_directories(&card.id, &rows))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&card.id],
            DataChangeOp::Upsert,
        )]);
        inner.detail_of(&card.id)
    }

    /// `card_move`: to another board, where the card takes its creation-time place; a live
    /// card can move. The same board changes nothing and returns the card.
    pub async fn card_move(&self, req: CardMoveRequest) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        // A move into an archived board is `notFound`, checked here (errata 20).
        let board = inner.db(|s| s.board_get(&req.to_board_id))?;
        if board.is_none_or(|b| b.archived_at.is_some()) {
            return Err(not_found("board"));
        }
        // An issue is at most once per board, archived cards included (`commands.md` section
        // 4.12); the store's unique index backs this check.
        if let Some(card) = inner.db(|s| s.card_get(&req.card_id))?
            && card.board_id != req.to_board_id
            && let Some(issue) = &card.issue
            && inner.db(|s| s.board_has_issue(&req.to_board_id, &issue.repo, issue.number))?
        {
            return Err(invalid("toBoardId", "issueAlreadyOnBoard"));
        }
        let before = inner
            .db(|s| s.card_get(&req.card_id))?
            .filter(|c| c.archived_at.is_none())
            .ok_or_else(|| not_found("card"))?;
        let row = inner.db(|s| s.card_move(&req.card_id, &req.to_board_id, inner.now()))?;
        if before.board_id != row.board_id {
            inner.data_changed(vec![
                change(DataEntity::Card, &[&row.id], DataChangeOp::Upsert),
                change(
                    DataEntity::Board,
                    &[&before.board_id, &row.board_id],
                    DataChangeOp::Upsert,
                ),
            ]);
        }
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `card_archive`.
    pub async fn card_archive(&self, req: CardArchiveRequest) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        inner.active_card(&req.card_id)?;
        if inner.is_live(&req.card_id) {
            return Err(err(ErrorCode::SessionActive, "the card has a live process"));
        }
        // Closed without asking: the UI's own confirmation says so (`commands.md` section 4.20).
        let _shells = inner
            .close_shells_of(std::slice::from_ref(&req.card_id))
            .await;
        let row = inner.db(|s| s.card_archive(&req.card_id, inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `cards_archive`: every card or none (`commands.md` section 4.4, the Ended column's
    /// Archive all). Every ID is checked first: one that names no card is `notFound`, a card
    /// with a live process is `sessionActive`; then all are archived in one transaction.
    pub async fn cards_archive(
        &self,
        req: CardsArchiveRequest,
    ) -> Result<Vec<CardSummary>, CoreError> {
        let inner = &self.inner;
        if req.card_ids.is_empty() || req.card_ids.len() > 1000 {
            return Err(invalid("cardIds", "between 1 and 1000 card IDs"));
        }
        let ctx = inner.read_ctx_warm().await;
        let mut boards: Vec<String> = Vec::new();
        for id in &req.card_ids {
            let card = inner
                .db(|s| s.card_get(id))?
                .ok_or_else(|| not_found("card"))?;
            if !boards.contains(&card.board_id) {
                boards.push(card.board_id);
            }
        }
        if req.card_ids.iter().any(|id| inner.is_live(id)) {
            return Err(err(ErrorCode::SessionActive, "a card has a live process"));
        }
        let _shells = inner.close_shells_of(&req.card_ids).await;
        let rows = inner.db(|s| s.cards_archive(&req.card_ids, inner.now()))?;
        let card_ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let board_ids: Vec<&str> = boards.iter().map(String::as_str).collect();
        inner.data_changed(vec![
            change(DataEntity::Card, &card_ids, DataChangeOp::Upsert),
            change(DataEntity::Board, &board_ids, DataChangeOp::Upsert),
        ]);
        inner.summaries(&ctx, rows)
    }

    /// `card_unarchive`: back in its creation-time place; `invalidState` while the card's board
    /// is archived.
    pub async fn card_unarchive(
        &self,
        req: CardUnarchiveRequest,
    ) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        let card = inner
            .db(|s| s.card_get(&req.card_id))?
            .ok_or_else(|| not_found("card"))?;
        let board = inner.db(|s| s.board_get(&card.board_id))?;
        if card.archived_at.is_some() && board.is_some_and(|b| b.archived_at.is_some()) {
            return Err(err(
                ErrorCode::InvalidState,
                "the card's space is archived; restore the space first",
            ));
        }
        let row = inner.db(|s| s.card_unarchive(&req.card_id, inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `card_delete`: a card with any session asks first; a live one is refused.
    pub async fn card_delete(&self, req: CardDeleteRequest) -> Result<(), CoreError> {
        let inner = &self.inner;
        let card = inner
            .db(|s| s.card_get(&req.card_id))?
            .ok_or_else(|| not_found("card"))?;
        if inner.is_live(&card.id) {
            return Err(err(ErrorCode::SessionActive, "the card has a live process"));
        }
        if card.has_session && !req.confirmed {
            return Err(CoreError {
                code: ErrorCode::ConfirmationRequired,
                message: "the card has a session; confirm to delete it".to_string(),
                details: Some(Box::new(ErrorDetails::Confirmation {
                    confirmation: ConfirmationKind::DeleteCardWithSession,
                    live_session_count: None,
                    card_ids: Some(vec![card.id.clone()]),
                    changed_files: None,
                    worktree_path: None,
                    token: None,
                    worktrees: None,
                })),
            });
        }
        let _shells = inner.close_shells_of(std::slice::from_ref(&card.id)).await;
        inner.db(|s| s.card_delete(&card.id))?;
        // The rows went with the card; now its folder (a failure is cleaned up at the next start).
        if let Ok(dir) = inner.data.card_attachments_dir(&card.id) {
            let _ = std::fs::remove_dir_all(dir);
        }
        inner.hub.remove(&card.id);
        lock(&inner.machines).remove(&card.id);
        lock(&inner.meta).remove(&card.id);
        lock(&inner.processed).remove(&card.id);
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&card.id],
            DataChangeOp::Delete,
        )]);
        Ok(())
    }

    /// `card_set_tags`.
    pub async fn card_set_tags(&self, req: CardSetTagsRequest) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        let row = inner.db(|s| s.card_set_tags(&req.card_id, &req.tag_ids, inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `card_set_color`.
    pub async fn card_set_color(&self, req: CardSetColorRequest) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        if let Some(color) = &req.color {
            check_color(color, "color")?;
        }
        let row =
            inner.db(|s| s.card_set_color(&req.card_id, req.color.as_deref(), inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `cards_search`: a filter, in card order (`commands.md` section 3).
    pub async fn cards_search(
        &self,
        req: CardsSearchRequest,
    ) -> Result<Vec<CardSummary>, CoreError> {
        let ctx = self.inner.read_ctx_warm().await;
        self.inner.cards_matching(&ctx, &req.filter)
    }
}
