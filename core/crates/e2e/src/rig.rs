//! One isolated test environment: temp data dir, temp home, temp `TMPDIR`, a PATH with no
//! `claude`, the built fake CLI and relay, a test clock and the collecting doubles
//! (`fake-cli.md` sections 6 and 7).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use switchyard_app::{
    AgentPolicy, AppCore, AppCoreConfig, ClockSource, CoreEvent, EventSink, SystemNotifier,
    TestClock,
};
use switchyard_model::*;
use tempfile::TempDir;

use crate::events::{Collector, Recorder, ScriptedDialogs};

pub const NOT_BUILT: &str = "switchyard-fake-cli and switchyard-relay are not built; run \
    `cargo build -p switchyard-fake-cli -p switchyard-relay` (cargo test --workspace builds both)";

/// The PATH every core in the harness gets: the system directories only. `git` lives there on
/// macOS. No `claude` may be on it ([`assert_no_claude_on_path`]).
pub const TEST_PATH: &str = "/usr/bin:/bin";

/// Finds a built executable: `SWITCHYARD_E2E_BIN_DIR`, else the nearest ancestor of the test
/// executable that holds it (errata 28).
pub fn find_bin(name: &str) -> PathBuf {
    try_find_bin(name).unwrap_or_else(|| panic!("{name} not found. {NOT_BUILT}"))
}

/// Like [`find_bin`], but `None` when the executable is not built.
pub fn try_find_bin(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    if let Some(dir) = std::env::var_os("SWITCHYARD_E2E_BIN_DIR") {
        let path = PathBuf::from(dir).join(&file);
        assert!(path.is_file(), "{} is missing. {NOT_BUILT}", path.display());
        return Some(path);
    }
    let exe = std::env::current_exe().expect("current_exe");
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// Fails if `claude` resolves on [`TEST_PATH`]. Called before the first test of a process.
pub fn assert_no_claude_on_path() {
    for dir in TEST_PATH.split(':') {
        for name in ["claude", "claude.exe"] {
            assert!(
                !Path::new(dir).join(name).exists(),
                "`claude` is on the harness PATH ({dir}); refusing to run: the end-to-end suite \
                 must never be able to start the real CLI"
            );
        }
    }
}

/// Every copy of the fake takes the write side, every spawn the read side (the contract's
/// copied-binary mechanism; an exec of a file still open for writing fails with ETXTBSY on
/// Linux, so no thread of this process may fork while a copy is being written).
pub static EXEC_LOCK: RwLock<()> = RwLock::new(());

/// The harness's temp tree and the pieces an `AppCore` is built from.
pub struct Rig {
    pub tmp: TempDir,
    pub data: PathBuf,
    pub home: PathBuf,
    pub tmpdir: PathBuf,
    /// The fake the core is allowed to start (the shared build, or a private copy).
    pub fake: PathBuf,
    pub relay: PathBuf,
    pub clock: TestClock,
    pub events: Arc<Collector>,
    pub notifier: Arc<Recorder>,
    pub core: Option<AppCore>,
    pub board: Option<Board>,
    pub column: Option<Column>,
}

impl Rig {
    /// Builds the tree, optionally with a private copy of the fake whose sidecar reports
    /// `fake_version`, and opens the first `AppCore`.
    pub async fn new(fake_version: Option<&str>) -> Rig {
        assert_no_claude_on_path();
        let tmp = tempfile::Builder::new()
            .prefix("sy-e2e-")
            .tempdir()
            .expect("temp dir");
        let root = tmp.path().canonicalize().expect("canonical temp dir");
        let (data, home, tmpdir) = (root.join("data"), root.join("home"), root.join("tmp"));
        for dir in [&home, &tmpdir] {
            std::fs::create_dir_all(dir).expect("create dir");
        }
        let shared_fake = find_bin("switchyard-fake-cli");
        let relay = find_bin("switchyard-relay");
        let fake = match fake_version {
            None => shared_fake,
            Some(version) => {
                let dir = root.join("fake-copy");
                std::fs::create_dir_all(&dir).expect("create dir");
                let copy = dir.join("switchyard-fake-cli");
                {
                    let _w = EXEC_LOCK.write().unwrap_or_else(|e| e.into_inner());
                    std::fs::copy(&shared_fake, &copy).expect("copy the fake");
                }
                let sidecar = serde_json::json!({ "version": version });
                std::fs::write(
                    dir.join("switchyard-fake-cli.config.json"),
                    serde_json::to_vec(&sidecar).expect("sidecar"),
                )
                .expect("write sidecar");
                copy
            }
        };
        let mut rig = Rig {
            tmp,
            data,
            home,
            tmpdir,
            fake,
            relay,
            clock: TestClock::new(),
            events: Arc::new(Collector::default()),
            notifier: Arc::new(Recorder::default()),
            core: None,
            board: None,
            column: None,
        };
        rig.open_core().await;
        rig
    }

    /// A rig whose fake is a wrapper script that records every launch's argv (see
    /// [`Rig::launch_argvs`]) and then runs the shared fake with the issue context line of
    /// `commands.md` section 4.12 taken out of the prompt: the fake accepts only a prompt of the
    /// form `@scenario <name>` (`fake-cli.md` section 2), and an imported card's fresh launch
    /// puts `Issue: ...` and a blank line before it; a launch with attachments appends a blank
    /// line and `Attached files:` (section 4.13), cut off too. The `--version` probe is not recorded.
    pub async fn with_argv_recorder() -> Rig {
        let mut rig = Rig::new(None).await;
        if let Some(core) = rig.core.take() {
            drop(core);
        }
        let root = rig.root();
        let dir = root.join("fake-wrapper");
        let log = root.join("argv");
        std::fs::create_dir_all(&dir).expect("create dir");
        std::fs::create_dir_all(&log).expect("create dir");
        let wrapper = dir.join("switchyard-fake-cli");
        let quote = |p: &Path| p.to_string_lossy().replace('\'', "'\\''");
        let script = format!(
            r#"#!/bin/bash
log='{log}'
if [ "$1" != "--version" ]; then
  n=$(ls "$log" | wc -l | tr -d ' ')
  : > "$log/$n.tmp"
  for a in "$@"; do printf '%s\0' "$a" >> "$log/$n.tmp"; done
  mv "$log/$n.tmp" "$log/$n"
fi
args=()
for a in "$@"; do
  a="${{a%%$'\n\nAttached files:'*}}"
  case "$a" in
    "Issue: "*)
      rest="${{a#*$'\n\n'}}"
      if [ "$rest" != "$a" ]; then args+=("$rest"); fi
      ;;
    *) args+=("$a") ;;
  esac
done
exec '{real}' "${{args[@]}}"
"#,
            log = quote(&log),
            real = quote(&rig.fake),
        );
        {
            let _w = EXEC_LOCK.write().unwrap_or_else(|e| e.into_inner());
            std::fs::write(&wrapper, script).expect("write the wrapper");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod the wrapper");
            }
        }
        rig.fake = wrapper;
        rig.open_core().await;
        rig
    }

    /// The argv of every launch through the [`Rig::with_argv_recorder`] wrapper, oldest first.
    pub fn launch_argvs(&self) -> Vec<Vec<String>> {
        let log = self.root().join("argv");
        let mut out = Vec::new();
        for n in 0.. {
            let Ok(bytes) = std::fs::read(log.join(n.to_string())) else {
                break;
            };
            out.push(
                bytes
                    .split(|b| *b == 0)
                    .filter(|a| !a.is_empty())
                    .map(|a| String::from_utf8_lossy(a).into_owned())
                    .collect(),
            );
        }
        out
    }

    pub fn root(&self) -> PathBuf {
        self.tmp.path().canonicalize().expect("canonical temp dir")
    }

    /// The core's configuration for this tree.
    pub fn config(&self) -> AppCoreConfig {
        let events: Arc<dyn EventSink> = self.events.clone();
        let notifier: Arc<dyn SystemNotifier> = self.notifier.clone();
        AppCoreConfig {
            data_dir: self.data.clone(),
            relay_program: self.relay.clone(),
            parent_env: vec![
                (OsString::from("HOME"), self.home.clone().into_os_string()),
                (
                    OsString::from("TMPDIR"),
                    self.tmpdir.clone().into_os_string(),
                ),
            ],
            path_override: Some(OsString::from(TEST_PATH)),
            home_dir: self.home.clone(),
            managed_settings_dir: None,
            agent_policy: AgentPolicy::TestOnly {
                fake_cli: self.fake.clone(),
            },
            clock: ClockSource::Test(self.clock.clone()),
            events,
            notifier,
            dialogs: Arc::new(ScriptedDialogs(None)),
            github: None,
            power: None,
        }
    }

    /// Opens an `AppCore` on the data directory with a clone of the same test clock, and
    /// replaces the collecting sink (a new app run restarts `seq`, events.md section 2).
    pub async fn open_core(&mut self) {
        assert!(
            self.core.is_none(),
            "drop the running app before opening another"
        );
        self.events = Arc::new(Collector::default());
        self.notifier = Arc::new(Recorder::default());
        let core = AppCore::open(self.config())
            .await
            .unwrap_or_else(|e| panic!("AppCore::open failed: {e:?}"));
        self.core = Some(core);
    }

    pub fn core(&self) -> &AppCore {
        self.core.as_ref().expect("the app is running")
    }

    /// Sets `claudePath` to the fake (the contract's first step), then creates the board and
    /// column the cards go on.
    pub async fn prepare_board(&mut self) {
        let fake = self.fake.to_string_lossy().into_owned();
        self.core()
            .settings_update(SettingsUpdateRequest {
                patch: SettingsPatch {
                    claude_path: Some(Some(fake)),
                    ..Default::default()
                },
            })
            .await
            .expect("settings_update claudePath");
        let board = self
            .core()
            .board_create(BoardCreateRequest {
                name: "E2E".into(),
                repositories: None,
            })
            .await
            .expect("board_create");
        let column = self
            .core()
            .column_create(ColumnCreateRequest {
                board_id: board.id.clone(),
                name: "Work".into(),
                to_index: None,
            })
            .await
            .expect("column_create");
        self.board = Some(board);
        self.column = Some(column);
    }

    /// A card on the rig's board with one in-place primary directory.
    pub async fn create_card(&self, spec: CardSpec) -> CardDetail {
        self.create_card_with(spec, None).await
    }

    /// `create_card` with the card's Remote Control switch given (`None`: the default).
    pub async fn create_card_with(
        &self,
        spec: CardSpec,
        remote_control: Option<bool>,
    ) -> CardDetail {
        let board = self.board.as_ref().expect("board");
        let column = self.column.as_ref().expect("column");
        self.core()
            .card_create(CardCreateRequest {
                board_id: board.id.clone(),
                column_id: column.id.clone(),
                title: spec.title,
                model: None,
                permission_mode: None,
                to_index: None,
                draft_prompt: spec.draft,
                agent: spec.generic_command.as_ref().map(|_| AgentKind::Generic),
                generic_command: spec.generic_command,
                color: None,
                tag_ids: None,
                repository_ids: None,
                directories: Some(spec.directories),
                remote_control,
            })
            .await
            .unwrap_or_else(|e| panic!("card_create failed: {e:?}"))
    }

    /// A fresh, empty working directory under the temp tree.
    pub fn work_dir(&self, name: &str) -> PathBuf {
        let dir = self.root().join("work").join(name);
        std::fs::create_dir_all(&dir).expect("create work dir");
        dir
    }

    /// Plants the owner-style settings files under the temp home so a test can prove they
    /// are left untouched. Benign contents: no hooks, no status line.
    pub fn plant_home_settings(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let dir = self.home.join(".claude");
        std::fs::create_dir_all(&dir).expect("create .claude");
        let files = [
            ("settings.json", br#"{"theme":"dark"}"#.to_vec()),
            ("settings.local.json", br#"{"verbose":false}"#.to_vec()),
        ];
        files
            .into_iter()
            .map(|(name, bytes)| {
                let path = dir.join(name);
                std::fs::write(&path, &bytes).expect("write settings");
                (path, bytes)
            })
            .collect()
    }

    /// Every file under `<home>/.claude` with its bytes, sorted by path.
    pub fn home_claude_files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        collect_files(&self.home.join(".claude"), &mut out);
        out.sort();
        out
    }
}

fn collect_files(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if let Ok(bytes) = std::fs::read(&path) {
            out.push((path, bytes));
        }
    }
}

/// Helpers for the cross-cutting tests, which drive the core by hand.
impl Rig {
    /// A card running scenario `name` through the Claude agent (the fake), in `dir`.
    pub async fn scenario_card(&self, title: &str, scenario: &str, dir: &Path) -> CardDetail {
        self.create_card(CardSpec {
            title: title.to_owned(),
            draft: Some(format!("@scenario {scenario}")),
            generic_command: None,
            directories: vec![in_place(dir)],
        })
        .await
    }

    /// A Generic card running scenario `name` of the fake.
    pub async fn generic_card(&self, title: &str, scenario: &str, dir: &Path) -> CardDetail {
        self.create_card(CardSpec {
            title: title.to_owned(),
            draft: None,
            generic_command: Some(vec![
                self.fake.to_string_lossy().into_owned(),
                "--generic".to_owned(),
                "--scenario".to_owned(),
                scenario.to_owned(),
            ]),
            directories: vec![in_place(dir)],
        })
        .await
    }

    pub async fn start(&self, card_id: &str) -> SessionStartResult {
        self.core()
            .session_start(SessionStartRequest {
                card_id: card_id.to_owned(),
                cols: 100,
                rows: 30,
            })
            .await
            .unwrap_or_else(|e| panic!("session_start failed: {e:?}"))
    }

    pub async fn card(&self, card_id: &str) -> CardDetail {
        self.core()
            .card_get(CardGetRequest {
                card_id: card_id.to_owned(),
            })
            .await
            .unwrap_or_else(|e| panic!("card_get failed: {e:?}"))
    }

    /// Types `text` into the card's terminal, as a user would.
    pub async fn type_text(&self, card_id: &str, text: &str) {
        use base64::Engine as _;
        self.core()
            .session_write(SessionWriteRequest {
                card_id: card_id.to_owned(),
                data: base64::engine::general_purpose::STANDARD.encode(text),
            })
            .await
            .unwrap_or_else(|e| panic!("session_write failed: {e:?}"));
    }

    /// Waits (up to [`crate::run::WAIT`]) until `ready` holds, woken by every event. On timeout
    /// panics with `what`, the last event labels and `seen()` (never prompts or terminal content).
    pub async fn wait_until<F, Fut>(&self, what: &str, mut ready: F)
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        let deadline = tokio::time::Instant::now() + crate::run::WAIT;
        loop {
            if ready().await {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {what}; last events {:?}",
                self.events.tail(10)
            );
            self.events
                .changed_or(std::time::Duration::from_millis(20))
                .await;
        }
    }

    /// Waits until the card's state is `state` (its camelCase name).
    pub async fn wait_state(&self, card_id: &str, state: &str) {
        self.wait_until(&format!("card {card_id} in state {state}"), || async {
            serde_json::to_value(self.card(card_id).await.status.state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .as_deref()
                == Some(state)
        })
        .await;
    }

    /// Waits until `count` notifications of `kind` were emitted for the card.
    pub async fn wait_notifications(&self, card_id: &str, kind: NotificationKind, count: usize) {
        self.wait_until(
            &format!("{count} {kind:?} notifications for {card_id}"),
            || async {
                self.events
                    .notifications(card_id, 0)
                    .iter()
                    .filter(|(_, k)| *k == kind)
                    .count()
                    >= count
            },
        )
        .await;
    }

    /// Waits until the card has had `count` `sy:session-exited` events.
    pub async fn wait_exits(&self, card_id: &str, count: usize) {
        self.wait_until(&format!("{count} exits of {card_id}"), || async {
            self.events.exits(card_id) >= count
        })
        .await;
    }

    /// `git <args>` in `dir`, with global and system configuration disabled.
    pub fn git(&self, dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", TEST_PATH)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "e2e")
            .env("GIT_AUTHOR_EMAIL", "e2e@example.invalid")
            .env("GIT_COMMITTER_NAME", "e2e")
            .env("GIT_COMMITTER_EMAIL", "e2e@example.invalid")
            .output()
            .unwrap_or_else(|e| panic!("run git: {e}"));
        assert!(
            status.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&status.stderr)
        );
    }

    /// A git repository with one commit, under the temp tree.
    pub fn repo(&self, name: &str) -> PathBuf {
        let dir = self.work_dir(name);
        self.git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("README"), b"e2e\n").expect("write README");
        self.git(&dir, &["add", "README"]);
        self.git(&dir, &["commit", "-q", "-m", "init"]);
        dir
    }
}

/// What a card is created with.
pub struct CardSpec {
    pub title: String,
    pub draft: Option<String>,
    pub generic_command: Option<Vec<String>>,
    pub directories: Vec<CardDirectoryInput>,
}

pub fn in_place(path: &Path) -> CardDirectoryInput {
    CardDirectoryInput {
        role: DirectoryRole::Primary,
        path: path.to_string_lossy().into_owned(),
        mode: DirectoryMode::InPlace,
        branch_name: None,
        base_ref: None,
    }
}

/// `true` for the events a test treats as "the card changed state".
pub fn is_status_of(event: &CoreEvent, card_id: &str) -> bool {
    matches!(event, CoreEvent::CardStatus(s) if s.card_id == card_id)
}
