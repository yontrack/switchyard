//! Favourite cards (`commands.md` section 4.18): `card_set_favourite`, the `favourite` filter
//! and the Favourites view. A real `AppCore` with the scripted adapter.

mod common;

use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::SessionState;

fn ids(cards: &[CardSummary]) -> Vec<String> {
    cards.iter().map(|c| c.id.clone()).collect()
}

fn set(card: &str, favourite: bool) -> CardSetFavouriteRequest {
    CardSetFavouriteRequest {
        card_id: card.into(),
        favourite,
    }
}

async fn favourites(h: &Harness, board_ids: Option<Vec<String>>) -> Vec<String> {
    let cards = h
        .core()
        .view_cards(ViewCardsRequest {
            view_id: "builtin:favourites".into(),
            board_ids,
        })
        .await
        .unwrap();
    ids(&cards)
}

async fn favourites_count(h: &Harness) -> u32 {
    let views = h.core().views_list().await.unwrap();
    views
        .iter()
        .find(|v| v.id == "builtin:favourites")
        .map(|v| v.count)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_favourite_is_listed_in_the_favourites_view_across_spaces_and_survives_archive_move_and_state()
 {
    let h = Harness::new().await;
    let core = h.core();
    let one = h.board().await;
    let two = core
        .board_create(BoardCreateRequest {
            name: "Two".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let a = h.card(&one, "a").await;
    let b = h.card(&two, "b").await;
    let c = h.card(&one, "c").await;
    assert!(!a.favourite && !b.favourite && !c.favourite);
    assert!(favourites(&h, None).await.is_empty());

    h.events.clear();
    let starred = core.card_set_favourite(set(&b.id, true)).await.unwrap();
    assert!(starred.favourite && !starred.flagged);
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::DataChanged(d)
                if d.changes.iter().any(|c| c.entity == DataEntity::Card && c.ids == [b.id.clone()]))
        })
        .await;
    core.card_set_favourite(set(&a.id, true)).await.unwrap();
    // Setting the value the card already has is not an error.
    core.card_set_favourite(set(&a.id, true)).await.unwrap();

    // Card order (creation), every space; the space filter narrows it; the count ignores it.
    assert_eq!(favourites(&h, None).await, [a.id.clone(), b.id.clone()]);
    assert_eq!(
        favourites(&h, Some(vec![two.id.clone()])).await,
        std::slice::from_ref(&b.id)
    );
    assert_eq!(favourites_count(&h).await, 2);
    let only = |favourite| CardsSearchRequest {
        filter: CardFilter {
            favourite: Some(favourite),
            ..Default::default()
        },
    };
    assert_eq!(
        ids(&core.cards_search(only(false)).await.unwrap()),
        std::slice::from_ref(&c.id)
    );

    // Independent of the flag, and of the state: a live card stays a favourite.
    core.card_set_flag(CardSetFlagRequest {
        card_id: a.id.clone(),
        flagged: true,
        message: None,
    })
    .await
    .unwrap();
    h.start(&a.id).await;
    let live = core.card_set_favourite(set(&a.id, true)).await.unwrap();
    assert!(live.favourite && live.flagged);
    core.session_stop(SessionStopRequest {
        card_id: a.id.clone(),
    })
    .await
    .unwrap();
    h.events.wait_state(&a.id, SessionState::Ended).await;

    // Archive hides it from the view; it stays a favourite and comes back on unarchive.
    core.card_archive(CardArchiveRequest {
        card_id: a.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(favourites(&h, None).await, std::slice::from_ref(&b.id));
    assert_eq!(favourites_count(&h).await, 1);
    let back = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: a.id.clone(),
        })
        .await
        .unwrap();
    assert!(back.favourite);
    let moved = core
        .card_move(CardMoveRequest {
            card_id: a.id.clone(),
            to_board_id: two.id.clone(),
        })
        .await
        .unwrap();
    assert!(moved.favourite);

    // Clearing it removes it from the view; an unknown card is notFound.
    let cleared = core.card_set_favourite(set(&b.id, false)).await.unwrap();
    assert!(!cleared.favourite);
    assert_eq!(favourites(&h, None).await, std::slice::from_ref(&a.id));
    let e = core
        .card_set_favourite(set("nope", true))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);

    // It survives a restart of the app.
    let mut h = h;
    h.crash_and_reopen().await;
    let detail = h
        .core()
        .card_get(CardGetRequest {
            card_id: a.id.clone(),
        })
        .await
        .unwrap();
    assert!(detail.favourite);
    assert_eq!(favourites(&h, None).await, std::slice::from_ref(&a.id));
    h.finish().await;
}
