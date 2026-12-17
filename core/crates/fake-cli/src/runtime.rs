//! The scenario interpreter. See `docs/contracts/fake-cli.md`.
//!
//! Exit codes owned by the fake itself (the real CLI's are scripted by scenarios):
//! 1 unknown scenario or no conversation to resume, 2 bad argv, settings or token file,
//! 3 a `hook` step with `token: previousLaunch` got another HTTP status than it expected
//! (fake-cli.md section 3), 96 fixture or scenario error while running, 97 `waitInput` timed
//! out with `onTimeout: fail`, 98 stdin closed while a `waitInput` was pending.

use crate::args::{self, Launch};
use crate::b64;
use crate::scenario::{
    Action, KillSignal, LoadError, OnTimeout, RemoteControlMode, Scenario, Step, TokenKind, Tokens,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_VERSION: &str = "2.1.326";
const EXIT_UNKNOWN_SCENARIO: i32 = 1;
const EXIT_BAD_ARGV: i32 = 2;
const EXIT_TOKEN_MISMATCH: i32 = 3;
const EXIT_SCENARIO_ERROR: i32 = 96;
const EXIT_WAIT_TIMEOUT: i32 = 97;
const EXIT_STDIN_CLOSED: i32 = 98;
const STATUS_LINE_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_HOOK_TIMEOUT_S: u64 = 60;

// ---------------------------------------------------------------------------------------
// Signals (Unix). On Windows the handlers are absent: the Windows gap is that `signals`
// overrides and the default SIGTERM/SIGHUP/SIGINT behaviour never trigger, and `killSelf`
// degrades to exiting with 128 + the signal number.
// ---------------------------------------------------------------------------------------

static PENDING_SIGNAL: AtomicI32 = AtomicI32::new(0);

#[cfg(unix)]
extern "C" fn on_signal(sig: libc::c_int) {
    PENDING_SIGNAL.store(sig, Ordering::SeqCst);
}

#[cfg(unix)]
fn install_signal_handlers() {
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: the handler only stores into an atomic, which is async-signal-safe.
        unsafe {
            libc::signal(
                sig,
                on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
    }
}
#[cfg(not(unix))]
fn install_signal_handlers() {}

#[cfg(unix)]
const SIGHUP: i32 = libc::SIGHUP;
#[cfg(unix)]
const SIGINT: i32 = libc::SIGINT;
#[cfg(unix)]
const SIGTERM: i32 = libc::SIGTERM;
#[cfg(not(unix))]
const SIGHUP: i32 = 1;
#[cfg(not(unix))]
const SIGINT: i32 = 2;
#[cfg(not(unix))]
const SIGTERM: i32 = 15;

/// Put the controlling terminal (stdin) in raw mode when it is one.
#[cfg(unix)]
fn set_raw_mode() {
    // SAFETY: plain termios calls on fd 0 with a zeroed, then filled, struct.
    unsafe {
        if libc::isatty(0) != 1 {
            return;
        }
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(0, &mut t) != 0 {
            return;
        }
        t.c_lflag &= !((libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN) as libc::tcflag_t);
        t.c_iflag &= !((libc::ICRNL | libc::INLCR | libc::IGNCR | libc::IXON) as libc::tcflag_t);
        t.c_cc[libc::VMIN] = 1;
        t.c_cc[libc::VTIME] = 0;
        libc::tcsetattr(0, libc::TCSANOW, &t);
    }
}
#[cfg(not(unix))]
fn set_raw_mode() {}

#[cfg(unix)]
fn kill_self(signal: KillSignal) -> ! {
    let s = match signal {
        KillSignal::Kill => libc::SIGKILL,
        KillSignal::Term => libc::SIGTERM,
        KillSignal::Hup => libc::SIGHUP,
    };
    // SAFETY: restore the default disposition, then deliver the signal to ourselves.
    unsafe {
        libc::signal(s, libc::SIG_DFL);
        libc::raise(s);
    }
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}
#[cfg(not(unix))]
fn kill_self(signal: KillSignal) -> ! {
    let n = match signal {
        KillSignal::Kill => 9,
        KillSignal::Term => 15,
        KillSignal::Hup => 1,
    };
    std::process::exit(128 + n)
}

// ---------------------------------------------------------------------------------------
// Configuration sidecar: `<fake executable path>.config.json`
// ---------------------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Config {
    pub scenario_dir: Option<PathBuf>,
    pub version: Option<String>,
    /// Extension: repository `fixtures/` directory, for harnesses that relocate scenarios.
    pub fixtures_dir: Option<PathBuf>,
    /// Extension: scenario for a fresh launch without a prompt. Default `no-prompt`.
    pub default_scenario: Option<String>,
    /// Extension: exact positional prompt to scenario name (fake-cli.md section 2, rule 1b).
    #[serde(default)]
    pub prompt_scenarios: std::collections::HashMap<String, String>,
    /// What a print-mode (title) run does (fake-cli.md section 1, "Print mode").
    #[serde(default)]
    pub title_run: TitleRun,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TitleRun {
    pub stdout: Option<String>,
    pub exit_code: Option<i32>,
    pub delay_ms: Option<u64>,
}

impl Config {
    pub fn sidecar_path() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let mut s = exe.into_os_string();
        s.push(".config.json");
        Some(PathBuf::from(s))
    }

    pub fn load() -> Result<Config, String> {
        let Some(path) = Self::sidecar_path() else {
            return Ok(Config::default());
        };
        match std::fs::read_to_string(&path) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn fixtures_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures")
    }
    pub fn scenario_dir(&self) -> PathBuf {
        self.scenario_dir
            .clone()
            .unwrap_or_else(|| Self::fixtures_root().join("scenarios"))
    }
    pub fn fixtures_dir(&self) -> PathBuf {
        self.fixtures_dir
            .clone()
            .unwrap_or_else(Self::fixtures_root)
    }
    pub fn version(&self) -> String {
        self.version
            .clone()
            .unwrap_or_else(|| DEFAULT_VERSION.into())
    }
}

/// Directory holding transcripts and per-session state: `<TMPDIR>/switchyard-fake-cli`.
pub fn work_dir() -> PathBuf {
    std::env::temp_dir().join("switchyard-fake-cli")
}

// ---------------------------------------------------------------------------------------
// Settings file written by the adapter (adapter.md section 4)
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct HookCmd {
    command: String,
    args: Option<Vec<String>>,
    timeout: Duration,
}

#[derive(Debug, Default)]
struct Settings {
    hooks: HashMap<String, Vec<HookCmd>>,
    status_line: Option<String>,
    /// `--token-file` of the first hook command that has one in its `args` (adapter.md section 4).
    token_file: Option<String>,
    /// `--url` of that same command: where a `previousLaunch` hook step POSTs.
    hook_url: Option<String>,
}

fn arg_after(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

impl Settings {
    fn load(path: &str) -> Result<Settings, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("--settings {path}: {e}"))?;
        let v: Value =
            serde_json::from_str(&text).map_err(|e| format!("--settings {path}: {e}"))?;
        let mut s = Settings::default();
        if let Some(hooks) = v.get("hooks").and_then(Value::as_object) {
            for (event, groups) in hooks {
                for group in groups.as_array().into_iter().flatten() {
                    for h in group
                        .get("hooks")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if h.get("type").and_then(Value::as_str) != Some("command") {
                            continue;
                        }
                        let Some(command) = h.get("command").and_then(Value::as_str) else {
                            continue;
                        };
                        let args: Option<Vec<String>> =
                            h.get("args").and_then(Value::as_array).map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().map(str::to_string))
                                    .collect()
                            });
                        if let Some(a) = &args {
                            if s.token_file.is_none() {
                                s.token_file = arg_after(a, "--token-file");
                            }
                            if s.hook_url.is_none() {
                                s.hook_url = arg_after(a, "--url");
                            }
                        }
                        let timeout = h
                            .get("timeout")
                            .and_then(Value::as_f64)
                            .map(Duration::from_secs_f64)
                            .unwrap_or(Duration::from_secs(DEFAULT_HOOK_TIMEOUT_S));
                        s.hooks.entry(event.clone()).or_default().push(HookCmd {
                            command: command.to_string(),
                            args,
                            timeout,
                        });
                    }
                }
            }
        }
        if let Some(sl) = v.get("statusLine")
            && sl.get("type").and_then(Value::as_str) == Some("command")
        {
            s.status_line = sl
                .get("command")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        Ok(s)
    }
}

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

#[derive(Debug)]
enum Stop {
    Exit(i32),
    Signal(i32),
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn random_uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut bytes = [0u8; 16];
    for chunk in bytes.chunks_mut(8) {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(u128::from(now_ms()) ^ u128::from(std::process::id()));
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        h[0..4].concat(),
        h[4..6].concat(),
        h[6..8].concat(),
        h[8..10].concat(),
        h[10..16].concat()
    )
}

fn deep_merge(base: &mut Map<String, Value>, over: &Map<String, Value>) {
    for (k, v) in over {
        match (base.get_mut(k), v) {
            (Some(Value::Object(b)), Value::Object(o)) => deep_merge(b, o),
            _ => {
                base.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Pick the payload out of a fixture file: the recorded files wrap the payload in
/// `{ "body": ... }` next to timing metadata, and some hold an array of such records.
fn fixture_payload(v: Value, index: Option<usize>) -> Option<Map<String, Value>> {
    let item = match v {
        Value::Array(a) => a.into_iter().nth(index.unwrap_or(0))?,
        other => other,
    };
    match item {
        Value::Object(mut m) => match m.remove("body") {
            Some(Value::Object(b)) => Some(b),
            Some(other) => {
                m.insert("body".into(), other);
                Some(m)
            }
            None => Some(m),
        },
        _ => None,
    }
}

fn run_child(mut cmd: Command, body: Vec<u8>, timeout: Duration, capture: bool) -> Option<Vec<u8>> {
    cmd.stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(if capture {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = cmd.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&body);
    });
    let reader = child.stdout.take().map(|mut o| {
        thread::spawn(move || {
            let mut v = Vec::new();
            let _ = o.read_to_end(&mut v);
            v
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
    let _ = writer.join();
    reader.map(|h| h.join().unwrap_or_default())
}

/// Minimal HTTP/1.1 POST to a loopback URL (`http://host:port/path`); returns the status code.
/// No dependency: the only HTTP the fake ever speaks is this one request (fake-cli.md section 6).
fn http_post(url: &str, token: &str, body: &[u8]) -> Result<u16, String> {
    use std::io::{BufRead, BufReader};
    use std::net::{TcpStream, ToSocketAddrs};
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("not an http:// URL: {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let addr = authority
        .to_socket_addrs()
        .map_err(|e| format!("{authority}: {e}"))?
        .next()
        .ok_or_else(|| format!("{authority}: no address"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| format!("connect {authority}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\n\
         X-Switchyard-Token: {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // The endpoint may answer 401 and close without reading the body: a failed write is not
    // an error as long as a status line can still be read.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|e| format!("read response: {e}"))?;
    line.split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| format!("no HTTP status line in {line:?}"))
}

#[derive(Debug, Clone, Default)]
struct Totals {
    usd: f64,
    input: u64,
    output: u64,
    cache_read: u64,
    cache_creation: u64,
}

// ---------------------------------------------------------------------------------------
// The runner
// ---------------------------------------------------------------------------------------

struct Runner {
    cfg: Config,
    launch: Launch,
    scenario: Scenario,
    settings: Settings,
    session_id: String,
    cwd: String,
    state_path: PathBuf,
    state: Map<String, Value>,
    permission_mode: String,
    totals: Totals,
    start_time_ms: u64,
    started: Instant,
    session_started: bool,
    /// Tokens of every launch of this CLI session, oldest first; the last is this launch's.
    tokens: Vec<String>,
    interruptible: bool,
    /// Remote Control is connected: hook and status line commands see the bridge variable.
    rc_connected: bool,
    input: Receiver<Vec<u8>>,
    inbuf: Vec<u8>,
    stdin_closed: bool,
}

impl Runner {
    /// The value of `CLAUDE_CODE_BRIDGE_SESSION_ID` while Remote Control is connected.
    fn bridge_session_id(&self) -> Option<String> {
        self.rc_connected
            .then(|| format!("fake-bridge-{}", self.session_id))
    }

    /// Set the bridge variable on a hook or status line command while connected, and strip
    /// it otherwise, so it never leaks in from the fake's own environment.
    fn apply_bridge_env(&self, cmd: &mut Command) {
        const VAR: &str = "CLAUDE_CODE_BRIDGE_SESSION_ID";
        match self.bridge_session_id() {
            Some(v) => cmd.env(VAR, v),
            None => cmd.env_remove(VAR),
        };
    }

    fn transcript_path(&self) -> PathBuf {
        work_dir().join(format!("{}.jsonl", self.session_id))
    }

    fn model(&self) -> crate::scenario::ModelSpec {
        self.scenario.model.clone().unwrap_or_default()
    }

    fn out(&self, bytes: &[u8]) {
        let mut o = std::io::stdout().lock();
        let _ = o.write_all(bytes);
        let _ = o.flush();
    }

    fn check_signal(&self) -> Result<(), Stop> {
        if self.interruptible {
            let s = PENDING_SIGNAL.swap(0, Ordering::SeqCst);
            if s != 0 {
                return Err(Stop::Signal(s));
            }
        }
        Ok(())
    }

    fn sleep_ms(&self, ms: u64) -> Result<(), Stop> {
        let deadline = Instant::now() + Duration::from_millis(ms);
        loop {
            self.check_signal()?;
            let now = Instant::now();
            if now >= deadline {
                return Ok(());
            }
            thread::sleep((deadline - now).min(Duration::from_millis(10)));
        }
    }

    fn fixture(&self, rel: &str, index: Option<usize>) -> Result<Map<String, Value>, Stop> {
        let path = self.cfg.fixtures_dir().join(rel);
        let fail = |msg: String| {
            eprintln!("fake-cli: fixture {rel}: {msg}");
            Stop::Exit(EXIT_SCENARIO_ERROR)
        };
        let text = std::fs::read_to_string(&path).map_err(|e| fail(e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?;
        fixture_payload(v, index).ok_or_else(|| fail("no usable object in file".into()))
    }

    fn rewrite_session_fields(&self, m: &mut Map<String, Value>) {
        m.insert("session_id".into(), json!(self.session_id));
        m.insert(
            "transcript_path".into(),
            json!(self.transcript_path().to_string_lossy()),
        );
        m.insert("cwd".into(), json!(self.cwd));
    }

    // --- hooks -----------------------------------------------------------------------

    fn hook_body(
        &self,
        event: &str,
        fields: &Option<Map<String, Value>>,
        fixture: &Option<String>,
    ) -> Result<Map<String, Value>, Stop> {
        let fresh_start = self.launch.resume.is_none();
        let mut m = Map::new();
        self.rewrite_session_fields(&mut m);
        m.insert("hook_event_name".into(), json!(event));
        if event != "SessionStart" {
            m.insert("permission_mode".into(), json!(self.permission_mode));
        } else {
            // Not in the contract's body recipe: SessionStart needs `source` (the adapter maps
            // it) and carries `model` only on a fresh start (adapter.md section 5.5).
            m.insert(
                "source".into(),
                json!(if fresh_start { "startup" } else { "resume" }),
            );
            if fresh_start {
                m.insert("model".into(), json!(self.model().id));
            }
        }
        if let Some(fx) = fixture {
            for (k, v) in self.fixture(fx, None)? {
                m.insert(k, v);
            }
            self.rewrite_session_fields(&mut m);
            m.insert("hook_event_name".into(), json!(event));
            if m.contains_key("permission_mode") {
                m.insert("permission_mode".into(), json!(self.permission_mode));
            }
            if m.contains_key("model") {
                // Recorded model IDs never reach assertions.
                m.insert("model".into(), json!(self.model().id));
            }
        }
        if let Some(f) = fields {
            for (k, v) in f {
                m.insert(k.clone(), v.clone());
            }
            // A new session id (e.g. /clear) comes with the new session's transcript.
            if let Some(id) = f.get("session_id").and_then(Value::as_str)
                && !f.contains_key("transcript_path")
            {
                let p = work_dir().join(format!("{id}.jsonl"));
                m.insert("transcript_path".into(), json!(p.to_string_lossy()));
            }
        }
        Ok(m)
    }

    fn do_hook(
        &mut self,
        event: &str,
        fields: &Option<Map<String, Value>>,
        fixture: &Option<String>,
        token: Option<TokenKind>,
        expect_status: Option<u16>,
    ) -> Result<(), Stop> {
        let body = self.hook_body(event, fields, fixture)?;
        if token == Some(TokenKind::PreviousLaunch) {
            let bytes = serde_json::to_vec(&Value::Object(body)).unwrap_or_default();
            return self.post_with_previous_token(&bytes, expect_status.unwrap_or(401));
        }
        if event == "SessionStart" {
            self.session_started = true;
            if let Some(id) = body.get("session_id").and_then(Value::as_str)
                && id != self.session_id
            {
                self.session_id = id.to_string(); // /clear and similar: a new session id
                self.ensure_transcript();
            }
        }
        let bytes = serde_json::to_vec(&Value::Object(body)).unwrap_or_default();
        let cmds = self.settings.hooks.get(event).cloned().unwrap_or_default();
        for c in cmds {
            let mut cmd = match &c.args {
                Some(args) => {
                    let mut cmd = Command::new(&c.command);
                    cmd.args(args);
                    cmd
                }
                None => shell_command(&c.command),
            };
            cmd.env("SWITCHYARD_FAKE_HOOK", event);
            self.apply_bridge_env(&mut cmd);
            run_child(cmd, bytes.clone(), c.timeout, false);
        }
        Ok(())
    }

    /// `token: previousLaunch`: no relay; POST the body straight to the hook URL with the
    /// second-to-last saved token and compare the HTTP status (fake-cli.md section 3).
    fn post_with_previous_token(&self, body: &[u8], expected: u16) -> Result<(), Stop> {
        let Some(url) = self.settings.hook_url.clone() else {
            eprintln!("fake-cli: token previousLaunch needs a hook --url in the settings file");
            return Err(Stop::Exit(EXIT_SCENARIO_ERROR));
        };
        let previous = self
            .tokens
            .len()
            .checked_sub(2)
            .map(|i| self.tokens[i].as_str());
        let got = previous.and_then(|t| http_post(&url, t, body).ok());
        match got {
            Some(status) if status == expected => Ok(()),
            other => {
                let got = other.map_or_else(|| "none".to_string(), |s| s.to_string());
                eprintln!("fake-cli: expected HTTP {expected}, got {got}");
                Err(Stop::Exit(EXIT_TOKEN_MISMATCH))
            }
        }
    }

    // --- status line -----------------------------------------------------------------

    fn do_status_line(
        &mut self,
        fields: &Option<Map<String, Value>>,
        fixture: &Option<String>,
    ) -> Result<(), Stop> {
        let model = self.model();
        let mut m = Map::new();
        if let Some(fx) = fixture {
            m = self.fixture(fx, None)?;
        } else {
            m.insert("session_name".into(), json!(self.launch.name));
            m.insert(
                "cost".into(),
                json!({
                    "total_duration_ms": self.started.elapsed().as_millis() as u64,
                    "total_api_duration_ms": 0,
                    "total_lines_added": 0,
                    "total_lines_removed": 0
                }),
            );
            m.insert(
                "context_window".into(),
                json!({
                    "total_input_tokens": self.totals.input,
                    "total_output_tokens": self.totals.output,
                    "context_window_size": 200000,
                    "used_percentage": 1,
                    "remaining_percentage": 99
                }),
            );
            m.insert("exceeds_200k_tokens".into(), json!(false));
        }
        self.rewrite_session_fields(&mut m);
        m.insert(
            "model".into(),
            json!({ "id": model.id, "display_name": model.display_name }),
        );
        m.insert("version".into(), json!(self.status_version()));
        let cost = m.entry("cost").or_insert_with(|| json!({}));
        if let Some(c) = cost.as_object_mut() {
            c.insert("total_cost_usd".into(), json!(self.totals.usd));
        }
        let ws = m.entry("workspace").or_insert_with(|| json!({}));
        if let Some(w) = ws.as_object_mut() {
            w.insert("current_dir".into(), json!(self.cwd));
            w.entry("project_dir").or_insert_with(|| json!(self.cwd));
            w.insert("added_dirs".into(), json!(self.launch.add_dirs));
        }
        if let Some(f) = fields {
            for (k, v) in f {
                m.insert(k.clone(), v.clone());
            }
        }
        let bytes = serde_json::to_vec(&Value::Object(m)).unwrap_or_default();
        if let Some(cmd) = self.settings.status_line.clone() {
            let mut command = shell_command(&cmd);
            self.apply_bridge_env(&mut command);
            if let Some(stdout) = run_child(command, bytes, STATUS_LINE_TIMEOUT, true) {
                let text = String::from_utf8_lossy(&stdout);
                let text = text.trim_end_matches(['\r', '\n']);
                if !text.is_empty() {
                    self.out(format!("{text}\r\n").as_bytes());
                }
            }
        }
        Ok(())
    }

    fn status_version(&self) -> String {
        // The payload's `version` is the scenario's, never the sidecar's (fake-cli.md section 2).
        self.scenario
            .version
            .clone()
            .unwrap_or_else(|| DEFAULT_VERSION.into())
    }

    // --- transcript ------------------------------------------------------------------

    /// Creates the transcript file, empty, if it does not exist yet. The real CLI's file exists
    /// long before the first prompt, and a tailer that opens it starts at its end.
    fn ensure_transcript(&self) {
        let path = self.transcript_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
    }

    fn append_transcript(&self, record: &Value) {
        let path = self.transcript_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let mut line = serde_json::to_vec(record).unwrap_or_default();
            line.push(b'\n');
            let _ = f.write_all(&line);
        }
    }

    fn do_transcript(
        &mut self,
        record: &Option<Map<String, Value>>,
        fixture: &Option<String>,
        index: Option<usize>,
    ) -> Result<(), Stop> {
        let mut m = match fixture {
            Some(fx) => self.fixture(fx, index)?,
            None => Map::new(),
        };
        if let Some(r) = record {
            deep_merge(&mut m, r);
        }
        for key in ["sessionId", "session_id"] {
            if m.contains_key(key) {
                m.insert(key.into(), json!(self.session_id));
            }
        }
        if let Some(Value::Object(msg)) = m.get_mut("message")
            && msg.contains_key("model")
        {
            msg.insert("model".into(), json!(self.model().id));
        }
        self.append_transcript(&Value::Object(m));
        Ok(())
    }

    fn do_cost_state(&mut self) {
        let t = self.totals.clone();
        let model = self.model();
        let duration = self.started.elapsed().as_millis() as u64;
        for extra in [0u64, 13] {
            self.append_transcript(&json!({
                "type": "cost-state",
                "sessionId": self.session_id,
                "totalCostUSD": t.usd,
                "totalAPIDuration": 0,
                "totalAPIDurationWithoutRetries": 0,
                "totalToolDuration": 0,
                "totalLinesAdded": 0,
                "totalLinesRemoved": 0,
                "totalDuration": duration + extra,
                "startTime": self.start_time_ms,
                "modelUsage": {
                    model.id.clone(): {
                        "inputTokens": t.input,
                        "outputTokens": t.output,
                        "thinkingTokens": 0,
                        "cacheReadInputTokens": t.cache_read,
                        "cacheCreationInputTokens": t.cache_creation,
                        "webSearchRequests": 0,
                        "costUSD": t.usd
                    }
                },
                "hasUnknownModelCost": false
            }));
        }
    }

    // --- terminal --------------------------------------------------------------------

    fn do_spinner(&self, duration_ms: u64, rate_hz: Option<f64>) -> Result<(), Stop> {
        const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let period = Duration::from_secs_f64(1.0 / rate_hz.unwrap_or(13.0));
        let end = Instant::now() + Duration::from_millis(duration_ms);
        let mut i = 0;
        while Instant::now() < end {
            self.out(format!("\r{} Working...", FRAMES[i % FRAMES.len()]).as_bytes());
            i += 1;
            let step_end = (Instant::now() + period).min(end);
            while Instant::now() < step_end {
                self.check_signal()?;
                thread::sleep(Duration::from_millis(2).min(period));
            }
        }
        self.out(b"\r\x1b[K");
        Ok(())
    }

    /// Wait for `matcher`'s bytes in the input stream. Bytes typed earlier stay buffered
    /// (a deviation from a strict reading, which would drop them), so a harness that types
    /// slightly early still works; the match consumes the buffer up to and including itself.
    fn do_wait_input(
        &mut self,
        matcher: &str,
        timeout_ms: Option<u64>,
        on_timeout: Option<OnTimeout>,
    ) -> Result<(), Stop> {
        let want = matcher.as_bytes();
        let deadline = timeout_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
        loop {
            if let Some(pos) = self.inbuf.windows(want.len()).position(|w| w == want) {
                self.inbuf.drain(..pos + want.len());
                return Ok(());
            }
            self.check_signal()?;
            if let Some(d) = deadline
                && Instant::now() >= d
            {
                return match on_timeout.unwrap_or(OnTimeout::Fail) {
                    OnTimeout::Continue => Ok(()),
                    OnTimeout::Fail => {
                        eprintln!("fake-cli: waitInput timed out");
                        Err(Stop::Exit(EXIT_WAIT_TIMEOUT))
                    }
                };
            }
            if self.stdin_closed {
                eprintln!("fake-cli: stdin closed while waiting for input");
                return Err(Stop::Exit(EXIT_STDIN_CLOSED));
            }
            match self.input.recv_timeout(Duration::from_millis(10)) {
                Ok(bytes) => self.inbuf.extend_from_slice(&bytes),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.stdin_closed = true,
            }
        }
    }

    // --- state file ------------------------------------------------------------------

    fn save_state(&mut self) {
        self.state.insert(
            "cost".into(),
            json!({
                "usd": self.totals.usd, "input": self.totals.input, "output": self.totals.output,
                "cacheRead": self.totals.cache_read, "cacheCreation": self.totals.cache_creation
            }),
        );
        if let Some(dir) = self.state_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(
            &self.state_path,
            serde_json::to_vec_pretty(&Value::Object(self.state.clone())).unwrap_or_default(),
        );
    }

    // --- stepping --------------------------------------------------------------------

    fn run_list(&mut self, steps: &[Step]) -> Result<(), Stop> {
        for step in steps {
            self.exec(step)?;
        }
        Ok(())
    }

    fn exec(&mut self, step: &Step) -> Result<(), Stop> {
        self.sleep_ms(step.after_ms)?;
        match &step.action {
            Action::Hook {
                event,
                fields,
                fixture,
                token,
                expect_status,
            } => self.do_hook(event, fields, fixture, *token, *expect_status),
            Action::StatusLine { fields, fixture } => self.do_status_line(fields, fixture),
            Action::Transcript {
                record,
                fixture,
                index,
            } => self.do_transcript(record, fixture, *index),
            Action::Output { text, base64 } => {
                if let Some(t) = text {
                    self.out(t.as_bytes());
                } else if let Some(b) = base64 {
                    self.out(&b64::decode(b).unwrap_or_default());
                }
                Ok(())
            }
            Action::Spinner {
                duration_ms,
                rate_hz,
            } => self.do_spinner(*duration_ms, *rate_hz),
            Action::WaitInput {
                matcher,
                timeout_ms,
                on_timeout,
            } => self.do_wait_input(matcher, *timeout_ms, *on_timeout),
            Action::Cost { usd, tokens } => {
                self.totals.usd = *usd;
                if let Some(Tokens {
                    input,
                    output,
                    cache_read,
                    cache_creation,
                }) = tokens
                {
                    self.totals.input = *input;
                    self.totals.output = *output;
                    self.totals.cache_read = *cache_read;
                    self.totals.cache_creation = *cache_creation;
                }
                self.save_state();
                Ok(())
            }
            Action::CostState => {
                self.do_cost_state();
                Ok(())
            }
            Action::Exit { code } => Err(Stop::Exit(*code)),
            Action::KillSelf { signal } => {
                let _ = std::io::stdout().flush();
                kill_self(*signal)
            }
            Action::RemoteControl { connected } => {
                self.rc_connected = *connected;
                Ok(())
            }
            Action::Hang => loop {
                self.sleep_ms(50)?;
            },
        }
    }

    fn handle_signal(&mut self, sig: i32) -> i32 {
        self.interruptible = false;
        let over = self.scenario.signals.as_ref().and_then(|s| match sig {
            SIGTERM => s.sigterm.clone(),
            SIGHUP => s.sighup.clone(),
            SIGINT => s.sigint.clone(),
            _ => None,
        });
        if let Some(steps) = over {
            return match self.run_list(&steps) {
                Err(Stop::Exit(c)) => c,
                _ => 0,
            };
        }
        // Default: the real CLI sends SessionEnd `other` once a session started, then exits
        // with 128 + signal (143 for SIGTERM, 129 for SIGHUP; 130 for SIGINT is our choice).
        if self.session_started {
            let fields = Some(
                json!({ "reason": "other" })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            );
            let _ = self.do_hook("SessionEnd", &fields, &None, None, None);
        }
        128 + sig
    }

    fn run(&mut self) -> i32 {
        let steps = self.scenario.steps.clone();
        let code = match self.run_list(&steps) {
            Ok(()) => 0,
            Err(Stop::Exit(c)) => c,
            Err(Stop::Signal(s)) => self.handle_signal(s),
        };
        self.save_state();
        code
    }
}

fn shell_command(cmd: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.arg("/C").raw_arg(cmd);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    }
}

// ---------------------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------------------

fn parse_scenario_prompt(prompt: &str) -> Option<String> {
    let rest = prompt.trim().strip_prefix("@scenario")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let name = rest.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Print mode: the one-shot title run (`adapter.md` section 5.10). No scenario, no hook, no
/// transcript. Records `{argv, cwd, claudeConfigDir, stdinBytes, cardId}` (never the text),
/// then behaves as the sidecar's `titleRun` says.
fn run_print(argv: &[String]) -> i32 {
    if let Err(e) = args::parse_print(argv) {
        eprintln!("fake-cli: {e}");
        return EXIT_BAD_ARGV;
    }
    let cfg = match Config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("fake-cli: bad config: {e}");
            return EXIT_BAD_ARGV;
        }
    };
    let mut input = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut input) {
        eprintln!("fake-cli: cannot read standard input: {e}");
        return 1;
    }
    let dir = work_dir();
    let record = json!({
        "argv": argv,
        "cwd": std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "claudeConfigDir": std::env::var("CLAUDE_CONFIG_DIR").ok(),
        "stdinBytes": input.len(),
        "cardId": std::env::var("SWITCHYARD_CARD_ID").ok(),
    });
    let written = std::fs::create_dir_all(&dir).and_then(|()| {
        std::fs::write(
            dir.join(format!("print-{}.json", random_uuid())),
            record.to_string(),
        )
    });
    if let Err(e) = written {
        eprintln!("fake-cli: cannot write the print state file: {e}");
        return EXIT_SCENARIO_ERROR;
    }
    if let Some(ms) = cfg.title_run.delay_ms.filter(|m| *m > 0) {
        thread::sleep(Duration::from_millis(ms));
    }
    let out = match &cfg.title_run.stdout {
        Some(s) => s.clone(),
        None => {
            let text = String::from_utf8_lossy(&input);
            let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
            let words: Vec<&str> = first.split_whitespace().take(6).collect();
            format!("Fake: {}\n", words.join(" "))
        }
    };
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    cfg.title_run.exit_code.unwrap_or(0)
}

/// Run the fake CLI with the process arguments (without argv[0]); returns the exit code.
pub fn run(argv: Vec<String>) -> i32 {
    // First thing: the real CLI never dies of the default SIGTERM disposition, so neither may
    // the fake while it parses arguments or loads a scenario. A signal that arrives early is
    // held in PENDING_SIGNAL and handled at the first step.
    install_signal_handlers();
    if args::is_print(&argv) {
        return run_print(&argv);
    }
    let launch = match args::parse(&argv) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("fake-cli: {e}");
            return EXIT_BAD_ARGV;
        }
    };
    let cfg = match Config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("fake-cli: bad config: {e}");
            return EXIT_BAD_ARGV;
        }
    };
    if launch.version {
        println!("{} (Claude Code)", cfg.version());
        return 0;
    }

    let session_id = launch
        .session_id
        .clone()
        .or_else(|| launch.resume.clone())
        .unwrap_or_else(random_uuid);
    let state_path = work_dir().join(format!("{session_id}.state.json"));
    let mut state: Map<String, Value> = std::fs::read_to_string(&state_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let had_state = !state.is_empty();

    // Scenario selection (fake-cli.md section 2).
    let from_prompt = match &launch.prompt {
        Some(p) => match parse_scenario_prompt(p) {
            Some(n) => Some(n),
            None if cfg.prompt_scenarios.contains_key(p) => cfg.prompt_scenarios.get(p).cloned(),
            None => {
                eprintln!("fake-cli: no scenario selected: the prompt must be `@scenario <name>`");
                return EXIT_UNKNOWN_SCENARIO;
            }
        },
        None => None,
    };
    let name = if launch.generic {
        launch.scenario.clone().unwrap_or_default()
    } else if let Some(n) = from_prompt {
        n
    } else if launch.resume.is_some() {
        match state.get("resume").and_then(Value::as_str) {
            Some(n) if had_state => n.to_string(),
            _ => {
                println!(
                    "No conversation found with session ID: {}",
                    launch.resume.as_deref().unwrap_or_default()
                );
                return 1;
            }
        }
    } else {
        cfg.default_scenario
            .clone()
            .unwrap_or_else(|| "no-prompt".into())
    };

    let scenario = match Scenario::load(&cfg.scenario_dir(), &name) {
        Ok(s) => s,
        Err(LoadError::Unknown) => {
            println!("fake-cli: unknown scenario {name}");
            return EXIT_UNKNOWN_SCENARIO;
        }
        Err(LoadError::Invalid(e)) => {
            eprintln!("fake-cli: invalid scenario: {e}");
            return EXIT_UNKNOWN_SCENARIO;
        }
    };

    let settings = match &launch.settings {
        Some(p) => match Settings::load(p) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("fake-cli: {e}");
                return EXIT_BAD_ARGV;
            }
        },
        None => Settings::default(),
    };

    // `--append-system-prompt-file` (issue #10): the real CLI reads the file at start, so the
    // fake does too, and records the text for the harness. The text goes nowhere else.
    let append_system_prompt = match &launch.append_system_prompt_file {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(_) => {
                eprintln!("Error: cannot read {path}");
                return 1;
            }
        },
        None => None,
    };

    // The token this launch's relay would use (adapter.md section 4), saved so that a later
    // launch of the same session can present this one as stale.
    let mut tokens: Vec<String> = state
        .get("tokens")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if let Some(file) = &settings.token_file {
        match std::fs::read_to_string(file) {
            Ok(t) => tokens.push(t.trim().to_string()),
            Err(e) => {
                eprintln!("fake-cli: --token-file {file}: {e}");
                return EXIT_BAD_ARGV;
            }
        }
    }
    state.insert("tokens".into(), json!(tokens));

    // Remember the launch for resume and for harness assertions on argv.
    let mut launches = state
        .get("launches")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    launches.push(json!({
        "argv": argv,
        "scenario": scenario.name,
        "cwd": std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "cardId": std::env::var("SWITCHYARD_CARD_ID").ok(),
        "claudeConfigDir": std::env::var("CLAUDE_CONFIG_DIR").ok(),
        "appendSystemPrompt": append_system_prompt,
    }));
    state.insert("launches".into(), Value::Array(launches));
    if launch.resume.is_none() {
        state.insert("scenario".into(), json!(scenario.name));
        state.insert("resume".into(), json!(scenario.resume));
    }
    let mut totals = Totals::default();
    if let Some(c) = state.get("cost") {
        totals.usd = c["usd"].as_f64().unwrap_or(0.0);
        totals.input = c["input"].as_u64().unwrap_or(0);
        totals.output = c["output"].as_u64().unwrap_or(0);
        totals.cache_read = c["cacheRead"].as_u64().unwrap_or(0);
        totals.cache_creation = c["cacheCreation"].as_u64().unwrap_or(0);
    }

    set_raw_mode();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buf = [0u8; 256];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let permission_mode = launch
        .permission_mode
        .clone()
        .or_else(|| scenario.permission_mode.clone())
        .unwrap_or_else(|| "auto".into());
    let rc_connected =
        launch.remote_control.is_some() && scenario.remote_control == RemoteControlMode::Connect;
    let mut runner = Runner {
        cfg,
        cwd: std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        launch,
        scenario,
        settings,
        session_id,
        state_path,
        state,
        permission_mode,
        totals,
        start_time_ms: now_ms(),
        started: Instant::now(),
        session_started: false,
        tokens,
        interruptible: true,
        rc_connected,
        input: rx,
        inbuf: Vec::new(),
        stdin_closed: false,
    };
    // Saved before the first step so that a launch that dies abruptly (killSelf, SIGKILL)
    // still leaves its argv, token and remembered `resume` scenario behind.
    runner.save_state();
    runner.ensure_transcript();
    runner.run()
}
