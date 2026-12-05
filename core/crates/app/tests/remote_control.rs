//! Remote Control per card (issue #12, `commands.md` section 4.7): the switch and its rules,
//! the launch name, `pending` and when it is typed, the grace period of the notice, and the
//! resets at a spawn and at an exit. The scripted adapter stands in for the CLI.

mod common;

use common::*;
use serde_json::json;
use switchyard_app::{CoreEvent, REMOTE_CONTROL_GRACE_MS};
use switchyard_model::*;
use switchyard_state::{CardNotice, SessionState};

/// `REMOTE_CONTROL_GRACE_MS` as the test clock takes it.
const GRACE: u64 = 30_000;

#[test]
fn the_grace_period_is_thirty_seconds() {
    assert_eq!(REMOTE_CONTROL_GRACE_MS, i64::try_from(GRACE).unwrap());
}

fn started() -> serde_json::Value {
    json!({"type":"sessionStarted","source":"startup"})
}

async fn detail(h: &Harness, id: &str) -> CardDetail {
    h.core()
        .card_get(CardGetRequest { card_id: id.into() })
        .await
        .unwrap()
}

async fn rc(h: &Harness, id: &str) -> RemoteControlStatus {
    detail(h, id).await.remote_control
}

async fn set_switch(h: &Harness, id: &str, on: bool) -> Result<CardDetail, CoreError> {
    h.core()
        .card_update(CardUpdateRequest {
            card_id: id.into(),
            patch: CardPatch {
                remote_control: Some(on),
                ..Default::default()
            },
        })
        .await
}

async fn create(h: &Harness, title: &str, remote_control: Option<bool>) -> CardDetail {
    let (board, column) = h.board().await;
    h.core()
        .card_create(CardCreateRequest {
            remote_control,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: title.into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: h.work.to_string_lossy().into_owned(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
            }]),
        })
        .await
        .unwrap()
}

async fn wait_processed(h: &Harness, card_id: &str, n: u64) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while h.core().delivery_counts_for_test(card_id).processed < n {
        assert!(
            tokio::time::Instant::now() < deadline,
            "bodies were not handled"
        );
        tokio::task::yield_now().await;
    }
}

/// The scripted CLI writes the first line typed into its terminal to `typed` and keeps running.
fn typing_script(h: &Harness) -> std::path::PathBuf {
    let typed = h.tmp.path().join("typed");
    h.adapter.set_script(&format!(
        "IFS= read -r line; printf '%s' \"$line\" > '{}'; sleep 60",
        typed.display()
    ));
    typed
}

async fn wait_typed(typed: &std::path::Path) -> String {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        if let Ok(text) = std::fs::read_to_string(typed)
            && !text.is_empty()
        {
            return text;
        }
        assert!(tokio::time::Instant::now() < deadline, "nothing was typed");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

async fn waiting_for_me(h: &Harness, id: &str) {
    assert_eq!(h.machine(id, started()), 204);
    h.events.wait_state(id, SessionState::WaitingForMe).await;
}

async fn running(h: &Harness, id: &str) {
    assert_eq!(h.machine(id, started()), 204);
    assert_eq!(
        h.machine(id, json!({"type":"promptSubmitted","subagent":false})),
        204
    );
    h.events.wait_state(id, SessionState::Running).await;
}

fn pending(on: Option<RemoteControlPending>) -> RemoteControlStatus {
    RemoteControlStatus {
        requested: on.is_some(),
        active: false,
        pending: on,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_card_takes_the_default_switch_and_a_generic_card_never_has_it() {
    let h = Harness::new().await;
    let off = create(&h, "off", None).await;
    assert_eq!(off.remote_control, RemoteControlStatus::default());

    h.core()
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                default_remote_control: Some(true),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    let on = create(&h, "on by default", None).await;
    assert!(on.remote_control.requested);
    assert!(!on.remote_control.active);
    assert_eq!(on.remote_control.pending, None);
    let explicit_off = create(&h, "explicit", Some(false)).await;
    assert!(!explicit_off.remote_control.requested);

    // The default never reaches a Generic card; an explicit true is refused.
    let (board, column) = h.board().await;
    let generic = |remote_control| CardCreateRequest {
        remote_control,
        board_id: board.id.clone(),
        column_id: column.id.clone(),
        title: "generic".into(),
        model: None,
        permission_mode: None,
        to_index: None,
        draft_prompt: None,
        agent: Some(AgentKind::Generic),
        generic_command: Some(vec!["/bin/sh".into()]),
        color: None,
        tag_ids: None,
        repository_ids: None,
        directories: None,
    };
    let card = h.core().card_create(generic(None)).await.unwrap();
    assert!(!card.remote_control.requested);
    let refused = h.core().card_create(generic(Some(true))).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidArgument);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_patch_follows_the_agent_rules() {
    let h = Harness::new().await;
    let card = create(&h, "switch", Some(true)).await;
    assert!(card.remote_control.requested);
    let off = set_switch(&h, &card.id, false).await.unwrap();
    assert!(!off.remote_control.requested);
    let on = set_switch(&h, &card.id, true).await.unwrap();
    assert!(on.remote_control.requested);

    // Changing the agent to generic switches it off.
    let generic = h
        .core()
        .card_update(CardUpdateRequest {
            card_id: card.id.clone(),
            patch: CardPatch {
                agent: Some(AgentKind::Generic),
                generic_command: Some(Some(vec!["/bin/sh".into()])),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(generic.agent, AgentKind::Generic);
    assert!(!generic.remote_control.requested);
    // And true on a generic card is refused, also together with the change.
    let refused = set_switch(&h, &card.id, true).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidArgument);
    assert!(!rc(&h, &card.id).await.requested);
    let again = set_switch(&h, &card.id, false).await.unwrap();
    assert!(!again.remote_control.requested);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_launch_carries_the_name_only_when_the_switch_is_on() {
    let h = Harness::new().await;
    let card = create(&h, &"T".repeat(80), Some(true)).await;
    h.start(&card.id).await;
    let name = h
        .adapter
        .last_remote_control_name
        .lock()
        .unwrap()
        .clone()
        .expect("launched");
    let id8: String = card.id.chars().take(8).collect();
    assert_eq!(name, Some(format!("{} \u{b7} {id8}", "T".repeat(60))));
    // A spawn starts not active, with the switch still on and nothing pending.
    assert_eq!(
        rc(&h, &card.id).await,
        RemoteControlStatus {
            requested: true,
            active: false,
            pending: None
        }
    );

    let plain = create(&h, "plain", Some(false)).await;
    h.start(&plain.id).await;
    assert_eq!(
        h.adapter.last_remote_control_name.lock().unwrap().clone(),
        Some(None)
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_on_a_live_card_is_typed_only_when_it_waits_for_me() {
    let h = Harness::new().await;
    let typed = typing_script(&h);
    let card = create(&h, "Fix login", Some(false)).await;
    h.start(&card.id).await;
    running(&h, &card.id).await;

    // Mid-turn: pending, nothing typed.
    let patched = set_switch(&h, &card.id, true).await.unwrap();
    assert_eq!(
        patched.remote_control,
        pending(Some(RemoteControlPending::Connect))
    );
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!typed.exists(), "typed during a turn");

    // The turn ends: the command is typed and pending is cleared.
    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    let line = wait_typed(&typed).await;
    let id8: String = card.id.chars().take(8).collect();
    assert_eq!(line, format!("/remote-control Fix login \u{b7} {id8}"));
    let after = rc(&h, &card.id).await;
    assert_eq!(after.pending, None);
    assert!(after.requested);

    // The CLI reports it connected.
    h.hook(&card.id, json!({"remoteControl": true}));
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardRemoteControl(x) if x.remote_control.active))
        .await;
    assert!(rc(&h, &card.id).await.active);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_while_waiting_types_at_once_and_off_opens_the_panel_only_when_active() {
    let h = Harness::new().await;
    let typed = typing_script(&h);
    let card = create(&h, "Waiting", Some(false)).await;
    h.start(&card.id).await;
    waiting_for_me(&h, &card.id).await;

    let patched = set_switch(&h, &card.id, true).await.unwrap();
    assert_eq!(patched.remote_control.pending, None, "typed at once");
    assert!(
        wait_typed(&typed)
            .await
            .starts_with("/remote-control Waiting")
    );

    // Off while not active: nothing to do.
    let off = set_switch(&h, &card.id, false).await.unwrap();
    assert_eq!(off.remote_control, RemoteControlStatus::default());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_off_an_active_card_opens_the_panel_when_it_waits() {
    let h = Harness::new().await;
    let typed = typing_script(&h);
    let card = create(&h, "Panel", Some(true)).await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    h.hook(&card.id, json!({"remoteControl": true}));
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardRemoteControl(x) if x.remote_control.active))
        .await;

    // Off while active, mid-turn: the panel is pending.
    let off = set_switch(&h, &card.id, false).await.unwrap();
    assert_eq!(
        off.remote_control,
        RemoteControlStatus {
            requested: false,
            active: true,
            pending: Some(RemoteControlPending::OpenPanel)
        }
    );
    // On again before it was typed: any other case is null.
    let on = set_switch(&h, &card.id, true).await.unwrap();
    assert_eq!(on.remote_control.pending, None);
    let off = set_switch(&h, &card.id, false).await.unwrap();
    assert_eq!(
        off.remote_control.pending,
        Some(RemoteControlPending::OpenPanel)
    );

    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    assert_eq!(wait_typed(&typed).await, "/remote-control");
    assert_eq!(rc(&h, &card.id).await.pending, None);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_satisfied_pending_command_is_cleared_and_never_typed() {
    let h = Harness::new().await;
    let typed = typing_script(&h);
    let card = create(&h, "Satisfied", Some(false)).await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    assert_eq!(
        set_switch(&h, &card.id, true).await.unwrap().remote_control,
        pending(Some(RemoteControlPending::Connect))
    );
    // The user typed /rc themselves: the CLI says it is connected.
    h.hook(&card.id, json!({"remoteControl": true}));
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardRemoteControl(x) if x.remote_control.active))
        .await;
    assert_eq!(
        rc(&h, &card.id).await,
        RemoteControlStatus {
            requested: true,
            active: true,
            pending: None
        }
    );
    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!typed.exists());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inactive_notice_waits_for_the_grace_period_and_clears() {
    let h = Harness::new().await;
    let card = create(&h, "Grace", Some(true)).await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    let inactive = |d: &CardDetail| d.notices.contains(&CardNotice::RemoteControlInactive);

    // Before the grace period: the status is reported, no notice.
    h.clock.advance(GRACE - 1_000).await;
    h.hook(&card.id, json!({"remoteControl": false}));
    wait_processed(&h, &card.id, 1).await;
    assert!(!inactive(&detail(&h, &card.id).await));

    // After it, the next report of inactive raises it.
    h.clock.advance(2_000).await;
    h.hook(&card.id, json!({"remoteControl": false}));
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::CardNotices(n) if n.notices.contains(&CardNotice::RemoteControlInactive))
        })
        .await;
    let raised = detail(&h, &card.id).await;
    assert!(inactive(&raised));
    assert!(raised.live_seq > 0);

    // Connected: cleared.
    h.hook(&card.id, json!({"remoteControl": true}));
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::CardNotices(n) if !n.notices.contains(&CardNotice::RemoteControlInactive))
        })
        .await;
    assert!(!inactive(&detail(&h, &card.id).await));

    // Raised again, then cleared by switching off.
    h.hook(&card.id, json!({"remoteControl": false}));
    let deadline = tokio::time::Instant::now() + WAIT;
    while !inactive(&detail(&h, &card.id).await) {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::task::yield_now().await;
    }
    let off = set_switch(&h, &card.id, false).await.unwrap();
    assert!(!inactive(&off));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_grace_period_of_a_typed_command_starts_when_it_is_typed() {
    let h = Harness::new().await;
    let typed = typing_script(&h);
    let card = create(&h, "Typed", Some(false)).await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    // Long after the spawn the switch goes on; the grace period does not count from the spawn.
    h.clock.advance(10 * GRACE).await;
    set_switch(&h, &card.id, true).await.unwrap();
    assert_eq!(h.machine(&card.id, json!({"type":"turnStopped"})), 204);
    h.events
        .wait_state(&card.id, SessionState::WaitingForMe)
        .await;
    wait_typed(&typed).await;
    h.clock.advance(5_000).await;
    h.hook(&card.id, json!({"remoteControl": false}));
    wait_processed(&h, &card.id, 1).await;
    assert!(
        !detail(&h, &card.id)
            .await
            .notices
            .contains(&CardNotice::RemoteControlInactive)
    );
    h.clock.advance(GRACE).await;
    h.hook(&card.id, json!({"remoteControl": false}));
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::CardNotices(n) if n.notices.contains(&CardNotice::RemoteControlInactive))
        })
        .await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_exit_resets_active_pending_and_the_notice() {
    let h = Harness::new().await;
    let card = create(&h, "Exit", Some(true)).await;
    h.start(&card.id).await;
    running(&h, &card.id).await;
    h.clock.advance(GRACE + 1_000).await;
    h.hook(&card.id, json!({"remoteControl": false}));
    h.events
        .wait_for(|e| {
            matches!(e, CoreEvent::CardNotices(n) if n.notices.contains(&CardNotice::RemoteControlInactive))
        })
        .await;
    h.hook(&card.id, json!({"remoteControl": true}));
    h.events
        .wait_for(|e| matches!(e, CoreEvent::CardRemoteControl(x) if x.remote_control.active))
        .await;
    set_switch(&h, &card.id, false).await.unwrap();
    assert_eq!(
        rc(&h, &card.id).await.pending,
        Some(RemoteControlPending::OpenPanel)
    );

    h.core()
        .session_stop(SessionStopRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    h.events.wait_state(&card.id, SessionState::Ended).await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id))
        .await;
    let ended = detail(&h, &card.id).await;
    assert_eq!(
        ended.remote_control,
        RemoteControlStatus {
            requested: false,
            active: false,
            pending: None
        }
    );
    assert!(!ended.notices.contains(&CardNotice::RemoteControlInactive));

    // The last event of the card's Remote Control says so.
    let last = h
        .events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::CardRemoteControl(x) if x.card_id == card.id => Some(x),
            _ => None,
        })
        .next_back()
        .unwrap();
    assert!(!last.remote_control.active);
    assert_eq!(last.remote_control.pending, None);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_summary_in_a_board_view_carries_remote_control() {
    let h = Harness::new().await;
    let card = create(&h, "View", Some(true)).await;
    let view = h
        .core()
        .board_get(BoardGetRequest {
            board_id: card.board_id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    assert!(view.cards.iter().any(|c| c.remote_control.requested));
    h.finish().await;
}
