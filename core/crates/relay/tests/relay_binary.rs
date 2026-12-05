//! Drives the built `switchyard-relay` against loopback test servers.
//!
//! Synchronisation is by sockets and process exit only. The timing assertions are upper
//! bounds with a wide margin (a hung endpoint must not hold the CLI for more than a few
//! seconds), never a minimum wait.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Debug)]
struct Received {
    request_line: String,
    token: Option<String>,
    remote_control: Option<String>,
    body: Vec<u8>,
}

enum Mode {
    Answer(u16),
    Hang,
}

struct TestServer {
    port: u16,
    rx: Receiver<Received>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestServer {
    fn start(mode: Mode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let mode = Arc::new(Mutex::new(mode));
        let thread = std::thread::spawn(move || {
            let mut held: Vec<TcpStream> = Vec::new();
            // Blocking accept; `Drop` wakes it with a connection after setting `stop`.
            while let Ok((stream, _)) = listener.accept() {
                if stop2.load(Ordering::Relaxed) {
                    break;
                }
                match *mode.lock().unwrap() {
                    Mode::Hang => held.push(stream), // accepted, never answered
                    Mode::Answer(status) => serve(stream, status, &tx),
                }
            }
        });
        TestServer {
            port,
            rx,
            stop,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn serve(mut stream: TcpStream, status: u16, tx: &Sender<Received>) {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "client closed before the headers ended");
        data.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap().to_owned();
    let (mut token, mut remote_control, mut len) = (None, None, 0usize);
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            match k.to_ascii_lowercase().as_str() {
                "x-switchyard-token" => token = Some(v.trim().to_owned()),
                "x-switchyard-remote-control" => remote_control = Some(v.trim().to_owned()),
                "content-length" => len = v.trim().parse().unwrap(),
                _ => {}
            }
        }
    }
    while data.len() < head_end + len {
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "client closed before the body ended");
        data.extend_from_slice(&buf[..n]);
    }
    let body = data[head_end..head_end + len].to_vec();
    let reason = if status == 204 { "No Content" } else { "Other" };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = tx.send(Received {
        request_line,
        token,
        remote_control,
        body,
    });
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sy-relay-it-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn token_file(dir: &Path) -> PathBuf {
    let p = dir.join("token");
    std::fs::write(&p, format!("{TOKEN}\n")).unwrap();
    p
}

fn run_relay(args: &[String], stdin: &[u8]) -> (Output, Duration) {
    run_relay_with_bridge(args, stdin, None)
}

/// `bridge` is the value of `CLAUDE_CODE_BRIDGE_SESSION_ID` for the relay, or unset.
fn run_relay_with_bridge(
    args: &[String],
    stdin: &[u8],
    bridge: Option<&str>,
) -> (Output, Duration) {
    let started = Instant::now();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_switchyard-relay"));
    cmd.env_remove("CLAUDE_CODE_BRIDGE_SESSION_ID");
    if let Some(v) = bridge {
        cmd.env("CLAUDE_CODE_BRIDGE_SESSION_ID", v);
    }
    let mut child = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let payload = stdin.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = pipe.write_all(&payload);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (out, started.elapsed())
}

fn args(sub: &str, url: &str, token: &Path) -> Vec<String> {
    vec![
        sub.into(),
        "--url".into(),
        url.into(),
        "--token-file".into(),
        token.to_str().unwrap().into(),
    ]
}

fn stderr_lines(out: &Output) -> usize {
    String::from_utf8_lossy(&out.stderr).lines().count()
}

fn assert_no_secret_in_output(out: &Output, url: &str) {
    let all = [out.stdout.clone(), out.stderr.clone()].concat();
    let text = String::from_utf8_lossy(&all);
    assert!(!text.contains(TOKEN), "the token reached the output");
    assert!(!text.contains(url), "the url reached the output");
}

fn closed_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    port
}

#[test]
fn hook_posts_the_body_with_the_token_and_exits_silently() {
    let server = TestServer::start(Mode::Answer(204));
    let dir = scratch("hook-ok");
    let url = server.url("/v1/hook/card-1");
    let body = br#"{"hook_event_name":"Stop","session_id":"s"}"#;
    let (out, _) = run_relay(&args("hook", &url, &token_file(&dir)), body);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
    let got = server.rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(got.request_line, "POST /v1/hook/card-1 HTTP/1.1");
    assert_eq!(got.token.as_deref(), Some(TOKEN));
    assert_eq!(got.body, body);
}

#[test]
fn hook_delivers_a_large_body_intact() {
    let server = TestServer::start(Mode::Answer(204));
    let dir = scratch("hook-big");
    let body: Vec<u8> = (0..3_000_000u32).map(|i| b'a' + (i % 26) as u8).collect();
    let (out, _) = run_relay(
        &args("hook", &server.url("/v1/hook/c"), &token_file(&dir)),
        &body,
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    let got = server.rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(got.body.len(), body.len());
    assert!(got.body == body);
}

#[test]
fn hook_with_the_endpoint_down_exits_zero_with_one_stderr_line() {
    let dir = scratch("hook-down");
    let url = format!("http://127.0.0.1:{}/v1/hook/card-1", closed_port());
    let (out, took) = run_relay(&args("hook", &url, &token_file(&dir)), b"{}");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr_lines(&out), 1);
    assert_no_secret_in_output(&out, &url);
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

#[test]
fn hook_with_a_hung_endpoint_gives_up_within_its_budget() {
    let server = TestServer::start(Mode::Hang);
    let dir = scratch("hook-hung");
    let url = server.url("/v1/hook/card-1");
    let (out, took) = run_relay(&args("hook", &url, &token_file(&dir)), b"{}");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr_lines(&out), 1);
    assert_no_secret_in_output(&out, &url);
    // 1 s budget plus process start-up; the CLI's own hook timeout is 3 s.
    assert!(took < Duration::from_millis(2500), "took {took:?}");
}

#[test]
fn hook_refused_with_401_still_exits_zero() {
    let server = TestServer::start(Mode::Answer(401));
    let dir = scratch("hook-401");
    let url = server.url("/v1/hook/card-1");
    let (out, _) = run_relay(&args("hook", &url, &token_file(&dir)), b"{}");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr_lines(&out), 1);
    assert_no_secret_in_output(&out, &url);
    server.rx.recv_timeout(Duration::from_secs(10)).unwrap();
}

#[test]
fn hook_without_a_readable_token_file_posts_nothing() {
    let server = TestServer::start(Mode::Answer(204));
    let dir = scratch("hook-notoken");
    let (out, _) = run_relay(
        &args("hook", &server.url("/v1/hook/c"), &dir.join("absent")),
        b"{}",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stderr_lines(&out), 1);
    assert!(server.rx.try_recv().is_err());
    // A token with a control character must not reach a header.
    let bad = dir.join("bad");
    std::fs::write(&bad, "abc\r\nX-Evil: 1").unwrap();
    let (out, _) = run_relay(&args("hook", &server.url("/v1/hook/c"), &bad), b"{}");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stderr_lines(&out), 1);
    assert!(server.rx.try_recv().is_err());
}

#[test]
fn bad_arguments_exit_zero_with_one_stderr_line() {
    let (out, _) = run_relay(&["hook".into(), "--bogus".into(), "x".into()], b"");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr_lines(&out), 1);
    let (out, _) = run_relay(&[], b"");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn statusline_posts_and_prints_nothing_without_a_chain() {
    let server = TestServer::start(Mode::Answer(204));
    let dir = scratch("sl-ok");
    let body = br#"{"session_id":"s","model":{"id":"m"}}"#;
    let (out, _) = run_relay(
        &args(
            "statusline",
            &server.url("/v1/statusline/card-1"),
            &token_file(&dir),
        ),
        body,
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
    let got = server.rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(got.request_line, "POST /v1/statusline/card-1 HTTP/1.1");
    assert_eq!(got.token.as_deref(), Some(TOKEN));
    assert_eq!(got.body, body);
}

#[test]
fn statusline_ignores_a_down_or_hung_endpoint() {
    let dir = scratch("sl-bad");
    let url = format!("http://127.0.0.1:{}/v1/statusline/c", closed_port());
    let (out, took) = run_relay(&args("statusline", &url, &token_file(&dir)), b"{}");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty(), "status line errors are ignored");
    assert!(took < Duration::from_secs(5), "took {took:?}");

    let server = TestServer::start(Mode::Hang);
    let (out, took) = run_relay(
        &args(
            "statusline",
            &server.url("/v1/statusline/c"),
            &token_file(&dir),
        ),
        b"{}",
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    // 500 ms budget plus process start-up.
    assert!(took < Duration::from_millis(2000), "took {took:?}");
}

#[test]
fn statusline_with_an_unusable_chain_file_prints_nothing() {
    let server = TestServer::start(Mode::Answer(204));
    let dir = scratch("sl-chain-bad");
    let chain = dir.join("statusline-chain.json");
    std::fs::write(&chain, "not json").unwrap();
    let mut a = args(
        "statusline",
        &server.url("/v1/statusline/c"),
        &token_file(&dir),
    );
    a.extend(["--chain-file".into(), chain.to_str().unwrap().into()]);
    let (out, _) = run_relay(&a, b"{}");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
}

/// Runs the real `platform::shell::chain_command` and `platform::process::run_inherit`; the
/// command uses `cat` and `printf`, so the test is Unix only.
#[test]
#[cfg(unix)]
fn statusline_chains_to_the_users_command_and_passes_output_and_exit_code() {
    let server = TestServer::start(Mode::Answer(204));
    let dir = scratch("sl-chain");
    let chain = dir.join("statusline-chain.json");
    std::fs::write(
        &chain,
        r#"{"command":"cat >/dev/null; printf 'USER-STATUSLINE'; exit 4"}"#,
    )
    .unwrap();
    let mut a = args(
        "statusline",
        &server.url("/v1/statusline/c"),
        &token_file(&dir),
    );
    a.extend(["--chain-file".into(), chain.to_str().unwrap().into()]);
    let (out, _) = run_relay(&a, b"{\"session_id\":\"s\"}");
    assert_eq!(out.stdout, b"USER-STATUSLINE");
    assert_eq!(out.status.code(), Some(4));
    server.rx.recv_timeout(Duration::from_secs(10)).unwrap();
}

#[test]
fn both_modes_report_only_whether_the_bridge_variable_is_set() {
    let secret = "bridge-session-abc123";
    for (sub, path) in [("hook", "/v1/hook/c"), ("statusline", "/v1/statusline/c")] {
        for (bridge, want) in [(Some(secret), "1"), (Some(""), "0"), (None, "0")] {
            let server = TestServer::start(Mode::Answer(204));
            let dir = scratch(&format!("rc-{sub}-{want}-{}", bridge.map_or(9, str::len)));
            let url = server.url(path);
            let (out, _) =
                run_relay_with_bridge(&args(sub, &url, &token_file(&dir)), b"{}", bridge);
            assert_eq!(out.status.code(), Some(0));
            let got = server.rx.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(
                got.remote_control.as_deref(),
                Some(want),
                "{sub} {bridge:?}"
            );
            let all = [out.stdout, out.stderr, got.body].concat();
            assert!(!String::from_utf8_lossy(&all).contains(secret));
        }
    }
}
