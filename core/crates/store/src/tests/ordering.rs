//! Dense board positions, card order by creation, and archive and move semantics
//! (`schema.md` section 4).

use super::*;
use crate::{CardQuery, StoreError};

fn board_ids(store: &Store) -> Vec<String> {
    store
        .boards_list(false)
        .unwrap()
        .into_iter()
        .map(|b| b.id)
        .collect()
}

fn card_ids(store: &Store, board: &str) -> Vec<String> {
    store
        .cards_list(CardQuery {
            board_id: Some(board),
            include_archived: false,
        })
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect()
}

/// A draft card created at `at`.
fn card_at(id: &str, board: &str, at: EpochMs) -> NewCard {
    let mut card = new_card(id, board);
    card.now = at;
    card
}

#[test]
fn boards_are_appended_dense_and_reorderable() {
    let (_dir, mut store) = open_temp();
    for (i, id) in ["a", "b", "c", "d"].iter().enumerate() {
        let board = store
            .board_create(id, &format!("Board {id}"), i as i64)
            .unwrap();
        assert_eq!(board.position, i as u32, "appended last");
    }
    assert_eq!(board_ids(&store), ["a", "b", "c", "d"]);

    // Down, up, to the ends, and past the end (= last).
    assert_eq!(
        store
            .board_reorder("a", 2, 10)
            .unwrap()
            .iter()
            .map(|b| b.id.as_str())
            .collect::<Vec<_>>(),
        ["b", "c", "a", "d"]
    );
    assert_eq!(board_ids(&store), ["b", "c", "a", "d"]);
    store.board_reorder("d", 0, 11).unwrap();
    assert_eq!(board_ids(&store), ["d", "b", "c", "a"]);
    store.board_reorder("d", 99, 12).unwrap();
    assert_eq!(board_ids(&store), ["b", "c", "a", "d"]);
    // To where it already is: nothing changes.
    store.board_reorder("c", 1, 13).unwrap();
    assert_eq!(board_ids(&store), ["b", "c", "a", "d"]);
    assert_dense(&store);

    assert!(matches!(
        store.board_reorder("nope", 0, 14),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn archiving_a_board_closes_the_gap_and_unarchive_appends_last() {
    let (_dir, mut store) = open_temp();
    for id in ["a", "b", "c"] {
        store.board_create(id, id, 1).unwrap();
    }
    let archived = store.board_archive("b", 20).unwrap();
    assert_eq!(archived.archived_at, Some(20));
    assert_eq!(board_ids(&store), ["a", "c"]);
    assert_dense(&store);
    // The archived row keeps its last position and is hidden unless asked for.
    assert_eq!(archived.position, 1);
    let all = store.boards_list(true).unwrap();
    assert_eq!(
        all.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        ["a", "c", "b"]
    );

    // Archiving twice changes nothing; an archived board cannot be reordered.
    assert_eq!(store.board_archive("b", 99).unwrap().archived_at, Some(20));
    assert!(matches!(
        store.board_reorder("b", 0, 21),
        Err(StoreError::NotFound(_))
    ));

    let back = store.board_unarchive("b", 30).unwrap();
    assert_eq!((back.archived_at, back.position), (None, 2));
    assert_eq!(board_ids(&store), ["a", "c", "b"]);
    assert_dense(&store);
    // Unarchiving an active board is a no-op.
    assert_eq!(store.board_unarchive("a", 31).unwrap().position, 0);
}

#[test]
fn archiving_a_board_hides_its_cards_without_touching_their_own_archived_at() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.card_create(&new_card("k1", "b1")).unwrap();
    store.card_create(&new_card("k2", "b1")).unwrap();
    store.card_archive("k2", 5).unwrap();

    assert_eq!(store.board_get("b1").unwrap().unwrap().card_count, 1);
    store.board_archive("b1", 10).unwrap();
    // Hidden from the default listing, still there with include_archived.
    assert!(store.cards_list(CardQuery::default()).unwrap().is_empty());
    let all = store
        .cards_list(CardQuery {
            board_id: None,
            include_archived: true,
        })
        .unwrap();
    assert_eq!(all.len(), 2);
    let k1 = all.iter().find(|c| c.id == "k1").unwrap();
    assert_eq!(
        k1.archived_at, None,
        "the card's own archived_at is untouched"
    );
    // Back again.
    store.board_unarchive("b1", 11).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k1"]);
    assert_eq!(store.board_active_card_ids("b1").unwrap(), ["k1"]);
}

#[test]
fn cards_are_in_creation_order_through_move_archive_unarchive_and_delete() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.board_create("b2", "Other", 2).unwrap();
    // Created out of ID order, and two in the same millisecond (the ID breaks the tie).
    store.card_create(&card_at("k3", "b1", 30)).unwrap();
    store.card_create(&card_at("k1", "b1", 10)).unwrap();
    store.card_create(&card_at("k2b", "b1", 20)).unwrap();
    store.card_create(&card_at("k2a", "b1", 20)).unwrap();
    store.card_create(&card_at("k0", "b2", 5)).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k1", "k2a", "k2b", "k3"]);
    // Across boards, card order is global.
    let all: Vec<String> = store
        .cards_list(CardQuery::default())
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(all, ["k0", "k1", "k2a", "k2b", "k3"]);

    // A state change never moves a card.
    store
        .card_write_status("k1", &status(SessionState::Ended, 99))
        .unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k1", "k2a", "k2b", "k3"]);

    // Moving keeps created_at: the card takes its creation-time place on the other board.
    let moved = store.card_move("k2a", "b2", 40).unwrap();
    assert_eq!((moved.board_id.as_str(), moved.created_at), ("b2", 20));
    assert_eq!(card_ids(&store, "b2"), ["k0", "k2a"]);
    assert_eq!(card_ids(&store, "b1"), ["k1", "k2b", "k3"]);
    // To the same board: nothing changes.
    let same = store.card_move("k3", "b1", 41).unwrap();
    assert_eq!(same.updated_at, 30);
    // A missing or archived board, or a missing card: not found, nothing moved.
    assert!(matches!(
        store.card_move("k3", "missing", 42),
        Err(StoreError::NotFound(_))
    ));
    store.board_create("b3", "Archived", 3).unwrap();
    store.board_archive("b3", 4).unwrap();
    assert!(matches!(
        store.card_move("k3", "b3", 42),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.card_move("missing", "b1", 42),
        Err(StoreError::NotFound(_))
    ));

    // Archive hides; unarchive restores the creation-time place.
    store.card_archive("k1", 50).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k2b", "k3"]);
    // An archived card cannot be moved.
    assert!(matches!(
        store.card_move("k1", "b2", 51),
        Err(StoreError::NotFound(_))
    ));
    let back = store.card_unarchive("k1", 52).unwrap();
    assert_eq!((back.archived_at, back.created_at), (None, 10));
    assert_eq!(card_ids(&store, "b1"), ["k1", "k2b", "k3"]);
    // Unarchiving an active card is a no-op.
    assert_eq!(store.card_unarchive("k1", 53).unwrap(), back);

    store.card_delete("k2b").unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k1", "k3"]);
    assert_dense(&store);
}

#[test]
fn a_card_needs_an_active_board() {
    let (_dir, mut store) = open_temp();
    assert!(matches!(
        store.card_create(&new_card("k1", "missing")),
        Err(StoreError::NotFound("board"))
    ));
    one_board(&mut store, "b1");
    store.board_archive("b1", 2).unwrap();
    assert!(matches!(
        store.card_create(&new_card("k1", "b1")),
        Err(StoreError::NotFound("board"))
    ));
}

#[test]
fn cards_archive_is_all_or_nothing() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    for (id, at) in [("k3", 30), ("k1", 10), ("k2", 20)] {
        store.card_create(&card_at(id, "b1", at)).unwrap();
    }
    store.card_archive("k2", 5).unwrap();
    // An unknown ID: nothing archived.
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(matches!(
        store.cards_archive(&ids(&["k1", "nope"]), 40),
        Err(StoreError::NotFound("card"))
    ));
    assert_eq!(card_ids(&store, "b1"), ["k1", "k3"]);
    // Duplicates count once; an archived card is returned as it is; card order.
    let archived = store
        .cards_archive(&ids(&["k3", "k2", "k1", "k3"]), 41)
        .unwrap();
    assert_eq!(
        archived
            .iter()
            .map(|c| (c.id.as_str(), c.archived_at))
            .collect::<Vec<_>>(),
        [("k1", Some(41)), ("k2", Some(5)), ("k3", Some(41))]
    );
    assert!(card_ids(&store, "b1").is_empty());
    assert_eq!(store.board_get("b1").unwrap().unwrap().card_count, 0);
}

#[test]
fn flags_survive_archive_unarchive_move_and_state_changes() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.board_create("b2", "Two", 2).unwrap();
    store.card_create(&new_card("k1", "b1")).unwrap();
    let (card, changed) = store
        .card_set_flag("k1", true, Some("check this"), 10)
        .unwrap();
    assert!(changed);
    assert_eq!(
        (card.flagged, card.flag_message.as_deref(), card.updated_at),
        (true, Some("check this"), 10)
    );
    store
        .card_write_status("k1", &status(SessionState::Running, 11))
        .unwrap();
    store.card_archive("k1", 12).unwrap();
    // A flag can be set on an archived card.
    let (card, _) = store.card_set_flag("k1", true, None, 13).unwrap();
    assert_eq!((card.flagged, card.flag_message), (true, None));
    store.card_set_flag("k1", true, Some("again"), 14).unwrap();
    store.card_unarchive("k1", 15).unwrap();
    let card = store.card_move("k1", "b2", 16).unwrap();
    assert_eq!(
        (card.flagged, card.flag_message.as_deref()),
        (true, Some("again"))
    );
    // Clearing ignores the message and clears both.
    let (card, changed) = store.card_set_flag("k1", false, Some("x"), 17).unwrap();
    assert!(!changed);
    assert_eq!((card.flagged, card.flag_message), (false, None));
    // The database refuses a message over 200 characters, and one without a flag.
    let long = "é".repeat(201);
    assert!(matches!(
        store.card_set_flag("k1", true, Some(&long), 18),
        Err(StoreError::Constraint(_))
    ));
    assert!(
        store
            .card_set_flag("k1", true, Some(&"é".repeat(200)), 18)
            .is_ok()
    );
    assert!(
        store
            .conn
            .execute(
                "UPDATE cards SET flagged = 0, flag_message = 'x' WHERE id = 'k1'",
                []
            )
            .is_err()
    );
    assert!(matches!(
        store.card_set_flag("nope", true, None, 19),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn a_favourite_survives_archive_unarchive_move_and_state_changes() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.board_create("b2", "Two", 2).unwrap();
    let card = store.card_create(&new_card("k1", "b1")).unwrap();
    assert!(!card.favourite);
    let card = store.card_set_favourite("k1", true, 10).unwrap();
    assert_eq!(
        (card.favourite, card.flagged, card.updated_at),
        (true, false, 10)
    );
    store
        .card_write_status("k1", &status(SessionState::Running, 11))
        .unwrap();
    store.card_archive("k1", 12).unwrap();
    // It can be set on an archived card.
    assert!(store.card_set_favourite("k1", true, 13).unwrap().favourite);
    store.card_unarchive("k1", 14).unwrap();
    let card = store.card_move("k1", "b2", 15).unwrap();
    assert!(card.favourite);
    let card = store.card_set_favourite("k1", false, 16).unwrap();
    assert_eq!((card.favourite, card.updated_at), (false, 16));
    // The database refuses any other value.
    assert!(
        store
            .conn
            .execute("UPDATE cards SET favourite = 2 WHERE id = 'k1'", [])
            .is_err()
    );
    assert!(matches!(
        store.card_set_favourite("nope", true, 17),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn flag_message_reuse_moves_to_the_top_in_the_same_millisecond_or_after_a_backward_clock() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.card_create(&new_card("k1", "b1")).unwrap();
    for m in ["a", "b", "c"] {
        store.card_set_flag("k1", true, Some(m), 500).unwrap();
    }
    assert_eq!(store.flag_messages_list().unwrap(), ["c", "b", "a"]);
    // Same millisecond as the newest.
    store.card_set_flag("k1", true, Some("a"), 500).unwrap();
    assert_eq!(store.flag_messages_list().unwrap(), ["a", "c", "b"]);
    // The clock went backwards.
    store.card_set_flag("k1", true, Some("b"), 10).unwrap();
    assert_eq!(store.flag_messages_list().unwrap(), ["b", "a", "c"]);
    store.card_set_flag("k1", true, Some("c"), 10).unwrap();
    assert_eq!(store.flag_messages_list().unwrap(), ["c", "b", "a"]);
}

#[test]
fn recent_flag_messages_keep_the_ten_most_recent_distinct_ones() {
    let (_dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    store.card_create(&new_card("k1", "b1")).unwrap();
    assert!(store.flag_messages_list().unwrap().is_empty());
    for i in 0..10 {
        let (_, changed) = store
            .card_set_flag("k1", true, Some(&format!("m{i}")), 100 + i)
            .unwrap();
        assert!(changed);
    }
    let list = store.flag_messages_list().unwrap();
    assert_eq!(list.len(), 10);
    assert_eq!(list[0], "m9");
    assert_eq!(list[9], "m0");
    // Reusing one moves it to the top.
    store.card_set_flag("k1", true, Some("m3"), 200).unwrap();
    assert_eq!(store.flag_messages_list().unwrap()[0], "m3");
    // Reusing the top one changes nothing visible.
    let (_, changed) = store.card_set_flag("k1", true, Some("m3"), 201).unwrap();
    assert!(!changed);
    // The 11th distinct message pushes the least recently used out.
    store.card_set_flag("k1", true, Some("new"), 202).unwrap();
    let list = store.flag_messages_list().unwrap();
    assert_eq!(list.len(), 10);
    assert_eq!(list[0], "new");
    assert!(!list.contains(&"m0".to_string()));
    // Comparison is exact: case matters.
    store.card_set_flag("k1", true, Some("NEW"), 203).unwrap();
    assert_eq!(store.flag_messages_list().unwrap()[..2], ["NEW", "new"]);
    // No message is never recorded.
    let before = store.flag_messages_list().unwrap();
    let (_, changed) = store.card_set_flag("k1", true, None, 204).unwrap();
    assert!(!changed);
    assert_eq!(store.flag_messages_list().unwrap(), before);
    // Removing one; removing one that is not there changes nothing. The card keeps its message.
    store.card_set_flag("k1", true, Some("new"), 205).unwrap();
    let (list, changed) = store.flag_message_remove("new").unwrap();
    assert!(changed);
    assert!(!list.contains(&"new".to_string()));
    let (_, changed) = store.flag_message_remove("absent").unwrap();
    assert!(!changed);
    assert_eq!(
        store
            .card_get("k1")
            .unwrap()
            .unwrap()
            .flag_message
            .as_deref(),
        Some("new")
    );
}

/// A long deterministic sequence of mixed operations; after every one the invariants hold:
/// dense board positions, card order by creation, no foreign key violation.
#[test]
fn random_operations_keep_boards_dense_and_cards_in_creation_order() {
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self, bound: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % bound
        }
    }
    let (_dir, mut store) = open_temp();
    let mut rng = Lcg(7);
    let boards = ["b1", "b2", "b3"];
    for b in boards {
        store.board_create(b, b, 0).unwrap();
    }
    let mut next_card = 0;
    for step in 0..400i64 {
        match rng.next(9) {
            0..=2 => {
                let b = boards[rng.next(3)];
                let card = card_at(&format!("k{next_card:04}"), b, rng.next(50) as i64);
                next_card += 1;
                match store.card_create(&card) {
                    Ok(_) | Err(StoreError::NotFound("board")) => {}
                    Err(e) => panic!("{e}"),
                }
            }
            3..=4 => {
                let cards = store.cards_list(CardQuery::default()).unwrap();
                if cards.is_empty() {
                    continue;
                }
                let card = &cards[rng.next(cards.len())];
                match store.card_move(&card.id, boards[rng.next(3)], step) {
                    Ok(_) | Err(StoreError::NotFound(_)) => {}
                    Err(e) => panic!("{e}"),
                }
            }
            5 => {
                let cards = store.cards_list(CardQuery::default()).unwrap();
                if !cards.is_empty() {
                    let id = cards[rng.next(cards.len())].id.clone();
                    store.card_archive(&id, step).unwrap();
                }
            }
            6 => {
                let cards = store
                    .cards_list(CardQuery {
                        board_id: None,
                        include_archived: true,
                    })
                    .unwrap();
                let archived: Vec<_> = cards.iter().filter(|c| c.archived_at.is_some()).collect();
                if !archived.is_empty() {
                    let id = archived[rng.next(archived.len())].id.clone();
                    store.card_unarchive(&id, step).unwrap();
                }
            }
            _ => {
                let b = boards[rng.next(3)];
                if rng.next(2) == 0 {
                    store.board_archive(b, step).unwrap();
                } else {
                    store.board_unarchive(b, step).unwrap();
                }
                store
                    .board_reorder(boards[rng.next(3)], rng.next(4) as u32, step)
                    .ok();
            }
        }
        assert_dense(&store);
        let cards = store
            .cards_list(CardQuery {
                board_id: None,
                include_archived: true,
            })
            .unwrap();
        assert!(
            cards
                .windows(2)
                .all(|w| (w[0].created_at, &w[0].id) < (w[1].created_at, &w[1].id)),
            "card order at step {step}"
        );
    }
}
