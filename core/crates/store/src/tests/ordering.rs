//! Dense positions, reorder, move and archive semantics (`schema.md` section 4).

use switchyard_model::{CardFilter, Column, ViewDisplay};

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

fn column_ids(store: &Store, board: &str) -> Vec<String> {
    store
        .columns_list(board, false)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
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

fn positions(columns: &[Column]) -> Vec<u32> {
    columns.iter().map(|c| c.position).collect()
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
fn columns_are_dense_per_board() {
    let (_dir, mut store) = open_temp();
    store.board_create("b1", "One", 1).unwrap();
    store.board_create("b2", "Two", 1).unwrap();
    for id in ["x", "y", "z"] {
        store.column_create("b1", id, id, None, 2).unwrap();
    }
    store.column_create("b2", "p", "p", None, 2).unwrap();
    // Insert at an index shifts the rest down.
    let c = store
        .column_create("b1", "first", "first", Some(0), 3)
        .unwrap();
    assert_eq!(c.position, 0);
    let c = store.column_create("b1", "mid", "mid", Some(2), 3).unwrap();
    assert_eq!(c.position, 2);
    assert_eq!(column_ids(&store, "b1"), ["first", "x", "mid", "y", "z"]);
    // Past the end = last.
    store
        .column_create("b1", "end", "end", Some(100), 3)
        .unwrap();
    assert_eq!(
        column_ids(&store, "b1").last().map(String::as_str),
        Some("end")
    );
    // The other board is independent.
    assert_eq!(column_ids(&store, "b2"), ["p"]);

    let after = store.column_reorder("end", 1, 4).unwrap();
    assert_eq!(positions(&after), [0, 1, 2, 3, 4, 5]);
    assert_eq!(
        column_ids(&store, "b1"),
        ["first", "end", "x", "mid", "y", "z"]
    );
    assert_dense(&store);

    assert!(matches!(
        store.column_create("missing", "q", "q", None, 5),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn a_column_with_cards_cannot_be_archived_and_an_empty_one_can() {
    let (_dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.column_create("b1", "c2", "Two", None, 3).unwrap();
    store.column_create("b1", "c3", "Three", None, 3).unwrap();
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();

    assert!(matches!(
        store.column_archive("c1", 10),
        Err(StoreError::ColumnNotEmpty)
    ));
    let archived = store.column_archive("c2", 11).unwrap();
    assert_eq!(archived.archived_at, Some(11));
    assert_eq!(column_ids(&store, "b1"), ["c1", "c3"]);
    assert_dense(&store);
    assert_eq!(store.columns_list("b1", true).unwrap().len(), 3);

    // An archived card does not count: the column can be archived once its cards are.
    store.card_archive("k1", 12).unwrap();
    store.column_archive("c1", 13).unwrap();
    assert_eq!(column_ids(&store, "b1"), ["c3"]);
    // Active first, then the archived ones, newest archive first.
    let listed: Vec<String> = store
        .columns_list("b1", true)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(listed, ["c3", "c1", "c2"]);

    let back = store.column_unarchive("c2", 14).unwrap();
    assert_eq!(back.position, 1);
    assert_eq!(column_ids(&store, "b1"), ["c3", "c2"]);
    assert_dense(&store);
    let core: switchyard_model::CoreError = StoreError::ColumnNotEmpty.into();
    assert_eq!(core.code, switchyard_model::ErrorCode::ColumnNotEmpty);
}

#[test]
fn cards_are_dense_per_column_through_create_move_archive_and_delete() {
    let (_dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.column_create("b1", "c2", "Two", None, 3).unwrap();
    store.board_create("b2", "Other", 3).unwrap();
    store
        .column_create("b2", "d1", "Other column", None, 3)
        .unwrap();

    for id in ["k1", "k2", "k3", "k4"] {
        store.card_create(&new_card(id, "b1", "c1")).unwrap();
    }
    assert_eq!(card_ids(&store, "b1"), ["k1", "k2", "k3", "k4"]);
    // Create at an index.
    let mut top = new_card("k0", "b1", "c1");
    top.to_index = Some(0);
    assert_eq!(store.card_create(&top).unwrap().position, 0);
    assert_eq!(card_ids(&store, "b1"), ["k0", "k1", "k2", "k3", "k4"]);

    // Move within the column: "position among the destination column's cards after removal".
    store.card_move("k0", "b1", "c1", 2, 10).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k1", "k2", "k0", "k3", "k4"]);
    store.card_move("k4", "b1", "c1", 0, 11).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k4", "k1", "k2", "k0", "k3"]);
    assert_dense(&store);

    // Move to another column of the same board: both columns renumber.
    let moved = store.card_move("k1", "b1", "c2", 99, 12).unwrap();
    assert_eq!((moved.column_id.as_str(), moved.position), ("c2", 0));
    store.card_move("k2", "b1", "c2", 0, 13).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k4", "k0", "k3", "k2", "k1"]);
    assert_dense(&store);

    // Move to another board: board and column change together.
    let moved = store.card_move("k3", "b2", "d1", 0, 14).unwrap();
    assert_eq!(
        (moved.board_id.as_str(), moved.column_id.as_str()),
        ("b2", "d1")
    );
    assert_eq!(card_ids(&store, "b2"), ["k3"]);
    assert_eq!(card_ids(&store, "b1"), ["k4", "k0", "k2", "k1"]);
    assert_dense(&store);

    // A column of another board is refused, and nothing moved.
    assert!(matches!(
        store.card_move("k4", "b1", "d1", 0, 15),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.card_move("k4", "b1", "missing", 0, 15),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.card_move("missing", "b1", "c1", 0, 15),
        Err(StoreError::NotFound(_))
    ));
    assert_eq!(card_ids(&store, "b1"), ["k4", "k0", "k2", "k1"]);

    // Archive closes the gap; delete too.
    store.card_archive("k0", 16).unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k4", "k2", "k1"]);
    assert_dense(&store);
    store.card_delete("k4").unwrap();
    assert_eq!(card_ids(&store, "b1"), ["k2", "k1"]);
    assert_dense(&store);
    // An archived card cannot be moved (it is "not found" for an operation needing an active one).
    assert!(matches!(
        store.card_move("k0", "b1", "c1", 0, 17),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn card_unarchive_goes_to_its_column_else_the_first_active_one() {
    let (_dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.column_create("b1", "c2", "Two", None, 3).unwrap();
    for id in ["k1", "k2"] {
        store.card_create(&new_card(id, "b1", "c1")).unwrap();
    }
    store.card_create(&new_card("k3", "b1", "c2")).unwrap();
    store.card_archive("k1", 10).unwrap();
    // Its own column is active: appended last there.
    let back = store.card_unarchive("k1", None, 11).unwrap();
    assert_eq!(
        (back.column_id.as_str(), back.position, back.archived_at),
        ("c1", 1, None)
    );
    assert_dense(&store);

    // Its column was archived meanwhile: the board's first active column.
    store.card_archive("k1", 12).unwrap();
    store.card_archive("k2", 12).unwrap();
    store.column_archive("c1", 13).unwrap();
    let back = store.card_unarchive("k1", None, 14).unwrap();
    assert_eq!((back.column_id.as_str(), back.position), ("c2", 1));
    assert_dense(&store);

    // An explicit target must be on the card's board and active.
    store.board_create("b2", "Other", 15).unwrap();
    store.column_create("b2", "d1", "D", None, 15).unwrap();
    assert!(matches!(
        store.card_unarchive("k2", Some("d1"), 16),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        store.card_unarchive("k2", Some("c1"), 16),
        Err(StoreError::NotFound(_))
    ));
    let back = store.card_unarchive("k2", Some("c2"), 16).unwrap();
    assert_eq!(back.position, 2);

    // No active column at all.
    store.card_archive("k3", 17).unwrap();
    store.card_archive("k1", 17).unwrap();
    store.card_archive("k2", 17).unwrap();
    store.column_archive("c2", 18).unwrap();
    assert!(matches!(
        store.card_unarchive("k1", None, 19),
        Err(StoreError::Invalid(_))
    ));
    // Unarchiving an active card is a no-op.
    store.column_unarchive("c1", 20).unwrap();
    let back = store.card_unarchive("k1", None, 21).unwrap();
    assert_eq!(back.column_id, "c1");
    assert_eq!(store.card_unarchive("k1", None, 22).unwrap(), back);
    assert_dense(&store);
}

#[test]
fn archiving_a_board_hides_its_cards_without_touching_their_own_archived_at() {
    let (_dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    store.card_create(&new_card("k2", "b1", "c1")).unwrap();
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
fn views_are_dense_and_reorderable() {
    let (_dir, mut store) = open_temp();
    let filter = CardFilter::default();
    for id in ["v1", "v2", "v3"] {
        store
            .view_create(id, id, &filter, ViewDisplay::List, 1)
            .unwrap();
    }
    let ids = |s: &Store| {
        s.views_list()
            .unwrap()
            .into_iter()
            .map(|v| v.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&store), ["v1", "v2", "v3"]);
    store.view_reorder("v3", 0, 2).unwrap();
    assert_eq!(ids(&store), ["v3", "v1", "v2"]);
    assert_dense(&store);
    store.view_delete("v1").unwrap();
    assert_eq!(ids(&store), ["v3", "v2"]);
    assert_dense(&store);
    assert!(matches!(
        store.view_delete("v1"),
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        store.view_reorder("v1", 0, 3),
        Err(StoreError::NotFound(_))
    ));
}

/// A long deterministic sequence of mixed operations; after every one the invariants hold:
/// dense positions, no ties, no foreign key violation, and no row lost or duplicated.
#[test]
fn random_operations_never_break_density() {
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
        for c in 0..3 {
            store
                .column_create(b, &format!("{b}c{c}"), "col", None, 0)
                .unwrap();
        }
    }
    let mut next_card = 0;
    for step in 0..400i64 {
        match rng.next(10) {
            0..=2 => {
                let b = boards[rng.next(3)];
                let col = format!("{b}c{}", rng.next(3));
                if store
                    .column_get(&col)
                    .unwrap()
                    .unwrap()
                    .archived_at
                    .is_some()
                {
                    continue;
                }
                let mut card = new_card(&format!("k{next_card}"), b, &col);
                next_card += 1;
                card.to_index = (rng.next(2) == 0).then(|| rng.next(6) as u32);
                store.card_create(&card).unwrap();
            }
            3..=5 => {
                let cards = store.cards_list(CardQuery::default()).unwrap();
                if cards.is_empty() {
                    continue;
                }
                let card = &cards[rng.next(cards.len())];
                let b = boards[rng.next(3)];
                let col = format!("{b}c{}", rng.next(3));
                match store.card_move(&card.id, b, &col, rng.next(7) as u32, step) {
                    Ok(_) | Err(StoreError::NotFound(_)) => {}
                    Err(e) => panic!("{e}"),
                }
            }
            6 => {
                let cards = store.cards_list(CardQuery::default()).unwrap();
                if !cards.is_empty() {
                    let id = cards[rng.next(cards.len())].id.clone();
                    store.card_archive(&id, step).unwrap();
                }
            }
            7 => {
                let cards = store
                    .cards_list(CardQuery {
                        board_id: None,
                        include_archived: true,
                    })
                    .unwrap();
                let archived: Vec<_> = cards.iter().filter(|c| c.archived_at.is_some()).collect();
                if !archived.is_empty() {
                    let id = archived[rng.next(archived.len())].id.clone();
                    match store.card_unarchive(&id, None, step) {
                        Ok(_) | Err(StoreError::Invalid(_)) => {}
                        Err(e) => panic!("{e}"),
                    }
                }
            }
            8 => {
                let b = boards[rng.next(3)];
                let col = format!("{b}c{}", rng.next(3));
                match store.column_reorder(&col, rng.next(4) as u32, step) {
                    Ok(_) | Err(StoreError::NotFound(_)) => {}
                    Err(e) => panic!("{e}"),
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
    }
}
