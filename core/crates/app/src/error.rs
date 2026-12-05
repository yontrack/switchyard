//! Error constructors. Messages are English, for display, and never carry prompts, titles,
//! terminal content, tokens or paths of user files beyond what the contract allows
//! (`README.md` section 6).

use switchyard_model::{CoreError, ErrorCode, ErrorDetails};
use switchyard_worktree::WorktreeError;

pub(crate) fn err(code: ErrorCode, message: impl Into<String>) -> CoreError {
    CoreError::new(code, message)
}

pub(crate) fn not_found(what: &str) -> CoreError {
    err(
        ErrorCode::NotFound,
        format!("{} not found", user_noun(what)),
    )
}

/// What the user calls an entity: a board is a space.
pub(crate) fn user_noun(what: &str) -> &str {
    if what == "board" { "space" } else { what }
}

/// `invalidArgument` with `details.kind = 'validation'`.
pub(crate) fn invalid(field: &str, reason: &str) -> CoreError {
    CoreError {
        code: ErrorCode::InvalidArgument,
        message: format!("invalid argument {field}: {reason}"),
        details: Some(Box::new(ErrorDetails::Validation {
            field: field.to_string(),
            reason: reason.to_string(),
        })),
    }
}

pub(crate) fn internal(message: impl Into<String>) -> CoreError {
    err(ErrorCode::Internal, message)
}

/// `branchNotFound` and `worktreePathOccupied` carry the blocked directory (errata 14).
pub(crate) fn with_directory_details(
    code: ErrorCode,
    message: &str,
    directory_id: &str,
) -> CoreError {
    CoreError {
        code,
        message: message.to_string(),
        details: Some(Box::new(ErrorDetails::Directory {
            directory_id: directory_id.to_string(),
        })),
    }
}

/// [`from_worktree`] for an error of a directory's worktree: `branchNotFound` and
/// `worktreePathOccupied` name the blocked directory (errata 14).
pub(crate) fn from_worktree_in(error: WorktreeError, directory_id: &str) -> CoreError {
    match error {
        WorktreeError::BranchNotFound => with_directory_details(
            ErrorCode::BranchNotFound,
            "the kept branch no longer exists",
            directory_id,
        ),
        WorktreeError::PathTaken => with_directory_details(
            ErrorCode::WorktreePathOccupied,
            "the worktree folder holds something else",
            directory_id,
        ),
        other => from_worktree(other),
    }
}

/// Maps a git-layer error. The first stderr line of git names paths and branches, not
/// content, and is allowed in messages and in `details` (`README.md` section 6).
pub(crate) fn from_worktree(error: WorktreeError) -> CoreError {
    match error {
        WorktreeError::NotARepository => err(
            ErrorCode::NotAGitRepository,
            "the directory is not inside a git repository",
        ),
        WorktreeError::BranchExists => err(ErrorCode::BranchExists, "the branch already exists"),
        WorktreeError::InvalidBranchName => invalid("branchName", "not a valid git branch name"),
        WorktreeError::PathTaken => err(
            ErrorCode::WorktreePathOccupied,
            "the worktree folder is taken",
        ),
        WorktreeError::Git {
            exit_code,
            stderr_first_line,
        } => CoreError {
            code: ErrorCode::GitFailed,
            message: format!("git failed: {stderr_first_line}"),
            details: Some(Box::new(ErrorDetails::Git {
                exit_code,
                stderr_first_line,
            })),
        },
        WorktreeError::Io(e) => err(
            ErrorCode::GitFailed,
            format!("worktree operation failed: {}", e.kind()),
        ),
        WorktreeError::BranchNotFound => {
            err(ErrorCode::BranchNotFound, "the branch no longer exists")
        }
    }
}
