//! The error envelope (`commands.md` section 2).

use serde::{Deserialize, Serialize};

use crate::entities::WorktreeRemovalItem;
use crate::ids::CardId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    NotFound,
    InvalidArgument,
    InvalidState,
    ConfirmationRequired,
    SessionActive,
    SessionNotLive,
    NotResumable,
    AgentUnavailable,
    SpawnFailed,
    DirectoryNotFound,
    NotAGitRepository,
    GitFailed,
    BranchExists,
    BranchNotFound,
    WorktreePathOccupied,
    WorktreeInUse,
    PromptTooLong,
    /// A card would hold more than 20 attachments; `details.kind = 'limit'`
    /// (`commands.md` section 4.13).
    TooManyAttachments,
    /// A file is over 20 MiB; `details.kind = 'limit'` (`commands.md` section 4.13).
    AttachmentTooLarge,
    /// `gh` is missing or not logged in, or the repository is not on GitHub
    /// (`commands.md` section 4.12); `details.kind = 'github'`.
    GithubUnavailable,
    /// `gh` returned any other error; `details.kind = 'github'`.
    GithubFailed,
    /// `card_open_terminal` (`commands.md` section 4.9): the primary directory does not exist
    /// on disk (worktree not created yet, removed, or its folder gone).
    PathMissing,
    /// `card_open_terminal`: the opener could not open the directory in the terminal app.
    OpenFailed,
    Storage,
    Internal,
}

/// What went wrong with `gh` (`commands.md` sections 2 and 4.12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GitHubProblem {
    /// No `gh` program on the PATH the core uses; `githubUnavailable`.
    GhNotFound,
    /// `gh auth status` fails; `githubUnavailable`.
    NotAuthenticated,
    /// The repository resolves to no GitHub repository; `githubUnavailable`.
    NotGitHub,
    /// Anything else `gh` reports; `githubFailed`.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmationKind {
    DeleteCardWithSession,
    RemoveWorktree,
    RemoveDirtyWorktree,
    /// `worktrees_remove`, first step (`commands.md` section 4.9).
    RemoveWorktrees,
    /// `worktrees_remove`, second step: some worktrees have uncommitted changes.
    RemoveDirtyWorktrees,
    /// Live sessions, busy shells (`commands.md` section 4.20), or both.
    QuitWithLiveSessions,
    /// `shell_close` on a shell running a command (`commands.md` section 4.20).
    CloseBusyShell,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ErrorDetails {
    Validation {
        field: String,
        reason: String,
    },
    Confirmation {
        confirmation: ConfirmationKind,
        live_session_count: Option<u32>,
        card_ids: Option<Vec<CardId>>,
        changed_files: Option<u32>,
        worktree_path: Option<String>,
        token: Option<String>,
        /// `worktrees_remove` only; `None` otherwise.
        worktrees: Option<Vec<WorktreeRemovalItem>>,
    },
    Git {
        exit_code: Option<i32>,
        stderr_first_line: String,
    },
    Limit {
        limit: u64,
        actual: u64,
    },
    /// `branchNotFound` and `worktreePathOccupied` name the blocked directory (errata 14), so
    /// the UI knows which one without probing.
    Directory {
        directory_id: String,
    },
    /// `githubUnavailable` and `githubFailed` (`commands.md` section 4.12).
    Github {
        problem: GitHubProblem,
        stderr_first_line: Option<String>,
    },
}

// Written by hand (errata 22): the worktree confirmation token must never reach a log, and a
// derived `Debug` would print it.
impl std::fmt::Debug for ErrorDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorDetails::Validation { field, reason } => f
                .debug_struct("Validation")
                .field("field", field)
                .field("reason", reason)
                .finish(),
            ErrorDetails::Confirmation {
                confirmation,
                live_session_count,
                card_ids,
                changed_files,
                worktree_path,
                token,
                worktrees,
            } => f
                .debug_struct("Confirmation")
                .field("confirmation", confirmation)
                .field("live_session_count", live_session_count)
                .field("card_ids", card_ids)
                .field("changed_files", changed_files)
                .field("worktree_path", worktree_path)
                .field("token", &token.as_ref().map(|_| "<redacted>"))
                // Paths are never logged: only the count.
                .field("worktrees", &worktrees.as_ref().map(Vec::len))
                .finish(),
            ErrorDetails::Git {
                exit_code,
                stderr_first_line,
            } => f
                .debug_struct("Git")
                .field("exit_code", exit_code)
                .field("stderr_first_line", stderr_first_line)
                .finish(),
            ErrorDetails::Limit { limit, actual } => f
                .debug_struct("Limit")
                .field("limit", limit)
                .field("actual", actual)
                .finish(),
            ErrorDetails::Directory { directory_id } => f
                .debug_struct("Directory")
                .field("directory_id", directory_id)
                .finish(),
            ErrorDetails::Github {
                problem,
                stderr_first_line,
            } => f
                .debug_struct("Github")
                .field("problem", problem)
                .field("stderr_first_line", stderr_first_line)
                .finish(),
        }
    }
}

/// Never contains prompts, terminal content or tokens (`README.md` section 6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct CoreError {
    pub code: ErrorCode,
    pub message: String,
    /// Boxed to keep `Result<_, CoreError>` small; the wire form is unchanged.
    pub details: Option<Box<ErrorDetails>>,
}

impl CoreError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_debug_hides_the_token() {
        let details = ErrorDetails::Confirmation {
            confirmation: ConfirmationKind::RemoveWorktree,
            live_session_count: None,
            card_ids: None,
            changed_files: Some(2),
            worktree_path: None,
            token: Some("deadbeefsecret".into()),
            worktrees: None,
        };
        let error = CoreError {
            code: ErrorCode::ConfirmationRequired,
            message: "confirm".into(),
            details: Some(Box::new(details.clone())),
        };
        assert!(!format!("{details:?}").contains("deadbeefsecret"));
        assert!(!format!("{error:?}").contains("deadbeefsecret"));
        assert!(!format!("{error:#?}").contains("deadbeefsecret"));
        // The wire form still carries it.
        let wire = serde_json::to_string(&details).unwrap();
        assert!(wire.contains("deadbeefsecret"));
    }

    #[test]
    fn directory_details_wire_form() {
        let e = ErrorDetails::Directory {
            directory_id: "d1".into(),
        };
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"kind":"directory","directoryId":"d1"})
        );
    }

    #[test]
    fn github_details_wire_form() {
        let e = ErrorDetails::Github {
            problem: GitHubProblem::NotGitHub,
            stderr_first_line: None,
        };
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"kind":"github","problem":"notGitHub","stderrFirstLine":null})
        );
        assert_eq!(
            serde_json::to_value(ErrorCode::GithubUnavailable).unwrap(),
            serde_json::json!("githubUnavailable")
        );
        assert_eq!(
            serde_json::to_value(GitHubProblem::GhNotFound).unwrap(),
            serde_json::json!("ghNotFound")
        );
    }

    #[test]
    fn error_wire_form() {
        let e = CoreError::new(ErrorCode::NotAGitRepository, "x");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"code":"notAGitRepository","message":"x","details":null})
        );
        assert_eq!(serde_json::from_value::<CoreError>(v).unwrap(), e);
    }
}
