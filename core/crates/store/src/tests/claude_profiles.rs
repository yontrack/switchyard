//! Claude profiles, the board reference and the recorded session directory (migration 0005).

use super::*;
use crate::ClaudeProfileError;

#[test]
fn profiles_are_listed_by_name_ignoring_case_and_names_are_unique_ignoring_case() {
    let (_dir, mut store) = open_temp();
    store.claude_profile_create("p1", "work", "/w", 1).unwrap();
    store.claude_profile_create("p2", "Alpha", "/a", 2).unwrap();
    let names: Vec<String> = store
        .claude_profiles_list()
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["Alpha", "work"]);
    assert!(matches!(
        store.claude_profile_create("p3", "WORK", "/x", 3),
        Err(ClaudeProfileError::DuplicateName)
    ));
    assert!(matches!(
        store.claude_profile_update("p2", Some("Work"), None, 4),
        Err(ClaudeProfileError::DuplicateName)
    ));
    let updated = store
        .claude_profile_update("p2", None, Some("/b"), 5)
        .unwrap();
    assert_eq!(
        (updated.name.as_str(), updated.config_dir.as_str()),
        ("Alpha", "/b")
    );
    assert_eq!((updated.created_at, updated.updated_at), (2, 5));
    assert_eq!(store.claude_profile_by_dir("/w").unwrap().unwrap().id, "p1");
}

#[test]
fn a_board_names_a_profile_and_archived_boards_count() {
    let (_dir, mut store) = open_temp();
    store.claude_profile_create("p1", "work", "/w", 1).unwrap();
    store.board_create("b1", "B", 1).unwrap();
    assert!(
        store
            .board_get("b1")
            .unwrap()
            .unwrap()
            .claude_profile_id
            .is_none()
    );
    assert!(!store.claude_profile_used_by_board("p1").unwrap());
    let board = store.board_set_claude_profile("b1", Some("p1"), 2).unwrap();
    assert_eq!(board.claude_profile_id.as_deref(), Some("p1"));
    store.board_archive("b1", 3).unwrap();
    assert!(store.claude_profile_used_by_board("p1").unwrap());
    store.board_set_claude_profile("b1", None, 4).unwrap();
    assert!(!store.claude_profile_used_by_board("p1").unwrap());
    store.claude_profile_delete("p1").unwrap();
    assert!(store.claude_profile_delete("p1").is_err());
}
