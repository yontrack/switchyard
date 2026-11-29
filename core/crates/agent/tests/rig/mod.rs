//! Rig for the integration tests that run the FAKE CLI through the adapter, the platform
//! PTY, the real `switchyard-relay` binary and the `RelayServer`, and feed what comes out
//! into `SessionMachine` (`docs/contracts/fake-cli.md` section 7).
//!
//! Unix only: the fake's signal handling and the PTY tests are Unix-first. The rig never
//! starts the real `claude`: the child PATH has no `claude` (checked in `Rig::new`), the
//! probe accepts the fake path only, and nothing here calls a model.
//!
//! Synchronisation: everything is event driven. The test thread blocks on one channel that
//! the relay server sink, the PTY reader and the process reaper write to. The only waits are
//! `recv_timeout` calls (which also pace `poll`) and one overall deadline.

#![cfg(unix)]
#![allow(dead_code)]

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use switchyard_agent::{
    AdapterOutput, AgentAdapter, AgentProbe, AgentSession, ClaudeCodeAdapter, Delivery,
    DeliveryKind, GenericAdapter, LaunchKind, LaunchRequest, LaunchSpec, MetadataUpdate,
    ProbeContext, PtySize, RelayRegistration, RelayServer, SessionEvidence, SettingsLookup,
    TokenRegistry,
};
use switchyard_platform::paths::DataDir;
use switchyard_platform::process::ExitInfo;
use switchyard_platform::pty::{PtySession, PtySpawnSpec, spawn};
use switchyard_platform::{env as penv, process};
use switchyard_state::{
    Disposition, Effect, MachineConfig, MachineEvent, MachineInput, NotificationKind,
    SessionMachine, SessionState,
};
use uuid::Uuid;

/// How often `poll` runs while the process is alive (contract: every 200 ms, or more often).
const POLL_EVERY: Duration = Duration::from_millis(50);
/// No scenario runs this long; a hang fails the test instead of the CI job.
const DEADLINE: Duration = Duration::from_secs(90);

pub fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// `SWITCHYARD_E2E_BIN_DIR`, else the Cargo target directory of the current profile
/// (`fake-cli.md` section 7). Cargo's layout of test executables differs between versions
/// (`<target>/<profile>/deps/` or `<target>/<profile>/build/<crate>/<hash>/out/`), so the
/// directory is the nearest ancestor of the test executable that holds the binary.
pub fn bin(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(dir) = std::env::var_os("SWITCHYARD_E2E_BIN_DIR") {
        let path = PathBuf::from(dir).join(&file);
        assert!(path.is_file(), "{} does not exist", path.display());
        return path;
    }
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            panic!(
                "{file} is not built; run `cargo build -p switchyard-fake-cli -p switchyard-relay` \
                 (cargo test --workspace builds both)"
            )
        })
}

pub fn scenario_file(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/scenarios")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

/// The `rows` a scenario file claims to cover.
pub fn claimed_rows(name: &str) -> Vec<String> {
    scenario_file(name)["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn unique_dir(label: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "sy-rig-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    // Resolved, so paths in payloads and in the fake's state compare equal.
    std::fs::canonicalize(&dir).unwrap()
}

enum Msg {
    Delivery(Delivery),
    Output { launch: u64, bytes: Vec<u8> },
    Exit { launch: u64, info: ExitInfo },
}

/// Everything one launch produced.
#[derive(Debug, Default)]
pub struct RunLog {
    /// States entered, in order (the first is the state after `launched`).
    pub states: Vec<SessionState>,
    pub notifications: Vec<NotificationKind>,
    /// `(event type, row)` of every applied step.
    pub rows: Vec<&'static str>,
    pub evidence: Vec<SessionEvidence>,
    pub metadata: Vec<MetadataUpdate>,
    /// Hook and status line bodies the relay server handed over.
    pub hooks: usize,
    pub status_lines: usize,
    pub exit: Option<ExitInfo>,
    /// Terminal bytes (test only; never printed).
    pub terminal: Vec<u8>,
    pub final_state: Option<SessionState>,
    pub session_end_reason: Option<String>,
    pub dispositions_stale_or_ignored: usize,
}

/// What a reaction sees after each machine step.
pub struct Obs<'a> {
    pub event: &'a MachineEvent,
    pub state: SessionState,
    pub notifications: &'a [NotificationKind],
    /// Every machine event so far, this one last.
    pub events: &'a [MachineEvent],
}

pub struct Rig {
    pub root: PathBuf,
    pub data: DataDir,
    pub home: PathBuf,
    pub tmp: PathBuf,
    pub work: PathBuf,
    pub fake: PathBuf,
    pub relay: PathBuf,
    pub path_env: OsString,
    pub registry: Arc<TokenRegistry>,
    pub server: RelayServer,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    launches: AtomicU64,
}

pub struct LaunchParams {
    pub card_id: String,
    pub cli_session_id: Option<Uuid>,
    pub kind: LaunchKind,
    pub model: Option<String>,
    pub permission_mode: Option<switchyard_model::PermissionMode>,
    pub additional_dirs: Vec<PathBuf>,
    pub generic_command: Option<Vec<String>>,
}

impl LaunchParams {
    pub fn claude(card_id: &str, cli: Uuid, kind: LaunchKind) -> Self {
        Self {
            card_id: card_id.to_owned(),
            cli_session_id: Some(cli),
            kind,
            model: None,
            permission_mode: None,
            additional_dirs: Vec::new(),
            generic_command: None,
        }
    }
}

pub fn fresh(scenario: &str) -> LaunchKind {
    LaunchKind::Fresh {
        prompt: Some(format!("@scenario {scenario}")),
    }
}

impl Rig {
    pub fn new(label: &str) -> Self {
        let root = unique_dir(label);
        let data = DataDir::resolve(Some(root.join("data"))).unwrap();
        data.create_all().unwrap();
        let home = root.join("home");
        let tmp = root.join("tmp");
        let work = root.join("work");
        for d in [&home, &tmp, &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        let fake = bin("switchyard-fake-cli");
        let relay = bin("switchyard-relay");
        // No `claude` on the child PATH, and the harness fails if one is found (fake-cli.md 7).
        let path_env = OsString::from("/usr/bin:/bin");
        assert!(
            penv::resolve_program("claude", &path_env).is_none(),
            "a real `claude` is on the test PATH"
        );

        let (tx, rx) = mpsc::channel();
        let registry = Arc::new(TokenRegistry::new());
        let sink_tx = tx.clone();
        let server = RelayServer::start(
            Arc::clone(&registry),
            Arc::new(move |d| {
                let _ = sink_tx.send(Msg::Delivery(d));
            }),
            Arc::new(now_ms),
        )
        .unwrap();
        Rig {
            root,
            data,
            home,
            tmp,
            work,
            fake,
            relay,
            path_env,
            registry,
            server,
            tx,
            rx,
            launches: AtomicU64::new(0),
        }
    }

    /// The fake's per-session state file (`fake-cli.md` section 1), in this rig's `TMPDIR`.
    /// Create the fake's transcript file empty, as the real CLI has it by the time of the
    /// first prompt. The fake creates it only at its first `transcript` step, so a scenario
    /// whose first transcript line is an interrupt record would otherwise have that line
    /// read as history (finding F1 in the report).
    pub fn touch_transcript(&self, cli_session_id: Uuid) {
        let dir = self.tmp.join("switchyard-fake-cli");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{cli_session_id}.jsonl")), b"").unwrap();
    }

    pub fn fake_state(&self, cli_session_id: Uuid) -> Value {
        let p = self
            .tmp
            .join("switchyard-fake-cli")
            .join(format!("{cli_session_id}.state.json"));
        serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap()
    }

    pub fn probe_ctx(&self, program: &Path) -> ProbeContext {
        ProbeContext {
            path_env: self.path_env.clone(),
            override_program: Some(program.to_path_buf()),
            allow_path_lookup: false,
            allowed_program: Some(self.fake.clone()),
        }
    }

    fn parent_env(&self) -> Vec<(OsString, OsString)> {
        let kv = |k: &str, v: &OsString| (OsString::from(k), v.clone());
        vec![
            kv("HOME", &self.home.clone().into_os_string()),
            kv("USER", &OsString::from("rig")),
            kv("TMPDIR", &self.tmp.clone().into_os_string()),
            // Must be filtered out by the allowlist.
            kv("ANTHROPIC_API_KEY", &OsString::from("must-not-pass")),
            kv("CLAUDE_CODE_CHILD_SESSION", &OsString::from("1")),
            kv("SWITCHYARD_E2E_BIN_DIR", &OsString::from("must-not-pass")),
        ]
    }

    /// Probe, register the token, build the launch, spawn it in the platform PTY and open
    /// the session: the sequence the core runs (`commands.md` section 4.7).
    pub fn launch(&self, p: LaunchParams) -> Running {
        let generic = p.generic_command.is_some();
        let launch_no = self.launches.fetch_add(1, Ordering::Relaxed) + 1;
        let launch_id = Uuid::new_v4().to_string();
        let adapter: Box<dyn AgentAdapter> = if generic {
            Box::new(GenericAdapter::new())
        } else {
            Box::new(ClaudeCodeAdapter::new())
        };
        let program = match &p.generic_command {
            Some(c) => PathBuf::from(&c[0]),
            None => self.fake.clone(),
        };
        let probe = adapter.probe(&self.probe_ctx(&program));
        assert_eq!(probe.program.as_deref(), Some(self.fake.as_path()));

        let req = LaunchRequest {
            card_id: p.card_id.clone(),
            card_title: "Rig card".into(),
            session_id: format!("session-{launch_no}"),
            launch_id: launch_id.clone(),
            cli_session_id: p.cli_session_id,
            kind: p.kind.clone(),
            cwd: self.work.clone(),
            additional_dirs: p.additional_dirs.clone(),
            model: p.model.clone(),
            permission_mode: p.permission_mode,
            generic_command: p.generic_command.clone(),
            size: PtySize {
                cols: 100,
                rows: 30,
            },
            base_env: penv::child_env(&self.parent_env(), &self.path_env),
            settings_lookup: SettingsLookup {
                home_dir: self.home.clone(),
                managed_settings_dir: None,
                project_root: None,
            },
        };

        let (relay_reg, token) = if generic {
            (None, None)
        } else {
            let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
            let runtime_dir = self.data.create_runtime_dir(&launch_id).unwrap();
            self.registry.register(&p.card_id, &launch_id, &token);
            (
                Some(RelayRegistration {
                    endpoint: self.server.local_addr(),
                    token: token.clone(),
                    relay_program: self.relay.clone(),
                    runtime_dir,
                }),
                Some(token),
            )
        };
        let spec = adapter
            .build_launch(&req, relay_reg.as_ref(), &probe)
            .expect("build_launch");

        let pty = Arc::new(
            spawn(PtySpawnSpec {
                program: spec.program.clone(),
                args: spec.args.clone(),
                env: spec.env.clone(),
                cwd: spec.cwd.clone(),
                size: req.size,
            })
            .expect("pty spawn"),
        );
        let session = adapter.open_session(&req, &spec);

        let mut reader = pty.take_reader().expect("reader");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx
                            .send(Msg::Output {
                                launch: launch_no,
                                bytes: buf[..n].to_vec(),
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
        let tx = self.tx.clone();
        let waiter = Arc::clone(&pty);
        std::thread::spawn(move || {
            let info = waiter.wait();
            let _ = tx.send(Msg::Exit {
                launch: launch_no,
                info,
            });
        });

        let hooks_expected = !generic;
        let initial_prompt = matches!(
            &p.kind,
            LaunchKind::Fresh { prompt: Some(_) } | LaunchKind::Resume { prompt: Some(_) }
        );
        let resume = matches!(&p.kind, LaunchKind::Resume { .. });
        Running {
            launch_no,
            launch_id,
            card_id: p.card_id,
            adapter,
            spec,
            probe,
            token,
            session,
            pty,
            machine: SessionMachine::new_draft(now_ms(), MachineConfig::default()),
            log: RunLog::default(),
            launched: MachineEvent::Launched {
                resume,
                initial_prompt,
                hooks_expected,
            },
            events: Vec::new(),
        }
    }

    /// Run one launch to its end, calling `react` after every machine step. `react` returns
    /// bytes to type into the terminal. Returns when the process has exited and the
    /// machine has seen `processExited`.
    pub fn run(
        &self,
        mut run: Running,
        mut react: impl FnMut(&Obs<'_>) -> Vec<&'static [u8]>,
    ) -> Finished {
        let started = Instant::now();
        let launched = run.launched.clone();
        run.feed(now_ms(), launched, &mut react);
        let mut last_poll = Instant::now();
        loop {
            assert!(
                started.elapsed() < DEADLINE,
                "scenario did not finish; states so far: {:?}",
                run.log.states
            );
            match self.rx.recv_timeout(POLL_EVERY) {
                Ok(Msg::Delivery(d)) => {
                    if d.card_id != run.card_id {
                        continue;
                    }
                    assert_eq!(d.launch_id, run.launch_id, "a delivery of another launch");
                    let outs = match d.kind {
                        DeliveryKind::Hook => {
                            run.log.hooks += 1;
                            run.session.on_hook(&d.body, d.at)
                        }
                        DeliveryKind::StatusLine => {
                            run.log.status_lines += 1;
                            run.session.on_status_line(&d.body, d.at)
                        }
                    };
                    run.apply(d.at, outs, &mut react);
                }
                Ok(Msg::Output { launch, bytes }) if launch == run.launch_no => {
                    run.session.on_pty_output(bytes.len(), now_ms());
                    run.log.terminal.extend_from_slice(&bytes);
                }
                Ok(Msg::Exit { launch, info }) if launch == run.launch_no => {
                    // The transcript may hold lines the last tick has not read.
                    let at = now_ms();
                    let outs = run.session.poll(at);
                    run.apply(at, outs, &mut react);
                    run.log.exit = Some(info);
                    run.feed(
                        now_ms(),
                        MachineEvent::ProcessExited {
                            code: info.code,
                            signal: info.signal,
                        },
                        &mut react,
                    );
                    break;
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => panic!("rig channel closed"),
            }
            if last_poll.elapsed() >= POLL_EVERY {
                last_poll = Instant::now();
                let at = now_ms();
                let outs = run.session.poll(at);
                run.apply(at, outs, &mut react);
            }
        }
        // Drain what the reader saw after the exit, for the terminal assertions.
        while let Ok(m) = self.rx.try_recv() {
            if let Msg::Output { launch, bytes } = m
                && launch == run.launch_no
            {
                run.log.terminal.extend_from_slice(&bytes);
            }
        }
        // After exit, as the core does: unregister, then clean up.
        self.registry.unregister(&run.card_id, &run.launch_id);
        run.adapter.cleanup(&run.spec).expect("cleanup");
        let st = run.machine.status();
        run.log.final_state = Some(st.state);
        run.log.session_end_reason = st.exit.and_then(|e| e.session_end_reason);
        Finished {
            log: run.log,
            spec: run.spec,
            token: run.token,
            events: run.events,
            machine: run.machine,
        }
    }
}

pub struct Running {
    launch_no: u64,
    pub launch_id: String,
    pub card_id: String,
    adapter: Box<dyn AgentAdapter>,
    pub spec: LaunchSpec,
    pub probe: AgentProbe,
    pub token: Option<String>,
    session: Box<dyn AgentSession>,
    pty: Arc<PtySession>,
    machine: SessionMachine,
    pub log: RunLog,
    launched: MachineEvent,
    events: Vec<MachineEvent>,
}

impl Running {
    /// Continue with the card's existing machine instead of a new draft one.
    pub fn with_machine(mut self, machine: SessionMachine) -> Self {
        self.machine = machine;
        self
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        self.session.on_pty_input(now_ms());
        self.pty.write_all(bytes).expect("type into the terminal");
    }

    fn apply(
        &mut self,
        at: i64,
        outs: Vec<AdapterOutput>,
        react: &mut impl FnMut(&Obs<'_>) -> Vec<&'static [u8]>,
    ) {
        for o in outs {
            match o {
                AdapterOutput::Machine(e) => self.feed(at, e, react),
                AdapterOutput::Evidence(k) => self.log.evidence.push(k),
                AdapterOutput::Metadata(m) => self.log.metadata.push(m),
                AdapterOutput::CliSessionIdChanged { .. } | AdapterOutput::Notice(_) => {}
            }
        }
    }

    fn feed(
        &mut self,
        at: i64,
        event: MachineEvent,
        react: &mut impl FnMut(&Obs<'_>) -> Vec<&'static [u8]>,
    ) {
        self.events.push(event.clone());
        let out = self.machine.step(MachineInput {
            at,
            event: event.clone(),
        });
        if out.disposition == Disposition::Applied {
            if let Some(row) = out.row {
                self.log.rows.push(row);
            }
            if let Some(via) = out.via {
                self.log.rows.push(via);
            }
        } else {
            self.log.dispositions_stale_or_ignored += 1;
        }
        for e in &out.effects {
            if let Effect::Notify { kind } = e {
                self.log.notifications.push(*kind);
            }
        }
        if self.log.states.last() != Some(&out.status.state) {
            self.log.states.push(out.status.state);
        }
        let typed = react(&Obs {
            event: &event,
            state: out.status.state,
            notifications: &self.log.notifications,
            events: &self.events,
        });
        for bytes in typed {
            self.type_bytes(bytes);
        }
    }
}

pub struct Finished {
    pub log: RunLog,
    pub spec: LaunchSpec,
    pub token: Option<String>,
    pub events: Vec<MachineEvent>,
    /// The card's machine, to carry into the next launch of the same card (a resume or a
    /// restart finds it in `ended` or `failed`, rows T52 and T52b).
    pub machine: SessionMachine,
}

/// Applied rows, deduplicated, in first-seen order.
pub fn observed_rows(log: &RunLog) -> Vec<&'static str> {
    let mut seen = Vec::new();
    for r in &log.rows {
        if !seen.contains(r) {
            seen.push(*r);
        }
    }
    seen
}

pub fn run_capture_ok(program: &Path, args: &[&str]) -> String {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let out = process::run_capture(program, &args, &[], None, Duration::from_secs(10)).unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}
