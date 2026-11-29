//! Shell quoting and the chained status line shell (`adapter.md` section 9, `shell`).

use std::ffi::OsString;

use crate::{PlatformError, Result};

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
