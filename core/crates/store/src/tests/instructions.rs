//! Board instructions, global instructions in the settings, launch records and the fetch
//! outcomes (migration 0006).

use switchyard_model::{
    InstructionLevel, InstructionSource, Instructions, LaunchInstructionSource, LaunchInstructions,
    LaunchRecordKind, SettingsPatch,
};

use super::*;
use crate::{NewLaunch, NewSession};

fn source(url: &str, r#ref: Option<&str>, path: &str) -> InstructionSource {
    InstructionSource {
        url: url.into(),
        r#ref: r#ref.map(Into::into),
        path: path.into(),
    }
}

#[test]
fn a_new_board_has_no_instructions_and_does_not_ignore_the_global_ones() {
    let (_dir, mut store) = open_temp();
    let board = store.board_create("b1", "Board", 1).unwrap();
    assert_eq!(board.instructions, Instructions::default());
    assert!(!board.ignore_global_instructions);
}

#[test]
fn board_instructions_are_stored_and_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    let wanted = Instructions {
        text: "  keep  \n".into(),
        source: Some(source("git@github.com:acme/r.git", Some("main"), "a/b.md")),
    };
    {
        let mut store = Store::open(&path).unwrap();
        store.board_create("b1", "Board", 1).unwrap();
        let board = store
            .board_set_instructions("b1", &wanted, true, 5)
            .unwrap();
        assert_eq!(board.instructions, wanted);
        assert!(board.ignore_global_instructions);
        assert_eq!(board.updated_at, 5);
    }
    let store = Store::open(&path).unwrap();
    let board = store.board_get("b1").unwrap().unwrap();
    assert_eq!(board.instructions, wanted);
    assert!(board.ignore_global_instructions);
}

#[test]
fn clearing_the_source_stores_null_and_an_unknown_board_is_not_found() {
    let (_dir, mut store) = open_temp();
    store.board_create("b1", "Board", 1).unwrap();
    let with = Instructions {
        text: String::new(),
        source: Some(source("file:///r", None, "")),
    };
    store.board_set_instructions("b1", &with, false, 2).unwrap();
    let cleared = store
        .board_set_instructions("b1", &Instructions::default(), false, 3)
        .unwrap();
    assert_eq!(cleared.instructions.source, None);
    assert!(matches!(
        store.board_set_instructions("nope", &with, false, 4),
        Err(crate::StoreError::NotFound("board"))
    ));
}

#[test]
fn board_sources_include_archived_boards() {
    let (_dir, mut store) = open_temp();
    store.board_create("b1", "One", 1).unwrap();
    store.board_create("b2", "Two", 1).unwrap();
    store
        .board_set_instructions(
            "b1",
            &Instructions {
                text: String::new(),
                source: Some(source("file:///a", Some("v1"), "")),
            },
            false,
            2,
        )
        .unwrap();
    store
        .board_set_instructions(
            "b2",
            &Instructions {
                text: String::new(),
                source: Some(source("file:///b", None, "x")),
            },
            false,
            2,
        )
        .unwrap();
    store.board_archive("b2", 3).unwrap();
    let mut sources = store.board_instruction_sources().unwrap();
    sources.sort();
    assert_eq!(
        sources,
        [
            ("file:///a".to_string(), Some("v1".to_string())),
            ("file:///b".to_string(), None)
        ]
    );
}

#[test]
fn global_instructions_are_the_settings_row_named_instructions() {
    let (_dir, mut store) = open_temp();
    assert_eq!(
        store.settings_get().unwrap().instructions,
        Instructions::default()
    );
    let wanted = Instructions {
        text: "global".into(),
        source: Some(source("https://github.com/acme/rules.git", None, "")),
    };
    store
        .settings_update(
            &SettingsPatch {
                instructions: Some(wanted.clone()),
                ..Default::default()
            },
            9,
        )
        .unwrap();
    assert_eq!(store.settings_get().unwrap().instructions, wanted);
    let key: String = store
        .conn
        .query_row("SELECT key FROM settings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(key, "instructions");
}

#[test]
fn a_launch_records_its_instructions_without_the_text() {
    let (_dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    store
        .session_create(&NewSession {
            id: "s1".into(),
            card_id: "k1".into(),
            agent: switchyard_model::AgentKind::ClaudeCode,
            cli_session_id: None,
            model_requested: None,
            permission_mode_requested: None,
            created_at: 10,
            claude_config_dir: None,
            directories: vec![],
        })
        .unwrap();
    let recorded = LaunchInstructions {
        sha256: "ab".repeat(32),
        bytes: 12,
        sources: vec![LaunchInstructionSource {
            level: InstructionLevel::Board,
            url: "file:///r".into(),
            r#ref: None,
            path: "".into(),
            commit: Some("c".repeat(40)),
        }],
    };
    let launch = |id: &str, instructions| NewLaunch {
        id: id.into(),
        session_id: "s1".into(),
        kind: LaunchRecordKind::Fresh,
        spawned_at: 11,
        cli_version: None,
        instructions,
    };
    store
        .launch_insert(&launch("l1", Some(recorded.clone())))
        .unwrap();
    store.launch_insert(&launch("l2", None)).unwrap();
    assert_eq!(
        store.launch_get("l1").unwrap().unwrap().record.instructions,
        Some(recorded)
    );
    assert_eq!(
        store.launch_get("l2").unwrap().unwrap().record.instructions,
        None
    );
}

#[test]
fn fetch_outcomes_keep_the_last_success_through_a_failure() {
    let (_dir, mut store) = open_temp();
    assert_eq!(store.instruction_fetch_get("u", "").unwrap(), None);
    store
        .instruction_fetch_succeeded("u", "", "abc", 10)
        .unwrap();
    let ok = store.instruction_fetch_get("u", "").unwrap().unwrap();
    assert_eq!(
        (
            ok.commit_sha.as_deref(),
            ok.fetched_at,
            ok.attempted_at,
            ok.error
        ),
        (Some("abc"), Some(10), 10, None)
    );
    store.instruction_fetch_failed("u", "", "boom", 20).unwrap();
    let failed = store.instruction_fetch_get("u", "").unwrap().unwrap();
    assert_eq!(
        (
            failed.commit_sha.as_deref(),
            failed.fetched_at,
            failed.attempted_at,
            failed.error.as_deref()
        ),
        (Some("abc"), Some(10), 20, Some("boom"))
    );
    store
        .instruction_fetch_succeeded("u", "", "def", 30)
        .unwrap();
    let again = store.instruction_fetch_get("u", "").unwrap().unwrap();
    assert_eq!(
        (again.commit_sha.as_deref(), again.error),
        (Some("def"), None)
    );
}

#[test]
fn a_first_failure_has_no_commit_and_rows_are_per_url_and_ref() {
    let (_dir, mut store) = open_temp();
    store
        .instruction_fetch_failed("u", "main", "nope", 1)
        .unwrap();
    store
        .instruction_fetch_succeeded("u", "v1", "abc", 2)
        .unwrap();
    store
        .instruction_fetch_succeeded("w", "", "def", 3)
        .unwrap();
    let first = store.instruction_fetch_get("u", "main").unwrap().unwrap();
    assert_eq!((first.commit_sha, first.fetched_at), (None, None));
    assert_eq!(store.instruction_fetches_list().unwrap().len(), 3);
    assert_eq!(store.instruction_fetches_delete_url("u").unwrap(), 2);
    let left = store.instruction_fetches_list().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].url, "w");
}
