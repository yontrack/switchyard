//! `ExitSummary.reachedSessionStart` through the real adapter, relay and the fake CLI: the
//! `trust-declined` scenario (no hook before the exit) reads false and the card stays
//! restartable; the `happy-path` scenario reads true. Setup as in `smoke_fake_cli.rs`, which
//! explains the binaries it needs.
//!
//! One test on purpose (both scenarios run in it, one after the other): it copies the fake
//! binary before running it.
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
    std::env::current_exe()
        .ok()?
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("switchyard-fake-cli").is_file())
        .map(PathBuf::from)
}

/// Waits until `count` events satisfy `pred` (a 60 s budget, woken by each event).
async fn wait_count(events: &Events, count: usize, pred: impl Fn(&CoreEvent) -> bool) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let notified = events.1.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if events.0.lock().unwrap().iter().filter(|e| pred(e)).count() >= count {
            return;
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
async fn exit_summary_says_whether_the_launch_reached_its_session_start() {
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
    let fake = tmp.path().join("fake-cli");
    std::fs::copy(&fake_src, &fake).unwrap();

    let events = Arc::new(Events::default());
    let core = AppCore::open(AppCoreConfig {
        data_dir: data,
        relay_program: relay,
        parent_env: vec![
            (OsString::from("HOME"), home.clone().into_os_string()),
            (OsString::from("TMPDIR"), tmpdir.into_os_string()),
        ],
        path_override: Some(OsString::from("/usr/bin:/bin")),
        home_dir: home,
        managed_settings_dir: None,
        agent_policy: AgentPolicy::TestOnly {
            fake_cli: fake.clone(),
        },
        clock: ClockSource::Test(TestClock::new()),
        events: events.clone(),
        notifier: Arc::new(Quiet),
        dialogs: Arc::new(Quiet),
        github: None,
        power: None,
    })
    .await
    .unwrap();
    core.settings_update(SettingsUpdateRequest {
        patch: SettingsPatch {
            claude_path: Some(Some(fake.to_string_lossy().into_owned())),
            ..Default::default()
        },
    })
    .await
    .unwrap();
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

    let new_card = |scenario: &'static str| {
        let req = CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: scenario.into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: Some(format!("@scenario {scenario}")),
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: work.to_string_lossy().into_owned(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
            }]),
        };
        let core = &core;
        async move { core.card_create(req).await.unwrap() }
    };
    let start = |card_id: &str| {
        let req = SessionStartRequest {
            card_id: card_id.to_owned(),
            cols: 100,
            rows: 30,
        };
        let core = &core;
        async move { core.session_start(req).await.unwrap() }
    };
    let write = |card_id: &str, text: &str| {
        let req = SessionWriteRequest {
            card_id: card_id.to_owned(),
            data: base64::engine::general_purpose::STANDARD.encode(text),
        };
        let core = &core;
        async move { core.session_write(req).await.unwrap() }
    };
    let exited = |id: String| move |e: &CoreEvent| matches!(e, CoreEvent::SessionExited(x) if x.card_id == id);

    // The trust question is declined with Esc: no hook ever arrives, the process exits.
    let declined = new_card("trust-declined").await;
    start(&declined.id).await;
    write(&declined.id, "\u{1b}").await;
    wait_count(&events, 1, exited(declined.id.clone())).await;
    let declined = core
        .card_get(CardGetRequest {
            card_id: declined.id.clone(),
        })
        .await
        .unwrap();
    let exit = declined.status.exit.as_ref().expect("an exit summary");
    assert!(!exit.reached_session_start, "{exit:?}");
    assert!(declined.restartable, "{declined:?}");

    // A normal session reaches its SessionStart. The scenario's second Stop leaves the fake
    // waiting for `/exit`.
    let happy = new_card("happy-path").await;
    start(&happy.id).await;
    let id = happy.id.clone();
    wait_count(&events, 2, move |e| {
        matches!(e, CoreEvent::Notification(x)
            if x.card_id == id && x.kind == NotificationKind::WaitingForMe)
    })
    .await;
    write(&happy.id, "/exit\r").await;
    wait_count(&events, 1, exited(happy.id.clone())).await;
    let happy = core
        .card_get(CardGetRequest {
            card_id: happy.id.clone(),
        })
        .await
        .unwrap();
    let exit = happy.status.exit.as_ref().expect("an exit summary");
    assert!(exit.reached_session_start, "{exit:?}");
    drop(core);
}
