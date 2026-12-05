//! Test stand-in for `switchyard-relay hook|statusline ...` (adapter.md section 4): the same argv
//! contract, `argv[1]` is the subcommand, never `relay`.
//!
//! Appends one JSON line per invocation to `events.jsonl` next to the `--token-file`, then
//! exits 0 with no output (hooks) or prints `--print <text>` (status line).
//! Test-only flag: `--sleep-ms <n>` sleeps after logging, to exercise hook timeouts.

use std::io::{Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kind = args.first().cloned().unwrap_or_default();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let mut stdin = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut stdin);
    let body: serde_json::Value = serde_json::from_slice(&stdin)
        .unwrap_or_else(|_| serde_json::Value::String(String::from_utf8_lossy(&stdin).into()));
    if let Some(token_file) = flag("--token-file") {
        let log = std::path::Path::new(&token_file)
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .join("events.jsonl");
        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mut line = serde_json::to_vec(&serde_json::json!({
            "kind": kind, "atMs": at_ms, "url": flag("--url"),
            "chainFile": flag("--chain-file"), "body": body,
            "bridgeSessionId": std::env::var("CLAUDE_CODE_BRIDGE_SESSION_ID").ok()
        }))
        .unwrap_or_default();
        line.push(b'\n');
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
        {
            let _ = f.write_all(&line);
        }
    }
    if kind == "statusline"
        && let Some(t) = flag("--print")
    {
        println!("{t}");
    }
    if let Some(ms) = flag("--sleep-ms").and_then(|s| s.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}
