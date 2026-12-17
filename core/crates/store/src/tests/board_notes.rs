//! Notes on a space (`schema.md` section 3k): dense order on create, move, delete and start,
//! the update rule, the body limits, the archived board, the start commit, the move from a
//! card note, and the cascade.

use super::*;
use crate::{CARD_NOTE_MAX_BYTES, StoreError};

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.board_create("b2", "Other", 2).unwrap();
    store.card_create(&new_card("k1", "b1")).unwrap();
    (dir, store)
}

fn bodies(store: &Store, board: &str) -> Vec<String> {
    store
        .board_notes_list(board)
        .unwrap()
        .into_iter()
        .map(|n| n.body)
        .collect()
}

fn positions(store: &Store, board: &str) -> Vec<u32> {
    store
        .board_notes_list(board)
        .unwrap()
        .into_iter()
        .map(|n| n.position)
        .collect()
}

#[test]
fn a_new_note_goes_to_the_top_by_default_and_is_stored_as_typed() {
    let (_dir, mut store) = seeded();
    let a = store
        .board_note_create("a", "b1", "  first\n", None, 5_000)
        .unwrap();
    assert_eq!(a.body, "  first\n");
    assert_eq!((a.position, a.created_at, a.updated_at), (0, 5_000, 5_000));
    store
        .board_note_create("b", "b1", "second", None, 6_000)
        .unwrap();
    store
        .board_note_create("c", "b1", "third", None, 7_000)
        .unwrap();
    assert_eq!(bodies(&store, "b1"), ["third", "second", "  first\n"]);
    assert_eq!(positions(&store, "b1"), [0, 1, 2]);
    assert!(bodies(&store, "b2").is_empty());
    assert_dense(&store);
}

#[test]
fn create_at_an_index_inserts_there_and_above_the_count_means_last() {
    let (_dir, mut store) = seeded();
    for (id, body) in [("a", "a"), ("b", "b"), ("c", "c")] {
        store
            .board_note_create(id, "b1", body, Some(u32::MAX), 1_000)
            .unwrap();
    }
    assert_eq!(bodies(&store, "b1"), ["a", "b", "c"]);
    store
        .board_note_create("x", "b1", "x", Some(1), 1_000)
        .unwrap();
    assert_eq!(bodies(&store, "b1"), ["a", "x", "b", "c"]);
    store
        .board_note_create("y", "b1", "y", Some(0), 1_000)
        .unwrap();
    store
        .board_note_create("z", "b1", "z", Some(5), 1_000)
        .unwrap();
    assert_eq!(bodies(&store, "b1"), ["y", "a", "x", "b", "c", "z"]);
    assert_dense(&store);
}

#[test]
fn move_reorders_densely_and_clamps_the_index() {
    let (_dir, mut store) = seeded();
    for id in ["a", "b", "c", "d"] {
        store
            .board_note_create(id, "b1", id, Some(u32::MAX), 1_000)
            .unwrap();
    }
    let rows = store.board_note_move("a", 2).unwrap();
    assert_eq!(
        rows.iter().map(|n| n.body.as_str()).collect::<Vec<_>>(),
        ["b", "c", "a", "d"]
    );
    assert_eq!(positions(&store, "b1"), [0, 1, 2, 3]);
    store.board_note_move("d", 0).unwrap();
    assert_eq!(bodies(&store, "b1"), ["d", "b", "c", "a"]);
    store.board_note_move("d", 99).unwrap();
    assert_eq!(bodies(&store, "b1"), ["b", "c", "a", "d"]);
    // Moving where it already is changes nothing.
    store.board_note_move("b", 0).unwrap();
    assert_eq!(bodies(&store, "b1"), ["b", "c", "a", "d"]);
    // A move never touches the times.
    assert_eq!(
        store.board_note_get("a").unwrap().unwrap().updated_at,
        1_000
    );
    assert!(matches!(
        store.board_note_move("ghost", 0),
        Err(StoreError::NotFound(_))
    ));
    assert_dense(&store);
}

#[test]
fn delete_renumbers_and_returns_the_board() {
    let (_dir, mut store) = seeded();
    for id in ["a", "b", "c"] {
        store
            .board_note_create(id, "b1", id, Some(u32::MAX), 1_000)
            .unwrap();
    }
    assert_eq!(store.board_note_delete("a").unwrap(), "b1");
    assert_eq!(bodies(&store, "b1"), ["b", "c"]);
    assert_eq!(positions(&store, "b1"), [0, 1]);
    assert!(matches!(
        store.board_note_delete("a"),
        Err(StoreError::NotFound(_))
    ));
    assert_dense(&store);
}

#[test]
fn update_bumps_updated_at_only_when_the_body_differs_and_never_moves_the_note() {
    let (_dir, mut store) = seeded();
    store
        .board_note_create("a", "b1", "a", None, 1_000)
        .unwrap();
    store
        .board_note_create("b", "b1", "text", None, 1_000)
        .unwrap();
    let (same, changed) = store.board_note_update("b", "text", 8_000).unwrap();
    assert!(!changed);
    assert_eq!((same.created_at, same.updated_at), (1_000, 1_000));
    let (edited, changed) = store.board_note_update("b", "text!", 8_000).unwrap();
    assert!(changed);
    assert_eq!((edited.body.as_str(), edited.position), ("text!", 0));
    assert_eq!((edited.created_at, edited.updated_at), (1_000, 8_000));
    let (back, _) = store.board_note_update("b", "text?", 10).unwrap();
    assert_eq!(back.updated_at, 1_000);
    assert_eq!(bodies(&store, "b1"), ["text?", "a"]);
    assert!(matches!(
        store.board_note_update("ghost", "x", 1),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn empty_and_too_long_bodies_are_refused_without_changing_anything() {
    let (_dir, mut store) = seeded();
    for body in ["", "  \n\t ", "\u{a0}"] {
        assert!(matches!(
            store.board_note_create("n0", "b1", body, None, 1_000),
            Err(StoreError::Invalid(_))
        ));
    }
    let limit = "a".repeat(CARD_NOTE_MAX_BYTES);
    store
        .board_note_create("n1", "b1", &limit, None, 1_000)
        .unwrap();
    let over = format!("{limit}a");
    assert!(matches!(
        store.board_note_create("n2", "b1", &over, None, 1_000),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.board_note_update("n1", &over, 2_000),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.board_note_update("n1", " ", 2_000),
        Err(StoreError::Invalid(_))
    ));
    assert_eq!(bodies(&store, "b1"), [limit]);
    let err = store
        .board_note_create("n3", "b1", &over, None, 1_000)
        .unwrap_err()
        .to_string();
    assert!(!err.contains("aaaa"));
    assert_dense(&store);
}

#[test]
fn the_database_refuses_what_the_checks_guard() {
    let (_dir, store) = seeded();
    for sql in [
        "INSERT INTO board_notes VALUES ('x', 'b1', '', 0, 1, 1)",
        "INSERT INTO board_notes VALUES ('x', 'b1', 'b', -1, 1, 1)",
        "INSERT INTO board_notes VALUES ('x', 'b1', 'b', 0, 5, 4)",
        "INSERT INTO board_notes VALUES ('x', 'ghost', 'b', 0, 1, 1)",
    ] {
        assert!(store.conn.execute(sql, params![]).is_err(), "{sql}");
    }
}

#[test]
fn an_archived_board_lists_its_notes_and_refuses_writes_until_unarchived() {
    let (_dir, mut store) = seeded();
    store
        .board_note_create("a", "b1", "keep", None, 1_000)
        .unwrap();
    store
        .board_note_create("b", "b1", "me", None, 1_000)
        .unwrap();
    store.board_archive("b1", 2_000).unwrap();
    assert_eq!(bodies(&store, "b1"), ["me", "keep"]);
    assert!(matches!(
        store.board_note_create("c", "b1", "x", None, 3_000),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.board_note_update("a", "changed", 3_000),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.board_note_delete("a"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.board_note_move("a", 0),
        Err(StoreError::NotFound(_))
    ));
    assert_eq!(bodies(&store, "b1"), ["me", "keep"]);
    store.board_unarchive("b1", 4_000).unwrap();
    assert_eq!(bodies(&store, "b1"), ["me", "keep"]);
    store.board_note_update("a", "changed", 5_000).unwrap();
    assert!(matches!(
        store.board_notes_list("ghost"),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn the_start_commit_makes_the_card_with_the_stored_body_and_removes_the_note() {
    let (_dir, mut store) = seeded();
    for id in ["a", "b", "c"] {
        store
            .board_note_create(id, "b1", &format!("body {id}"), Some(u32::MAX), 1_000)
            .unwrap();
    }
    // The body changes after the caller built its card: the stored one wins.
    store
        .board_note_update("b", "body b, edited", 2_000)
        .unwrap();
    let mut new = new_card("k2", "b1");
    new.draft_prompt = "ignored".into();
    let card = store.board_note_start_commit("b", &new, &[]).unwrap();
    assert_eq!(card.draft_prompt, "body b, edited");
    assert_eq!(card.board_id, "b1");
    assert!(card.uses_board_repositories);
    assert!(store.board_note_get("b").unwrap().is_none());
    assert_eq!(bodies(&store, "b1"), ["body a", "body c"]);
    assert_eq!(positions(&store, "b1"), [0, 1]);
    assert_dense(&store);
}

#[test]
fn the_start_commit_changes_nothing_when_the_note_is_gone_or_the_board_archived() {
    let (_dir, mut store) = seeded();
    store
        .board_note_create("a", "b1", "a", None, 1_000)
        .unwrap();
    assert!(matches!(
        store.board_note_start_commit("ghost", &new_card("k2", "b1"), &[]),
        Err(StoreError::NotFound(_))
    ));
    store.board_archive("b1", 2_000).unwrap();
    assert!(matches!(
        store.board_note_start_commit("a", &new_card("k2", "b1"), &[]),
        Err(StoreError::NotFound(_))
    ));
    assert!(store.card_get("k2").unwrap().is_none());
    assert_eq!(bodies(&store, "b1"), ["a"]);
}

#[test]
fn a_card_note_moves_to_the_top_of_its_space_with_its_body_and_times() {
    let (_dir, mut store) = seeded();
    store
        .board_note_create("a", "b1", "existing", None, 1_000)
        .unwrap();
    store
        .card_note_create("cn", "k1", "  from the card\n", 3_000)
        .unwrap();
    store
        .card_note_update("cn", "  from the card, edited\n", 4_000)
        .unwrap();
    let moved = store.card_note_move_to_board("cn", "bn").unwrap();
    assert_eq!(moved.id, "bn");
    assert_eq!(moved.board_id, "b1");
    assert_eq!(moved.body, "  from the card, edited\n");
    assert_eq!(
        (moved.created_at, moved.updated_at, moved.position),
        (3_000, 4_000, 0)
    );
    assert!(store.card_note_get("cn").unwrap().is_none());
    assert_eq!(store.card_get("k1").unwrap().unwrap().note_count, 0);
    assert_eq!(
        bodies(&store, "b1"),
        ["  from the card, edited\n", "existing"]
    );
    assert_dense(&store);
}

#[test]
fn a_card_note_stays_put_when_its_card_or_board_is_archived_or_it_is_gone() {
    let (_dir, mut store) = seeded();
    store.card_note_create("cn", "k1", "stay", 3_000).unwrap();
    assert!(matches!(
        store.card_note_move_to_board("ghost", "bn"),
        Err(StoreError::NotFound(_))
    ));
    store.card_archive("k1", 4_000).unwrap();
    assert!(matches!(
        store.card_note_move_to_board("cn", "bn"),
        Err(StoreError::NotFound(_))
    ));
    store.card_unarchive("k1", 5_000).unwrap();
    store.board_archive("b1", 6_000).unwrap();
    assert!(matches!(
        store.card_note_move_to_board("cn", "bn"),
        Err(StoreError::NotFound(_))
    ));
    assert!(store.card_note_get("cn").unwrap().is_some());
    assert!(store.board_note_get("bn").unwrap().is_none());
}

#[test]
fn deleting_a_board_deletes_its_notes_and_only_its_own() {
    let (_dir, mut store) = seeded();
    store
        .board_note_create("a", "b1", "a", None, 1_000)
        .unwrap();
    store
        .board_note_create("b", "b2", "b", None, 1_000)
        .unwrap();
    store.card_delete("k1").unwrap();
    store
        .conn
        .execute("DELETE FROM boards WHERE id = 'b1'", params![])
        .unwrap();
    assert!(store.board_note_get("a").unwrap().is_none());
    assert!(store.board_note_get("b").unwrap().is_some());
}

#[test]
fn random_operations_keep_every_space_dense() {
    let (_dir, mut store) = seeded();
    let mut next = 0u32;
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..300 {
        let board = if rand() % 2 == 0 { "b1" } else { "b2" };
        let ids: Vec<String> = store
            .board_notes_list(board)
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect();
        match rand() % 4 {
            0 | 1 => {
                next += 1;
                let at = (rand() % 3 != 0).then(|| (rand() % 8) as u32);
                store
                    .board_note_create(&format!("n{next}"), board, "x", at, 1_000)
                    .unwrap();
            }
            2 if !ids.is_empty() => {
                let id = &ids[(rand() as usize) % ids.len()];
                store.board_note_move(id, (rand() % 8) as u32).unwrap();
            }
            _ if !ids.is_empty() => {
                let id = &ids[(rand() as usize) % ids.len()];
                store.board_note_delete(id).unwrap();
            }
            _ => {}
        }
        assert_dense(&store);
    }
}
