//! Chaining to the user's own status line (`adapter.md` section 4 and 5.7).
//!
//! The chain file written by the adapter is `{"command": "<shell command>"}`. The relay runs
//! it through the platform shell with the same stdin and the inherited environment, and
//! passes its stdout and exit code on.

use std::path::{Path, PathBuf};
use std::time::Duration;

use switchyard_platform::{process, shell};

/// How long the user's status line may take. The CLI debounces status lines at 300 ms, so
/// a slow command only delays its own display.
pub const CHAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// The command of the chain file, or `None` if the file is missing, unreadable, not JSON, or
/// has no non-empty string `command`.
pub fn read_chain_command(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let command = value.get("command")?.as_str()?;
    (!command.trim().is_empty()).then(|| command.to_owned())
}

/// Runs the chained command. A seam for tests and for the platform stubs of round 1.
pub trait ChainRunner {
    /// `(exit code, stdout)`; `None` if the command could not be run.
    fn run(&self, command: &str, stdin: &[u8]) -> Option<(i32, Vec<u8>)>;
}

/// The production runner: `platform::shell::chain_command` then `platform::process::run_inherit`.
pub struct PlatformRunner;

impl ChainRunner for PlatformRunner {
    fn run(&self, command: &str, stdin: &[u8]) -> Option<(i32, Vec<u8>)> {
        let (program, args) = shell::chain_command(command).ok()?;
        let (exit, stdout) =
            process::run_inherit(&PathBuf::from(program), &args, stdin, CHAIN_TIMEOUT).ok()?;
        // A signalled or unclassified child counts as failure, like a shell would report it.
        Some((exit.code.unwrap_or(1), stdout))
    }
}

/// What the relay prints and exits with after posting a status line.
#[derive(Debug, PartialEq, Eq)]
pub struct ChainOutcome {
    pub stdout: Vec<u8>,
    pub exit_code: i32,
}

/// No chain file, or one that cannot be used or run: print nothing, exit 0.
pub fn run_chain(
    chain_file: Option<&Path>,
    stdin: &[u8],
    runner: &dyn ChainRunner,
) -> ChainOutcome {
    let nothing = ChainOutcome {
        stdout: Vec::new(),
        exit_code: 0,
    };
    let Some(command) = chain_file.and_then(read_chain_command) else {
        return nothing;
    };
    match runner.run(&command, stdin) {
        Some((exit_code, stdout)) => ChainOutcome { stdout, exit_code },
        None => nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake(RefCell<Vec<(String, Vec<u8>)>>, Option<(i32, Vec<u8>)>);
    impl ChainRunner for Fake {
        fn run(&self, command: &str, stdin: &[u8]) -> Option<(i32, Vec<u8>)> {
            self.0
                .borrow_mut()
                .push((command.to_owned(), stdin.to_vec()));
            self.1.clone()
        }
    }

    fn chain_file(dir: &Path, contents: &str) -> PathBuf {
        let p = dir.join("statusline-chain.json");
        std::fs::write(&p, contents).unwrap();
        p
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sy-relay-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn runs_the_command_with_the_same_stdin_and_passes_output_and_code_on() {
        let dir = tmp("chain-ok");
        let file = chain_file(&dir, r#"{"command":"echo hi"}"#);
        let fake = Fake(RefCell::default(), Some((3, b"line\n".to_vec())));
        let out = run_chain(Some(&file), b"{\"a\":1}", &fake);
        assert_eq!(
            out,
            ChainOutcome {
                stdout: b"line\n".to_vec(),
                exit_code: 3
            }
        );
        assert_eq!(
            fake.0.borrow().as_slice(),
            &[("echo hi".to_owned(), b"{\"a\":1}".to_vec())]
        );
    }

    #[test]
    fn missing_bad_or_empty_chain_files_print_nothing() {
        let dir = tmp("chain-bad");
        let fake = Fake(RefCell::default(), Some((9, b"x".to_vec())));
        for contents in [
            "",
            "not json",
            "{}",
            r#"{"command":""}"#,
            r#"{"command":1}"#,
        ] {
            let file = chain_file(&dir, contents);
            assert_eq!(
                run_chain(Some(&file), b"", &fake).exit_code,
                0,
                "{contents}"
            );
        }
        assert_eq!(run_chain(None, b"", &fake).stdout, Vec::<u8>::new());
        assert_eq!(
            run_chain(Some(&dir.join("absent.json")), b"", &fake).exit_code,
            0
        );
        assert!(fake.0.borrow().is_empty(), "nothing was run");
    }

    #[test]
    fn a_command_that_cannot_run_prints_nothing() {
        let dir = tmp("chain-fail");
        let file = chain_file(&dir, r#"{"command":"x"}"#);
        let fake = Fake(RefCell::default(), None);
        assert_eq!(
            run_chain(Some(&file), b"", &fake),
            ChainOutcome {
                stdout: vec![],
                exit_code: 0
            }
        );
    }
}
