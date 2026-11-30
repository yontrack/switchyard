//! Board repositories, the card selection and their cascades (`schema.md` section 3a).

use super::*;
use crate::{NewBoardRepository, NewDirectory, StoreError};
use switchyard_model::{BoardRepositoryPatch, DirectoryMode, DirectoryRole};

fn repo(id: &str, path: &str, primary: bool) -> NewBoardRepository {
    NewBoardRepository {
        id: id.into(),
        path: path.into(),
        display_name: None,
        base_ref: None,
        branch_prefix: "sy/".into(),
        primary,
    }
}

fn setup() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b", "c");
    (dir, store)
}

fn ids(board: &switchyard_model::Board) -> Vec<&str> {
    board.repositories.iter().map(|r| r.id.as_str()).collect()
}

fn positions(board: &switchyard_model::Board) -> Vec<u32> {
    board.repositories.iter().map(|r| r.position).collect()
}

fn primaries(board: &switchyard_model::Board) -> Vec<&str> {
    board
        .repositories
        .iter()
        .filter(|r| r.primary)
        .map(|r| r.id.as_str())
        .collect()
}

#[test]
fn repositories_are_appended_with_dense_positions_and_one_primary() {
    let (_dir, mut store) = setup();
    store
        .board_repository_add("b", &repo("r1", "/a", true), 5)
        .unwrap();
    store
        .board_repository_add("b", &repo("r2", "/b", false), 6)
        .unwrap();
    let board = store
        .board_repository_add("b", &repo("r3", "/c", true), 7)
        .unwrap();
    assert_eq!(ids(&board), ["r1", "r2", "r3"]);
    assert_eq!(positions(&board), [0, 1, 2]);
    assert_eq!(primaries(&board), ["r3"], "the flag moved");
    assert_eq!(board.updated_at, 7);
    assert_eq!(board.repositories[0].branch_prefix, "sy/");
    assert!(matches!(
        store.board_repository_add("nope", &repo("r9", "/z", false), 1),
        Err(StoreError::NotFound("board"))
    ));
}

#[test]
fn set_primary_moves_clears_and_refuses_a_foreign_repository() {
    let (_dir, mut store) = setup();
    store.board_create("b2", "Other", 2).unwrap();
    store
        .board_repository_add("b", &repo("r1", "/a", false), 1)
        .unwrap();
    store
        .board_repository_add("b", &repo("r2", "/b", false), 1)
        .unwrap();
    store
        .board_repository_add("b2", &repo("x1", "/a", false), 1)
        .unwrap();
    let board = store
        .board_repository_set_primary("b", Some("r2"), 2)
        .unwrap();
    assert_eq!(primaries(&board), ["r2"]);
    let board = store
        .board_repository_set_primary("b", Some("r1"), 3)
        .unwrap();
    assert_eq!(primaries(&board), ["r1"]);
    let board = store.board_repository_set_primary("b", None, 4).unwrap();
    assert!(primaries(&board).is_empty());
    assert!(matches!(
        store.board_repository_set_primary("b", Some("x1"), 5),
        Err(StoreError::NotFound("repository"))
    ));
    assert!(matches!(
        store.board_repository_set_primary("b", Some("nope"), 5),
        Err(StoreError::NotFound("repository"))
    ));
}

#[test]
fn reorder_and_remove_keep_positions_dense() {
    let (_dir, mut store) = setup();
    for (i, id) in ["r1", "r2", "r3", "r4"].iter().enumerate() {
        store
            .board_repository_add("b", &repo(id, "/a", i == 0), 1)
            .unwrap();
    }
    let board = store.board_repository_reorder("r4", 0, 2).unwrap();
    assert_eq!(ids(&board), ["r4", "r1", "r2", "r3"]);
    let board = store.board_repository_reorder("r4", 99, 2).unwrap();
    assert_eq!(ids(&board), ["r1", "r2", "r3", "r4"]);
    let (board, _) = store.board_repository_remove("r1", 3).unwrap();
    assert_eq!(ids(&board), ["r2", "r3", "r4"]);
    assert_eq!(positions(&board), [0, 1, 2]);
    assert!(
        primaries(&board).is_empty(),
        "removing the primary leaves none"
    );
    assert!(matches!(
        store.board_repository_remove("r1", 3),
        Err(StoreError::NotFound("repository"))
    ));
}

#[test]
fn update_applies_the_tri_state_patch() {
    let (_dir, mut store) = setup();
    let mut new = repo("r1", "/a", false);
    new.display_name = Some("Name".into());
    new.base_ref = Some("main".into());
    store.board_repository_add("b", &new, 1).unwrap();
    let board = store
        .board_repository_update(
            "r1",
            &BoardRepositoryPatch {
                display_name: Some(None),
                base_ref: None,
                branch_prefix: Some(String::new()),
            },
            9,
        )
        .unwrap();
    let r = &board.repositories[0];
    assert_eq!(r.display_name, None);
    assert_eq!(r.base_ref.as_deref(), Some("main"));
    assert_eq!(r.branch_prefix, "");
}

#[test]
fn board_create_with_repositories_is_one_transaction() {
    let (_dir, mut store) = open_temp();
    let board = store
        .board_create_with_repositories(
            "b",
            "B",
            &[repo("r1", "/a", false), repo("r2", "/b", true)],
            1,
        )
        .unwrap();
    assert_eq!(ids(&board), ["r1", "r2"]);
    // A duplicate ID in the batch fails and leaves no board behind.
    let err = store.board_create_with_repositories(
        "b2",
        "B2",
        &[repo("r3", "/a", false), repo("r3", "/a", false)],
        1,
    );
    assert!(err.is_err());
    assert!(store.board_get("b2").unwrap().is_none());
}

#[test]
fn boards_are_listed_with_their_repositories() {
    let (_dir, mut store) = setup();
    store.board_create("b2", "Two", 2).unwrap();
    store
        .board_repository_add("b2", &repo("x1", "/x", true), 1)
        .unwrap();
    store
        .board_repository_add("b", &repo("r1", "/a", false), 1)
        .unwrap();
    let boards = store.boards_list(false).unwrap();
    assert_eq!(boards.len(), 2);
    assert_eq!(ids(&boards[0]), ["r1"]);
    assert_eq!(ids(&boards[1]), ["x1"]);
    store.board_archive("b2", 5).unwrap();
    let all = store.boards_list(true).unwrap();
    assert_eq!(ids(&all[1]), ["x1"]);
}

#[test]
fn a_card_selection_follows_the_board_and_is_checked_against_it() {
    let (_dir, mut store) = setup();
    store.board_create("b2", "Two", 2).unwrap();
    store
        .board_repository_add("b", &repo("r1", "/a", true), 1)
        .unwrap();
    store
        .board_repository_add("b", &repo("r2", "/b", false), 1)
        .unwrap();
    store
        .board_repository_add("b2", &repo("x1", "/x", true), 1)
        .unwrap();
    let new = new_card("k1", "b", "c");
    let card = store
        .card_create_following(&new, &[], &["r2".into(), "r1".into()])
        .unwrap();
    assert!(card.uses_board_repositories);
    assert_eq!(
        store.card_repository_ids("k1").unwrap(),
        ["r1", "r2"],
        "board order"
    );
    assert_eq!(store.all_card_repository_ids().unwrap()["k1"], ["r1", "r2"]);
    // A foreign repository is refused and nothing is created.
    let err = store.card_create_following(&new_card("k2", "b", "c"), &[], &["x1".into()]);
    assert!(matches!(err, Err(StoreError::NotFound("repository"))));
    assert!(store.card_get("k2").unwrap().is_none());
    assert_eq!(store.board_following_draft_card_ids("b").unwrap(), ["k1"]);
    // Removing a repository unchecks it.
    let (_, cards) = store.board_repository_remove("r2", 3).unwrap();
    assert_eq!(cards, ["k1"]);
    assert_eq!(store.card_repository_ids("k1").unwrap(), ["r1"]);
}

#[test]
fn moving_a_following_draft_to_another_board_selects_the_new_primary() {
    let (_dir, mut store) = setup();
    store.board_create("b2", "Two", 2).unwrap();
    store.column_create("b2", "c2", "C2", None, 2).unwrap();
    store
        .board_repository_add("b", &repo("r1", "/a", true), 1)
        .unwrap();
    store
        .board_repository_add("b2", &repo("x1", "/x", false), 1)
        .unwrap();
    store
        .card_create_following(&new_card("k1", "b", "c"), &[], &["r1".into()])
        .unwrap();
    store.card_move("k1", "b2", "c2", 0, 5).unwrap();
    assert!(
        store.card_repository_ids("k1").unwrap().is_empty(),
        "no primary on b2"
    );
    store
        .board_repository_set_primary("b2", Some("x1"), 6)
        .unwrap();
    store.card_move("k1", "b", "c", 0, 7).unwrap();
    assert_eq!(store.card_repository_ids("k1").unwrap(), ["r1"]);
}

#[test]
fn removing_a_repository_keeps_the_stored_directories_with_a_null_link() {
    let (_dir, mut store) = setup();
    store
        .board_repository_add("b", &repo("r1", "/a", true), 1)
        .unwrap();
    store
        .card_create_following(&new_card("k1", "b", "c"), &[], &["r1".into()])
        .unwrap();
    store
        .card_directories_replace(
            "k1",
            &[NewDirectory {
                id: "d1".into(),
                role: DirectoryRole::Primary,
                path: "/a".into(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some("sy/x".into()),
                base_ref: None,
                board_repository_id: Some("r1".into()),
                worktree_id: None,
            }],
        )
        .unwrap();
    assert_eq!(
        store.card_directories("k1").unwrap()[0]
            .board_repository_id
            .as_deref(),
        Some("r1")
    );
    store.board_repository_remove("r1", 2).unwrap();
    let dirs = store.card_directories("k1").unwrap();
    assert_eq!(dirs.len(), 1);
    assert_eq!(dirs[0].path, "/a");
    assert_eq!(dirs[0].board_repository_id, None);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
}

#[test]
fn set_repositories_switches_a_legacy_card_and_deletes_its_directories() {
    let (_dir, mut store) = setup();
    store
        .board_repository_add("b", &repo("r1", "/a", false), 1)
        .unwrap();
    store.card_create(&new_card("k1", "b", "c")).unwrap();
    store
        .card_directories_replace(
            "k1",
            &[NewDirectory {
                id: "d1".into(),
                role: DirectoryRole::Primary,
                path: "/old".into(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
                board_repository_id: None,
                worktree_id: None,
            }],
        )
        .unwrap();
    let card = store
        .card_set_repositories("k1", &["r1".into()], 9)
        .unwrap();
    assert!(card.uses_board_repositories);
    assert!(store.card_directories("k1").unwrap().is_empty());
    assert_eq!(store.card_repository_ids("k1").unwrap(), ["r1"]);
    assert!(matches!(
        store.card_set_repositories("k1", &["nope".into()], 9),
        Err(StoreError::NotFound("repository"))
    ));
    assert!(matches!(
        store.card_set_repositories("nope", &[], 9),
        Err(StoreError::NotFound("card"))
    ));
}

#[test]
fn deleting_a_board_or_a_card_removes_its_repositories_and_selections() {
    let (_dir, mut store) = setup();
    store
        .board_repository_add("b", &repo("r1", "/a", true), 1)
        .unwrap();
    store
        .card_create_following(&new_card("k1", "b", "c"), &[], &["r1".into()])
        .unwrap();
    store.card_delete("k1").unwrap();
    assert!(store.all_card_repository_ids().unwrap().is_empty());
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
}
