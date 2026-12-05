//! Sessions, launches and the history.

use switchyard_model::{
    AgentKind, DirectoryRole, EvidenceKind, ExitOutcome, LaunchRecordKind, PermissionMode,
};
use switchyard_state::{ExitSummary, StopRequester};

use super::*;
use crate::{NewLaunch, NewSession, NewSessionDirectory, StoreError};

fn session(id: &str, card: &str, cli: Option<&str>, created_at: i64) -> NewSession {
    NewSession {
        id: id.into(),
        card_id: card.into(),
        agent: AgentKind::ClaudeCode,
        cli_session_id: cli.map(str::to_string),
        model_requested: Some("opus".into()),
        permission_mode_requested: Some(PermissionMode::Plan),
        created_at,
        claude_config_dir: None,
        directories: vec![
            NewSessionDirectory {
                role: DirectoryRole::Additional,
                position: 1,
                requested_path: "/b".into(),
                effective_path: "/b".into(),
                worktree_id: None,
            },
            NewSessionDirectory {
                role: DirectoryRole::Primary,
                position: 0,
                requested_path: "/a".into(),
                effective_path: "/a".into(),
                worktree_id: None,
            },
            NewSessionDirectory {
                role: DirectoryRole::Additional,
                position: 0,
                requested_path: "/c".into(),
                effective_path: "/c".into(),
                worktree_id: None,
            },
        ],
    }
}

fn launch(id: &str, session: &str, kind: LaunchRecordKind, at: i64) -> NewLaunch {
    NewLaunch {
        id: id.into(),
        session_id: session.into(),
        kind,
        spawned_at: at,
        cli_version: Some("2.1.326".into()),
        instructions: None,
    }
}

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    (dir, store)
}

#[test]
fn creating_a_session_makes_it_current_and_snapshots_the_directories() {
    let (_dir, mut store) = seeded();
    let row = store
        .session_create(&session("s1", "k1", Some("cli-1"), 100))
        .unwrap();
    assert_eq!(row.cli_session_id.as_deref(), Some("cli-1"));
    assert_eq!(row.model_requested.as_deref(), Some("opus"));
    assert_eq!(row.permission_mode_requested, Some(PermissionMode::Plan));
    assert_eq!(
        (row.model, row.cli_session_confirmed_by, row.ended_at),
        (None, None, None)
    );

    assert_eq!(store.session_current("k1").unwrap().unwrap().id, "s1");
    assert_eq!(
        store
            .card_get("k1")
            .unwrap()
            .unwrap()
            .current_session_id
            .as_deref(),
        Some("s1")
    );
    // Primary first, then the additional ones by position.
    let dirs = store.session_directories("s1").unwrap();
    let paths: Vec<_> = dirs
        .iter()
        .map(|d| (d.role, d.position, d.requested_path.as_str()))
        .collect();
    assert_eq!(
        paths,
        [
            (DirectoryRole::Primary, 0, "/a"),
            (DirectoryRole::Additional, 0, "/c"),
            (DirectoryRole::Additional, 1, "/b")
        ]
    );
    assert!(matches!(
        store.session_create(&session("s9", "ghost", None, 1)),
        Err(StoreError::Constraint(_) | StoreError::NotFound(_))
    ));
    // The failed create left no half-written session.
    assert!(store.session_get("s9").unwrap().is_none());
}

#[test]
fn a_restart_adds_a_session_and_the_history_is_newest_first() {
    let (_dir, mut store) = seeded();
    store
        .session_create(&session("s1", "k1", Some("cli-1"), 100))
        .unwrap();
    store
        .launch_insert(&launch("l1", "s1", LaunchRecordKind::Fresh, 101))
        .unwrap();
    store
        .launch_insert(&launch("l2", "s1", LaunchRecordKind::Resume, 150))
        .unwrap();
    store
        .session_create(&session("s2", "k1", Some("cli-2"), 200))
        .unwrap();
    store
        .launch_insert(&launch("l3", "s2", LaunchRecordKind::Fresh, 201))
        .unwrap();

    assert_eq!(store.session_current("k1").unwrap().unwrap().id, "s2");
    let ids: Vec<_> = store
        .sessions_for_card("k1")
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, ["s2", "s1"]);

    let history = store.session_history("k1").unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].id, "s2");
    assert_eq!(
        history[1]
            .launches
            .iter()
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>(),
        ["l1", "l2"]
    );
    assert_eq!(history[1].launches[1].kind, LaunchRecordKind::Resume);
    assert!(store.session_history("ghost").unwrap().is_empty());
    // "sessionStartedAt": the first launch of the *current* session.
    assert_eq!(
        store.card_get("k1").unwrap().unwrap().session_started_at,
        Some(201)
    );
}

#[test]
fn launch_lifecycle() {
    let (_dir, mut store) = seeded();
    store
        .session_create(&session("s1", "k1", Some("cli-1"), 100))
        .unwrap();
    let row = store
        .launch_insert(&launch("l1", "s1", LaunchRecordKind::Fresh, 101))
        .unwrap();
    assert_eq!(
        (
            row.record.session_start_at,
            row.record.exit.clone(),
            row.outcome
        ),
        (None, None, None)
    );
    assert!(!row.record.degraded);

    store.launch_set_session_start("l1", 110).unwrap();
    store.launch_set_session_start("l1", 999).unwrap();
    store.launch_set_degraded("l1").unwrap();
    store.launch_set_cli_version("l1", "2.1.273").unwrap();
    let exit = ExitSummary {
        code: None,
        signal: Some(15),
        stop_requested_by: Some(StopRequester::User),
        session_end_reason: Some("other".into()),
        reached_session_start: true,
        at: 500,
    };
    store
        .launch_finish("l1", &exit, ExitOutcome::Ended)
        .unwrap();

    let row = store.launch_get("l1").unwrap().unwrap();
    assert_eq!(
        row.record.session_start_at,
        Some(110),
        "the first SessionStart wins"
    );
    assert!(row.record.degraded);
    assert_eq!(row.record.cli_version.as_deref(), Some("2.1.273"));
    assert_eq!(row.record.exited_at, Some(500));
    assert_eq!(row.record.exit, Some(exit));
    assert_eq!(row.outcome, Some(ExitOutcome::Ended));

    assert!(matches!(
        store.launch_set_degraded("ghost"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.launch_set_session_start("ghost", 1),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn session_evidence_is_first_come() {
    let (_dir, mut store) = seeded();
    store
        .session_create(&session("s1", "k1", Some("cli-1"), 100))
        .unwrap();
    assert!(
        store
            .session_confirm("s1", EvidenceKind::StatusLine)
            .unwrap()
    );
    assert!(
        !store
            .session_confirm("s1", EvidenceKind::SessionStart)
            .unwrap()
    );
    assert_eq!(
        store
            .session_get("s1")
            .unwrap()
            .unwrap()
            .cli_session_confirmed_by,
        Some(EvidenceKind::StatusLine)
    );
    assert!(matches!(
        store.session_confirm("ghost", EvidenceKind::Hook),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn session_metadata_columns() {
    let (_dir, mut store) = seeded();
    store
        .session_create(&session("s1", "k1", None, 100))
        .unwrap();
    store
        .session_set_model(
            "s1",
            &switchyard_model::ModelInfo {
                id: "m".into(),
                display_name: None,
            },
        )
        .unwrap();
    store
        .session_set_permission_observed("s1", PermissionMode::AcceptEdits)
        .unwrap();
    store.session_set_cli_version("s1", "2.1.326").unwrap();
    store.session_set_ended("s1", 900).unwrap();
    let row = store.session_get("s1").unwrap().unwrap();
    assert_eq!(row.model.map(|m| m.id), Some("m".to_string()));
    assert_eq!(
        row.permission_mode_observed,
        Some(PermissionMode::AcceptEdits)
    );
    assert_eq!(row.cli_version.as_deref(), Some("2.1.326"));
    assert_eq!(row.ended_at, Some(900));
    assert!(matches!(
        store.session_set_ended("ghost", 1),
        Err(StoreError::NotFound(_))
    ));
}
