//! The built-in and custom views over live cards from two boards (`commands.md` section 3):
//! Needs me, All running and Recently ended, their counts and highlight, the contract's card
//! order, the `endedWithinMs` window edge on the test clock, a custom view saved from a filter
//! and `costs_totals` per view. A real `AppCore` with the scripted adapter, no sleeps.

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

async fn names(h: &Harness, view_id: &str) -> Vec<String> {
    h.core()
        .view_cards(ViewCardsRequest {
            view_id: view_id.into(),
        })
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.title)
        .collect()
}

async fn count_and_highlight(h: &Harness, view_id: &str) -> (u32, bool) {
    let views = h.core().views_list().await.unwrap();
    let v = views.iter().find(|v| v.id == view_id).unwrap();
    (v.count, v.highlight)
}

async fn board_named(h: &Harness, name: &str) -> (Board, Column) {
    let board = h
        .core()
        .board_create(BoardCreateRequest {
            name: name.into(),
            repositories: None,
        })
        .await
        .unwrap();
    let column = h
        .core()
        .column_create(ColumnCreateRequest {
            board_id: board.id.clone(),
            name: "Todo".into(),
            to_index: None,
        })
        .await
        .unwrap();
    (board, column)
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

#[tokio::test(flavor = "multi_thread")]
async fn built_in_views_find_live_cards_from_both_boards() {
    let h = Harness::new().await;
    let core = h.core();
    let dir_b = h.tmp.path().join("work-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    let (a, col_a) = board_named(&h, "A").await;
    let (b, col_b) = board_named(&h, "B").await;

    let perm = h.card(&a, &col_a, "perm").await;
    let stuck = h.card_in(&b, &col_b, "stuck", &dir_b).await;
    let failed = h.card(&a, &col_a, "failed").await;
    let waiting = h.card_in(&b, &col_b, "waiting", &dir_b).await;
    let running = h.card(&a, &col_a, "running").await;
    let _draft = h.card_in(&b, &col_b, "draft", &dir_b).await;
    let ended = h.card_in(&b, &col_b, "ended", &dir_b).await;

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

    // Needs me: exactly the four attention cards, from both boards, in the contract's order
    // (needsPermission, stuck, failed, waitingForMe).
    let needs = core
        .view_cards(ViewCardsRequest {
            view_id: "builtin:needsMe".into(),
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
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (4, true));

    // All running: every live card; not the failed, ended or draft ones.
    assert_eq!(
        names(&h, "builtin:allRunning").await,
        ["perm", "stuck", "waiting", "running"]
    );
    assert_eq!(
        count_and_highlight(&h, "builtin:allRunning").await,
        (4, false)
    );

    // Recently ended: the failed and the ended card, failed first (view order).
    assert_eq!(
        names(&h, "builtin:recentlyEnded").await,
        ["failed", "ended"]
    );
    assert_eq!(
        count_and_highlight(&h, "builtin:recentlyEnded").await,
        (2, false)
    );

    // A card leaves a state: the stuck card gets going again.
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
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (3, true));
    assert_eq!(
        count_and_highlight(&h, "builtin:allRunning").await,
        (4, false)
    );

    // A waiting card is stopped: it leaves Needs me and All running and joins Recently ended.
    stop_and_wait_ended(&h, &waiting.id).await;
    assert_eq!(names(&h, "builtin:needsMe").await, ["perm", "failed"]);
    assert_eq!(
        count_and_highlight(&h, "builtin:allRunning").await,
        (3, false)
    );
    assert_eq!(
        count_and_highlight(&h, "builtin:recentlyEnded").await,
        (3, false)
    );

    // Another goes: one attention card is left, and the highlight stays while it is.
    stop_and_wait_ended(&h, &perm.id).await;
    assert_eq!(names(&h, "builtin:needsMe").await, ["failed"]);
    assert_eq!(count_and_highlight(&h, "builtin:needsMe").await, (1, true));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recently_ended_follows_the_window_edge_on_the_test_clock() {
    const DAY: i64 = 86_400_000;
    let h = Harness::new().await;
    let dir_b = h.tmp.path().join("work-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    let (a, col_a) = board_named(&h, "A").await;
    let (b, col_b) = board_named(&h, "B").await;
    let first = h.card(&a, &col_a, "first").await;
    let second = h.card_in(&b, &col_b, "second", &dir_b).await;

    h.start(&first.id).await;
    to_waiting(&h, &first.id).await;
    stop_and_wait_ended(&h, &first.id).await;
    h.clock.advance(60_000).await;
    h.start(&second.id).await;
    to_waiting(&h, &second.id).await;
    stop_and_wait_ended(&h, &second.id).await;

    // The newer one is first in view order (`status.since` descending).
    assert_eq!(
        names(&h, "builtin:recentlyEnded").await,
        ["second", "first"]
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
        ["second", "first"]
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
async fn a_custom_view_saved_from_a_filter_spans_boards_and_totals_its_cost() {
    let h = Harness::new().await;
    let core = h.core();
    let dir_b = h.tmp.path().join("work-b");
    std::fs::create_dir_all(&dir_b).unwrap();
    let (a, col_a) = board_named(&h, "A").await;
    let (b, col_b) = board_named(&h, "B").await;
    let perm = h.card(&a, &col_a, "perm").await;
    let stuck = h.card_in(&b, &col_b, "stuck", &dir_b).await;
    let waiting = h.card_in(&b, &col_b, "waiting", &dir_b).await;
    let running = h.card(&a, &col_a, "running").await;
    let draft = h.card_in(&b, &col_b, "draft", &dir_b).await;

    let urgent = core
        .tag_create(TagCreateRequest {
            name: "urgent".into(),
            color: "#ff0000".into(),
        })
        .await
        .unwrap();
    for id in [&perm.id, &stuck.id, &waiting.id, &draft.id] {
        core.card_set_tags(CardSetTagsRequest {
            card_id: id.clone(),
            tag_ids: vec![urgent.id.clone()],
        })
        .await
        .unwrap();
    }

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

    // Tagged "urgent", in board B's repository, in one of three states: stuck and waiting only
    // (`perm` is in board A's directory; `draft` is in no listed state).
    let repository = stuck.repository_paths.first().cloned().expect("a path");
    let view = core
        .view_create(ViewCreateRequest {
            name: "Urgent on B".into(),
            filter: CardFilter {
                tag_ids: Some(vec![urgent.id.clone()]),
                states: Some(vec![
                    SessionState::Stuck,
                    SessionState::WaitingForMe,
                    SessionState::NeedsPermission,
                ]),
                repositories: Some(vec![repository]),
                ..Default::default()
            },
            display: ViewDisplay::List,
        })
        .await
        .unwrap();
    assert_eq!(view.count, 2);
    assert!(!view.highlight);
    assert_eq!(names(&h, &view.id).await, ["stuck", "waiting"]);
    let t = totals(&h, &view.id).await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (2, 1, 2.5));

    // The same tag alone: every tagged card across both boards, in view order
    // (needsPermission, stuck, waitingForMe, draft).
    let tagged = core
        .view_create(ViewCreateRequest {
            name: "Tagged".into(),
            filter: CardFilter {
                tag_ids: Some(vec![urgent.id.clone()]),
                tag_mode: Some(TagMode::All),
                ..Default::default()
            },
            display: ViewDisplay::BoardByState,
        })
        .await
        .unwrap();
    assert_eq!(
        names(&h, &tagged.id).await,
        ["perm", "stuck", "waiting", "draft"]
    );
    let t = totals(&h, &tagged.id).await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (4, 2, 3.75));

    // The built-in views total the same way.
    let t = totals(&h, "builtin:needsMe").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (3, 2, 3.75));
    let t = totals(&h, "builtin:allRunning").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (4, 3, 7.75));
    let t = totals(&h, "builtin:recentlyEnded").await;
    assert_eq!((t.card_count, t.cards_with_cost, t.usd), (0, 0, 0.0));
    h.finish().await;
}
