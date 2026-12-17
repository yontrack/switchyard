//! The six built-in views over live cards from two boards (`commands.md` section 3, issue
//! #26): Needs me, Working, Stopped, Recently ended, Drafts and Flagged, their counts and
//! highlight over every board, card order by creation, the space filter of `view_cards` and
//! `costs_totals`, and the `endedWithinMs` window edge on the test clock. A real `AppCore`
//! with the scripted adapter, no sleeps.

mod common;

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::SessionState;

fn started() -> serde_json::Value {
    json!({"type":"sessionStarted","source":"startup"})
}
fn prompt() -> serde_json::Value {
    json!({"type":"promptSubmitted","subagent":false})
}
fn tool_failed() -> serde_json::Value {
    json!({"type":"toolFailed","isInterrupt":false,"subagent":false})
}
fn permission() -> serde_json::Value {
    json!({"type":"permissionRequested","toolName":"Bash","subagent":false})
}

async fn names_in(h: &Harness, view_id: &str, board_ids: Option<Vec<String>>) -> Vec<String> {
    h.core()
        .view_cards(ViewCardsRequest {
            view_id: view_id.into(),
            board_ids,
        })
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.title)
        .collect()
}

async fn names(h: &Harness, view_id: &str) -> Vec<String> {
    names_in(h, view_id, None).await
}

async fn count_and_highlight(h: &Harness, view_id: &str) -> (u32, bool) {
    let views = h.core().views_list().await.unwrap();
    let v = views.iter().find(|v| v.id == view_id).unwrap();
    (v.count, v.highlight)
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

async fn to_running(h: &Harness, id: &str) {
    assert_eq!(h.machine(id, started()), 204);
    assert_eq!(h.machine(id, prompt()), 204);
    h.events.wait_state(id, SessionState::Running).await;
}

async fn to_waiting(h: &Harness, id: &str) {
    assert_eq!(h.machine(id, started()), 204);
    h.events.wait_state(id, SessionState::WaitingForMe).await;
}

async fn to_stuck(h: &Harness, id: &str) {
    to_running(h, id).await;
    for _ in 0..5 {
        assert_eq!(h.machine(id, tool_failed()), 204);
    }
    h.events.wait_state(id, SessionState::Stuck).await;
}

async fn to_needs_permission(h: &Harness, id: &str) {
    to_running(h, id).await;
    assert_eq!(h.machine(id, permission()), 204);
    h.events.wait_state(id, SessionState::NeedsPermission).await;
}

async fn cost(h: &Harness, id: &str, usd: f64) {
    assert_eq!(
        h.hook(
            id,
            json!({"metadata":{"source":"costState","costUsd":usd,"final":false}})
        ),
        204
    );
    let id = id.to_string();
    h.events
        .wait_for(move |e| {
            matches!(e, CoreEvent::SessionMetadata(m) if m.metadata.card_id == id
            && m.metadata.cost.as_ref().is_some_and(|c| c.usd == usd))
        })
        .await;
}

async fn totals(h: &Harness, view_id: &str) -> CostTotal {
    h.core()
        .costs_totals(CostsTotalsRequest {
            scope: CostScope::View {
                view_id: view_id.into(),
                board_ids: None,
            },
        })
        .await
        .unwrap()
}

async fn stop_and_wait_ended(h: &Harness, id: &str) {
    h.core()
        .session_stop(SessionStopRequest { card_id: id.into() })
        .await
        .unwrap();
    h.events.wait_state(id, SessionState::Ended).await;
}

async fn totals_in(h: &Harness, view_id: &str, board_ids: Vec<String>) -> CostTotal {
    h.core()
        .costs_totals(CostsTotalsRequest {
            scope: CostScope::View {
                view_id: view_id.into(),
                board_ids: Some(board_ids),
            },
        })
        .await
        .unwrap()
}

async fn flag(h: &Harness, id: &str) {
    h.core()
        .card_set_flag(CardSetFlagRequest {
            card_id: id.into(),
            flagged: true,
            message: None,
        })
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_seven_views_are_listed_in_order_and_unknown_ids_are_not_found() {
    let h = Harness::new().await;
    let views = h.core().views_list().await.unwrap();
    assert_eq!(
        views
            .iter()
            .map(|v| (v.id.as_str(), v.name.as_str(), v.position))
            .collect::<Vec<_>>(),
        [
            ("builtin:needsMe", "Needs me", 0),
            ("builtin:working", "Working", 1),
            ("builtin:stopped", "Stopped", 2),
            ("builtin:recentlyEnded", "Recently ended", 3),
            ("builtin:drafts", "Drafts", 4),
            ("builtin:flagged", "Flagged", 5),
            ("builtin:favourites", "Favourites", 6),
        ]
    );
    assert_eq!(
        views[2].filter.states.as_deref(),
        Some(&[SessionState::Stopped][..])
    );
    assert_eq!(
        views[3].filter.states.as_deref(),
        Some(&[SessionState::Ended][..])
    );
    assert_eq!(views[5].filter.flagged, Some(true));
    assert_eq!(views[6].filter.favourite, Some(true));
    let snapshot = h.core().app_snapshot().await.unwrap();
    assert_eq!(snapshot.views, views);
    for id in ["builtin:allRunning", "v1", ""] {
        let e = h
            .core()
            .view_cards(ViewCardsRequest {
                view_id: id.into(),
                board_ids: None,
            })
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound, "{id}");
    }
    let e = h
        .core()
        .view_cards(ViewCardsRequest {
            view_id: "builtin:drafts".into(),
            board_ids: Some((0..1001).map(|i| i.to_string()).collect()),
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn built_in_views_find_live_cards_from_both_boards_in_creation_order() {
    let h = Harness::new().await;
    let core = h.core();
    let dir_b = h.tmp.path().join("work-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;

    let perm = h.card(&a, "perm").await;
    let stuck = h.card_in(&b, "stuck", &dir_b).await;
    let failed = h.card(&a, "failed").await;
    let waiting = h.card_in(&b, "waiting", &dir_b).await;
    let running = h.card(&a, "running").await;
    let draft = h.card_in(&b, "draft", &dir_b).await;
    let ended = h.card_in(&b, "ended", &dir_b).await;

    // A session whose process exits with an error fails its card.
    h.adapter.set_script("exit 3");
    h.start(&failed.id).await;
    h.events.wait_state(&failed.id, SessionState::Failed).await;
    h.adapter.set_script("sleep 60");

    for id in [&perm.id, &stuck.id, &waiting.id, &running.id, &ended.id] {
        h.start(id).await;
    }
    to_needs_permission(&h, &perm.id).await;
    to_stuck(&h, &stuck.id).await;
    to_waiting(&h, &waiting.id).await;
    to_running(&h, &running.id).await;
    to_waiting(&h, &ended.id).await;
    stop_and_wait_ended(&h, &ended.id).await;

    // Needs me: exactly the four attention cards, from both boards, in creation order.
    let needs = core
        .view_cards(ViewCardsRequest {
            view_id: "builtin:needsMe".into(),
            board_ids: None,
        })
        .await
        .unwrap();
    assert_eq!(
        needs.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
        ["perm", "stuck", "failed", "waiting"]
    );
    assert_eq!(
        needs.iter().map(|c| c.board_id.clone()).collect::<Vec<_>>(),
        vec![a.id.clone(), b.id.clone(), a.id.clone(), b.id.clone()]
    );
    assert!(
        needs
            .windows(2)
            .all(|w| (w[0].created_at, &w[0].id) < (w[1].created_at, &w[1].id))
    );
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (4, true));

    // Working: starting and running only.
    assert_eq!(names(&h, "builtin:working").await, ["running"]);
    assert_eq!(count_and_highlight(&h, "builtin:working").await, (1, false));
    // Recently ended: the ended card only (the failed one is in Needs me).
    assert_eq!(names(&h, "builtin:recentlyEnded").await, ["ended"]);
    assert_eq!(
        count_and_highlight(&h, "builtin:recentlyEnded").await,
        (1, false)
    );
    assert_eq!(names(&h, "builtin:drafts").await, ["draft"]);
    assert!(names(&h, "builtin:stopped").await.is_empty());
    assert!(names(&h, "builtin:flagged").await.is_empty());

    // The space filter narrows the list; the counts stay global.
    assert_eq!(
        names_in(&h, "builtin:needsMe", Some(vec![a.id.clone()])).await,
        ["perm", "failed"]
    );
    assert_eq!(
        names_in(
            &h,
            "builtin:needsMe",
            Some(vec![b.id.clone(), a.id.clone()])
        )
        .await,
        ["perm", "stuck", "failed", "waiting"]
    );
    assert_eq!(
        names_in(&h, "builtin:needsMe", Some(vec![])).await,
        ["perm", "stuck", "failed", "waiting"],
        "empty is every board"
    );
    assert!(
        names_in(&h, "builtin:needsMe", Some(vec!["nope".into()]))
            .await
            .is_empty(),
        "an unknown board matches nothing"
    );
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (4, true));

    // A flag moves nothing: the card stays in its views, at its place, and joins Flagged.
    flag(&h, &waiting.id).await;
    flag(&h, &perm.id).await;
    assert_eq!(names(&h, "builtin:flagged").await, ["perm", "waiting"]);
    assert_eq!(
        names(&h, "builtin:needsMe").await,
        ["perm", "stuck", "failed", "waiting"]
    );
    assert_eq!(count_and_highlight(&h, "builtin:flagged").await, (2, false));

    // A card leaves a state: the stuck card gets going again. Its place in Working is its
    // creation-time place, before the running card.
    assert_eq!(h.machine(&stuck.id, prompt()), 204);
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::CardStatus(s) if s.card_id == stuck.id
            && s.previous_state == SessionState::Stuck && s.status.state == SessionState::Running)
        })
        .await;
    assert_eq!(
        names(&h, "builtin:needsMe").await,
        ["perm", "failed", "waiting"]
    );
    assert_eq!(names(&h, "builtin:working").await, ["stuck", "running"]);
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (3, true));

    // A waiting card is stopped: it leaves Needs me and joins Recently ended, in creation
    // order (it is older than the card that ended first).
    stop_and_wait_ended(&h, &waiting.id).await;
    assert_eq!(names(&h, "builtin:needsMe").await, ["perm", "failed"]);
    assert_eq!(
        names(&h, "builtin:recentlyEnded").await,
        ["waiting", "ended"]
    );
    assert_eq!(names(&h, "builtin:flagged").await, ["perm", "waiting"]);

    // Another goes: one attention card is left, and the highlight stays while it is.
    stop_and_wait_ended(&h, &perm.id).await;
    assert_eq!(names(&h, "builtin:needsMe").await, ["failed"]);
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (1, true));
    let _ = draft;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recently_ended_follows_the_window_edge_on_the_test_clock() {
    const DAY: i64 = 86_400_000;
    let h = Harness::new().await;
    let dir_b = h.tmp.path().join("work-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;
    let first = h.card(&a, "first").await;
    let second = h.card_in(&b, "second", &dir_b).await;

    h.start(&first.id).await;
    to_waiting(&h, &first.id).await;
    stop_and_wait_ended(&h, &first.id).await;
    h.clock.advance(60_000).await;
    h.start(&second.id).await;
    to_waiting(&h, &second.id).await;
    stop_and_wait_ended(&h, &second.id).await;

    // Card order: creation, oldest first, whatever ended first.
    assert_eq!(
        names(&h, "builtin:recentlyEnded").await,
        ["first", "second"]
    );
    // The test clock keeps flowing, so the edge is tested with a margin of five seconds on
    // each side, from the `since` each card really got.
    let since = |id: String| {
        let h = &h;
        async move {
            h.core()
                .card_get(CardGetRequest { card_id: id })
                .await
                .unwrap()
                .status
                .since
        }
    };
    let (s1, s2) = (
        since(first.id.clone()).await,
        since(second.id.clone()).await,
    );
    assert!(s2 >= s1 + 60_000);
    let to = |h: &Harness, target: i64| target - h.clock.now_ms();
    // Five seconds inside the window for the older card.
    h.clock.advance(to(&h, s1 + DAY - 5_000) as u64).await;
    assert_eq!(
        names(&h, "builtin:recentlyEnded").await,
        ["first", "second"]
    );
    // Five seconds outside: the older card is out, the newer one is still in.
    h.clock.advance(10_000).await;
    assert_eq!(names(&h, "builtin:recentlyEnded").await, ["second"]);
    assert_eq!(
        count_and_highlight(&h, "builtin:recentlyEnded").await,
        (1, false)
    );
    // Both out.
    h.clock.advance(to(&h, s2 + DAY + 5_000) as u64).await;
    assert!(names(&h, "builtin:recentlyEnded").await.is_empty());
    assert_eq!(
        count_and_highlight(&h, "builtin:recentlyEnded").await,
        (0, false)
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn view_totals_span_boards_and_follow_the_space_filter() {
    let h = Harness::new().await;
    let dir_b = h.tmp.path().join("work-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    let a = board_named(&h, "A").await;
    let b = board_named(&h, "B").await;
    let perm = h.card(&a, "perm").await;
    let stuck = h.card_in(&b, "stuck", &dir_b).await;
    let waiting = h.card_in(&b, "waiting", &dir_b).await;
    let running = h.card(&a, "running").await;
    let draft = h.card_in(&b, "draft", &dir_b).await;

    for id in [&perm.id, &stuck.id, &waiting.id, &running.id] {
        h.start(id).await;
    }
    to_needs_permission(&h, &perm.id).await;
    to_stuck(&h, &stuck.id).await;
    to_waiting(&h, &waiting.id).await;
    to_running(&h, &running.id).await;
    cost(&h, &perm.id, 1.25).await;
    cost(&h, &stuck.id, 2.5).await;
    cost(&h, &running.id, 4.0).await;
    flag(&h, &perm.id).await;
    flag(&h, &draft.id).await;

    let t = totals(&h, "builtin:needsMe").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (3, 2, 3.75));
    let t = totals(&h, "builtin:working").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (1, 1, 4.0));
    let t = totals(&h, "builtin:recentlyEnded").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (0, 0, 0.0));
    let t = totals(&h, "builtin:flagged").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (2, 1, 1.25));
    // Narrowed to board B, as the list shown with the same filter.
    let t = totals_in(&h, "builtin:needsMe", vec![b.id.clone()]).await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (2, 1, 2.5));
    let t = totals_in(&h, "builtin:needsMe", vec![]).await;
    assert_eq!(t.card_count, 3, "empty is every board");
    let e = h
        .core()
        .costs_totals(CostsTotalsRequest {
            scope: CostScope::View {
                view_id: "builtin:gone".into(),
                board_ids: None,
            },
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    h.finish().await;
}
