//! End-to-end tests the scenario files do not cover: several cards on one `AppCore`, the
//! terminal view and the session's life, the quit flow, relaunch and resume, cost totals, the
//! shared-working-directory warning with real git, and the home-directory guarantees.
//!
//! Same harness as `scenarios.rs`: a real `AppCore`, the real relay, the fake CLI as the agent,
//! no real `claude`, everything under a temp directory. Needs the built `switchyard-fake-cli`
//! and `switchyard-relay` (`cargo build -p switchyard-fake-cli -p switchyard-relay`).

use switchyard_app::CoreEvent;
use switchyard_e2e::events::Frames;
use switchyard_e2e::rig::Rig;
use switchyard_e2e::run::{permit, run_scenario};
use switchyard_model::*;
use switchyard_state::StopRequester;

async fn rig() -> Rig {
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    rig
}

fn state_of(detail: &CardDetail) -> String {
    serde_json::to_value(detail.status.state)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

fn notice_kinds(detail: &CardDetail) -> Vec<String> {
    detail
        .notices
        .iter()
        .map(|n| {
            serde_json::to_value(n).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// Two cards running at once on one core: events of both interleave, `seq` strictly increases.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_cards_run_at_once_with_interleaved_events_and_increasing_seq() {
    let _permit = permit().await;
    let rig = rig().await;
    let a = rig
        .scenario_card("A", "happy-path", &rig.work_dir("a"))
        .await;
    let b = rig
        .scenario_card("B", "happy-path", &rig.work_dir("b"))
        .await;
    rig.start(&a.id).await;
    rig.start(&b.id).await;
    // Each reaches its second Stop and waits for `/exit`.
    for card in [&a, &b] {
        rig.wait_notifications(&card.id, NotificationKind::WaitingForMe, 2)
            .await;
    }
    for card in [&a, &b] {
        rig.type_text(&card.id, "/exit\r").await;
    }
    for card in [&a, &b] {
        rig.wait_exits(&card.id, 1).await;
        assert_eq!(state_of(&rig.card(&card.id).await), "ended");
    }

    let seqs = rig.events.seqs();
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "seq is not strictly increasing: {seqs:?}"
    );
    // The two cards' status events alternate: neither card ran to the end before the other began.
    let order: Vec<bool> = rig
        .events
        .all()
        .iter()
        .filter_map(|e| match e {
            CoreEvent::CardStatus(s) => Some(s.card_id == a.id),
            _ => None,
        })
        .collect();
    let switches = order.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(
        switches >= 4,
        "the two cards' status events were not interleaved: {order:?}"
    );
}

/// Detaching the terminal view, then re-attaching, never stops the session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn detaching_the_terminal_view_never_stops_the_session() {
    let _permit = permit().await;
    let rig = rig().await;
    let card = rig.scenario_card("T", "app-stop", &rig.work_dir("t")).await;
    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;

    let frames = Frames::default();
    let attached = rig
        .core()
        .terminal_attach(
            TerminalAttachRequest {
                card_id: card.id.clone(),
                cols: 90,
                rows: 24,
            },
            Box::new(frames.clone()),
        )
        .await
        .unwrap();
    rig.wait_until("the first (snapshot) frame", || async {
        frames.count() >= 1
    })
    .await;
    assert!(matches!(frames.frames()[0], TerminalFrame::Snapshot { .. }));

    rig.core()
        .terminal_detach(TerminalDetachRequest {
            attachment_id: attached.attachment_id.clone(),
        })
        .await
        .unwrap();
    // Idempotent.
    rig.core()
        .terminal_detach(TerminalDetachRequest {
            attachment_id: attached.attachment_id,
        })
        .await
        .unwrap();

    // Still alive: the card is running, the terminal takes input, no exit was seen.
    assert_eq!(state_of(&rig.card(&card.id).await), "running");
    rig.type_text(&card.id, "x").await;
    assert_eq!(rig.events.exits(&card.id), 0);
    // A new view gets a snapshot again.
    let again = Frames::default();
    rig.core()
        .terminal_attach(
            TerminalAttachRequest {
                card_id: card.id.clone(),
                cols: 90,
                rows: 24,
            },
            Box::new(again.clone()),
        )
        .await
        .unwrap();
    rig.wait_until("a snapshot on re-attach", || async { again.count() >= 1 })
        .await;
    assert!(matches!(again.frames()[0], TerminalFrame::Snapshot { .. }));

    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    rig.wait_exits(&card.id, 1).await;
    assert_eq!(state_of(&rig.card(&card.id).await), "ended");
}

/// A view whose receiving side is gone (the webview dropped its channel) is dropped by the core;
/// the session runs on to its own end.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_closed_terminal_channel_does_not_stop_the_session() {
    let _permit = permit().await;
    let rig = rig().await;
    let card = rig
        .generic_card("G", "generic-shell", &rig.work_dir("g"))
        .await;
    rig.start(&card.id).await;
    let frames = Frames::default();
    rig.core()
        .terminal_attach(
            TerminalAttachRequest {
                card_id: card.id.clone(),
                cols: 90,
                rows: 24,
            },
            Box::new(frames.clone()),
        )
        .await
        .unwrap();
    rig.wait_until("the view to receive output", || async {
        frames.has_output()
    })
    .await;
    frames.close();

    // The fake exits with code 3 on its own, seconds later: a failed card, not a stopped one.
    rig.wait_exits(&card.id, 1).await;
    let done = rig.card(&card.id).await;
    assert_eq!(state_of(&done), "failed");
    let exit = done.status.exit.as_ref().expect("an exit summary");
    assert_eq!(exit.code, Some(3));
    assert_eq!(exit.stop_requested_by, None);
}

/// Quit with live sessions asks first, stops nothing until confirmed, then stops them all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quit_with_live_sessions_asks_first_then_stops_them() {
    let _permit = permit().await;
    let rig = rig().await;
    // No live session: the app may exit at once.
    assert!(rig.core().request_quit().await);

    let cards = [
        rig.scenario_card("one", "app-quit", &rig.work_dir("one"))
            .await,
        rig.scenario_card("two", "app-quit", &rig.work_dir("two"))
            .await,
    ];
    for card in &cards {
        rig.start(&card.id).await;
    }
    for card in &cards {
        rig.wait_state(&card.id, "running").await;
    }

    assert!(!rig.core().request_quit().await);
    rig.wait_until("sy:quit-requested", || async {
        rig.events.all().iter().any(|e| {
            matches!(e, CoreEvent::QuitRequested(q)
                if q.live_session_count == 2 && q.card_ids.len() == 2)
        })
    })
    .await;

    // Unconfirmed: refused with a confirmation error, and nothing was stopped.
    let refused = rig
        .core()
        .app_quit(AppQuitRequest { confirmed: false })
        .await
        .expect_err("quit without confirmation is refused");
    assert_eq!(refused.code, ErrorCode::ConfirmationRequired);
    for card in &cards {
        assert_eq!(state_of(&rig.card(&card.id).await), "running");
        assert_eq!(rig.events.exits(&card.id), 0);
    }

    // Confirmed: every session is stopped by the quit, and ends as resumable.
    rig.core()
        .app_quit(AppQuitRequest { confirmed: true })
        .await
        .unwrap();
    for card in &cards {
        rig.wait_exits(&card.id, 1).await;
        let done = rig.card(&card.id).await;
        assert_eq!(state_of(&done), "ended");
        assert!(done.resumable && !done.restartable);
        assert_eq!(
            done.status.exit.as_ref().unwrap().stop_requested_by,
            Some(StopRequester::AppQuit)
        );
    }
}

/// After a relaunch the card is offered for resume by its CLI session ID, and the resume runs
/// `--resume <that id>`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relaunch_offers_resume_by_id() {
    let _permit = permit().await;
    let mut rig = rig().await;
    let card = rig
        .scenario_card("R", "happy-path", &rig.work_dir("r"))
        .await;
    let started = rig.start(&card.id).await;
    rig.wait_notifications(&card.id, NotificationKind::WaitingForMe, 2)
        .await;
    let cli_id = rig
        .core()
        .session_history(SessionHistoryRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap()
        .remove(0)
        .cli_session_id
        .expect("a Claude session has a CLI session ID");

    // The app dies with the session live; the next run restores the card as ended.
    let core = rig.core.take().expect("running");
    core.crash_for_test().await;
    rig.open_core().await;
    let restored = rig.card(&card.id).await;
    assert_eq!(state_of(&restored), "ended");
    assert!(restored.resumable, "a card with a session is resumable");

    let resumed = rig
        .core()
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
            prompt: None,
        })
        .await
        .unwrap();
    assert_eq!(resumed.session_id, started.session_id, "same session");
    assert_ne!(resumed.launch_id, started.launch_id, "a new launch");
    rig.wait_notifications(&card.id, NotificationKind::WaitingForMe, 1)
        .await;
    rig.type_text(&card.id, "/exit\r").await;
    rig.wait_exits(&card.id, 1).await;

    // The fake's state file records each launch's argv.
    let state_file = rig
        .tmpdir
        .join("switchyard-fake-cli")
        .join(format!("{cli_id}.state.json"));
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&state_file).expect("the fake's state file"))
            .unwrap();
    let launches = state["launches"].as_array().expect("launches");
    assert_eq!(launches.len(), 2, "two launches of the CLI session");
    let argv: Vec<&str> = launches[1]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a.as_str())
        .collect();
    let at = argv
        .iter()
        .position(|a| *a == "--resume")
        .expect("--resume");
    assert_eq!(argv[at + 1], cli_id);
    assert!(
        !argv.contains(&"--session-id"),
        "a resume does not start a session"
    );
    assert_eq!(launches[1]["cardId"], card.id.as_str());
}

/// A card's cost is the CLI's cumulative figure; resuming the session never sums launches, and
/// the board and view totals follow the card.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn totals_never_sum_across_launches_of_one_session() {
    let _permit = permit().await;
    let rig = rig().await;
    let card = rig
        .scenario_card("C", "happy-path", &rig.work_dir("c"))
        .await;
    rig.start(&card.id).await;
    rig.wait_notifications(&card.id, NotificationKind::WaitingForMe, 2)
        .await;
    rig.type_text(&card.id, "/exit\r").await;
    rig.wait_exits(&card.id, 1).await;

    let board_scope = CostScope::Board {
        board_id: rig.board.as_ref().unwrap().id.clone(),
    };
    let view = rig
        .core()
        .view_create(ViewCreateRequest {
            name: "All".into(),
            filter: CardFilter::default(),
            display: ViewDisplay::List,
        })
        .await
        .unwrap();
    let view_scope = CostScope::View { view_id: view.id };

    let first = rig.card(&card.id).await.cost_usd.expect("a cost");
    for scope in [&board_scope, &view_scope] {
        let total = rig
            .core()
            .costs_totals(CostsTotalsRequest {
                scope: scope.clone(),
            })
            .await
            .unwrap();
        assert!((total.usd - first).abs() < 1e-9, "{total:?} vs {first}");
        assert_eq!((total.card_count, total.cards_with_cost), (1, 1));
    }

    // Resume: the second launch's status lines carry the same cumulative figure.
    rig.core()
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
            prompt: None,
        })
        .await
        .unwrap();
    rig.wait_notifications(&card.id, NotificationKind::WaitingForMe, 3)
        .await;
    rig.type_text(&card.id, "/exit\r").await;
    rig.wait_exits(&card.id, 2).await;

    // happy-path ends at 0.0047; the resume scenario's cost step sets the cumulative 0.0062.
    // A sum over launches would be 0.0109.
    let second = rig.card(&card.id).await.cost_usd.expect("a cost");
    assert!(
        (second - 0.0062).abs() < 1e-9,
        "the card's cost after a resume is {second}, expected the CLI's cumulative 0.0062"
    );
    for scope in [board_scope, view_scope] {
        let total = rig
            .core()
            .costs_totals(CostsTotalsRequest { scope })
            .await
            .unwrap();
        assert!(
            (total.usd - second).abs() < 1e-9,
            "the total {} is not the card's cumulative cost {second}",
            total.usd
        );
    }
}

/// Two live cards on one in-place directory warn each other; the warning goes when the overlap
/// ends; a card in its own worktree of the same repository never conflicts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shared_working_directory_warning_appears_and_disappears() {
    let _permit = permit().await;
    let rig = rig().await;
    let repo = rig.repo("repo");

    let a = rig.scenario_card("A", "app-quit", &repo).await;
    let b = rig.scenario_card("B", "app-quit", &repo).await;
    rig.start(&a.id).await;
    rig.wait_state(&a.id, "running").await;
    assert!(
        notice_kinds(&rig.card(&a.id).await).is_empty(),
        "alone, no warning"
    );

    rig.start(&b.id).await;
    rig.wait_state(&b.id, "running").await;
    for card in [&a, &b] {
        rig.wait_until("the shared-directory notice", || async {
            notice_kinds(&rig.card(&card.id).await) == ["sharedWorkingDirectory"]
        })
        .await;
    }
    // The notice names the other card.
    let notices = rig.card(&a.id).await.notices.clone();
    let named = serde_json::to_value(&notices[0]).unwrap();
    assert_eq!(named["otherCardIds"], serde_json::json!([b.id]));

    // The overlap ends when B ends.
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: b.id.clone(),
        })
        .await
        .unwrap();
    rig.wait_exits(&b.id, 1).await;
    rig.wait_until("the notice to clear on A", || async {
        notice_kinds(&rig.card(&a.id).await).is_empty()
    })
    .await;

    // A card in a new worktree of the same repository does not conflict with A.
    let c = rig
        .create_card(switchyard_e2e::rig::CardSpec {
            title: "C".into(),
            draft: Some("@scenario app-quit".into()),
            generic_command: None,
            directories: vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: repo.to_string_lossy().into_owned(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some("e2e/wt-c".into()),
                base_ref: None,
            }],
        })
        .await;
    rig.start(&c.id).await;
    rig.wait_state(&c.id, "running").await;
    assert!(notice_kinds(&rig.card(&a.id).await).is_empty());
    assert!(notice_kinds(&rig.card(&c.id).await).is_empty());

    for id in [&a.id, &c.id] {
        rig.core()
            .session_stop(SessionStopRequest {
                card_id: id.clone(),
            })
            .await
            .unwrap();
    }
}

/// The settings files under the temp home are byte-identical after a full session, and
/// Switchyard wrote nothing else under the home (the fake writes only under its `TMPDIR`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_home_directory_is_left_alone() {
    let outcome = run_scenario("happy-path").await.unwrap();
    assert_eq!(outcome.settings_hash_before, outcome.settings_hash_after);
    assert_eq!(outcome.home_top_level, [".claude"]);
}

/// Known finding F1: when a Generic launch ends, the core calls `remove_dir` on the card's
/// working directory (`core/crates/app/src/session/task.rs`, the cleanup after `ProcessExited`:
/// a Generic launch writes no files, so the fallback of that call is `spec.cwd`). An empty
/// working directory therefore vanishes, and the card can no longer restart. The contract
/// (`adapter.md` section 9, "Touches nothing outside the files the launch wrote") says the
/// directory stays. This test passes while the bug exists and fails when it is fixed, so the
/// entry is removed deliberately.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn known_finding_f1_an_empty_working_directory_is_removed_after_a_generic_launch() {
    let _permit = permit().await;
    let rig = rig().await;
    let dir = rig.empty_work_dir("empty");
    let card = rig.generic_card("F1", "generic-relaunch", &dir).await;
    rig.start(&card.id).await;
    rig.wait_exits(&card.id, 1).await;
    let removed = !dir.exists();
    println!("E2E-FINDING F1 working directory removed after a Generic launch: {removed}");
    assert!(
        removed,
        "F1 looks fixed: the empty working directory survived the Generic launch. Delete this \
         test and the .keep workaround in Rig::work_dir"
    );
    let again = rig
        .core()
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
        })
        .await
        .expect_err("a restart finds the working directory gone");
    assert_eq!(again.code, ErrorCode::DirectoryNotFound);
}
