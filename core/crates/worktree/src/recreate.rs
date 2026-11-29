//! Recreating a removed worktree (`commands.md` section 4.9, "Recreating a removed
//! worktree", steps 1 to 4). Step 5, the database transaction, is the core's.
//!
//! The procedure re-adds the worktree **at the removed row's path, on its kept branch**. It
//! never uses `-f`, never deletes a branch, and never deletes, moves or overwrites a folder
//! git does not list: a folder that holds anything else is [`WorktreeError::PathTaken`] and
//! the user clears it.

use std::path::{Path, PathBuf};

use switchyard_platform::paths::canonical_for_compare;

use crate::git::path_is_free;
use crate::{CreateWorktree, CreatedWorktree, GitWorktree, WorktreeError, WorktreeOps};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecreateWorktree {
    /// The row's `repo_path`.
    pub repo_root: PathBuf,
    /// The row's `path`: where the worktree is re-added.
    pub path: PathBuf,
    /// The row's `branch`.
    pub branch: String,
    /// The row's `base_ref`: the commit recorded at first creation. Used only to create the
    /// branch anew when it was deleted and `recreate_branch` is set.
    pub base_ref: Option<String>,
    /// `recreateBranch: true` of the request; ignored when the branch exists.
    pub recreate_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recreated {
    /// Someone re-added it by hand: git already lists it at the path on the branch. No git
    /// command changed anything.
    Adopted(GitWorktree),
    /// Re-added with `git worktree add`.
    Added(CreatedWorktree),
}

fn canonical(path: &Path) -> PathBuf {
    canonical_for_compare(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Run steps 1 to 4 of the procedure, each stopping the call:
///
/// 1. `NotARepository` if `repo_root` is no longer a git repository.
/// 2. Branch check: a missing branch is `BranchNotFound` unless `recreate_branch`, which
///    creates it anew at `base_ref`.
/// 3. Path check against `ops.list` (paths compared with `canonical_for_compare`):
///    - listed, not prunable, on the branch: adopt;
///    - listed, not prunable, on another branch or detached: `PathTaken`;
///    - listed as prunable (registered, folder missing): clear that one stale registration
///      with `ops.remove(repo_root, path, false)`, then re-add; a locked registration makes
///      that fail with `Git`;
///    - not listed, folder missing or an empty directory: re-add;
///    - not listed, folder is a file, a symbolic link or a non-empty directory: `PathTaken`.
/// 4. `ops.create` (`git worktree add`); a branch checked out in another worktree, or any
///    other git error, is `Git` with nothing changed.
///
/// Conservative reading: a prunable entry whose folder somehow exists and holds something is
/// `PathTaken` before anything is cleared (the contract's prunable case is "folder missing").
pub fn recreate(ops: &dyn WorktreeOps, req: &RecreateWorktree) -> Result<Recreated, WorktreeError> {
    // Step 1. `list` answers `NotARepository` itself.
    let listed = ops.list(&req.repo_root)?;

    // Step 2.
    let branch_exists = ops.branch_exists(&req.repo_root, &req.branch)?;
    if !branch_exists && !req.recreate_branch {
        return Err(WorktreeError::BranchNotFound);
    }

    // Step 3.
    let wanted = canonical(&req.path);
    let at_path = listed.iter().find(|w| canonical(&w.path) == wanted);
    // A locked registration whose folder is gone is not reported as `prunable` by git (it is
    // never pruned), but it is just as stale: adopting it would hand back a folder that is
    // not there. Treat a listed entry with no folder like a prunable one; removing a locked
    // registration then fails in git, which is the contract's `gitFailed`.
    match at_path {
        Some(w) if !w.prunable && w.path.is_dir() => {
            return if branch_exists && w.branch.as_deref() == Some(req.branch.as_str()) {
                Ok(Recreated::Adopted(w.clone()))
            } else {
                Err(WorktreeError::PathTaken)
            };
        }
        Some(stale) => {
            if !path_is_free(&req.path)? {
                return Err(WorktreeError::PathTaken);
            }
            ops.remove(&req.repo_root, &stale.path, false)?;
        }
        None => {
            if !path_is_free(&req.path)? {
                return Err(WorktreeError::PathTaken);
            }
        }
    }

    // Step 4.
    let created = ops.create(&CreateWorktree {
        repo_root: req.repo_root.clone(),
        path: req.path.clone(),
        branch: req.branch.clone(),
        base_ref: req.base_ref.clone(),
        existing_branch: branch_exists,
    })?;
    Ok(Recreated::Added(created))
}
