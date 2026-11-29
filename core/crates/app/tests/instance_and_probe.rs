//! Single instance per data directory, the probe cache, the untested-version notice and the
//! per-card serialisation of starts.

mod common;

use std::sync::atomic::Ordering;

use common::*;
use switchyard_app::AppCore;
use switchyard_model::*;
use switchyard_state::CardNotice;

#[tokio::test(flavor = "multi_thread")]
async fn a_second_instance_on_the_same_data_directory_is_refused_until_the_first_is_gone() {
    let mut h = Harness::new().await;
    let error = match AppCore::open_with(h.config(), h.deps()).await {
        Ok(_) => panic!("a second instance must not open"),
        Err(e) => e,
    };
    assert_eq!(error.code, ErrorCode::Storage);
    assert!(error.message.contains("another"), "{}", error.message);
    // Nothing of the first was touched: it still works.
    h.core()
        .boards_list(BoardsListRequest {
            include_archived: None,
        })
        .await
        .unwrap();
    // After it is dropped (a relaunch), the directory can be opened again.
    drop(h.core.take());
    h.open().await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_probe_runs_once_per_program_until_the_file_or_the_setting_changes() {
    let h = Harness::new().await;
    let program = h.tmp.path().join("cli");
    std::fs::write(&program, "one").unwrap();
    *h.adapter.probe_program.lock().unwrap() = program.clone();
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "probe").await;
    let calls = || h.adapter.probe_calls.load(Ordering::SeqCst);

    let first = h.start(&card.id).await;
    h.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    h.events
        .wait_for(|e| matches!(e, switchyard_app::CoreEvent::SessionExited(x) if x.launch_id == first.launch_id))
        .await;
    h.start(&card.id).await;
    h.core().agents_list().await.unwrap();
    h.core().app_snapshot().await.unwrap();
    assert_eq!(
        calls(),
        1,
        "start, restart, agents_list and app_snapshot share one probe"
    );

    // The program file changes (an upgrade in place): probed again.
    std::fs::write(&program, "a longer file").unwrap();
    h.core().agents_list().await.unwrap();
    assert_eq!(calls(), 2);
    h.core().agents_list().await.unwrap();
    assert_eq!(calls(), 2);

    // `claudePath` changes: probed again.
    h.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                claude_path: Some(Some("/bin/sh".into())),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    h.core().agents_list().await.unwrap();
    assert_eq!(calls(), 3);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_version_raises_the_untested_notice() {
    let h = Harness::new().await;
    *h.adapter.version_unreadable.lock().unwrap() = true;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "odd").await;
    let started = h.start(&card.id).await;
    assert!(
        started.warnings.iter().any(|w| matches!(
            w,
            CardNotice::CliVersionUntested { found, .. } if found == "unknown"
        )),
        "{:?}",
        started.warnings
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_concurrent_starts_of_one_card_run_once() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "race").await;
    let request = || SessionStartRequest {
        card_id: card.id.clone(),
        cols: 80,
        rows: 24,
    };
    let (a, b) = tokio::join!(
        h.core().session_start(request()),
        h.core().session_start(request())
    );
    let results = [a, b];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let failed = results.into_iter().find_map(Result::err).unwrap();
    assert_eq!(failed.code, ErrorCode::InvalidState);
    h.finish().await;
}
