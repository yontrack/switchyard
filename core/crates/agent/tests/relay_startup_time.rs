//! Start-up time of the real `switchyard-relay` binary per hook, against the budget of
//! `adapter.md` section 4: median at most 30 ms, 95th percentile at most 100 ms.
//!
//! The figures depend on the machine. The test always runs the measurement and prints it
//! (`--nocapture`). It asserts only a loose bound (a hung relay), so a slow CI runner does
//! not fail the build; set `SWITCHYARD_ASSERT_RELAY_BUDGET=1` to assert the contract budget.

#![cfg(unix)]

mod rig;

use std::ffi::OsString;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use switchyard_agent::{RelayServer, TokenRegistry};
use switchyard_platform::process::run_inherit;

const WARMUP: usize = 5;
const RUNS: usize = 60;

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let rank = ((sorted.len() as f64) * p).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[test]
fn relay_start_up_time_per_hook() {
    let relay = rig::bin("switchyard-relay");
    let dir = std::env::temp_dir().join(format!("sy-relay-timing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let token = "ab".repeat(16);
    let token = token.as_str();
    let token_file = dir.join("token");
    std::fs::write(&token_file, token).unwrap();

    let registry = Arc::new(TokenRegistry::new());
    registry.register("card-t", "launch-t", token);
    let (tx, rx) = mpsc::channel::<Instant>();
    let server = RelayServer::start(
        Arc::clone(&registry),
        Arc::new(move |_| {
            let _ = tx.send(Instant::now());
        }),
        Arc::new(rig::now_ms),
    )
    .unwrap();

    // A realistic body: a PreToolUse payload is about 1 KB.
    let body = format!(
        r#"{{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{{"command":"{}"}}}}"#,
        "x".repeat(900)
    );
    let args: Vec<OsString> = [
        "hook",
        "--url",
        &format!("http://{}/v1/hook/card-t", server.local_addr()),
        "--token-file",
        token_file.to_str().unwrap(),
    ]
    .iter()
    .map(OsString::from)
    .collect();

    let mut to_receipt = Vec::new();
    let mut to_exit = Vec::new();
    for i in 0..WARMUP + RUNS {
        let started = Instant::now();
        let (exit, stdout) = run_inherit(&relay, &args, body.as_bytes(), Duration::from_secs(10))
            .expect("relay ran");
        let exited = started.elapsed();
        let received = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the server received the hook")
            .duration_since(started);
        assert_eq!(exit.code, Some(0));
        assert!(stdout.is_empty(), "a hook relay prints nothing");
        if i >= WARMUP {
            to_receipt.push(received);
            to_exit.push(exited);
        }
    }
    assert_eq!(
        server.counts_for("card-t").delivered,
        (WARMUP + RUNS) as u64
    );

    to_receipt.sort();
    to_exit.sort();
    let (m_r, p_r) = (percentile(&to_receipt, 0.5), percentile(&to_receipt, 0.95));
    let (m_e, p_e) = (percentile(&to_exit, 0.5), percentile(&to_exit, 0.95));
    eprintln!(
        "relay start-up over {RUNS} runs (after {WARMUP} warm-up), this machine only: \
         spawn to receipt at the endpoint: median {:.1} ms, p95 {:.1} ms, max {:.1} ms; \
         spawn to exit: median {:.1} ms, p95 {:.1} ms, max {:.1} ms (budget: median 30 ms, p95 100 ms)",
        ms(m_r),
        ms(p_r),
        ms(*to_receipt.last().unwrap()),
        ms(m_e),
        ms(p_e),
        ms(*to_exit.last().unwrap()),
    );

    assert!(p_e < Duration::from_secs(2), "the relay hung");
    if std::env::var_os("SWITCHYARD_ASSERT_RELAY_BUDGET").is_some() {
        assert!(m_r <= Duration::from_millis(30), "median over budget");
        assert!(p_r <= Duration::from_millis(100), "p95 over budget");
    }
}
