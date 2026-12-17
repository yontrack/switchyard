//! Argv parsing for the fake CLI (`docs/contracts/adapter.md` section 5.3).
//! Unknown flags are rejected so that drift in the adapter's argv is caught.

pub const PERMISSION_MODES: &[&str] = &[
    "default",
    "acceptEdits",
    "auto",
    "bypassPermissions",
    "dontAsk",
    "plan",
];

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Launch {
    pub version: bool,
    pub generic: bool,
    pub scenario: Option<String>,
    pub settings: Option<String>,
    pub session_id: Option<String>,
    pub resume: Option<String>,
    pub model: Option<String>,
    pub permission_mode: Option<String>,
    /// `--append-system-prompt-file <path>` (issue #10).
    pub append_system_prompt_file: Option<String>,
    pub add_dirs: Vec<String>,
    pub name: Option<String>,
    /// `--remote-control=<name>`: Remote Control requested at launch (adapter.md section 5.3).
    pub remote_control: Option<String>,
    pub prompt: Option<String>,
}

/// Flags of the one-shot title run (`adapter.md` section 5.10) that take a value.
const PRINT_VALUE_FLAGS: &[&str] = &["--model", "--output-format", "--tools", "--system-prompt"];
/// Flags of the title run that take no value.
const PRINT_BOOL_FLAGS: &[&str] = &[
    "--strict-mcp-config",
    "--disable-slash-commands",
    "--no-session-persistence",
];

/// Flags of a session launch (`parse`) that take exactly one value.
const SESSION_VALUE_FLAGS: &[&str] = &[
    "--scenario",
    "--settings",
    "--session-id",
    "--resume",
    "-r",
    "--model",
    "--permission-mode",
    "--append-system-prompt-file",
    "-n",
    "--name",
];

/// Is this a print-mode run: `-p` as a flag, not as the value of a flag that takes one, not
/// after `--` (the prompt), and not among the directories of `--add-dir`?
pub fn is_print(args: &[String]) -> bool {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            return false;
        }
        if a == "-p" {
            return true;
        }
        if PRINT_VALUE_FLAGS.contains(&a) || SESSION_VALUE_FLAGS.contains(&a) {
            i += 1;
        }
        i += 1;
    }
    false
}

/// Strict parsing of a print-mode argv: exactly the flags of `adapter.md` section 5.10.
pub fn parse_print(args: &[String]) -> Result<(), String> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-p" || PRINT_BOOL_FLAGS.contains(&a) {
            // no value
        } else if PRINT_VALUE_FLAGS.contains(&a) {
            i += 1;
            if i >= args.len() {
                return Err(format!("option {a} needs a value"));
            }
        } else if a.starts_with('-') {
            return Err(format!("unknown option `{a}` in print mode"));
        } else {
            return Err("print mode takes its input on standard input, not as an argument".into());
        }
        i += 1;
    }
    Ok(())
}

pub fn parse(args: &[String]) -> Result<Launch, String> {
    let mut l = Launch::default();
    let mut i = 0;
    let mut options_ended = false;
    let value = |i: &mut usize, flag: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i)
            .cloned()
            .ok_or_else(|| format!("option {flag} needs a value"))
    };
    while i < args.len() {
        let a = args[i].as_str();
        if options_ended || !a.starts_with('-') || a == "-" {
            if l.prompt.is_some() {
                return Err(format!("unexpected extra argument `{a}`"));
            }
            l.prompt = Some(a.to_string());
        } else {
            match a {
                "--" => options_ended = true,
                "--version" | "-v" => l.version = true,
                "--generic" => l.generic = true,
                "--scenario" => l.scenario = Some(value(&mut i, a)?),
                "--settings" => l.settings = Some(value(&mut i, a)?),
                "--session-id" => l.session_id = Some(value(&mut i, a)?),
                "--resume" | "-r" => l.resume = Some(value(&mut i, a)?),
                "--model" => l.model = Some(value(&mut i, a)?),
                "--permission-mode" => {
                    let m = value(&mut i, a)?;
                    if !PERMISSION_MODES.contains(&m.as_str()) {
                        return Err(format!("invalid --permission-mode `{m}`"));
                    }
                    l.permission_mode = Some(m);
                }
                "--append-system-prompt-file" => {
                    l.append_system_prompt_file = Some(value(&mut i, a)?)
                }
                "--add-dir" => {
                    // Variadic, like the real CLI: takes values until the next flag.
                    let mut n = 0;
                    while let Some(next) = args.get(i + 1) {
                        if next.starts_with('-') {
                            break;
                        }
                        l.add_dirs.push(next.clone());
                        i += 1;
                        n += 1;
                    }
                    if n == 0 {
                        return Err("option --add-dir needs at least one directory".into());
                    }
                }
                "-n" | "--name" => l.name = Some(value(&mut i, a)?),
                "--remote-control" => {
                    return Err(
                        "--remote-control needs the `=<name>` form (the adapter always passes it)"
                            .into(),
                    );
                }
                other if other.starts_with("--remote-control=") => {
                    let n = &other["--remote-control=".len()..];
                    if n.is_empty() {
                        return Err("--remote-control= needs a name".into());
                    }
                    l.remote_control = Some(n.to_string());
                }
                other => return Err(format!("unknown option `{other}`")),
            }
        }
        i += 1;
    }
    if l.session_id.is_some() && l.resume.is_some() {
        return Err("--session-id and --resume cannot be combined".into());
    }
    if l.scenario.is_some() && !l.generic {
        return Err("--scenario is only valid with --generic".into());
    }
    if l.generic && l.scenario.is_none() && !l.version {
        return Err("--generic needs --scenario <name>".into());
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &[&str]) -> Result<Launch, String> {
        parse(&s.iter().map(|x| x.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn adapter_argv() {
        let l = p(&[
            "--settings",
            "/r/settings.json",
            "--session-id",
            "abc",
            "--model",
            "m",
            "--permission-mode",
            "acceptEdits",
            "--append-system-prompt-file",
            "/r/instructions.md",
            "--add-dir",
            "/a",
            "/b",
            "-n",
            "Switchyard: t",
            "--",
            "-dash prompt",
        ])
        .unwrap();
        assert_eq!(l.add_dirs, ["/a", "/b"]);
        assert_eq!(
            l.append_system_prompt_file.as_deref(),
            Some("/r/instructions.md")
        );
        assert_eq!(l.prompt.as_deref(), Some("-dash prompt"));
        assert_eq!(l.name.as_deref(), Some("Switchyard: t"));
    }

    #[test]
    fn remote_control_equals_form() {
        let l = p(&[
            "--remote-control=Fix bug \u{b7} 1a2b3c4d",
            "--session-id",
            "abc",
        ])
        .unwrap();
        assert_eq!(l.remote_control.as_deref(), Some("Fix bug \u{b7} 1a2b3c4d"));
        assert_eq!(p(&["--session-id", "abc"]).unwrap().remote_control, None);
    }

    #[test]
    fn remote_control_bare_or_empty_is_rejected() {
        assert!(p(&["--remote-control"]).is_err());
        assert!(p(&["--remote-control", "name"]).is_err());
        assert!(p(&["--remote-control="]).is_err());
    }

    #[test]
    fn print_mode_argv() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let ok = a(&[
            "-p",
            "--model",
            "haiku",
            "--output-format",
            "text",
            "--tools",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--system-prompt",
            "-p",
        ]);
        assert!(is_print(&ok));
        assert!(parse_print(&ok).is_ok());
        // `-p` as a value does not make a print run.
        assert!(!is_print(&a(&["--model", "-p"])));
        assert!(!is_print(&a(&["-n", "-p"])));
        assert!(!is_print(&a(&["--session-id", "abc", "--", "-p"])));
        assert!(!is_print(&a(&["--", "-p"])));
        assert!(is_print(&a(&["--model", "m", "-p"])));
        assert!(parse_print(&a(&["-p", "--bogus"])).is_err());
        assert!(parse_print(&a(&["-p", "--session-id", "x"])).is_err());
        assert!(parse_print(&a(&["-p", "hello"])).is_err());
        assert!(parse_print(&a(&["-p", "--model"])).is_err());
    }

    #[test]
    fn rejects_drift() {
        assert!(p(&["--bogus"]).is_err());
        assert!(p(&["--permission-mode", "yolo"]).is_err());
        assert!(p(&["--append-system-prompt-file"]).is_err());
        assert!(p(&["--append-system-prompt", "inline text"]).is_err());
        assert!(p(&["--resume", "a", "--session-id", "b"]).is_err());
        assert!(p(&["one", "two"]).is_err());
        assert!(p(&["--scenario", "x"]).is_err());
    }
}
