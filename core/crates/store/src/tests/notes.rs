//! Notes on a card (`schema.md` section 3i): ordering, the update rule, the body limits, the
//! cascade, and what archive and move leave alone.

use super::*;
use crate::{CARD_NOTE_MAX_BYTES, StoreError};

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.card_create(&new_card("k1", "b1")).unwrap();
    store.card_create(&new_card("k2", "b1")).unwrap();
    (dir, store)
}

fn bodies(store: &Store, card: &str) -> Vec<String> {
    store
        .card_notes_list(card)
        .unwrap()
        .into_iter()
        .map(|n| n.body)
        .collect()
}

#[test]
fn a_note_is_stored_as_typed_with_equal_times_and_counted() {
    let (_dir, mut store) = seeded();
    let note = store
        .card_note_create("n1", "k1", "  hello\n", 5_000)
        .unwrap();
    assert_eq!(note.body, "  hello\n");
    assert_eq!((note.created_at, note.updated_at), (5_000, 5_000));
    assert_eq!(store.card_get("k1").unwrap().unwrap().note_count, 1);
    assert_eq!(store.card_get("k2").unwrap().unwrap().note_count, 0);
    // The card is not touched.
    assert_eq!(store.card_get("k1").unwrap().unwrap().updated_at, 1_000);
}

#[test]
fn notes_are_listed_newest_first_then_by_id_and_editing_does_not_move_one() {
    let (_dir, mut store) = seeded();
    store.card_note_create("n1", "k1", "first", 1_000).unwrap();
    store.card_note_create("n2", "k1", "second", 2_000).unwrap();
    store.card_note_create("n3", "k1", "tied-a", 3_000).unwrap();
    store.card_note_create("n4", "k1", "tied-b", 3_000).unwrap();
    assert_eq!(
        bodies(&store, "k1"),
        ["tied-b", "tied-a", "second", "first"]
    );
    store
        .card_note_update("n1", "first, edited", 9_000)
        .unwrap();
    assert_eq!(
        bodies(&store, "k1"),
        ["tied-b", "tied-a", "second", "first, edited"]
    );
    assert!(bodies(&store, "k2").is_empty());
    assert!(matches!(
        store.card_notes_list("nope"),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn update_bumps_updated_at_only_when_the_body_differs() {
    let (_dir, mut store) = seeded();
    store.card_note_create("n1", "k1", "text", 1_000).unwrap();
    let (same, changed) = store.card_note_update("n1", "text", 8_000).unwrap();
    assert!(!changed);
    assert_eq!((same.created_at, same.updated_at), (1_000, 1_000));
    let (edited, changed) = store.card_note_update("n1", "text!", 8_000).unwrap();
    assert!(changed);
    assert_eq!(edited.body, "text!");
    assert_eq!((edited.created_at, edited.updated_at), (1_000, 8_000));
    // A clock that went back never breaks updated_at >= created_at.
    let (back, _) = store.card_note_update("n1", "text?", 10).unwrap();
    assert_eq!(back.updated_at, 1_000);
    assert!(matches!(
        store.card_note_update("ghost", "x", 1),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn delete_removes_the_note_and_returns_its_card() {
    let (_dir, mut store) = seeded();
    store.card_note_create("n1", "k1", "a", 1_000).unwrap();
    store.card_note_create("n2", "k1", "b", 2_000).unwrap();
    assert_eq!(store.card_note_delete("n1").unwrap(), "k1");
    assert_eq!(bodies(&store, "k1"), ["b"]);
    assert_eq!(store.card_get("k1").unwrap().unwrap().note_count, 1);
    assert!(matches!(
        store.card_note_delete("n1"),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn empty_and_too_long_bodies_are_refused_without_changing_anything() {
    let (_dir, mut store) = seeded();
    for body in ["", "  \n\t ", "\u{a0}"] {
        assert!(matches!(
            store.card_note_create("n0", "k1", body, 1_000),
            Err(StoreError::Invalid(_))
        ));
    }
    let limit = "a".repeat(CARD_NOTE_MAX_BYTES);
    store.card_note_create("n1", "k1", &limit, 1_000).unwrap();
    let over = format!("{limit}a");
    assert!(matches!(
        store.card_note_create("n2", "k1", &over, 1_000),
        Err(StoreError::Invalid(_))
    ));
    // The limit is in bytes: 32,769 two-byte characters are over it.
    let wide = "é".repeat(CARD_NOTE_MAX_BYTES / 2 + 1);
    assert!(matches!(
        store.card_note_create("n3", "k1", &wide, 1_000),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.card_note_update("n1", &over, 2_000),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.card_note_update("n1", " ", 2_000),
        Err(StoreError::Invalid(_))
    ));
    let notes = store.card_notes_list("k1").unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body, limit);
    // The error never carries the body.
    let err = store
        .card_note_create("n4", "k1", &over, 1_000)
        .unwrap_err()
        .to_string();
    assert!(!err.contains("aaaa"));
}

#[test]
fn the_database_refuses_what_the_checks_guard() {
    let (_dir, store) = seeded();
    let empty = store.conn.execute(
        "INSERT INTO card_notes VALUES ('x', 'k1', '', 1, 1)",
        params![],
    );
    assert!(empty.is_err());
    let backwards = store.conn.execute(
        "INSERT INTO card_notes VALUES ('y', 'k1', 'b', 5, 4)",
        params![],
    );
    assert!(backwards.is_err());
}

#[test]
fn deleting_the_card_deletes_its_notes_and_only_its_own() {
    let (_dir, mut store) = seeded();
    store.card_note_create("n1", "k1", "a", 1_000).unwrap();
    store.card_note_create("n2", "k2", "b", 1_000).unwrap();
    store.card_delete("k1").unwrap();
    assert!(store.card_note_get("n1").unwrap().is_none());
    assert!(store.card_note_get("n2").unwrap().is_some());
}

#[test]
fn notes_survive_a_move_and_an_archive_with_unarchive() {
    let (_dir, mut store) = seeded();
    store.board_create("b2", "Other", 2).unwrap();
    store
        .card_note_create("n1", "k1", "keep me", 1_000)
        .unwrap();
    store.card_move("k1", "b2", 3_000).unwrap();
    assert_eq!(bodies(&store, "k1"), ["keep me"]);
    store.card_archive("k1", 4_000).unwrap();
    // Listed and counted while archived; refused for writes.
    assert_eq!(bodies(&store, "k1"), ["keep me"]);
    assert_eq!(store.card_get("k1").unwrap().unwrap().note_count, 1);
    assert!(matches!(
        store.card_note_create("n2", "k1", "x", 5_000),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.card_note_update("n1", "changed", 5_000),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.card_note_delete("n1"),
        Err(StoreError::NotFound(_))
    ));
    store.card_unarchive("k1", 6_000).unwrap();
    let note = store.card_note_get("n1").unwrap().unwrap();
    assert_eq!((note.body.as_str(), note.updated_at), ("keep me", 1_000));
    store.card_note_update("n1", "changed", 7_000).unwrap();
}

#[test]
fn a_card_of_an_archived_board_has_read_only_notes() {
    let (_dir, mut store) = seeded();
    store.card_note_create("n1", "k1", "a", 1_000).unwrap();
    store.board_archive("b1", 2_000).unwrap();
    assert_eq!(bodies(&store, "k1"), ["a"]);
    assert!(matches!(
        store.card_note_create("n2", "k1", "b", 3_000),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.card_note_update("n1", "b", 3_000),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.card_note_delete("n1"),
        Err(StoreError::NotFound(_))
    ));
}
