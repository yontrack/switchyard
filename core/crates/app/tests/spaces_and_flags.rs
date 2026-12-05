//! Spaces with fixed state columns, card order, moves, archive all and flags (issue #26,
//! `commands.md` sections 3, 4.4 and 4.16), and the settings of the space filter, the card
//! face and the panel. A real `AppCore` with the scripted adapter.

mod common;

use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::SessionState;

fn ids(cards: &[CardSummary]) -> Vec<String> {
    cards.iter().map(|c| c.id.clone()).collect()
}

async fn board_cards(h: &Harness, board: &Board) -> Vec<String> {
    let view = h
        .core()
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
        })
        .await
        .unwrap();
    ids(&view.cards)
}

async fn board_named(h: &Harness, name: &str) -> Board {
    h.core()
        .board_create(BoardCreateRequest {
            name: name.into(),
            repositories: None,
        })
        .await
        .unwrap()
}

fn set_flag(card: &str, flagged: bool, message: Option<&str>) -> CardSetFlagRequest {
    CardSetFlagRequest {
        card_id: card.into(),
        flagged,
        message: message.map(str::to_string),
    }
}

/// Waits for a `sy:data-changed` (events reach the sink through the emitter queue, after
/// the command returned).
async fn data_changed(h: &Harness) {
    h.events
        .wait_for(|e| matches!(e, CoreEvent::DataChanged(_)))
        .await;
}

/// The `sy:data-changed` events since the last clear, flattened.
fn changes(h: &Harness) -> Vec<DataChange> {
    h.events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::DataChanged(d) => Some(d.changes),
            _ => None,
        })
        .flatten()
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn cards_keep_their_creation_order_and_a_new_card_is_last() {
    let h = Harness::new().await;
    let board = h.board().await;
    // Created in the same test-clock millisecond: the monotonic ID keeps the order.
    let mut created = Vec::new();
    for title in ["one", "two", "three", "four"] {
        created.push(h.card(&board, title).await.id.clone());
    }
    assert_eq!(board_cards(&h, &board).await, created);
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: created[0].clone(),
        })
        .await
        .unwrap();
    assert!(detail.created_at > 0);
    // A state change never moves a card: the second one runs and stays second.
    h.start(&created[1]).await;
    assert_eq!(board_cards(&h, &board).await, created);
    let search = h
        .core()
        .cards_search(CardsSearchRequest {
            filter: CardFilter::default(),
        })
        .await
        .unwrap();
    assert_eq!(ids(&search), created);
    // A new card is last.
    h.clock.advance(1_000).await;
    let last = h.card(&board, "five").await;
    assert_eq!(board_cards(&h, &board).await.last(), Some(&last.id));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn card_move_changes_the_board_only_and_keeps_the_creation_time_place() {
    let h = Harness::new().await;
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;
    let old = h.card(&a, "old").await;
    h.clock.advance(1_000).await;
    let on_b = h.card(&b, "on b").await;
    h.core()
        .card_set_flag(set_flag(&old.id, true, Some("keep me")))
        .await
        .unwrap();
    h.events.clear();
    let moved = h
        .core()
        .card_move(CardMoveRequest {
            card_id: old.id.clone(),
            to_board_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(moved.board_id, b.id);
    assert_eq!(moved.created_at, old.created_at);
    assert_eq!(
        (moved.flagged, moved.flag_message.as_deref()),
        (true, Some("keep me"))
    );
    // Older, so first on its new board.
    assert_eq!(board_cards(&h, &b).await, [old.id.clone(), on_b.id.clone()]);
    assert!(board_cards(&h, &a).await.is_empty());
    data_changed(&h).await;
    let c = changes(&h);
    assert!(
        c.iter()
            .any(|c| c.entity == DataEntity::Card && c.ids == [old.id.clone()])
    );
    assert!(
        c.iter().any(|c| c.entity == DataEntity::Board
            && c.ids.contains(&a.id)
            && c.ids.contains(&b.id))
    );
    // The same board: nothing changes.
    let same = h
        .core()
        .card_move(CardMoveRequest {
            card_id: old.id.clone(),
            to_board_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(same.updated_at, moved.updated_at);
    // An archived board, an unknown one, an archived card: not found.
    let c = board_named(&h, "C").await;
    h.core()
        .board_archive(BoardArchiveRequest {
            board_id: c.id.clone(),
        })
        .await
        .unwrap();
    for to in [c.id.clone(), "nope".into()] {
        let e = h
            .core()
            .card_move(CardMoveRequest {
                card_id: old.id.clone(),
                to_board_id: to,
            })
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
    h.core()
        .card_archive(CardArchiveRequest {
            card_id: on_b.id.clone(),
        })
        .await
        .unwrap();
    let e = h
        .core()
        .card_move(CardMoveRequest {
            card_id: on_b.id.clone(),
            to_board_id: a.id.clone(),
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn card_unarchive_restores_the_place_and_refuses_while_the_board_is_archived() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let first = h.card(&board, "first").await;
    let second = h.card(&board, "second").await;
    core.card_archive(CardArchiveRequest {
        card_id: first.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        board_cards(&h, &board).await,
        std::slice::from_ref(&second.id)
    );
    core.board_archive(BoardArchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    let error = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: first.id.clone(),
        })
        .await
        .expect_err("the board is archived");
    assert_eq!(error.code, ErrorCode::InvalidState);
    assert!(error.message.contains("restore the space"), "{error:?}");

    core.board_unarchive(BoardUnarchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    let back = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: first.id.clone(),
        })
        .await
        .unwrap();
    assert!(back.archived_at.is_none());
    assert_eq!(
        board_cards(&h, &board).await,
        [first.id.clone(), second.id.clone()],
        "back at its creation-time place"
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cards_archive_is_all_or_nothing() {
    let h = Harness::new().await;
    let core = h.core();
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;
    let one = h.card(&a, "one").await;
    let two = h.card(&b, "two").await;
    let three = h.card(&a, "three").await;
    let live = h.card(&a, "live").await;
    h.start(&live.id).await;

    let archive = |ids: Vec<String>| core.cards_archive(CardsArchiveRequest { card_ids: ids });
    // Empty, or more than 1,000.
    for bad in [vec![], (0..1001).map(|i| i.to_string()).collect()] {
        assert_eq!(
            archive(bad).await.unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
    // An unknown card: nothing archived.
    let e = archive(vec![one.id.clone(), "nope".into()])
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    // A live card: nothing archived, no details.
    let e = archive(vec![one.id.clone(), live.id.clone()])
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::SessionActive);
    assert!(e.details.is_none());
    assert_eq!(board_cards(&h, &a).await.len(), 3);

    core.card_archive(CardArchiveRequest {
        card_id: three.id.clone(),
    })
    .await
    .unwrap();
    // Wait for that archive's own event, so it cannot arrive after the clear.
    data_changed(&h).await;
    h.events.clear();
    // Duplicates count once; an archived card is returned as it is; card order.
    let archived = archive(vec![
        three.id.clone(),
        two.id.clone(),
        one.id.clone(),
        two.id.clone(),
    ])
    .await
    .unwrap();
    data_changed(&h).await;
    assert_eq!(
        ids(&archived),
        [one.id.clone(), two.id.clone(), three.id.clone()]
    );
    assert!(archived.iter().all(|c| c.archived_at.is_some()));
    assert_eq!(board_cards(&h, &a).await, std::slice::from_ref(&live.id));
    assert!(board_cards(&h, &b).await.is_empty());
    // One `sy:data-changed` with the card and board upserts.
    let events: Vec<DataChangedEvent> = h
        .events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::DataChanged(d)
                if d.changes
                    .iter()
                    .any(|c| c.entity == DataEntity::Card && c.ids.contains(&one.id)) =>
            {
                Some(d)
            }
            _ => None,
        })
        .collect();
    assert_eq!(events.len(), 1);
    let c = &events[0].changes;
    assert!(
        c.iter()
            .any(|c| c.entity == DataEntity::Card && c.ids.len() == 3)
    );
    assert!(
        c.iter().any(|c| c.entity == DataEntity::Board
            && c.ids.contains(&a.id)
            && c.ids.contains(&b.id))
    );
    let boards = core
        .boards_list(BoardsListRequest {
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(boards.iter().find(|x| x.id == a.id).unwrap().card_count, 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flag_has_an_optional_message_and_survives_archive_and_state_changes() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    assert_eq!((card.flagged, card.flag_message.clone()), (false, None));

    h.events.clear();
    let flagged = core
        .card_set_flag(set_flag(&card.id, true, Some("  look at the logs  ")))
        .await
        .unwrap();
    assert_eq!(
        (flagged.flagged, flagged.flag_message.as_deref()),
        (true, Some("look at the logs"))
    );
    data_changed(&h).await;
    let c = changes(&h);
    assert!(c.iter().any(|c| c.entity == DataEntity::Card));
    assert!(
        c.iter()
            .any(|c| c.entity == DataEntity::FlagMessages && c.ids.is_empty())
    );
    // Over 200 characters after trim: refused, nothing changed.
    let e = core
        .card_set_flag(set_flag(&card.id, true, Some(&"é".repeat(201))))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    match e.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => {
            assert_eq!((field.as_str(), reason.as_str()), ("message", "tooLong"));
        }
        other => panic!("{other:?}"),
    }
    // Checked even when clearing.
    assert!(
        core.card_set_flag(set_flag(&card.id, false, Some(&"x".repeat(201))))
            .await
            .is_err()
    );
    let detail = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(detail.flag_message.as_deref(), Some("look at the logs"));
    // A flag never touches the state; it survives a launch, an archive and an unarchive.
    h.start(&card.id).await;
    let live = core
        .card_set_flag(set_flag(&card.id, true, None))
        .await
        .unwrap();
    assert_eq!((live.flagged, live.flag_message), (true, None));
    assert!(matches!(
        live.status.state,
        SessionState::Starting | SessionState::Running | SessionState::WaitingForMe
    ));
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events.wait_state(&card.id, SessionState::Ended).await;
    core.card_archive(CardArchiveRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    let archived = core
        .card_set_flag(set_flag(&card.id, true, Some("archived")))
        .await
        .unwrap();
    assert!(archived.archived_at.is_some() && archived.flagged);
    let back = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(back.flag_message.as_deref(), Some("archived"));
    // The Flagged filter and the Flagged view.
    let only = |flagged| CardsSearchRequest {
        filter: CardFilter {
            flagged: Some(flagged),
            ..Default::default()
        },
    };
    let other = h.card(&board, "other").await;
    assert_eq!(
        ids(&core.cards_search(only(true)).await.unwrap()),
        std::slice::from_ref(&card.id)
    );
    assert_eq!(
        ids(&core.cards_search(only(false)).await.unwrap()),
        std::slice::from_ref(&other.id)
    );
    // Clearing removes the flag and the message; the message is ignored.
    let cleared = core
        .card_set_flag(set_flag(&card.id, false, Some("ignored")))
        .await
        .unwrap();
    assert_eq!((cleared.flagged, cleared.flag_message), (false, None));
    let e = core
        .card_set_flag(set_flag("nope", true, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    // The flag survives a restart of the app.
    core.card_set_flag(set_flag(&other.id, true, Some("after restart")))
        .await
        .unwrap();
    let mut h = h;
    h.crash_and_reopen().await;
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: other.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(detail.flag_message.as_deref(), Some("after restart"));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recent_flag_messages_keep_ten_distinct_ones_most_recent_first() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let card = h.card(&board, "card").await;
    assert!(core.flag_messages_list().await.unwrap().is_empty());
    for i in 0..11 {
        h.clock.advance(10).await;
        core.card_set_flag(set_flag(&card.id, true, Some(&format!("message {i}"))))
            .await
            .unwrap();
    }
    let list = core.flag_messages_list().await.unwrap();
    assert_eq!(list.len(), 10, "the 11th pushed the oldest out");
    assert_eq!(list[0], "message 10");
    assert!(!list.contains(&"message 0".to_string()));
    // Reusing one moves it to the top.
    h.clock.advance(10).await;
    core.card_set_flag(set_flag(&card.id, true, Some(" message 4 ")))
        .await
        .unwrap();
    assert_eq!(core.flag_messages_list().await.unwrap()[0], "message 4");
    // An empty message is never kept.
    core.card_set_flag(set_flag(&card.id, true, Some("   ")))
        .await
        .unwrap();
    assert_eq!(core.flag_messages_list().await.unwrap().len(), 10);
    // Removing one, trimmed; one not in the list changes nothing and emits nothing.
    h.events.clear();
    let after = core
        .flag_message_remove(FlagMessageRemoveRequest {
            message: " message 4 ".into(),
        })
        .await
        .unwrap();
    assert_eq!(after.len(), 9);
    assert!(!after.contains(&"message 4".to_string()));
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::DataChanged(d)
                if d.changes.iter().any(|c| c.entity == DataEntity::FlagMessages))
        })
        .await;
    h.events.clear();
    let same = core
        .flag_message_remove(FlagMessageRemoveRequest {
            message: "absent".into(),
        })
        .await
        .unwrap();
    assert_eq!(same, after);
    // Events keep their order: once the next command's event is in, an event of the removal
    // would be too.
    core.card_set_flag(set_flag(&card.id, false, None))
        .await
        .unwrap();
    data_changed(&h).await;
    assert!(
        changes(&h)
            .iter()
            .all(|c| c.entity != DataEntity::FlagMessages)
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_space_filter_write_keeps_the_archived_spaces() {
    let h = Harness::new().await;
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;
    let c = board_named(&h, "C").await;
    let set = |ids: &[&Board]| SettingsUpdateRequest {
        patch: SettingsPatch {
            view_space_filter: Some(ids.iter().map(|x| x.id.clone()).collect()),
            ..Default::default()
        },
    };
    h.core().settings_update(set(&[&a, &b])).await.unwrap();
    h.core()
        .board_archive(BoardArchiveRequest {
            board_id: b.id.clone(),
        })
        .await
        .unwrap();
    let read = h.core().settings_update(set(&[&a, &c])).await.unwrap();
    assert_eq!(read.view_space_filter, [a.id.clone(), c.id.clone()]);
    assert_eq!(
        h.core().settings_get().await.unwrap().view_space_filter,
        [a.id.clone(), c.id.clone()]
    );
    h.core()
        .board_unarchive(BoardUnarchiveRequest {
            board_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        h.core().settings_get().await.unwrap().view_space_filter,
        [a.id.clone(), c.id.clone(), b.id.clone()]
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_space_filter_card_face_and_panel_settings_are_kept() {
    let mut h = Harness::new().await;
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;
    let defaults = h.core().settings_get().await.unwrap();
    assert_eq!(defaults.card_detail, CardDetailMode::Full);
    assert!(!defaults.panel_collapsed);
    assert!(defaults.view_space_filter.is_empty());

    let update = |patch: SettingsPatch| SettingsUpdateRequest { patch };
    let unknown = h
        .core()
        .settings_update(update(SettingsPatch {
            view_space_filter: Some(vec![a.id.clone(), "nope".into()]),
            ..Default::default()
        }))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::InvalidArgument);
    match unknown.details.as_deref() {
        Some(ErrorDetails::Validation { field, reason }) => {
            assert_eq!(
                (field.as_str(), reason.as_str()),
                ("viewSpaceFilter", "unknownBoard")
            );
        }
        other => panic!("{other:?}"),
    }
    let saved = h
        .core()
        .settings_update(update(SettingsPatch {
            view_space_filter: Some(vec![b.id.clone(), a.id.clone(), b.id.clone()]),
            card_detail: Some(CardDetailMode::Reduced),
            panel_collapsed: Some(true),
            ..Default::default()
        }))
        .await
        .unwrap();
    assert_eq!(
        saved.view_space_filter,
        [b.id.clone(), a.id.clone()],
        "duplicates dropped"
    );
    // An archived board is left out on read and comes back with the board.
    h.core()
        .board_archive(BoardArchiveRequest {
            board_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        h.core().settings_get().await.unwrap().view_space_filter,
        std::slice::from_ref(&a.id)
    );
    assert_eq!(
        h.core()
            .app_snapshot()
            .await
            .unwrap()
            .settings
            .view_space_filter,
        std::slice::from_ref(&a.id)
    );
    h.core()
        .board_unarchive(BoardUnarchiveRequest {
            board_id: b.id.clone(),
        })
        .await
        .unwrap();
    // Remembered across launches.
    h.crash_and_reopen().await;
    let after = h.core().settings_get().await.unwrap();
    assert_eq!(after.view_space_filter, [b.id.clone(), a.id.clone()]);
    assert_eq!(after.card_detail, CardDetailMode::Reduced);
    assert!(after.panel_collapsed);
    h.finish().await;
}
