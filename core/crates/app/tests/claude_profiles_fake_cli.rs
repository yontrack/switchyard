//! `CLAUDE_CONFIG_DIR` through the real adapter, relay and the fake CLI (issue #20): the
//! variable the child sees is read back from the fake's state file (`fake-cli.md` section 1,
//! `launches[].claudeConfigDir`). Setup as in `smoke_fake_cli.rs`, which explains the binaries.
//!
//! One test on purpose: it copies the fake binary before running it, and the phases share one
//! core. Temporary directories only; the fake never reads or writes inside a profile directory.
#![cfg(unix)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde_json::Value;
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
    std::env::current_exe()
        .ok()?
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("switchyard-fake-cli").is_file())
        .map(PathBuf::from)
}

/// Waits until `check` holds over the events seen so far.
async fn until(events: &Events, what: &str, check: impl Fn(&[CoreEvent]) -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let notified = events.1.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if check(&events.0.lock().unwrap()) {
            return;
        }
        assert!(
            tokio::time::timeout_at(deadline, notified).await.is_ok(),
            "timed out waiting for {what}"
        );
    }
}

async fn exits(events: &Events, card_id: &str, n: usize) {
    until(events, "the session to exit", |all| {
        all.iter()
            .filter(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card_id))
            .count()
            >= n
    })
    .await;
}

/// `launches[].claudeConfigDir` of the session's state file, once it has `n` launches.
async fn launched_dirs(tmpdir: &Path, cli_session_id: &str, n: usize) -> Vec<Option<String>> {
    let path = tmpdir
        .join("switchyard-fake-cli")
        .join(format!("{cli_session_id}.state.json"));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(state) = serde_json::from_str::<Value>(&text)
            && let Some(launches) = state["launches"].as_array()
            && launches.len() >= n
        {
            return launches
                .iter()
                .map(|l| l["claudeConfigDir"].as_str().map(str::to_string))
                .collect();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no state file with {n} launches"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn cli_session_id(core: &AppCore, card_id: &str) -> String {
    core.session_history(SessionHistoryRequest {
        card_id: card_id.into(),
    })
    .await
    .unwrap()
    .remove(0)
    .cli_session_id
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_child_environment_follows_the_recorded_profile_directory() {
    let bins = bin_dir().expect(NOT_BUILT);
    let (fake_src, relay) = (
        bins.join("switchyard-fake-cli"),
        bins.join("switchyard-relay"),
    );
    assert!(fake_src.is_file() && relay.is_file(), "{NOT_BUILT}");
    let tmp = tempfile::tempdir().unwrap();
    let (home, work, tmpdir) = (
        tmp.path().join("home"),
        tmp.path().join("work"),
        tmp.path().join("tmp"),
    );
    let (dir_a, dir_b) = (tmp.path().join("profile-a"), tmp.path().join("profile-b"));
    for dir in [&home, &work, &tmpdir, &dir_a, &dir_b] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let fake = tmp.path().join("fake-cli");
    std::fs::copy(&fake_src, &fake).unwrap();

    let events = Arc::new(Events::default());
    let core = AppCore::open(AppCoreConfig {
        data_dir: tmp.path().join("data"),
        relay_program: relay,
        // A CLAUDE_CONFIG_DIR of the parent is dropped by the allowlist: a profile is the only way.
        parent_env: vec![
            (OsString::from("HOME"), home.clone().into_os_string()),
            (OsString::from("TMPDIR"), tmpdir.clone().into_os_string()),
            (
                OsString::from("CLAUDE_CONFIG_DIR"),
                home.join("inherited").into_os_string(),
            ),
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
    let card = |title: &str, prompt: &str| CardCreateRequest {
        remote_control: None,
        board_id: board.id.clone(),
        column_id: column.id.clone(),
        title: title.into(),
        model: None,
        permission_mode: None,
        to_index: None,
        draft_prompt: Some(prompt.into()),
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
    };
    let start = |card_id: &str| {
        core.session_start(SessionStartRequest {
            card_id: card_id.into(),
            cols: 100,
            rows: 30,
        })
    };
    let stop = |card_id: &str| {
        core.session_stop(SessionStopRequest {
            card_id: card_id.into(),
        })
    };
    let create_profile = |name: &str, dir: &Path| {
        core.claude_profile_create(ClaudeProfileCreateRequest {
            name: name.into(),
            config_dir: dir.to_string_lossy().into_owned(),
        })
    };
    let set_board = |profile: Option<&str>| {
        core.board_set_claude_profile(BoardSetClaudeProfileRequest {
            board_id: board.id.clone(),
            profile_id: profile.map(str::to_string),
        })
    };
    let (a, b) = (
        create_profile("A", &dir_a).await.unwrap(),
        create_profile("B", &dir_b).await.unwrap(),
    );
    let (a_dir, b_dir) = (
        dir_a.to_string_lossy().into_owned(),
        dir_b.to_string_lossy().into_owned(),
    );

    // 1. No profile: the child gets no CLAUDE_CONFIG_DIR, the parent's value is dropped.
    let plain = core
        .card_create(card("plain", "@scenario no-prompt"))
        .await
        .unwrap();
    start(&plain.id).await.unwrap();
    let cli = cli_session_id(&core, &plain.id).await;
    assert_eq!(launched_dirs(&tmpdir, &cli, 1).await, [None]);
    stop(&plain.id).await.unwrap();
    exits(&events, &plain.id, 1).await;

    // 2. The board's profile: recorded at the first launch, passed to the CLI.
    set_board(Some(&a.id)).await.unwrap();
    let pinned = core
        .card_create(card("pinned", "@scenario happy-path"))
        .await
        .unwrap();
    start(&pinned.id).await.unwrap();
    let cli = cli_session_id(&core, &pinned.id).await;
    assert_eq!(launched_dirs(&tmpdir, &cli, 1).await, [Some(a_dir.clone())]);
    let pinned_id = pinned.id.clone();
    let waiting = |n: usize| {
        let pinned_id = pinned_id.clone();
        until(&events, "the card to wait for the user", move |all| {
            all.iter()
                .filter(|e| matches!(e, CoreEvent::Notification(x) if x.card_id == pinned_id && x.kind == NotificationKind::WaitingForMe))
                .count()
                >= n
        })
    };
    waiting(2).await;
    core.session_write(SessionWriteRequest {
        card_id: pinned.id.clone(),
        data: base64::engine::general_purpose::STANDARD.encode("/exit\r"),
    })
    .await
    .unwrap();
    exits(&events, &pinned.id, 1).await;

    // 3. The board moves to B: a resume still passes A's directory (same state file, launch 2).
    set_board(Some(&b.id)).await.unwrap();
    let resumed = core
        .session_resume(SessionResumeRequest {
            card_id: pinned.id.clone(),
            cols: 100,
            rows: 30,
            prompt: None,
        })
        .await
        .unwrap();
    assert_eq!(
        launched_dirs(&tmpdir, &cli, 2).await,
        [Some(a_dir.clone()), Some(a_dir.clone())]
    );
    assert_eq!(resumed.status.state, SessionState::Starting);
    let detail = core
        .card_get(CardGetRequest {
            card_id: pinned.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(detail.claude_config_dir.as_deref(), Some(a_dir.as_str()));
    stop(&pinned.id).await.unwrap();
    exits(&events, &pinned.id, 2).await;

    // 4. A restart is a new session and takes the board's current profile (B). A card that
    // never reached `SessionStart` is restartable; stopping the trust dialog leaves it so.
    let restart = core
        .card_create(card("restart", "@scenario trust-declined"))
        .await
        .unwrap();
    start(&restart.id).await.unwrap();
    let first = cli_session_id(&core, &restart.id).await;
    assert_eq!(
        launched_dirs(&tmpdir, &first, 1).await,
        [Some(b_dir.clone())]
    );
    set_board(Some(&a.id)).await.unwrap();
    stop(&restart.id).await.unwrap();
    exits(&events, &restart.id, 1).await;
    let ended = core
        .card_get(CardGetRequest {
            card_id: restart.id.clone(),
        })
        .await
        .unwrap();
    assert!(ended.restartable, "{:?}", ended.status);
    start(&restart.id).await.unwrap();
    let second = cli_session_id(&core, &restart.id).await;
    assert_ne!(first, second);
    assert_eq!(
        launched_dirs(&tmpdir, &second, 1).await,
        [Some(a_dir.clone())]
    );
    stop(&restart.id).await.unwrap();
    exits(&events, &restart.id, 2).await;

    // 5. A missing directory: `directoryNotFound` naming the profile, nothing launched.
    std::fs::remove_dir_all(&dir_a).unwrap();
    let error = core
        .session_resume(SessionResumeRequest {
            card_id: pinned.id.clone(),
            cols: 100,
            rows: 30,
            prompt: None,
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::DirectoryNotFound);
    assert!(error.message.contains("\"A\""), "{}", error.message);
    let draft = core
        .card_create(card("draft", "@scenario no-prompt"))
        .await
        .unwrap();
    let error = start(&draft.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::DirectoryNotFound);
    let draft = core
        .card_get(CardGetRequest {
            card_id: draft.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(draft.status.state, SessionState::Draft);
    assert!(!draft.has_session);
    // The state file of the pinned session still has its two launches only.
    assert_eq!(launched_dirs(&tmpdir, &cli, 2).await.len(), 2);
    drop(core);
}
