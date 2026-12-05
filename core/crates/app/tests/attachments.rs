//! Files attached to a card's draft prompt (`commands.md` section 4.13, issue #6): add from a
//! path or bytes, naming, limits, all-or-nothing, warnings, remove, preview, the state rule,
//! deletion, the clean-up at start-up and the events.

mod common;

use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;

fn code<T: std::fmt::Debug>(result: Result<T, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn invalid<T: std::fmt::Debug>(result: Result<T, CoreError>) -> (String, String) {
    let e = result.expect_err("expected an error");
    assert_eq!(e.code, ErrorCode::InvalidArgument, "{e:?}");
    match e.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => (field.clone(), reason.clone()),
        other => panic!("not a validation error: {other:?}"),
    }
}

fn limit<T: std::fmt::Debug>(result: Result<T, CoreError>, expected: ErrorCode) -> (u64, u64) {
    let e = result.expect_err("expected an error");
    assert_eq!(e.code, expected, "{e:?}");
    match e.details.as_deref() {
        Some(ErrorDetails::Limit { limit, actual }) => (*limit, *actual),
        other => panic!("not a limit error: {other:?}"),
    }
}

fn bytes(name: &str, content: &[u8]) -> AttachmentSource {
    AttachmentSource::Bytes {
        name: name.into(),
        data: STANDARD.encode(content),
    }
}

fn path(p: &Path) -> AttachmentSource {
    AttachmentSource::Path {
        path: p.to_string_lossy().into_owned(),
    }
}

fn names(list: &[CardAttachment]) -> Vec<&str> {
    list.iter().map(|a| a.name.as_str()).collect()
}

async fn add(
    h: &Harness,
    card_id: &str,
    files: Vec<AttachmentSource>,
) -> Result<Vec<CardAttachment>, CoreError> {
    h.core()
        .card_attachments_add(CardAttachmentsAddRequest {
            card_id: card_id.into(),
            files,
        })
        .await
}

fn folder(h: &Harness, card_id: &str) -> PathBuf {
    h.data.join("attachments").join(card_id)
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

async fn draft(h: &Harness) -> CardDetail {
    let (board, column) = h.board().await;
    h.card(&board, &column, "Card").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_is_copied_under_the_card_folder() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let src = h.work.join("spec.txt");
    std::fs::write(&src, "the spec").unwrap();
    let added = add(&h, &card.id, vec![path(&src)]).await.unwrap();
    assert_eq!(names(&added), ["spec.txt"]);
    let a = &added[0];
    assert_eq!(a.size_bytes, 8);
    assert_eq!(a.kind, AttachmentKind::Other);
    assert_eq!(a.warning, None);
    assert_eq!(
        PathBuf::from(&a.path),
        folder(&h, &card.id).join("spec.txt")
    );
    assert_eq!(std::fs::read_to_string(&a.path).unwrap(), "the spec");
    // The source is left alone.
    assert!(src.exists());
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(detail.attachments, added);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bytes_are_written_and_kinds_follow_the_extension() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let added = add(
        &h,
        &card.id,
        vec![
            bytes("Shot.PNG", b"\x89PNG"),
            bytes("doc.pdf", b"%PDF"),
            bytes("Makefile", b"all:"),
        ],
    )
    .await
    .unwrap();
    assert_eq!(names(&added), ["Shot.PNG", "doc.pdf", "Makefile"]);
    assert_eq!(
        added.iter().map(|a| a.kind).collect::<Vec<_>>(),
        [
            AttachmentKind::Image,
            AttachmentKind::Pdf,
            AttachmentKind::Other
        ]
    );
    assert_eq!(std::fs::read(&added[0].path).unwrap(), b"\x89PNG");
    assert_eq!(files_in(&folder(&h, &card.id)).len(), 3);
    h.finish().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_file_is_private_and_so_is_its_folder() {
    use std::os::unix::fs::PermissionsExt;
    let h = Harness::new().await;
    let card = draft(&h).await;
    let src = h.work.join("open.txt");
    std::fs::write(&src, "x").unwrap();
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o644)).unwrap();
    let added = add(&h, &card.id, vec![path(&src), bytes("b.txt", b"y")])
        .await
        .unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(Path::new(&added[0].path)), 0o600);
    assert_eq!(mode(Path::new(&added[1].path)), 0o600);
    assert_eq!(mode(&folder(&h, &card.id)), 0o700);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_clash_takes_a_number_ignoring_case_even_within_one_request() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let added = add(
        &h,
        &card.id,
        vec![
            bytes("spec.pdf", b"1"),
            bytes("SPEC.pdf", b"2"),
            bytes("Spec.PDF", b"3"),
            bytes("Makefile", b"4"),
            bytes("makefile", b"5"),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        names(&added),
        [
            "spec.pdf",
            "SPEC (2).pdf",
            "Spec (3).PDF",
            "Makefile",
            "makefile (2)"
        ]
    );
    // And against what the card already holds.
    let more = add(&h, &card.id, vec![bytes("spec.PDF", b"6")])
        .await
        .unwrap();
    assert_eq!(more.len(), 6);
    assert_eq!(more[5].name, "spec (4).PDF");
    assert_eq!(std::fs::read(&more[1].path).unwrap(), b"2");
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bad_name_is_invalid() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let long = "x".repeat(201);
    for bad in [
        "",
        ".",
        "..",
        ".env",
        "a/b",
        "a\u{0}b",
        "a\nb",
        long.as_str(),
    ] {
        let r = add(&h, &card.id, vec![bytes(bad, b"x")]).await;
        assert_eq!(invalid(r), ("name".into(), "invalidName".into()), "{bad:?}");
    }
    assert!(
        add(&h, &card.id, vec![bytes(&"x".repeat(200), b"x")])
            .await
            .is_ok()
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_that_is_not_an_absolute_file_is_refused() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    for bad in [
        PathBuf::from("relative.txt"),
        h.work.join("missing.txt"),
        h.work.clone(),
    ] {
        let r = add(&h, &card.id, vec![path(&bad)]).await;
        assert_eq!(invalid(r), ("path".into(), "notAFile".into()), "{bad:?}");
    }
    assert!(!folder(&h, &card.id).join("missing.txt").exists());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bytes_that_are_not_base64_are_refused() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let r = add(
        &h,
        &card.id,
        vec![AttachmentSource::Bytes {
            name: "a.txt".into(),
            data: "***not base64***".into(),
        }],
    )
    .await;
    assert_eq!(invalid(r), ("data".into(), "not base64".into()));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_card_and_an_empty_list_are_refused() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    assert_eq!(
        code(add(&h, "nope", vec![bytes("a.txt", b"x")]).await),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(add(&h, &card.id, vec![]).await),
        ErrorCode::InvalidArgument
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_over_20_mib_is_refused_with_the_limit() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let max = 20 * 1024 * 1024u64;
    let big = h.work.join("big.bin");
    // Sparse: no disk is used.
    std::fs::File::create(&big)
        .unwrap()
        .set_len(max + 1)
        .unwrap();
    let r = add(&h, &card.id, vec![path(&big)]).await;
    assert_eq!(limit(r, ErrorCode::AttachmentTooLarge), (max, max + 1));
    assert!(files_in(&folder(&h, &card.id)).is_empty());
    assert_eq!(
        h.core()
            .card_get(CardGetRequest {
                card_id: card.id.clone()
            })
            .await
            .unwrap()
            .summary
            .attachment_count,
        0
    );
    // Exactly the limit is accepted.
    let exact = h.work.join("exact.bin");
    std::fs::File::create(&exact).unwrap().set_len(max).unwrap();
    let added = add(&h, &card.id, vec![path(&exact)]).await.unwrap();
    assert_eq!(added[0].size_bytes, max);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_card_holds_at_most_20_attachments() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let files = |from: usize, to: usize| -> Vec<AttachmentSource> {
        (from..to)
            .map(|i| bytes(&format!("f{i}.txt"), b"x"))
            .collect()
    };
    assert_eq!(add(&h, &card.id, files(0, 19)).await.unwrap().len(), 19);
    // 19 + 2 = 21: nothing is added, not even the first.
    let r = add(&h, &card.id, files(19, 21)).await;
    assert_eq!(limit(r, ErrorCode::TooManyAttachments), (20, 21));
    assert_eq!(files_in(&folder(&h, &card.id)).len(), 19);
    assert_eq!(add(&h, &card.id, files(19, 20)).await.unwrap().len(), 20);
    let r = add(&h, &card.id, files(20, 21)).await;
    assert_eq!(limit(r, ErrorCode::TooManyAttachments), (20, 21));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_invalid_file_adds_nothing() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let r = add(
        &h,
        &card.id,
        vec![bytes("good.txt", b"x"), bytes(".hidden", b"y")],
    )
    .await;
    assert_eq!(invalid(r).1, "invalidName");
    let r = add(
        &h,
        &card.id,
        vec![bytes("good.txt", b"x"), path(&h.work.join("missing"))],
    )
    .await;
    assert_eq!(invalid(r).1, "notAFile");
    assert!(files_in(&folder(&h, &card.id)).is_empty());
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert!(detail.attachments.is_empty());
    assert_eq!(detail.summary.attachment_count, 0);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn warnings_flag_files_the_agent_cannot_read() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let mut late_nul = vec![b'a'; 256 * 1024 + 1];
    late_nul[8 * 1024] = 0;
    let added = add(
        &h,
        &card.id,
        vec![
            bytes("data.bin", b"PK\x03\x04\0\0"),
            bytes("big.txt", &vec![b'a'; 256 * 1024 + 1]),
            bytes("edge.txt", &vec![b'a'; 256 * 1024]),
            bytes("shot.png", b"\0\0\0"),
            bytes("late.txt", &late_nul),
            bytes("doc.pdf", b"%PDF\0"),
        ],
    )
    .await
    .unwrap();
    let w = |n: &str| added.iter().find(|a| a.name == n).unwrap().warning;
    assert_eq!(w("data.bin"), Some(AttachmentWarning::UnreadableFormat));
    assert_eq!(w("big.txt"), Some(AttachmentWarning::TextTooLarge));
    assert_eq!(w("edge.txt"), None);
    // Images and PDFs never warn.
    assert_eq!(w("shot.png"), None);
    assert_eq!(w("doc.pdf"), None);
    // Only the first 8 KiB is looked at: a NUL after it is not a sign of binary.
    assert_eq!(w("late.txt"), Some(AttachmentWarning::TextTooLarge));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_deletes_the_file_and_keeps_the_order() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let added = add(
        &h,
        &card.id,
        vec![
            bytes("a.txt", b"1"),
            bytes("b.txt", b"2"),
            bytes("c.txt", b"3"),
        ],
    )
    .await
    .unwrap();
    let left = h
        .core()
        .card_attachment_remove(CardAttachmentRemoveRequest {
            card_id: card.id.clone(),
            attachment_id: added[1].id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(names(&left), ["a.txt", "c.txt"]);
    assert!(!Path::new(&added[1].path).exists());
    assert_eq!(files_in(&folder(&h, &card.id)), ["a.txt", "c.txt"]);
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(names(&detail.attachments), ["a.txt", "c.txt"]);
    assert_eq!(detail.summary.attachment_count, 2);
    // A second removal of the same one, or one of another card, is not found.
    let r = h
        .core()
        .card_attachment_remove(CardAttachmentRemoveRequest {
            card_id: card.id.clone(),
            attachment_id: added[1].id.clone(),
        })
        .await;
    assert_eq!(code(r), ErrorCode::NotFound);
    // The name is free again.
    let again = add(&h, &card.id, vec![bytes("b.txt", b"4")]).await.unwrap();
    assert_eq!(names(&again), ["a.txt", "c.txt", "b.txt"]);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_preview_gives_the_bytes_and_the_mime_type_of_an_image() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let added = add(
        &h,
        &card.id,
        vec![
            bytes("a.png", b"\x89PNG"),
            bytes("b.JPG", b"jpg"),
            bytes("c.webp", b"w"),
            bytes("d.gif", b"g"),
            bytes("e.txt", b"t"),
        ],
    )
    .await
    .unwrap();
    let preview = |i: usize| {
        h.core()
            .card_attachment_preview(CardAttachmentPreviewRequest {
                card_id: card.id.clone(),
                attachment_id: added[i].id.clone(),
            })
    };
    let p = preview(0).await.unwrap();
    assert_eq!(p.mime_type, "image/png");
    assert_eq!(STANDARD.decode(&p.data).unwrap(), b"\x89PNG");
    assert_eq!(preview(1).await.unwrap().mime_type, "image/jpeg");
    assert_eq!(preview(2).await.unwrap().mime_type, "image/webp");
    assert_eq!(preview(3).await.unwrap().mime_type, "image/gif");
    assert_eq!(
        invalid(preview(4).await),
        ("attachmentId".into(), "notAnImage".into())
    );
    let r = h
        .core()
        .card_attachment_preview(CardAttachmentPreviewRequest {
            card_id: card.id.clone(),
            attachment_id: "nope".into(),
        })
        .await;
    assert_eq!(code(r), ErrorCode::NotFound);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attachments_cannot_change_while_a_session_is_live() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let added = add(&h, &card.id, vec![bytes("a.txt", b"1")]).await.unwrap();
    h.start(&card.id).await;
    assert_eq!(
        code(add(&h, &card.id, vec![bytes("b.txt", b"2")]).await),
        ErrorCode::InvalidState
    );
    let r = h
        .core()
        .card_attachment_remove(CardAttachmentRemoveRequest {
            card_id: card.id.clone(),
            attachment_id: added[0].id.clone(),
        })
        .await;
    assert_eq!(code(r), ErrorCode::InvalidState);
    assert!(Path::new(&added[0].path).exists());
    assert_eq!(files_in(&folder(&h, &card.id)), ["a.txt"]);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_the_card_removes_its_folder() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    let other = {
        let (board, column) = h.board().await;
        h.card(&board, &column, "Other").await
    };
    add(&h, &card.id, vec![bytes("a.txt", b"1")]).await.unwrap();
    add(&h, &other.id, vec![bytes("b.txt", b"2")])
        .await
        .unwrap();
    assert!(folder(&h, &card.id).is_dir());
    h.core()
        .card_delete(CardDeleteRequest {
            card_id: card.id.clone(),
            confirmed: true,
        })
        .await
        .unwrap();
    assert!(!folder(&h, &card.id).exists());
    assert!(folder(&h, &other.id).join("b.txt").exists());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_next_open_removes_orphan_folders_and_stray_files() {
    let mut h = Harness::new().await;
    let card = draft(&h).await;
    add(&h, &card.id, vec![bytes("kept.txt", b"1")])
        .await
        .unwrap();
    let root = h.data.join("attachments");
    let orphan = root.join("deleted-card");
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(orphan.join("x.txt"), "x").unwrap();
    std::fs::write(folder(&h, &card.id).join("stray.txt"), "s").unwrap();
    std::fs::write(root.join("loose.txt"), "l").unwrap();
    h.crash_and_reopen().await;
    assert!(!orphan.exists());
    assert!(!root.join("loose.txt").exists());
    assert_eq!(files_in(&folder(&h, &card.id)), ["kept.txt"]);
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(names(&detail.attachments), ["kept.txt"]);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_summary_counts_the_attachments() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "Card").await;
    assert_eq!(card.summary.attachment_count, 0);
    add(
        &h,
        &card.id,
        vec![bytes("a.txt", b"1"), bytes("b.txt", b"2")],
    )
    .await
    .unwrap();
    let list = h
        .core()
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    let found = list.cards.iter().find(|c| c.id == card.id).unwrap();
    assert_eq!(found.attachment_count, 2);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn add_and_remove_emit_a_card_upsert() {
    let h = Harness::new().await;
    let card = draft(&h).await;
    h.events.clear();
    let added = add(&h, &card.id, vec![bytes("a.txt", b"1")]).await.unwrap();
    let is_upsert = |e: &CoreEvent| {
        matches!(e, CoreEvent::DataChanged(d) if d.changes.iter().any(|c| {
            c.entity == DataEntity::Card
                && c.op == DataChangeOp::Upsert
                && c.ids == [card.id.clone()]
        }))
    };
    h.events.wait_for(is_upsert).await;
    h.events.clear();
    h.core()
        .card_attachment_remove(CardAttachmentRemoveRequest {
            card_id: card.id.clone(),
            attachment_id: added[0].id.clone(),
        })
        .await
        .unwrap();
    h.events.wait_for(is_upsert).await;
    h.finish().await;
}
