//! Shared harness of the app tests: a temporary data directory, the test clock, a collecting
//! event sink, a recording notifier, a scripted adapter and the real git worktree layer.
//!
//! No test here uses the real per-user data directory, the owner's home or the real `claude`.
#![allow(dead_code)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use switchyard_agent::{
    AdapterError, AdapterNotice, AdapterOutput, AgentAdapter, AgentProbe, AgentSession,
    DeliveryContext, LaunchRequest, LaunchSpec, MetadataSource, MetadataUpdate, OneShotSpec,
    ProbeContext, RelayRegistration, SessionEvidence, TitleRequest,
};
use switchyard_app::{
    AgentPolicy, AppCore, AppCoreConfig, AppDeps, ClockSource, CoreEvent, Dialogs, EventSink,
    FrameSink, FrameSinkClosed, PowerControl, SystemNotifier, TestClock,
};
use switchyard_model::{
    AdapterCapabilities, AgentKind, Board, BoardCreateRequest, CardCreateRequest, CardDetail,
    SessionStartRequest, TerminalFrame,
};
use switchyard_state::{EpochMs, MachineEvent, SessionState};
use switchyard_worktree::GitWorktreeOps;
use tempfile::TempDir;
use tokio::sync::Notify;

pub const WAIT: Duration = Duration::from_secs(30);

// ---- events -------------------------------------------------------------------------------

#[derive(Default)]
pub struct Collector {
    events: Mutex<Vec<CoreEvent>>,
    changed: Notify,
}

impl EventSink for Collector {
    fn emit(&self, event: CoreEvent) {
        self.events.lock().unwrap().push(event);
        self.changed.notify_waiters();
    }
}

impl Collector {
    pub fn all(&self) -> Vec<CoreEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        self.events.lock().unwrap().clear();
    }

    /// Waits until an event satisfies `pred`; returns it. Panics after [`WAIT`].
    pub async fn wait_for(&self, pred: impl Fn(&CoreEvent) -> bool) -> CoreEvent {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(found) = self.all().into_iter().find(|e| pred(e)) {
                return found;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                panic!(
                    "timed out waiting for an event; saw: {:?}",
                    self.all().iter().map(CoreEvent::name).collect::<Vec<_>>()
                );
            }
        }
    }

    pub async fn wait_state(&self, card_id: &str, state: SessionState) -> CoreEvent {
        let card_id = card_id.to_string();
        self.wait_for(move |e| {
            matches!(e, CoreEvent::CardStatus(s) if s.card_id == card_id && s.status.state == state)
        })
        .await
    }
}

#[derive(Default)]
pub struct Recorder {
    pub shown: Mutex<Vec<(String, String)>>,
    pub refuse: Mutex<bool>,
}

impl SystemNotifier for Recorder {
    fn show(&self, title: &str, body: &str) -> bool {
        self.shown
            .lock()
            .unwrap()
            .push((title.to_string(), body.to_string()));
        !*self.refuse.lock().unwrap()
    }
}

/// Every count the core asked the power assertion for (`0` = released). Nothing is held.
#[derive(Default)]
pub struct PowerRecorder {
    calls: Mutex<Vec<usize>>,
}

impl PowerControl for PowerRecorder {
    fn keep_awake(&self, working_sessions: usize) {
        self.calls.lock().unwrap().push(working_sessions);
    }
}

impl PowerRecorder {
    pub fn calls(&self) -> Vec<usize> {
        self.calls.lock().unwrap().clone()
    }

    /// The last count asked for, `0` when none has been.
    pub fn held(&self) -> usize {
        self.calls().last().copied().unwrap_or(0)
    }

    /// Waits until the last count asked for is `n`. Panics after [`WAIT`].
    pub async fn wait_held(&self, n: usize) {
        let deadline = tokio::time::Instant::now() + WAIT;
        while self.held() != n {
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {n} working sessions; calls: {:?}",
                self.calls()
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

/// The folder picker's answer (`.0`), the URLs asked to be opened (`.1`), whether opening
/// fails (`.2`), the (terminal app, directory) pairs asked to be opened (`.3`), and the
/// installed applications (`.4`, empty by default). Nothing is ever opened.
#[derive(Default)]
pub struct ScriptedDialogs(
    pub Mutex<Option<PathBuf>>,
    pub Mutex<Vec<String>>,
    pub Mutex<bool>,
    pub Mutex<Vec<(String, PathBuf)>>,
    pub Mutex<Vec<String>>,
);

impl Dialogs for ScriptedDialogs {
    fn pick_directory(&self, _title: Option<&str>) -> Option<PathBuf> {
        self.0.lock().unwrap().clone()
    }
    fn pick_files(&self, _title: Option<&str>) -> Vec<PathBuf> {
        self.0.lock().unwrap().clone().into_iter().collect()
    }
    fn open_url(&self, url: &str) -> bool {
        self.1.lock().unwrap().push(url.to_string());
        !*self.2.lock().unwrap()
    }
    fn app_exists(&self, app: &str) -> bool {
        self.4.lock().unwrap().iter().any(|a| a == app)
    }
    fn open_in_terminal(&self, app: &str, dir: &Path) -> bool {
        if *self.2.lock().unwrap() {
            return false;
        }
        self.3
            .lock()
            .unwrap()
            .push((app.to_string(), dir.to_path_buf()));
        true
    }
}

// ---- frames -------------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct FrameLog {
    frames: Arc<Mutex<Vec<TerminalFrame>>>,
    changed: Arc<Notify>,
    closed: Arc<Mutex<bool>>,
}

impl FrameLog {
    pub fn sink(&self) -> Box<dyn FrameSink> {
        Box::new(self.clone())
    }

    pub fn frames(&self) -> Vec<TerminalFrame> {
        self.frames.lock().unwrap().clone()
    }

    pub fn close(&self) {
        *self.closed.lock().unwrap() = true;
    }

    /// Everything the output frames carried, decoded.
    pub fn output_text(&self) -> String {
        use base64::Engine as _;
        let mut bytes = Vec::new();
        for frame in self.frames() {
            if let TerminalFrame::Output { data, .. } = frame {
                bytes.extend(
                    base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .unwrap(),
                );
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    pub async fn wait_for(&self, pred: impl Fn(&[TerminalFrame]) -> bool) {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if pred(&self.frames()) {
                return;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                panic!(
                    "timed out waiting for frames; saw {} frames",
                    self.frames().len()
                );
            }
        }
    }
}

impl FrameSink for FrameLog {
    fn send(&self, frame: TerminalFrame) -> Result<(), FrameSinkClosed> {
        if *self.closed.lock().unwrap() {
            return Err(FrameSinkClosed);
        }
        self.frames.lock().unwrap().push(frame);
        self.changed.notify_waiters();
        Ok(())
    }
}

// ---- scripted adapter ---------------------------------------------------------------------

/// What the scripted adapter knows about the last launch, so a test can post to the relay.
#[derive(Default, Clone)]
pub struct Registered {
    pub endpoint: Option<std::net::SocketAddr>,
    pub token: Option<String>,
    pub launch_id: Option<String>,
}

/// An adapter whose "CLI" is `/bin/sh -c <script>`. Hook bodies are JSON: `{"machine": <event>}`,
/// `{"metadata": {...}}`, `{"evidence": "hook"}` or `{"notice": "transcriptUnavailable"}`, so a
/// test scripts the machine through the real relay server, token registry and session task.
pub struct ScriptedAdapter {
    pub script: Mutex<String>,
    /// By card ID: the registration of that card's latest launch.
    pub registered: Arc<Mutex<std::collections::HashMap<String, Registered>>>,
    pub version: Mutex<String>,
    pub available: Mutex<bool>,
    /// How many times `probe` ran (the core caches the probe).
    pub probe_calls: std::sync::atomic::AtomicUsize,
    /// The program the probe reports; a file of the test's own to change its mtime.
    pub probe_program: Mutex<PathBuf>,
    /// The probe finds no readable version.
    pub version_unreadable: Mutex<bool>,
    /// The arguments of the last launch request, for assertions: (kind, model, mode, cwd, dirs).
    pub last_request: Mutex<Option<String>>,
    /// `LaunchRequest.instructions` of the last launch (issue #10); `None` before any launch.
    pub last_instructions: Mutex<Option<Option<String>>>,
    /// `LaunchRequest.remote_control_name` of the last launch (issue #12); `None` before any.
    pub last_remote_control_name: Mutex<Option<Option<String>>>,
    /// A shell script run as the one-shot title run (`adapter.md` section 5.10) with the
    /// note's text on its standard input; `None`: this adapter has no title run.
    pub title_script: Mutex<Option<String>>,
    /// The `claude_config_dir` and `cwd` of the last title run request.
    pub last_title_request: Mutex<Option<(Option<PathBuf>, PathBuf)>>,
}

impl ScriptedAdapter {
    pub fn new(script: &str) -> Arc<ScriptedAdapter> {
        Arc::new(ScriptedAdapter {
            script: Mutex::new(script.to_string()),
            registered: Arc::default(),
            version: Mutex::new("2.1.300".to_string()),
            available: Mutex::new(true),
            probe_calls: std::sync::atomic::AtomicUsize::new(0),
            probe_program: Mutex::new(PathBuf::from("/bin/sh")),
            version_unreadable: Mutex::new(false),
            last_request: Mutex::new(None),
            last_instructions: Mutex::new(None),
            last_remote_control_name: Mutex::new(None),
            title_script: Mutex::new(None),
            last_title_request: Mutex::new(None),
        })
    }

    pub fn set_script(&self, script: &str) {
        *self.script.lock().unwrap() = script.to_string();
    }
}

struct ScriptedSession;

impl AgentSession for ScriptedSession {
    fn on_hook(&mut self, body: &[u8], _ctx: &DeliveryContext, _at: EpochMs) -> Vec<AdapterOutput> {
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(m) = v.get("machine")
            && let Ok(event) = serde_json::from_value::<MachineEvent>(m.clone())
        {
            out.push(AdapterOutput::Machine(event));
        }
        if let Some(m) = v.get("metadata") {
            out.push(AdapterOutput::Metadata(metadata_from(m)));
        }
        match v.get("evidence").and_then(|e| e.as_str()) {
            Some("sessionStart") => {
                out.push(AdapterOutput::Evidence(SessionEvidence::SessionStart))
            }
            Some("hook") => out.push(AdapterOutput::Evidence(SessionEvidence::Hook)),
            Some("statusLine") => out.push(AdapterOutput::Evidence(SessionEvidence::StatusLine)),
            Some("transcript") => out.push(AdapterOutput::Evidence(SessionEvidence::Transcript)),
            _ => {}
        }
        if let Some(active) = v.get("remoteControl").and_then(serde_json::Value::as_bool) {
            out.push(AdapterOutput::RemoteControl { active });
        }
        match v.get("notice").and_then(|e| e.as_str()) {
            Some("transcriptUnavailable") => {
                out.push(AdapterOutput::Notice(AdapterNotice::TranscriptUnavailable));
            }
            Some("transcriptAvailable") => {
                out.push(AdapterOutput::Notice(AdapterNotice::TranscriptAvailable));
            }
            _ => {}
        }
        out
    }

    fn on_status_line(
        &mut self,
        body: &[u8],
        ctx: &DeliveryContext,
        at: EpochMs,
    ) -> Vec<AdapterOutput> {
        let mut out = self.on_hook(body, ctx, at);
        out.push(AdapterOutput::Machine(MachineEvent::StatusLine));
        out
    }

    fn on_pty_output(&mut self, _len: usize, _at: EpochMs) {}
    fn on_pty_input(&mut self, _at: EpochMs) {}

    fn poll(&mut self, _at: EpochMs) -> Vec<AdapterOutput> {
        Vec::new()
    }
}

fn metadata_from(v: &serde_json::Value) -> MetadataUpdate {
    use switchyard_model::ModelInfo;
    let source = match v.get("source").and_then(|s| s.as_str()) {
        Some("costState") => MetadataSource::TranscriptCostState,
        Some("transcriptUsage") => MetadataSource::TranscriptUsage,
        _ => MetadataSource::StatusLine,
    };
    MetadataUpdate {
        source,
        model: v.get("model").and_then(|m| m.as_str()).map(|id| ModelInfo {
            id: id.to_string(),
            display_name: None,
        }),
        cost_usd: v.get("costUsd").and_then(serde_json::Value::as_f64),
        cost_final: v
            .get("final")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        cost_incomplete: v.get("incomplete").and_then(serde_json::Value::as_bool),
        tokens: None,
        total_duration_ms: None,
        api_duration_ms: None,
        context_window_size: None,
        context_used_percentage: v.get("contextPct").and_then(serde_json::Value::as_f64),
        rate_limit_five_hour_pct: None,
        rate_limit_seven_day_pct: None,
        cli_version: v
            .get("cliVersion")
            .and_then(|s| s.as_str())
            .map(str::to_string),
        observed_permission_mode: None,
    }
}

impl AgentAdapter for ScriptedAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::ClaudeCode
    }

    fn display_name(&self) -> &'static str {
        "Scripted"
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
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
        }
    }

    fn build_title_run(
        &self,
        req: &TitleRequest,
        probe: &AgentProbe,
    ) -> Option<Result<OneShotSpec, AdapterError>> {
        let script = self.title_script.lock().unwrap().clone()?;
        *self.last_title_request.lock().unwrap() =
            Some((req.claude_config_dir.clone(), req.cwd.clone()));
        let mut env = req.base_env.clone();
        if let Some(dir) = &req.claude_config_dir {
            env.push(("CLAUDE_CONFIG_DIR".into(), dir.as_os_str().to_owned()));
        }
        Some(Ok(OneShotSpec {
            program: probe.program.clone()?,
            args: vec!["-c".into(), script.into()],
            env,
            cwd: req.cwd.clone(),
            stdin: req.text.as_bytes().to_vec(),
            timeout: Duration::from_secs(30),
        }))
    }

    fn parse_title(&self, stdout: &[u8]) -> Option<String> {
        String::from_utf8_lossy(stdout)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_string)
    }

    fn probe(&self, _ctx: &ProbeContext) -> AgentProbe {
        self.probe_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let version = self.version.lock().unwrap().clone();
        let unreadable = *self.version_unreadable.lock().unwrap();
        let tested = version.starts_with("2.1.") && !unreadable;
        AgentProbe {
            program: self
                .available
                .lock()
                .unwrap()
                .then(|| self.probe_program.lock().unwrap().clone()),
            version: (!unreadable).then_some(version),
            version_tested: tested,
            tested_range: Some("2.1.273 – 2.1.326".to_string()),
        }
    }

    fn build_launch(
        &self,
        req: &LaunchRequest,
        relay: Option<&RelayRegistration>,
        _probe: &AgentProbe,
    ) -> Result<LaunchSpec, AdapterError> {
        let relay = relay.ok_or_else(|| AdapterError::InvalidRequest("relay".into()))?;
        self.registered.lock().unwrap().insert(
            req.card_id.clone(),
            Registered {
                endpoint: Some(relay.endpoint),
                token: Some(relay.token.clone()),
                launch_id: Some(req.launch_id.clone()),
            },
        );
        let kind = match &req.kind {
            switchyard_agent::LaunchKind::Fresh { prompt } => {
                format!("Fresh {{ prompt: {prompt:?} }}")
            }
            switchyard_agent::LaunchKind::Resume { prompt } => {
                format!("Resume {{ prompt: {prompt:?} }}")
            }
        };
        *self.last_request.lock().unwrap() = Some(format!(
            "{} model={:?} mode={:?} cwd={} dirs={:?} cli={:?} config={:?}",
            kind,
            req.model,
            req.permission_mode,
            req.cwd.display(),
            req.additional_dirs,
            req.cli_session_id,
            req.claude_config_dir,
        ));
        *self.last_instructions.lock().unwrap() = Some(req.instructions.clone());
        *self.last_remote_control_name.lock().unwrap() = Some(req.remote_control_name.clone());
        let token_file = relay.runtime_dir.join("token");
        std::fs::write(&token_file, b"x")?;
        Ok(LaunchSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), self.script.lock().unwrap().clone().into()],
            env: vec![(OsString::from("PATH"), OsString::from("/usr/bin:/bin"))],
            cwd: req.cwd.clone(),
            files_written: vec![token_file],
        })
    }

    fn open_session(&self, _req: &LaunchRequest, _spec: &LaunchSpec) -> Box<dyn AgentSession> {
        Box::new(ScriptedSession)
    }

    fn cleanup(&self, spec: &LaunchSpec) -> Result<(), AdapterError> {
        for f in &spec.files_written {
            let _ = std::fs::remove_file(f);
            if let Some(dir) = f.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
        Ok(())
    }
}

/// POSTs a body to the relay server as the relay program would (blocking). Returns the status.
pub fn post(
    endpoint: std::net::SocketAddr,
    route: &str,
    card_id: &str,
    token: &str,
    body: &str,
) -> u16 {
    let mut stream = TcpStream::connect(endpoint).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let request = format!(
        "POST /v1/{route}/{card_id} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Switchyard-Token: {token}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

// ---- the real git layer -------------------------------------------------------------------

/// No directory that can hold the real `claude` (Homebrew, `~/.local/bin`, npm prefixes).
const TEST_PATH: &str = "/usr/bin:/bin";

/// The guard of `fake-cli.md` section 7: a real `claude` must not resolve on the test PATH.
/// Checked before any harness is built, so no test depends on a scripted adapter to stay safe.
fn assert_no_real_claude() {
    static CHECKED: std::sync::Once = std::sync::Once::new();
    CHECKED.call_once(|| {
        assert!(
            switchyard_platform::env::resolve_program("claude", &OsString::from(TEST_PATH))
                .is_none(),
            "a real `claude` is on the test PATH"
        );
    });
}

/// The production `GitWorktreeOps`, with an environment that cannot read the owner's
/// configuration: a private HOME, no system or global config and a fixed identity.
pub fn real_git(home: &Path) -> GitWorktreeOps {
    let path = OsString::from(TEST_PATH);
    let program =
        switchyard_platform::env::resolve_program("git", &path).expect("git is installed");
    let var = |k: &str, v: &OsStr| (OsString::from(k), v.to_owned());
    let mut env = switchyard_platform::env::child_env(&[var("HOME", home.as_os_str())], &path);
    env.extend([
        var("GIT_CONFIG_NOSYSTEM", OsStr::new("1")),
        var("GIT_CONFIG_GLOBAL", OsStr::new("/dev/null")),
        var("GIT_AUTHOR_NAME", OsStr::new("t")),
        var("GIT_AUTHOR_EMAIL", OsStr::new("t@example.invalid")),
        var("GIT_COMMITTER_NAME", OsStr::new("t")),
        var("GIT_COMMITTER_EMAIL", OsStr::new("t@example.invalid")),
    ]);
    GitWorktreeOps::with_program(program, env)
}

// ---- the harness --------------------------------------------------------------------------

pub struct Harness {
    pub tmp: TempDir,
    pub data: PathBuf,
    pub home: PathBuf,
    pub work: PathBuf,
    pub clock: TestClock,
    pub events: Arc<Collector>,
    pub notifier: Arc<Recorder>,
    pub dialogs: Arc<ScriptedDialogs>,
    pub power: Arc<PowerRecorder>,
    pub adapter: Arc<ScriptedAdapter>,
    /// `None`: GitHub is unavailable (the test-mode policy).
    pub github: Option<Arc<dyn switchyard_app::GitHubOps>>,
    pub core: Option<AppCore>,
}

impl Harness {
    pub async fn new() -> Harness {
        Self::with_script("sleep 60").await
    }

    /// A harness whose core reaches GitHub through `github`.
    pub async fn with_github(github: Arc<dyn switchyard_app::GitHubOps>) -> Harness {
        Self::build("sleep 60", Some(github)).await
    }

    pub async fn with_script(script: &str) -> Harness {
        Self::build(script, None).await
    }

    async fn build(script: &str, github: Option<Arc<dyn switchyard_app::GitHubOps>>) -> Harness {
        assert_no_real_claude();
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let home = tmp.path().join("home");
        let work = tmp.path().join("work");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let mut h = Harness {
            tmp,
            data,
            home,
            work,
            clock: TestClock::new(),
            events: Arc::default(),
            notifier: Arc::default(),
            dialogs: Arc::default(),
            power: Arc::default(),
            adapter: ScriptedAdapter::new(script),
            github,
            core: None,
        };
        h.open().await;
        h
    }

    pub fn config(&self) -> AppCoreConfig {
        AppCoreConfig {
            data_dir: self.data.clone(),
            // The scripted adapter never runs it; the core checks that the file exists.
            relay_program: PathBuf::from("/bin/sh"),
            parent_env: vec![(OsString::from("HOME"), self.home.clone().into_os_string())],
            path_override: Some(OsString::from(TEST_PATH)),
            home_dir: self.home.clone(),
            managed_settings_dir: None,
            // Only the scripted shell may be launched, whatever the PATH holds.
            agent_policy: AgentPolicy::TestOnly {
                fake_cli: PathBuf::from("/bin/sh"),
            },
            clock: ClockSource::Test(self.clock.clone()),
            events: self.events.clone(),
            notifier: self.notifier.clone(),
            dialogs: self.dialogs.clone(),
            github: self.github.clone(),
            power: Some(self.power.clone()),
            shell_program: None,
        }
    }

    pub fn deps(&self) -> AppDeps {
        AppDeps {
            claude: self.adapter.clone(),
            generic: switchyard_agent_generic(),
            worktrees: Some(Arc::new(real_git(&self.home))),
        }
    }

    pub async fn open(&mut self) {
        let core = AppCore::open_with(self.config(), self.deps())
            .await
            .unwrap();
        self.core = Some(core);
    }

    pub fn core(&self) -> &AppCore {
        self.core.as_ref().unwrap()
    }

    /// Simulates a crash and reopens on the same data directory with the same clock.
    pub async fn crash_and_reopen(&mut self) {
        let core = self.core.take().unwrap();
        core.crash_for_test().await;
        self.events.clear();
        self.open().await;
    }

    /// A board (a space in the UI).
    pub async fn board(&self) -> Board {
        self.core()
            .board_create(BoardCreateRequest {
                name: "Board".into(),
                repositories: None,
            })
            .await
            .unwrap()
    }

    /// A draft card with a primary in-place directory (the work directory).
    pub async fn card(&self, board: &Board, title: &str) -> CardDetail {
        self.card_in(board, title, &self.work).await
    }

    pub async fn card_in(&self, board: &Board, title: &str, dir: &Path) -> CardDetail {
        use switchyard_model::{CardDirectoryInput, DirectoryMode, DirectoryRole};
        self.core()
            .card_create(CardCreateRequest {
                remote_control: None,
                board_id: board.id.clone(),
                title: title.into(),
                model: None,
                permission_mode: None,
                draft_prompt: None,
                agent: None,
                generic_command: None,
                color: None,
                tag_ids: None,
                repository_ids: None,
                directories: Some(vec![CardDirectoryInput {
                    role: DirectoryRole::Primary,
                    path: dir.to_string_lossy().into_owned(),
                    mode: DirectoryMode::InPlace,
                    branch_name: None,
                    base_ref: None,
                }]),
            })
            .await
            .unwrap()
    }

    pub async fn start(&self, card_id: &str) -> switchyard_model::SessionStartResult {
        self.core()
            .session_start(SessionStartRequest {
                card_id: card_id.into(),
                cols: 80,
                rows: 24,
            })
            .await
            .unwrap()
    }

    /// Posts a scripted hook body to the card's live launch through the real relay server.
    pub fn hook(&self, card_id: &str, body: serde_json::Value) -> u16 {
        let r = self
            .adapter
            .registered
            .lock()
            .unwrap()
            .get(card_id)
            .cloned()
            .expect("the card has been launched");
        post(
            r.endpoint.unwrap(),
            "hook",
            card_id,
            r.token.as_deref().unwrap(),
            &body.to_string(),
        )
    }

    pub fn machine(&self, card_id: &str, event: serde_json::Value) -> u16 {
        self.hook(card_id, serde_json::json!({ "machine": event }))
    }

    /// Stops every session and drops the core, so no child outlives the test.
    pub async fn finish(mut self) {
        if let Some(core) = self.core.take() {
            let _ = core
                .app_quit(switchyard_model::AppQuitRequest { confirmed: true })
                .await;
        }
    }
}

fn switchyard_agent_generic() -> Arc<dyn AgentAdapter> {
    Arc::new(switchyard_agent::GenericAdapter::new())
}

pub fn sh(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", dir.join("../home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

/// A repository with one commit.
pub fn init_repo(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    sh(dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    sh(dir, &["add", "."]);
    sh(dir, &["commit", "-q", "-m", "first"]);
}

// ---- reading the child's pid from its terminal ---------------------------------------------

/// Everything the frames carried (snapshot and output), decoded.
pub fn terminal_text(log: &FrameLog) -> String {
    let mut text = String::new();
    for frame in log.frames() {
        let data = match frame {
            TerminalFrame::Snapshot { data, .. } | TerminalFrame::Output { data, .. } => data,
            _ => continue,
        };
        text.push_str(&String::from_utf8_lossy(&STANDARD.decode(data).unwrap()));
    }
    text
}

pub fn pid_of(text: &str) -> Option<u32> {
    let rest = text.split("pid=").nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    // The line must be complete, or the number may be cut.
    if rest[digits.len()..].starts_with(' ') {
        digits.parse().ok()
    } else {
        None
    }
}

pub fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
