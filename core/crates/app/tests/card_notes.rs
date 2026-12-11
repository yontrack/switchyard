//! Notes on a card (issue #32, `commands.md` section 4.17): the commands, their errors, the
//! events, the count on the summary, and what archive, move and delete do with them. A real
//! `AppCore` with the scripted adapter.

mod common;

use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;

fn create(card: &str, body: &str) -> CardNoteCreateRequest {
    CardNoteCreateRequest {
        card_id: card.into(),
        body: body.into(),
    }
}

fn update(note: &str, body: &str) -> CardNoteUpdateRequest {
    CardNoteUpdateRequest {
        note_id: note.into(),
        body: body.into(),
    }
}

async fn list(h: &Harness, card: &str) -> Result<Vec<CardNote>, CoreError> {
    h.core()
        .card_notes_list(CardNotesListRequest {
            card_id: card.into(),
        })
        .await
}

/// The `sy:data-changed` events since the last clear, as one list of changes per event.
async fn events(h: &Harness) -> Vec<Vec<DataChange>> {
    h.events
        .wait_for(|e| matches!(e, CoreEvent::DataChanged(_)))
        .await;
    h.events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::DataChanged(d) => Some(d.changes),
            _ => None,
        })
        .collect()
}

fn validation(e: &CoreError) -> (String, String) {
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    match e.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => (field.clone(), reason.clone()),
        other => panic!("expected validation details, got {other:?}"),
    }
}

async fn note_count(h: &Harness, card: &str) -> u32 {
    h.core()
        .card_get(CardGetRequest {
            card_id: card.into(),
        })
        .await
        .unwrap()
        .summary
        .note_count
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_are_created_listed_newest_first_edited_and_deleted() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    assert!(list(&h, &card.id).await.unwrap().is_empty());
    assert_eq!(note_count(&h, &card.id).await, 0);

    let first = core
        .card_note_create(create(&card.id, "  first\n"))
        .await
        .unwrap();
    assert_eq!(first.body, "  first\n", "stored as typed");
    assert_eq!(first.created_at, first.updated_at);
    let second = core
        .card_note_create(create(&card.id, "second"))
        .await
        .unwrap();
    let ids: Vec<_> = list(&h, &card.id)
        .await
        .unwrap()
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, [second.id.clone(), first.id.clone()]);
    assert_eq!(note_count(&h, &card.id).await, 2);

    let same = core
        .card_note_update(update(&first.id, "  first\n"))
        .await
        .unwrap();
    assert_eq!(same, first, "an identical body changes nothing");
    let edited = core
        .card_note_update(update(&first.id, "first v2"))
        .await
        .unwrap();
    assert_eq!(edited.body, "first v2");
    assert_eq!(edited.created_at, first.created_at);
    assert!(edited.updated_at >= edited.created_at);
    // Editing does not move it.
    let ids: Vec<_> = list(&h, &card.id)
        .await
        .unwrap()
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, [second.id.clone(), first.id.clone()]);

    core.card_note_delete(CardNoteDeleteRequest {
        note_id: second.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(note_count(&h, &card.id).await, 1);
    let gone = core
        .card_note_delete(CardNoteDeleteRequest {
            note_id: second.id.clone(),
        })
        .await
        .unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn bodies_are_validated_and_errors_never_carry_them() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    let note = core
        .card_note_create(create(&card.id, "keep"))
        .await
        .unwrap();

    for body in ["", "   \n\t "] {
        let e = core
            .card_note_create(create(&card.id, body))
            .await
            .unwrap_err();
        assert_eq!(validation(&e), ("body".into(), "empty".into()));
        let e = core
            .card_note_update(update(&note.id, body))
            .await
            .unwrap_err();
        assert_eq!(validation(&e), ("body".into(), "empty".into()));
    }
    let limit = "x".repeat(65_536);
    core.card_note_create(create(&card.id, &limit))
        .await
        .unwrap();
    let secret = format!("secret-{}", "y".repeat(65_536));
    let e = core
        .card_note_create(create(&card.id, &secret))
        .await
        .unwrap_err();
    assert_eq!(validation(&e), ("body".into(), "tooLong".into()));
    assert!(!format!("{e:?} {e}").contains("secret-"));
    let e = core
        .card_note_update(update(&note.id, &secret))
        .await
        .unwrap_err();
    assert_eq!(validation(&e), ("body".into(), "tooLong".into()));
    // The limit is in bytes.
    let wide = "é".repeat(32_769);
    let e = core
        .card_note_create(create(&card.id, &wide))
        .await
        .unwrap_err();
    assert_eq!(validation(&e), ("body".into(), "tooLong".into()));
    // Nothing changed.
    let kept = list(&h, &card.id).await.unwrap();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().any(|n| n.body == "keep"));
    // Debug output of the requests never prints a body.
    assert!(!format!("{:?}", create(&card.id, "private words")).contains("private"));
    assert!(!format!("{:?}", update(&note.id, "private words")).contains("private"));
    assert!(!format!("{note:?}").contains("keep"));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_cards_and_notes_are_not_found() {
    let h = Harness::new().await;
    let core = h.core();
    assert_eq!(
        list(&h, "nope").await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        core.card_note_create(create("nope", "x"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        core.card_note_update(update("nope", "x"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        core.card_note_delete(CardNoteDeleteRequest {
            note_id: "nope".into()
        })
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn create_and_delete_emit_card_and_card_notes_and_update_only_card_notes() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    let on_card = |c: &DataChange, entity: DataEntity| {
        c.entity == entity && c.ids == [card.id.clone()] && c.op == DataChangeOp::Upsert
    };

    h.events.clear();
    let note = core.card_note_create(create(&card.id, "a")).await.unwrap();
    let evs = events(&h).await;
    assert_eq!(evs.len(), 1, "one sy:data-changed");
    assert_eq!(evs[0].len(), 2);
    assert!(evs[0].iter().any(|c| on_card(c, DataEntity::Card)));
    assert!(evs[0].iter().any(|c| on_card(c, DataEntity::CardNotes)));

    h.events.clear();
    core.card_note_update(update(&note.id, "b")).await.unwrap();
    let evs = events(&h).await;
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].len(), 1);
    assert!(on_card(&evs[0][0], DataEntity::CardNotes));

    // An identical body emits nothing; a refused one neither.
    h.events.clear();
    core.card_note_update(update(&note.id, "b")).await.unwrap();
    core.card_note_update(update(&note.id, " "))
        .await
        .unwrap_err();
    // Delete is the next event, so anything earlier would show first.
    core.card_note_delete(CardNoteDeleteRequest {
        note_id: note.id.clone(),
    })
    .await
    .unwrap();
    let evs = events(&h).await;
    assert_eq!(evs.len(), 1, "only the delete emitted");
    assert_eq!(evs[0].len(), 2);
    assert!(evs[0].iter().any(|c| on_card(c, DataEntity::Card)));
    assert!(evs[0].iter().any(|c| on_card(c, DataEntity::CardNotes)));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_archived_card_lists_and_counts_its_notes_but_refuses_writes_until_restored() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    let note = core
        .card_note_create(create(&card.id, "kept"))
        .await
        .unwrap();

    let archived = core
        .card_archive(CardArchiveRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(archived.note_count, 1);
    assert_eq!(
        list(&h, &card.id).await.unwrap(),
        std::slice::from_ref(&note)
    );
    for e in [
        core.card_note_create(create(&card.id, "x"))
            .await
            .unwrap_err(),
        core.card_note_update(update(&note.id, "x"))
            .await
            .unwrap_err(),
        core.card_note_delete(CardNoteDeleteRequest {
            note_id: note.id.clone(),
        })
        .await
        .unwrap_err(),
    ] {
        assert_eq!(e.code, ErrorCode::NotFound);
    }
    let restored = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(restored.note_count, 1);
    assert_eq!(
        list(&h, &card.id).await.unwrap(),
        std::slice::from_ref(&note)
    );
    core.card_note_update(update(&note.id, "edited"))
        .await
        .unwrap();
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_of_an_archived_space_has_read_only_notes() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    let note = core
        .card_note_create(create(&card.id, "kept"))
        .await
        .unwrap();
    core.board_archive(BoardArchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(list(&h, &card.id).await.unwrap().len(), 1);
    assert_eq!(
        core.card_note_create(create(&card.id, "x"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        core.card_note_update(update(&note.id, "x"))
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_follow_a_move_count_in_every_summary_and_go_with_a_deleted_card() {
    let h = Harness::new().await;
    let core = h.core();
    let a = h.board().await;
    let b = core
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let with = h.card(&a, "with notes").await;
    let without = h.card(&a, "without").await;
    core.card_note_create(create(&with.id, "one"))
        .await
        .unwrap();
    core.card_note_create(create(&with.id, "two"))
        .await
        .unwrap();

    let moved = core
        .card_move(CardMoveRequest {
            card_id: with.id.clone(),
            to_board_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(moved.note_count, 2);
    assert_eq!(list(&h, &with.id).await.unwrap().len(), 2);

    // Bulk summaries (search, board view) carry the count too.
    let found = core
        .cards_search(CardsSearchRequest {
            filter: CardFilter::default(),
        })
        .await
        .unwrap();
    let count = |id: &str| found.iter().find(|c| c.id == id).unwrap().note_count;
    assert_eq!(count(&with.id), 2);
    assert_eq!(count(&without.id), 0);
    let view = core
        .board_get(BoardGetRequest {
            board_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(view.cards[0].note_count, 2);

    core.card_delete(CardDeleteRequest {
        card_id: with.id.clone(),
        confirmed: true,
    })
    .await
    .unwrap();
    assert_eq!(
        list(&h, &with.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    h.finish().await;
}
