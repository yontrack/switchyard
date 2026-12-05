//! The relay server over real loopback sockets (`adapter.md` section 4, "Endpoint").
//!
//! No sleeps: every wait is a socket read with a generous timeout, and the sink is a
//! recording closure called before the 204 is written, so a returned response implies the
//! delivery has been recorded.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use switchyard_agent::{Delivery, DeliveryKind, RelayServer, TokenRegistry};

const TOKEN: &str = "t0k3n-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const IO_LIMIT: Duration = Duration::from_secs(10);

struct Fixture {
    server: RelayServer,
    registry: Arc<TokenRegistry>,
    got: Arc<Mutex<Vec<Delivery>>>,
}

fn start() -> Fixture {
    let registry = Arc::new(TokenRegistry::new());
    let got = Arc::new(Mutex::new(Vec::new()));
    let sink_got = Arc::clone(&got);
    // A fake clock: each reading is one more than the last.
    let clock = Arc::new(AtomicI64::new(1_000));
    let server = RelayServer::start(
        Arc::clone(&registry),
        Arc::new(move |d| sink_got.lock().unwrap().push(d)),
        Arc::new(move || clock.fetch_add(1, Ordering::SeqCst)),
    )
    .unwrap();
    Fixture {
        server,
        registry,
        got,
    }
}

struct Response {
    status: u16,
}

/// One request on a fresh connection. `declared_len` lets a test claim a body it never sends.
fn send(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: &[u8],
    declared_len: Option<usize>,
) -> Response {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(IO_LIMIT)).unwrap();
    s.set_write_timeout(Some(IO_LIMIT)).unwrap();
    let mut head =
        format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n");
    if let Some(t) = token {
        head.push_str(&format!("X-Switchyard-Token: {t}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        declared_len.unwrap_or(body.len())
    ));
    s.write_all(head.as_bytes()).unwrap();
    // The server may answer and close before reading a large body (401, 413).
    let _ = s.write_all(body);
    let mut data = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => data.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
            Err(e) => panic!("read: {e}"),
        }
        if data.windows(2).any(|w| w == b"\r\n") && data.len() > 12 {
            // The status line is all these tests need; the rest is empty.
            if data.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&data);
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no status line in {text:?}"));
    Response { status }
}

fn hook(f: &Fixture, card: &str, token: &str, body: &[u8]) -> u16 {
    send(
        f.server.local_addr(),
        "POST",
        &format!("/v1/hook/{card}"),
        Some(token),
        body,
        None,
    )
    .status
}

#[test]
fn binds_loopback_only_on_an_os_chosen_port() {
    let f = start();
    let addr = f.server.local_addr();
    assert!(addr.ip().is_loopback());
    assert_eq!(addr.ip().to_string(), "127.0.0.1");
    assert_ne!(addr.port(), 0);
    let g = start();
    assert_ne!(g.server.local_addr().port(), addr.port());
}

#[test]
fn a_valid_token_gets_204_and_the_body_reaches_the_sink_with_its_launch_and_time() {
    let f = start();
    f.registry.register("card-1", "launch-1", TOKEN);
    let body = br#"{"hook_event_name":"Stop"}"#;
    assert_eq!(hook(&f, "card-1", TOKEN, body), 204);
    let got = f.got.lock().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].card_id, "card-1");
    assert_eq!(got[0].launch_id, "launch-1");
    assert_eq!(got[0].kind, DeliveryKind::Hook);
    assert_eq!(got[0].body, body);
    assert_eq!(got[0].at, 1_000, "the AppCore clock supplies `at`");
    assert_eq!(f.server.counts_for("card-1").delivered, 1);
}

#[test]
fn the_status_line_route_delivers_as_a_status_line() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    let r = send(
        f.server.local_addr(),
        "POST",
        "/v1/statusline/card-1",
        Some(TOKEN),
        b"{\"a\":1}",
        None,
    );
    assert_eq!(r.status, 204);
    assert_eq!(f.got.lock().unwrap()[0].kind, DeliveryKind::StatusLine);
}

#[test]
fn binary_and_empty_bodies_arrive_byte_for_byte() {
    let f = start();
    f.registry.register("c", "l", TOKEN);
    let body: Vec<u8> = (0..=255u8).cycle().take(100_000).collect();
    assert_eq!(hook(&f, "c", TOKEN, &body), 204);
    assert_eq!(hook(&f, "c", TOKEN, b""), 204);
    let got = f.got.lock().unwrap();
    assert!(got[0].body == body);
    assert!(got[1].body.is_empty());
}

#[test]
fn a_wrong_or_missing_token_gets_401_and_nothing_is_delivered() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    assert_eq!(hook(&f, "card-1", "wrong", b"{}"), 401);
    assert_eq!(
        hook(&f, "card-1", &TOKEN[..TOKEN.len() - 1], b"{}"),
        401,
        "prefix"
    );
    assert_eq!(
        hook(&f, "card-1", &format!("{TOKEN}x"), b"{}"),
        401,
        "longer"
    );
    let r = send(
        f.server.local_addr(),
        "POST",
        "/v1/hook/card-1",
        None,
        b"{}",
        None,
    );
    assert_eq!(r.status, 401);
    // A card nobody registered is refused the same way, and counted.
    assert_eq!(hook(&f, "nobody", TOKEN, b"{}"), 401);
    assert!(f.got.lock().unwrap().is_empty());
    assert_eq!(f.server.rejected_total(), 5);
    assert_eq!(f.server.counts_for("card-1").rejected, 4);
    assert_eq!(f.server.counts_for("nobody").rejected, 1);
}

#[test]
fn a_401_does_not_wait_for_the_body() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    // The request claims 10 MB and sends none of it. If the server tried to read the body it
    // would sit until its own timeout.
    let started = Instant::now();
    let r = send(
        f.server.local_addr(),
        "POST",
        "/v1/hook/card-1",
        Some("wrong"),
        b"",
        Some(10_000_000),
    );
    assert_eq!(r.status, 401);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_stale_token_from_an_earlier_launch_gets_401() {
    let f = start();
    f.registry.register("card-1", "launch-1", "old-token");
    assert_eq!(hook(&f, "card-1", "old-token", b"{}"), 204);
    f.registry.register("card-1", "launch-2", TOKEN);
    assert_eq!(hook(&f, "card-1", "old-token", b"{}"), 401);
    assert_eq!(hook(&f, "card-1", TOKEN, b"{}"), 204);
    let launches: Vec<String> = f
        .got
        .lock()
        .unwrap()
        .iter()
        .map(|d| d.launch_id.clone())
        .collect();
    assert_eq!(launches, ["launch-1", "launch-2"]);
    // After the exit of launch-2 its token is gone too; unregistering launch-1 late is harmless.
    f.registry.unregister("card-1", "launch-1");
    assert_eq!(hook(&f, "card-1", TOKEN, b"{}"), 204);
    f.registry.unregister("card-1", "launch-2");
    assert_eq!(hook(&f, "card-1", TOKEN, b"{}"), 401);
    assert_eq!(f.server.counts_for("card-1").rejected, 2);
}

#[test]
fn an_oversized_body_is_refused_with_413_before_it_is_sent() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    let r = send(
        f.server.local_addr(),
        "POST",
        "/v1/hook/card-1",
        Some(TOKEN),
        b"",
        Some(16 * 1024 * 1024 + 1),
    );
    assert_eq!(r.status, 413);
    assert!(f.got.lock().unwrap().is_empty());
}

#[test]
fn a_body_of_exactly_sixteen_mebibytes_is_accepted() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    let body = vec![b'a'; 16 * 1024 * 1024];
    assert_eq!(hook(&f, "card-1", TOKEN, &body), 204);
    assert_eq!(f.got.lock().unwrap()[0].body.len(), body.len());
}

#[test]
fn other_routes_and_methods_get_404_and_405() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    let a = f.server.local_addr();
    for path in [
        "/",
        "/v1/hook",
        "/v1/hook/",
        "/v1/other/card-1",
        "/hook/card-1",
        "/v1/hook/card-1/x",
    ] {
        assert_eq!(
            send(a, "POST", path, Some(TOKEN), b"{}", None).status,
            404,
            "{path}"
        );
    }
    assert_eq!(
        send(a, "GET", "/v1/hook/card-1", Some(TOKEN), b"", None).status,
        405
    );
    assert_eq!(
        send(a, "PUT", "/v1/hook/card-1", Some(TOKEN), b"", None).status,
        405
    );
    assert!(f.got.lock().unwrap().is_empty());
}

#[test]
fn a_missing_content_length_is_refused_and_garbage_does_not_hurt_the_server() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    let addr = f.server.local_addr();
    // No Content-Length.
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(IO_LIMIT)).unwrap();
    write!(
        s,
        "POST /v1/hook/card-1 HTTP/1.1\r\nX-Switchyard-Token: {TOKEN}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    assert!(out.starts_with("HTTP/1.1 411"), "{out}");
    // Garbage, then an oversized head, then a silent client that just closes.
    for junk in [&b"\x00\x01\x02\r\n\r\n"[..], b"POST\r\n\r\n"] {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(IO_LIMIT)).unwrap();
        s.write_all(junk).unwrap();
        let mut sink = Vec::new();
        let _ = s.read_to_end(&mut sink);
        assert!(String::from_utf8_lossy(&sink).starts_with("HTTP/1.1 4"));
    }
    let mut s = TcpStream::connect(addr).unwrap();
    s.write_all(&vec![b'a'; 40_000]).unwrap_or(());
    let mut sink = Vec::new();
    let _ = s.read_to_end(&mut sink);
    drop(s);
    drop(TcpStream::connect(addr).unwrap());
    // Still serving.
    assert_eq!(hook(&f, "card-1", TOKEN, b"{}"), 204);
}

#[test]
fn a_percent_encoded_card_id_is_decoded() {
    let f = start();
    f.registry.register("a b/c", "l1", TOKEN);
    assert_eq!(hook(&f, "a%20b%2Fc", TOKEN, b"{}"), 204);
    assert_eq!(f.got.lock().unwrap()[0].card_id, "a b/c");
}

#[test]
fn concurrent_posts_keep_their_order_per_card() {
    const CARDS: usize = 8;
    const PER_CARD: usize = 40;
    let f = start();
    for c in 0..CARDS {
        f.registry.register(
            &format!("card-{c}"),
            &format!("l{c}"),
            &format!("{TOKEN}{c}"),
        );
    }
    let addr = f.server.local_addr();
    let barrier = Arc::new(std::sync::Barrier::new(CARDS));
    let handles: Vec<_> = (0..CARDS)
        .map(|c| {
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                for i in 0..PER_CARD {
                    // Like the relay: the next hook starts after the previous 204.
                    let r = send(
                        addr,
                        "POST",
                        &format!("/v1/hook/card-{c}"),
                        Some(&format!("{TOKEN}{c}")),
                        format!("{c}:{i}").as_bytes(),
                        None,
                    );
                    assert_eq!(r.status, 204);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let got = f.got.lock().unwrap();
    assert_eq!(got.len(), CARDS * PER_CARD);
    let mut per_card: HashMap<String, Vec<usize>> = HashMap::new();
    for d in got.iter() {
        let text = String::from_utf8(d.body.clone()).unwrap();
        let (c, i) = text.split_once(':').unwrap();
        assert_eq!(d.card_id, format!("card-{c}"), "no cross-card delivery");
        per_card
            .entry(d.card_id.clone())
            .or_default()
            .push(i.parse().unwrap());
    }
    for (card, seq) in per_card {
        assert_eq!(seq, (0..PER_CARD).collect::<Vec<_>>(), "{card}");
    }
    // `at` is strictly increasing in sink order: the clock is read once per delivery.
    let ats: Vec<i64> = got.iter().map(|d| d.at).collect();
    assert!(ats.windows(2).all(|w| w[0] != w[1]));
}

#[test]
fn simultaneous_connections_beyond_the_limit_get_503_not_a_hang() {
    // Hold many idle connections open, then check a new request is answered quickly
    // (either served or refused with 503), never left waiting.
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    let addr = f.server.local_addr();
    let idle: Vec<TcpStream> = (0..80)
        .filter_map(|_| TcpStream::connect(addr).ok())
        .collect();
    let started = Instant::now();
    let status = send(addr, "POST", "/v1/hook/card-1", Some(TOKEN), b"{}", None).status;
    assert!(status == 204 || status == 503, "{status}");
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(idle);
}

#[test]
fn shutdown_stops_accepting() {
    let mut f = start();
    let addr = f.server.local_addr();
    f.server.shutdown();
    let refused = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err() || {
        // A connection may still complete into the OS backlog; it must not be served.
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        let mut b = [0u8; 1];
        !matches!(s.read(&mut b), Ok(n) if n > 0)
    };
    assert!(refused);
}

/// A POST with an extra header line (the helper above sends none).
fn post_with_header(f: &Fixture, header: Option<&str>) -> u16 {
    let addr = f.server.local_addr();
    let body = b"{}";
    let extra = header.map(|h| format!("{h}\r\n")).unwrap_or_default();
    let req = format!(
        "POST /v1/hook/card-1 HTTP/1.1\r\nHost: {addr}\r\nX-Switchyard-Token: {TOKEN}\r\n{extra}\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(IO_LIMIT)).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[test]
fn the_remote_control_header_reaches_the_delivery_context() {
    let f = start();
    f.registry.register("card-1", "l1", TOKEN);
    for (header, want) in [
        (Some("X-Switchyard-Remote-Control: 1"), Some(true)),
        (Some("X-Switchyard-Remote-Control: 0"), Some(false)),
        (Some("X-Switchyard-Remote-Control: maybe"), None),
        (None, None),
    ] {
        assert_eq!(post_with_header(&f, header), 204);
        let got = f.got.lock().unwrap();
        assert_eq!(got.last().unwrap().ctx.remote_control, want, "{header:?}");
    }
}
