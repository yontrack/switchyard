//! Cards imported from GitHub issues (`schema.md` section 3b): the batch import, the unique
//! index, the template history and the board's last import column.

use switchyard_model::{CardIssue, CardPatch};

use super::*;
use crate::{
    CardQuery, ImportedIssue, IssueImport, NewBoardRepository, StoreError,
    issues::ISSUE_TEMPLATES_KEY,
};

fn repo(id: &str, path: &str) -> NewBoardRepository {
    NewBoardRepository {
        id: id.into(),
        path: path.into(),
        display_name: None,
        base_ref: None,
        branch_prefix: "sy/".into(),
        primary: false,
    }
}

/// Board `b` with columns `c` and `c2` and repositories `r1` (primary) and `r2`; board `b2`
/// with column `d` and repository `x1`.
fn setup() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b", "c");
    store.column_create("b", "c2", "Second", None, 3).unwrap();
    let mut primary = repo("r1", "/a");
    primary.primary = true;
    store.board_repository_add("b", &primary, 4).unwrap();
    store
        .board_repository_add("b", &repo("r2", "/b"), 4)
        .unwrap();
    board_with_column(&mut store, "b2", "d");
    store
        .board_repository_add("b2", &repo("x1", "/a"), 4)
        .unwrap();
    (dir, store)
}

fn issue(repo: &str, number: u64) -> CardIssue {
    CardIssue {
        repo: repo.into(),
        number,
        url: format!("https://github.com/{repo}/issues/{number}"),
    }
}

fn item(id: &str, repo: &str, number: u64) -> ImportedIssue {
    let mut card = new_card(id, "ignored", "ignored");
    card.title = format!("#{number} title");
    card.to_index = Some(0);
    ImportedIssue {
        card,
        issue: issue(repo, number),
    }
}

fn import(column: &str, items: Vec<ImportedIssue>, template: &str) -> IssueImport {
    IssueImport {
        board_id: "b".into(),
        column_id: column.into(),
        repository_id: "r2".into(),
        cards: items,
        template: template.into(),
        now: 50,
    }
}

fn templates_row(store: &Store) -> Option<String> {
    store
        .conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = ?1",
            rusqlite::params![ISSUE_TEMPLATES_KEY],
            |r| r.get(0),
        )
        .ok()
}

#[test]
fn import_appends_cards_in_order_with_their_issue_and_only_the_source_repository() {
    let (_dir, mut store) = setup();
    store.card_create(&new_card("k0", "b", "c")).unwrap();
    let outcome = store
        .issues_import(&import(
            "c",
            vec![item("k1", "o/r", 7), item("k2", "o/r", 3)],
            "T",
        ))
        .unwrap();
    assert!(outcome.skipped.is_empty());
    let ids: Vec<&str> = outcome.created.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["k1", "k2"]);
    // At the bottom, in request order, whatever `to_index` said.
    let positions: Vec<u32> = outcome.created.iter().map(|c| c.position).collect();
    assert_eq!(positions, [1, 2]);
    let k1 = store.card_get("k1").unwrap().unwrap();
    assert_eq!(k1.issue, Some(issue("o/r", 7)));
    assert_eq!(k1.board_id, "b");
    assert_eq!(k1.column_id, "c");
    assert!(k1.uses_board_repositories);
    assert_eq!(store.card_repository_ids("k1").unwrap(), ["r2"]);
    // A card created by hand has none.
    assert_eq!(store.card_get("k0").unwrap().unwrap().issue, None);
    assert_dense(&store);
}

#[test]
fn issues_already_on_the_board_are_skipped_archived_included_case_insensitively() {
    let (_dir, mut store) = setup();
    store
        .issues_import(&import("c", vec![item("k1", "Owner/Repo", 1)], "T"))
        .unwrap();
    store
        .issues_import(&import("c", vec![item("k2", "owner/repo", 2)], "T"))
        .unwrap();
    store.card_archive("k2", 60).unwrap();
    let outcome = store
        .issues_import(&import(
            "c",
            vec![
                item("k3", "OWNER/REPO", 1),  // on the board
                item("k4", "owner/repo", 2),  // on the board, archived
                item("k5", "owner/repo", 9),  // new
                item("k6", "owner/repo", 9),  // listed twice
                item("k7", "owner/other", 1), // another repository
            ],
            "T",
        ))
        .unwrap();
    assert_eq!(outcome.skipped, [1, 2, 9]);
    let ids: Vec<&str> = outcome.created.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["k5", "k7"]);
    assert!(store.board_has_issue("b", "OWNER/repo", 1).unwrap());
    assert!(store.board_has_issue("b", "owner/repo", 2).unwrap());
    assert!(!store.board_has_issue("b", "owner/repo", 3).unwrap());
    assert!(!store.board_has_issue("b2", "owner/repo", 1).unwrap());
    let numbers = store.board_issue_numbers("b", "OWNER/Repo").unwrap();
    let mut numbers: Vec<u64> = numbers.into_iter().collect();
    numbers.sort_unstable();
    assert_eq!(numbers, [1, 2, 9]);
}

#[test]
fn the_same_issue_may_be_on_another_board_and_a_deleted_card_frees_it() {
    let (_dir, mut store) = setup();
    store
        .issues_import(&import("c", vec![item("k1", "o/r", 1)], "T"))
        .unwrap();
    let other = IssueImport {
        board_id: "b2".into(),
        column_id: "d".into(),
        repository_id: "x1".into(),
        cards: vec![item("k2", "o/r", 1)],
        template: "T".into(),
        now: 51,
    };
    assert_eq!(store.issues_import(&other).unwrap().created.len(), 1);
    store.card_delete("k1").unwrap();
    assert!(!store.board_has_issue("b", "o/r", 1).unwrap());
    let again = store
        .issues_import(&import("c", vec![item("k3", "o/r", 1)], "T"))
        .unwrap();
    assert_eq!(again.created.len(), 1);
}

#[test]
fn the_unique_index_covers_archived_cards_and_the_case_of_the_repository() {
    let (_dir, mut store) = setup();
    store
        .issues_import(&import("c", vec![item("k1", "o/r", 1)], "T"))
        .unwrap();
    store.card_archive("k1", 60).unwrap();
    store.card_create(&new_card("k2", "b", "c")).unwrap();
    let write = |store: &Store, repo: &str, number: i64| {
        store.conn.execute(
            "UPDATE cards SET issue_repo = ?1, issue_number = ?2, issue_url = 'https://x' \
             WHERE id = 'k2'",
            rusqlite::params![repo, number],
        )
    };
    assert!(write(&store, "O/R", 1).is_err(), "same issue, other case");
    assert!(write(&store, "o/r", 0).is_err(), "number must be positive");
    assert!(write(&store, "o/r", 2).is_ok());
}

#[test]
fn moving_a_card_to_a_board_that_has_its_issue_is_refused_by_the_index() {
    let (_dir, mut store) = setup();
    store
        .issues_import(&import("c", vec![item("k1", "o/r", 1)], "T"))
        .unwrap();
    let other = IssueImport {
        board_id: "b2".into(),
        column_id: "d".into(),
        repository_id: "x1".into(),
        cards: vec![item("k2", "O/R", 1)],
        template: "T".into(),
        now: 51,
    };
    store.issues_import(&other).unwrap();
    assert!(matches!(
        store.card_move("k1", "b2", "d", 0, 70),
        Err(StoreError::Constraint(_))
    ));
    // Nothing moved.
    assert_eq!(store.card_get("k1").unwrap().unwrap().board_id, "b");
    // Within its board, and to a board without the issue, it moves and keeps its issue.
    store.card_move("k1", "b", "c2", 0, 71).unwrap();
    store.card_delete("k2").unwrap();
    let moved = store.card_move("k1", "b2", "d", 0, 72).unwrap();
    assert_eq!(moved.issue, Some(issue("o/r", 1)));
    assert_dense(&store);
}

#[test]
fn the_issue_survives_title_edits_archive_and_unarchive() {
    let (_dir, mut store) = setup();
    store
        .issues_import(&import("c", vec![item("k1", "o/r", 4)], "T"))
        .unwrap();
    let patch = CardPatch {
        title: Some("Renamed".into()),
        ..Default::default()
    };
    store.card_apply_patch("k1", &patch, 80).unwrap();
    store.card_archive("k1", 81).unwrap();
    let card = store.card_unarchive("k1", None, 82).unwrap();
    assert_eq!(card.title, "Renamed");
    assert_eq!(card.issue, Some(issue("o/r", 4)));
    let listed = store
        .cards_list(CardQuery {
            board_id: Some("b"),
            include_archived: false,
        })
        .unwrap();
    assert_eq!(listed[0].issue, Some(issue("o/r", 4)));
}

#[test]
fn template_history_is_distinct_most_recent_first_and_capped_at_20() {
    let (_dir, mut store) = setup();
    assert!(store.issue_templates().unwrap().is_empty());
    let mut number = 0;
    let mut use_template = |store: &mut Store, t: &str| {
        number += 1;
        store
            .issues_import(&import(
                "c",
                vec![item(&format!("k{number}"), "o/r", number)],
                t,
            ))
            .unwrap();
    };
    use_template(&mut store, "A");
    use_template(&mut store, "B");
    use_template(&mut store, "A");
    assert_eq!(store.issue_templates().unwrap(), ["A", "B"]);
    // Compared exactly: a different case or spacing is another template.
    use_template(&mut store, "a ");
    assert_eq!(store.issue_templates().unwrap(), ["a ", "A", "B"]);
    for i in 0..25 {
        use_template(&mut store, &format!("T{i}"));
    }
    let templates = store.issue_templates().unwrap();
    assert_eq!(templates.len(), 20);
    assert_eq!(templates[0], "T24");
    assert_eq!(templates[19], "T5");
    // The key is not a `Settings` field: `settings_get` ignores it.
    assert_eq!(
        store.settings_get().unwrap(),
        switchyard_model::Settings::default()
    );
    // A corrupt history starts again instead of failing the import.
    store
        .conn
        .execute(
            "UPDATE settings SET value_json = 'not json' WHERE key = ?1",
            rusqlite::params![ISSUE_TEMPLATES_KEY],
        )
        .unwrap();
    assert!(store.issue_templates().unwrap().is_empty());
    use_template(&mut store, "Z");
    assert_eq!(store.issue_templates().unwrap(), ["Z"]);
}

#[test]
fn an_import_that_skips_everything_still_records_the_template_and_the_column() {
    let (_dir, mut store) = setup();
    store
        .issues_import(&import("c", vec![item("k1", "o/r", 1)], "A"))
        .unwrap();
    let outcome = store
        .issues_import(&import("c2", vec![item("k2", "o/r", 1)], "B"))
        .unwrap();
    assert!(outcome.created.is_empty());
    assert_eq!(outcome.skipped, [1]);
    assert_eq!(store.issue_templates().unwrap(), ["B", "A"]);
    assert_eq!(store.import_column("b").unwrap().as_deref(), Some("c2"));
}

#[test]
fn the_import_column_falls_back_to_the_first_active_column() {
    let (_dir, mut store) = setup();
    // Never imported: the first active column.
    assert_eq!(store.import_column("b").unwrap().as_deref(), Some("c"));
    store
        .issues_import(&import("c2", vec![item("k1", "o/r", 1)], "A"))
        .unwrap();
    assert_eq!(store.import_column("b").unwrap().as_deref(), Some("c2"));
    // Archived: ignored on read.
    store.card_archive("k1", 90).unwrap();
    store.column_archive("c2", 91).unwrap();
    assert_eq!(store.import_column("b").unwrap().as_deref(), Some("c"));
    // No active column at all.
    store.column_archive("c", 92).unwrap();
    assert_eq!(store.import_column("b").unwrap(), None);
    assert_eq!(store.import_column("nope").unwrap(), None);
}

#[test]
fn a_failed_import_writes_nothing() {
    let (_dir, mut store) = setup();
    // A repository of another board.
    let mut bad = import("c", vec![item("k1", "o/r", 1)], "A");
    bad.repository_id = "x1".into();
    assert!(matches!(
        store.issues_import(&bad),
        Err(StoreError::NotFound("repository"))
    ));
    // A column of another board.
    let bad = import("d", vec![item("k2", "o/r", 1)], "A");
    assert!(matches!(
        store.issues_import(&bad),
        Err(StoreError::Invalid(_))
    ));
    assert_eq!(store.card_get("k1").unwrap(), None);
    assert_eq!(store.card_get("k2").unwrap(), None);
    assert!(store.issue_templates().unwrap().is_empty());
    assert_eq!(templates_row(&store), None);
    assert!(!store.board_has_issue("b", "o/r", 1).unwrap());
}
