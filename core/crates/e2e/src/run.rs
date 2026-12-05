//! The scenario executor: reads a scenario's `expect` list and walks it against a real
//! `AppCore` (`fake-cli.md` section 7.1).
//!
//! Synchronisation is on observable things only: collected core events, the core's delivery
//! counts, and bytes the harness has typed. The few waits that poll do so on a short tick that
//! is also woken by every event, always against a deadline, and a failure says what was awaited
//! and what was last seen (states, notice kinds, event labels) but never a prompt or terminal
//! content.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use switchyard_agent::claude::REGISTERED_EVENTS;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::{MachineConfig, MachineInput, SessionMachine};
use switchyard_store::Store;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::events::Frames;
use crate::rig::{CardSpec, Rig, in_place};
use crate::scenario::{Chain, Expectation, Plan, Scenario};

/// Longest wait for any single thing to happen (a step, an exit). Generous: nothing waits this
/// long on a healthy run.
pub const WAIT: Duration = Duration::from_secs(30);
/// Allowance added to an expectation's `withinMs` for machine load. The contract's one second
/// is a product latency budget; a loaded CI runner must not turn it into a flaky test.
pub const LOAD_ALLOWANCE: Duration = Duration::from_secs(4);
/// The contract bounds a scenario run at 30 s of wall time; the harness allows this much under
/// load before it gives up.
pub const SCENARIO_LIMIT: Duration = Duration::from_secs(90);

/// How many scenarios run at once (`SWITCHYARD_E2E_PARALLEL`, default 8).
pub async fn permit() -> tokio::sync::OwnedSemaphorePermit {
    static SEM: OnceLock<Arc<Semaphore>> = OnceLock::new();
    let sem = SEM.get_or_init(|| {
        let n = std::env::var("SWITCHYARD_E2E_PARALLEL")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(8);
        Arc::new(Semaphore::new(n))
    });
    sem.clone().acquire_owned().await.expect("semaphore")
}

/// The step ids of one launch of a scenario, with what the harness waits for on each.
struct Launch {
    /// Step id to k: the step is the k-th relayed one (`processed` reaches k).
    relayed: HashMap<String, u64>,
    /// Step id to the absolute `rejected` count it produces.
    rejected: HashMap<String, u64>,
    /// `waitInput` steps in order: (step id, bytes to type).
    waits: Vec<(Option<String>, String)>,
    /// Ids of `output` steps (the harness waits for the terminal to show output before it
    /// acts on one: the fake sets raw mode before its first output).
    outputs: std::collections::HashSet<String>,
    /// How many `typeAnswer` have been performed in this launch.
    typed: usize,
    /// Events of this card's `sy:session-exited` before this launch started.
    exit_base: usize,
    live: bool,
}

impl Launch {
    fn new(scenario: &Scenario, generic: bool, rejected_base: u64, exit_base: usize) -> Launch {
        let mut relayed = HashMap::new();
        let mut rejected = HashMap::new();
        let mut waits = Vec::new();
        let mut outputs = std::collections::HashSet::new();
        let (mut k, mut r) = (0u64, rejected_base);
        for step in &scenario.steps {
            match step.kind.as_str() {
                "hook" if !generic => {
                    let event = step.event.as_deref().unwrap_or("");
                    if step.token.as_deref() == Some("previousLaunch") {
                        r += 1;
                        if let Some(id) = &step.id {
                            rejected.insert(id.clone(), r);
                        }
                    } else if REGISTERED_EVENTS.contains(&event) {
                        k += 1;
                        if let Some(id) = &step.id {
                            relayed.insert(id.clone(), k);
                        }
                    }
                }
                "statusLine" if !generic => {
                    k += 1;
                    if let Some(id) = &step.id {
                        relayed.insert(id.clone(), k);
                    }
                }
                "output" => {
                    if let Some(id) = &step.id {
                        outputs.insert(id.clone());
                    }
                }
                // Bytes the core types itself (`CORE:`, Remote Control) need no `typeAnswer`.
                "waitInput" if step.note.as_deref().is_some_and(|n| n.starts_with("CORE:")) => {}
                "waitInput" => waits.push((
                    step.id.clone(),
                    step.match_bytes.clone().expect("waitInput has a match"),
                )),
                _ => {}
            }
        }
        Launch {
            relayed,
            rejected,
            waits,
            outputs,
            typed: 0,
            exit_base,
            live: true,
        }
    }
}

struct CardRun {
    id: String,
    title: String,
    launch: Launch,
    /// The terminal view attached to the current launch.
    frames: Frames,
    /// Index into the collected events: notifications before it are "previous".
    notif_cursor: usize,
}

/// What a finished run reports to the test.
#[derive(Debug)]
pub struct Outcome {
    pub scenario: String,
    /// Rows the scenario file claims.
    pub claimed: Vec<String>,
    /// Rows the state machine applied in the scenario's launches, sorted, without duplicates.
    pub applied: BTreeSet<String>,
    /// Claimed rows that were not applied.
    pub missing: Vec<String>,
    /// Where replaying the logged inputs through the machine disagrees with the log.
    pub replay_mismatches: Vec<String>,
    /// FNV-1a over the planted settings files under the temp home's `.claude`, before the run
    /// and after it.
    pub settings_hash_before: u64,
    pub settings_hash_after: u64,
    /// The names directly under the temp home after the run.
    pub home_top_level: Vec<String>,
    pub wall: Duration,
}

/// FNV-1a 64 over the paths and bytes of `files`, in order.
pub fn hash_files(files: &[(std::path::PathBuf, Vec<u8>)]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let mut sorted: Vec<_> = files.iter().collect();
    sorted.sort();
    for (path, bytes) in sorted {
        feed(path.to_string_lossy().as_bytes());
        feed(bytes);
    }
    hash
}

pub struct Run {
    rig: Rig,
    plan: Plan,
    cards: Vec<CardRun>,
    progress: Arc<Mutex<String>>,
    /// Session ids started for the cards, all phases.
    sessions: BTreeSet<(usize, String)>,
    /// Launch ids of the target phase.
    launches: BTreeSet<String>,
    /// Index into the collector from which launch ids still have to be harvested.
    harvest_from: usize,
    /// Scenario file of the phase being run.
    scenario_name: String,
}

type Res<T> = Result<T, String>;

/// Runs one scenario by name against a fresh isolated `AppCore`, with the scenario's own
/// expectations as the assertions. `Err` carries the failure message.
pub async fn run_scenario(name: &str) -> Res<Outcome> {
    let _permit = permit().await;
    let started = Instant::now();
    let progress = Arc::new(Mutex::new(String::from("starting")));
    let result = tokio::time::timeout(SCENARIO_LIMIT, run_inner(name, progress.clone())).await;
    match result {
        Ok(Ok(mut outcome)) => {
            outcome.wall = started.elapsed();
            Ok(outcome)
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err(format!(
            "scenario `{name}` did not finish within {SCENARIO_LIMIT:?}; last progress: {}",
            progress.lock().map(|p| p.clone()).unwrap_or_default()
        )),
    }
}

async fn run_inner(name: &str, progress: Arc<Mutex<String>>) -> Res<Outcome> {
    let target = Scenario::load(name);
    let plan = Plan::for_scenario(&target);
    let first = match &plan.chain {
        Some(Chain::Resume { earlier, .. } | Chain::Restart { earlier, .. }) => {
            Scenario::load(earlier)
        }
        None => target.clone(),
    };
    let mut rig = Rig::new(plan.fake_version.as_deref()).await;
    rig.prepare_board().await;
    let planted = rig.plant_home_settings();

    let mut run = Run {
        rig,
        plan,
        cards: Vec::new(),
        progress,
        sessions: BTreeSet::new(),
        launches: BTreeSet::new(),
        harvest_from: 0,
        scenario_name: first.name.clone(),
    };
    run.create_cards(&first).await?;
    run.start_cards(&first).await?;
    run.run_phase(&first).await?;

    if let Some(chain) = run.plan.chain.clone() {
        run.launches.clear();
        run.harvest_from = run.rig.events.len();
        run.scenario_name = target.name.clone();
        run.begin_chain(&chain, &target).await?;
        run.run_phase(&target).await?;
    }
    run.finish(&target, &planted).await
}

impl Run {
    fn note(&self, text: impl Into<String>) {
        if let Ok(mut p) = self.progress.lock() {
            *p = text.into();
        }
    }

    // ---- set-up ----------------------------------------------------------------------------

    async fn create_cards(&mut self, first: &Scenario) -> Res<()> {
        let shared = self.rig.work_dir("shared");
        for n in 0..self.plan.cards {
            let dir = if self.plan.shared_directory {
                shared.clone()
            } else {
                self.rig.work_dir(&format!("card-{n}"))
            };
            let (draft, generic_command) = if self.plan.generic {
                (
                    None,
                    Some(vec![
                        self.rig.fake.to_string_lossy().into_owned(),
                        "--generic".to_owned(),
                        "--scenario".to_owned(),
                        first.name.clone(),
                    ]),
                )
            } else if self.plan.empty_draft {
                (None, None)
            } else {
                (Some(format!("@scenario {}", first.name)), None)
            };
            let title = if self.plan.remote_control.is_some() {
                // The name the argv assertion expects (`fake-cli.md` section 5).
                "Remote Control card".to_owned()
            } else {
                format!("e2e {} {n}", first.name)
            };
            let card = self
                .rig
                .create_card_with(
                    CardSpec {
                        title,
                        draft,
                        generic_command,
                        directories: vec![in_place(&dir)],
                    },
                    self.plan.remote_control,
                )
                .await;
            self.cards.push(CardRun {
                id: card.id.clone(),
                title: card.title.clone(),
                launch: Launch::new(first, self.plan.generic, 0, 0),
                frames: Frames::default(),
                notif_cursor: 0,
            });
        }
        Ok(())
    }

    async fn start_cards(&mut self, scenario: &Scenario) -> Res<()> {
        for i in 0..self.cards.len() {
            self.start_card(i, scenario).await?;
        }
        Ok(())
    }

    /// `session_start` on card `i`, then fresh launch tracking for it.
    async fn start_card(&mut self, i: usize, scenario: &Scenario) -> Res<()> {
        let id = self.cards[i].id.clone();
        self.note(format!("session_start for {}", self.cards[i].title));
        let result = self
            .rig
            .core()
            .session_start(SessionStartRequest {
                card_id: id.clone(),
                cols: 100,
                rows: 30,
            })
            .await
            .map_err(|e| format!("session_start failed: {e:?}"))?;
        self.after_launch(i, scenario, &result.session_id, &result.launch_id)
            .await;
        Ok(())
    }

    async fn after_launch(&mut self, i: usize, scenario: &Scenario, session: &str, launch: &str) {
        self.sessions.insert((i, session.to_owned()));
        self.launches.insert(launch.to_owned());
        let id = self.cards[i].id.clone();
        let rejected = self.rig.core().delivery_counts_for_test(&id).rejected;
        let exits = self.rig.events.exits(&id);
        self.cards[i].launch = Launch::new(scenario, self.plan.generic, rejected, exits);
        // A terminal view, as the UI's drawer would have: what the harness watches to know the
        // CLI has started drawing (and therefore has its terminal in raw mode).
        let frames = Frames::default();
        self.cards[i].frames = frames.clone();
        let _ = self
            .rig
            .core()
            .terminal_attach(
                TerminalAttachRequest {
                    card_id: id,
                    cols: 100,
                    rows: 30,
                },
                Box::new(frames),
            )
            .await;
    }

    /// Waits until the card's terminal has shown output.
    async fn wait_output(&self, i: usize, what: &str) -> Res<()> {
        let deadline = Instant::now() + WAIT;
        loop {
            if self.cards[i].frames.has_output() {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "awaited the first terminal output ({what}) of card {}; none; {}",
                    self.cards[i].title,
                    self.context(i).await
                ));
            }
            self.rig.events.changed_or(Duration::from_millis(10)).await;
        }
    }

    async fn begin_chain(&mut self, chain: &Chain, target: &Scenario) -> Res<()> {
        for i in 0..self.cards.len() {
            let id = self.cards[i].id.clone();
            match chain {
                Chain::Resume { prompt, .. } => {
                    self.note("session_resume (chain)");
                    let result = self
                        .rig
                        .core()
                        .session_resume(SessionResumeRequest {
                            card_id: id.clone(),
                            cols: 100,
                            rows: 30,
                            prompt: prompt.clone(),
                        })
                        .await
                        .map_err(|e| format!("session_resume failed: {e:?}"))?;
                    self.after_launch(i, target, &result.session_id, &result.launch_id)
                        .await;
                }
                Chain::Restart { draft, .. } => {
                    self.note("card_update + session_start (chain)");
                    self.rig
                        .core()
                        .card_update(CardUpdateRequest {
                            card_id: id.clone(),
                            patch: CardPatch {
                                draft_prompt: Some(draft.clone()),
                                ..Default::default()
                            },
                        })
                        .await
                        .map_err(|e| format!("card_update failed: {e:?}"))?;
                    self.start_card(i, target).await?;
                }
            }
            self.cards[i].notif_cursor = self.rig.events.len();
        }
        Ok(())
    }

    // ---- the expectations ------------------------------------------------------------------

    async fn run_phase(&mut self, scenario: &Scenario) -> Res<()> {
        for (n, exp) in scenario.expect.iter().enumerate() {
            let label = format!(
                "scenario `{}` expectation #{n} (afterStep {:?}, state {:?})",
                scenario.name, exp.after_step, exp.state
            );
            self.note(label.clone());
            self.expectation(scenario, exp)
                .await
                .map_err(|e| format!("{label}: {e}"))?;
        }
        if self.plan.remote_control.is_some() {
            self.assert_remote_control_argv(scenario)
                .await
                .map_err(|e| format!("scenario `{}` argv: {e}", scenario.name))?;
        }
        Ok(())
    }

    /// The launch's argv, from the fake's state file, holds `--remote-control=<name>` exactly
    /// when the card's switch was on at that launch (`fake-cli.md` section 5), with the name
    /// `<title> · <first 8 of card ID>` (`commands.md` section 4.7).
    async fn assert_remote_control_argv(&self, scenario: &Scenario) -> Res<()> {
        let want_flag = scenario.name != "remote-control-mid-session";
        // The launch of this phase: the second for the resume chain, else the first.
        let n = if scenario.name == "remote-control-resume" {
            2
        } else {
            1
        };
        let card = &self.cards[0];
        let history = self
            .rig
            .core()
            .session_history(SessionHistoryRequest {
                card_id: card.id.clone(),
            })
            .await
            .map_err(|e| format!("session_history: {e:?}"))?;
        let cli_id = history
            .iter()
            .find_map(|s| s.cli_session_id.clone())
            .ok_or("the session has no CLI session id")?;
        let path = self
            .rig
            .tmpdir
            .join("switchyard-fake-cli")
            .join(format!("{cli_id}.state.json"));
        let deadline = Instant::now() + WAIT;
        let launch = loop {
            let found = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v["launches"].as_array().and_then(|a| a.get(n - 1).cloned()));
            if let Some(found) = found {
                break found;
            }
            if Instant::now() > deadline {
                return Err(format!("no state file with {n} launches"));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        let argv: Vec<String> = launch["argv"]
            .as_array()
            .ok_or("the launch has no argv")?
            .iter()
            .filter_map(|a| a.as_str().map(str::to_owned))
            .collect();
        let id8: String = card.id.chars().take(8).collect();
        let expected = format!("--remote-control={} \u{b7} {id8}", card.title);
        let flags: Vec<&String> = argv
            .iter()
            .filter(|a| a.starts_with("--remote-control"))
            .collect();
        match (want_flag, flags.as_slice()) {
            (true, [one]) if **one == expected => Ok(()),
            (false, []) => Ok(()),
            _ => Err(format!(
                "expected {} but the argv has {flags:?}",
                if want_flag {
                    format!("exactly `{expected}`")
                } else {
                    "no --remote-control flag".to_owned()
                }
            )),
        }
    }

    async fn expectation(&mut self, scenario: &Scenario, exp: &Expectation) -> Res<()> {
        // 1. Wait for the step it names (or for the launch to end).
        for i in 0..self.cards.len() {
            self.wait_after(i, exp).await?;
        }
        // 2. Advance the clock.
        if let Some(kind) = &exp.advance_timer {
            let settings = self
                .rig
                .core()
                .settings_get()
                .await
                .map_err(|e| format!("settings_get: {e:?}"))?;
            let ms = match kind.as_str() {
                "startupNotice" => u64::from(settings.startup_notice_seconds) * 1000,
                "degraded" => u64::from(settings.degraded_after_seconds) * 1000,
                "silence" => u64::from(settings.stuck_silence_minutes) * 60_000,
                "toolTimeout" => u64::from(settings.tool_timeout_minutes) * 60_000,
                other => return Err(format!("unknown advanceTimer `{other}`")),
            };
            self.note(format!("advancing the clock for {kind}"));
            self.rig.clock.advance(ms).await;
        }
        if let Some(ms) = exp.advance_ms {
            self.note(format!("advancing the clock by {ms} ms"));
            self.rig.clock.advance(ms).await;
        }
        // 3. The checks.
        for i in 0..self.cards.len() {
            self.check(i, exp).await?;
        }
        // 4. The app action.
        if let Some(action) = &exp.app_action {
            self.action(scenario, action).await?;
        }
        Ok(())
    }

    async fn wait_after(&mut self, i: usize, exp: &Expectation) -> Res<()> {
        let id = self.cards[i].id.clone();
        let Some(step) = &exp.after_step else {
            // "After the scenario ends": the launch's exit, if a process is still running.
            if self.cards[i].launch.live && self.rig.core.is_some() {
                self.wait_exit(i).await?;
            }
            return Ok(());
        };
        let launch = &self.cards[i].launch;
        if let Some(&k) = launch.relayed.get(step) {
            let deadline = Instant::now() + WAIT;
            let mut exit_seen: Option<Instant> = None;
            loop {
                let counts = self.rig.core().delivery_counts_for_test(&id);
                if counts.processed >= k {
                    return Ok(());
                }
                if exit_seen.is_none() && self.rig.events.exits(&id) > launch.exit_base {
                    exit_seen = Some(Instant::now() + Duration::from_secs(3));
                }
                let limit = exit_seen.map_or(deadline, |e| e.min(deadline));
                if Instant::now() > limit {
                    return Err(format!(
                        "awaited relayed step `{step}` (delivery {k}) of card {}; processed {} \
                         ({}); {}",
                        self.cards[i].title,
                        counts.processed,
                        if exit_seen.is_some() {
                            "the launch had already exited"
                        } else {
                            "deadline"
                        },
                        self.context(i).await
                    ));
                }
                self.rig.events.changed_or(Duration::from_millis(10)).await;
            }
        }
        if let Some(&n) = launch.rejected.get(step) {
            let deadline = Instant::now() + WAIT;
            loop {
                let counts = self.rig.core().delivery_counts_for_test(&id);
                if counts.rejected >= n {
                    return Ok(());
                }
                if Instant::now() > deadline {
                    return Err(format!(
                        "awaited stale-token rejection `{step}` (rejected reaching {n}); saw {}; {}",
                        counts.rejected,
                        self.context(i).await
                    ));
                }
                self.rig.events.changed_or(Duration::from_millis(10)).await;
            }
        }
        if let Some(index) = launch
            .waits
            .iter()
            .position(|(wid, _)| wid.as_deref() == Some(step.as_str()))
        {
            return if index < launch.typed {
                Ok(())
            } else {
                Err(format!(
                    "afterStep `{step}` is a waitInput the harness has not typed yet"
                ))
            };
        }
        if launch.outputs.contains(step) {
            // An `output` step has no delivery to count; the terminal showing output is the
            // observable (and proves the CLI is up, its terminal in raw mode).
            return self.wait_output(i, &format!("step `{step}`")).await;
        }
        // Any other step kind gives no synchronisation; the check relies on `withinMs`.
        Ok(())
    }

    /// Waits for the card's next `sy:session-exited` after the launch started.
    async fn wait_exit(&mut self, i: usize) -> Res<()> {
        let id = self.cards[i].id.clone();
        let base = self.cards[i].launch.exit_base;
        let deadline = Instant::now() + WAIT;
        loop {
            if self.rig.events.exits(&id) > base {
                self.cards[i].launch.live = false;
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "awaited the end of the launch of card {}; no sy:session-exited; {}",
                    self.cards[i].title,
                    self.context(i).await
                ));
            }
            self.rig.events.changed_or(Duration::from_millis(50)).await;
        }
    }

    async fn check(&mut self, i: usize, exp: &Expectation) -> Res<()> {
        if !has_checks(exp) {
            return Ok(());
        }
        let id = self.cards[i].id.clone();
        let within = Duration::from_millis(exp.within_ms.unwrap_or(1000));
        let started = Instant::now();
        let deadline = started + within + LOAD_ALLOWANCE;
        loop {
            let detail = self
                .rig
                .core()
                .card_get(CardGetRequest {
                    card_id: id.clone(),
                })
                .await
                .map_err(|e| format!("card_get: {e:?}"))?;
            match mismatch(&detail, exp) {
                None => break,
                Some(why) => {
                    if Instant::now() > deadline {
                        return Err(format!(
                            "card {}: {why}; {}",
                            self.cards[i].title,
                            self.context(i).await
                        ));
                    }
                    self.rig.events.changed_or(Duration::from_millis(15)).await;
                }
            }
        }
        match &exp.notification {
            None => {}
            Some(Some(kind)) => {
                // One of that kind since the previous check.
                loop {
                    let found = self
                        .rig
                        .events
                        .notifications(&id, self.cards[i].notif_cursor)
                        .into_iter()
                        .find(|(_, k)| &kind_name(*k) == kind);
                    if let Some((index, _)) = found {
                        self.cards[i].notif_cursor = index + 1;
                        break;
                    }
                    if Instant::now() > deadline {
                        let seen: Vec<_> = self
                            .rig
                            .events
                            .notifications(&id, self.cards[i].notif_cursor)
                            .into_iter()
                            .map(|(_, k)| kind_name(k))
                            .collect();
                        return Err(format!(
                            "card {}: expected a `{kind}` notification, saw {seen:?}; {}",
                            self.cards[i].title,
                            self.context(i).await
                        ));
                    }
                    self.rig.events.changed_or(Duration::from_millis(15)).await;
                }
            }
            Some(None) => {
                // None since the previous check, judged at the end of `withinMs`: wait out the
                // window (it ends early only when a notification breaks the expectation).
                let end = started + within;
                loop {
                    let seen = self
                        .rig
                        .events
                        .notifications(&id, self.cards[i].notif_cursor);
                    let now = Instant::now();
                    if !seen.is_empty() || now >= end {
                        break;
                    }
                    self.rig.events.changed_or(end - now).await;
                }
                let seen: Vec<_> = self
                    .rig
                    .events
                    .notifications(&id, self.cards[i].notif_cursor)
                    .into_iter()
                    .map(|(_, k)| kind_name(k))
                    .collect();
                if !seen.is_empty() {
                    return Err(format!(
                        "card {}: expected no notification, saw {seen:?}; {}",
                        self.cards[i].title,
                        self.context(i).await
                    ));
                }
                self.cards[i].notif_cursor = self.rig.events.len();
            }
        }
        Ok(())
    }

    // ---- app actions -----------------------------------------------------------------------

    async fn action(&mut self, scenario: &Scenario, action: &str) -> Res<()> {
        self.note(format!("appAction {action}"));
        match action {
            "typeAnswer" => {
                for i in 0..self.cards.len() {
                    let launch = &mut self.cards[i].launch;
                    let Some((_, bytes)) = launch.waits.get(launch.typed).cloned() else {
                        return Err("typeAnswer but the launch has no waitInput left".into());
                    };
                    launch.typed += 1;
                    let id = self.cards[i].id.clone();
                    let alive = self.rig.core().delivery_counts_for_test(&id).processed > 0;
                    if !alive {
                        self.wait_output(i, "before typing").await?;
                    }
                    self.rig
                        .core()
                        .session_write(SessionWriteRequest {
                            card_id: id,
                            data: base64::engine::general_purpose::STANDARD.encode(bytes),
                        })
                        .await
                        .map_err(|e| format!("session_write failed: {e:?}"))?;
                }
            }
            "remoteControlOn" | "remoteControlOff" => {
                for card in &self.cards {
                    self.rig
                        .core()
                        .card_update(CardUpdateRequest {
                            card_id: card.id.clone(),
                            patch: CardPatch {
                                remote_control: Some(action == "remoteControlOn"),
                                ..Default::default()
                            },
                        })
                        .await
                        .map_err(|e| format!("card_update failed: {e:?}"))?;
                }
            }
            "stop" => {
                for card in &self.cards {
                    self.rig
                        .core()
                        .session_stop(SessionStopRequest {
                            card_id: card.id.clone(),
                        })
                        .await
                        .map_err(|e| format!("session_stop failed: {e:?}"))?;
                }
            }
            "quit" => {
                let live = self.cards.len();
                if self.rig.core().request_quit().await {
                    return Err("request_quit returned true with live sessions".into());
                }
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    let asked = self.rig.events.all().into_iter().any(|e| {
                        matches!(&e, CoreEvent::QuitRequested(q)
                            if q.live_session_count as usize == live && q.card_ids.len() == live)
                    });
                    if asked {
                        break;
                    }
                    if Instant::now() > deadline {
                        return Err(format!(
                            "no sy:quit-requested for {live} live sessions; last events {:?}",
                            self.rig.events.tail(8)
                        ));
                    }
                    self.rig.events.changed_or(Duration::from_millis(50)).await;
                }
                self.rig
                    .core()
                    .app_quit(AppQuitRequest { confirmed: true })
                    .await
                    .map_err(|e| format!("app_quit failed: {e:?}"))?;
            }
            "crash" => {
                self.harvest();
                let core = self.rig.core.take().expect("the app is running");
                core.crash_for_test().await;
                for card in &mut self.cards {
                    card.launch.live = false;
                }
            }
            "relaunch" => {
                self.harvest();
                // Drop the old app (after `app_quit` or a crash), then open a new one on the
                // same data directory with a clone of the same clock.
                self.rig.core.take();
                self.rig.open_core().await;
                self.harvest_from = 0;
                for card in &mut self.cards {
                    card.launch.live = false;
                    card.notif_cursor = 0;
                }
            }
            "resume" => {
                for i in 0..self.cards.len() {
                    let id = self.cards[i].id.clone();
                    let result = self
                        .rig
                        .core()
                        .session_resume(SessionResumeRequest {
                            card_id: id,
                            cols: 100,
                            rows: 30,
                            prompt: None,
                        })
                        .await
                        .map_err(|e| format!("session_resume failed: {e:?}"))?;
                    self.after_launch(i, scenario, &result.session_id, &result.launch_id)
                        .await;
                    self.cards[i].notif_cursor = self.rig.events.len();
                }
            }
            "restart" => {
                for i in 0..self.cards.len() {
                    self.start_card(i, scenario).await?;
                    self.cards[i].notif_cursor = self.rig.events.len();
                }
            }
            other => return Err(format!("unknown appAction `{other}`")),
        }
        Ok(())
    }

    // ---- bookkeeping -----------------------------------------------------------------------

    /// Records the launch ids the collected events mention.
    fn harvest(&mut self) {
        let events = self.rig.events.all();
        for event in events.iter().skip(self.harvest_from) {
            match event {
                CoreEvent::CardStatus(s) => {
                    self.launches.insert(s.launch_id.clone());
                }
                CoreEvent::SessionExited(x) => {
                    self.launches.insert(x.launch_id.clone());
                }
                _ => {}
            }
        }
        self.harvest_from = events.len();
    }

    /// What a failure message may say about card `i`: state, notice kinds and the last event
    /// labels. No prompt, title or terminal content.
    async fn context(&self, i: usize) -> String {
        let id = self.cards[i].id.clone();
        let seen = match self.rig.core.as_ref() {
            None => "the app is not running".to_owned(),
            Some(core) => match core.card_get(CardGetRequest { card_id: id }).await {
                Ok(d) => format!(
                    "last seen state {:?}, notices {:?}, stuckReason {:?}, resumable {}, restartable {}",
                    d.status.state,
                    notice_kinds(&d),
                    d.status.stuck_reason,
                    d.resumable,
                    d.restartable
                ),
                Err(e) => format!("card_get failed: {:?}", e.code),
            },
        };
        let exit = self
            .rig
            .events
            .all()
            .into_iter()
            .rev()
            .find_map(|e| match e {
                CoreEvent::SessionExited(x) if x.card_id == self.cards[i].id => Some(format!(
                    "exit code {:?} signal {:?} reason {:?}",
                    x.exit.code, x.exit.signal, x.exit.session_end_reason
                )),
                _ => None,
            })
            .unwrap_or_else(|| "no exit yet".to_owned());
        format!("{seen}; {exit}; last events {:?}", self.rig.events.tail(8))
    }

    /// The closing assertions every scenario test makes beyond its own expectations.
    async fn finish(
        mut self,
        target: &Scenario,
        planted: &[(std::path::PathBuf, Vec<u8>)],
    ) -> Res<Outcome> {
        self.note("finishing: persisted state, applied rows, home files");
        self.harvest();
        let last_state = target
            .expect
            .iter()
            .rev()
            .find_map(|e| e.state.clone())
            .ok_or("the scenario expects no state")?;

        // Close the app, read what the state machine applied, reopen and compare the state.
        self.rig.core.take();
        let (applied, replay_mismatches) = self.applied_rows()?;
        self.rig.open_core().await;
        for card in &self.cards {
            let detail = self
                .rig
                .core()
                .card_get(CardGetRequest {
                    card_id: card.id.clone(),
                })
                .await
                .map_err(|e| format!("card_get after reopen: {e:?}"))?;
            let state = state_name(&detail);
            if state != last_state {
                return Err(format!(
                    "card {}: persisted state after a reopen is `{state}`, the last expected is `{last_state}`",
                    card.title
                ));
            }
        }
        self.rig.core.take();

        // Nothing under the temp home's `.claude` but the planted files, byte for byte.
        let now = self.rig.home_claude_files();
        let mut expected: Vec<_> = planted.to_vec();
        expected.sort();
        if now != expected {
            let names: Vec<_> = now
                .iter()
                .map(|(p, _)| p.strip_prefix(&self.rig.home).unwrap_or(p).to_path_buf())
                .collect();
            return Err(format!(
                "the temp home's .claude changed during the run (files now: {names:?})"
            ));
        }

        // The temp home holds nothing but `.claude` (Switchyard writes no dotfile of its own).
        let mut top_level: Vec<String> = std::fs::read_dir(&self.rig.home)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        top_level.sort();

        let missing: Vec<String> = target
            .rows
            .iter()
            .filter(|r| !applied.contains(*r))
            .cloned()
            .collect();
        Ok(Outcome {
            scenario: target.name.clone(),
            claimed: target.rows.clone(),
            applied,
            missing,
            replay_mismatches,
            settings_hash_before: hash_files(planted),
            settings_hash_after: hash_files(&now),
            home_top_level: top_level,
            wall: Duration::ZERO,
        })
    }

    /// The rows the state machine applied in the target phase's launches. Two sources:
    /// the `row_id` of each event as the core recorded it in the session event log, and, for the
    /// `running->` rows that hand over to a second row (`StepOutput.via`, which the core does
    /// not persist), a replay of the logged inputs through the pure machine. The replay is
    /// also checked against the log (same row, same state after each input).
    fn applied_rows(&self) -> Res<(BTreeSet<String>, Vec<String>)> {
        let db = self.rig.data.join("switchyard.sqlite3");
        let store = Store::open(&db).map_err(|e| format!("open the database: {e:?}"))?;
        let mut rows = BTreeSet::new();
        let mut mismatches = Vec::new();
        let cards: BTreeSet<usize> = self.sessions.iter().map(|(c, _)| *c).collect();
        for card in cards {
            // The card's whole log in the order the inputs were fed.
            let mut log = Vec::new();
            for (c, session) in &self.sessions {
                if *c == card {
                    log.extend(
                        store
                            .session_events(session)
                            .map_err(|e| format!("read the event log: {e:?}"))?,
                    );
                }
            }
            log.sort_by_key(|e| e.id);
            let Some(first) = log.first() else { continue };
            let mut machine = SessionMachine::new_draft(first.at, MachineConfig::default());
            for (n, event) in log.iter().enumerate() {
                let out = machine.step(MachineInput {
                    at: event.at,
                    event: event.event.clone(),
                });
                let in_phase = self.launches.contains(&event.launch_id);
                if in_phase {
                    if let Some(row) = &event.row_id {
                        rows.insert(row.clone());
                    }
                    if let Some(via) = out.via {
                        rows.insert(via.to_owned());
                    }
                }
                if out.row != event.row_id.as_deref() || out.status.state != event.state_after {
                    mismatches.push(format!(
                        "log entry {n} of card {card}: recorded row {:?} state {:?}, replay row {:?} state {:?}",
                        event.row_id, event.state_after, out.row, out.status.state
                    ));
                }
            }
        }
        let _ = &self.scenario_name;
        Ok((rows, mismatches))
    }
}

// ---- comparisons ---------------------------------------------------------------------------

fn kind_name(kind: NotificationKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn state_name(detail: &CardDetail) -> String {
    serde_json::to_value(detail.status.state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn notice_kinds(detail: &CardDetail) -> Vec<String> {
    detail
        .notices
        .iter()
        .filter_map(|n| serde_json::to_value(n).ok())
        .filter_map(|v| v.get("kind").and_then(|k| k.as_str().map(str::to_owned)))
        .collect()
}

fn stuck_kind(detail: &CardDetail) -> Option<String> {
    detail
        .status
        .stuck_reason
        .as_ref()
        .and_then(|r| serde_json::to_value(r).ok())
        .and_then(|v| v.get("kind").and_then(|k| k.as_str().map(str::to_owned)))
}

/// Whether the expectation names anything to check (an action-only expectation does not).
fn has_checks(exp: &Expectation) -> bool {
    exp.state.is_some()
        || exp.stuck_reason.is_some()
        || exp.notices.is_some()
        || exp.notification.is_some()
        || exp.tool_in_flight.is_some()
        || exp.background_tasks.is_some()
        || exp.session_end_reason.is_some()
        || exp.resumable.is_some()
        || exp.restartable.is_some()
        || exp.remote_control.is_some()
}

/// `None` when the card matches every field the expectation names, else why not.
fn mismatch(detail: &CardDetail, exp: &Expectation) -> Option<String> {
    if let Some(want) = &exp.state {
        let got = state_name(detail);
        if &got != want {
            return Some(format!("state is `{got}`, expected `{want}`"));
        }
    }
    if let Some(want) = &exp.stuck_reason {
        let got = stuck_kind(detail);
        if got.as_deref() != Some(want.as_str()) {
            return Some(format!("stuckReason is {got:?}, expected `{want}`"));
        }
    }
    if let Some(want) = &exp.notices {
        let got = notice_kinds(detail);
        if &got != want {
            return Some(format!("notices are {got:?}, expected {want:?}"));
        }
    }
    if let Some(want) = exp.tool_in_flight {
        let got = detail.status.tool_in_flight.is_some();
        if got != want {
            return Some(format!("toolInFlight is {got}, expected {want}"));
        }
    }
    if let Some(want) = exp.background_tasks {
        let got = detail.status.background_tasks;
        if got != want {
            return Some(format!("backgroundTasks is {got}, expected {want}"));
        }
    }
    if let Some(want) = &exp.session_end_reason {
        let got = detail
            .status
            .exit
            .as_ref()
            .and_then(|e| e.session_end_reason.clone());
        if got.as_deref() != Some(want.as_str()) {
            return Some(format!("sessionEndReason is {got:?}, expected `{want}`"));
        }
    }
    if let Some(want) = exp.resumable
        && detail.resumable != want
    {
        return Some(format!(
            "resumable is {}, expected {want}",
            detail.resumable
        ));
    }
    if let Some(want) = exp.restartable
        && detail.restartable != want
    {
        return Some(format!(
            "restartable is {}, expected {want}",
            detail.restartable
        ));
    }
    if let Some(want) = &exp.remote_control {
        let got = &detail.remote_control;
        let pending = got.pending.and_then(|p| {
            serde_json::to_value(p)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
        });
        if let Some(w) = want.requested
            && got.requested != w
        {
            return Some(format!(
                "remoteControl.requested is {}, expected {w}",
                got.requested
            ));
        }
        if let Some(w) = want.active
            && got.active != w
        {
            return Some(format!(
                "remoteControl.active is {}, expected {w}",
                got.active
            ));
        }
        if let Some(w) = &want.pending
            && &pending != w
        {
            return Some(format!(
                "remoteControl.pending is {pending:?}, expected {w:?}"
            ));
        }
    }
    None
}
