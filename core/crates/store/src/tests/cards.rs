//! Cards, tags and directories.

use switchyard_model::{
    AgentKind, CardPatch, DirectoryMode, DirectoryRole, EvidenceKind, ModelInfo, PermissionMode,
};
use switchyard_state::SessionState;

use super::*;
use crate::{CardQuery, NewDirectory, NewWorktree, StoreError};

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    (dir, store)
}

#[test]
fn a_new_card_is_a_draft_with_its_fields_stored() {
    let (_dir, mut store) = seeded();
    let mut new = new_card("k1", "b1", "c1");
    new.title = "Fix the build".into();
    new.draft_prompt = "Make it pass".into();
    new.color = Some("#aabbcc".into());
    new.model = Some("opus".into());
    new.permission_mode = Some(PermissionMode::Plan);
    new.now = 1234;
    let card = store.card_create(&new).unwrap();
    assert_eq!(card.title, "Fix the build");
    assert_eq!(card.draft_prompt, "Make it pass");
    assert_eq!(card.color.as_deref(), Some("#aabbcc"));
    assert_eq!(card.model.as_deref(), Some("opus"));
    assert_eq!(card.permission_mode, Some(PermissionMode::Plan));
    assert_eq!(card.agent, AgentKind::ClaudeCode);
    assert_eq!(card.status.state, SessionState::Draft);
    assert_eq!((card.created_at, card.updated_at), (1234, 1234));
    assert!(!card.has_session);
    assert_eq!(card.resolved_model, None);
    assert_eq!(card.session_started_at, None);
    assert_eq!(store.card_get("k1").unwrap().unwrap(), card);
    assert_eq!(store.card_get("missing").unwrap(), None);
}

#[test]
fn card_create_validates_its_column() {
    let (_dir, mut store) = seeded();
    store.board_create("b2", "Two", 3).unwrap();
    store.column_create("b2", "c2", "Two", None, 3).unwrap();
    assert!(matches!(
        store.card_create(&new_card("k1", "b1", "c2")),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.card_create(&new_card("k1", "b1", "nope")),
        Err(StoreError::NotFound(_))
    ));
    // Nothing was inserted by the failures.
    assert!(store.cards_list(CardQuery::default()).unwrap().is_empty());
}

#[test]
fn a_generic_card_needs_its_command() {
    let (_dir, mut store) = seeded();
    let mut generic = new_card("k1", "b1", "c1");
    generic.agent = AgentKind::Generic;
    assert!(matches!(
        store.card_create(&generic),
        Err(StoreError::Constraint(_))
    ));
    generic.generic_command = Some(vec!["sh".into(), "-c".into(), "echo hi".into()]);
    let card = store.card_create(&generic).unwrap();
    assert_eq!(
        card.generic_command.as_deref(),
        Some(&["sh".to_string(), "-c".into(), "echo hi".into()][..])
    );
    // The command cannot be cleared while the card is generic.
    let clear = CardPatch {
        generic_command: Some(None),
        ..Default::default()
    };
    assert!(matches!(
        store.card_apply_patch("k1", &clear, 9),
        Err(StoreError::Constraint(_))
    ));
    assert!(
        store
            .card_get("k1")
            .unwrap()
            .unwrap()
            .generic_command
            .is_some()
    );
}

#[test]
fn patch_is_tri_state_and_touches_updated_at() {
    let (_dir, mut store) = seeded();
    let mut new = new_card("k1", "b1", "c1");
    new.model = Some("opus".into());
    new.permission_mode = Some(PermissionMode::AcceptEdits);
    store.card_create(&new).unwrap();

    // Absent fields stay; present ones change.
    let card = store
        .card_apply_patch(
            "k1",
            &CardPatch {
                title: Some("New title".into()),
                draft_prompt: Some("p".into()),
                ..Default::default()
            },
            2_000,
        )
        .unwrap();
    assert_eq!(
        (card.title.as_str(), card.draft_prompt.as_str()),
        ("New title", "p")
    );
    assert_eq!(card.model.as_deref(), Some("opus"));
    assert_eq!(card.permission_mode, Some(PermissionMode::AcceptEdits));
    assert_eq!(card.updated_at, 2_000);

    // `null` clears.
    let card = store
        .card_apply_patch(
            "k1",
            &CardPatch {
                model: Some(None),
                permission_mode: Some(None),
                ..Default::default()
            },
            2_001,
        )
        .unwrap();
    assert_eq!((card.model, card.permission_mode), (None, None));

    // A value sets; the agent can change before a session.
    let card = store
        .card_apply_patch(
            "k1",
            &CardPatch {
                model: Some(Some("haiku".into())),
                agent: Some(AgentKind::Generic),
                generic_command: Some(Some(vec!["x".into()])),
                ..Default::default()
            },
            2_002,
        )
        .unwrap();
    assert_eq!(card.model.as_deref(), Some("haiku"));
    assert_eq!(card.agent, AgentKind::Generic);

    assert!(matches!(
        store.card_apply_patch("missing", &CardPatch::default(), 1),
        Err(StoreError::NotFound(_))
    ));
    // A title the database refuses leaves the whole patch undone.
    let bad = CardPatch {
        title: Some("  ".into()),
        model: Some(Some("x".into())),
        ..Default::default()
    };
    assert!(matches!(
        store.card_apply_patch("k1", &bad, 3_000),
        Err(StoreError::Constraint(_))
    ));
    let card = store.card_get("k1").unwrap().unwrap();
    assert_eq!(
        (card.title.as_str(), card.model.as_deref()),
        ("New title", Some("haiku"))
    );
}

#[test]
fn colour_and_tags() {
    let (_dir, mut store) = seeded();
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    store.card_create(&new_card("k2", "b1", "c1")).unwrap();
    store.tag_create("t1", "Bug", "#ff0000", 1).unwrap();
    store.tag_create("t2", "alpha", "#00ff00", 1).unwrap();
    store.tag_create("t3", "Zed", "#0000ff", 1).unwrap();

    let card = store.card_set_color("k1", Some("#112233"), 5).unwrap();
    assert_eq!(card.color.as_deref(), Some("#112233"));
    assert_eq!(store.card_set_color("k1", None, 6).unwrap().color, None);
    assert!(matches!(
        store.card_set_color("k1", Some("red"), 7),
        Err(StoreError::Constraint(_))
    ));

    // Several tags per card, listed by name ignoring case; duplicates collapse.
    store
        .card_set_tags(
            "k1",
            &["t3".into(), "t1".into(), "t2".into(), "t1".into()],
            8,
        )
        .unwrap();
    assert_eq!(store.card_tag_ids("k1").unwrap(), ["t2", "t1", "t3"]);
    store.card_set_tags("k2", &["t1".into()], 8).unwrap();
    let all = store.all_card_tag_ids().unwrap();
    assert_eq!(all["k1"], ["t2", "t1", "t3"]);
    assert_eq!(all["k2"], ["t1"]);
    // Replacing removes the others; an unknown tag fails and keeps the old set.
    assert!(matches!(
        store.card_set_tags("k1", &["t2".into(), "ghost".into()], 9),
        Err(StoreError::NotFound(_))
    ));
    assert_eq!(store.card_tag_ids("k1").unwrap(), ["t2", "t1", "t3"]);
    store.card_set_tags("k1", &[], 10).unwrap();
    assert!(store.card_tag_ids("k1").unwrap().is_empty());

    // Deleting a tag removes it from every card.
    store.tag_delete("t1").unwrap();
    assert!(store.card_tag_ids("k2").unwrap().is_empty());
    assert!(matches!(
        store.tag_delete("t1"),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn tags_are_named_uniquely_ignoring_case_and_listed_by_name() {
    let (_dir, mut store) = open_temp();
    store.tag_create("t1", "Bug", "#ff0000", 1).unwrap();
    store.tag_create("t2", "alpha", "#00ff00", 1).unwrap();
    assert!(matches!(
        store.tag_create("t3", "BUG", "#000000", 1),
        Err(StoreError::Constraint(_))
    ));
    assert!(matches!(
        store.tag_create("t3", "x", "#FFFFFF", 1),
        Err(StoreError::Constraint(_))
    ));
    let names: Vec<String> = store
        .tags_list()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["alpha", "Bug"]);

    let renamed = store
        .tag_update("t1", Some("Defect"), Some("#010203"))
        .unwrap();
    assert_eq!(
        (renamed.name.as_str(), renamed.color.as_str()),
        ("Defect", "#010203")
    );
    // A clash on update leaves the tag as it was.
    assert!(matches!(
        store.tag_update("t1", Some("ALPHA"), None),
        Err(StoreError::Constraint(_))
    ));
    assert_eq!(store.tag_get("t1").unwrap().unwrap().name, "Defect");
    assert!(matches!(
        store.tag_update("nope", Some("x"), None),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn status_is_written_and_read_back() {
    let (_dir, mut store) = seeded();
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    let mut running = status(SessionState::Running, 5_000);
    running.last_signal_at = Some(5_100);
    store.card_write_status("k1", &running).unwrap();
    let card = store.card_get("k1").unwrap().unwrap();
    assert_eq!(card.status, running);
    // The columns the index uses are written with it.
    let (state, since): (String, i64) = store
        .conn
        .query_row(
            "SELECT state, state_since FROM cards WHERE id = 'k1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((state.as_str(), since), ("running", 5_000));
    assert!(matches!(
        store.card_write_status("nope", &running),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn deleting_a_card_removes_its_history_but_keeps_worktrees() {
    use crate::{NewCostSnapshot, NewSessionEvent};
    use switchyard_model::{CauseSource, CostSource};
    use switchyard_state::{Disposition, MachineEvent};

    let (_dir, mut store) = seeded();
    card_with_session(&mut store, "k1", "s1");
    store.card_create(&new_card("k2", "b1", "c1")).unwrap();
    store.tag_create("t1", "Bug", "#ff0000", 1).unwrap();
    store.card_set_tags("k1", &["t1".into()], 2).unwrap();
    store
        .worktree_insert(&NewWorktree {
            id: "w1".into(),
            repo_path: "/r".into(),
            path: "/wt/1".into(),
            branch: "br".into(),
            base_ref: "abc".into(),
            created_by_card_id: Some("k1".into()),
            created_at: 3,
        })
        .unwrap();
    store
        .card_directories_replace(
            "k1",
            &[NewDirectory {
                id: "d1".into(),
                role: DirectoryRole::Primary,
                path: "/r".into(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some("br".into()),
                base_ref: None,
                board_repository_id: None,
                worktree_id: None,
            }],
        )
        .unwrap();
    store.card_directory_set_worktree("d1", Some("w1")).unwrap();
    let event = MachineEvent::TurnStopped {
        background_tasks: 0,
    };
    store
        .session_event_insert(&NewSessionEvent {
            session_id: "s1",
            launch_id: "l-s1",
            at: 4,
            source: CauseSource::Hook,
            event: &event,
            disposition: Disposition::Applied,
            state_before: SessionState::Running,
            state_after: SessionState::WaitingForMe,
            row_id: Some("T17"),
        })
        .unwrap();
    store
        .cost_snapshot_insert(&NewCostSnapshot {
            session_id: "s1".into(),
            launch_id: "l-s1".into(),
            cli_session_id: None,
            at: 4,
            source: CostSource::StatusLine,
            is_final: false,
            cost_usd: 0.25,
            incomplete: false,
            model_id: None,
            input_tokens: None,
            output_tokens: None,
            cache_read_tokens: None,
            cache_creation_tokens: None,
            thinking_tokens: None,
            total_duration_ms: None,
            api_duration_ms: None,
        })
        .unwrap();

    store.card_delete("k1").unwrap();
    assert_eq!(store.card_get("k1").unwrap(), None);
    let count = |table: &str| -> i64 {
        store
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    for table in [
        "sessions",
        "session_launches",
        "session_events",
        "cost_snapshots",
        "card_directories",
        "card_tags",
        "session_directories",
    ] {
        assert_eq!(count(table), 0, "{table}");
    }
    // The tag, the other card and the worktree stay; the worktree loses its creator.
    assert_eq!(count("tags"), 1);
    assert_eq!(count("cards"), 1);
    let worktree = store.worktree_get("w1").unwrap().unwrap();
    assert_eq!(worktree.created_by_card_id, None);
    assert_eq!(worktree.removed_at, None);
    assert_dense(&store);
    assert!(matches!(
        store.card_delete("k1"),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn derived_session_fields_come_from_the_current_session() {
    let (_dir, mut store) = seeded();
    card_with_session(&mut store, "k1", "s1");
    store
        .session_set_model(
            "s1",
            &ModelInfo {
                id: "claude-x".into(),
                display_name: Some("X".into()),
            },
        )
        .unwrap();
    let card = store.card_get("k1").unwrap().unwrap();
    assert!(card.has_session);
    assert_eq!(card.current_session_id.as_deref(), Some("s1"));
    assert_eq!(
        card.resolved_model,
        Some(ModelInfo {
            id: "claude-x".into(),
            display_name: Some("X".into())
        })
    );
    assert_eq!(card.session_started_at, Some(11), "the first launch");
    assert!(store.card_has_session("k1").unwrap());
    assert!(!store.card_has_session("missing").unwrap());
    let _ = EvidenceKind::Hook;
}

#[test]
fn directories_are_numbered_and_primary_comes_first() {
    let (_dir, mut store) = seeded();
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    let dir = |id: &str, role, path: &str| NewDirectory {
        id: id.into(),
        role,
        path: path.into(),
        mode: DirectoryMode::InPlace,
        branch_name: None,
        base_ref: None,
        board_repository_id: None,
        worktree_id: None,
    };
    let rows = store
        .card_directories_replace(
            "k1",
            &[
                dir("a1", DirectoryRole::Additional, "/one"),
                dir("p", DirectoryRole::Primary, "/main"),
                dir("a2", DirectoryRole::Additional, "/two"),
            ],
        )
        .unwrap();
    let summary: Vec<_> = rows
        .iter()
        .map(|d| (d.id.as_str(), d.role, d.position))
        .collect();
    assert_eq!(
        summary,
        [
            ("p", DirectoryRole::Primary, 0),
            ("a1", DirectoryRole::Additional, 0),
            ("a2", DirectoryRole::Additional, 1)
        ]
    );
    // Replacing swaps the whole set; two primaries are refused and the old set survives.
    let two_primaries = [
        dir("x", DirectoryRole::Primary, "/x"),
        dir("y", DirectoryRole::Primary, "/y"),
    ];
    assert!(matches!(
        store.card_directories_replace("k1", &two_primaries),
        Err(StoreError::Constraint(_))
    ));
    assert_eq!(store.card_directories("k1").unwrap().len(), 3);
    store.card_directories_replace("k1", &[]).unwrap();
    assert!(store.card_directories("k1").unwrap().is_empty());
    assert!(matches!(
        store.card_directories_replace("nope", &[]),
        Err(StoreError::NotFound(_))
    ));
    // A newWorktree directory needs a branch name.
    let bad = NewDirectory {
        id: "w".into(),
        role: DirectoryRole::Primary,
        path: "/r".into(),
        mode: DirectoryMode::NewWorktree,
        branch_name: None,
        base_ref: None,
        board_repository_id: None,
        worktree_id: None,
    };
    assert!(matches!(
        store.card_directories_replace("k1", &[bad]),
        Err(StoreError::Constraint(_))
    ));
    assert!(store.all_card_directories().unwrap().is_empty());
}

#[test]
fn debug_output_and_json_errors_carry_no_card_content() {
    let (_dir, mut store) = seeded();
    let marker = format!("MARK-{}", std::process::id());
    let mut new = new_card("k1", "b1", "c1");
    new.title = marker.clone();
    new.draft_prompt = marker.clone();
    new.generic_command = Some(vec![marker.clone()]);
    assert!(!format!("{new:?}").contains(&marker));
    let row = store.card_create(&new).unwrap();
    assert!(!format!("{row:?}").contains(&marker));
    // A stored value that does not fit its type must not be quoted in the error.
    let error = serde_json::from_str::<u32>(&format!("\"{marker}\"")).unwrap_err();
    let converted = StoreError::from(error);
    assert!(!converted.to_string().contains(&marker), "{converted}");
}

#[test]
fn card_create_full_is_all_or_nothing() {
    let (_dir, mut store) = seeded();
    let new = new_card("k1", "b1", "c1");
    // An unknown tag: nothing is created, not even the card.
    let result = store.card_create_full(&new, &["missing".to_string()], &[]);
    assert!(matches!(result, Err(StoreError::NotFound("tag"))));
    assert_eq!(store.card_get("k1").unwrap(), None);
    // Valid: the card, its tags and its directories together.
    store.tag_create("t1", "tag", "#aabbcc", 1).unwrap();
    let dir = NewDirectory {
        id: "d1".into(),
        role: DirectoryRole::Primary,
        path: "/r".into(),
        mode: DirectoryMode::InPlace,
        branch_name: None,
        base_ref: None,
        board_repository_id: None,
        worktree_id: None,
    };
    let card = store
        .card_create_full(&new, &["t1".to_string()], &[dir])
        .unwrap();
    assert_eq!(card.id, "k1");
    assert_eq!(store.card_tag_ids("k1").unwrap(), vec!["t1".to_string()]);
    assert_eq!(store.card_directories("k1").unwrap().len(), 1);
}

/// The Remote Control switch (migration 0007): stored, patched, and never set on a generic card.
#[test]
fn the_remote_control_switch_is_stored_and_never_set_on_a_generic_card() {
    let (_dir, mut store) = seeded();
    let mut on = new_card("k1", "b1", "c1");
    on.remote_control = true;
    assert!(store.card_create(&on).unwrap().remote_control);
    assert!(store.card_get("k1").unwrap().unwrap().remote_control);
    assert!(
        !store
            .card_create(&new_card("k2", "b1", "c1"))
            .unwrap()
            .remote_control,
        "off by default"
    );

    let off = CardPatch {
        remote_control: Some(false),
        ..Default::default()
    };
    assert!(
        !store
            .card_apply_patch("k1", &off, 5)
            .unwrap()
            .remote_control
    );
    let on_again = CardPatch {
        remote_control: Some(true),
        ..Default::default()
    };
    assert!(
        store
            .card_apply_patch("k1", &on_again, 6)
            .unwrap()
            .remote_control
    );

    // A generic card is refused at creation and by a patch; changing the agent clears it.
    let mut generic = new_card("k3", "b1", "c1");
    generic.agent = AgentKind::Generic;
    generic.generic_command = Some(vec!["sh".into()]);
    generic.remote_control = true;
    assert!(matches!(
        store.card_create(&generic),
        Err(StoreError::Invalid(_))
    ));
    generic.remote_control = false;
    store.card_create(&generic).unwrap();
    assert!(matches!(
        store.card_apply_patch("k3", &on_again, 7),
        Err(StoreError::Invalid(_))
    ));
    assert!(!store.card_get("k3").unwrap().unwrap().remote_control);
    let to_generic = CardPatch {
        agent: Some(AgentKind::Generic),
        generic_command: Some(Some(vec!["sh".into()])),
        ..Default::default()
    };
    let card = store.card_apply_patch("k1", &to_generic, 8).unwrap();
    assert!(card.agent == AgentKind::Generic && !card.remote_control);
}
