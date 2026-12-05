//! `switchyard-relay`: the hook relay binary (`docs/contracts/adapter.md` section 4).
//! Owner: adapter-engineer.
//!
//! ```text
//! switchyard-relay hook       --url <url> --token-file <path>
//! switchyard-relay statusline --url <url> --token-file <path> [--chain-file <path>]
//! ```
//!
//! Behaviour, fixed by the contract:
//! - `hook` reads stdin to EOF, POSTs it with `X-Switchyard-Token` (connect and total timeout
//!   1 s) and **always exits 0 with empty stdout**, so a hook never decides anything and never
//!   fails the CLI. On any failure it writes one line to stderr and still exits 0. Exit code 2
//!   would block the CLI's action, so the relay never uses it.
//! - `statusline` POSTs with a 500 ms timeout, ignoring errors, then runs the chained status
//!   line, if there is a chain file, and passes its stdout and exit code on; otherwise it
//!   prints nothing and exits 0.
//!
//! Never printed or logged: the token, the URL, the body, the chained command.

mod args;
mod chain;
mod http;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use args::Command;
use chain::{ChainRunner, PlatformRunner};

const HOOK_TIMEOUT: Duration = Duration::from_secs(1);
const STATUSLINE_TIMEOUT: Duration = Duration::from_millis(500);
/// Reading stdin may not outlast the CLI's own hook timeout of 3 s together with the POST.
const STDIN_TIMEOUT: Duration = Duration::from_millis(1500);

fn main() {
    let code = run(std::env::args().skip(1));
    std::process::exit(code);
}

fn run<I: IntoIterator<Item = String>>(argv: I) -> i32 {
    let command = match args::parse(argv) {
        Ok(c) => c,
        Err(e) => {
            warn(e.0);
            return 0;
        }
    };
    let stdin = read_stdin(STDIN_TIMEOUT);
    match command {
        Command::Hook { url, token_file } => {
            let Some(body) = stdin else {
                warn("could not read the hook payload");
                return 0;
            };
            if let Err(why) = deliver(&url, &token_file, &body, HOOK_TIMEOUT) {
                warn(why);
            }
            0
        }
        Command::StatusLine {
            url,
            token_file,
            chain_file,
        } => {
            let body = stdin.unwrap_or_default();
            // Errors are ignored: the status line must keep working without the endpoint.
            let _ = deliver(&url, &token_file, &body, STATUSLINE_TIMEOUT);
            let outcome = chain::run_chain(
                chain_file.as_deref(),
                &body,
                &PlatformRunner as &dyn ChainRunner,
            );
            if !outcome.stdout.is_empty() {
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(&outcome.stdout);
                let _ = out.flush();
            }
            outcome.exit_code
        }
    }
}

/// POST once. The error text is a fixed phrase: it never carries the token, URL or body.
fn deliver(
    url: &str,
    token_file: &Path,
    body: &[u8],
    timeout: Duration,
) -> Result<(), &'static str> {
    let token = std::fs::read_to_string(token_file).map_err(|_| "could not read the token file")?;
    let token = token.trim();
    // A token is lowercase hex. Anything with control characters could split the header.
    if token.is_empty() || token.bytes().any(|b| !(0x21..=0x7e).contains(&b)) {
        return Err("the token file is empty or malformed");
    }
    match http::post(url, token, remote_control_active(), body, timeout) {
        Ok(status) if (200..300).contains(&status) => Ok(()),
        Ok(_) => Err("endpoint refused the delivery"),
        Err(e) => Err(e.describe()),
    }
}

/// The CLI sets this to the Remote Control session ID while a connection is active
/// (`adapter.md` section 5.9). Only whether it is set and non-empty is used.
const BRIDGE_SESSION_VAR: &str = "CLAUDE_CODE_BRIDGE_SESSION_ID";

fn remote_control_active() -> bool {
    is_set_and_non_empty(std::env::var_os(BRIDGE_SESSION_VAR).as_deref())
}

fn is_set_and_non_empty(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty())
}

/// Stdin to EOF, or `None` after `limit` (a CLI that never closes the pipe must not hang us).
fn read_stdin(limit: Duration) -> Option<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let ok = std::io::stdin().lock().read_to_end(&mut buf).is_ok();
        let _ = tx.send(ok.then_some(buf));
    });
    rx.recv_timeout(limit).ok().flatten()
}

fn warn(message: &str) {
    let _ = writeln!(std::io::stderr(), "switchyard-relay: {message}");
}

#[cfg(test)]
mod tests {
    use super::is_set_and_non_empty;
    use std::ffi::OsStr;

    #[test]
    fn only_a_non_empty_value_counts_as_set() {
        assert!(is_set_and_non_empty(Some(OsStr::new("session_x"))));
        assert!(!is_set_and_non_empty(Some(OsStr::new(""))));
        assert!(!is_set_and_non_empty(None));
    }
}
