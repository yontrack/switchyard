//! Cost snapshots and the cost rule of `commands.md` section 4.10.

use switchyard_model::{AgentKind, CostSource, LaunchRecordKind};

use super::*;
use crate::{NewCostSnapshot, NewLaunch, NewSession};

fn snapshot(session: &str, launch: &str, cli: Option<&str>, at: i64, usd: f64) -> NewCostSnapshot {
    NewCostSnapshot {
        session_id: session.into(),
        launch_id: launch.into(),
        cli_session_id: cli.map(str::to_string),
        at,
        source: CostSource::StatusLine,
        is_final: false,
        cost_usd: usd,
        incomplete: false,
        model_id: Some("m".into()),
        input_tokens: Some(1),
        output_tokens: Some(2),
        cache_read_tokens: Some(3),
        cache_creation_tokens: Some(4),
        thinking_tokens: None,
        total_duration_ms: Some(5),
        api_duration_ms: Some(6),
    }
}

fn add_session(store: &mut Store, card: &str, session: &str, cli: Option<&str>, launches: &[&str]) {
    store
        .session_create(&NewSession {
            id: session.into(),
            card_id: card.into(),
            agent: AgentKind::ClaudeCode,
            cli_session_id: cli.map(str::to_string),
            model_requested: None,
            permission_mode_requested: None,
            created_at: 1,
            claude_config_dir: None,
            directories: vec![],
        })
        .unwrap();
    for (i, launch) in launches.iter().enumerate() {
        store
            .launch_insert(&NewLaunch {
                id: (*launch).into(),
                session_id: session.into(),
                kind: if i == 0 {
                    LaunchRecordKind::Fresh
                } else {
                    LaunchRecordKind::Resume
                },
                spawned_at: 1 + i as i64,
                cli_version: None,
                instructions: None,
            })
            .unwrap();
    }
}

fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    board_with_column(&mut store, "b1", "c1");
    for card in ["k1", "k2", "k3"] {
        store.card_create(&new_card(card, "b1", "c1")).unwrap();
    }
    (dir, store)
}

#[test]
fn snapshots_round_trip_and_the_latest_wins() {
    let (_dir, mut store) = seeded();
    add_session(&mut store, "k1", "s1", Some("cli-1"), &["l1"]);
    assert_eq!(store.latest_cost_snapshot("s1").unwrap(), None);
    let first = snapshot("s1", "l1", Some("cli-1"), 100, 0.10);
    let mut last = snapshot("s1", "l1", Some("cli-1"), 200, 0.30);
    last.is_final = true;
    last.source = CostSource::CostState;
    last.incomplete = true;
    store.cost_snapshot_insert(&first).unwrap();
    let id = store.cost_snapshot_insert(&last).unwrap();

    let latest = store.latest_cost_snapshot("s1").unwrap().unwrap();
    assert_eq!(latest.id, id);
    assert_eq!(latest.snapshot, last);
    assert_eq!(store.cost_snapshots("s1").unwrap().len(), 2);
    // Equal times: the later insert wins.
    let mut tie = snapshot("s1", "l1", Some("cli-1"), 200, 0.35);
    tie.incomplete = false;
    store.cost_snapshot_insert(&tie).unwrap();
    assert_eq!(
        store
            .latest_cost_snapshot("s1")
            .unwrap()
            .unwrap()
            .snapshot
            .cost_usd,
        0.35
    );
}

#[test]
fn a_card_costs_the_latest_snapshot_per_cli_session_never_the_sum_of_launches() {
    let (_dir, mut store) = seeded();
    // k1: one CLI session, two launches (a resume). The CLI's figure is cumulative across them.
    add_session(&mut store, "k1", "s1", Some("cli-1"), &["l1", "l2"]);
    store
        .cost_snapshot_insert(&snapshot("s1", "l1", Some("cli-1"), 100, 0.40))
        .unwrap();
    store
        .cost_snapshot_insert(&snapshot("s1", "l2", Some("cli-1"), 200, 0.90))
        .unwrap();
    // A restart: a different CLI session ID on a new session record. It adds up.
    add_session(&mut store, "k1", "s2", Some("cli-2"), &["l3"]);
    store
        .cost_snapshot_insert(&snapshot("s2", "l3", Some("cli-2"), 300, 0.25))
        .unwrap();
    // k2: no snapshot. k3: only an incomplete one.
    add_session(&mut store, "k3", "s3", Some("cli-3"), &["l4"]);
    let mut incomplete = snapshot("s3", "l4", Some("cli-3"), 100, 0.05);
    incomplete.incomplete = true;
    store.cost_snapshot_insert(&incomplete).unwrap();

    let costs = store.all_card_costs().unwrap();
    assert!((costs["k1"].usd - 1.15).abs() < 1e-9, "{:?}", costs["k1"]);
    assert!(!costs["k1"].incomplete);
    assert!(costs["k3"].incomplete);
    assert!(!costs.contains_key("k2"));

    let total = store
        .cost_total(&["k1".into(), "k2".into(), "k3".into()])
        .unwrap();
    assert!((total.usd - 1.20).abs() < 1e-9);
    assert_eq!(
        (total.card_count, total.cards_with_cost, total.incomplete),
        (3, 2, true)
    );
    let only_k1 = store.cost_total(&["k1".into()]).unwrap();
    assert_eq!(
        (
            only_k1.card_count,
            only_k1.cards_with_cost,
            only_k1.incomplete
        ),
        (1, 1, false)
    );
    let none = store.cost_total(&[]).unwrap();
    assert_eq!(
        (
            none.usd,
            none.card_count,
            none.cards_with_cost,
            none.incomplete
        ),
        (0.0, 0, 0, false)
    );
}

#[test]
fn only_the_latest_snapshot_decides_incompleteness() {
    let (_dir, mut store) = seeded();
    add_session(&mut store, "k1", "s1", Some("cli-1"), &["l1"]);
    let mut early = snapshot("s1", "l1", Some("cli-1"), 100, 0.10);
    early.incomplete = true;
    store.cost_snapshot_insert(&early).unwrap();
    store
        .cost_snapshot_insert(&snapshot("s1", "l1", Some("cli-1"), 200, 0.20))
        .unwrap();
    let costs = store.all_card_costs().unwrap();
    assert!(
        !costs["k1"].incomplete,
        "a superseded incomplete snapshot is not 'included'"
    );
}

#[test]
fn a_session_with_no_cli_id_is_its_own_key() {
    let (_dir, mut store) = seeded();
    // Two Generic sessions (no CLI session ID): each counts, they are not merged into one.
    add_session(&mut store, "k1", "g1", None, &["lg1"]);
    add_session(&mut store, "k1", "g2", None, &["lg2"]);
    store
        .cost_snapshot_insert(&snapshot("g1", "lg1", None, 1, 0.5))
        .unwrap();
    store
        .cost_snapshot_insert(&snapshot("g2", "lg2", None, 2, 0.25))
        .unwrap();
    assert!((store.all_card_costs().unwrap()["k1"].usd - 0.75).abs() < 1e-9);
}
