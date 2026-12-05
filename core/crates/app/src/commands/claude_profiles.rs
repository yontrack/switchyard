//! Claude profiles and the profile of a board (`commands.md` section 4.14).

use std::path::{Path, PathBuf};

use switchyard_model::{
    BUILTIN_DEFAULT_PROFILE, Board, BoardSetClaudeProfileRequest, ClaudeProfile,
    ClaudeProfileCreateRequest, ClaudeProfileDeleteRequest, ClaudeProfileUpdateRequest, CoreError,
    DataChangeOp, DataEntity, ErrorCode,
};
use switchyard_store::{ClaudeProfileError, StoreError};

use crate::core::AppCore;
use crate::error::{err, invalid, not_found};
use crate::inner::{Inner, change, new_id};

const NAME_MAX: usize = 100;

/// A profile name: trimmed, 1 to 100 characters (`reason` is the contract's).
fn clean_profile_name(raw: &str) -> Result<String, CoreError> {
    let name = raw.trim();
    match name.chars().count() {
        0 => Err(invalid("name", "empty")),
        n if n > NAME_MAX => Err(invalid("name", "tooLong")),
        _ => Ok(name.to_string()),
    }
}

/// `~` or `~/...` against `home`; anything else unchanged.
fn expand_home(raw: &str, home: &Path) -> PathBuf {
    if raw == "~" {
        home.to_path_buf()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(raw)
    }
}

/// A profile directory as stored: trimmed, `~` expanded, absolute, an existing directory
/// (symbolic links followed). Not canonicalised, never created.
fn clean_config_dir(raw: &str, home: &Path) -> Result<String, CoreError> {
    let expanded = expand_home(raw.trim(), home);
    if !expanded.is_absolute() {
        return Err(invalid("configDir", "notAbsolute"));
    }
    if !expanded.is_dir() {
        return Err(err(
            ErrorCode::DirectoryNotFound,
            "the Claude configuration directory does not exist or is not a directory",
        ));
    }
    expanded
        .into_os_string()
        .into_string()
        .map_err(|_| invalid("configDir", "notAbsolute"))
}

fn profile_error(error: ClaudeProfileError) -> CoreError {
    match error {
        ClaudeProfileError::DuplicateName => invalid("name", "duplicate"),
        ClaudeProfileError::Store(e) => e.into(),
    }
}

impl Inner {
    /// `Ok` when `id` is the built-in Default or a stored profile; `notFound` otherwise.
    pub(crate) fn require_profile_id(&self, id: &str) -> Result<(), CoreError> {
        if id == BUILTIN_DEFAULT_PROFILE {
            return Ok(());
        }
        self.db(|s| s.claude_profile_get(id))?
            .map(|_| ())
            .ok_or_else(|| not_found("Claude profile"))
    }

    /// The profile directory a new session of `board_id` records: the board's profile, else
    /// the app default; `None` for the built-in Default (`commands.md` section 4.14). A profile
    /// ID that no longer resolves (not reachable: deletion is refused while it is named) counts
    /// as Default.
    pub(crate) fn resolve_profile_dir(&self, board_id: &str) -> Result<Option<String>, CoreError> {
        let board = self
            .db(|s| s.board_get(board_id))?
            .ok_or_else(|| not_found("board"))?;
        let id = board
            .claude_profile_id
            .unwrap_or_else(|| self.settings_now().default_claude_profile_id);
        if id == BUILTIN_DEFAULT_PROFILE {
            return Ok(None);
        }
        Ok(self
            .db(|s| s.claude_profile_get(&id))?
            .map(|profile| profile.config_dir))
    }

    /// Step 1 of `session_start` and `session_resume`: a recorded or resolved directory must
    /// still exist. The message names the profile, or the path when no profile has that
    /// directory any more.
    pub(crate) fn check_profile_dir(&self, dir: &str) -> Result<(), CoreError> {
        if Path::new(dir).is_dir() {
            return Ok(());
        }
        let message = match self.db(|s| s.claude_profile_by_dir(dir))? {
            Some(profile) => format!(
                "the directory of the Claude profile \"{}\" no longer exists: {dir}",
                profile.name
            ),
            None => format!("the Claude configuration directory no longer exists: {dir}"),
        };
        Err(err(ErrorCode::DirectoryNotFound, message))
    }
}

impl AppCore {
    /// `claude_profiles_list`.
    pub async fn claude_profiles_list(&self) -> Result<Vec<ClaudeProfile>, CoreError> {
        self.inner.db(|s| s.claude_profiles_list())
    }

    /// `claude_profile_create`.
    pub async fn claude_profile_create(
        &self,
        req: ClaudeProfileCreateRequest,
    ) -> Result<ClaudeProfile, CoreError> {
        let inner = &self.inner;
        let name = clean_profile_name(&req.name)?;
        let dir = clean_config_dir(&req.config_dir, &inner.home_dir)?;
        let id = new_id();
        let profile = {
            let mut store = crate::inner::lock(&inner.store);
            store
                .claude_profile_create(&id, &name, &dir, inner.now())
                .map_err(profile_error)?
        };
        inner.data_changed(vec![change(
            DataEntity::ClaudeProfile,
            &[&id],
            DataChangeOp::Upsert,
        )]);
        Ok(profile)
    }

    /// `claude_profile_update`: affects only sessions created afterwards.
    pub async fn claude_profile_update(
        &self,
        req: ClaudeProfileUpdateRequest,
    ) -> Result<ClaudeProfile, CoreError> {
        let inner = &self.inner;
        let exists = inner.db(|s| s.claude_profile_get(&req.profile_id))?;
        if exists.is_none() {
            return Err(not_found("Claude profile"));
        }
        let name = req
            .patch
            .name
            .as_deref()
            .map(clean_profile_name)
            .transpose()?;
        let dir = req
            .patch
            .config_dir
            .as_deref()
            .map(|d| clean_config_dir(d, &inner.home_dir))
            .transpose()?;
        let profile = {
            let mut store = crate::inner::lock(&inner.store);
            store
                .claude_profile_update(
                    &req.profile_id,
                    name.as_deref(),
                    dir.as_deref(),
                    inner.now(),
                )
                .map_err(profile_error)?
        };
        inner.data_changed(vec![change(
            DataEntity::ClaudeProfile,
            &[&req.profile_id],
            DataChangeOp::Upsert,
        )]);
        Ok(profile)
    }

    /// `claude_profile_delete`: refused while a board (archived ones included) or the app
    /// default names it.
    pub async fn claude_profile_delete(
        &self,
        req: ClaudeProfileDeleteRequest,
    ) -> Result<(), CoreError> {
        let inner = &self.inner;
        // The store and the settings are read and the row deleted under one lock of the store,
        // so a board cannot name the profile in between.
        {
            let mut store = crate::inner::lock(&inner.store);
            if store
                .claude_profile_get(&req.profile_id)
                .map_err(CoreError::from)?
                .is_none()
            {
                return Err(not_found("Claude profile"));
            }
            let in_use = store
                .claude_profile_used_by_board(&req.profile_id)
                .map_err(CoreError::from)?
                || inner.settings_now().default_claude_profile_id == req.profile_id;
            if in_use {
                return Err(invalid("profileId", "profileInUse"));
            }
            store
                .claude_profile_delete(&req.profile_id)
                .map_err(|e: StoreError| CoreError::from(e))?;
        }
        inner.data_changed(vec![change(
            DataEntity::ClaudeProfile,
            &[&req.profile_id],
            DataChangeOp::Delete,
        )]);
        Ok(())
    }

    /// `board_set_claude_profile`: `null` follows the app default.
    pub async fn board_set_claude_profile(
        &self,
        req: BoardSetClaudeProfileRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        if let Some(id) = &req.profile_id {
            inner.require_profile_id(id)?;
        }
        let board = inner.db(|s| {
            s.board_set_claude_profile(&req.board_id, req.profile_id.as_deref(), inner.now())
        })?;
        inner.data_changed(vec![change(
            DataEntity::Board,
            &[&req.board_id],
            DataChangeOp::Upsert,
        )]);
        Ok(board)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilde_expands_only_alone_or_before_a_slash() {
        let home = Path::new("/h");
        assert_eq!(expand_home("~", home), PathBuf::from("/h"));
        assert_eq!(expand_home("~/x/y", home), PathBuf::from("/h/x/y"));
        assert_eq!(expand_home("~bob/x", home), PathBuf::from("~bob/x"));
        assert_eq!(expand_home("/a/~/b", home), PathBuf::from("/a/~/b"));
    }

    #[test]
    fn names_are_trimmed_and_bounded_in_characters() {
        assert_eq!(clean_profile_name("  Work ").unwrap(), "Work");
        assert!(clean_profile_name("   ").is_err());
        assert_eq!(
            clean_profile_name(&"é".repeat(100))
                .unwrap()
                .chars()
                .count(),
            100
        );
        assert!(clean_profile_name(&"é".repeat(101)).is_err());
    }
}
