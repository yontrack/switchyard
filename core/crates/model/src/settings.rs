//! `Settings`, `SettingsPatch` and the notification switches (`commands.md` sections 3 and 4.11).

use serde::{Deserialize, Serialize};
use switchyard_state::NotificationKind;

use crate::entities::Instructions;
use crate::error::{CoreError, ErrorCode, ErrorDetails};
use crate::ids::{BUILTIN_DEFAULT_PROFILE, BoardId, ClaudeProfileId};
use crate::types::{AgentKind, PermissionMode};

/// `Settings.notifications`. The JSON keys are the `NotificationKind` values, so this has the
/// wire form of `Record<NotificationKind, boolean>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotificationSwitches {
    pub needs_permission: bool,
    pub waiting_for_me: bool,
    pub stuck: bool,
    pub failed: bool,
    pub answer_prompt: bool,
}

impl NotificationSwitches {
    pub fn is_enabled(&self, kind: NotificationKind) -> bool {
        match kind {
            NotificationKind::NeedsPermission => self.needs_permission,
            NotificationKind::WaitingForMe => self.waiting_for_me,
            NotificationKind::Stuck => self.stuck,
            NotificationKind::Failed => self.failed,
            NotificationKind::AnswerPrompt => self.answer_prompt,
        }
    }
}

impl Default for NotificationSwitches {
    /// All on.
    fn default() -> Self {
        Self {
            needs_permission: true,
            waiting_for_me: true,
            stuck: true,
            failed: true,
            answer_prompt: true,
        }
    }
}

/// `Settings.cardDetail`: the card face in spaces and views (issue #26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CardDetailMode {
    #[default]
    Full,
    Reduced,
}

/// The most entries `Settings.viewSpaceFilter` accepts (`commands.md` section 3).
pub const VIEW_SPACE_FILTER_MAX: usize = 1000;

/// Absent = unchanged; not tri-state (a switch is never null). A `null` is treated as absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotificationSwitchesPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_permission: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for_me: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_prompt: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Default 5, 1..=240.
    pub stuck_silence_minutes: u32,
    /// Default 15, 1..=1440.
    pub tool_timeout_minutes: u32,
    /// Default 5, 2..=20: consecutive failed tool calls in one turn before Stuck.
    pub tool_failure_threshold: u32,
    /// Default 10, 3..=120.
    pub startup_notice_seconds: u32,
    /// Default 60, 10..=600; at least `startup_notice_seconds`.
    pub degraded_after_seconds: u32,
    pub notifications: NotificationSwitches,
    pub default_agent: AgentKind,
    /// Default `None` (the CLI default).
    pub default_model: Option<String>,
    /// Default `None`; prefills new cards only.
    pub default_permission_mode: Option<PermissionMode>,
    /// Override for the claude program; default `None` (resolve on PATH).
    pub claude_path: Option<String>,
    /// Default `builtin:default`: the profile of boards whose `claudeProfileId` is null.
    pub default_claude_profile_id: ClaudeProfileId,
    /// The terminal application `card_open_terminal` uses, a name or a bundle ID; default
    /// `None` ([`DEFAULT_TERMINAL_APP`]).
    pub terminal_app: Option<String>,
    /// Default `false`: while on, the computer does not sleep when idle as long as a session is
    /// `starting`, `running` or `stuck`.
    pub keep_awake: bool,
    /// Default `false`; prefills new Claude Code cards only.
    pub default_remote_control: bool,
    /// Global instructions (`commands.md` section 4.15); default no text, no source.
    pub instructions: Instructions,
    /// Default `full` (issue #26).
    pub card_detail: CardDetailMode,
    /// Default `false`: the left panel is expanded (issue #26).
    pub panel_collapsed: bool,
    /// Default `[]` (every board): the boards the views list, shared by every view. On read,
    /// IDs that name no non-archived board are left out by the core (`commands.md` section 3).
    pub view_space_filter: Vec<BoardId>,
}

/// The terminal application used when `Settings.terminal_app` is `None`: Terminal.app.
pub const DEFAULT_TERMINAL_APP: &str = "Terminal";

impl Settings {
    /// The terminal application to open directories with.
    pub fn terminal_app_or_default(&self) -> &str {
        self.terminal_app.as_deref().unwrap_or(DEFAULT_TERMINAL_APP)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            stuck_silence_minutes: 5,
            tool_timeout_minutes: 15,
            tool_failure_threshold: 5,
            startup_notice_seconds: 10,
            degraded_after_seconds: 60,
            notifications: NotificationSwitches::default(),
            default_agent: AgentKind::ClaudeCode,
            default_model: None,
            default_permission_mode: None,
            claude_path: None,
            default_claude_profile_id: BUILTIN_DEFAULT_PROFILE.to_string(),
            terminal_app: None,
            keep_awake: false,
            default_remote_control: false,
            instructions: Instructions::default(),
            card_detail: CardDetailMode::Full,
            panel_collapsed: false,
            view_space_filter: Vec::new(),
        }
    }
}

/// Tri-state for the nullable fields (`commands.md` section 1): absent = unchanged,
/// `null` = clear, value = set.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck_silence_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_timeout_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_failure_threshold: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_notice_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degraded_after_seconds: Option<u32>,
    /// Only the kinds present change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notifications: Option<NotificationSwitchesPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent: Option<AgentKind>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub default_model: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub default_permission_mode: Option<Option<PermissionMode>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub claude_path: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_claude_profile_id: Option<ClaudeProfileId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::serde_helpers::double_option"
    )]
    pub terminal_app: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_awake: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_remote_control: Option<bool>,
    /// Replaces the whole value (`commands.md` section 4.15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<Instructions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_detail: Option<CardDetailMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_collapsed: Option<bool>,
    /// Replaces the whole list; `[]` = every board. Whether each ID names an existing,
    /// non-archived board is the core's check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_space_filter: Option<Vec<BoardId>>,
}

fn invalid(field: &str, reason: &str) -> CoreError {
    CoreError {
        code: ErrorCode::InvalidArgument,
        message: format!("invalid setting {field}: {reason}"),
        details: Some(Box::new(ErrorDetails::Validation {
            field: field.to_string(),
            reason: reason.to_string(),
        })),
    }
}

fn check_range(field: &str, value: u32, min: u32, max: u32) -> Result<(), CoreError> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(invalid(field, &format!("must be between {min} and {max}")))
    }
}

impl Settings {
    /// Checks every range of `commands.md` section 3 and `degradedAfterSeconds >=
    /// startupNoticeSeconds`. `claudePath` is not checked here: whether it is an executable
    /// file is a file-system question for the core.
    pub fn validate(&self) -> Result<(), CoreError> {
        check_range("stuckSilenceMinutes", self.stuck_silence_minutes, 1, 240)?;
        check_range("toolTimeoutMinutes", self.tool_timeout_minutes, 1, 1440)?;
        check_range("toolFailureThreshold", self.tool_failure_threshold, 2, 20)?;
        check_range("startupNoticeSeconds", self.startup_notice_seconds, 3, 120)?;
        check_range("degradedAfterSeconds", self.degraded_after_seconds, 10, 600)?;
        if self.degraded_after_seconds < self.startup_notice_seconds {
            return Err(invalid(
                "degradedAfterSeconds",
                "must not be less than startupNoticeSeconds",
            ));
        }
        if self.view_space_filter.len() > VIEW_SPACE_FILTER_MAX {
            return Err(invalid("viewSpaceFilter", "tooMany"));
        }
        Ok(())
    }

    /// The settings after `patch`, validated. `self` is untouched on error.
    pub fn with_patch(&self, patch: &SettingsPatch) -> Result<Settings, CoreError> {
        let mut next = self.clone();
        if let Some(v) = patch.stuck_silence_minutes {
            next.stuck_silence_minutes = v;
        }
        if let Some(v) = patch.tool_timeout_minutes {
            next.tool_timeout_minutes = v;
        }
        if let Some(v) = patch.tool_failure_threshold {
            next.tool_failure_threshold = v;
        }
        if let Some(v) = patch.startup_notice_seconds {
            next.startup_notice_seconds = v;
        }
        if let Some(v) = patch.degraded_after_seconds {
            next.degraded_after_seconds = v;
        }
        if let Some(n) = &patch.notifications {
            let s = &mut next.notifications;
            if let Some(v) = n.needs_permission {
                s.needs_permission = v;
            }
            if let Some(v) = n.waiting_for_me {
                s.waiting_for_me = v;
            }
            if let Some(v) = n.stuck {
                s.stuck = v;
            }
            if let Some(v) = n.failed {
                s.failed = v;
            }
            if let Some(v) = n.answer_prompt {
                s.answer_prompt = v;
            }
        }
        if let Some(v) = patch.default_agent {
            next.default_agent = v;
        }
        if let Some(v) = &patch.default_model {
            next.default_model = v.clone();
        }
        if let Some(v) = patch.default_permission_mode {
            next.default_permission_mode = v;
        }
        if let Some(v) = &patch.claude_path {
            next.claude_path = v.clone();
        }
        if let Some(v) = &patch.default_claude_profile_id {
            next.default_claude_profile_id = v.clone();
        }
        if let Some(v) = &patch.terminal_app {
            next.terminal_app = v.clone();
        }
        if let Some(v) = patch.keep_awake {
            next.keep_awake = v;
        }
        if let Some(v) = patch.default_remote_control {
            next.default_remote_control = v;
        }
        if let Some(v) = &patch.instructions {
            next.instructions = v.clone();
        }
        if let Some(v) = patch.card_detail {
            next.card_detail = v;
        }
        if let Some(v) = patch.panel_collapsed {
            next.panel_collapsed = v;
        }
        if let Some(v) = &patch.view_space_filter {
            if v.len() > VIEW_SPACE_FILTER_MAX {
                return Err(invalid("viewSpaceFilter", "tooMany"));
            }
            // Duplicates are dropped, the first occurrence kept (`commands.md` section 3).
            let mut seen = std::collections::HashSet::new();
            next.view_space_filter = v.iter().filter(|id| seen.insert(*id)).cloned().collect();
        }
        next.validate()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_match_the_contract() {
        let d = Settings::default();
        d.validate().unwrap();
        assert_eq!(
            (
                d.stuck_silence_minutes,
                d.tool_timeout_minutes,
                d.tool_failure_threshold,
                d.startup_notice_seconds,
                d.degraded_after_seconds
            ),
            (5, 15, 5, 10, 60)
        );
    }

    #[test]
    fn ranges_are_inclusive() {
        let base = Settings::default();
        type Setter = fn(&mut SettingsPatch, u32);
        let cases: [(&str, Setter, u32, u32); 4] = [
            (
                "stuckSilenceMinutes",
                |p, v| p.stuck_silence_minutes = Some(v),
                1,
                240,
            ),
            (
                "toolTimeoutMinutes",
                |p, v| p.tool_timeout_minutes = Some(v),
                1,
                1440,
            ),
            (
                "toolFailureThreshold",
                |p, v| p.tool_failure_threshold = Some(v),
                2,
                20,
            ),
            (
                "degradedAfterSeconds",
                |p, v| p.degraded_after_seconds = Some(v),
                10,
                600,
            ),
        ];
        for (name, set, min, max) in cases {
            for ok in [min, max] {
                let mut p = SettingsPatch::default();
                set(&mut p, ok);
                base.with_patch(&p)
                    .unwrap_or_else(|e| panic!("{name}={ok}: {e}"));
            }
            for bad in [min - 1, max + 1] {
                let mut p = SettingsPatch::default();
                set(&mut p, bad);
                let err = base.with_patch(&p).unwrap_err();
                assert_eq!(err.code, ErrorCode::InvalidArgument, "{name}={bad}");
                match err.details.as_deref() {
                    Some(ErrorDetails::Validation { field, .. }) => assert_eq!(field, name),
                    other => panic!("{other:?}"),
                }
            }
        }
    }

    #[test]
    fn startup_notice_range_is_inclusive() {
        let base = Settings {
            degraded_after_seconds: 600,
            ..Settings::default()
        };
        for (value, ok) in [(2, false), (3, true), (120, true), (121, false)] {
            let p = SettingsPatch {
                startup_notice_seconds: Some(value),
                ..Default::default()
            };
            assert_eq!(
                base.with_patch(&p).is_ok(),
                ok,
                "startupNoticeSeconds={value}"
            );
        }
    }

    #[test]
    fn degraded_may_not_precede_the_startup_notice() {
        let base = Settings::default();
        let p = SettingsPatch {
            startup_notice_seconds: Some(30),
            degraded_after_seconds: Some(20),
            ..Default::default()
        };
        assert!(base.with_patch(&p).is_err());
        // Equal is allowed.
        let p = SettingsPatch {
            startup_notice_seconds: Some(30),
            degraded_after_seconds: Some(30),
            ..Default::default()
        };
        base.with_patch(&p).unwrap();
        // Raising the notice above the stored degraded value is caught too.
        let p = SettingsPatch {
            startup_notice_seconds: Some(90),
            ..Default::default()
        };
        assert!(base.with_patch(&p).is_err());
    }

    #[test]
    fn patch_is_tri_state_for_the_nullable_fields() {
        let mut base = Settings {
            default_model: Some("opus".into()),
            default_permission_mode: Some(PermissionMode::Plan),
            claude_path: Some("/x/claude".into()),
            ..Settings::default()
        };
        // Absent: unchanged.
        assert_eq!(base.with_patch(&SettingsPatch::default()).unwrap(), base);
        // null: cleared.
        let cleared = SettingsPatch {
            default_model: Some(None),
            default_permission_mode: Some(None),
            claude_path: Some(None),
            ..Default::default()
        };
        let next = base.with_patch(&cleared).unwrap();
        assert_eq!(next.default_model, None);
        assert_eq!(next.default_permission_mode, None);
        assert_eq!(next.claude_path, None);
        // Value: set.
        base = next;
        let set = SettingsPatch {
            default_model: Some(Some("haiku".into())),
            ..Default::default()
        };
        assert_eq!(
            base.with_patch(&set).unwrap().default_model.as_deref(),
            Some("haiku")
        );
    }

    #[test]
    fn keep_awake_is_off_by_default_and_patchable() {
        let base = Settings::default();
        assert!(!base.keep_awake);
        let on = base
            .with_patch(&SettingsPatch {
                keep_awake: Some(true),
                ..Default::default()
            })
            .unwrap();
        assert!(on.keep_awake);
        assert_eq!(on.with_patch(&SettingsPatch::default()).unwrap(), on);
    }

    #[test]
    fn issue_26_fields_default_and_patch() {
        let base = Settings::default();
        assert_eq!(base.card_detail, CardDetailMode::Full);
        assert!(!base.panel_collapsed);
        assert!(base.view_space_filter.is_empty());
        let next = base
            .with_patch(&SettingsPatch {
                card_detail: Some(CardDetailMode::Reduced),
                panel_collapsed: Some(true),
                view_space_filter: Some(vec!["b".into(), "a".into(), "b".into()]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(next.card_detail, CardDetailMode::Reduced);
        assert!(next.panel_collapsed);
        assert_eq!(
            next.view_space_filter,
            vec!["b".to_string(), "a".to_string()]
        );
        let too_many = SettingsPatch {
            view_space_filter: Some((0..=VIEW_SPACE_FILTER_MAX).map(|i| i.to_string()).collect()),
            ..Default::default()
        };
        assert_eq!(
            base.with_patch(&too_many).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }

    #[test]
    fn only_the_notification_kinds_present_change() {
        let base = Settings::default();
        let p = SettingsPatch {
            notifications: Some(NotificationSwitchesPatch {
                stuck: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        };
        let next = base.with_patch(&p).unwrap();
        assert!(!next.notifications.stuck);
        assert!(next.notifications.failed && next.notifications.needs_permission);
        assert!(!next.notifications.is_enabled(NotificationKind::Stuck));
        assert!(
            next.notifications
                .is_enabled(NotificationKind::AnswerPrompt)
        );
    }
}
