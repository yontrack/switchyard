//! Shell quoting and the chained status line shell (`adapter.md` section 9, `shell`).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process::ExitInfo;
use crate::pty::PtySession;
use crate::{PlatformError, Result};

// ---- the user's shell in a card's directory (`commands.md` section 4.20) ----------------

/// The program a card's shell runs when `SHELL` is unusable.
pub const FALLBACK_SHELL: &str = "/bin/zsh";

/// How long a closing shell has to hang up before its group is killed.
pub const SHELL_CLOSE_GRACE: Duration = Duration::from_secs(1);

/// The shell program: `SHELL` of `parent_env` when it is an absolute path to an executable
/// file, else `/bin/zsh`.
pub fn shell_program(parent_env: &[(OsString, OsString)]) -> PathBuf {
    parent_env
        .iter()
        .find(|(k, _)| k == "SHELL")
        .map(|(_, v)| PathBuf::from(v))
        .filter(|p| p.is_absolute() && is_executable_file(p))
        .unwrap_or_else(|| PathBuf::from(FALLBACK_SHELL))
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// The environment of a card's shell: `parent_env` without what Switchyard or Claude Code own
/// (`CLAUDECODE`, `CLAUDE_CODE_*`, `ANTHROPIC_*`, `CLAUDE_CONFIG_DIR`, `SWITCHYARD_*`), then
/// `PATH` set to `path`, `TERM`, `COLORTERM`, and `LANG=en_US.UTF-8` when `parent_env` has
/// neither `LANG` nor `LC_ALL`. Not an allowlist: the shell is the user's own terminal.
pub fn shell_env(parent_env: &[(OsString, OsString)], path: &OsStr) -> Vec<(OsString, OsString)> {
    const OWNED: [&str; 4] = ["PATH", "TERM", "COLORTERM", "CLAUDE_CONFIG_DIR"];
    let mut out: Vec<(OsString, OsString)> = Vec::new();
    for (key, value) in parent_env {
        let Some(name) = key.to_str() else { continue };
        if OWNED.contains(&name) || crate::env::is_denied(name) || out.iter().any(|(k, _)| k == key)
        {
            continue;
        }
        out.push((key.clone(), value.clone()));
    }
    let has = |name: &str| parent_env.iter().any(|(k, _)| k == name);
    out.push(("PATH".into(), path.to_owned()));
    out.push(("TERM".into(), "xterm-256color".into()));
    out.push(("COLORTERM".into(), "truecolor".into()));
    if !has("LANG") && !has("LC_ALL") {
        out.push(("LANG".into(), "en_US.UTF-8".into()));
    }
    out
}

/// Whether a command is running in the shell: the terminal's foreground process group is not
/// the shell's own. `false` when it cannot be read (the shell is gone).
pub fn is_busy(session: &PtySession) -> bool {
    match (session.foreground_process_group(), session.process_group()) {
        (Some(foreground), Some(own)) => foreground != own,
        _ => false,
    }
}

/// Closes the shell as a terminal window does: SIGHUP to its process group, SIGKILL to the
/// group after `grace` if it is still running. Returns the shell's exit.
pub fn close(session: &PtySession, grace: Duration) -> Result<ExitInfo> {
    crate::process::hangup(session, grace)
}

/// Quotes one argument for the command string of a status line (the CLI runs that string
/// through a shell).
///
/// Unix: single quotes, with each `'` written as `'\''`; the empty string is `''`.
/// Windows: see [`quote_windows`].
///
/// Design choice: `adapter.md` section 9 does not say which shell runs the status line
/// command on Windows, nor its quoting rules. This takes the conservative reading: `cmd /C`
/// (as `chain_command` does) and refuses what cannot be quoted safely there.
pub fn quote_for_shell(arg: &str) -> Result<String> {
    if cfg!(windows) {
        quote_windows(arg)
    } else {
        quote_posix(arg)
    }
}

/// POSIX `sh` quoting. A NUL byte cannot be in a command string.
pub fn quote_posix(arg: &str) -> Result<String> {
    if arg.contains('\0') {
        return Err(PlatformError::Unquotable("NUL byte"));
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('\'');
    for c in arg.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    Ok(out)
}

/// `cmd.exe` quoting: the argument in double quotes, `"` as `\"` and backslashes before a
/// quote (or before the closing quote) doubled, the `CommandLineToArgvW` rules. Inside
/// double quotes `cmd` takes `& | < > ^` literally, but expands `%VAR%` and treats a line
/// break as the end of the command, and a `"` can still end the quoted region for `cmd`, so
/// control characters, `%` and `"` are refused instead of guessed at.
pub fn quote_windows(arg: &str) -> Result<String> {
    if arg.chars().any(|c| c.is_control() || c == '%' || c == '"') {
        return Err(PlatformError::Unquotable(
            "control character, percent sign or double quote",
        ));
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            backslashes = 0;
        }
        out.push(c);
    }
    // Backslashes before the closing quote would escape it: double them.
    out.extend(std::iter::repeat_n('\\', backslashes));
    out.push('"');
    Ok(out)
}

/// The program and arguments that run `cmd` through the platform shell: `/bin/sh -c cmd` on
/// Unix, `cmd /C cmd` on Windows. Never fails; the `Result` is the contract's signature.
///
/// Windows callers must pass the single argument through `CommandExt::raw_arg`, not `arg`,
/// or `cmd` sees Rust's own quoting added to the string (U).
pub fn chain_command(cmd: &str) -> Result<(OsString, Vec<OsString>)> {
    if cfg!(windows) {
        Ok((OsString::from("cmd"), vec!["/C".into(), cmd.into()]))
    } else {
        Ok((OsString::from("/bin/sh"), vec!["-c".into(), cmd.into()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        items
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    #[test]
    fn the_shell_program_is_shell_when_absolute_and_executable() {
        let env = pairs(&[("SHELL", "/bin/sh")]);
        assert_eq!(shell_program(&env), PathBuf::from("/bin/sh"));
    }

    #[test]
    fn the_shell_program_falls_back_to_zsh() {
        assert_eq!(shell_program(&[]), PathBuf::from("/bin/zsh"));
        for bad in ["zsh", "", "/nonexistent/shell", "/tmp", "relative/sh"] {
            let env = pairs(&[("SHELL", bad)]);
            assert_eq!(shell_program(&env), PathBuf::from("/bin/zsh"), "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_that_is_not_executable_is_refused() {
        let dir = std::env::temp_dir().join(format!("sy-shell-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("not-exec");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        let env = pairs(&[("SHELL", file.to_str().unwrap())]);
        assert_eq!(shell_program(&env), PathBuf::from("/bin/zsh"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shell_env_removes_what_claude_and_switchyard_own() {
        let parent = pairs(&[
            ("HOME", "/h"),
            ("EDITOR", "vi"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_ENTRYPOINT", "cli"),
            ("ANTHROPIC_API_KEY", "k"),
            ("CLAUDE_CONFIG_DIR", "/c"),
            ("SWITCHYARD_DATA_DIR", "/d"),
            ("PATH", "/parent"),
            ("TERM", "dumb"),
            ("LANG", "fr_FR.UTF-8"),
        ]);
        let env = shell_env(&parent, OsStr::new("/login"));
        let get = |k: &str| {
            env.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.to_string_lossy().into_owned())
        };
        assert_eq!(get("HOME").as_deref(), Some("/h"));
        assert_eq!(get("EDITOR").as_deref(), Some("vi"));
        assert_eq!(get("PATH").as_deref(), Some("/login"));
        assert_eq!(get("TERM").as_deref(), Some("xterm-256color"));
        assert_eq!(get("COLORTERM").as_deref(), Some("truecolor"));
        assert_eq!(get("LANG").as_deref(), Some("fr_FR.UTF-8"));
        for gone in [
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "ANTHROPIC_API_KEY",
            "CLAUDE_CONFIG_DIR",
            "SWITCHYARD_DATA_DIR",
        ] {
            assert!(get(gone).is_none(), "{gone}");
        }
        // Each name once.
        assert_eq!(env.iter().filter(|(k, _)| k == "TERM").count(), 1);
        assert_eq!(env.iter().filter(|(k, _)| k == "PATH").count(), 1);
    }

    #[test]
    fn lang_defaults_only_without_lang_and_lc_all() {
        let lang = |p: &[(&str, &str)]| {
            shell_env(&pairs(p), OsStr::new("/p"))
                .iter()
                .any(|(k, v)| k == "LANG" && v == "en_US.UTF-8")
        };
        assert!(lang(&[("HOME", "/h")]));
        assert!(!lang(&[("LC_ALL", "C")]));
        assert!(!lang(&[("LANG", "C")]));
    }

    #[cfg(unix)]
    #[test]
    fn busy_detection_and_close_with_a_real_shell() {
        use crate::pty::{PtySize, PtySpawnSpec, spawn};
        let session = spawn(PtySpawnSpec {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-i".into()],
            env: vec![
                ("PS1".into(), "$ ".into()),
                ("PATH".into(), "/usr/bin:/bin".into()),
            ],
            cwd: std::env::temp_dir(),
            size: PtySize { cols: 80, rows: 24 },
        })
        .unwrap();
        // Drain the output so the shell never blocks on a full terminal.
        let mut reader = session.take_reader().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while std::io::Read::read(&mut reader, &mut buf).is_ok_and(|n| n > 0) {}
        });
        let wait_for = |want: bool| {
            for _ in 0..200 {
                if is_busy(&session) == want {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            false
        };
        assert!(wait_for(false), "an idle prompt is not busy");
        session.write_all(b"sleep 30\n").unwrap();
        assert!(wait_for(true), "a running command is busy");
        let exit = close(&session, Duration::from_secs(1)).unwrap();
        assert!(exit.code.is_some() || exit.signal.is_some());
        assert!(!is_busy(&session));
    }

    #[test]
    fn posix_quoting() {
        assert_eq!(quote_posix("").unwrap(), "''");
        assert_eq!(quote_posix("plain").unwrap(), "'plain'");
        assert_eq!(quote_posix("a b").unwrap(), "'a b'");
        assert_eq!(quote_posix("it's").unwrap(), r"'it'\''s'");
        assert_eq!(quote_posix("''").unwrap(), r"''\'''\'''");
        assert_eq!(
            quote_posix("$(rm -rf ~); `x` \"y\" \\z\n").unwrap(),
            "'$(rm -rf ~); `x` \"y\" \\z\n'"
        );
        assert!(quote_posix("a\0b").is_err());
    }

    #[test]
    fn windows_quoting() {
        assert_eq!(quote_windows("").unwrap(), "\"\"");
        assert_eq!(quote_windows("a b").unwrap(), "\"a b\"");
        assert_eq!(quote_windows("C:\\dir\\file").unwrap(), "\"C:\\dir\\file\"");
        assert_eq!(
            quote_windows("C:\\dir with space\\").unwrap(),
            "\"C:\\dir with space\\\\\""
        );
        assert_eq!(quote_windows("a&b|c<d>e^f").unwrap(), "\"a&b|c<d>e^f\"");
        for bad in ["50%", "a\"b", "a\nb", "a\rb", "a\0b"] {
            assert!(quote_windows(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn chain_command_per_platform() {
        let (program, args) = chain_command("echo hi").unwrap();
        if cfg!(windows) {
            assert_eq!(program, OsString::from("cmd"));
            assert_eq!(args, vec![OsString::from("/C"), OsString::from("echo hi")]);
        } else {
            assert_eq!(program, OsString::from("/bin/sh"));
            assert_eq!(args, vec![OsString::from("-c"), OsString::from("echo hi")]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn posix_quoting_round_trips_through_a_real_shell() {
        use crate::process::run_capture;
        use std::path::Path;
        use std::time::Duration;
        let nasty = [
            "plain",
            "with space",
            "it's \"quoted\"",
            "$HOME `id` $(id)",
            "back\\slash\\",
            "semi;colon && pipe | redirect > file",
            "glob * ? [a]",
            "new\nline",
            "",
            "unicode \u{e9}\u{1F600}",
        ];
        for arg in nasty {
            let cmd = format!("printf %s {}", quote_posix(arg).unwrap());
            let (program, args) = chain_command(&cmd).unwrap();
            let out = run_capture(
                Path::new(&program),
                &args,
                &[],
                None,
                Duration::from_secs(30),
            )
            .unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), arg, "arg {arg:?}");
        }
    }
}
