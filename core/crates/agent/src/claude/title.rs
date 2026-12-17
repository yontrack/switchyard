//! The one-shot title run (`adapter.md` section 5.10): argv, environment and output cleaning.
//! Neither the text nor the argv is ever logged.

use std::ffi::OsString;
use std::time::Duration;

use crate::types::{AdapterError, AgentProbe, OneShotSpec, TitleRequest};

/// The system prompt of the title run. A fixed text, so its place in argv leaks nothing.
pub const TITLE_PROMPT: &str = "You write titles for task cards. Reply with one title for the task described in the user's message: at most 8 words, in the language of the message, plain text, no quotes, no trailing full stop, nothing else.";

/// How long the core waits for a title run.
pub const TITLE_TIMEOUT: Duration = Duration::from_secs(30);

/// A title is cut to this many Unicode scalar values.
pub const TITLE_MAX_CHARS: usize = 80;

pub(super) fn title_args() -> Vec<OsString> {
    [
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
        TITLE_PROMPT,
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

pub(super) fn build(
    req: &TitleRequest,
    probe: &AgentProbe,
) -> Option<Result<OneShotSpec, AdapterError>> {
    let program = probe.program.clone()?;
    let mut env = req.base_env.clone();
    if let Some(dir) = &req.claude_config_dir {
        env.retain(|(k, _)| k != "CLAUDE_CONFIG_DIR");
        env.push(("CLAUDE_CONFIG_DIR".into(), dir.as_os_str().to_owned()));
    }
    Some(Ok(OneShotSpec {
        program,
        args: title_args(),
        env,
        cwd: req.cwd.clone(),
        stdin: req.text.as_bytes().to_vec(),
        timeout: TITLE_TIMEOUT,
    }))
}

const QUOTE_PAIRS: [(char, char); 5] = [
    ('"', '"'),
    ('\'', '\''),
    ('\u{201c}', '\u{201d}'),
    ('\u{ab}', '\u{bb}'),
    ('`', '`'),
];

pub(super) fn parse(stdout: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stdout);
    // The first line that is not blank once control characters are gone.
    let line: String = text
        .split('\n')
        .map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>())
        .find(|l| !l.trim().is_empty())?;
    let mut s = line.trim();

    for (open, close) in QUOTE_PAIRS {
        if let Some(inner) = s
            .strip_prefix(open)
            .and_then(|r| r.strip_suffix(close))
            // `"` alone is not a pair.
            .filter(|_| s.chars().count() >= 2)
        {
            s = inner;
            break;
        }
    }
    s = s.trim();
    if s.starts_with('#') {
        s = s.trim_start_matches(['#', ' ']);
    }
    if s.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("title:")) {
        s = &s[6..];
    }
    s = s.trim();
    s = s.strip_suffix('.').unwrap_or(s);

    if s.is_empty() {
        return None;
    }
    if s.chars().count() > TITLE_MAX_CHARS {
        let mut cut: String = s.chars().take(TITLE_MAX_CHARS - 1).collect();
        cut.push('\u{2026}');
        return Some(cut);
    }
    Some(s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn t(s: &str) -> Option<String> {
        parse(s.as_bytes())
    }

    fn req(config: Option<&str>) -> TitleRequest {
        TitleRequest {
            text: "Fix the login bug \u{e9}".into(),
            cwd: PathBuf::from("/data/title-run"),
            base_env: vec![
                ("PATH".into(), "/usr/bin".into()),
                ("CLAUDE_CONFIG_DIR".into(), "/stale".into()),
            ],
            claude_config_dir: config.map(PathBuf::from),
        }
    }

    fn probe(program: Option<&str>) -> AgentProbe {
        AgentProbe {
            program: program.map(PathBuf::from),
            version: Some("2.1.332".into()),
            version_tested: false,
            tested_range: None,
        }
    }

    #[test]
    fn argv_is_exactly_the_contract() {
        let spec = build(&req(None), &probe(Some("/bin/claude")))
            .unwrap()
            .unwrap();
        let args: Vec<&str> = spec.args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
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
                TITLE_PROMPT,
            ]
        );
        assert_eq!(spec.program, PathBuf::from("/bin/claude"));
        assert_eq!(spec.cwd, PathBuf::from("/data/title-run"));
        assert_eq!(spec.timeout, Duration::from_secs(30));
        assert_eq!(spec.stdin, "Fix the login bug \u{e9}".as_bytes());
        // The text is on stdin only.
        assert!(!args.iter().any(|a| a.contains("login")));
    }

    #[test]
    fn env_is_base_plus_config_dir_only() {
        let spec = build(&req(None), &probe(Some("/bin/claude")))
            .unwrap()
            .unwrap();
        // No profile: base_env as given, nothing added.
        assert_eq!(spec.env, req(None).base_env);
        for k in ["SWITCHYARD_CARD_ID", "TERM", "COLORTERM"] {
            assert!(!spec.env.iter().any(|(n, _)| n == k));
        }
        let spec = build(&req(Some("/profiles/work")), &probe(Some("/bin/claude")))
            .unwrap()
            .unwrap();
        let dirs: Vec<_> = spec
            .env
            .iter()
            .filter(|(k, _)| k == "CLAUDE_CONFIG_DIR")
            .collect();
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0].1, OsString::from("/profiles/work"));
        assert!(spec.env.iter().any(|(k, v)| k == "PATH" && v == "/usr/bin"));
    }

    #[test]
    fn no_program_is_none() {
        assert!(build(&req(None), &probe(None)).is_none());
    }

    #[test]
    fn debug_hides_text_and_argv() {
        let spec = build(&req(None), &probe(Some("/bin/claude")))
            .unwrap()
            .unwrap();
        let d = format!("{spec:?} {:?}", req(None));
        assert!(!d.contains("login"));
        assert!(!d.contains("haiku"));
    }

    #[test]
    fn plain_title() {
        assert_eq!(
            t("Fix the login bug\n").as_deref(),
            Some("Fix the login bug")
        );
        assert_eq!(t("  Fix it  ").as_deref(), Some("Fix it"));
    }

    #[test]
    fn first_non_blank_line_only() {
        assert_eq!(t("\n \n\t\nFirst\nSecond\n").as_deref(), Some("First"));
        assert_eq!(t("\r\nFirst\r\nSecond").as_deref(), Some("First"));
    }

    #[test]
    fn quote_variants() {
        for q in [
            "\"Fix it\"",
            "'Fix it'",
            "\u{201c}Fix it\u{201d}",
            "\u{ab}Fix it\u{bb}",
            "`Fix it`",
        ] {
            assert_eq!(t(q).as_deref(), Some("Fix it"), "{q}");
        }
        // One pair only.
        assert_eq!(t("\"\"Fix it\"\"").as_deref(), Some("\"Fix it\""));
        // Mismatched or lone quotes stay.
        assert_eq!(t("\"Fix it").as_deref(), Some("\"Fix it"));
        assert_eq!(t("\"").as_deref(), Some("\""));
        assert_eq!(t("'Fix it\"").as_deref(), Some("'Fix it\""));
        // Inner quotes stay.
        assert_eq!(t("Fix \"it\" now").as_deref(), Some("Fix \"it\" now"));
        // An empty pair leaves nothing.
        assert_eq!(t("\"\""), None);
    }

    #[test]
    fn heading_marker() {
        assert_eq!(t("# Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("### Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("#Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("# # Fix it").as_deref(), Some("Fix it"));
        // A hash inside the title stays.
        assert_eq!(t("Fix issue #12").as_deref(), Some("Fix issue #12"));
        assert_eq!(t("#"), None);
    }

    #[test]
    fn title_prefix_any_case() {
        assert_eq!(t("Title: Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("TITLE:Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("title:   Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("\"Title: Fix it\"").as_deref(), Some("Fix it"));
        assert_eq!(t("# Title: Fix it").as_deref(), Some("Fix it"));
        assert_eq!(t("Titled works").as_deref(), Some("Titled works"));
        assert_eq!(t("Title:"), None);
        // A multi-byte char at the prefix boundary must not panic.
        assert_eq!(t("Titl\u{e9}: x").as_deref(), Some("Titl\u{e9}: x"));
    }

    #[test]
    fn one_trailing_dot() {
        assert_eq!(t("Fix it.").as_deref(), Some("Fix it"));
        assert_eq!(t("Fix it...").as_deref(), Some("Fix it.."));
        assert_eq!(t("\"Fix it.\"").as_deref(), Some("Fix it"));
        assert_eq!(t("."), None);
    }

    #[test]
    fn control_characters_are_removed() {
        assert_eq!(t("Fix\u{7} it\u{1b}[0m").as_deref(), Some("Fix it[0m"));
        assert_eq!(t("Fi\tx").as_deref(), Some("Fix"));
        assert_eq!(t("\u{7}\u{0}\nReal").as_deref(), Some("Real"));
        assert_eq!(t("\u{7}\u{0}"), None);
    }

    #[test]
    fn long_input_is_cut_to_80_scalars() {
        let exact: String = "a".repeat(80);
        assert_eq!(t(&exact).as_deref(), Some(exact.as_str()));
        let long: String = "b".repeat(200);
        let out = t(&long).unwrap();
        assert_eq!(out.chars().count(), 80);
        assert!(out.ends_with('\u{2026}'));
        assert_eq!(&out[..79], "b".repeat(79));
        // Multi-byte scalars count once.
        let wide: String = "\u{1f600}".repeat(81);
        let out = t(&wide).unwrap();
        assert_eq!(out.chars().count(), 80);
        assert!(out.ends_with('\u{2026}'));
    }

    #[test]
    fn empty_is_none() {
        assert_eq!(t(""), None);
        assert_eq!(t("   \n\t\n"), None);
        assert_eq!(parse(b""), None);
    }

    #[test]
    fn invalid_utf8_is_lossy() {
        assert_eq!(parse(b"Fix \xff it").as_deref(), Some("Fix \u{fffd} it"));
        assert_eq!(parse(b"\xff\xfe").as_deref(), Some("\u{fffd}\u{fffd}"));
    }
}
