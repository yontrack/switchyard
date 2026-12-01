//! Card attachments (`schema.md` section 3c): the rows, their order, the unique name and the
//! cascade.

use rusqlite::params;
use switchyard_model::{AttachmentKind, AttachmentWarning};

use super::*;
use crate::{NewAttachment, StoreError};

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    store.card_create(&new_card("k1", "b1", "c1")).unwrap();
    store.card_create(&new_card("k2", "b1", "c1")).unwrap();
    (dir, store)
}

fn item(id: &str, name: &str) -> NewAttachment {
    NewAttachment {
        id: id.into(),
        name: name.into(),
        size_bytes: 10,
        kind: AttachmentKind::Other,
        warning: None,
    }
}

fn names(rows: &[crate::AttachmentRow]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn rows_are_appended_in_order_with_dense_positions() {
    let (_dir, mut store) = seeded();
    let rows = store
        .attachments_add("k1", &[item("a1", "a.txt"), item("a2", "b.txt")], 5_000)
        .unwrap();
    assert_eq!(names(&rows), ["a.txt", "b.txt"]);
    assert_eq!(rows.iter().map(|r| r.position).collect::<Vec<_>>(), [0, 1]);
    let rows = store
        .attachments_add("k1", &[item("a3", "c.txt")], 6_000)
        .unwrap();
    assert_eq!(names(&rows), ["a.txt", "b.txt", "c.txt"]);
    assert_eq!(rows[2].position, 2);
    assert_eq!(rows[2].created_at, 6_000);
    // The other card has none, and the summary count follows.
    assert!(store.attachments_list("k2").unwrap().is_empty());
    assert_eq!(store.card_get("k1").unwrap().unwrap().attachment_count, 3);
    assert_eq!(store.card_get("k2").unwrap().unwrap().attachment_count, 0);
    assert_eq!(store.card_get("k1").unwrap().unwrap().updated_at, 6_000);
}

#[test]
fn kind_warning_and_size_round_trip() {
    let (_dir, mut store) = seeded();
    let mut pdf = item("a1", "spec.pdf");
    pdf.kind = AttachmentKind::Pdf;
    pdf.size_bytes = 20 * 1024 * 1024;
    let mut bin = item("a2", "photo.heic");
    bin.warning = Some(AttachmentWarning::UnreadableFormat);
    let mut big = item("a3", "log.txt");
    big.warning = Some(AttachmentWarning::TextTooLarge);
    big.size_bytes = 0;
    let rows = store.attachments_add("k1", &[pdf, bin, big], 1).unwrap();
    assert_eq!(rows[0].kind, AttachmentKind::Pdf);
    assert_eq!(rows[0].size_bytes, 20 * 1024 * 1024);
    assert_eq!(rows[1].warning, Some(AttachmentWarning::UnreadableFormat));
    assert_eq!(rows[2].warning, Some(AttachmentWarning::TextTooLarge));
    assert_eq!(rows[2].size_bytes, 0);
    assert_eq!(store.attachment_get("k1", "a2").unwrap().unwrap(), rows[1]);
}

#[test]
fn a_name_is_unique_on_a_card_ignoring_case_and_nothing_is_kept_on_failure() {
    let (_dir, mut store) = seeded();
    store
        .attachments_add("k1", &[item("a1", "Spec.pdf")], 1)
        .unwrap();
    // The second item clashes: the first of the same call is rolled back with it.
    let result = store.attachments_add("k1", &[item("a2", "new.txt"), item("a3", "spec.PDF")], 2);
    assert!(matches!(result, Err(StoreError::Constraint(_))));
    assert_eq!(
        names(&store.attachments_list("k1").unwrap()),
        ["Spec.pdf"],
        "all or nothing"
    );
    // Another card may use the name.
    store
        .attachments_add("k2", &[item("a4", "spec.pdf")], 3)
        .unwrap();
}

#[test]
fn the_database_refuses_an_oversized_or_unknown_row() {
    let (_dir, mut store) = seeded();
    let mut too_big = item("a1", "big.bin");
    too_big.size_bytes = 20 * 1024 * 1024 + 1;
    assert!(matches!(
        store.attachments_add("k1", &[too_big], 1),
        Err(StoreError::Constraint(_))
    ));
    let long = item("a2", &"x".repeat(201));
    assert!(matches!(
        store.attachments_add("k1", &[long], 1),
        Err(StoreError::Constraint(_))
    ));
    assert!(matches!(
        store.attachments_add("k1", &[item("a3", "")], 1),
        Err(StoreError::Constraint(_))
    ));
    let bad_kind = store.conn.execute(
        "INSERT INTO card_attachments (id, card_id, position, name, size_bytes, kind, created_at) \
         VALUES ('x', 'k1', 0, 'n', 1, 'video', 0)",
        [],
    );
    assert!(bad_kind.is_err());
    let bad_warning = store.conn.execute(
        "INSERT INTO card_attachments (id, card_id, position, name, size_bytes, kind, warning, created_at) \
         VALUES ('x', 'k1', 0, 'n', 1, 'other', 'huge', 0)",
        [],
    );
    assert!(bad_warning.is_err());
    assert!(store.attachments_list("k1").unwrap().is_empty());
}

#[test]
fn an_unknown_card_is_not_found() {
    let (_dir, mut store) = seeded();
    assert!(matches!(
        store.attachments_add("nope", &[item("a1", "a.txt")], 1),
        Err(StoreError::NotFound("card"))
    ));
    assert!(matches!(
        store.attachment_remove("nope", "a1", 1),
        Err(StoreError::NotFound("card"))
    ));
}

#[test]
fn removing_renumbers_the_remaining_positions() {
    let (_dir, mut store) = seeded();
    store
        .attachments_add(
            "k1",
            &[item("a1", "a"), item("a2", "b"), item("a3", "c")],
            1,
        )
        .unwrap();
    let (removed, rest) = store.attachment_remove("k1", "a2", 9).unwrap();
    assert_eq!(removed.name, "b");
    assert_eq!(names(&rest), ["a", "c"]);
    assert_eq!(rest.iter().map(|r| r.position).collect::<Vec<_>>(), [0, 1]);
    // A later add continues after the last one.
    let rows = store.attachments_add("k1", &[item("a4", "d")], 10).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.position).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    // The name is free again after its removal.
    store.attachments_add("k1", &[item("a5", "b")], 11).unwrap();
}

#[test]
fn removing_an_attachment_of_another_card_is_not_found() {
    let (_dir, mut store) = seeded();
    store
        .attachments_add("k1", &[item("a1", "a.txt")], 1)
        .unwrap();
    assert!(matches!(
        store.attachment_remove("k2", "a1", 2),
        Err(StoreError::NotFound("attachment"))
    ));
    assert!(matches!(
        store.attachment_remove("k1", "missing", 2),
        Err(StoreError::NotFound("attachment"))
    ));
    assert_eq!(store.attachment_get("k2", "a1").unwrap(), None);
    assert_eq!(store.attachments_list("k1").unwrap().len(), 1);
}

#[test]
fn deleting_the_card_deletes_its_rows() {
    let (_dir, mut store) = seeded();
    store
        .attachments_add("k1", &[item("a1", "a.txt")], 1)
        .unwrap();
    store.card_delete("k1").unwrap();
    let left: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM card_attachments", params![], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
}

#[test]
fn archiving_the_card_keeps_its_attachments() {
    let (_dir, mut store) = seeded();
    store
        .attachments_add("k1", &[item("a1", "a.txt")], 1)
        .unwrap();
    store.card_archive("k1", 2).unwrap();
    assert_eq!(store.attachments_list("k1").unwrap().len(), 1);
}

#[test]
fn all_names_lists_every_card_and_name() {
    let (_dir, mut store) = seeded();
    assert!(store.attachments_all_names().unwrap().is_empty());
    store
        .attachments_add("k1", &[item("a1", "a.txt"), item("a2", "b.txt")], 1)
        .unwrap();
    store
        .attachments_add("k2", &[item("a3", "a.txt")], 2)
        .unwrap();
    let mut all = store.attachments_all_names().unwrap();
    all.sort();
    assert_eq!(
        all,
        [
            ("k1".to_string(), "a.txt".to_string()),
            ("k1".to_string(), "b.txt".to_string()),
            ("k2".to_string(), "a.txt".to_string()),
        ]
    );
    store.attachment_remove("k1", "a1", 3).unwrap();
    assert_eq!(store.attachments_all_names().unwrap().len(), 2);
}
