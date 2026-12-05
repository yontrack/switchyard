//! Wire shapes of Remote Control (`commands.md` sections 3, 4.4 and 4.7, `events.md` section 3).

use serde_json::json;
use switchyard_model::{
    AdapterCapabilities, CardCreateRequest, CardPatch, CardRemoteControlEvent,
    RemoteControlPending, RemoteControlStatus, Settings, SettingsPatch,
};
use switchyard_state::CardNotice;

#[test]
fn the_status_is_camel_case_with_a_null_pending() {
    let status = RemoteControlStatus {
        requested: true,
        active: false,
        pending: None,
    };
    assert_eq!(
        serde_json::to_value(status).unwrap(),
        json!({"requested": true, "active": false, "pending": null})
    );
    for (pending, wire) in [
        (RemoteControlPending::Connect, "connect"),
        (RemoteControlPending::OpenPanel, "openPanel"),
    ] {
        let status = RemoteControlStatus {
            pending: Some(pending),
            ..status
        };
        let value = serde_json::to_value(status).unwrap();
        assert_eq!(value["pending"], wire);
        assert_eq!(
            serde_json::from_value::<RemoteControlStatus>(value).unwrap(),
            status
        );
    }
}

#[test]
fn the_notice_and_the_event_have_the_contract_shape() {
    assert_eq!(
        serde_json::to_value(CardNotice::RemoteControlInactive).unwrap(),
        json!({"kind": "remoteControlInactive"})
    );
    let event = CardRemoteControlEvent {
        seq: 7,
        card_id: "c".into(),
        remote_control: RemoteControlStatus::default(),
        at: 9,
    };
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        json!({
            "seq": 7,
            "cardId": "c",
            "remoteControl": {"requested": false, "active": false, "pending": null},
            "at": 9
        })
    );
}

#[test]
fn the_request_fields_are_optional_and_the_settings_default_is_off() {
    let patch: CardPatch = serde_json::from_value(json!({"remoteControl": true})).unwrap();
    assert_eq!(patch.remote_control, Some(true));
    assert_eq!(CardPatch::default().remote_control, None);
    let create: CardCreateRequest = serde_json::from_value(json!({
        "boardId": "b", "columnId": "c", "title": "t", "model": null, "permissionMode": null
    }))
    .unwrap();
    assert_eq!(create.remote_control, None);

    let settings = Settings::default();
    assert!(!settings.default_remote_control);
    assert_eq!(
        serde_json::to_value(&settings).unwrap()["defaultRemoteControl"],
        false
    );
    let next = settings
        .with_patch(&SettingsPatch {
            default_remote_control: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(next.default_remote_control);
}

#[test]
fn the_capability_is_on_the_wire() {
    let caps = AdapterCapabilities {
        hooks: true,
        resume: true,
        model_selection: true,
        permission_modes: true,
        additional_dirs: true,
        initial_prompt: true,
        cost: true,
        transcript: true,
        attachments: true,
        remote_control: true,
    };
    assert_eq!(serde_json::to_value(caps).unwrap()["remoteControl"], true);
}
