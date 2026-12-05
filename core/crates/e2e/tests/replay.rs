//! Fixture replay of the recorded real-CLI sequences: `docs/contracts/state-machine.md`
//! section 8, item 4, built from the recipe and its table, one test per sequence file.
//!
//! Written from the recipe, not from the adapter crate's own replay test. It uses only the
//! public API: `ClaudeCodeAdapter::open_session`, `AgentSession::on_hook`, `on_status_line`
//! (never `poll`, so nothing is opened or written), `parse_transcript_line`, and the state
//! machine. The recordings are incomplete, so only the final state and the ordered list of
//! `Notify` kinds are asserted, as the table says.
//!
//! The recorded `transcript_path` points into the recording machine's `~/.claude`; it is
//! replaced by a path in a temporary directory that is never created.

use std::path::{Path, PathBuf};

use serde_json::Value;
use switchyard_agent::{
    AdapterOutput, AgentAdapter, ClaudeCodeAdapter, DeliveryContext, LaunchKind, LaunchRequest,
    LaunchSpec, PtySize, SettingsLookup, parse_transcript_line,
};
use switchyard_state::{
    Effect, MachineConfig, MachineEvent, MachineInput, NotificationKind as NK, SessionMachine,
    SessionState, StopRequester, TimerKind,
};

const ZERO_SESSION: &str = "00000000-0000-4000-8000-000000000000";

/// Hook events the production relay never delivers (recipe step 4; `adapter.md` section 4).
const NOT_REGISTERED: &[&str] = &["InstructionsLoaded", "MessageDisplay", "SubagentStop"];

fn spike_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/spike")
}

fn read_json(path: &Path) -> Value {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

#[derive(Clone, Copy)]
enum PairAt {
    /// "at last status line time + 1"
    AfterLastStatusLine,
    /// "at the time of the first status line payload after `PermissionRequest`, - 1"
    BeforeFirstStatusLineAfterPermission,
}

#[derive(Clone, Copy)]
struct Pair {
    /// `transcript/interrupt-and-deny-records.json` of the version folder; items `first`, `first + 1`.
    first: usize,
    at: PairAt,
}

#[derive(Clone, Copy)]
enum Extra {
    None,
    /// "with stop": feed `stopRequested{user}` at T before the exit.
    WithStop,
    /// Variant of `trust`: feed the StartupNotice fire at 10 000 and exit at 10 001.
    StartupNoticeFire,
}

struct Spec {
    /// Version folder under `fixtures/spike` ("" for the 2.1.273 recordings at its root).
    dir: &'static str,
    name: &'static str,
    resume: bool,
    initial_prompt: bool,
    pair: Option<Pair>,
    extra: Extra,
    final_state: SessionState,
    notifications: &'static [NK],
}

struct Outcome {
    state: SessionState,
    notifications: Vec<NK>,
    /// `at` of every input fed, in order (to check the contract's ordering rules).
    times: Vec<i64>,
}

/// Which kind of timeline item, in the tie-break order of recipe step 7.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Transcript,
    Hook,
    StatusLine,
}

struct Item {
    at: i64,
    kind: Kind,
    index: usize,
    body: Value,
}

struct Run {
    machine: SessionMachine,
    notifications: Vec<NK>,
    /// The generation the `StartTimer` effect of `launched` carried for the StartupNotice timer.
    startup_generation: Option<u64>,
}

impl Run {
    fn feed(&mut self, at: i64, event: MachineEvent) {
        let out = self.machine.step(MachineInput { at, event });
        for e in &out.effects {
            match e {
                Effect::StartTimer {
                    timer: TimerKind::StartupNotice,
                    generation,
                    ..
                } => self.startup_generation = Some(*generation),
                Effect::Notify { kind } => self.notifications.push(*kind),
                _ => {}
            }
        }
    }
}

fn replay(spec: &Spec) -> Outcome {
    let base = if spec.dir.is_empty() {
        spike_root()
    } else {
        spike_root().join(spec.dir)
    };
    let seq_path = base.join("sequences").join(format!("{}.jsonl", spec.name));
    let text = std::fs::read_to_string(&seq_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", seq_path.display()));
    let records: Vec<Value> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("sequence line is JSON"))
        .collect();

    let tmp = tempfile::tempdir().expect("temporary directory");
    let replay_path = tmp.path().join("replay.jsonl");
    let replay_path_str = replay_path.to_str().expect("utf-8 path").to_string();
    // Recipe step 5: never open the recorded path.
    let redirect = |mut body: Value| -> Value {
        if let Some(o) = body.as_object_mut()
            && o.contains_key("transcript_path")
        {
            o.insert(
                "transcript_path".into(),
                Value::String(replay_path_str.clone()),
            );
        }
        body
    };

    // Recipe step 1: the session. cli_session_id = body.session_id of the first hook record.
    let first_hook_session = records
        .iter()
        .find(|r| r["kind"] == "hook")
        .and_then(|r| r["body"]["session_id"].as_str().map(str::to_string));
    let session_id = first_hook_session.unwrap_or_else(|| ZERO_SESSION.to_string());
    let req = LaunchRequest {
        card_id: "replay-card".into(),
        card_title: "replay".into(),
        session_id: "replay-session".into(),
        launch_id: "replay-launch".into(),
        cli_session_id: Some(session_id.parse().expect("a UUID")),
        kind: if spec.resume {
            LaunchKind::Resume { prompt: None }
        } else {
            LaunchKind::Fresh { prompt: None }
        },
        cwd: tmp.path().to_path_buf(),
        additional_dirs: vec![],
        attachments_dir: None,
        model: None,
        permission_mode: None,
        generic_command: None,
        size: PtySize { cols: 80, rows: 24 },
        base_env: vec![],
        settings_lookup: SettingsLookup {
            home_dir: tmp.path().to_path_buf(),
            managed_settings_dir: None,
            project_root: None,
        },
        claude_config_dir: None,
        instructions: None,
        remote_control_name: None,
    };
    let launch = LaunchSpec {
        program: PathBuf::from("claude"),
        args: vec![],
        env: vec![],
        cwd: tmp.path().to_path_buf(),
        files_written: vec![],
    };
    let adapter = ClaudeCodeAdapter::new();
    let mut session = adapter.open_session(&req, &launch);

    // Recipe step 3: the timeline of hooks and status line payloads.
    let mut items: Vec<Item> = Vec::new();
    let mut hook_index = 0;
    for r in &records {
        if r["kind"] != "hook" {
            continue;
        }
        let name = r["body"]["hook_event_name"].as_str().unwrap_or("");
        // Recipe step 4.
        if NOT_REGISTERED.contains(&name) {
            continue;
        }
        items.push(Item {
            at: r["t_ms_since_spawn"].as_i64().expect("t_ms_since_spawn"),
            kind: Kind::Hook,
            index: hook_index,
            body: redirect(r["body"].clone()),
        });
        hook_index += 1;
    }
    let sl_path = base.join("statusline").join(format!("{}.json", spec.name));
    let mut status_lines: Vec<(i64, Value)> = Vec::new();
    if sl_path.exists() {
        for p in read_json(&sl_path)
            .as_array()
            .expect("status line file is an array")
        {
            status_lines.push((
                p["t_ms_since_spawn"].as_i64().expect("t_ms_since_spawn"),
                redirect(p["body"].clone()),
            ));
        }
    }
    for (i, (at, body)) in status_lines.iter().enumerate() {
        items.push(Item {
            at: *at,
            kind: Kind::StatusLine,
            index: i,
            body: body.clone(),
        });
    }

    // Recipe step 6: the transcript pair.
    if let Some(pair) = spec.pair {
        let file = read_json(
            &base
                .join("transcript")
                .join("interrupt-and-deny-records.json"),
        );
        let recs = file.as_array().expect("records file is an array");
        let at = match pair.at {
            PairAt::AfterLastStatusLine => {
                status_lines
                    .iter()
                    .map(|(t, _)| *t)
                    .max()
                    .expect("a status line")
                    + 1
            }
            PairAt::BeforeFirstStatusLineAfterPermission => {
                let perm_at = records
                    .iter()
                    .find(|r| {
                        r["kind"] == "hook" && r["body"]["hook_event_name"] == "PermissionRequest"
                    })
                    .and_then(|r| r["t_ms_since_spawn"].as_i64())
                    .expect("a PermissionRequest hook");
                status_lines
                    .iter()
                    .map(|(t, _)| *t)
                    .filter(|t| *t > perm_at)
                    .min()
                    .expect("a status line after the PermissionRequest")
                    - 1
            }
        };
        for k in 0..2 {
            items.push(Item {
                at,
                kind: Kind::Transcript,
                index: k,
                body: recs[pair.first + k].clone(),
            });
        }
    }
    // Recipe step 7: order on equal times: transcript, hooks, status lines; file order within a kind.
    items.sort_by_key(|i| (i.at, i.kind, i.index));

    // Machine and recipe step 2.
    let mut run = Run {
        machine: SessionMachine::new_draft(0, MachineConfig::default()),
        notifications: Vec::new(),
        startup_generation: None,
    };
    let mut times = Vec::new();
    run.feed(
        0,
        MachineEvent::Launched {
            resume: spec.resume,
            initial_prompt: spec.initial_prompt,
            hooks_expected: true,
        },
    );
    times.push(0);
    let mut last_at = 0i64;

    // Recipe step 8.
    for item in &items {
        match item.kind {
            Kind::Hook | Kind::StatusLine => {
                let bytes = serde_json::to_vec(&item.body).unwrap();
                let outputs = if item.kind == Kind::Hook {
                    session.on_hook(&bytes, &DeliveryContext::default(), item.at)
                } else {
                    session.on_status_line(&bytes, &DeliveryContext::default(), item.at)
                };
                for o in outputs {
                    if let AdapterOutput::Machine(e) = o {
                        run.feed(item.at, e);
                    }
                }
            }
            Kind::Transcript => {
                let line = serde_json::to_vec(&item.body).unwrap();
                let event = parse_transcript_line(&line).unwrap_or_else(|| {
                    panic!(
                        "{}: transcript record {} gave no machine event",
                        spec.name, item.index
                    )
                });
                run.feed(item.at, event);
            }
        }
        times.push(item.at);
        last_at = item.at;
    }
    if let Extra::StartupNoticeFire = spec.extra {
        let generation = run
            .startup_generation
            .expect("launched started the StartupNotice timer");
        run.feed(
            10_000,
            MachineEvent::TimerFired {
                timer: TimerKind::StartupNotice,
                generation,
            },
        );
        times.push(10_000);
        last_at = 10_000;
    }

    // Recipe step 9: the exit. T is the `at` of the last input fed (0 when only `launched` was).
    let exit_rec = records
        .iter()
        .find(|r| r["kind"] == "process_exit")
        .expect("a process_exit record");
    let code = exit_rec["exit_code"].as_i64().map(|c| c as i32);
    let signal = exit_rec["signal"].as_i64().map(|s| s as i32);
    if let Extra::WithStop = spec.extra {
        run.feed(
            last_at,
            MachineEvent::StopRequested {
                by: StopRequester::User,
            },
        );
        times.push(last_at);
    }
    run.feed(last_at + 1, MachineEvent::ProcessExited { code, signal });
    times.push(last_at + 1);

    Outcome {
        state: run.machine.status().state,
        notifications: run.notifications,
        times,
    }
}

fn check(spec: Spec) {
    let out = replay(&spec);
    assert_eq!(
        out.state, spec.final_state,
        "{}/{}: final state (notifications {:?})",
        spec.dir, spec.name, out.notifications
    );
    assert_eq!(
        out.notifications,
        spec.notifications.to_vec(),
        "{}/{}: notifications in order",
        spec.dir,
        spec.name
    );
    // Recipe step 7 sanity: inputs are fed in non-decreasing time, the exit last.
    assert!(
        out.times.windows(2).all(|w| w[0] <= w[1]),
        "{}/{}: inputs out of time order: {:?}",
        spec.dir,
        spec.name,
        out.times
    );
}

const OLD_PAIR_NOTE: &str = "2.1.273 recordings live at the root of fixtures/spike";

fn spec(
    dir: &'static str,
    name: &'static str,
    resume: bool,
    initial_prompt: bool,
    final_state: SessionState,
    notifications: &'static [NK],
) -> Spec {
    Spec {
        dir,
        name,
        resume,
        initial_prompt,
        pair: None,
        extra: Extra::None,
        final_state,
        notifications,
    }
}

// ---- the table of state-machine.md section 8, item 4 -------------------------------------

#[test]
fn sequences_main() {
    let _ = OLD_PAIR_NOTE;
    check(spec(
        "",
        "main",
        false,
        true,
        SessionState::Ended,
        &[NK::NeedsPermission, NK::WaitingForMe, NK::WaitingForMe],
    ));
}

#[test]
fn sequences_resume() {
    check(spec(
        "",
        "resume",
        true,
        true,
        SessionState::Ended,
        &[NK::WaitingForMe],
    ));
}

#[test]
fn sequences_interrupt() {
    check(Spec {
        pair: Some(Pair {
            first: 2,
            at: PairAt::AfterLastStatusLine,
        }),
        ..spec(
            "",
            "interrupt",
            true,
            true,
            SessionState::Ended,
            &[NK::NeedsPermission, NK::WaitingForMe],
        )
    });
}

#[test]
fn sequences_deny() {
    check(Spec {
        pair: Some(Pair {
            first: 4,
            at: PairAt::BeforeFirstStatusLineAfterPermission,
        }),
        ..spec(
            "",
            "deny",
            true,
            true,
            SessionState::Ended,
            &[NK::NeedsPermission, NK::WaitingForMe],
        )
    });
}

#[test]
fn sequences_resize() {
    check(spec("", "resize", false, false, SessionState::Ended, &[]));
}

#[test]
fn sequences_failed_sigterm() {
    check(spec(
        "",
        "failed-sigterm",
        false,
        false,
        SessionState::Failed,
        &[NK::Failed],
    ));
}

#[test]
fn sequences_failed_sigterm_with_stop() {
    check(Spec {
        extra: Extra::WithStop,
        ..spec("", "failed-sigterm", false, false, SessionState::Ended, &[])
    });
}

#[test]
fn sequences_failed_sighup() {
    check(spec(
        "",
        "failed-sighup",
        false,
        false,
        SessionState::Failed,
        &[NK::Failed],
    ));
}

#[test]
fn sequences_failed_sighup_with_stop() {
    check(Spec {
        extra: Extra::WithStop,
        ..spec("", "failed-sighup", false, false, SessionState::Ended, &[])
    });
}

#[test]
fn sequences_failed_sigkill() {
    check(spec(
        "",
        "failed-sigkill",
        false,
        false,
        SessionState::Failed,
        &[NK::Failed],
    ));
}

#[test]
fn sequences_failed_bad_resume() {
    check(spec(
        "",
        "failed-bad-resume",
        true,
        true,
        SessionState::Failed,
        &[NK::Failed],
    ));
}

#[test]
fn sequences_trust() {
    check(spec("", "trust", false, true, SessionState::Ended, &[]));
}

#[test]
fn sequences_trust_with_startup_notice() {
    check(Spec {
        extra: Extra::StartupNoticeFire,
        ..spec(
            "",
            "trust",
            false,
            true,
            SessionState::Ended,
            &[NK::AnswerPrompt],
        )
    });
}

#[test]
fn sequences_failed_endpoint_down() {
    check(spec(
        "",
        "failed-endpoint-down",
        false,
        true,
        SessionState::Ended,
        &[],
    ));
}

#[test]
fn sequences_failed_endpoint_down_with_startup_notice() {
    check(Spec {
        extra: Extra::StartupNoticeFire,
        ..spec(
            "",
            "failed-endpoint-down",
            false,
            true,
            SessionState::Ended,
            &[NK::AnswerPrompt],
        )
    });
}

#[test]
fn v2_1_326_sequences_main() {
    check(spec(
        "2.1.326",
        "main",
        false,
        true,
        SessionState::Ended,
        &[NK::WaitingForMe, NK::WaitingForMe],
    ));
}

#[test]
fn v2_1_326_sequences_interrupt() {
    check(Spec {
        pair: Some(Pair {
            first: 0,
            at: PairAt::AfterLastStatusLine,
        }),
        ..spec(
            "2.1.326",
            "interrupt",
            true,
            true,
            SessionState::Ended,
            &[NK::NeedsPermission, NK::WaitingForMe],
        )
    });
}

#[test]
fn v2_1_326_sequences_deny() {
    check(Spec {
        pair: Some(Pair {
            first: 2,
            at: PairAt::BeforeFirstStatusLineAfterPermission,
        }),
        ..spec(
            "2.1.326",
            "deny",
            true,
            true,
            SessionState::Ended,
            &[NK::NeedsPermission, NK::WaitingForMe],
        )
    });
}

#[test]
fn v2_1_326_sequences_resume_adddir() {
    check(spec(
        "2.1.326",
        "resume-adddir",
        true,
        true,
        SessionState::Ended,
        &[NK::WaitingForMe],
    ));
}

/// Every sequence file of the recordings has a test above: a new recording without a row in
/// the contract's table fails here instead of passing unnoticed.
#[test]
fn every_recorded_sequence_has_a_replay_test() {
    let source = include_str!("replay.rs");
    for dir in ["", "2.1.326"] {
        let folder = if dir.is_empty() {
            spike_root()
        } else {
            spike_root().join(dir)
        };
        let mut names: Vec<String> = std::fs::read_dir(folder.join("sequences"))
            .expect("sequences folder")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".jsonl"))
            .map(|n| n.trim_end_matches(".jsonl").to_string())
            .collect();
        names.sort();
        for n in names {
            let fn_name = format!(
                "fn {}sequences_{}(",
                if dir.is_empty() { "" } else { "v2_1_326_" },
                n.replace('-', "_")
            );
            assert!(
                source.contains(&fn_name),
                "no replay test for {dir}/{n} (expected {fn_name})"
            );
        }
    }
}
