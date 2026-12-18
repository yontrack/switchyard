//! The IPC test rig: the production Tauri configuration (`switchyard_lib::build_app`) on
//! Tauri's mock runtime, with the real `tauri.conf.json` and capability file, a temporary data
//! directory and home, the fake CLI as the only agent, a PATH with no `claude`, and the real
//! relay. Everything goes through `get_ipc_response`: the same JSON the webview sends and gets.
//!
//! Not run on the mock runtime, because it has no webview: the real notification and dialog
//! plugins' native side (both are registered, but the core is handed recording doubles, so no
//! desktop notification is shown and no folder picker is opened), the real `Channel` transport
//! to JavaScript (a channel interceptor sees every message the real `Channel` would send to the
//! webview), and the window manager (`CloseRequested` is delivered by the mock runtime).
#![allow(dead_code)]

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use switchyard_app::{AgentPolicy, Dialogs, SystemNotifier};
use switchyard_lib::startup::Startup;
use switchyard_lib::{Overrides, build_app, on_run_event};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;
use tauri::{AppHandle, Listener, Manager, WebviewWindow};
use tempfile::TempDir;

/// The system directories only; no `claude` may be on it ([`assert_no_claude_on_path`]).
pub const TEST_PATH: &str = "/usr/bin:/bin";

/// The `sy:` events of `events.md` section 3.
pub const EVENT_NAMES: [&str; 10] = [
    "sy:card-status",
    "sy:card-notices",
    "sy:card-remote-control",
    "sy:session-metadata",
    "sy:session-exited",
    "sy:notification",
    "sy:focus-card",
    "sy:data-changed",
    "sy:quit-requested",
    "sy:keep-awake",
];

/// How long a wait for an event may take before the test fails. A wait returns as soon as the
/// event arrives; this only bounds a hang.
pub const WAIT: Duration = Duration::from_secs(90);

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Finds a built executable (`switchyard-fake-cli`, `switchyard-relay`): `SWITCHYARD_E2E_BIN_DIR`,
/// else the nearest ancestor of the test executable that holds it.
pub fn find_bin(name: &str) -> PathBuf {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    if let Some(dir) = std::env::var_os("SWITCHYARD_E2E_BIN_DIR") {
        let path = PathBuf::from(dir).join(&file);
        assert!(path.is_file(), "{} is missing", path.display());
        return path;
    }
    let exe = std::env::current_exe().expect("current_exe");
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            panic!(
                "{file} not found above {}; run `cargo build -p switchyard-fake-cli -p \
                 switchyard-relay` (cargo test --workspace builds both)",
                exe.display()
            )
        })
}

pub fn assert_no_claude_on_path() {
    for dir in TEST_PATH.split(':') {
        for name in ["claude", "claude.exe"] {
            assert!(
                !Path::new(dir).join(name).exists(),
                "`claude` is on the test PATH ({dir}); refusing to run"
            );
        }
    }
}

/// A notifier that records instead of showing a desktop notification.
#[derive(Default)]
pub struct RecordingNotifier(pub Mutex<Vec<(String, String)>>);

impl SystemNotifier for RecordingNotifier {
    fn show(&self, title: &str, body: &str) -> bool {
        self.0
            .lock()
            .unwrap()
            .push((title.to_owned(), body.to_owned()));
        true
    }
}

/// Folder picker with a scripted answer. No URL is ever opened.
pub struct ScriptedDialogs(pub Option<PathBuf>);

impl Dialogs for ScriptedDialogs {
    fn pick_directory(&self, _title: Option<&str>) -> Option<PathBuf> {
        self.0.clone()
    }
    fn pick_files(&self, _title: Option<&str>) -> Vec<PathBuf> {
        self.0.clone().into_iter().collect()
    }
    fn open_url(&self, _url: &str) -> bool {
        false
    }
    fn app_exists(&self, _: &str) -> bool {
        false
    }
    fn open_in_terminal(&self, _: &str, _: &std::path::Path) -> bool {
        false
    }
}

/// One message the real `Channel` sent: its callback id, its index, its JSON body.
#[derive(Debug, Clone)]
pub struct ChannelMessage {
    pub callback: u32,
    pub index: usize,
    pub body: Value,
}

/// One app at a time per test process. When the event loop is ready Tauri (a development
/// build, on macOS) sets the dock icon through AppKit, which is not thread-safe, and the mock
/// loop runs off the main thread: two apps doing that at once crash the process inside
/// CoreGraphics. Held for the life of a [`Harness`].
static ONE_APP_AT_A_TIME: Mutex<()> = Mutex::new(());

pub struct Harness {
    /// Released when the app has ended (`Drop for Harness` joins the event loop first).
    _one_at_a_time: std::sync::MutexGuard<'static, ()>,
    pub handle: AppHandle<MockRuntime>,
    pub webview: WebviewWindow<MockRuntime>,
    pub tmp: TempDir,
    pub data: PathBuf,
    pub home: PathBuf,
    pub fake: PathBuf,
    pub notifier: Arc<RecordingNotifier>,
    events_rx: Receiver<(String, Value)>,
    channel_rx: Receiver<ChannelMessage>,
    exit_rx: Receiver<i32>,
    stop: Arc<AtomicBool>,
    event_loop: Option<JoinHandle<()>>,
    /// Every event received so far, in order.
    pub log: Vec<(String, Value)>,
    /// Every channel message received so far, in order.
    pub frames: Vec<ChannelMessage>,
    next_channel: u32,
}

impl Harness {
    /// The production app on the mock runtime, the fake as the only agent. The app is built and
    /// its mock event loop (`App::run`, the production run-event handler) runs on its own thread,
    /// because the mock `App` is not `Send`; this thread talks to it through IPC only.
    pub fn new() -> Harness {
        Harness::with_scene(Default::default())
    }

    /// As [`Harness::new`], with a start-up scene (`SWITCHYARD_SCENE`, already parsed).
    pub fn with_scene(scene: switchyard_lib::startup::Scene) -> Harness {
        let guard = ONE_APP_AT_A_TIME
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_no_claude_on_path();
        let tmp = tempfile::Builder::new()
            .prefix("sy-ipc-")
            .tempdir()
            .expect("temp dir");
        let root = tmp.path().canonicalize().expect("canonical temp dir");
        let (data, home, tmpdir) = (root.join("data"), root.join("home"), root.join("tmp"));
        for dir in [&home, &tmpdir] {
            std::fs::create_dir_all(dir).expect("create dir");
        }
        let fake = find_bin("switchyard-fake-cli");
        let relay = find_bin("switchyard-relay");
        let notifier = Arc::new(RecordingNotifier::default());

        let (chan_tx, channel_rx) = channel::<ChannelMessage>();
        let (ev_tx, events_rx) = channel::<(String, Value)>();
        let (exit_tx, exit_rx) = channel::<i32>();
        let (ready_tx, ready_rx) = channel::<AppHandle<MockRuntime>>();
        let stop = Arc::new(AtomicBool::new(false));

        let overrides = Overrides {
            relay_program: Some(relay),
            parent_env: Some(vec![
                (OsString::from("HOME"), home.clone().into_os_string()),
                (OsString::from("TMPDIR"), tmpdir.into_os_string()),
            ]),
            path_override: Some(OsString::from(TEST_PATH)),
            home_dir: Some(home.clone()),
            notifier: Some(notifier.clone()),
            dialogs: Some(Arc::new(ScriptedDialogs(None))),
            // The test-mode policy: GitHub is unavailable, the real `gh` never runs.
            github: None,
            no_menu: true,
            exit: Some({
                let exit_tx = Mutex::new(exit_tx);
                Arc::new(move |code| {
                    let _ = exit_tx.lock().unwrap().send(code);
                })
            }),
        };
        let startup = Startup {
            data_dir: Some(data.clone()),
            policy: AgentPolicy::TestOnly {
                fake_cli: fake.clone(),
            },
            scene,
        };
        let stop_flag = stop.clone();
        let event_loop = std::thread::Builder::new()
            .name("mock-event-loop".into())
            .spawn(move || {
                let chan_tx = Mutex::new(chan_tx);
                let builder =
                    mock_builder().channel_interceptor(move |_webview, callback, index, body| {
                        let body = match body {
                            InvokeResponseBody::Json(text) => {
                                serde_json::from_str(text).expect("a frame is JSON")
                            }
                            InvokeResponseBody::Raw(_) => panic!("a terminal frame must be JSON"),
                        };
                        let _ = chan_tx.lock().unwrap().send(ChannelMessage {
                            callback: callback.0,
                            index,
                            body,
                        });
                        true
                    });
                let app = build_app(builder, switchyard_lib::context(), startup, overrides)
                    .expect("the production configuration builds on the mock runtime");
                for name in EVENT_NAMES {
                    let tx: Sender<(String, Value)> = ev_tx.clone();
                    app.listen(name, move |event| {
                        let payload =
                            serde_json::from_str(event.payload()).expect("payload is JSON");
                        let _ = tx.send((name.to_owned(), payload));
                    });
                }
                // `run` sets the app up (the core opens, the window of `tauri.conf.json`,
                // label "main", is created) and then loops, one message per second.
                app.run(move |handle, event| {
                    match &event {
                        tauri::RunEvent::Ready => {
                            let _ = ready_tx.send(handle.clone());
                        }
                        // Test teardown: let the exit through instead of running the quit flow.
                        tauri::RunEvent::ExitRequested { .. }
                            if stop_flag.load(Ordering::SeqCst) =>
                        {
                            return;
                        }
                        _ => {}
                    }
                    on_run_event(handle, event);
                });
            })
            .expect("spawn the event loop");
        let handle = match ready_rx.recv_timeout(Duration::from_secs(60)) {
            Ok(handle) => handle,
            Err(_) => match event_loop.join() {
                Err(panic) => std::panic::resume_unwind(panic),
                Ok(()) => panic!("the app ended before it was ready"),
            },
        };
        let webview = handle
            .get_webview_window("main")
            .expect("the configured main window exists");
        Harness {
            _one_at_a_time: guard,
            handle,
            webview,
            tmp,
            data,
            home,
            fake,
            notifier,
            events_rx,
            channel_rx,
            exit_rx,
            stop,
            event_loop: Some(event_loop),
            log: Vec::new(),
            frames: Vec::new(),
            next_channel: 1,
        }
    }

    /// Waits for the app to ask the process to exit (the quit flow's last step) and returns the
    /// exit code.
    pub fn wait_exit(&self) -> i32 {
        self.exit_rx
            .recv_timeout(WAIT)
            .expect("the app never asked to exit")
    }

    /// Asserts that no exit was requested.
    pub fn assert_no_exit(&self) {
        assert!(self.exit_rx.try_recv().is_err(), "an exit was requested");
    }

    fn request(cmd: &str, body: Value) -> InvokeRequest {
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(any(windows, target_os = "android")) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        }
    }

    /// The raw IPC call: the command name and the JSON arguments object, as `invoke` sends.
    pub fn raw(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(&self.webview, Self::request(cmd, args))
            .map(|body| body.deserialize::<Value>().expect("the response is JSON"))
    }

    /// `invoke(cmd, { req })`.
    pub fn call(&self, cmd: &str, req: Value) -> Result<Value, Value> {
        self.raw(cmd, json!({ "req": req }))
    }

    /// A command without a request: `invoke(cmd)`.
    pub fn call0(&self, cmd: &str) -> Result<Value, Value> {
        self.raw(cmd, json!({}))
    }

    pub fn ok(&self, cmd: &str, req: Value) -> Value {
        self.call(cmd, req)
            .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
    }

    pub fn ok0(&self, cmd: &str) -> Value {
        self.call0(cmd)
            .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
    }

    /// `invoke('terminal_attach', { req, onFrame: channel })` with a real `Channel` whose
    /// messages the interceptor collects into `frames`. Returns the result and the channel id.
    pub fn attach(&mut self, req: Value) -> (Result<Value, Value>, u32) {
        self.attach_with("terminal_attach", req)
    }

    /// [`Harness::attach`] for either command that takes a channel (`terminal_attach`,
    /// `shell_attach`).
    pub fn attach_with(&mut self, cmd: &str, req: Value) -> (Result<Value, Value>, u32) {
        let id = self.next_channel;
        self.next_channel += 1;
        let result = self.raw(
            cmd,
            json!({ "req": req, "onFrame": format!("__CHANNEL__:{id}") }),
        );
        (result, id)
    }

    /// Moves everything received so far into `log` and `frames`.
    pub fn drain(&mut self) {
        while let Ok(e) = self.events_rx.try_recv() {
            self.log.push(e);
        }
        while let Ok(m) = self.channel_rx.try_recv() {
            self.frames.push(m);
        }
    }

    /// Waits until `done(&log, &frames)` holds, receiving events and frames as they arrive.
    pub fn wait_for(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&[(String, Value)], &[ChannelMessage]) -> bool,
    ) {
        let deadline = Instant::now() + timeout;
        loop {
            self.drain();
            if done(&self.log, &self.frames) {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!(
                    "timed out waiting for {what}; events so far: {:?}",
                    self.log.iter().map(summary).collect::<Vec<_>>()
                );
            }
            // Block on the event queue; frames are picked up at the next turn, so a short
            // bounded wait (not a sleep: it returns the moment an event arrives).
            match self
                .events_rx
                .recv_timeout(left.min(Duration::from_millis(50)))
            {
                Ok(e) => self.log.push(e),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("the event listeners are gone"),
            }
        }
    }

    /// Events of one name, in order.
    pub fn events(&self, name: &str) -> Vec<&Value> {
        self.log
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v)
            .collect()
    }

    /// Waits for a `sy:card-status` of `card_id` in `state`.
    pub fn wait_state(&mut self, card_id: &str, state: &str) {
        let id = card_id.to_owned();
        let st = state.to_owned();
        self.wait_for(&format!("{state} of {card_id}"), WAIT, move |log, _| {
            log.iter().any(|(n, v)| {
                n == "sy:card-status"
                    && v["cardId"] == id.as_str()
                    && v["status"]["state"] == st.as_str()
            })
        });
    }

    /// A board and a card with `draft` and an in-place primary directory, the fake
    /// as `claudePath`. Returns (card id, working directory).
    pub fn card_with_draft(&self, draft: &str) -> (String, PathBuf) {
        let fake = self.fake.to_string_lossy().into_owned();
        self.ok(
            "settings_update",
            json!({ "patch": { "claudePath": fake } }),
        );
        let board = self.ok("board_create", json!({ "name": "IPC" }));
        let work = self.tmp.path().canonicalize().unwrap().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let card = self.ok(
            "card_create",
            json!({
                "boardId": board["id"],
                "title": "Happy",
                "model": null,
                "permissionMode": null,
                "draftPrompt": draft,
                "directories": [
                    { "role": "primary", "path": work.to_string_lossy(), "mode": "inPlace" }
                ],
            }),
        );
        (card["id"].as_str().unwrap().to_owned(), work)
    }
}

impl Drop for Harness {
    /// Ends the mock event loop: with `stop` set the run-event handler lets the exit through,
    /// and destroying the only window asks for it. Joins, so the core (and the sessions it
    /// owns) is gone before the temporary tree is removed.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.webview.destroy();
        if let Some(event_loop) = self.event_loop.take() {
            let _ = event_loop.join();
        }
    }
}

/// One line per event, for failure messages: the name and the card state, never a payload.
pub fn summary((name, v): &(String, Value)) -> String {
    match v["status"]["state"].as_str() {
        Some(state) => format!("{name}:{state}"),
        None => name.clone(),
    }
}

/// `fixtures/contract/<file>` parsed.
pub fn fixture(file: &str) -> Value {
    let path = repo_root().join("fixtures/contract").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The cases of a fixture file: (name, value).
pub fn fixture_cases(file: &str) -> Vec<(String, Value)> {
    fixture(file)
        .as_array()
        .unwrap_or_else(|| panic!("{file} is not an array"))
        .iter()
        .map(|c| (c["name"].as_str().unwrap().to_owned(), c["value"].clone()))
        .collect()
}

/// The names in the `COMMAND_NAMES` object of `ui/src/core/names.ts`, parsed from the text.
pub fn ui_command_names() -> Vec<String> {
    let text = std::fs::read_to_string(repo_root().join("ui/src/core/names.ts"))
        .expect("read ui/src/core/names.ts");
    let body = text
        .split("export const COMMAND_NAMES = {")
        .nth(1)
        .expect("COMMAND_NAMES in names.ts")
        .split("} as const")
        .next()
        .unwrap();
    let mut seen = HashSet::new();
    let names: Vec<String> = body
        .lines()
        .filter_map(|line| {
            let (_, value) = line.split_once(':')?;
            let name = value.trim().trim_end_matches(',').trim_matches('\'');
            (!name.is_empty()).then(|| name.to_owned())
        })
        .collect();
    for n in &names {
        assert!(seen.insert(n.clone()), "{n} is listed twice in names.ts");
    }
    names
}
