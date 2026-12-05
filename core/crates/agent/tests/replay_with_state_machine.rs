//! The replay recipe of `state-machine.md` section 8, item 4, run here as a cross-check of the
//! adapter mapping and the state machine against every recorded sequence.
//!
//! It follows the recipe step by step: it uses `ClaudeSession::on_hook`, `on_status_line` and
//! `parse_transcript_line` only, never `poll`, so no file is opened. (The test-engineer owns
//! the end-to-end version in `switchyard-e2e`; this one guards the two crates before then.)

mod common;

use common::{fixtures, read_json};
use serde_json::Value;
use switchyard_agent::{AdapterOutput, AgentSession, ClaudeSession, parse_transcript_line};
use switchyard_state::{
    Effect, MachineConfig, MachineEvent, MachineInput, NotificationKind as N, SessionMachine,
    SessionState as S, StopRequester, TimerKind,
};

#[derive(Clone, Copy)]
enum PairAt {
    /// "at last status line time + 1"
    AfterLastStatusLine,
    /// "at the time of the first status line payload after `PermissionRequest`, − 1"
    BeforeStatusLineAfterPermission,
}

struct Case {
    sequence: &'static str,
    resume: bool,
    initial_prompt: bool,
    /// `(file under fixtures/spike, first item, pair placement)`; the pair is items n and n + 1.
    pair: Option<(&'static str, usize, PairAt)>,
    final_state: S,
    notifications: &'static [N],
}

const NONE: &[N] = &[];

fn cases() -> Vec<Case> {
    let t273 = "transcript/interrupt-and-deny-records.json";
    let t326 = "2.1.326/transcript/interrupt-and-deny-records.json";
    let case = |sequence, resume, initial_prompt, pair, final_state, notifications| Case {
        sequence,
        resume,
        initial_prompt,
        pair,
        final_state,
        notifications,
    };
    vec![
        case(
            "sequences/main",
            false,
            true,
            None,
            S::Ended,
            &[N::NeedsPermission, N::WaitingForMe, N::WaitingForMe],
        ),
        case(
            "sequences/resume",
            true,
            true,
            None,
            S::Ended,
            &[N::WaitingForMe],
        ),
        case(
            "sequences/interrupt",
            true,
            true,
            Some((t273, 2, PairAt::AfterLastStatusLine)),
            S::Ended,
            &[N::NeedsPermission, N::WaitingForMe],
        ),
        case(
            "sequences/deny",
            true,
            true,
            Some((t273, 4, PairAt::BeforeStatusLineAfterPermission)),
            S::Ended,
            &[N::NeedsPermission, N::WaitingForMe],
        ),
        case("sequences/resize", false, false, None, S::Ended, NONE),
        case(
            "sequences/failed-sigkill",
            false,
            false,
            None,
            S::Failed,
            &[N::Failed],
        ),
        case(
            "sequences/failed-bad-resume",
            true,
            true,
            None,
            S::Failed,
            &[N::Failed],
        ),
        case(
            "2.1.326/sequences/main",
            false,
            true,
            None,
            S::Ended,
            &[N::WaitingForMe, N::WaitingForMe],
        ),
        case(
            "2.1.326/sequences/interrupt",
            true,
            true,
            Some((t326, 0, PairAt::AfterLastStatusLine)),
            S::Ended,
            &[N::NeedsPermission, N::WaitingForMe],
        ),
        case(
            "2.1.326/sequences/deny",
            true,
            true,
            Some((t326, 2, PairAt::BeforeStatusLineAfterPermission)),
            S::Ended,
            &[N::NeedsPermission, N::WaitingForMe],
        ),
        case(
            "2.1.326/sequences/resume-adddir",
            true,
            true,
            None,
            S::Ended,
            &[N::WaitingForMe],
        ),
    ]
}

enum Item {
    Transcript(Value),
    Hook(Value),
    StatusLine(Value),
}

struct Timeline {
    items: Vec<(i64, u8, Item)>, // (at, order on equal times, item)
    exit: Value,
    first_session_id: Option<String>,
}

fn load(case: &Case) -> Timeline {
    let seq_path = fixtures().join(format!("{}.jsonl", case.sequence));
    let text = std::fs::read_to_string(&seq_path).unwrap();
    let records: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let replay_path = std::env::temp_dir().join("replay.jsonl");
    let replay_path = replay_path.to_str().unwrap();

    let mut items: Vec<(i64, u8, Item)> = Vec::new();
    let mut exit = Value::Null;
    let mut first_session_id = None;
    let mut permission_at = None;
    for r in &records {
        match r["kind"].as_str().unwrap() {
            "hook" => {
                let mut body = r["body"].clone();
                let name = body["hook_event_name"].as_str().unwrap().to_owned();
                let name = name.as_str();
                if matches!(
                    name,
                    "InstructionsLoaded" | "MessageDisplay" | "SubagentStop"
                ) {
                    continue;
                }
                first_session_id
                    .get_or_insert_with(|| body["session_id"].as_str().unwrap().to_owned());
                if body.get("transcript_path").is_some() {
                    body["transcript_path"] = Value::String(replay_path.into());
                }
                let at = r["t_ms_since_spawn"].as_i64().unwrap();
                if name == "PermissionRequest" && permission_at.is_none() {
                    permission_at = Some(at);
                }
                items.push((at, 1, Item::Hook(body)));
            }
            "process_exit" => exit = r.clone(),
            other => panic!("unknown record kind {other}"),
        }
    }

    // Status line payloads of the same version folder, if the file exists.
    let (folder, stem) = match case.sequence.strip_prefix("2.1.326/") {
        Some(rest) => ("2.1.326/statusline", rest.trim_start_matches("sequences/")),
        None => ("statusline", case.sequence.trim_start_matches("sequences/")),
    };
    let sl_path = fixtures().join(folder).join(format!("{stem}.json"));
    let mut status_times = Vec::new();
    if sl_path.exists() {
        for p in read_json(&sl_path).as_array().unwrap() {
            let mut body = p["body"].clone();
            if body.get("transcript_path").is_some() {
                body["transcript_path"] = Value::String(replay_path.into());
            }
            let at = p["t_ms_since_spawn"].as_i64().unwrap();
            status_times.push(at);
            items.push((at, 2, Item::StatusLine(body)));
        }
    }

    if let Some((file, first, placement)) = case.pair {
        let records = read_json(&fixtures().join(file));
        let at = match placement {
            PairAt::AfterLastStatusLine => status_times.iter().max().unwrap() + 1,
            PairAt::BeforeStatusLineAfterPermission => {
                let p = permission_at.expect("a PermissionRequest");
                status_times.iter().filter(|t| **t > p).min().unwrap() - 1
            }
        };
        for i in [first, first + 1] {
            items.push((at, 0, Item::Transcript(records[i].clone())));
        }
    }
    // Stable sort: time, then transcript < hook < status line, then file order.
    items.sort_by_key(|(at, order, _)| (*at, *order));
    Timeline {
        items,
        exit,
        first_session_id,
    }
}

struct Run {
    machine: SessionMachine,
    notifications: Vec<N>,
    last_at: i64,
    startup_generation: u64,
}

impl Run {
    fn feed(&mut self, at: i64, event: MachineEvent) {
        let out = self.machine.step(MachineInput { at, event });
        for e in &out.effects {
            if let Effect::Notify { kind } = e {
                self.notifications.push(*kind);
            }
            if let Effect::StartTimer {
                timer: TimerKind::StartupNotice,
                generation,
                ..
            } = e
            {
                self.startup_generation = *generation;
            }
        }
        self.last_at = at;
    }
}

fn replay(case: &Case, with_stop: bool, startup_fire: bool) -> (S, Vec<N>) {
    let tl = load(case);
    let cli_id = tl
        .first_session_id
        .clone()
        .unwrap_or_else(|| "00000000-0000-4000-8000-000000000000".to_owned());
    let mut session = ClaudeSession::new(Some(cli_id.parse().unwrap()));
    let mut run = Run {
        machine: SessionMachine::new_draft(0, MachineConfig::default()),
        notifications: Vec::new(),
        last_at: 0,
        startup_generation: 0,
    };
    run.feed(
        0,
        MachineEvent::Launched {
            resume: case.resume,
            initial_prompt: case.initial_prompt,
            hooks_expected: true,
        },
    );
    if startup_fire {
        run.feed(
            10_000,
            MachineEvent::TimerFired {
                timer: TimerKind::StartupNotice,
                generation: run.startup_generation,
            },
        );
    }
    for (at, _, item) in tl.items {
        match item {
            Item::Transcript(record) => {
                let line = serde_json::to_vec(&record).unwrap();
                let event = parse_transcript_line(&line).expect("a transcript event");
                run.feed(at, event);
            }
            Item::Hook(body) => {
                for o in session.on_hook(
                    &serde_json::to_vec(&body).unwrap(),
                    &switchyard_agent::DeliveryContext::default(),
                    at,
                ) {
                    if let AdapterOutput::Machine(e) = o {
                        run.feed(at, e);
                    }
                }
            }
            Item::StatusLine(body) => {
                for o in session.on_status_line(
                    &serde_json::to_vec(&body).unwrap(),
                    &switchyard_agent::DeliveryContext::default(),
                    at,
                ) {
                    if let AdapterOutput::Machine(e) = o {
                        run.feed(at, e);
                    }
                }
            }
        }
    }
    let t = run.last_at;
    if with_stop {
        run.feed(
            t,
            MachineEvent::StopRequested {
                by: StopRequester::User,
            },
        );
    }
    run.feed(
        t + 1,
        MachineEvent::ProcessExited {
            code: tl.exit["exit_code"].as_i64().map(|c| c as i32),
            signal: tl.exit["signal"].as_i64().map(|c| c as i32),
        },
    );
    (run.machine.status().state, run.notifications)
}

#[test]
fn every_recorded_sequence_ends_in_the_state_and_notifications_the_contract_gives() {
    for case in cases() {
        let (state, notes) = replay(&case, false, false);
        assert_eq!(state, case.final_state, "{} final state", case.sequence);
        assert_eq!(notes, case.notifications, "{} notifications", case.sequence);
    }
}

#[test]
fn killed_sequences_fail_and_with_an_app_stop_they_end_quietly() {
    for seq in ["sequences/failed-sigterm", "sequences/failed-sighup"] {
        let case = Case {
            sequence: seq,
            resume: false,
            initial_prompt: false,
            pair: None,
            final_state: S::Failed,
            notifications: &[N::Failed],
        };
        let (state, notes) = replay(&case, false, false);
        assert_eq!((state, notes), (S::Failed, vec![N::Failed]), "{seq}");
        let (state, notes) = replay(&case, true, false);
        assert_eq!((state, notes), (S::Ended, vec![]), "{seq} with stop");
    }
}

#[test]
fn trust_dialog_and_endpoint_down_sequences_end_without_notifying_unless_the_notice_fires() {
    for seq in ["sequences/trust", "sequences/failed-endpoint-down"] {
        let case = Case {
            sequence: seq,
            resume: false,
            initial_prompt: true,
            pair: None,
            final_state: S::Ended,
            notifications: NONE,
        };
        let (state, notes) = replay(&case, false, false);
        assert_eq!((state, notes), (S::Ended, vec![]), "{seq}");
        let (state, notes) = replay(&case, false, true);
        assert_eq!(
            (state, notes),
            (S::Ended, vec![N::AnswerPrompt]),
            "{seq} with the notice"
        );
    }
}
