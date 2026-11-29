//! `switchyard-worktree`: `WorktreeOps` over the git CLI.
//!
//! Contract: `docs/contracts/adapter.md` section 8. Owner: adapter-engineer.
//!
//! SKELETON: the trait, its data types and the error type are real definitions.
//! [`GitWorktreeOps`] is a stub whose every method returns [`WorktreeError::NotImplemented`],
//! and [`worktree_path`] is not written.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    pub git_root: Option<PathBuf>,
    pub main_root: Option<PathBuf>,
    pub current_branch: Option<String>,
    pub is_worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWorktree {
    pub repo_root: PathBuf,
    pub path: PathBuf,
    pub branch: String,
    pub base_ref: Option<String>,
    pub existing_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedWorktree {
    pub path: PathBuf,
    pub branch: String,
    pub base_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktree {
    pub path: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub prunable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    pub exists: bool,
    pub dirty: bool,
    pub changed_files: u32,
    pub branch: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum WorktreeError {
    #[error("not a git repository")]
    NotARepository,
    #[error("branch exists")]
    BranchExists,
    #[error("invalid branch name")]
    InvalidBranchName,
    #[error("worktree path taken")]
    PathTaken,
    #[error("git failed (exit {exit_code:?}): {stderr_first_line}")]
    Git {
        exit_code: Option<i32>,
        stderr_first_line: String,
    },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Skeleton only: the operation has no implementation yet. Remove with the stub.
    #[error("not implemented: {0}")]
    NotImplemented(&'static str),
}

pub trait WorktreeOps: Send + Sync {
    fn inspect(&self, path: &Path) -> Result<RepoInfo, WorktreeError>;
    fn create(&self, req: &CreateWorktree) -> Result<CreatedWorktree, WorktreeError>;
    fn list(&self, repo_root: &Path) -> Result<Vec<GitWorktree>, WorktreeError>;
    fn status(&self, worktree_path: &Path) -> Result<GitStatus, WorktreeError>;
    fn remove(
        &self,
        repo_root: &Path,
        worktree_path: &Path,
        force: bool,
    ) -> Result<(), WorktreeError>;
}

/// STUB implementation of [`WorktreeOps`]: every method returns `NotImplemented`.
#[derive(Debug, Default, Clone, Copy)]
pub struct GitWorktreeOps;

impl WorktreeOps for GitWorktreeOps {
    fn inspect(&self, _path: &Path) -> Result<RepoInfo, WorktreeError> {
        Err(WorktreeError::NotImplemented("inspect"))
    }
    fn create(&self, _req: &CreateWorktree) -> Result<CreatedWorktree, WorktreeError> {
        Err(WorktreeError::NotImplemented("create"))
    }
    fn list(&self, _repo_root: &Path) -> Result<Vec<GitWorktree>, WorktreeError> {
        Err(WorktreeError::NotImplemented("list"))
    }
    fn status(&self, _worktree_path: &Path) -> Result<GitStatus, WorktreeError> {
        Err(WorktreeError::NotImplemented("status"))
    }
    fn remove(
        &self,
        _repo_root: &Path,
        _worktree_path: &Path,
        _force: bool,
    ) -> Result<(), WorktreeError> {
        Err(WorktreeError::NotImplemented("remove"))
    }
}
