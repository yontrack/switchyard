//! `Store::in_transaction` and the CLI session ID update.

use switchyard_model::AgentKind;

use super::*;
use crate::{NewSession, StoreError};

#[test]
fn in_transaction_commits_together_and_rolls_back_on_error() {
    let (_dir, mut store) = open_temp();
    store.board_create("b", "Board", 1).unwrap();
    store
        .in_transaction(|s| {
            s.tag_create("t2", "Two", "#000000", 2)?;
            s.tag_create("t3", "Three", "#000000", 3)?;
            Ok(())
        })
        .unwrap();
    assert_eq!(store.tags_list().unwrap().len(), 2);
    let failed: crate::Result<()> = store.in_transaction(|s| {
        s.tag_create("t4", "Four", "#000000", 4)?;
        Err(StoreError::Invalid("stop".into()))
    });
    assert!(failed.is_err());
    assert_eq!(store.tags_list().unwrap().len(), 2);
}

#[test]
fn cli_session_id_can_change() {
    let (_dir, mut store) = open_temp();
    board_with_column(&mut store, "b", "c");
    store.card_create(&new_card("k", "b", "c")).unwrap();
    store
        .session_create(&NewSession {
            id: "s".into(),
            card_id: "k".into(),
            agent: AgentKind::ClaudeCode,
            cli_session_id: Some("one".into()),
            model_requested: None,
            permission_mode_requested: None,
            created_at: 5,
            claude_config_dir: None,
            directories: vec![],
        })
        .unwrap();
    store.session_set_cli_session_id("s", "two").unwrap();
    let row = store.session_get("s").unwrap().unwrap();
    assert_eq!(row.cli_session_id.as_deref(), Some("two"));
    assert!(store.session_set_cli_session_id("nope", "x").is_err());
}
