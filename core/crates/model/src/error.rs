//! The error envelope (`commands.md` section 2).

use serde::{Deserialize, Serialize};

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
    ColumnNotEmpty,
    PromptTooLong,
    Storage,
    Internal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmationKind {
    DeleteCardWithSession,
    RemoveWorktree,
    RemoveDirtyWorktree,
    QuitWithLiveSessions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    },
    Git {
        exit_code: Option<i32>,
        stderr_first_line: String,
    },
    Limit {
        limit: u64,
        actual: u64,
    },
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

    /// The error returned by skeleton stubs: code `internal`, message names the function.
    pub fn not_implemented(what: &str) -> Self {
        Self::new(ErrorCode::Internal, format!("not implemented: {what}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
