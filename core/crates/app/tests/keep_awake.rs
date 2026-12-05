//! Keeping the computer awake while a session is working (`Settings.keepAwake`, issue #11),
//! observed through a recording `PowerControl`.

mod common;

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::{SettingsPatch, SettingsUpdateRequest};
use switchyard_state::SessionState;

/// The `sessions` of every `sy:keep-awake` so far, in order.
fn announced(h: &Harness) -> Vec<u32> {
    h.events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::KeepAwake(k) => Some(k.sessions),
            _ => None,
        })
        .collect()
}

async fn snapshot_sessions(h: &Harness) -> u32 {
    h.core().app_snapshot().await.unwrap().keep_awake_sessions
}

async fn set_keep_awake(h: &Harness, on: bool) {
    h.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                keep_awake: Some(on),
                ..Default::default()
            },
        })
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn held_while_a_session_works_and_released_while_it_waits_for_me() {
    let h = Harness::new().await;
    set_keep_awake(&h, true).await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "Awake").await;

    h.start(&card.id).await;
    h.power.wait_held(1).await;

    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"sessionStarted","source":"startup"})
        ),
        204
    );
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    h.power.wait_held(0).await;

    assert_eq!(
        h.machine(&card.id, json!({"type":"promptSubmitted","subagent":false})),
        204
    );
    h.events.wait_state(&card.id, SessionState::Running).await;
    h.power.wait_held(1).await;

    // A second working session raises the count.
    let other = h.card(&board, &column, "Other").await;
    h.start(&other.id).await;
    h.power.wait_held(2).await;

    // Switching the setting off releases at once.
    set_keep_awake(&h, false).await;
    h.power.wait_held(0).await;
    // And on again takes it back.
    set_keep_awake(&h, true).await;
    h.power.wait_held(2).await;
    assert_eq!(snapshot_sessions(&h).await, 2);

    // The UI is told each change once, in order.
    h.events.wait_for(|_| announced(&h).len() >= 6).await;
    assert_eq!(announced(&h), [1, 0, 1, 2, 0, 2]);
    assert_eq!(h.power.calls(), [1, 0, 1, 2, 0, 2]);

    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn never_held_while_the_setting_is_off() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "Asleep").await;
    h.start(&card.id).await;
    assert_eq!(
        h.machine(
            &card.id,
            json!({"type":"sessionStarted","source":"startup"})
        ),
        204
    );
    assert_eq!(
        h.machine(&card.id, json!({"type":"promptSubmitted","subagent":false})),
        204
    );
    h.events.wait_state(&card.id, SessionState::Running).await;
    assert!(
        h.power.calls().iter().all(|n| *n == 0),
        "{:?}",
        h.power.calls()
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn released_when_the_last_session_ends() {
    let h = Harness::new().await;
    set_keep_awake(&h, true).await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "Ends").await;
    h.start(&card.id).await;
    h.power.wait_held(1).await;
    h.core()
        .session_stop(switchyard_model::SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    h.events.wait_state(&card.id, SessionState::Ended).await;
    h.power.wait_held(0).await;
    h.finish().await;
}
