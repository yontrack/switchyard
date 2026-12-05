//! Phase 3 manual check: the REAL `claude` binary, driven through the real product code
//! (`AppCore` with `AgentPolicy::Production`, the Claude Code adapter, the relay server and the
//! `switchyard-relay` binary, the state machine). Never part of `cargo test` or CI: it exits at
//! once unless `SWITCHYARD_REAL_CLI_CHECK=1` is set, and it spends the owner's subscription.
//!
//! ```text
//! SWITCHYARD_REAL_CLI_CHECK=1 cargo run -p switchyard-e2e --example real_cli_check -- \
//!     <report.json> --work <dir> --stages relay,s1,s2,s3,s4
//! ```
//!
//! Stages: `relay` (no model call: the relay binary against a local listener), `s1` (happy path,
//! two extra directories, a prompt starting with `-`), `s2` (permission dialogs, Esc), `s3`
//! (resume after reopening the data directory), `s4` (worktree, trust dialog, recreate and
//! resume), `analyze:<cliSessionId>` (re-reads a transcript, no model call). One model session per
//! stage at most; `haiku`, trivial prompts.
//!
//! Protections: the app data directory and every working directory are under `--work`; the child
//! environment comes from the product allowlist applied to an explicit minimal parent set; the
//! owner's Claude settings files are hashed before and after; nothing is ever written under
//! `~/.claude` by this program; `~/.claude.json` is hashed, never read; no terminal content is
//! captured, only short markers and state names; the report is redacted of the home path.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use switchyard_app::{
    AgentPolicy, AppCore, AppCoreConfig, ClockSource, CoreEvent, EventSink, SystemNotifier,
};
use switchyard_e2e::events::{Recorder, ScriptedDialogs};
use switchyard_e2e::rig::find_bin;
use switchyard_model::*;
use switchyard_state::{CardNotice, SessionState};

const GATE: &str = "SWITCHYARD_REAL_CLI_CHECK";
const TURN_TIMEOUT: Duration = Duration::from_secs(120);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

// ---- event sink with wall-clock stamps ---------------------------------------------------

#[derive(Clone)]
struct Stamped {
    wall: i64,
    ev: CoreEvent,
}

#[derive(Default)]
struct Sink {
    events: Mutex<Vec<Stamped>>,
    notify: tokio::sync::Notify,
}

impl EventSink for Sink {
    fn emit(&self, event: CoreEvent) {
        lock(&self.events).push(Stamped {
            wall: now_ms(),
            ev: event,
        });
        self.notify.notify_waiters();
    }
}

fn status_of(e: &Stamped) -> Option<&CardStatusEvent> {
    match &e.ev {
        CoreEvent::CardStatus(s) => Some(s),
        _ => None,
    }
}

fn state_name(s: SessionState) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn brief(e: &Stamped, t0: i64) -> Value {
    match &e.ev {
        CoreEvent::CardStatus(s) => json!({
            "t": e.wall - t0,
            "event": "card-status",
            "from": state_name(s.previous_state),
            "to": state_name(s.status.state),
            "cause": serde_json::to_value(s.cause.event).unwrap_or_default(),
            "source": serde_json::to_value(s.cause.source).unwrap_or_default(),
            "emitLagMs": e.wall - s.at,
            "toolInFlight": s.status.tool_in_flight.as_ref().map(|t| t.tool_name.clone()),
        }),
        CoreEvent::CardNotices(n) => json!({
            "t": e.wall - t0, "event": "card-notices",
            "notices": n.notices.iter().map(notice_kind).collect::<Vec<_>>(),
        }),
        CoreEvent::Notification(n) => json!({
            "t": e.wall - t0, "event": "notification", "kind": serde_json::to_value(n.kind).unwrap_or_default(),
        }),
        CoreEvent::SessionExited(x) => json!({
            "t": e.wall - t0, "event": "session-exited",
            "outcome": serde_json::to_value(x.outcome).unwrap_or_default(),
            "code": x.exit.code, "signal": x.exit.signal,
            "sessionEndReason": x.exit.session_end_reason,
            "resumable": x.resumable, "restartable": x.restartable,
        }),
        other => json!({"t": e.wall - t0, "event": other.name()}),
    }
}

fn notice_kind(n: &CardNotice) -> String {
    serde_json::to_value(n)
        .ok()
        .and_then(|v| v.get("kind").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default()
}

fn stats(mut v: Vec<f64>) -> Value {
    if v.is_empty() {
        return json!({"n": 0});
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let at = |p: f64| v[((p * (n as f64 - 1.0)).round() as usize).min(n - 1)];
    json!({"n": n, "min": v[0], "median": at(0.5), "p95": at(0.95), "max": v[n - 1]})
}

// ---- shell-outs (no new dependencies) ----------------------------------------------------

fn sha256_file(path: &Path) -> String {
    if !path.exists() {
        return "absent".into();
    }
    Command::new("shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8(o.stdout)
                .ok()
                .and_then(|s| s.split_whitespace().next().map(str::to_owned))
        })
        .unwrap_or_else(|| "unreadable".into())
}

fn ps_lines() -> Vec<(u32, String)> {
    let out = Command::new("ps")
        .args(["-axo", "pid=,command="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let (pid, rest) = l.split_once(' ')?;
            Some((pid.parse().ok()?, rest.trim_start().to_owned()))
        })
        .collect()
}

/// The `claude` process of a CLI session: the line with the session ID and `--settings`.
fn find_claude(cli_id: &str) -> Option<(u32, String)> {
    ps_lines()
        .into_iter()
        .find(|(_, c)| c.contains(cli_id) && c.contains("--settings"))
}

/// Environment variable NAMES of a process (never values).
fn env_names(pid: u32) -> Vec<String> {
    let out = Command::new("ps")
        .args(["eww", "-p", &pid.to_string(), "-o", "command="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let mut names: Vec<String> = out
        .split_whitespace()
        .filter_map(|t| {
            let (name, _) = t.split_once('=')?;
            let ok = name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            ok.then(|| name.to_owned())
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

// ---- the environment ---------------------------------------------------------------------

struct Ctx {
    work: PathBuf,
    data: PathBuf,
    home: PathBuf,
    relay: PathBuf,
    claude_dir: PathBuf,
    sink: Arc<Sink>,
    core: Option<AppCore>,
    state: Map<String, Value>,
    cards: Vec<String>,
    trust_keys: String,
    no_add_dirs: bool,
    chain_test: bool,
    fresh_dirs: Option<usize>,
}

fn env_or(name: &str, default: &str) -> OsString {
    std::env::var_os(name).unwrap_or_else(|| OsString::from(default))
}

impl Ctx {
    fn core(&self) -> &AppCore {
        self.core.as_ref().expect("core open")
    }

    fn state_path(&self) -> PathBuf {
        self.work.join("state.json")
    }

    fn save_state(&self) {
        let _ = std::fs::write(
            self.state_path(),
            serde_json::to_vec_pretty(&self.state).unwrap_or_default(),
        );
    }

    fn sget(&self, key: &str) -> Option<String> {
        self.state
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    async fn open_core(&mut self) -> Result<(), String> {
        self.sink = Arc::new(Sink::default());
        let path = format!(
            "{}:/usr/bin:/bin:/usr/sbin:/sbin",
            self.claude_dir.display()
        );
        let tmp = self.work.join("tmp");
        let parent_env: Vec<(OsString, OsString)> = vec![
            ("HOME".into(), self.home.clone().into_os_string()),
            ("USER".into(), env_or("USER", "user")),
            ("PATH".into(), OsString::from(&path)),
            ("TERM".into(), "xterm-256color".into()),
            ("LANG".into(), env_or("LANG", "en_US.UTF-8")),
            ("TMPDIR".into(), tmp.into_os_string()),
            ("SHELL".into(), env_or("SHELL", "/bin/zsh")),
        ];
        for (k, _) in &parent_env {
            let k = k.to_string_lossy().to_ascii_uppercase();
            assert!(
                !k.starts_with("CLAUDE")
                    && !k.starts_with("ANTHROPIC")
                    && !k.starts_with("SWITCHYARD"),
                "parent_env must not carry {k}"
            );
        }
        let events: Arc<dyn EventSink> = self.sink.clone();
        let notifier: Arc<dyn SystemNotifier> = Arc::new(Recorder::default());
        let config = AppCoreConfig {
            data_dir: self.data.clone(),
            relay_program: self.relay.clone(),
            parent_env,
            path_override: Some(OsString::from(path)),
            home_dir: self.home.clone(),
            managed_settings_dir: Some(PathBuf::from("/Library/Application Support/ClaudeCode")),
            agent_policy: AgentPolicy::Production,
            clock: ClockSource::System,
            events,
            notifier,
            dialogs: Arc::new(ScriptedDialogs(None)),
            // Never called by this check; the production runner would run the real `gh`.
            github: None,
            power: None,
        };
        let core = AppCore::open(config)
            .await
            .map_err(|e| format!("AppCore::open: {e:?}"))?;
        self.core = Some(core);
        if self.sget("column").is_none() {
            let board = self
                .core()
                .board_create(BoardCreateRequest {
                    name: "RealCheck".into(),
                    repositories: None,
                })
                .await
                .map_err(|e| format!("board_create: {e:?}"))?;
            let column = self
                .core()
                .column_create(ColumnCreateRequest {
                    board_id: board.id.clone(),
                    name: "Work".into(),
                    to_index: None,
                })
                .await
                .map_err(|e| format!("column_create: {e:?}"))?;
            self.state.insert("board".into(), json!(board.id));
            self.state.insert("column".into(), json!(column.id));
            self.save_state();
        }
        Ok(())
    }

    /// Stops every card of this stage that is still live and drops the core.
    async fn close_core(&mut self) {
        if let Some(core) = &self.core {
            for id in &self.cards {
                let _ = core
                    .session_stop(SessionStopRequest {
                        card_id: id.clone(),
                    })
                    .await;
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        self.core = None;
    }

    fn git(&self, dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.work)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "check")
            .env("GIT_AUTHOR_EMAIL", "check@example.invalid")
            .env("GIT_COMMITTER_NAME", "check")
            .env("GIT_COMMITTER_EMAIL", "check@example.invalid")
            .output()
            .expect("run git");
        assert!(out.status.success(), "git {args:?} failed");
    }

    fn repo(&self, name: &str) -> PathBuf {
        let dir = self.work.join("repos").join(name);
        if dir.join(".git").exists() {
            return dir;
        }
        std::fs::create_dir_all(&dir).expect("mkdir");
        self.git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("README"), b"real check\n").expect("write");
        self.git(&dir, &["add", "README"]);
        self.git(&dir, &["commit", "-q", "-m", "init"]);
        dir
    }

    fn plain_dir(&self, name: &str, file: &str, content: &str) -> PathBuf {
        let dir = self.work.join("dirs").join(name);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join(file), content).expect("write");
        dir
    }

    async fn create_card(
        &mut self,
        title: &str,
        draft: &str,
        mode: Option<PermissionMode>,
        directories: Vec<CardDirectoryInput>,
    ) -> Result<CardDetail, String> {
        let card = self
            .core()
            .card_create(CardCreateRequest {
                remote_control: None,
                board_id: self.sget("board").unwrap_or_default(),
                column_id: self.sget("column").unwrap_or_default(),
                title: title.to_owned(),
                model: Some("haiku".into()),
                permission_mode: mode,
                to_index: None,
                draft_prompt: Some(draft.to_owned()),
                agent: None,
                generic_command: None,
                color: None,
                tag_ids: None,
                directories: Some(directories),
                repository_ids: None,
            })
            .await
            .map_err(|e| format!("card_create: {e:?}"))?;
        self.cards.push(card.id.clone());
        Ok(card)
    }

    async fn card(&self, id: &str) -> Result<CardDetail, String> {
        self.core()
            .card_get(CardGetRequest {
                card_id: id.to_owned(),
            })
            .await
            .map_err(|e| format!("card_get: {e:?}"))
    }

    fn mark(&self) -> usize {
        lock(&self.sink.events).len()
    }

    async fn wait_for(
        &self,
        from: usize,
        timeout: Duration,
        mut pred: impl FnMut(&Stamped) -> bool,
    ) -> Option<(usize, Stamped)> {
        let deadline = Instant::now() + timeout;
        let mut cursor = from;
        loop {
            let notified = self.sink.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let evs = lock(&self.sink.events);
                while cursor < evs.len() {
                    let i = cursor;
                    cursor += 1;
                    if pred(&evs[i]) {
                        return Some((i, evs[i].clone()));
                    }
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let _ = tokio::time::timeout(left.min(Duration::from_millis(250)), notified).await;
        }
    }

    async fn wait_state(
        &self,
        card: &str,
        from: usize,
        state: SessionState,
        timeout: Duration,
    ) -> Option<(usize, Stamped)> {
        self.wait_for(from, timeout, |e| {
            status_of(e).is_some_and(|s| s.card_id == card && s.status.state == state)
        })
        .await
    }

    /// The keys that answer the trust dialog; `--trust-keys` picks them (default `enter`).
    async fn answer_trust(&self, card: &str) -> bool {
        let mut ok = true;
        for k in self.trust_keys.split('+') {
            if k == "wait" {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                continue;
            }
            let bytes = match k {
                "enter" => "\r",
                "down" => "\u{1b}[B",
                "up" => "\u{1b}[A",
                other => other,
            };
            ok &= self.keys(card, bytes).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        ok
    }

    async fn keys(&self, card: &str, s: &str) -> bool {
        self.core()
            .session_write(SessionWriteRequest {
                card_id: card.to_owned(),
                data: STANDARD.encode(s),
            })
            .await
            .is_ok()
    }

    /// Types a line the way a user does: the text, a short pause, then Enter.
    async fn type_line(&self, card: &str, text: &str) -> i64 {
        self.keys(card, text).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let t = now_ms();
        self.keys(card, "\r").await;
        t
    }

    async fn metadata(&self, card: &str) -> Value {
        match self
            .core()
            .session_metadata(SessionMetadataRequest {
                card_id: card.to_owned(),
            })
            .await
        {
            Ok(Some(m)) => {
                let mut v = serde_json::to_value(&m).unwrap_or_default();
                if let Some(o) = v.as_object_mut() {
                    o.remove("cardId");
                    o.remove("sessionId");
                }
                v
            }
            Ok(None) => Value::Null,
            Err(e) => json!({"error": format!("{e:?}")}),
        }
    }

    async fn cli_session_id(&self, card: &str) -> Option<String> {
        self.core()
            .session_history(SessionHistoryRequest {
                card_id: card.to_owned(),
            })
            .await
            .ok()?
            .first()?
            .cli_session_id
            .clone()
    }

    /// `session_start` or `session_resume`, then waits for the card to leave Starting, answering
    /// the trust dialog (Enter, the default "Yes, I trust this folder") if the product shows
    /// the "answer the prompt in the terminal" notice.
    async fn launch(
        &self,
        card: &str,
        resume: Option<Option<String>>,
    ) -> Result<(Value, usize), String> {
        let from = self.mark();
        let t0 = now_ms();
        let res = match resume {
            None => {
                self.core()
                    .session_start(SessionStartRequest {
                        card_id: card.to_owned(),
                        cols: 120,
                        rows: 32,
                    })
                    .await
            }
            Some(prompt) => {
                self.core()
                    .session_resume(SessionResumeRequest {
                        card_id: card.to_owned(),
                        cols: 120,
                        rows: 32,
                        prompt,
                    })
                    .await
            }
        }
        .map_err(|e| format!("session start/resume: {e:?}"))?;
        let mut out = json!({
            "warnings": res.warnings.iter().map(notice_kind).collect::<Vec<_>>(),
            "trustNoticeAtMs": null, "trustAnswered": false,
        });
        let left_starting = |e: &Stamped| {
            status_of(e)
                .is_some_and(|s| s.card_id == card && s.status.state != SessionState::Starting)
                || matches!(&e.ev, CoreEvent::SessionExited(x) if x.card_id == card)
        };
        let notice = |e: &Stamped| {
            matches!(&e.ev, CoreEvent::CardNotices(n) if n.card_id == card
                && n.notices.iter().any(|x| matches!(x, CardNotice::AnswerPromptInTerminal)))
        };
        // First: left Starting on its own, or the notice.
        let cursor = from;
        let first = self
            .wait_for(cursor, Duration::from_secs(40), |e| {
                left_starting(e) || notice(e)
            })
            .await;
        let leaving = match first {
            Some((i, e)) if notice(&e) => {
                out["trustNoticeAtMs"] = json!(e.wall - t0);
                let cursor = i + 1;
                // Answer through session_write, as the user would. The CLI asks once for the
                // primary directory and once per additional directory, so repeat while the card
                // is still Starting (at most four answers).
                let mut answers = 0;
                let mut found = None;
                for _ in 0..4 {
                    self.answer_trust(card).await;
                    answers += 1;
                    found = self
                        .wait_for(cursor, Duration::from_secs(5), left_starting)
                        .await;
                    if found.is_some() {
                        break;
                    }
                }
                out["trustAnswered"] = json!(true);
                out["trustAnswers"] = json!(answers);
                out["trustKeys"] = json!(self.trust_keys);
                found
            }
            other => other,
        };
        match leaving {
            Some((_, e)) => {
                out["leftStarting"] = brief(&e, t0);
                if matches!(e.ev, CoreEvent::SessionExited(_)) {
                    out["exitedBeforeStart"] = json!(true);
                }
            }
            None => out["leftStarting"] = json!("timeout"),
        }
        Ok((out, from))
    }

    /// Waits for Waiting for me, answering a permission dialog with `answer` (once per request).
    async fn drive_turn(&self, card: &str, from: usize, answer: Option<&str>) -> Value {
        let t0 = now_ms();
        let deadline = Instant::now() + TURN_TIMEOUT;
        let mut cursor = from;
        let mut rows = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some((i, e)) = self
                .wait_for(cursor, left, |e| {
                    status_of(e).is_some_and(|s| s.card_id == card)
                        || matches!(&e.ev, CoreEvent::SessionExited(x) if x.card_id == card)
                })
                .await
            else {
                return json!({"result": "timeout", "events": rows});
            };
            cursor = i + 1;
            rows.push(brief(&e, t0));
            if matches!(e.ev, CoreEvent::SessionExited(_)) {
                return json!({"result": "exited", "events": rows});
            }
            match status_of(&e).map(|s| s.status.state) {
                Some(SessionState::NeedsPermission) => {
                    if let Some(k) = answer {
                        let t = now_ms();
                        self.keys(card, k).await;
                        rows.push(json!({"t": t - t0, "action": "answered permission dialog"}));
                    }
                }
                Some(SessionState::WaitingForMe) => {
                    return json!({"result": "waitingForMe", "toWaitingMs": e.wall - t0, "events": rows});
                }
                _ => {}
            }
        }
    }

    /// `/exit`, then waits for the session to exit.
    async fn exit_session(&self, card: &str) -> Value {
        let from = self.mark();
        let t0 = self.type_line(card, "/exit").await;
        let ev = self
            .wait_for(
                from,
                Duration::from_secs(30),
                |e| matches!(&e.ev, CoreEvent::SessionExited(x) if x.card_id == card),
            )
            .await;
        match ev {
            Some((_, e)) => brief(&e, t0),
            None => json!("timeout"),
        }
    }

    fn timeline(&self, card: &str) -> Value {
        let sql = format!(
            "SELECT e.at AS at, e.source AS source, e.event_type AS ev, e.disposition AS disp, \
             e.state_before AS sb, e.state_after AS sa, e.row_id AS row, e.detail_json AS detail, \
             l.kind AS launch FROM session_events e JOIN session_launches l ON l.id = e.launch_id \
             JOIN sessions s ON s.id = e.session_id WHERE s.card_id = '{card}' ORDER BY e.id"
        );
        let out = Command::new("sqlite3")
            .args(["-readonly", "-json"])
            .arg(self.data.join("switchyard.sqlite3"))
            .arg(sql)
            .output();
        let Ok(out) = out else {
            return json!("sqlite3 unavailable");
        };
        let rows: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let base = rows.first().and_then(|r| r["at"].as_i64()).unwrap_or(0);
        const KEEP: &[&str] = &[
            "toolName",
            "source",
            "name",
            "isInterrupt",
            "beforeRun",
            "hasInterruptedMessageId",
            "subagent",
            "rejectedCalls",
            "resume",
            "timer",
            "by",
            "reason",
            "code",
            "signal",
        ];
        let lines: Vec<Value> = rows
            .iter()
            .map(|r| {
                let detail: Value = r["detail"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_default();
                let mut kept = Map::new();
                if let Some(o) = detail.as_object() {
                    for (k, v) in o {
                        if KEEP.contains(&k.as_str()) {
                            kept.insert(k.clone(), v.clone());
                        }
                    }
                }
                json!(format!(
                    "+{:>6}ms {:<10} {:<22} {:<8} {}->{} {} {}{}",
                    r["at"].as_i64().unwrap_or(0) - base,
                    r["source"].as_str().unwrap_or(""),
                    r["ev"].as_str().unwrap_or(""),
                    r["disp"].as_str().unwrap_or(""),
                    r["sb"].as_str().unwrap_or(""),
                    r["sa"].as_str().unwrap_or(""),
                    r["row"].as_str().unwrap_or("-"),
                    if r["launch"].as_str() == Some("resume") {
                        "[resume] "
                    } else {
                        ""
                    },
                    if kept.is_empty() {
                        String::new()
                    } else {
                        Value::Object(kept).to_string()
                    },
                ))
            })
            .collect();
        Value::Array(lines)
    }

    /// Wall-clock lag between a state change's input time and the emission of `sy:card-status`.
    fn emit_lag(&self) -> Value {
        let mut by: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut all = Vec::new();
        for e in lock(&self.sink.events).iter() {
            if let Some(s) = status_of(e) {
                let src = serde_json::to_value(s.cause.source)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                if matches!(src.as_str(), "timer" | "app") {
                    continue;
                }
                let lag = (e.wall - s.at) as f64;
                all.push(lag);
                by.entry(src).or_default().push(lag);
            }
        }
        let mut o = Map::new();
        o.insert("all".into(), stats(all));
        for (k, v) in by {
            o.insert(k, stats(v));
        }
        Value::Object(o)
    }

    fn chain_files(&self) -> Value {
        let mut found = Vec::new();
        if let Ok(rd) = std::fs::read_dir(self.data.join("run")) {
            for d in rd.flatten() {
                let mut names: Vec<String> = std::fs::read_dir(d.path())
                    .map(|r| {
                        r.flatten()
                            .map(|f| f.file_name().to_string_lossy().into_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                names.sort();
                let chain = d.path().join("statusline-chain.json");
                found.push(json!({
                    "files": names,
                    "chainFilePresent": chain.exists(),
                    "chainFileBytes": std::fs::metadata(&chain).map(|m| m.len()).ok(),
                }));
            }
        }
        Value::Array(found)
    }
}

// ---- transcript analysis (types and numbers only) ----------------------------------------

fn find_transcript(home: &Path, cli_id: &str) -> Option<PathBuf> {
    let projects = home.join(".claude").join("projects");
    for d in std::fs::read_dir(projects).ok()?.flatten() {
        let p = d.path().join(format!("{cli_id}.jsonl"));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn analyze_transcript(path: &Path) -> Value {
    let Ok(text) = std::fs::read_to_string(path) else {
        return json!("unreadable");
    };
    let mut hist: BTreeMap<String, u64> = BTreeMap::new();
    let mut last_cost_state = Value::Null;
    let mut cost_states = 0;
    let mut hook_durations: Vec<Value> = Vec::new();
    let mut interrupts = 0;
    let mut rejections = 0;
    let mut models: BTreeMap<String, u64> = BTreeMap::new();
    let mut per_msg: BTreeMap<String, [u64; 4]> = BTreeMap::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            *hist.entry("unparsable".into()).or_default() += 1;
            continue;
        };
        let t = v["type"].as_str().unwrap_or("?").to_owned();
        *hist.entry(t.clone()).or_default() += 1;
        match t.as_str() {
            "cost-state" => {
                cost_states += 1;
                let usage = v["modelUsage"]
                    .as_object()
                    .map(|m| {
                        m.iter()
                            .map(|(k, u)| {
                                (
                                    k.clone(),
                                    json!({
                                        "in": u["inputTokens"], "out": u["outputTokens"],
                                        "think": u["thinkingTokens"],
                                        "cacheRead": u["cacheReadInputTokens"],
                                        "cacheCreate": u["cacheCreationInputTokens"],
                                    }),
                                )
                            })
                            .collect::<Map<_, _>>()
                    })
                    .unwrap_or_default();
                last_cost_state = json!({
                    "totalCostUSD": v["totalCostUSD"], "hasUnknownModelCost": v["hasUnknownModelCost"],
                    "totalDurationMs": v["totalDuration"], "totalAPIDurationMs": v["totalAPIDuration"],
                    "modelUsage": usage,
                });
            }
            "assistant" => {
                if let Some(m) = v["message"]["model"].as_str() {
                    *models.entry(m.to_owned()).or_default() += 1;
                }
                if let Some(id) = v["message"]["id"].as_str() {
                    let u = &v["message"]["usage"];
                    per_msg.insert(
                        id.to_owned(),
                        [
                            u["input_tokens"].as_u64().unwrap_or(0),
                            u["output_tokens"].as_u64().unwrap_or(0),
                            u["cache_read_input_tokens"].as_u64().unwrap_or(0),
                            u["cache_creation_input_tokens"].as_u64().unwrap_or(0),
                        ],
                    );
                }
            }
            "user" => {
                let s = v.to_string();
                if s.contains("[Request interrupted by user") {
                    interrupts += 1;
                }
                if v["toolUseResult"].as_str() == Some("User rejected tool use")
                    || v["toolDenialKind"].as_str() == Some("user-rejected")
                {
                    rejections += 1;
                }
            }
            _ => {}
        }
        // Hook timing records, wherever the CLI keeps them: only the event name and duration.
        let sub = v["attachment"]["type"].as_str().or(v["subtype"].as_str());
        if let Some(sub) = sub {
            *hist.entry(format!("{t}:{sub}")).or_default() += 1;
        }
        let holder = if v["attachment"].is_object() {
            &v["attachment"]
        } else {
            &v
        };
        let is_hook = sub.is_some_and(|s| s.contains("hook"));
        if is_hook {
            if let Some(infos) = holder["hookInfos"].as_array() {
                for i in infos {
                    hook_durations.push(json!({"event": sub, "ms": i["durationMs"]}));
                }
            }
            if holder["durationMs"].is_number() {
                hook_durations.push(json!({
                    "event": holder["hookEvent"].as_str().or(holder["hookName"].as_str()).or(sub),
                    "ms": holder["durationMs"],
                }));
            }
        }
    }
    let mut sum = [0u64; 4];
    for u in per_msg.values() {
        for k in 0..4 {
            sum[k] += u[k];
        }
    }
    let ms: Vec<f64> = hook_durations
        .iter()
        .filter_map(|h| h["ms"].as_f64())
        .collect();
    json!({
        "recordTypes": hist,
        "costStateRecords": cost_states,
        "lastCostState": last_cost_state,
        "assistantModels": models,
        "assistantUsageSumDistinctMessages": {"in": sum[0], "out": sum[1], "cacheRead": sum[2], "cacheCreate": sum[3]},
        "interruptMarkers": interrupts, "userRejections": rejections,
        "hookDurationsMs": hook_durations, "hookDurationStats": stats(ms),
    })
}

// ---- guards ------------------------------------------------------------------------------

fn guard_snapshot(home: &Path) -> Value {
    let mut files = Map::new();
    let claude = home.join(".claude");
    let mut paths = vec![
        claude.join("settings.json"),
        claude.join("settings.local.json"),
        home.join(".claude.json"),
        home.join(".config/git/ignore"),
    ];
    if let Ok(rd) = std::fs::read_dir(&claude) {
        for f in rd.flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if n.starts_with("settings") && n.ends_with(".json") && !paths.contains(&f.path()) {
                paths.push(f.path());
            }
        }
    }
    for p in paths {
        files.insert(
            p.strip_prefix(home).unwrap_or(&p).display().to_string(),
            json!(sha256_file(&p)),
        );
    }
    let mut projects: Vec<String> = std::fs::read_dir(claude.join("projects"))
        .map(|rd| {
            rd.flatten()
                .map(|d| d.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    projects.sort();
    json!({"hashes": files, "projectFolders": projects})
}

fn owner_status_line_defined(home: &Path) -> bool {
    // Presence of the key only; nothing else of the file is kept or printed.
    std::fs::read(home.join(".claude/settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|v| v.get("statusLine").is_some())
}

// ---- stage: relay ------------------------------------------------------------------------

fn bench_relay(relay: &Path, work: &Path) -> Value {
    let dir = work.join("bench");
    std::fs::create_dir_all(&dir).expect("mkdir");
    let token = dir.join("token");
    std::fs::write(
        &token,
        format!("{:x}", now_ms() ^ i64::from(std::process::id())),
    )
    .expect("token");
    let chain = dir.join("chain.json");
    std::fs::write(&chain, r#"{"command":"true"}"#).expect("chain");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (tx, rx) = mpsc::channel::<Instant>();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut buf = Vec::new();
            let mut tmp = [0u8; 8192];
            let (mut head_end, mut want) = (None, 0usize);
            while let Ok(n) = c.read(&mut tmp) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if head_end.is_none()
                    && let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    head_end = Some(p + 4);
                    let head = String::from_utf8_lossy(&buf[..p]).to_ascii_lowercase();
                    want = head
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse().ok())
                        })
                        .unwrap_or(0);
                }
                if let Some(h) = head_end
                    && buf.len() >= h + want
                {
                    break;
                }
            }
            let _ = tx.send(Instant::now());
            let _ = c.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        }
    });
    let run = |sub: &str, path: &str, body: &[u8], chain: bool| -> Option<(f64, f64)> {
        let mut cmd = Command::new(relay);
        cmd.arg(sub)
            .args(["--url", &format!("http://127.0.0.1:{port}{path}")])
            .arg("--token-file")
            .arg(&token)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if chain {
            cmd.arg("--chain-file").arg(chain_path(&dir));
        }
        let t0 = Instant::now();
        let mut child = cmd.spawn().ok()?;
        child.stdin.take()?.write_all(body).ok()?;
        let got = rx.recv_timeout(Duration::from_secs(3)).ok()?;
        child.wait().ok()?;
        let done = Instant::now();
        Some((
            got.duration_since(t0).as_secs_f64() * 1000.0,
            done.duration_since(t0).as_secs_f64() * 1000.0,
        ))
    };
    let small = br#"{"session_id":"00000000-0000-4000-8000-000000000000","hook_event_name":"PreToolUse","tool_name":"Bash","tool_use_id":"toolu_x","permission_mode":"default","cwd":"/tmp","transcript_path":"/tmp/t.jsonl","tool_input":{"command":"echo hi"}}"#.to_vec();
    let mut large = small.clone();
    large.truncate(large.len() - 1);
    large.extend_from_slice(br#","tool_response":""#);
    large.extend(std::iter::repeat_n(b'x', 200_000));
    large.extend_from_slice(br#""}"#);
    let mut series = Map::new();
    let mut go = |name: &str, n: usize, sub: &str, path: &str, body: &[u8], chain: bool| {
        let mut receipt = Vec::new();
        let mut exit = Vec::new();
        for _ in 0..n {
            if let Some((r, x)) = run(sub, path, body, chain) {
                receipt.push(r);
                exit.push(x);
            }
        }
        series.insert(
            name.into(),
            json!({"spawnToReceiptMs": stats(receipt), "spawnToExitMs": stats(exit)}),
        );
    };
    go("hook_small_40", 40, "hook", "/v1/hook/card", &small, false);
    go("hook_200KB_10", 10, "hook", "/v1/hook/card", &large, false);
    go(
        "statusline_nochain_20",
        20,
        "statusline",
        "/v1/statusline/card",
        &small,
        false,
    );
    go(
        "statusline_chain_true_20",
        20,
        "statusline",
        "/v1/statusline/card",
        &small,
        true,
    );
    Value::Object(series)
}

fn chain_path(dir: &Path) -> PathBuf {
    dir.join("chain.json")
}

// ---- stages ------------------------------------------------------------------------------

type StageResult = Result<Value, String>;

fn dir_input(role: DirectoryRole, path: &Path) -> CardDirectoryInput {
    CardDirectoryInput {
        role,
        path: path.to_string_lossy().into_owned(),
        mode: DirectoryMode::InPlace,
        branch_name: None,
        base_ref: None,
    }
}

fn redact_argv(cmd: &str, title: &str) -> String {
    let marker = format!("-n Switchyard: {title}");
    match cmd.find(&marker) {
        Some(i) => {
            let end = i + marker.len();
            let rest = cmd[end..].trim_start();
            let tail = if rest.is_empty() {
                ""
            } else if rest.starts_with("-- ") {
                " -- <prompt>"
            } else {
                " <prompt>"
            };
            format!("{}{tail}", &cmd[..end])
        }
        None => "<argv not matched>".into(),
    }
}

/// No prompt, so no model call: trust dialog, startup, argv and environment, chain file, `/exit`.
async fn stage_s0(ctx: &mut Ctx) -> StageResult {
    let chain_test = ctx.chain_test;
    let repo = ctx.repo(if chain_test { "chain" } else { "main" });
    let marker = ctx.work.join("chain-ran");
    if chain_test {
        // A project-local status line (adapter 5.7 lookup 2): the relay must run it.
        let dot = repo.join(".claude");
        std::fs::create_dir_all(&dot).map_err(|e| e.to_string())?;
        let command = format!("touch '{}'; echo chained", marker.display());
        std::fs::write(
            dot.join("settings.local.json"),
            json!({"statusLine": {"type": "command", "command": command}}).to_string(),
        )
        .map_err(|e| e.to_string())?;
    }
    let dir_b = ctx.plain_dir("b", "b.txt", "SYBEE");
    let dir_c = ctx.plain_dir("c", "c.txt", "SYSEA");
    let title = "s0 no prompt";
    let mut dirs = vec![dir_input(DirectoryRole::Primary, &repo)];
    if let Some(n) = ctx.fresh_dirs {
        // Directories the CLI has never seen, to count how many dialogs they raise.
        for i in 0..n {
            let d = ctx.plain_dir(&format!("fresh-{}-{i}", now_ms()), "f.txt", "x");
            dirs.push(dir_input(DirectoryRole::Additional, &d));
        }
    } else if !ctx.no_add_dirs {
        dirs.push(dir_input(DirectoryRole::Additional, &dir_b));
        dirs.push(dir_input(DirectoryRole::Additional, &dir_c));
    }
    let card = ctx.create_card(title, "", None, dirs).await?;
    let mut out = Map::new();
    out.insert(
        "agents".into(),
        serde_json::to_value(
            ctx.core()
                .agents_list()
                .await
                .map_err(|e| format!("{e:?}"))?,
        )
        .unwrap_or_default(),
    );
    out.insert(
        "ownerStatusLineDefined".into(),
        json!(owner_status_line_defined(&ctx.home)),
    );
    let (launch, from) = ctx.launch(&card.id, None).await?;
    out.insert("launch".into(), launch);
    out.insert("chainFilesDuringLaunch".into(), ctx.chain_files());
    tokio::time::sleep(Duration::from_secs(2)).await;
    if chain_test {
        out.insert("chainCommandRan".into(), json!(marker.exists()));
    }
    if let Some(id) = ctx.cli_session_id(&card.id).await
        && let Some((pid, cmd)) = find_claude(&id)
    {
        out.insert("argv".into(), json!(redact_argv(&cmd, title)));
        let names = env_names(pid);
        out.insert("childEnvNames".into(), json!(names));
    } else {
        out.insert("argv".into(), json!("process not found"));
    }
    let c = ctx.card(&card.id).await?;
    out.insert(
        "stateAfterStart".into(),
        json!({"state": state_name(c.status.state), "notices": c.notices.iter().map(notice_kind).collect::<Vec<_>>()}),
    );
    let _ = from;
    out.insert("metadataIdle".into(), ctx.metadata(&card.id).await);
    out.insert("exit".into(), ctx.exit_session(&card.id).await);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let after = ctx.card(&card.id).await?;
    out.insert(
        "cardAfterExit".into(),
        json!({"state": state_name(after.status.state), "resumable": after.resumable, "restartable": after.restartable}),
    );
    out.insert("timeline".into(), ctx.timeline(&card.id));
    out.insert("emitLag".into(), ctx.emit_lag());
    Ok(Value::Object(out))
}

async fn stage_s1(ctx: &mut Ctx) -> StageResult {
    let repo = ctx.repo("main");
    let dir_b = ctx.plain_dir("b", "b.txt", "SYBEE");
    let dir_c = ctx.plain_dir("c", "c.txt", "SYSEA");
    let title = "s1 happy path";
    // A prompt starting with "-" exercises the "--" rule (adapter 5.3).
    let card = ctx
        .create_card(
            title,
            "-reply with only: SYHI1",
            None,
            vec![
                dir_input(DirectoryRole::Primary, &repo),
                dir_input(DirectoryRole::Additional, &dir_b),
                dir_input(DirectoryRole::Additional, &dir_c),
            ],
        )
        .await?;
    ctx.state.insert("card1".into(), json!(card.id));
    ctx.state.insert("card1Title".into(), json!(title));
    ctx.save_state();
    let mut out = Map::new();
    out.insert(
        "agents".into(),
        serde_json::to_value(
            ctx.core()
                .agents_list()
                .await
                .map_err(|e| format!("{e:?}"))?,
        )
        .unwrap_or_default(),
    );
    out.insert(
        "ownerStatusLineDefined".into(),
        json!(owner_status_line_defined(&ctx.home)),
    );
    let t_start = now_ms();
    let (launch, from_launch) = ctx.launch(&card.id, None).await?;
    out.insert("launch".into(), launch);
    out.insert("chainFilesDuringLaunch".into(), ctx.chain_files());
    // Process checks while it is alive.
    if let Some(id) = ctx.cli_session_id(&card.id).await {
        out.insert("cliSessionId".into(), json!(id));
        if let Some((pid, cmd)) = find_claude(&id) {
            out.insert("argv".into(), json!(redact_argv(&cmd, title)));
            let names = env_names(pid);
            let bad: Vec<&String> = names
                .iter()
                .filter(|n| n.starts_with("ANTHROPIC") || n.starts_with("SWITCHYARD"))
                .collect();
            out.insert("childEnvNames".into(), json!(names));
            out.insert("childEnvSuspect".into(), json!(bad));
        } else {
            out.insert("argv".into(), json!("process not found"));
        }
    }
    let turn1 = ctx.drive_turn(&card.id, from_launch, Some("1")).await;
    out.insert("turn1".into(), turn1);
    out.insert("metadataAfterTurn1".into(), ctx.metadata(&card.id).await);
    // Second prompt, typed through session_write.
    let from = ctx.mark();
    let prompt = format!(
        "Use the Read tool on {}/b.txt and {}/c.txt, run echo SYHI2 with the Bash tool, then reply with only: done",
        dir_b.display(),
        dir_c.display()
    );
    let t_sent = ctx.type_line(&card.id, &prompt).await;
    let turn2 = ctx.drive_turn(&card.id, from, Some("1")).await;
    out.insert("promptSentAtMs".into(), json!(t_sent - t_start));
    out.insert("turn2".into(), turn2);
    out.insert("metadataAfterTurn2".into(), ctx.metadata(&card.id).await);
    out.insert("exit".into(), ctx.exit_session(&card.id).await);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let after = ctx.card(&card.id).await?;
    out.insert(
        "cardAfterExit".into(),
        json!({
            "state": state_name(after.status.state), "resumable": after.resumable,
            "restartable": after.restartable, "costUsd": after.cost_usd,
            "resolvedModel": after.resolved_model,
        }),
    );
    out.insert("metadataFinal".into(), ctx.metadata(&card.id).await);
    if let Some(id) = ctx.cli_session_id(&card.id).await
        && let Some(p) = find_transcript(&ctx.home, &id)
    {
        out.insert("transcript".into(), analyze_transcript(&p));
        out.insert(
            "transcriptFolder".into(),
            json!(
                p.parent()
                    .and_then(Path::file_name)
                    .map(|n| n.to_string_lossy().into_owned())
            ),
        );
    }
    out.insert("timeline".into(), ctx.timeline(&card.id));
    out.insert("emitLag".into(), ctx.emit_lag());
    Ok(Value::Object(out))
}

async fn stage_s2(ctx: &mut Ctx) -> StageResult {
    let repo = ctx.repo("main");
    let card = ctx
        .create_card(
            "s2 permissions",
            "Use the Bash tool to run exactly: touch s2-marker-1.txt . Then reply with only: done",
            Some(PermissionMode::Default),
            vec![dir_input(DirectoryRole::Primary, &repo)],
        )
        .await?;
    ctx.state.insert("card2".into(), json!(card.id));
    ctx.save_state();
    let mut out = Map::new();
    let (launch, from) = ctx.launch(&card.id, None).await?;
    out.insert("launch".into(), launch);
    let id = card.id.clone();
    let wait = Duration::from_secs(45);

    // Turn 1: dialog on a quick tool, approved with "1".
    let t0 = now_ms();
    let perm = ctx
        .wait_state(&id, from, SessionState::NeedsPermission, wait)
        .await;
    let mut t1 = Map::new();
    if let Some((i, e)) = perm {
        t1.insert("needsPermission".into(), brief(&e, t0));
        let notified = ctx
            .sink
            .events
            .lock()
            .map(|v| {
                v.iter()
                    .skip(from)
                    .filter(|x| matches!(x.ev, CoreEvent::Notification(_)))
                    .count()
            })
            .unwrap_or(0);
        t1.insert("notificationsSoFar".into(), json!(notified));
        let tk = now_ms();
        ctx.keys(&id, "1").await;
        let left = ctx
            .wait_for(i + 1, Duration::from_secs(20), |e| {
                status_of(e).is_some_and(|s| {
                    s.card_id == id && s.status.state != SessionState::NeedsPermission
                })
            })
            .await;
        t1.insert(
            "approveLeftNeedsPermission".into(),
            left.map_or(json!("timeout"), |(_, e)| {
                let mut b = brief(&e, tk);
                b["note"] = json!("t is ms after the approve key");
                b
            }),
        );
    } else {
        t1.insert("needsPermission".into(), json!("timeout (no dialog)"));
    }
    t1.insert("turn".into(), ctx.drive_turn(&id, from, None).await);
    out.insert("turn1_approve_echo".into(), Value::Object(t1));
    out.insert("metadataAfterTurn1".into(), ctx.metadata(&id).await);

    // Turn 2: approve a long tool, then interrupt it with Esc.
    let from = ctx.mark();
    ctx.type_line(
        &id,
        "Use the Bash tool to run exactly: ping -c 40 127.0.0.1 . Then reply with only: done2",
    )
    .await;
    let mut t2 = Map::new();
    let t0 = now_ms();
    if let Some((i, e)) = ctx
        .wait_state(&id, from, SessionState::NeedsPermission, wait)
        .await
    {
        t2.insert("needsPermission".into(), brief(&e, t0));
        let tk = now_ms();
        ctx.keys(&id, "1").await;
        let left = ctx
            .wait_for(i + 1, Duration::from_secs(20), |e| {
                status_of(e).is_some_and(|s| {
                    s.card_id == id && s.status.state != SessionState::NeedsPermission
                })
            })
            .await;
        let left_idx = left.as_ref().map(|(j, _)| *j);
        t2.insert(
            "approveLeftNeedsPermission".into(),
            left.map_or(json!("timeout"), |(_, e)| {
                let mut b = brief(&e, tk);
                b["note"] = json!("t is ms after the approve key");
                b
            }),
        );
        // Let the tool run for a few seconds, then Esc.
        tokio::time::sleep(Duration::from_secs(4)).await;
        let state_before_esc = ctx
            .card(&id)
            .await
            .map(|c| state_name(c.status.state))
            .unwrap_or_default();
        t2.insert("stateBeforeEsc".into(), json!(state_before_esc));
        let te = now_ms();
        ctx.keys(&id, "\u{1b}").await;
        let w = ctx
            .wait_for(
                left_idx.map_or(i + 1, |j| j + 1),
                Duration::from_secs(30),
                |e| {
                    status_of(e).is_some_and(|s| {
                        s.card_id == id && s.status.state == SessionState::WaitingForMe
                    })
                },
            )
            .await;
        t2.insert(
            "escToWaiting".into(),
            w.map_or(json!("timeout"), |(_, e)| {
                let mut b = brief(&e, te);
                b["note"] = json!("t is ms after the Esc key");
                b
            }),
        );
    } else {
        t2.insert("needsPermission".into(), json!("timeout (no dialog)"));
        let _ = ctx.keys(&id, "\u{1b}").await;
    }
    out.insert("turn2_interrupt_running_tool".into(), Value::Object(t2));

    // Turn 3: deny a dialog with Esc.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let from = ctx.mark();
    ctx.type_line(
        &id,
        "Use the Bash tool to run exactly: touch s2-marker-3.txt . Then reply with only: done3",
    )
    .await;
    let mut t3 = Map::new();
    let t0 = now_ms();
    if let Some((i, e)) = ctx
        .wait_state(&id, from, SessionState::NeedsPermission, wait)
        .await
    {
        t3.insert("needsPermission".into(), brief(&e, t0));
        let te = now_ms();
        ctx.keys(&id, "\u{1b}").await;
        let w = ctx
            .wait_for(i + 1, Duration::from_secs(30), |e| {
                status_of(e).is_some_and(|s| {
                    s.card_id == id && s.status.state != SessionState::NeedsPermission
                })
            })
            .await;
        t3.insert(
            "escLeftNeedsPermission".into(),
            w.map_or(json!("timeout"), |(_, e)| {
                let mut b = brief(&e, te);
                b["note"] = json!("t is ms after the Esc key");
                b
            }),
        );
    } else {
        t3.insert("needsPermission".into(), json!("timeout (no dialog)"));
    }
    out.insert("turn3_deny_with_esc".into(), Value::Object(t3));

    tokio::time::sleep(Duration::from_secs(2)).await;
    out.insert(
        "stateAfterDeny".into(),
        json!(
            ctx.card(&id)
                .await
                .map(|c| state_name(c.status.state))
                .unwrap_or_default()
        ),
    );
    out.insert("exit".into(), ctx.exit_session(&id).await);
    tokio::time::sleep(Duration::from_secs(1)).await;
    out.insert("metadataFinal".into(), ctx.metadata(&id).await);
    if let Some(cli) = ctx.cli_session_id(&id).await
        && let Some(p) = find_transcript(&ctx.home, &cli)
    {
        out.insert("transcript".into(), analyze_transcript(&p));
    }
    let settings_in_repo: Vec<String> = std::fs::read_dir(repo.join(".claude"))
        .map(|rd| {
            rd.flatten()
                .map(|f| f.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.insert("repoDotClaudeFiles".into(), json!(settings_in_repo));
    out.insert("timeline".into(), ctx.timeline(&id));
    out.insert("emitLag".into(), ctx.emit_lag());
    Ok(Value::Object(out))
}

async fn stage_s3(ctx: &mut Ctx) -> StageResult {
    let card_id = ctx
        .sget("card1")
        .ok_or("run s1 first (state.json has no card1)")?;
    let title = ctx.sget("card1Title").unwrap_or_default();
    let dir_b = ctx.work.join("dirs/b");
    let first_cli = ctx.cli_session_id(&card_id).await;
    let mut out = Map::new();
    out.insert("firstCliSessionId".into(), json!(first_cli));
    let before = ctx.card(&card_id).await?;
    out.insert("cardAfterReopen".into(), json!({"state": state_name(before.status.state), "resumable": before.resumable, "model": before.model}));
    // No model on the card: the resume passes no --model (adapter 6). Permission mode `default`
    // so the Bash call raises a dialog.
    ctx.core()
        .card_update(CardUpdateRequest {
            card_id: card_id.clone(),
            patch: CardPatch {
                model: Some(None),
                permission_mode: Some(Some(PermissionMode::Default)),
                ..Default::default()
            },
        })
        .await
        .map_err(|e| format!("card_update: {e:?}"))?;
    ctx.cards.push(card_id.clone());
    let prompt = format!(
        "Use the Read tool on {}/b.txt, then use the Bash tool to run exactly: ping -c 40 127.0.0.1 . Then reply with only: done",
        dir_b.display()
    );
    let (launch, from_launch) = ctx.launch(&card_id, Some(Some(prompt))).await?;
    out.insert("launch".into(), launch);
    let second_cli = ctx.cli_session_id(&card_id).await;
    out.insert(
        "sameSessionId".into(),
        json!(first_cli.is_some() && first_cli == second_cli),
    );
    if let Some(id) = &second_cli
        && let Some((_, cmd)) = find_claude(id)
    {
        out.insert("argv".into(), json!(redact_argv(&cmd, &title)));
    }
    // The Read of the added directory must raise no dialog; the Bash call must.
    let id = card_id.clone();
    let t0 = now_ms();
    let mut steps = Map::new();
    if let Some((i, e)) = ctx
        .wait_state(
            &id,
            from_launch,
            SessionState::NeedsPermission,
            TURN_TIMEOUT,
        )
        .await
    {
        steps.insert("needsPermission".into(), brief(&e, t0));
        // A user takes a moment: send the approval 1.5 s after the dialog appeared.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let tk = now_ms();
        ctx.keys(&id, "1").await;
        let left = ctx
            .wait_for(i + 1, Duration::from_secs(20), |e| {
                status_of(e).is_some_and(|s| {
                    s.card_id == id && s.status.state != SessionState::NeedsPermission
                })
            })
            .await;
        let left_idx = left.as_ref().map(|(j, _)| *j);
        steps.insert(
            "approveLeftNeedsPermission".into(),
            left.map_or(json!("timeout"), |(_, e)| {
                let mut b = brief(&e, tk);
                b["note"] = json!("t is ms after the approve key");
                b
            }),
        );
        tokio::time::sleep(Duration::from_secs(4)).await;
        steps.insert(
            "stateBeforeEsc".into(),
            json!(
                ctx.card(&id)
                    .await
                    .map(|c| state_name(c.status.state))
                    .unwrap_or_default()
            ),
        );
        let te = now_ms();
        ctx.keys(&id, "\u{1b}").await;
        let w = ctx
            .wait_for(
                left_idx.map_or(i + 1, |j| j + 1),
                Duration::from_secs(30),
                |e| {
                    status_of(e).is_some_and(|s| {
                        s.card_id == id && s.status.state == SessionState::WaitingForMe
                    })
                },
            )
            .await;
        steps.insert(
            "escToWaiting".into(),
            w.map_or(json!("timeout"), |(_, e)| {
                let mut b = brief(&e, te);
                b["note"] = json!("t is ms after the Esc key");
                b
            }),
        );
    } else {
        steps.insert("needsPermission".into(), json!("timeout (no dialog)"));
    }
    out.insert("permissionFlow".into(), Value::Object(steps));
    tokio::time::sleep(Duration::from_secs(2)).await;
    out.insert(
        "metadataAfterResumeTurn".into(),
        ctx.metadata(&card_id).await,
    );
    out.insert("exit".into(), ctx.exit_session(&card_id).await);
    tokio::time::sleep(Duration::from_secs(1)).await;
    out.insert("metadataFinal".into(), ctx.metadata(&card_id).await);
    if let Some(id) = &second_cli
        && let Some(p) = find_transcript(&ctx.home, id)
    {
        out.insert("transcript".into(), analyze_transcript(&p));
    }
    out.insert("timeline".into(), ctx.timeline(&card_id));
    out.insert("emitLag".into(), ctx.emit_lag());
    Ok(Value::Object(out))
}

async fn stage_s4(ctx: &mut Ctx) -> StageResult {
    let repo = ctx.repo("wt-source");
    let card = ctx
        .create_card(
            "s4 worktree",
            "reply with only: SYWT1",
            None,
            vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: repo.to_string_lossy().into_owned(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some("sy/real-check".into()),
                base_ref: None,
            }],
        )
        .await?;
    let id = card.id.clone();
    ctx.state.insert("card4".into(), json!(id));
    ctx.save_state();
    let mut out = Map::new();
    let (launch, from_launch) = ctx.launch(&id, None).await?;
    out.insert("launch".into(), launch);
    let detail = ctx.card(&id).await?;
    let dir = detail.directories.first().cloned().ok_or("no directory")?;
    let wt = dir
        .worktree
        .clone()
        .ok_or("worktree not created by session_start")?;
    out.insert(
        "worktreePathUnderData".into(),
        json!(Path::new(&wt.path).starts_with(&ctx.data)),
    );
    out.insert("worktreePath".into(), json!(wt.path));
    out.insert(
        "turn".into(),
        ctx.drive_turn(&id, from_launch, Some("1")).await,
    );
    out.insert("metadataAfterTurn".into(), ctx.metadata(&id).await);
    out.insert("exit".into(), ctx.exit_session(&id).await);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let first_cli = ctx.cli_session_id(&id).await;
    out.insert("firstCliSessionId".into(), json!(first_cli));
    let mut dot_claude: Vec<String> = std::fs::read_dir(Path::new(&wt.path).join(".claude"))
        .map(|rd| {
            rd.flatten()
                .map(|f| f.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    dot_claude.sort();
    out.insert("worktreeDotClaudeFiles".into(), json!(dot_claude));
    out.insert(
        "worktreeStatus".into(),
        serde_json::to_value(
            ctx.core()
                .worktree_status(WorktreeStatusRequest {
                    worktree_id: wt.id.clone(),
                })
                .await
                .map_err(|e| format!("{e:?}"))?,
        )
        .unwrap_or_default(),
    );

    // Remove with the confirmation protocol.
    let mut steps = Vec::new();
    let mut confirmation: Option<WorktreeRemoveConfirmation> = None;
    for _ in 0..3 {
        let res = ctx
            .core()
            .worktree_remove(WorktreeRemoveRequest {
                worktree_id: wt.id.clone(),
                confirmation: confirmation.take(),
            })
            .await;
        match res {
            Ok(()) => {
                steps.push(json!("removed"));
                break;
            }
            Err(e) if e.code == ErrorCode::ConfirmationRequired => {
                if let Some(d) = e.details.as_deref()
                    && let ErrorDetails::Confirmation {
                        confirmation: kind,
                        token: Some(token),
                        changed_files,
                        ..
                    } = d
                {
                    steps.push(json!({"confirmationRequired": serde_json::to_value(kind).unwrap_or_default(), "changedFiles": changed_files}));
                    let k = match kind {
                        ConfirmationKind::RemoveDirtyWorktree => {
                            WorktreeConfirmationKind::RemoveDirtyWorktree
                        }
                        _ => WorktreeConfirmationKind::RemoveWorktree,
                    };
                    confirmation = Some(WorktreeRemoveConfirmation {
                        kind: k,
                        token: token.clone(),
                    });
                } else {
                    steps.push(json!("confirmation without token"));
                    break;
                }
            }
            Err(e) => {
                steps.push(json!(format!("error {:?}", e.code)));
                break;
            }
        }
    }
    out.insert("removeSteps".into(), json!(steps));
    out.insert(
        "folderGoneAfterRemove".into(),
        json!(!Path::new(&wt.path).exists()),
    );
    let mid = ctx.card(&id).await?;
    out.insert(
        "cardWhileRemoved".into(),
        json!({"resumable": mid.resumable, "restartable": mid.restartable}),
    );

    // Recreate at the same path, then resume (no prompt: no model call).
    let recreated = ctx
        .core()
        .worktree_create(WorktreeCreateRequest {
            card_id: id.clone(),
            directory_id: dir.id.clone(),
            recreate_branch: None,
        })
        .await
        .map_err(|e| format!("worktree_create (recreate): {e:?}"))?;
    out.insert(
        "recreatedSamePath".into(),
        json!(recreated.effective_path == wt.path),
    );
    let after = ctx.card(&id).await?;
    out.insert(
        "cardAfterRecreate".into(),
        json!({"resumable": after.resumable, "restartable": after.restartable}),
    );
    let resume = ctx.launch(&id, Some(None)).await;
    match resume {
        Ok((v, _)) => {
            out.insert("resumeLaunch".into(), v);
        }
        Err(e) => {
            out.insert("resumeLaunch".into(), json!(format!("error: {e}")));
        }
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    let st = ctx.card(&id).await?;
    out.insert("cardAfterResume".into(), json!({"state": state_name(st.status.state), "notices": st.notices.iter().map(notice_kind).collect::<Vec<_>>()}));
    out.insert(
        "sameCliSessionId".into(),
        json!(first_cli.is_some() && first_cli == ctx.cli_session_id(&id).await),
    );
    if st.status.state.is_live() {
        out.insert("exit2".into(), ctx.exit_session(&id).await);
    }
    out.insert("timeline".into(), ctx.timeline(&id));
    out.insert("emitLag".into(), ctx.emit_lag());
    Ok(Value::Object(out))
}

// ---- main --------------------------------------------------------------------------------

fn redact(s: &str, ctx_paths: &[String]) -> String {
    let mut out = s.to_owned();
    for p in ctx_paths {
        if !p.is_empty() && p != "/" {
            out = out.replace(p.as_str(), "<redacted-path>");
        }
    }
    out
}

#[tokio::main]
async fn main() {
    if std::env::var(GATE).as_deref() != Ok("1") {
        eprintln!(
            "real_cli_check: set {GATE}=1 to run. It drives the real claude CLI and spends subscription. Exiting."
        );
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let report_path = PathBuf::from(
        args.first()
            .expect("usage: <report.json> --work <dir> --stages a,b"),
    );
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let work = PathBuf::from(flag("--work").expect("--work <dir>"));
    let stages: Vec<String> = flag("--stages")
        .expect("--stages a,b")
        .split(',')
        .map(str::to_owned)
        .collect();
    std::fs::create_dir_all(work.join("tmp")).expect("work");
    let work = work.canonicalize().expect("canonical work dir");
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));

    let claude_dir = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .map(PathBuf::from)
        .find(|d| d.join("claude").is_file())
        .expect("claude not found on PATH");
    let debug_relay = find_bin("switchyard-relay");
    let release_relay = debug_relay
        .parent()
        .and_then(Path::parent)
        .map(|t| t.join("release/switchyard-relay"))
        .filter(|p| p.is_file());
    let relay = release_relay.clone().unwrap_or(debug_relay);

    let before_path = work.join("guard_before.json");
    if !before_path.exists() {
        std::fs::write(
            &before_path,
            serde_json::to_vec_pretty(&guard_snapshot(&home)).unwrap_or_default(),
        )
        .expect("snapshot");
    }
    let state: Map<String, Value> = std::fs::read(work.join("state.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut report: Map<String, Value> = std::fs::read(&report_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let version = Command::new(claude_dir.join("claude"))
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    report.insert("cliVersion".into(), json!(version));
    report.insert(
        "relayBinary".into(),
        json!(if release_relay.is_some() {
            "release"
        } else {
            "debug"
        }),
    );
    let stage_map = report.entry("stages").or_insert_with(|| json!({}));

    let mut ctx = Ctx {
        data: work.join("data"),
        work: work.clone(),
        home: home.clone(),
        relay: relay.clone(),
        claude_dir,
        sink: Arc::new(Sink::default()),
        core: None,
        state,
        cards: Vec::new(),
        fresh_dirs: flag("--fresh-dirs").and_then(|v| v.parse().ok()),
        chain_test: args.iter().any(|a| a == "--chain-test"),
        no_add_dirs: args.iter().any(|a| a == "--no-add-dirs"),
        trust_keys: flag("--trust-keys").unwrap_or_else(|| "enter".into()),
    };

    for stage in &stages {
        eprintln!("[{stage}] start");
        let started = now_ms();
        let result: StageResult = if stage == "relay" {
            let (r, w) = (relay.clone(), work.clone());
            tokio::task::spawn_blocking(move || bench_relay(&r, &w))
                .await
                .map_err(|e| format!("{e}"))
        } else if let Some(id) = stage.strip_prefix("analyze:") {
            Ok(find_transcript(&home, id)
                .map_or(json!("transcript not found"), |p| analyze_transcript(&p)))
        } else {
            match ctx.open_core().await {
                Err(e) => Err(e),
                Ok(()) => {
                    let r = match stage.as_str() {
                        "s0" => stage_s0(&mut ctx).await,
                        "s1" => stage_s1(&mut ctx).await,
                        "s2" => stage_s2(&mut ctx).await,
                        "s3" => stage_s3(&mut ctx).await,
                        "s4" => stage_s4(&mut ctx).await,
                        other => Err(format!("unknown stage {other}")),
                    };
                    ctx.close_core().await;
                    r
                }
            }
        };
        let entry = match result {
            Ok(v) => json!({"ok": true, "durationMs": now_ms() - started, "result": v}),
            Err(e) => json!({"ok": false, "durationMs": now_ms() - started, "error": e}),
        };
        eprintln!("[{stage}] done ok={}", entry["ok"]);
        stage_map[stage.as_str()] = entry;
        ctx.cards.clear();
    }

    let orphans: Vec<u32> = ps_lines()
        .into_iter()
        .filter(|(_, c)| c.contains(work.to_string_lossy().as_ref()) && c.contains("--settings"))
        .map(|(p, _)| p)
        .collect();
    report.insert("orphanClaudeProcesses".into(), json!(orphans));
    report.insert(
        "guard".into(),
        json!({
            "before": std::fs::read(&before_path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()),
            "after": guard_snapshot(&home),
        }),
    );
    let home_s = home.to_string_lossy().into_owned();
    let text = redact(
        &serde_json::to_string_pretty(&Value::Object(report)).unwrap_or_default(),
        &[home_s],
    );
    std::fs::write(&report_path, text).expect("write report");
    eprintln!("report written");
}
