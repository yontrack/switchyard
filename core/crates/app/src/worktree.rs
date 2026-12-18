//! Repositories and worktrees (`commands.md` section 4.9): creating, recreating at the same
//! path, the confirmation-token removal protocol, status, listing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use switchyard_model::{
    CardDirectory, ConfirmationKind, CoreError, DataChangeOp, DataEntity, DirectoryInfo,
    DirectoryMode, ErrorCode, ErrorDetails, WorktreeConfirmationKind, WorktreeCreateRequest,
    WorktreeInfo, WorktreeListRequest, WorktreeRemovalFailure, WorktreeRemovalItem,
    WorktreeRemoveRequest, WorktreeStatus, WorktreesConfirmationKind, WorktreesRemoveRequest,
    WorktreesRemoveResult, WorktreesScope,
};
use switchyard_platform::paths::canonical_for_compare;
use switchyard_store::{
    CardQuery, DirectoryRow, NewDirectory, NewWorktree, WorktreeQuery, WorktreeRow,
};
use switchyard_worktree::{
    CreateWorktree, RecreateWorktree, WorktreeError, recreate, worktree_path,
};

use crate::error::{err, from_worktree, from_worktree_in, invalid, not_found};
use crate::inner::{ConfirmToken, Inner, change, lock, random_hex};

/// A confirmation token lives 5 minutes (`commands.md` section 4.9).
const TOKEN_TTL_MS: i64 = 5 * 60 * 1000;

impl Inner {
    pub(crate) fn worktree_map(&self) -> Result<HashMap<String, WorktreeRow>, CoreError> {
        self.db(|s| {
            Ok(s.worktrees_list(WorktreeQuery {
                include_removed: true,
                ..Default::default()
            })?
            .into_iter()
            .map(|w| (w.id.clone(), w))
            .collect())
        })
    }

    // ---- create and recreate ------------------------------------------------------------

    /// `session_start` step 3: every `newWorktree` directory gets its worktree, created or
    /// recreated at its old path (without `recreateBranch`). Existing ones are reused.
    ///
    /// The card is already reserved (counts as live) when this runs, so a removal that is
    /// checking `worktreeInUse` sees it, and a removal that has already begun is seen here:
    /// `worktreeInUse`. A creation of the same directory in progress is `invalidState`.
    pub(crate) fn ensure_worktrees_for_start(&self, card_id: &str) -> Result<(), CoreError> {
        let dirs = self.db(|s| s.card_directories(card_id))?;
        for dir in dirs.iter().filter(|d| d.mode == DirectoryMode::NewWorktree) {
            let _creating = self
                .busy_guard(format!("dir:{}", dir.id))
                .ok_or_else(|| err(ErrorCode::InvalidState, "the worktree is being created"))?;
            if let Some(id) = &dir.worktree_id
                && self.is_busy(&format!("wt:{id}"))
            {
                return Err(err(
                    ErrorCode::WorktreeInUse,
                    "the worktree is being removed",
                ));
            }
            let existing = match &dir.worktree_id {
                Some(id) => self.db(|s| s.worktree_get(id))?,
                None => None,
            };
            match existing {
                None => {
                    self.create_new_worktree(card_id, dir)?;
                }
                Some(row) if row.removed_at.is_some() => {
                    self.recreate_worktree(dir, &row, false)?;
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// `session_start` step 3 for a card that follows its board: stores its computed directories
    /// (`commands.md` section 4.4). Per repository whose worktree does not exist yet, the
    /// branch gets `-2`, `-3`, ... while a branch of that name exists in the repository; the
    /// final name is stored on the directory. Rows that already hold a worktree are kept as
    /// they are, with their ID. The rows stored before are replaced.
    pub(crate) fn materialise_board_directories(
        &self,
        card: &switchyard_store::CardRow,
    ) -> Result<(), CoreError> {
        let dirs = self.card_directory_rows(card)?;
        let mut rows = Vec::with_capacity(dirs.len());
        // Branches given out by this start, per repository root: one repository listed twice
        // on a board must not get the same branch twice (its second worktree would fail).
        let mut assigned: HashSet<(PathBuf, String)> = HashSet::new();
        for dir in dirs {
            let mut branch = dir.branch_name.clone();
            let mut id = dir.id.clone();
            if dir.worktree_id.is_none() {
                let info = self
                    .worktrees
                    .inspect(Path::new(&dir.path))
                    .map_err(from_worktree)?;
                let root = info
                    .main_root
                    .or(info.git_root)
                    .ok_or_else(|| from_worktree(WorktreeError::NotARepository))?;
                let base = dir
                    .branch_name
                    .clone()
                    .ok_or_else(|| invalid("branchName", "a directory needs a branch name"))?;
                let root = canonical_for_compare(&root).unwrap_or(root);
                let mut candidate = base.clone();
                let mut suffix = 2u32;
                while assigned.contains(&(root.clone(), candidate.clone()))
                    || self
                        .worktrees
                        .branch_exists(&root, &candidate)
                        .map_err(from_worktree)?
                {
                    candidate = format!("{base}-{suffix}");
                    suffix += 1;
                }
                assigned.insert((root, candidate.clone()));
                branch = Some(candidate);
                // The computed ID is the board repository's: stored rows get their own.
                id = crate::inner::new_id();
            }
            rows.push(NewDirectory {
                id,
                role: dir.role,
                path: dir.path,
                mode: dir.mode,
                branch_name: branch,
                base_ref: dir.base_ref,
                board_repository_id: dir.board_repository_id,
                worktree_id: dir.worktree_id,
            });
        }
        self.db(|s| s.card_directories_replace(&card.id, &rows))?;
        Ok(())
    }

    fn create_new_worktree(
        &self,
        card_id: &str,
        dir: &DirectoryRow,
    ) -> Result<WorktreeRow, CoreError> {
        let branch = dir
            .branch_name
            .clone()
            .ok_or_else(|| invalid("branchName", "a worktree directory needs a branch name"))?;
        let info = self
            .worktrees
            .inspect(Path::new(&dir.path))
            .map_err(from_worktree)?;
        let repo_root = info
            .main_root
            .or(info.git_root)
            .ok_or_else(|| from_worktree(WorktreeError::NotARepository))?;
        let canonical = canonical_for_compare(&repo_root).unwrap_or_else(|_| repo_root.clone());
        let taken = |p: &Path| {
            p.to_str()
                .is_some_and(|s| self.db(|st| st.worktree_path_taken(s)).unwrap_or(true))
        };
        let path = worktree_path(&self.data.worktrees_dir(), &canonical, &branch, &taken);
        if let Some(parent) = path.parent() {
            switchyard_platform::paths::create_private_dir_all(parent).map_err(|_| {
                err(
                    ErrorCode::GitFailed,
                    "the worktree folder could not be created",
                )
            })?;
        }
        let created = self
            .worktrees
            .create(&CreateWorktree {
                repo_root: repo_root.clone(),
                path,
                branch,
                base_ref: dir.base_ref.clone(),
                existing_branch: false,
            })
            .map_err(from_worktree)?;
        let id = crate::inner::new_id();
        let row = self.db(|s| {
            s.in_transaction(|s| {
                s.worktree_insert(&NewWorktree {
                    id: id.clone(),
                    repo_path: repo_root.to_string_lossy().into_owned(),
                    path: created.path.to_string_lossy().into_owned(),
                    branch: created.branch.clone(),
                    base_ref: created.base_commit.clone(),
                    created_by_card_id: Some(card_id.to_string()),
                    created_at: self.now(),
                })?;
                s.card_directory_set_worktree(&dir.id, Some(&id))?;
                s.worktree_get(&id)?
                    .ok_or(switchyard_store::StoreError::NotFound("worktree"))
            })
        })?;
        self.data_changed(vec![change(
            DataEntity::Worktree,
            &[&id],
            DataChangeOp::Upsert,
        )]);
        Ok(row)
    }

    /// Recreates a removed worktree at the same path on its kept branch and revives the same
    /// row (`commands.md` section 4.9, the checks in their order).
    fn recreate_worktree(
        &self,
        dir: &DirectoryRow,
        row: &WorktreeRow,
        recreate_branch: bool,
    ) -> Result<WorktreeRow, CoreError> {
        // Steps 1 to 4 are `switchyard_worktree::recreate`; step 5 is below.
        if let Some(parent) = Path::new(&row.path).parent() {
            let _ = switchyard_platform::paths::create_private_dir_all(parent);
        }
        recreate(
            self.worktrees.as_ref(),
            &RecreateWorktree {
                repo_root: PathBuf::from(&row.repo_path),
                path: PathBuf::from(&row.path),
                branch: row.branch.clone(),
                base_ref: Some(row.base_ref.clone()),
                recreate_branch,
            },
        )
        .map_err(|e| from_worktree_in(e, &dir.id))?;
        // 5. one transaction: clear `removed_at`.
        let revived = self.db(|s| s.worktree_revive(&row.id))?;
        self.data_changed(vec![change(
            DataEntity::Worktree,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        Ok(revived)
    }

    pub(crate) async fn worktree_create_impl(
        self: &Arc<Self>,
        req: WorktreeCreateRequest,
    ) -> Result<CardDirectory, CoreError> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || this.worktree_create_blocking(&req))
            .await
            .map_err(|_| crate::error::internal("worktree task failed"))?
    }

    fn worktree_create_blocking(
        &self,
        req: &WorktreeCreateRequest,
    ) -> Result<CardDirectory, CoreError> {
        let card = self
            .db(|s| s.card_get(&req.card_id))?
            .ok_or_else(|| not_found("card"))?;
        let dir = self
            .db(|s| s.card_directory_get(&req.directory_id))?
            .filter(|d| d.card_id == card.id)
            .ok_or_else(|| not_found("directory"))?;
        if dir.mode != DirectoryMode::NewWorktree {
            return Err(invalid(
                "directoryId",
                "the directory is not a new-worktree directory",
            ));
        }
        // One creation of a directory's worktree at a time, whoever asks (this command or a
        // start of the card).
        let _creating = self
            .busy_guard(format!("dir:{}", dir.id))
            .ok_or_else(|| err(ErrorCode::InvalidState, "the worktree is being created"))?;
        let existing = match &dir.worktree_id {
            Some(id) => self.db(|s| s.worktree_get(id))?,
            None => None,
        };
        match existing {
            None => {
                if req.recreate_branch.is_some() {
                    return Err(invalid(
                        "recreateBranch",
                        "the directory has no removed worktree",
                    ));
                }
                self.create_new_worktree(&card.id, &dir)?;
            }
            Some(row) if row.removed_at.is_none() => {
                return Err(invalid(
                    "directoryId",
                    "the worktree exists and is not removed",
                ));
            }
            Some(row) => {
                self.recreate_worktree(&dir, &row, req.recreate_branch.unwrap_or(false))?;
            }
        }
        self.directories_of(&card.id)?
            .into_iter()
            .find(|d| d.id == dir.id)
            .ok_or_else(|| not_found("directory"))
    }

    // ---- status, list, inspect ----------------------------------------------------------

    pub(crate) async fn worktree_status_impl(
        self: &Arc<Self>,
        worktree_id: String,
    ) -> Result<WorktreeStatus, CoreError> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || this.worktree_status_blocking(&worktree_id))
            .await
            .map_err(|_| crate::error::internal("worktree task failed"))?
    }

    fn worktree_status_blocking(&self, worktree_id: &str) -> Result<WorktreeStatus, CoreError> {
        let row = self
            .db(|s| s.worktree_get(worktree_id))?
            .ok_or_else(|| not_found("worktree"))?;
        if row.removed_at.is_some() {
            return Ok(WorktreeStatus {
                worktree_id: row.id,
                exists: Path::new(&row.path).exists(),
                dirty: false,
                changed_files: 0,
                branch: None,
            });
        }
        let status = self
            .worktrees
            .status(Path::new(&row.path))
            .map_err(from_worktree)?;
        Ok(WorktreeStatus {
            worktree_id: row.id,
            exists: status.exists,
            dirty: status.dirty,
            changed_files: status.changed_files,
            branch: status.branch,
        })
    }

    pub(crate) fn worktree_list_impl(
        &self,
        req: &WorktreeListRequest,
    ) -> Result<Vec<WorktreeInfo>, CoreError> {
        if let Some(card_id) = &req.card_id
            && self.db(|s| s.card_get(card_id))?.is_none()
        {
            return Err(not_found("card"));
        }
        let rows = self.db(|s| {
            s.worktrees_list(WorktreeQuery {
                repo_path: req.repo_path.as_deref(),
                card_id: req.card_id.as_deref(),
                include_removed: req.include_removed.unwrap_or(false),
            })
        })?;
        Ok(rows
            .into_iter()
            .map(|w| {
                let exists = Path::new(&w.path).exists();
                w.into_info(exists)
            })
            .collect())
    }

    pub(crate) async fn directory_inspect_impl(
        self: &Arc<Self>,
        path: String,
    ) -> Result<DirectoryInfo, CoreError> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let p = Path::new(&path);
            let meta = std::fs::metadata(p).ok();
            let is_directory = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
            let info = if is_directory {
                this.worktrees.inspect(p).ok()
            } else {
                None
            };
            DirectoryInfo {
                exists: meta.is_some(),
                is_directory,
                git_root: info
                    .as_ref()
                    .and_then(|i| i.git_root.as_ref())
                    .map(|p| p.to_string_lossy().into_owned()),
                current_branch: info.as_ref().and_then(|i| i.current_branch.clone()),
                is_worktree: info.as_ref().is_some_and(|i| i.is_worktree),
                path,
            }
        })
        .await
        .map_err(|_| crate::error::internal("directory task failed"))
    }

    // ---- removal ------------------------------------------------------------------------

    pub(crate) async fn worktree_remove_impl(
        self: &Arc<Self>,
        req: WorktreeRemoveRequest,
    ) -> Result<(), CoreError> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || this.worktree_remove_blocking(&req))
            .await
            .map_err(|_| crate::error::internal("worktree task failed"))?
    }

    fn issue_token(&self, worktree_id: &str, dirty_step: bool) -> Result<String, CoreError> {
        let token = random_hex(16)?;
        let mut tokens = lock(&self.confirm_tokens);
        let now = self.now();
        tokens.retain(|_, t| t.expires_at > now);
        tokens.insert(
            token.clone(),
            ConfirmToken {
                worktree_id: worktree_id.to_string(),
                scope: None,
                dirty_ids: Vec::new(),
                dirty_step,
                expires_at: now + TOKEN_TTL_MS,
            },
        );
        Ok(token)
    }

    fn confirmation_error(
        kind: ConfirmationKind,
        row: &WorktreeRow,
        changed_files: u32,
        token: String,
    ) -> CoreError {
        CoreError {
            code: ErrorCode::ConfirmationRequired,
            message: match kind {
                ConfirmationKind::RemoveDirtyWorktree => {
                    "the worktree has uncommitted changes; confirm again to remove it".to_string()
                }
                _ => "confirm the removal of the worktree".to_string(),
            },
            details: Some(Box::new(ErrorDetails::Confirmation {
                confirmation: kind,
                live_session_count: None,
                card_ids: None,
                changed_files: Some(changed_files),
                worktree_path: Some(row.path.clone()),
                token: Some(token),
                worktrees: None,
            })),
        }
    }

    fn worktree_remove_blocking(&self, req: &WorktreeRemoveRequest) -> Result<(), CoreError> {
        // (1) the row.
        let row = self
            .db(|s| s.worktree_get(&req.worktree_id))?
            .ok_or_else(|| not_found("worktree"))?;
        // (2) already removed: nothing to do, no token, no git.
        if row.removed_at.is_some() {
            return Ok(());
        }
        // (3) in use by a card with a live process; checked before any token is touched. The
        // worktree is marked busy first and the sessions read after, while a start reserves
        // its card first and reads the mark after: one of the two always sees the other.
        let _removing = self
            .busy_guard(format!("wt:{}", row.id))
            .ok_or_else(|| err(ErrorCode::InvalidState, "the worktree is being removed"))?;
        let users = self.db(|s| s.worktree_users(&row.id))?;
        if users.iter().any(|card| self.is_live(card)) {
            return Err(err(
                ErrorCode::WorktreeInUse,
                "a card using this worktree has a live process",
            ));
        }
        // (4) the token protocol, with the dirtiness read now.
        let status = self
            .worktrees
            .status(Path::new(&row.path))
            .map_err(from_worktree)?;
        let first_prompt = |this: &Self| -> Result<(), CoreError> {
            let token = this.issue_token(&row.id, false)?;
            Err(Self::confirmation_error(
                ConfirmationKind::RemoveWorktree,
                &row,
                status.changed_files,
                token,
            ))
        };
        let Some(confirmation) = &req.confirmation else {
            return first_prompt(self);
        };
        // A presented token is consumed by this call, whatever follows.
        let held = lock(&self.confirm_tokens).remove(&confirmation.token);
        let now = self.now();
        let step_dirty = confirmation.kind == WorktreeConfirmationKind::RemoveDirtyWorktree;
        let valid = held.as_ref().is_some_and(|t| {
            t.scope.is_none()
                && t.worktree_id == row.id
                && t.expires_at > now
                && t.dirty_step == step_dirty
        });
        if !valid {
            return first_prompt(self);
        }
        if !step_dirty && status.dirty {
            let token = self.issue_token(&row.id, true)?;
            return Err(Self::confirmation_error(
                ConfirmationKind::RemoveDirtyWorktree,
                &row,
                status.changed_files,
                token,
            ));
        }
        // (5) remove; the dirtiness is the one just read ("re-checked at removal time"). A shell
        // that started in the worktree is closed first, without asking (`commands.md` 4.20).
        let _shells = self.close_shells_in_blocking(Path::new(&row.path));
        self.worktrees
            .remove(
                Path::new(&row.repo_path),
                Path::new(&row.path),
                status.dirty,
            )
            .map_err(from_worktree)?;
        let at = self.now();
        self.db(|s| s.worktree_mark_removed(&row.id, at))?;
        self.data_changed(vec![change(
            DataEntity::Worktree,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        Ok(())
    }

    // ---- bulk removal (issue #17) ------------------------------------------------------

    pub(crate) async fn worktrees_remove_impl(
        self: &Arc<Self>,
        req: WorktreesRemoveRequest,
    ) -> Result<WorktreesRemoveResult, CoreError> {
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || this.worktrees_remove_blocking(&req))
            .await
            .map_err(|_| crate::error::internal("worktree task failed"))?
    }

    /// The cards in scope, in card order, and the scope's key for the tokens.
    fn cards_in_scope(
        &self,
        scope: &WorktreesScope,
    ) -> Result<(String, Vec<switchyard_store::CardRow>), CoreError> {
        match scope {
            WorktreesScope::Card { card_id } => {
                let card = self
                    .db(|s| s.card_get(card_id))?
                    .ok_or_else(|| not_found("card"))?;
                Ok((format!("card:{card_id}"), vec![card]))
            }
            WorktreesScope::Cards { card_ids } => {
                if card_ids.is_empty() || card_ids.len() > 1000 {
                    return Err(crate::error::invalid(
                        "cardIds",
                        "between 1 and 1000 card IDs",
                    ));
                }
                // Each card once; the token is bound to the set, in any order.
                let mut ids: Vec<&str> = card_ids.iter().map(String::as_str).collect();
                ids.sort_unstable();
                ids.dedup();
                let mut cards = Vec::with_capacity(ids.len());
                for id in &ids {
                    cards.push(
                        self.db(|s| s.card_get(id))?
                            .ok_or_else(|| not_found("card"))?,
                    );
                }
                cards.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
                Ok((format!("cards:{}", ids.join(",")), cards))
            }
            WorktreesScope::Board { board_id } => {
                self.db(|s| s.board_get(board_id))?
                    .ok_or_else(|| not_found("board"))?;
                let cards = self.db(|s| {
                    s.cards_list(CardQuery {
                        board_id: Some(board_id),
                        include_archived: true,
                    })
                })?;
                Ok((format!("board:{board_id}"), cards))
            }
        }
    }

    fn issue_scope_token(
        &self,
        scope_key: &str,
        dirty_ids: Vec<String>,
    ) -> Result<String, CoreError> {
        let token = random_hex(16)?;
        let mut tokens = lock(&self.confirm_tokens);
        let now = self.now();
        tokens.retain(|_, t| t.expires_at > now);
        tokens.insert(
            token.clone(),
            ConfirmToken {
                worktree_id: String::new(),
                scope: Some(scope_key.to_string()),
                dirty_step: !dirty_ids.is_empty(),
                dirty_ids,
                expires_at: now + TOKEN_TTL_MS,
            },
        );
        Ok(token)
    }

    fn scope_confirmation_error(
        kind: ConfirmationKind,
        items: Vec<WorktreeRemovalItem>,
        skipped: &[String],
        token: String,
    ) -> CoreError {
        let changed: u32 = items.iter().map(|i| i.changed_files).sum();
        CoreError {
            code: ErrorCode::ConfirmationRequired,
            message: match kind {
                ConfirmationKind::RemoveDirtyWorktrees => {
                    "some worktrees have uncommitted changes; confirm again to remove them"
                }
                _ => "confirm the removal of the worktrees",
            }
            .to_string(),
            details: Some(Box::new(ErrorDetails::Confirmation {
                confirmation: kind,
                live_session_count: None,
                card_ids: (!skipped.is_empty()).then(|| skipped.to_vec()),
                changed_files: Some(changed),
                worktree_path: None,
                token: Some(token),
                worktrees: Some(items),
            })),
        }
    }

    fn worktrees_remove_blocking(
        &self,
        req: &WorktreesRemoveRequest,
    ) -> Result<WorktreesRemoveResult, CoreError> {
        let (scope_key, cards) = self.cards_in_scope(&req.scope)?;
        // Live cards are skipped; for one card the call is refused.
        let mut skipped: Vec<String> = Vec::new();
        for card in cards.iter().filter(|c| self.is_live(&c.id)) {
            if matches!(req.scope, WorktreesScope::Card { .. }) {
                return Err(err(ErrorCode::SessionActive, "the card has a live process"));
            }
            skipped.push(card.id.clone());
        }
        // The worktrees in scope, each once, with the first in-scope card that names it.
        let mut targets: Vec<(WorktreeRow, String)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for card in &cards {
            if skipped.contains(&card.id) {
                continue;
            }
            let dirs = self.db(|s| s.card_directories(&card.id))?;
            for id in dirs.iter().filter_map(|d| d.worktree_id.as_ref()) {
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Some(row) = self.db(|s| s.worktree_get(id))? else {
                    continue;
                };
                if row.removed_at.is_some() {
                    continue;
                }
                // Another user of the worktree has a live process: leave it, name the card.
                let users = self.db(|s| s.worktree_users(&row.id))?;
                if users.iter().any(|u| self.is_live(u)) {
                    if !skipped.contains(&card.id) {
                        skipped.push(card.id.clone());
                    }
                    continue;
                }
                targets.push((row, card.id.clone()));
            }
        }
        let mut result = WorktreesRemoveResult {
            skipped_card_ids: skipped.clone(),
            ..Default::default()
        };
        if targets.is_empty() {
            return Ok(result);
        }
        // Dirtiness read now. A worktree whose status cannot be read is listed as clean and
        // fails at removal time.
        let items: Vec<WorktreeRemovalItem> = targets
            .iter()
            .map(|(row, card_id)| {
                let status = self.worktrees.status(Path::new(&row.path)).ok();
                WorktreeRemovalItem {
                    worktree_id: row.id.clone(),
                    card_id: card_id.clone(),
                    path: row.path.clone(),
                    branch: row.branch.clone(),
                    dirty: status.as_ref().is_some_and(|s| s.dirty),
                    changed_files: status.as_ref().map_or(0, |s| s.changed_files),
                }
            })
            .collect();
        // A presented token is consumed by this call, whatever follows.
        let step = req.confirmation.as_ref().and_then(|c| {
            let held = lock(&self.confirm_tokens).remove(&c.token)?;
            let dirty_step = c.kind == WorktreesConfirmationKind::RemoveDirtyWorktrees;
            (held.scope.as_deref() == Some(scope_key.as_str())
                && held.expires_at > self.now()
                && held.dirty_step == dirty_step)
                .then_some((c.kind, held.dirty_ids))
        });
        // The worktrees this call may force: those the second-step prompt listed, unless the
        // caller keeps the dirty ones.
        let forcible: Vec<String> = match step {
            None => {
                let token = self.issue_scope_token(&scope_key, Vec::new())?;
                return Err(Self::scope_confirmation_error(
                    ConfirmationKind::RemoveWorktrees,
                    items,
                    &skipped,
                    token,
                ));
            }
            Some((WorktreesConfirmationKind::RemoveWorktrees, _)) => {
                if items.iter().any(|i| i.dirty) {
                    let token = self.issue_scope_token(
                        &scope_key,
                        items
                            .iter()
                            .filter(|i| i.dirty)
                            .map(|i| i.worktree_id.clone())
                            .collect(),
                    )?;
                    let dirty = items.into_iter().filter(|i| i.dirty).collect();
                    return Err(Self::scope_confirmation_error(
                        ConfirmationKind::RemoveDirtyWorktrees,
                        dirty,
                        &skipped,
                        token,
                    ));
                }
                Vec::new()
            }
            Some((WorktreesConfirmationKind::RemoveDirtyWorktrees, ids)) => {
                if req.keep_dirty.unwrap_or(false) {
                    Vec::new()
                } else {
                    ids
                }
            }
        };
        for (row, _) in &targets {
            match self.remove_one_of_many(row, forcible.contains(&row.id)) {
                Ok(true) => result.removed.push(row.id.clone()),
                Ok(false) => result.kept_dirty.push(row.id.clone()),
                Err(message) => result.failed.push(WorktreeRemovalFailure {
                    worktree_id: row.id.clone(),
                    path: row.path.clone(),
                    message,
                }),
            }
        }
        if !result.removed.is_empty() {
            let ids: Vec<&str> = result.removed.iter().map(String::as_str).collect();
            self.data_changed(vec![change(
                DataEntity::Worktree,
                &ids,
                DataChangeOp::Upsert,
            )]);
        }
        Ok(result)
    }

    /// Steps 3 and 5 of `worktree_remove` for one worktree of a bulk removal. `Ok(true)` is
    /// removed, `Ok(false)` is kept because it is dirty and not forced; `Err` is the one-line
    /// reason it failed.
    fn remove_one_of_many(&self, row: &WorktreeRow, force_dirty: bool) -> Result<bool, String> {
        let _removing = self
            .busy_guard(format!("wt:{}", row.id))
            .ok_or_else(|| "the worktree is being removed".to_string())?;
        // Removed by another call since the listing: nothing left to do.
        let current = self
            .db(|s| s.worktree_get(&row.id))
            .map_err(|e| e.message)?;
        if current.is_none_or(|w| w.removed_at.is_some()) {
            return Err("the worktree is already removed".to_string());
        }
        let users = self
            .db(|s| s.worktree_users(&row.id))
            .map_err(|e| e.message)?;
        if users.iter().any(|card| self.is_live(card)) {
            return Err("a card using this worktree has a live process".to_string());
        }
        let status = self
            .worktrees
            .status(Path::new(&row.path))
            .map_err(|e| from_worktree(e).message)?;
        if status.dirty && !force_dirty {
            return Ok(false);
        }
        let _shells = self.close_shells_in_blocking(Path::new(&row.path));
        self.worktrees
            .remove(
                Path::new(&row.repo_path),
                Path::new(&row.path),
                status.dirty,
            )
            .map_err(|e| from_worktree(e).message)?;
        let at = self.now();
        self.db(|s| s.worktree_mark_removed(&row.id, at))
            .map_err(|e| e.message)?;
        Ok(true)
    }
}
