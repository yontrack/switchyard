//! ONE smoke test: `switchyard-fake-cli` launched through the real Claude Code adapter, the
//! real relay server and the real `switchyard-relay` binary, with a PATH that has no `claude`
//! and `AgentPolicy::TestOnly`. The full scenario suite is `core/crates/e2e`.
//!
//! The test needs the two binaries (`cargo test --workspace` builds them, or
//! `cargo build -p switchyard-fake-cli -p switchyard-relay`); found in
//! `SWITCHYARD_E2E_BIN_DIR` or the nearest ancestor of the test executable that holds them
//! (errata 28). Without them the test fails with the command that builds them: this crate
//! cannot build another package's binary, and a silent skip would hide a broken smoke test.
//!
//! This file holds a single test on purpose. It copies the fake binary before running it, and
//! on Linux an exec fails with ETXTBSY while another thread of the same process still holds the
//! copy open for writing; with one test there is no other thread forking meanwhile.
#![cfg(unix)]

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use switchyard_app::{
    AgentPolicy, AppCore, AppCoreConfig, ClockSource, CoreEvent, Dialogs, EventSink,
    SystemNotifier, TestClock,
};
use switchyard_model::*;
use switchyard_state::SessionState;

#[derive(Default)]
struct Events(Mutex<Vec<CoreEvent>>, tokio::sync::Notify);
impl EventSink for Events {
    fn emit(&self, event: CoreEvent) {
        self.0.lock().unwrap().push(event);
        self.1.notify_waiters();
    }
}
struct Quiet;
impl SystemNotifier for Quiet {
    fn show(&self, _: &str, _: &str) -> bool {
        true
    }
}
impl Dialogs for Quiet {
    fn pick_directory(&self, _: Option<&str>) -> Option<PathBuf> {
        None
    }
    fn pick_files(&self, _: Option<&str>) -> Vec<PathBuf> {
        Vec::new()
    }
    fn open_url(&self, _: &str) -> bool {
        false
    }
    fn app_exists(&self, _: &str) -> bool {
        false
    }
    fn open_in_terminal(&self, _: &str, _: &std::path::Path) -> bool {
        false
    }
}

const NOT_BUILT: &str = "switchyard-fake-cli and switchyard-relay are not built; run \
    `cargo build -p switchyard-fake-cli -p switchyard-relay` (cargo test --workspace builds both)";

fn bin_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SWITCHYARD_E2E_BIN_DIR") {
        return Some(PathBuf::from(dir));
    }
    // The profile directory (target/debug): the nearest ancestor of this executable that holds
    // the fake. (Cargo puts test executables in `deps/` or under `build/`.)
    std::env::current_exe()
        .ok()?
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("switchyard-fake-cli").is_file())
        .map(PathBuf::from)
}

async fn wait(events: &Events, pred: impl Fn(&CoreEvent) -> bool) -> CoreEvent {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let notified = events.1.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(found) = events.0.lock().unwrap().iter().find(|e| pred(e)).cloned() {
            return found;
        }
        assert!(
            tokio::time::timeout_at(deadline, notified).await.is_ok(),
            "timed out; saw {:?}",
            events
                .0
                .lock()
                .unwrap()
                .iter()
                .map(CoreEvent::name)
                .collect::<Vec<_>>()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fake_cli_runs_through_the_real_adapter_and_relay() {
    let bins = bin_dir().expect(NOT_BUILT);
    let (fake_src, relay) = (
        bins.join("switchyard-fake-cli"),
        bins.join("switchyard-relay"),
    );
    assert!(fake_src.is_file() && relay.is_file(), "{NOT_BUILT}");
    let tmp = tempfile::tempdir().unwrap();
    let (data, home, work, tmpdir) = (
        tmp.path().join("data"),
        tmp.path().join("home"),
        tmp.path().join("work"),
        tmp.path().join("tmp"),
    );
    for dir in [&home, &work, &tmpdir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    // A private copy of the fake, made before anything is run.
    let fake = tmp.path().join("fake-cli");
    std::fs::copy(&fake_src, &fake).unwrap();

    let events = Arc::new(Events::default());
    let clock = TestClock::new();
    let core = AppCore::open(AppCoreConfig {
        data_dir: data,
        relay_program: relay,
        parent_env: vec![
            (OsString::from("HOME"), home.clone().into_os_string()),
            (OsString::from("TMPDIR"), tmpdir.into_os_string()),
        ],
        // No `claude` anywhere on this PATH, and the policy refuses every program but the fake.
        path_override: Some(OsString::from("/usr/bin:/bin")),
        home_dir: home,
        managed_settings_dir: None,
        agent_policy: AgentPolicy::TestOnly {
            fake_cli: fake.clone(),
        },
        clock: ClockSource::Test(clock),
        events: events.clone(),
        notifier: Arc::new(Quiet),
        dialogs: Arc::new(Quiet),
        github: None,
        power: None,
    })
    .await
    .unwrap();

    // Without `claudePath` the Claude agent is unavailable; it is the fake once configured.
    assert!(!core.agents_list().await.unwrap()[0].available);
    core.settings_update(SettingsUpdateRequest {
        patch: SettingsPatch {
            claude_path: Some(Some(fake.to_string_lossy().into_owned())),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    let agent = core.agents_list().await.unwrap().remove(0);
    assert!(agent.available && agent.version.as_deref() == Some("2.1.326") && agent.version_tested);

    let board = core
        .board_create(BoardCreateRequest {
            name: "B".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let column = core
        .column_create(ColumnCreateRequest {
            board_id: board.id.clone(),
            name: "C".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let card = core
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: "smoke".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: Some("@scenario happy-path".into()),
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: work.to_string_lossy().into_owned(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
            }]),
            repository_ids: None,
        })
        .await
        .unwrap();
    let started = core
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
        })
        .await
        .unwrap();
    assert_eq!(started.status.state, SessionState::Starting);

    // The scenario's second Stop leaves the fake waiting for `/exit\r`: the card waits for us.
    let id = card.id.clone();
    let waiting = |n: usize| {
        let events = events.clone();
        let id = id.clone();
        async move {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                let notified = events.1.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                let count = events
                    .0
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|e| matches!(e, CoreEvent::Notification(x) if x.card_id == id && x.kind == NotificationKind::WaitingForMe))
                    .count();
                if count >= n {
                    return;
                }
                assert!(
                    tokio::time::timeout_at(deadline, notified).await.is_ok(),
                    "no second notification"
                );
            }
        }
    };
    waiting(2).await;
    let mid = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(mid.status.state, SessionState::WaitingForMe);
    let data = base64::engine::general_purpose::STANDARD.encode("/exit\r");
    core.session_write(SessionWriteRequest {
        card_id: card.id.clone(),
        data,
    })
    .await
    .unwrap();
    let end = wait(
        &events,
        |e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id),
    )
    .await;
    let CoreEvent::SessionExited(end) = end else {
        unreachable!()
    };
    assert_eq!(end.outcome, ExitOutcome::Ended);
    assert!(end.resumable && !end.restartable);

    let done = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(done.status.state, SessionState::Ended);
    assert_eq!(done.resolved_model.as_ref().unwrap().id, "fake-model");
    assert!(
        done.cost_usd.is_some_and(|c| (c - 0.0047).abs() < 1e-9),
        "{:?}",
        done.cost_usd
    );
    let kinds: Vec<_> = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            CoreEvent::Notification(n) if n.card_id == card.id => Some(n.kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            NotificationKind::WaitingForMe,
            NotificationKind::WaitingForMe
        ]
    );
    assert_eq!(core.delivery_counts_for_test(&card.id).rejected, 0);

    // Resume with no prompt: the card's machine is reused, so the launch starts at T52 and the
    // card reaches `waitingForMe` again with a third notification (errata 24).
    let resumed = core
        .session_resume(SessionResumeRequest {
            card_id: card.id.clone(),
            cols: 100,
            rows: 30,
            prompt: None,
        })
        .await
        .unwrap();
    assert_eq!(resumed.status.state, SessionState::Starting);
    waiting(3).await;
    let again = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(again.status.state, SessionState::WaitingForMe);
    core.session_write(SessionWriteRequest {
        card_id: card.id.clone(),
        data: base64::engine::general_purpose::STANDARD.encode("/exit\r"),
    })
    .await
    .unwrap();
    let exits = |events: &Events| {
        events
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id))
            .count()
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let notified = events.1.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if exits(&events) >= 2 {
            break;
        }
        assert!(
            tokio::time::timeout_at(deadline, notified).await.is_ok(),
            "the resumed session did not exit"
        );
    }
    let last = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(last.status.state, SessionState::Ended);
    assert_eq!(core.delivery_counts_for_test(&card.id).rejected, 0);
    drop(core);
}
