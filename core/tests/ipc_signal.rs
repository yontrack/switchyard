//! SIGTERM is a clean quit (`commands.md` section 5), and the start-up scene's `openCard` and
//! `openDialog`.
//!
//! The signal is raised at this test process, so this file holds one signal test and nothing
//! else that could be hit by it. The mock runtime's exit is a recorded call, so what is tested
//! is that SIGTERM reaches the app's own exit with code 0, once; the sessions are stopped by
//! `on_exit` on the real `RunEvent::Exit` (tested in `ipc_quit.rs`).

mod common;

use common::*;
use serde_json::json;
use switchyard_lib::startup::Scene;

#[cfg(unix)]
#[test]
fn sigterm_exits_the_app_with_code_zero_and_a_second_one_is_ignored() {
    let h = Harness::new();
    h.assert_no_exit();
    // SAFETY: the app registered a SIGTERM handler in its set-up, so this does not kill us.
    assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
    assert_eq!(h.wait_exit(), 0);
    // A second SIGTERM during the stop is received and dropped: no second exit.
    assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
    std::thread::sleep(std::time::Duration::from_millis(300));
    h.assert_no_exit();
}

#[test]
fn the_snapshot_carries_the_scenes_open_card_and_dialog_and_a_failing_start_is_skipped() {
    let h = Harness::new();
    assert_eq!(h.ok0("app_snapshot")["startupCard"], json!(null));
    assert_eq!(h.ok0("app_snapshot")["startupDialog"], json!(null));
    drop(h);
    let h = Harness::with_scene(Scene {
        start: vec!["no-such-card".into()],
        open_card: Some("card-1".into()),
        open_dialog: Some(switchyard_model::StartupDialog::Settings {
            tab: switchyard_model::SettingsTab::Instructions,
        }),
        snapshot: None,
        ..Default::default()
    });
    assert_eq!(h.ok0("app_snapshot")["startupCard"], json!("card-1"));
    assert_eq!(
        h.ok0("app_snapshot")["startupDialog"],
        json!({"kind": "settings", "tab": "instructions"})
    );
    // The failed start did not stop the app.
    h.assert_no_exit();
}
