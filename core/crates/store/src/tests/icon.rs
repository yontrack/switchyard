//! The space icon (migration 0009).

use super::*;

#[test]
fn a_board_starts_with_a_derived_icon_and_keeps_a_custom_one_until_cleared() {
    let (_dir, mut store) = open_temp();
    store.board_create("b1", "B", 1).unwrap();
    let board = store.board_get("b1").unwrap().unwrap();
    assert_eq!((board.icon_text, board.icon_color), (None, None));
    let board = store
        .board_set_icon("b1", Some("Sy"), Some("#1f6feb"), 2)
        .unwrap();
    assert_eq!(board.icon_text.as_deref(), Some("Sy"));
    assert_eq!(board.icon_color.as_deref(), Some("#1f6feb"));
    assert_eq!(board.updated_at, 2);
    let board = store
        .board_set_icon("b1", None, Some("#1f6feb"), 3)
        .unwrap();
    assert_eq!(board.icon_text, None);
    assert_eq!(board.icon_color.as_deref(), Some("#1f6feb"));
    assert!(store.board_set_icon("nope", None, None, 4).is_err());
}

#[test]
fn the_schema_refuses_a_long_text_or_a_malformed_colour() {
    let (_dir, mut store) = open_temp();
    store.board_create("b1", "B", 1).unwrap();
    assert!(store.board_set_icon("b1", Some("abc"), None, 2).is_err());
    assert!(
        store
            .board_set_icon("b1", None, Some("#ABCDEF"), 2)
            .is_err()
    );
    assert!(store.board_set_icon("b1", None, Some("red"), 2).is_err());
    // Two characters, not two bytes.
    assert!(store.board_set_icon("b1", Some("Éé"), None, 2).is_ok());
}
