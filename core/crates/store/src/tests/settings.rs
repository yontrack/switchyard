//! Settings persistence.

use switchyard_model::{
    AgentKind, ErrorCode, NotificationSwitchesPatch, PermissionMode, Settings, SettingsPatch,
};

use super::*;
use crate::{SettingsError, Store};

fn rows(store: &Store) -> Vec<(String, String)> {
    let mut stmt = store
        .conn
        .prepare("SELECT key, value_json FROM settings ORDER BY key")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn an_empty_table_means_the_defaults() {
    let (_dir, store) = open_temp();
    assert_eq!(store.settings_get().unwrap(), Settings::default());
    assert!(rows(&store).is_empty());
}

#[test]
fn only_changed_fields_are_written_and_they_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    let mut store = Store::open(&path).unwrap();
    let patch = SettingsPatch {
        stuck_silence_minutes: Some(9),
        default_agent: Some(AgentKind::Generic),
        default_permission_mode: Some(Some(PermissionMode::Plan)),
        notifications: Some(NotificationSwitchesPatch {
            stuck: Some(false),
            ..Default::default()
        }),
        // Equal to the default: not written.
        tool_timeout_minutes: Some(15),
        ..Default::default()
    };
    let next = store.settings_update(&patch, 500).unwrap();
    assert_eq!(next.stuck_silence_minutes, 9);
    let keys: Vec<String> = rows(&store).into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        keys,
        [
            "defaultAgent",
            "defaultPermissionMode",
            "notifications",
            "stuckSilenceMinutes"
        ]
    );
    drop(store);

    let store = Store::open(&path).unwrap();
    let got = store.settings_get().unwrap();
    assert_eq!(got, next);
    assert!(!got.notifications.stuck && got.notifications.failed);
    assert_eq!(got.default_permission_mode, Some(PermissionMode::Plan));
    assert_eq!(got.tool_timeout_minutes, 15);
}

#[test]
fn null_clears_a_nullable_setting_and_survives() {
    let (_dir, mut store) = open_temp();
    store
        .settings_update(
            &SettingsPatch {
                default_model: Some(Some("opus".into())),
                claude_path: Some(Some("/x/claude".into())),
                ..Default::default()
            },
            1,
        )
        .unwrap();
    assert_eq!(
        store.settings_get().unwrap().default_model.as_deref(),
        Some("opus")
    );
    let cleared = store
        .settings_update(
            &SettingsPatch {
                default_model: Some(None),
                ..Default::default()
            },
            2,
        )
        .unwrap();
    assert_eq!(cleared.default_model, None);
    assert_eq!(
        cleared.claude_path.as_deref(),
        Some("/x/claude"),
        "absent = unchanged"
    );
    assert_eq!(store.settings_get().unwrap(), cleared);
    // Cleared back to the default: the stored value is JSON null.
    let value: String = store
        .conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = 'defaultModel'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(value, "null");
}

#[test]
fn an_invalid_patch_writes_nothing() {
    let (_dir, mut store) = open_temp();
    let bad = SettingsPatch {
        stuck_silence_minutes: Some(12),
        tool_failure_threshold: Some(1),
        ..Default::default()
    };
    match store.settings_update(&bad, 1) {
        Err(SettingsError::Invalid(e)) => assert_eq!(e.code, ErrorCode::InvalidArgument),
        other => panic!("{other:?}"),
    }
    assert!(rows(&store).is_empty());
    assert_eq!(store.settings_get().unwrap(), Settings::default());
    // And the conversion to CoreError keeps the validation details.
    let core: switchyard_model::CoreError = store.settings_update(&bad, 1).unwrap_err().into();
    assert!(core.details.is_some());
}

#[test]
fn unknown_rows_are_ignored_and_a_broken_known_row_is_reported() {
    let (_dir, mut store) = open_temp();
    store
        .conn
        .execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('fromTheFuture', '1', 0)",
            [],
        )
        .unwrap();
    assert_eq!(store.settings_get().unwrap(), Settings::default());
    store
        .conn
        .execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('stuckSilenceMinutes', '\"soon\"', 0)",
            [],
        )
        .unwrap();
    assert!(matches!(
        store.settings_get(),
        Err(crate::StoreError::Corrupt(_))
    ));
    let _ = &mut store;
}

#[test]
fn the_default_remote_control_setting_is_off_and_persists() {
    let (_dir, mut store) = open_temp();
    assert!(!store.settings_get().unwrap().default_remote_control);
    let patch = SettingsPatch {
        default_remote_control: Some(true),
        ..Default::default()
    };
    assert!(
        store
            .settings_update(&patch, 1)
            .unwrap()
            .default_remote_control
    );
    assert!(store.settings_get().unwrap().default_remote_control);
}
