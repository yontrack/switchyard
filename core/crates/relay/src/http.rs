//! A one-shot HTTP/1.1 POST over `std::net`, for the loopback endpoint only.
//!
//! Why not a client crate: the only peer is Switchyard's own server on 127.0.0.1, the relay
//! runs once per hook (start-up time counts), and a client crate would pull a TLS stack for
//! a plain-HTTP loopback call. The request is `Connection: close` with a `Content-Length`;
//! only the status line of the answer is read.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Why a POST failed. The texts name no URL, token or body.
#[derive(Debug, PartialEq, Eq)]
pub enum PostError {
    BadUrl,
    Connect,
    TimedOut,
    Io,
    BadResponse,
}

impl PostError {
    pub fn describe(&self) -> &'static str {
        match self {
            Self::BadUrl => "bad endpoint url",
            Self::Connect => "endpoint refused or unreachable",
            Self::TimedOut => "endpoint timed out",
            Self::Io => "i/o error talking to the endpoint",
            Self::BadResponse => "endpoint sent a malformed answer",
        }
    }
}

struct Target {
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str) -> Result<Target, PostError> {
    let rest = url.strip_prefix("http://").ok_or(PostError::BadUrl)?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    // Bracketed IPv6 literals are not needed: the server binds 127.0.0.1.
    let (host, port) = authority.rsplit_once(':').ok_or(PostError::BadUrl)?;
    let port = port.parse::<u16>().map_err(|_| PostError::BadUrl)?;
    if host.is_empty() || path.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err(PostError::BadUrl);
    }
    Ok(Target {
        host: host.to_owned(),
        port,
        path: path.to_owned(),
    })
}

fn remaining(deadline: Instant) -> Result<Duration, PostError> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(PostError::TimedOut)
    } else {
        Ok(left)
    }
}

fn map_io(e: &std::io::Error) -> PostError {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    match e.kind() {
        TimedOut | WouldBlock => PostError::TimedOut,
        _ => PostError::Io,
    }
}

/// POST `body` with the token header and return the HTTP status code. `total` bounds the
/// whole exchange: connect, write and read of the status line.
pub fn post(
    url: &str,
    token: &str,
    remote_control: bool,
    body: &[u8],
    total: Duration,
) -> Result<u16, PostError> {
    let deadline = Instant::now() + total;
    let target = parse_url(url)?;
    let addrs = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|_| PostError::BadUrl)?;

    let mut stream = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, remaining(deadline)?) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) if map_io(&e) == PostError::TimedOut => return Err(PostError::TimedOut),
            Err(_) => {}
        }
    }
    let mut stream = stream.ok_or(PostError::Connect)?;
    let _ = stream.set_nodelay(true);

    let mut request = request_head(&target, token, remote_control, body.len()).into_bytes();
    request.extend_from_slice(body);

    // Writes may block on a full socket buffer while the server is hung: bound each one.
    let mut sent = 0;
    while sent < request.len() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(|e| map_io(&e))?;
        match stream.write(&request[sent..]) {
            Ok(0) => return Err(PostError::Io),
            Ok(n) => sent += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(map_io(&e)),
        }
    }

    let mut head = Vec::with_capacity(64);
    let mut chunk = [0u8; 64];
    while !head.contains(&b'\n') && head.len() < 256 {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(|e| map_io(&e))?;
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => head.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(map_io(&e)),
        }
    }
    parse_status(&head).ok_or(PostError::BadResponse)
}

fn request_head(target: &Target, token: &str, remote_control: bool, len: usize) -> String {
    format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nX-Switchyard-Token: {}\r\n\
         X-Switchyard-Remote-Control: {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        target.path,
        target.host,
        target.port,
        token,
        u8::from(remote_control),
        len
    )
}

fn parse_status(head: &[u8]) -> Option<u16> {
    let line = head.split(|b| *b == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let mut parts = line.split_whitespace();
    if !parts.next()?.starts_with("HTTP/1.") {
        return None;
    }
    parts.next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls() {
        let t = parse_url("http://127.0.0.1:5555/v1/hook/card-1").unwrap();
        assert_eq!(
            (t.host.as_str(), t.port, t.path.as_str()),
            ("127.0.0.1", 5555, "/v1/hook/card-1")
        );
        assert_eq!(
            parse_url("https://127.0.0.1:1/").err(),
            Some(PostError::BadUrl)
        );
        assert_eq!(
            parse_url("http://127.0.0.1/x").err(),
            Some(PostError::BadUrl)
        );
        assert_eq!(
            parse_url("http://127.0.0.1:x/").err(),
            Some(PostError::BadUrl)
        );
        assert_eq!(parse_url("http://:80/").err(), Some(PostError::BadUrl));
        assert_eq!(parse_url("http://h:80/a b").err(), Some(PostError::BadUrl));
    }

    #[test]
    fn request_head_carries_the_remote_control_flag() {
        let t = parse_url("http://127.0.0.1:5555/v1/hook/c").unwrap();
        assert!(
            request_head(&t, "tok", true, 3).contains("\r\nX-Switchyard-Remote-Control: 1\r\n")
        );
        assert!(
            request_head(&t, "tok", false, 3).contains("\r\nX-Switchyard-Remote-Control: 0\r\n")
        );
    }

    #[test]
    fn parses_status_lines() {
        assert_eq!(parse_status(b"HTTP/1.1 204 No Content\r\n"), Some(204));
        assert_eq!(
            parse_status(b"HTTP/1.0 401 Unauthorized\r\nx: y"),
            Some(401)
        );
        assert_eq!(parse_status(b"garbage\r\n"), None);
        assert_eq!(parse_status(b""), None);
    }
}
