//! The hook endpoint and the per-launch token registry (`adapter.md` section 4).
//!
//! One HTTP/1.1 server per `AppCore`, bound to `127.0.0.1` on a port the OS picks. Routes:
//! `POST /v1/hook/{cardId}` and `POST /v1/statusline/{cardId}`. The header
//! `X-Switchyard-Token` must equal the token registered for the card's current launch,
//! compared in constant time. A wrong or stale token gets 401 without the body being read.
//! A good request is handed to the core through the [`DeliverySink`] and then answered 204.
//!
//! **Why hand-written on `std::net`:** the only client is our own relay, the surface is two
//! routes, and the maintained candidates are either frameworks (hyper, axum, an async runtime
//! the crate does not otherwise need) or `tiny_http`, whose last release is October 2022.
//! About 300 lines of a strict HTTP/1.1 subset, with every limit below, add no dependency.
//!
//! API (contracts README, erratum 18): [`RelayServer::start`] takes `(registry, sink, clock)`.
//! The sink is called on a server thread **before** the 204 is written, so the relay (which
//! waits for the answer) cannot send a card's next body before the sink has seen this one:
//! order per card holds. The server exposes [`RelayServer::local_addr`],
//! [`RelayServer::rejected_total`], [`RelayServer::counts_for`] and [`RelayServer::shutdown`].
//! The relay binary gives the user's chained status line command 5 s and exits 0 on bad
//! arguments after one line on stderr.
//!
//! Logged: route kind, card ID, status code, body length. Never the body or the token.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use switchyard_state::EpochMs;

use crate::types::DeliveryContext;
use crate::urlenc::percent_decode;

/// A hook body can hold a file (`PostToolUse` `tool_response`): 16 MiB.
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 64;
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Rejected requests are counted per card, but the map of cards is bounded.
const MAX_COUNTED_CARDS: usize = 1024;

/// Which route a body came in on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryKind {
    Hook,
    StatusLine,
}

/// `(cardId, launchId, kind, body, at)` of the contract.
#[derive(Clone, PartialEq, Eq)]
pub struct Delivery {
    pub card_id: String,
    pub launch_id: String,
    pub kind: DeliveryKind,
    pub body: Vec<u8>,
    pub at: EpochMs,
    /// What the relay said besides the body (`X-Switchyard-Remote-Control`).
    pub ctx: DeliveryContext,
}

// Written by hand: the body is a hook or status line payload (prompts, tool input, paths).
impl std::fmt::Debug for Delivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Delivery")
            .field("card_id", &self.card_id)
            .field("launch_id", &self.launch_id)
            .field("kind", &self.kind)
            .field("body_len", &self.body.len())
            .field("at", &self.at)
            .field("remote_control", &self.ctx.remote_control)
            .finish()
    }
}

/// Called on a server thread, before the 204 is written, so sequential posts of one card
/// reach the sink in the order the relay sent them. It must not block for long: the core
/// passes a channel sender.
pub type DeliverySink = Arc<dyn Fn(Delivery) + Send + Sync>;
/// The AppCore clock, for `Delivery::at`.
pub type ClockFn = Arc<dyn Fn() -> EpochMs + Send + Sync>;

struct Entry {
    launch_id: String,
    token: String,
}

/// The token of each card's current launch. One entry per card: registering a new launch
/// replaces the previous one, which makes every earlier token stale.
#[derive(Default)]
pub struct TokenRegistry {
    inner: Mutex<HashMap<String, Entry>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl TokenRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Before the spawn of `launch_id`.
    pub fn register(&self, card_id: &str, launch_id: &str, token: &str) {
        lock(&self.inner).insert(
            card_id.to_owned(),
            Entry {
                launch_id: launch_id.to_owned(),
                token: token.to_owned(),
            },
        );
    }

    /// After the exit of `launch_id`. A newer launch of the same card is left alone.
    pub fn unregister(&self, card_id: &str, launch_id: &str) {
        let mut map = lock(&self.inner);
        if map.get(card_id).is_some_and(|e| e.launch_id == launch_id) {
            map.remove(card_id);
        }
    }

    /// The launch ID if `presented` is the current token of `card_id`.
    pub fn verify(&self, card_id: &str, presented: &str) -> Option<String> {
        let map = lock(&self.inner);
        let entry = map.get(card_id)?;
        constant_time_eq(entry.token.as_bytes(), presented.as_bytes())
            .then(|| entry.launch_id.clone())
    }
}

/// Equal lengths, then every byte is looked at whatever the first difference.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Per-card counters, for the core's `delivery_counts_for_test`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardCounts {
    /// Requests answered 204 and handed to the sink.
    pub delivered: u64,
    /// Requests answered 401.
    pub rejected: u64,
}

struct Shared {
    registry: Arc<TokenRegistry>,
    sink: DeliverySink,
    clock: ClockFn,
    stop: AtomicBool,
    active: AtomicUsize,
    rejected_total: AtomicU64,
    per_card: Mutex<HashMap<String, CardCounts>>,
}

impl Shared {
    fn count(&self, card: &str, f: impl FnOnce(&mut CardCounts)) {
        let mut map = lock(&self.per_card);
        if let Some(c) = map.get_mut(card) {
            f(c);
        } else if map.len() < MAX_COUNTED_CARDS {
            f(map.entry(card.to_owned()).or_default());
        }
    }
}

/// The running server. Dropping it stops the accept loop.
pub struct RelayServer {
    addr: SocketAddr,
    shared: Arc<Shared>,
    accept: Option<JoinHandle<()>>,
}

impl RelayServer {
    /// Bind `127.0.0.1:0` and start accepting.
    pub fn start(
        registry: Arc<TokenRegistry>,
        sink: DeliverySink,
        clock: ClockFn,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            registry,
            sink,
            clock,
            stop: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            rejected_total: AtomicU64::new(0),
            per_card: Mutex::new(HashMap::new()),
        });
        let shared2 = Arc::clone(&shared);
        let accept = std::thread::Builder::new()
            .name("relay-accept".into())
            .spawn(move || accept_loop(listener, shared2))?;
        Ok(Self {
            addr,
            shared,
            accept: Some(accept),
        })
    }

    /// `127.0.0.1:<port>`.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Requests refused with 401 since the start (all cards).
    pub fn rejected_total(&self) -> u64 {
        self.shared.rejected_total.load(Ordering::Relaxed)
    }

    pub fn counts_for(&self, card_id: &str) -> CardCounts {
        lock(&self.shared.per_card)
            .get(card_id)
            .copied()
            .unwrap_or_default()
    }

    /// Stop accepting. Connections already being served finish.
    pub fn shutdown(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(500));
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
    }
}

impl Drop for RelayServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        if shared.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            shared.active.fetch_sub(1, Ordering::SeqCst);
            respond(&stream, 503, "Service Unavailable");
            continue;
        }
        let shared = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("relay-conn".into())
            .spawn({
                let shared = Arc::clone(&shared);
                move || {
                    handle(stream, &shared);
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                }
            });
        if spawned.is_err() {
            shared.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    }
}

fn respond(mut stream: &TcpStream, status: u16, reason: &str) {
    let head = if status == 204 {
        format!("HTTP/1.1 204 {reason}\r\nConnection: close\r\n\r\n")
    } else {
        format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    };
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.flush();
}

/// What the request head said.
struct Head {
    route: DeliveryKind,
    card_id: String,
    token: Option<String>,
    remote_control: Option<bool>,
    content_length: Option<usize>,
    has_transfer_encoding: bool,
}

enum HeadError {
    /// Answer with this status and close.
    Status(u16),
    /// The peer went away or timed out: no answer.
    Gone,
}

fn short(card: &str) -> String {
    card.chars().take(64).collect()
}

fn handle(mut stream: TcpStream, shared: &Shared) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_nodelay(true);

    let mut buf = Vec::with_capacity(4096);
    let head_end = match read_head(&mut stream, &mut buf) {
        Ok(n) => n,
        Err(HeadError::Status(s)) => return respond(&stream, s, reason(s)),
        Err(HeadError::Gone) => return,
    };
    let head = match parse_head(&buf[..head_end]) {
        Ok(h) => h,
        Err(s) => return respond(&stream, s, reason(s)),
    };
    let kind = match head.route {
        DeliveryKind::Hook => "hook",
        DeliveryKind::StatusLine => "statusline",
    };

    // Auth first, and without touching the body.
    let launch_id = head
        .token
        .as_deref()
        .and_then(|t| shared.registry.verify(&head.card_id, t));
    let Some(launch_id) = launch_id else {
        shared.rejected_total.fetch_add(1, Ordering::Relaxed);
        shared.count(&head.card_id, |c| c.rejected += 1);
        tracing::debug!(kind, card = %short(&head.card_id), status = 401, "relay request");
        respond(&stream, 401, "Unauthorized");
        drain_bounded(&mut stream);
        return;
    };

    if head.has_transfer_encoding {
        return respond(&stream, 400, "Bad Request");
    }
    let Some(len) = head.content_length else {
        return respond(&stream, 411, "Length Required");
    };
    if len > MAX_BODY_BYTES {
        tracing::debug!(kind, card = %short(&head.card_id), status = 413, len, "relay request");
        return respond(&stream, 413, "Payload Too Large");
    }

    // The part of the body that arrived with the head, then the rest.
    let mut body = Vec::with_capacity(len);
    let already = &buf[head_end..];
    body.extend_from_slice(&already[..already.len().min(len)]);
    let mut chunk = [0u8; 16 * 1024];
    while body.len() < len {
        match stream.read(&mut chunk) {
            Ok(0) => return respond(&stream, 400, "Bad Request"),
            Ok(n) => {
                let take = n.min(len - body.len());
                body.extend_from_slice(&chunk[..take]);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }

    tracing::debug!(
        kind,
        card = %short(&head.card_id),
        status = 204,
        len,
        remote_control = ?head.remote_control,
        "relay request"
    );
    shared.count(&head.card_id, |c| c.delivered += 1);
    (shared.sink)(Delivery {
        card_id: head.card_id,
        launch_id,
        kind: head.route,
        body,
        at: (shared.clock)(),
        ctx: DeliveryContext {
            remote_control: head.remote_control,
        },
    });
    respond(&stream, 204, "No Content");
}

/// After a 401: close our side, then swallow a bounded amount of what the peer already
/// sent, so closing does not reset the connection before the client reads the answer. The
/// bytes are neither parsed nor kept.
fn drain_bounded(stream: &mut TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut sink = [0u8; 4096];
    let mut total = 0usize;
    while total < 64 * 1024 {
        match stream.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(n) => total += n,
        }
    }
}

/// Read until the blank line that ends the head; returns the index just after it.
fn read_head(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<usize, HeadError> {
    let mut chunk = [0u8; 4096];
    // Where to start looking: a little before the old end, because the terminator may
    // straddle two reads.
    let mut from = 0;
    loop {
        if let Some(i) = buf[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(from + i + 4);
        }
        from = buf.len().saturating_sub(3);
        if buf.len() > MAX_HEAD_BYTES {
            return Err(HeadError::Status(431));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(HeadError::Gone),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(HeadError::Gone),
        }
    }
}

fn parse_head(head: &[u8]) -> Result<Head, u16> {
    let text = std::str::from_utf8(head).map_err(|_| 400u16)?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next().ok_or(400u16)?;
    let mut parts = request_line.split(' ');
    let (method, target, version) = (
        parts.next().ok_or(400u16)?,
        parts.next().ok_or(400u16)?,
        parts.next().ok_or(400u16)?,
    );
    if !version.starts_with("HTTP/1.") || parts.next().is_some() {
        return Err(400);
    }

    // Route: exactly /v1/hook/<id> or /v1/statusline/<id>, no query.
    let segments: Vec<&str> = target.split('/').collect();
    let (route, raw_id) = match segments.as_slice() {
        ["", "v1", "hook", id] => (DeliveryKind::Hook, *id),
        ["", "v1", "statusline", id] => (DeliveryKind::StatusLine, *id),
        _ => return Err(404),
    };
    if raw_id.is_empty() || raw_id.contains('?') {
        return Err(404);
    }
    let card_id = percent_decode(raw_id).ok_or(404u16)?;
    if method != "POST" {
        return Err(405);
    }

    let (mut token, mut remote_control, mut content_length, mut has_te) = (None, None, None, false);
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(400);
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("x-switchyard-token") {
            token = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("x-switchyard-remote-control") {
            // `1` or `0`; anything else is as good as absent.
            remote_control = match value {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            };
        } else if name.eq_ignore_ascii_case("content-length") {
            content_length = Some(value.parse::<usize>().map_err(|_| 400u16)?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            has_te = true;
        }
    }
    Ok(Head {
        route,
        card_id,
        token,
        remote_control,
        content_length,
        has_transfer_encoding: has_te,
    })
}

#[cfg(test)]
mod tests {
    use super::DeliveryContext;

    #[test]
    fn delivery_debug_never_shows_the_body() {
        let marker = format!("MARK-{}", uuid::Uuid::new_v4().simple());
        let delivery = super::Delivery {
            card_id: "c".into(),
            launch_id: "l".into(),
            kind: super::DeliveryKind::Hook,
            body: marker.clone().into_bytes(),
            at: 1,
            ctx: DeliveryContext::default(),
        };
        let text = format!("{delivery:?}");
        assert!(
            !text.contains(&marker) && !text.contains("77, 65"),
            "{text}"
        );
    }

    use super::*;

    #[test]
    fn constant_time_eq_compares_whole_strings() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn registry_replaces_per_card_and_unregisters_only_its_own_launch() {
        let r = TokenRegistry::new();
        r.register("c1", "l1", "tok1");
        assert_eq!(r.verify("c1", "tok1").as_deref(), Some("l1"));
        r.register("c1", "l2", "tok2");
        assert_eq!(r.verify("c1", "tok1"), None, "stale");
        assert_eq!(r.verify("c1", "tok2").as_deref(), Some("l2"));
        r.unregister("c1", "l1");
        assert_eq!(
            r.verify("c1", "tok2").as_deref(),
            Some("l2"),
            "newer launch kept"
        );
        r.unregister("c1", "l2");
        assert_eq!(r.verify("c1", "tok2"), None);
        assert_eq!(r.verify("other", "tok2"), None);
    }

    #[test]
    fn head_parsing() {
        let h = parse_head(
            b"POST /v1/hook/card%2D1 HTTP/1.1\r\nHost: x\r\nX-Switchyard-Token: t\r\nContent-Length: 5\r\n\r\n",
        )
        .ok()
        .unwrap();
        assert_eq!(h.card_id, "card-1");
        assert_eq!(h.route, DeliveryKind::Hook);
        assert_eq!(h.token.as_deref(), Some("t"));
        assert_eq!(h.content_length, Some(5));
        let s = |r: &[u8]| parse_head(r).err();
        assert_eq!(s(b"GET /v1/hook/c HTTP/1.1\r\n\r\n"), Some(405));
        assert_eq!(s(b"POST /v1/other/c HTTP/1.1\r\n\r\n"), Some(404));
        assert_eq!(s(b"POST /v1/hook/ HTTP/1.1\r\n\r\n"), Some(404));
        assert_eq!(s(b"POST /v1/hook/c/extra HTTP/1.1\r\n\r\n"), Some(404));
        assert_eq!(s(b"POST /v1/hook/c?x=1 HTTP/1.1\r\n\r\n"), Some(404));
        assert_eq!(s(b"POST /v1/hook/c HTTP/2\r\n\r\n"), Some(400));
        assert_eq!(
            s(b"POST /v1/hook/c HTTP/1.1\r\nbad header\r\n\r\n"),
            Some(400)
        );
        assert_eq!(
            s(b"POST /v1/hook/c HTTP/1.1\r\nContent-Length: x\r\n\r\n"),
            Some(400)
        );
        assert_eq!(s(b"\xff\xfe"), Some(400));
    }

    #[test]
    fn remote_control_header_parses_one_and_zero_only() {
        let with = |v: &str, name: &str| {
            let raw = format!("POST /v1/hook/c HTTP/1.1\r\n{name}: {v}\r\n\r\n");
            parse_head(raw.as_bytes()).ok().unwrap().remote_control
        };
        let n = "X-Switchyard-Remote-Control";
        assert_eq!(with("1", n), Some(true));
        assert_eq!(with("0", n), Some(false));
        assert_eq!(with(" 1 ", "x-switchyard-remote-control"), Some(true));
        for bad in ["", "2", "true", "yes", "01", "-1"] {
            assert_eq!(with(bad, n), None, "{bad:?}");
        }
        let none = parse_head(b"POST /v1/hook/c HTTP/1.1\r\n\r\n")
            .ok()
            .unwrap();
        assert_eq!(none.remote_control, None);
    }
}
