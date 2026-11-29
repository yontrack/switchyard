//! Standalone harness for the fake CLI: builds a per-session settings file as the adapter
//! would (adapter.md section 4) whose hook commands point at the relay stub, launches the
//! fake with the adapter's argv, answers `waitInput` steps like a user, and returns
//! everything the fake did. The real `claude` binary is never involved.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use switchyard_fake_cli::scenario::{Action, Scenario};

pub const FAKE: &str = env!("CARGO_BIN_EXE_switchyard-fake-cli");
pub const STUB: &str = env!("CARGO_BIN_EXE_switchyard-fake-relay-stub");
pub const REPO_SCENARIOS: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/scenarios");
pub const BOUND: Duration = Duration::from_secs(30);

/// The twelve events the adapter registers (adapter.md section 4).
pub const REGISTERED: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "PermissionRequest",
    "PermissionDenied",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Isolated directory tree for one test: TMPDIR, HOME, cwd and a private copy of the fake
/// next to its sidecar config (so parallel tests can use different scenario directories).
pub struct TestEnv {
    pub root: PathBuf,
    pub tmp: PathBuf,
    pub home: PathBuf,
    pub work: PathBuf,
    pub scenarios: PathBuf,
    pub fake: PathBuf,
}

#[derive(Default)]
pub struct EnvOpts {
    /// Use a private scenario directory (empty) instead of the repository's.
    pub custom_scenarios: bool,
    pub version: Option<&'static str>,
}

impl TestEnv {
    pub fn new() -> TestEnv {
        Self::with(EnvOpts::default())
    }

    pub fn with(opts: EnvOpts) -> TestEnv {
        let root = std::env::temp_dir().join(format!(
            "swfake-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let tmp = root.join("tmp");
        let home = root.join("home");
        let work = root.join("work");
        let scenarios = if opts.custom_scenarios {
            root.join("scenarios")
        } else {
            PathBuf::from(REPO_SCENARIOS)
        };
        for d in [&tmp, &home, &work, &root.join("bin"), &scenarios] {
            std::fs::create_dir_all(d).unwrap();
        }
        // Canonical paths: the fake reports its cwd as the OS sees it (macOS /var -> /private/var).
        let root = root.canonicalize().unwrap();
        let tmp = tmp.canonicalize().unwrap();
        let home = home.canonicalize().unwrap();
        let work = work.canonicalize().unwrap();
        let fake = root.join("bin").join(format!(
            "switchyard-fake-cli{}",
            std::env::consts::EXE_SUFFIX
        ));
        std::fs::copy(FAKE, &fake).unwrap();
        let mut cfg = json!({ "scenarioDir": scenarios });
        if let Some(v) = opts.version {
            cfg["version"] = json!(v);
        }
        let mut sidecar = fake.clone().into_os_string();
        sidecar.push(".config.json");
        std::fs::write(sidecar, cfg.to_string()).unwrap();
        TestEnv {
            root,
            tmp,
            home,
            work,
            scenarios: if opts.custom_scenarios {
                scenarios.canonicalize().unwrap()
            } else {
                scenarios
            },
            fake,
        }
    }

    pub fn write_scenario(&self, name: &str, body: &Value) {
        std::fs::write(
            self.scenarios.join(format!("{name}.json")),
            serde_json::to_vec_pretty(body).unwrap(),
        )
        .unwrap();
    }

    /// Per-launch directory like `<app data>/run/<launch_id>/`, with the token and settings files.
    pub fn runtime_dir(&self, launch: &str) -> PathBuf {
        let d = self.root.join("run").join(launch);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("token"), "0123456789abcdef").unwrap();
        d
    }

    /// settings.json as in adapter.md section 4, with the stub in place of the app binary.
    pub fn write_settings(
        &self,
        run_dir: &Path,
        hook_timeout: f64,
        extra_hook_args: &[&str],
    ) -> PathBuf {
        let token = run_dir.join("token").to_string_lossy().into_owned();
        let mut hooks = serde_json::Map::new();
        for ev in REGISTERED {
            let mut args = vec![
                "relay".to_string(),
                "hook".into(),
                "--url".into(),
                "http://127.0.0.1:1/v1/hook/card-test".into(),
                "--token-file".into(),
                token.clone(),
            ];
            args.extend(extra_hook_args.iter().map(|s| s.to_string()));
            hooks.insert(
                (*ev).into(),
                json!([{ "hooks": [{ "type": "command", "command": STUB, "args": args, "timeout": hook_timeout }] }]),
            );
        }
        let status = format!(
            "\"{STUB}\" relay statusline --url http://127.0.0.1:1/v1/statusline/card-test --token-file \"{token}\" --print FAKESTATUS"
        );
        let path = run_dir.join("settings.json");
        std::fs::write(
            &path,
            json!({ "hooks": hooks, "statusLine": { "type": "command", "command": status } })
                .to_string(),
        )
        .unwrap();
        path
    }

    pub fn state_file(&self, session_id: &str) -> Value {
        let p = self
            .tmp
            .join("switchyard-fake-cli")
            .join(format!("{session_id}.state.json"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    pub fn transcript(&self, session_id: &str) -> Vec<Value> {
        let p = self
            .tmp
            .join("switchyard-fake-cli")
            .join(format!("{session_id}.jsonl"));
        match std::fs::read_to_string(p) {
            Ok(t) => t
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect(),
            Err(_) => vec![],
        }
    }

    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.fake);
        c.env_clear()
            .current_dir(&self.work)
            .env("TMPDIR", &self.tmp)
            .env("TMP", &self.tmp)
            .env("TEMP", &self.tmp)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("TERM", "xterm-256color")
            .env("SWITCHYARD_CARD_ID", "card-test");
        // The status line runs through the shell, which needs a PATH (the app passes one).
        if let Some(p) = std::env::var_os("PATH") {
            c.env("PATH", p);
        }
        if let Some(p) = std::env::var_os("SystemRoot") {
            c.env("SystemRoot", p);
        }
        c
    }

    /// HOME must stay empty: the fake never writes there (fake-cli.md section 6).
    pub fn assert_home_untouched(&self) {
        let n = std::fs::read_dir(&self.home).unwrap().count();
        assert_eq!(n, 0, "the fake wrote into HOME");
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// How a launch is built, mirroring adapter.md section 5.3.
#[derive(Clone, Default)]
pub struct LaunchOpts {
    pub session_id: String,
    pub resume: bool,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub permission_mode: Option<String>,
    pub add_dirs: Vec<String>,
    pub generic_scenario: Option<String>,
    pub hook_timeout: Option<f64>,
    pub extra_hook_args: Vec<String>,
}

impl LaunchOpts {
    pub fn fresh(scenario: &str) -> LaunchOpts {
        LaunchOpts {
            session_id: new_session_id(),
            prompt: Some(format!("@scenario {scenario}")),
            ..Default::default()
        }
    }
    pub fn resume(session_id: &str, scenario: Option<&str>) -> LaunchOpts {
        LaunchOpts {
            session_id: session_id.into(),
            resume: true,
            prompt: scenario.map(|s| format!("@scenario {s}")),
            ..Default::default()
        }
    }
    pub fn generic(scenario: &str) -> LaunchOpts {
        LaunchOpts {
            session_id: new_session_id(),
            generic_scenario: Some(scenario.into()),
            ..Default::default()
        }
    }
}

pub fn new_session_id() -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    format!(
        "00000000-0000-4000-8000-{:08x}{:04x}",
        std::process::id(),
        n
    )
}

pub fn build_args(env: &TestEnv, o: &LaunchOpts) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if let Some(s) = &o.generic_scenario {
        a.extend(["--generic".into(), "--scenario".into(), s.clone()]);
        return a;
    }
    let run = env.runtime_dir(&format!(
        "launch-{}-{:06}",
        o.session_id,
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let settings = env.write_settings(
        &run,
        o.hook_timeout.unwrap_or(15.0),
        &o.extra_hook_args
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    a.extend(["--settings".into(), settings.to_string_lossy().into_owned()]);
    a.extend([
        if o.resume { "--resume" } else { "--session-id" }.to_string(),
        o.session_id.clone(),
    ]);
    if let Some(m) = &o.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(m) = &o.permission_mode {
        a.extend(["--permission-mode".into(), m.clone()]);
    }
    if !o.add_dirs.is_empty() {
        a.push("--add-dir".into());
        a.extend(o.add_dirs.iter().cloned());
    }
    a.extend(["-n".into(), "Switchyard: test card".into()]);
    if let Some(p) = &o.prompt {
        a.push(p.clone());
    }
    a
}

/// Everything observed about one launch.
pub struct Outcome {
    pub events: Vec<Value>,
    pub hooks: Vec<Value>,
    pub status_lines: Vec<Value>,
    pub output: String,
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub stderr: String,
    pub args: Vec<String>,
}

impl Outcome {
    pub fn hook_names(&self) -> Vec<String> {
        self.hooks
            .iter()
            .map(|h| {
                h["body"]["hook_event_name"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string()
            })
            .collect()
    }
}

pub fn read_events(run_dir_events: &Path) -> Vec<Value> {
    match std::fs::read_to_string(run_dir_events) {
        Ok(t) => t
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect(),
        Err(_) => vec![],
    }
}

/// All `events.jsonl` logs written by the stub for the launch's runtime dirs.
pub fn all_events(env: &TestEnv, session_id: &str) -> Vec<Value> {
    let run = env.root.join("run");
    let mut dirs: Vec<PathBuf> = match std::fs::read_dir(&run) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&format!("launch-{session_id}-")))
            })
            .collect(),
        Err(_) => vec![],
    };
    dirs.sort();
    let mut v = Vec::new();
    for d in dirs {
        v.extend(read_events(&d.join("events.jsonl")));
    }
    v
}

/// Count of stub invocations the steps before `idx` produce.
pub fn logged_before(sc: &Scenario, idx: usize, settings: bool) -> usize {
    if !settings {
        return 0;
    }
    sc.steps[..idx]
        .iter()
        .filter(|s| match &s.action {
            Action::Hook { event, .. } => REGISTERED.contains(&event.as_str()),
            Action::StatusLine { .. } => true,
            _ => false,
        })
        .count()
}

/// What the harness does at each point where the fake waits or hangs.
pub enum Drive {
    /// Type these bytes once `events` stub invocations of THIS launch are logged.
    Type { bytes: Vec<u8>, events: usize },
    /// Stop the fake like `session_stop` would (SIGTERM) once `events` are logged.
    Stop { events: usize },
}

pub fn plan(sc: &Scenario, settings: bool) -> Vec<Drive> {
    let mut v = Vec::new();
    for (i, s) in sc.steps.iter().enumerate() {
        match &s.action {
            Action::WaitInput { matcher, .. } => v.push(Drive::Type {
                bytes: matcher.as_bytes().to_vec(),
                events: logged_before(sc, i, settings),
            }),
            Action::Hang => v.push(Drive::Stop {
                events: logged_before(sc, i, settings),
            }),
            _ => {}
        }
    }
    v
}

pub fn send_term(child: &Child) {
    #[cfg(unix)]
    // SAFETY: plain kill(2) on a child we own.
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    #[cfg(not(unix))]
    {
        // Windows has no SIGTERM; callers skip signal assertions there.
        let _ = child;
    }
}

pub fn exit_parts(st: std::process::ExitStatus) -> (Option<i32>, Option<i32>) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        (st.code(), st.signal())
    }
    #[cfg(not(unix))]
    {
        (st.code(), None)
    }
}

/// Launch with piped stdio, drive the plan, wait up to `BOUND`.
pub fn run(env: &TestEnv, scenario: Option<&Scenario>, o: &LaunchOpts) -> Outcome {
    let args = build_args(env, o);
    let mut child = env
        .command()
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let err_buf = Arc::new(Mutex::new(Vec::new()));
    let readers: Vec<_> = [
        (
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            out_buf.clone(),
        ),
        (
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            err_buf.clone(),
        ),
    ]
    .into_iter()
    .map(|(r, buf)| {
        let mut r = r.unwrap();
        thread::spawn(move || {
            let mut chunk = [0u8; 1024];
            while let Ok(n) = r.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.lock().unwrap().extend_from_slice(&chunk[..n]);
            }
        })
    })
    .collect();

    let mut stdin = child.stdin.take().unwrap();
    let steps = scenario
        .map(|s| plan(s, o.generic_scenario.is_none()))
        .unwrap_or_default();
    let session_id = o.session_id.clone();
    let base = all_events(env, &session_id).len();
    let started = Instant::now();
    let mut stopped = false;
    'plan: for d in steps {
        let need = match &d {
            Drive::Type { events, .. } | Drive::Stop { events } => *events,
        };
        loop {
            if child.try_wait().unwrap().is_some() {
                break 'plan; // exited early; the caller's assertions explain why
            }
            if all_events(env, &session_id).len() >= base + need {
                break;
            }
            assert!(
                started.elapsed() < BOUND,
                "scenario did not reach {need} logged events"
            );
            thread::sleep(Duration::from_millis(5));
        }
        // No settling sleep: the fake raw-modes the terminal before its first event and keeps
        // early input buffered, so typing as soon as the event is logged is safe.
        match d {
            Drive::Type { bytes, .. } => {
                let _ = stdin.write_all(&bytes);
                let _ = stdin.flush();
            }
            Drive::Stop { .. } => {
                stop(&mut child);
                stopped = true;
            }
        }
    }
    let _ = stopped;
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st;
        }
        if started.elapsed() > BOUND {
            let _ = child.kill();
            panic!("fake did not finish within {BOUND:?}");
        }
        thread::sleep(Duration::from_millis(10));
    };
    drop(stdin);
    for r in readers {
        let _ = r.join();
    }
    let events: Vec<Value> = all_events(env, &session_id)
        .into_iter()
        .skip(base)
        .collect();
    let (code, signal) = exit_parts(status);
    Outcome {
        hooks: events
            .iter()
            .filter(|e| e["kind"] == "hook")
            .cloned()
            .collect(),
        status_lines: events
            .iter()
            .filter(|e| e["kind"] == "statusline")
            .cloned()
            .collect(),
        events,
        output: String::from_utf8_lossy(&out_buf.lock().unwrap()).into_owned(),
        stderr: String::from_utf8_lossy(&err_buf.lock().unwrap()).into_owned(),
        code,
        signal,
        args,
    }
}

fn stop(child: &mut Child) {
    #[cfg(unix)]
    send_term(child);
    #[cfg(not(unix))]
    let _ = child.kill();
}

pub fn load(name: &str) -> Scenario {
    Scenario::load(Path::new(REPO_SCENARIOS), name).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}
