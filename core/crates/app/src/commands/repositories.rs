//! Board repositories (`commands.md` section 4.2, issue #4).

use std::path::Path;
use std::sync::Arc;

use switchyard_model::{
    Board, BoardRepositoryAddRequest, BoardRepositoryInput, BoardRepositoryPatch,
    BoardRepositoryRemoveRequest, BoardRepositoryReorderRequest, BoardRepositorySetPrimaryRequest,
    BoardRepositoryUpdateRequest, CoreError, DataChangeOp, DataEntity, ErrorCode,
};
use switchyard_store::NewBoardRepository;
use switchyard_worktree::WorktreeError;

use super::common::valid_branch_name;
use crate::core::AppCore;
use crate::error::{err, from_worktree, invalid, not_found};
use crate::inner::{Inner, change, new_id};

const DISPLAY_NAME_MAX: usize = 200;
/// The default `branchPrefix`.
pub(crate) const DEFAULT_BRANCH_PREFIX: &str = "sy/";

/// Trimmed; empty means none; at most 200 characters.
fn clean_display_name(raw: &str) -> Result<Option<String>, CoreError> {
    let name = raw.trim();
    if name.chars().count() > DISPLAY_NAME_MAX {
        return Err(invalid("displayName", "must be at most 200 characters"));
    }
    Ok((!name.is_empty()).then(|| name.to_string()))
}

/// Trimmed; empty means none.
fn clean_base_ref(raw: &str) -> Option<String> {
    let base = raw.trim();
    (!base.is_empty()).then(|| base.to_string())
}

/// Valid when `prefix + "x"` is a valid branch name.
fn check_prefix(prefix: &str) -> Result<(), CoreError> {
    if valid_branch_name(&format!("{prefix}x")) {
        Ok(())
    } else {
        Err(invalid("branchPrefix", "not a valid git branch prefix"))
    }
}

impl Inner {
    /// Validates one input: the folder exists (`directoryNotFound`), is inside a git repository
    /// (`notAGitRepository`) and is stored as the repository's top level; the settings are
    /// normalised. Runs git: call it on a blocking thread.
    fn validate_repository(
        &self,
        input: &BoardRepositoryInput,
    ) -> Result<NewBoardRepository, CoreError> {
        if !Path::new(&input.path).is_dir() {
            return Err(err(
                ErrorCode::DirectoryNotFound,
                "the directory does not exist or is not a directory",
            ));
        }
        let display_name = match &input.display_name {
            Some(name) => clean_display_name(name)?,
            None => None,
        };
        let base_ref = input.base_ref.as_deref().and_then(clean_base_ref);
        let branch_prefix = input
            .branch_prefix
            .clone()
            .unwrap_or_else(|| DEFAULT_BRANCH_PREFIX.to_string());
        check_prefix(&branch_prefix)?;
        let info = self
            .worktrees
            .inspect(Path::new(&input.path))
            .map_err(from_worktree)?;
        let top = info
            .git_root
            .ok_or_else(|| from_worktree(WorktreeError::NotARepository))?;
        Ok(NewBoardRepository {
            id: new_id(),
            path: top.to_string_lossy().into_owned(),
            display_name,
            base_ref,
            branch_prefix,
            primary: input.primary.unwrap_or(false),
        })
    }

    /// The `board` upsert, and an upsert of every card of the board that follows it and has no
    /// session: their computed directories changed (`commands.md` section 4.2).
    pub(crate) fn board_repositories_changed(&self, board_id: &str) -> Result<(), CoreError> {
        let cards = self.db(|s| s.board_following_draft_card_ids(board_id))?;
        let mut changes = vec![change(DataEntity::Board, &[board_id], DataChangeOp::Upsert)];
        if !cards.is_empty() {
            let ids: Vec<&str> = cards.iter().map(String::as_str).collect();
            changes.push(change(DataEntity::Card, &ids, DataChangeOp::Upsert));
        }
        self.data_changed(changes);
        Ok(())
    }

    /// Validates every input of a batch on a blocking thread; at most one is primary.
    pub(crate) async fn validate_repositories(
        self: &Arc<Self>,
        inputs: Vec<BoardRepositoryInput>,
    ) -> Result<Vec<NewBoardRepository>, CoreError> {
        if inputs.iter().filter(|i| i.primary == Some(true)).count() > 1 {
            return Err(invalid(
                "repositories",
                "at most one repository can be primary",
            ));
        }
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            inputs.iter().map(|i| this.validate_repository(i)).collect()
        })
        .await
        .map_err(|_| crate::error::internal("repository task failed"))?
    }
}

fn clean_patch(patch: &BoardRepositoryPatch) -> Result<BoardRepositoryPatch, CoreError> {
    let display_name = match &patch.display_name {
        Some(Some(name)) => Some(clean_display_name(name)?),
        other => other.clone(),
    };
    let base_ref = match &patch.base_ref {
        Some(Some(base)) => Some(clean_base_ref(base)),
        other => other.clone(),
    };
    if let Some(prefix) = &patch.branch_prefix {
        check_prefix(prefix)?;
    }
    Ok(BoardRepositoryPatch {
        display_name,
        base_ref,
        branch_prefix: patch.branch_prefix.clone(),
    })
}

impl AppCore {
    /// `board_repository_add`: appended last.
    pub async fn board_repository_add(
        &self,
        req: BoardRepositoryAddRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        if inner.db(|s| s.board_get(&req.board_id))?.is_none() {
            return Err(not_found("board"));
        }
        let mut rows = inner.validate_repositories(vec![req.repository]).await?;
        let new = rows.pop().ok_or_else(|| not_found("repository"))?;
        let board = inner.db(|s| s.board_repository_add(&req.board_id, &new, inner.now()))?;
        inner.board_repositories_changed(&board.id)?;
        Ok(board)
    }

    /// `board_repository_update`.
    pub async fn board_repository_update(
        &self,
        req: BoardRepositoryUpdateRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        let patch = clean_patch(&req.patch)?;
        let board =
            inner.db(|s| s.board_repository_update(&req.repository_id, &patch, inner.now()))?;
        inner.board_repositories_changed(&board.id)?;
        Ok(board)
    }

    /// `board_repository_remove`: never refused because of a card; a draft that had it checked
    /// loses it, a started card keeps its directories.
    pub async fn board_repository_remove(
        &self,
        req: BoardRepositoryRemoveRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        let (board, _unchecked) =
            inner.db(|s| s.board_repository_remove(&req.repository_id, inner.now()))?;
        inner.board_repositories_changed(&board.id)?;
        Ok(board)
    }

    /// `board_repository_reorder`.
    pub async fn board_repository_reorder(
        &self,
        req: BoardRepositoryReorderRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        let board = inner
            .db(|s| s.board_repository_reorder(&req.repository_id, req.to_index, inner.now()))?;
        inner.board_repositories_changed(&board.id)?;
        Ok(board)
    }

    /// `board_repository_set_primary`: `null` clears the flag.
    pub async fn board_repository_set_primary(
        &self,
        req: BoardRepositorySetPrimaryRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        let board = inner.db(|s| {
            s.board_repository_set_primary(&req.board_id, req.repository_id.as_deref(), inner.now())
        })?;
        inner.board_repositories_changed(&board.id)?;
        Ok(board)
    }
}
