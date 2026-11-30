//! `switchyard-worktree`: `WorktreeOps` over the git CLI.
//!
//! Contract: `docs/contracts/adapter.md` section 8 and `docs/contracts/commands.md` sections
//! 4.7 and 4.9 (recreating a removed worktree). Owner: adapter-engineer.
//!
//! Everything goes through the `git` program, run by `platform::process::run_capture` with
//! the child environment of the platform module, never through a shell. Git is never run with
//! `-f` or `--force` unless the caller passes `force` to [`WorktreeOps::remove`], and nothing
//! here deletes a branch, or deletes, moves or overwrites a folder git does not list.
//!
//! Logging: nothing in this crate logs. Errors carry git's exit code and the first line of
//! its standard error (it names paths and branches, not content).
//!
//! Public API, in the order the core uses it:
//!
//! 1. [`GitWorktreeOps::new`] once per `AppCore` (`parent_env`, login `PATH`).
//! 2. [`WorktreeOps::inspect`] for `directory_inspect` and `SettingsLookup::project_root`.
//! 3. [`worktree_path`] then [`WorktreeOps::create`] for a new worktree.
//! 4. [`recreate`] to bring a removed worktree back at its old path (`worktree_create`).
//! 5. [`WorktreeOps::status`], [`WorktreeOps::list`], [`WorktreeOps::branch_exists`] and
//!    [`WorktreeOps::remove`] for the rest of section 4.9.

mod branch_name;
mod git;
mod parse;
mod recreate;
mod slug;

use std::path::{Path, PathBuf};

pub use branch_name::{card_branch_name, card_slug};
pub use git::GitWorktreeOps;
pub use recreate::{RecreateWorktree, Recreated, recreate};
pub use slug::{branch_slug, repo_slug, worktree_path};

/// What `inspect` found out about a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    /// Top of this checkout (a linked worktree's own folder for a worktree).
    pub git_root: Option<PathBuf>,
    /// The main checkout's root: the parent of the absolute git common directory.
    pub main_root: Option<PathBuf>,
    /// `None` on a detached HEAD or a repository with no commit yet.
    pub current_branch: Option<String>,
    pub is_worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateWorktree {
    pub repo_root: PathBuf,
    /// New worktree: from [`worktree_path`]. Recreation: the removed row's kept path.
    pub path: PathBuf,
    pub branch: String,
    pub base_ref: Option<String>,
    /// `true` when re-adding a removed worktree on its kept branch; `false` with `base_ref`
    /// set to the row's base when that branch was deleted and the caller asked for
    /// `recreateBranch` (`commands.md` section 4.9).
    pub existing_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedWorktree {
    pub path: PathBuf,
    pub branch: String,
    /// `git rev-parse HEAD` in the new worktree.
    pub base_commit: String,
}

/// One entry of `git worktree list --porcelain`. The first entry is the main checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktree {
    /// As git prints it (not canonicalised).
    pub path: PathBuf,
    pub head: Option<String>,
    /// Short branch name; `None` for a detached HEAD.
    pub branch: Option<String>,
    /// Registered, but its folder is missing.
    pub prunable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    /// The folder exists.
    pub exists: bool,
    pub dirty: bool,
    /// Entries of `git status --porcelain=v1 -z`: modified, staged and untracked each count
    /// once per path (an untracked folder counts once, a rename counts once).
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
    /// The folder exists and is not an empty directory, or another worktree is there.
    #[error("worktree path taken")]
    PathTaken,
    /// Settled by contract errata 25. The recreate procedure
    /// (`commands.md` section 4.9, step 2) needs it, and `create` with `existing_branch`
    /// returns it when the kept branch is gone. The core maps it to `branchNotFound`.
    #[error("branch not found")]
    BranchNotFound,
    #[error("git failed (exit {exit_code:?}): {stderr_first_line}")]
    Git {
        exit_code: Option<i32>,
        stderr_first_line: String,
    },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub trait WorktreeOps: Send + Sync {
    /// Never fails for a directory that is not in a repository: every field is then `None`.
    fn inspect(&self, path: &Path) -> Result<RepoInfo, WorktreeError>;
    fn create(&self, req: &CreateWorktree) -> Result<CreatedWorktree, WorktreeError>;
    fn list(&self, repo_root: &Path) -> Result<Vec<GitWorktree>, WorktreeError>;
    fn branch_exists(&self, repo_root: &Path, branch: &str) -> Result<bool, WorktreeError>;
    /// `exists: false` when the folder is missing. A folder that exists but is not a git
    /// working tree is `NotARepository`.
    fn status(&self, worktree_path: &Path) -> Result<GitStatus, WorktreeError>;
    /// `git worktree remove [--force] <path>`. Never deletes the branch.
    fn remove(
        &self,
        repo_root: &Path,
        worktree_path: &Path,
        force: bool,
    ) -> Result<(), WorktreeError>;
}
