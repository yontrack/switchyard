//! Worktrees, including recreation at the same path (`schema.md` section 4).

use switchyard_model::{DirectoryMode, DirectoryRole, LaunchRecordKind};

use super::*;
use crate::{
    NewDirectory, NewSession, NewSessionDirectory, NewWorktree, StoreError, WorktreeQuery,
};

fn wt(id: &str, path: &str, card: Option<&str>) -> NewWorktree {
    NewWorktree {
        id: id.into(),
        repo_path: "/repo".into(),
        path: path.into(),
        branch: format!("branch-{id}"),
        base_ref: "0123abcd".into(),
        created_by_card_id: card.map(str::to_string),
        created_at: 100,
    }
}

/// Card k1 with a `newWorktree` primary directory using worktree w1, and a session whose
/// snapshot points at it, plus an in-place additional directory.
fn card_using_worktree() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    store
        .worktree_insert(&wt("w1", "/data/worktrees/repo-1/fix", Some("k1")))
        .unwrap();
    store
        .card_directories_replace(
            "k1",
            &[
                NewDirectory {
                    id: "d1".into(),
                    role: DirectoryRole::Primary,
                    path: "/repo".into(),
                    mode: DirectoryMode::NewWorktree,
                    branch_name: Some("branch-w1".into()),
                    base_ref: None,
                    board_repository_id: None,
                    worktree_id: None,
                },
                NewDirectory {
                    id: "d2".into(),
                    role: DirectoryRole::Additional,
                    path: "/other".into(),
                    mode: DirectoryMode::InPlace,
                    branch_name: None,
                    base_ref: None,
                    board_repository_id: None,
                    worktree_id: None,
                },
            ],
        )
        .unwrap();
    store.card_directory_set_worktree("d1", Some("w1")).unwrap();
    store
        .session_create(&NewSession {
            id: "s1".into(),
            card_id: "k1".into(),
            agent: switchyard_model::AgentKind::ClaudeCode,
            cli_session_id: Some("cli-1".into()),
            model_requested: None,
            permission_mode_requested: None,
            created_at: 200,
            claude_config_dir: None,
            directories: vec![
                NewSessionDirectory {
                    role: DirectoryRole::Primary,
                    position: 0,
                    requested_path: "/repo".into(),
                    effective_path: "/data/worktrees/repo-1/fix".into(),
                    worktree_id: Some("w1".into()),
                },
                NewSessionDirectory {
                    role: DirectoryRole::Additional,
                    position: 0,
                    requested_path: "/other".into(),
                    effective_path: "/other".into(),
                    worktree_id: None,
                },
            ],
        })
        .unwrap();
    store
        .launch_insert(&crate::NewLaunch {
            id: "l1".into(),
            session_id: "s1".into(),
            kind: LaunchRecordKind::Fresh,
            spawned_at: 201,
            cli_version: None,
            instructions: None,
        })
        .unwrap();
    (dir, store)
}

#[test]
fn paths_are_unique_and_a_removed_row_keeps_its_path_reserved() {
    let (_dir, mut store) = card_using_worktree();
    assert!(matches!(
        store.worktree_insert(&wt("w2", "/data/worktrees/repo-1/fix", None)),
        Err(StoreError::Constraint(_))
    ));
    assert!(
        store
            .worktree_path_taken("/data/worktrees/repo-1/fix")
            .unwrap()
    );
    assert!(
        !store
            .worktree_path_taken("/data/worktrees/repo-1/other")
            .unwrap()
    );

    assert!(store.worktree_mark_removed("w1", 300).unwrap());
    // Removed, yet the folder stays reserved.
    assert!(
        store
            .worktree_path_taken("/data/worktrees/repo-1/fix")
            .unwrap()
    );
    assert!(matches!(
        store.worktree_insert(&wt("w3", "/data/worktrees/repo-1/fix", None)),
        Err(StoreError::Constraint(_))
    ));
    assert_eq!(
        store
            .worktree_by_path("/data/worktrees/repo-1/fix")
            .unwrap()
            .unwrap()
            .id,
        "w1"
    );
}

#[test]
fn removal_is_idempotent_and_keeps_the_row() {
    let (_dir, mut store) = card_using_worktree();
    assert!(store.worktree_mark_removed("w1", 300).unwrap());
    assert!(
        !store.worktree_mark_removed("w1", 999).unwrap(),
        "already removed: unchanged"
    );
    assert_eq!(
        store.worktree_get("w1").unwrap().unwrap().removed_at,
        Some(300)
    );
    assert!(matches!(
        store.worktree_mark_removed("nope", 1),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn recreation_revives_the_same_row_and_changes_nothing_else() {
    let (_dir, mut store) = card_using_worktree();
    let before = store.worktree_get("w1").unwrap().unwrap();
    let dirs_before = store.card_directories("k1").unwrap();
    let session_dirs_before = store.session_directories("s1").unwrap();
    let rows_before: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM worktrees", [], |r| r.get(0))
        .unwrap();

    // Not removed yet: nothing to revive.
    assert!(matches!(
        store.worktree_revive("w1"),
        Err(StoreError::Invalid(_))
    ));

    store.worktree_mark_removed("w1", 300).unwrap();
    let revived = store.worktree_revive("w1").unwrap();

    // Same id, path, branch, repo path, creation time, creator and base ref; only removed_at moved.
    assert_eq!(revived, before);
    assert_eq!(revived.removed_at, None);
    let rows_after: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM worktrees", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows_before, rows_after, "no row was inserted");
    // Neither directory table was rewritten.
    assert_eq!(store.card_directories("k1").unwrap(), dirs_before);
    assert_eq!(
        store.session_directories("s1").unwrap(),
        session_dirs_before
    );
    assert!(matches!(
        store.worktree_revive("nope"),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn resume_directories_follow_the_worktree_row() {
    let (_dir, mut store) = card_using_worktree();
    let resolve = |s: &Store| s.session_resume_directories("s1").unwrap();

    let dirs = resolve(&store);
    assert_eq!(dirs.len(), 2);
    assert_eq!(
        (dirs[0].path.as_str(), dirs[0].resolves),
        ("/data/worktrees/repo-1/fix", true)
    );
    assert_eq!((dirs[1].path.as_str(), dirs[1].resolves), ("/other", true));
    assert_eq!(dirs[0].role, DirectoryRole::Primary);

    // Removed: does not resolve (the card is restart-only), but the path is the one it returns to.
    store.worktree_mark_removed("w1", 300).unwrap();
    let dirs = resolve(&store);
    assert_eq!(
        (dirs[0].path.as_str(), dirs[0].resolves),
        ("/data/worktrees/repo-1/fix", false)
    );
    assert!(
        dirs[1].resolves,
        "an in-place directory always resolves in the database"
    );

    // Recreated at the same path: resolves to the very same folder as the original session.
    store.worktree_revive("w1").unwrap();
    let dirs = resolve(&store);
    assert_eq!(
        (dirs[0].path.as_str(), dirs[0].resolves),
        ("/data/worktrees/repo-1/fix", true)
    );
    assert_eq!(dirs[0].worktree_id.as_deref(), Some("w1"));
    // The history keeps what was passed at first launch.
    assert_eq!(
        store.session_directories("s1").unwrap()[0].effective_path,
        "/data/worktrees/repo-1/fix"
    );
}

#[test]
fn users_of_a_worktree_are_cards_with_it_as_a_directory_or_current_session_directory() {
    let (_dir, mut store) = card_using_worktree();
    assert_eq!(store.worktree_users("w1").unwrap(), ["k1"]);
    assert!(store.worktree_users("unknown").unwrap().is_empty());

    // A second card that only has the worktree in its current session's snapshot.
    store.card_create(&new_card("k2", "b1", "c1")).unwrap();
    store
        .session_create(&NewSession {
            id: "s2".into(),
            card_id: "k2".into(),
            agent: switchyard_model::AgentKind::ClaudeCode,
            cli_session_id: None,
            model_requested: None,
            permission_mode_requested: None,
            created_at: 300,
            claude_config_dir: None,
            directories: vec![NewSessionDirectory {
                role: DirectoryRole::Primary,
                position: 0,
                requested_path: "/repo".into(),
                effective_path: "/data/worktrees/repo-1/fix".into(),
                worktree_id: Some("w1".into()),
            }],
        })
        .unwrap();
    assert_eq!(store.worktree_users("w1").unwrap(), ["k1", "k2"]);

    // An older, replaced session of a card does not count.
    store
        .session_create(&NewSession {
            id: "s3".into(),
            card_id: "k2".into(),
            agent: switchyard_model::AgentKind::ClaudeCode,
            cli_session_id: None,
            model_requested: None,
            permission_mode_requested: None,
            created_at: 400,
            claude_config_dir: None,
            directories: vec![],
        })
        .unwrap();
    assert_eq!(store.worktree_users("w1").unwrap(), ["k1"]);
}

#[test]
fn listing_filters_by_repository_card_and_removal() {
    let (_dir, mut store) = card_using_worktree();
    let mut other = wt("w2", "/data/worktrees/repo-2/x", None);
    other.repo_path = "/elsewhere".into();
    other.created_at = 50;
    store.worktree_insert(&other).unwrap();
    store
        .worktree_insert(&wt("w3", "/data/worktrees/repo-1/y", None))
        .unwrap();
    store.worktree_mark_removed("w3", 400).unwrap();

    let ids = |q: WorktreeQuery<'_>, s: &Store| -> Vec<String> {
        s.worktrees_list(q)
            .unwrap()
            .into_iter()
            .map(|w| w.id)
            .collect()
    };
    // By creation time; removed ones only on request.
    assert_eq!(ids(WorktreeQuery::default(), &store), ["w2", "w1"]);
    assert_eq!(
        ids(
            WorktreeQuery {
                include_removed: true,
                ..Default::default()
            },
            &store
        ),
        ["w2", "w1", "w3"]
    );
    assert_eq!(
        ids(
            WorktreeQuery {
                repo_path: Some("/elsewhere"),
                ..Default::default()
            },
            &store
        ),
        ["w2"]
    );
    assert_eq!(
        ids(
            WorktreeQuery {
                card_id: Some("k1"),
                ..Default::default()
            },
            &store
        ),
        ["w1"]
    );
    assert!(
        ids(
            WorktreeQuery {
                card_id: Some("nobody"),
                ..Default::default()
            },
            &store
        )
        .is_empty()
    );

    let info = store.worktree_get("w1").unwrap().unwrap().into_info(true);
    assert!(info.exists);
    assert_eq!(info.created_by_card_id.as_deref(), Some("k1"));
}
