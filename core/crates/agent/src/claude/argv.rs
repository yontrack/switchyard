//! The launch argument vector (`adapter.md` section 5.3). The order is fixed:
//!
//! ```text
//! --settings <file>  (--session-id <uuid> | --resume <uuid>)  [--model <m>]
//! [--permission-mode <mode>]  [--append-system-prompt-file <file>]  [--remote-control=<name>]
//! [--add-dir <d1> <d2> ...]  -n <name>  [--] [<prompt>]
//! ```
//!
//! The argument vector is never logged: it carries the prompt (spike section 1).

use std::ffi::OsString;
use std::path::Path;

use switchyard_model::PermissionMode;
use uuid::Uuid;

use super::hooks::permission_mode_arg;

/// The card title is cut to this many characters in `-n`.
pub const NAME_TITLE_CHARS: usize = 60;
const NAME_PREFIX: &str = "Switchyard: ";

pub struct ArgvInput<'a> {
    pub settings_file: &'a Path,
    pub session_id: Uuid,
    pub resume: bool,
    pub model: Option<&'a str>,
    pub permission_mode: Option<PermissionMode>,
    /// The per-launch instructions file (`commands.md` section 4.15); `None`: no flag.
    pub instructions_file: Option<&'a Path>,
    /// `Some` iff the card's Remote Control switch is on (`adapter.md` section 5.9).
    pub remote_control_name: Option<&'a str>,
    pub add_dirs: &'a [std::path::PathBuf],
    pub card_title: &'a str,
    pub prompt: Option<&'a str>,
}

/// `-n` value: `Switchyard: ` and the title cut to 60 characters (characters, not bytes).
pub fn session_name(card_title: &str) -> String {
    let title: String = card_title
        .chars()
        .take(NAME_TITLE_CHARS)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("{NAME_PREFIX}{title}")
}

/// Control characters (a newline, Enter, an escape) become spaces: the name is one line.
pub(crate) fn single_line(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub fn build_args(a: &ArgvInput) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    args.push("--settings".into());
    args.push(a.settings_file.as_os_str().to_owned());
    args.push(if a.resume { "--resume" } else { "--session-id" }.into());
    args.push(a.session_id.hyphenated().to_string().into());
    if let Some(model) = a.model.filter(|m| !m.is_empty()) {
        args.push("--model".into());
        args.push(model.into());
    }
    if let Some(mode) = a.permission_mode {
        args.push("--permission-mode".into());
        args.push(permission_mode_arg(mode).into());
    }
    if let Some(file) = a.instructions_file {
        // The file, never the text: an inline value would show in `ps`. `--system-prompt` and
        // its file form would replace the CLI's own prompt; this one appends to it.
        args.push("--append-system-prompt-file".into());
        args.push(file.as_os_str().to_owned());
    }
    if let Some(name) = a.remote_control_name {
        // Always the `=` form: the flag's value is optional, so a separate argument could be
        // taken for the prompt, and a title starting with `-` for a flag (section 5.3).
        args.push(format!("--remote-control={}", single_line(name)).into());
    }
    if !a.add_dirs.is_empty() {
        // One flag, all directories: the option is variadic, so `-n` below ends it.
        args.push("--add-dir".into());
        args.extend(a.add_dirs.iter().map(|d| d.as_os_str().to_owned()));
    }
    args.push("-n".into());
    args.push(session_name(a.card_title).into());
    if let Some(prompt) = a.prompt.filter(|p| !p.trim().is_empty()) {
        // `--` before a prompt that starts with `-`: verified with the real CLI (contract errata 41).
        if prompt.starts_with('-') {
            args.push("--".into());
        }
        args.push(prompt.into());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn s(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn base<'a>(dirs: &'a [PathBuf]) -> ArgvInput<'a> {
        ArgvInput {
            settings_file: Path::new("/run/l1/settings.json"),
            session_id: Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap(),
            resume: false,
            model: None,
            permission_mode: None,
            instructions_file: None,
            remote_control_name: None,
            add_dirs: dirs,
            card_title: "Fix the bug",
            prompt: None,
        }
    }

    #[test]
    fn minimal_fresh_launch() {
        let args = build_args(&base(&[]));
        assert_eq!(
            s(&args),
            [
                "--settings",
                "/run/l1/settings.json",
                "--session-id",
                "11111111-2222-4333-8444-555555555555",
                "-n",
                "Switchyard: Fix the bug"
            ]
        );
    }

    #[test]
    fn full_launch_keeps_the_contract_order() {
        let dirs = [PathBuf::from("/a"), PathBuf::from("/b c")];
        let mut i = base(&dirs);
        i.model = Some("some-model");
        i.permission_mode = Some(PermissionMode::AcceptEdits);
        i.prompt = Some("do it");
        i.instructions_file = Some(Path::new("/run/l1/instructions.md"));
        assert_eq!(
            s(&build_args(&i)),
            [
                "--settings",
                "/run/l1/settings.json",
                "--session-id",
                "11111111-2222-4333-8444-555555555555",
                "--model",
                "some-model",
                "--permission-mode",
                "acceptEdits",
                "--append-system-prompt-file",
                "/run/l1/instructions.md",
                "--add-dir",
                "/a",
                "/b c",
                "-n",
                "Switchyard: Fix the bug",
                "do it"
            ]
        );
    }

    #[test]
    fn the_instructions_flag_comes_after_the_permission_mode_and_before_add_dir() {
        let dirs = [PathBuf::from("/a")];
        let mut i = base(&dirs);
        i.permission_mode = Some(PermissionMode::Plan);
        i.instructions_file = Some(Path::new("/run/l1/instructions.md"));
        let a = s(&build_args(&i));
        let pos = |flag: &str| a.iter().position(|x| x == flag).unwrap();
        assert!(pos("--permission-mode") < pos("--append-system-prompt-file"));
        assert!(pos("--append-system-prompt-file") < pos("--add-dir"));
        assert_eq!(
            a[pos("--append-system-prompt-file") + 1],
            "/run/l1/instructions.md"
        );
        // Never the replacing forms, never the inline text.
        assert!(
            !a.iter()
                .any(|x| x == "--system-prompt" || x == "--system-prompt-file")
        );
        assert!(!a.iter().any(|x| x == "--append-system-prompt"));
    }

    #[test]
    fn no_instructions_file_means_no_flag() {
        let a = s(&build_args(&base(&[])));
        assert!(!a.iter().any(|x| x.contains("system-prompt")));
    }

    #[test]
    fn remote_control_name_goes_after_permission_mode_and_before_add_dir() {
        let dirs = [PathBuf::from("/a")];
        let mut i = base(&dirs);
        i.model = Some("m");
        i.permission_mode = Some(PermissionMode::Plan);
        i.remote_control_name = Some("Fix login · 3f9a1c2e");
        i.prompt = Some("go");
        assert_eq!(
            s(&build_args(&i)),
            [
                "--settings",
                "/run/l1/settings.json",
                "--session-id",
                "11111111-2222-4333-8444-555555555555",
                "--model",
                "m",
                "--permission-mode",
                "plan",
                "--remote-control=Fix login · 3f9a1c2e",
                "--add-dir",
                "/a",
                "-n",
                "Switchyard: Fix the bug",
                "go"
            ]
        );
    }

    #[test]
    fn remote_control_is_absent_without_a_name_and_one_argument_with_a_dash_title() {
        let a = s(&build_args(&base(&[])));
        assert!(!a.iter().any(|x| x.starts_with("--remote-control")));
        let mut i = base(&[]);
        i.remote_control_name = Some("-rf --help · 3f9a1c2e");
        i.resume = true;
        let a = s(&build_args(&i));
        let at = a
            .iter()
            .position(|x| x.starts_with("--remote-control"))
            .unwrap();
        assert_eq!(a[at], "--remote-control=-rf --help · 3f9a1c2e");
        assert!(a.iter().filter(|x| x.contains("remote-control")).count() == 1);
        i.remote_control_name = Some("a\r\nb");
        assert!(s(&build_args(&i)).contains(&"--remote-control=a  b".to_owned()));
    }

    #[test]
    fn resume_uses_resume_and_omits_what_the_card_does_not_have() {
        let mut i = base(&[]);
        i.resume = true;
        let a = s(&build_args(&i));
        assert_eq!(a[2], "--resume");
        assert!(!a.contains(&"--model".to_owned()));
        assert!(!a.contains(&"--permission-mode".to_owned()));
        assert!(!a.contains(&"--add-dir".to_owned()));
        i.model = Some("");
        assert!(
            !s(&build_args(&i)).contains(&"--model".to_owned()),
            "empty model is none"
        );
    }

    #[test]
    fn a_prompt_starting_with_a_dash_gets_the_separator() {
        let mut i = base(&[]);
        i.prompt = Some("-rf is a flag");
        let a = s(&build_args(&i));
        assert_eq!(&a[a.len() - 2..], ["--", "-rf is a flag"]);
        i.prompt = Some("  \n");
        assert_eq!(
            s(&build_args(&i)).last().unwrap(),
            "Switchyard: Fix the bug"
        );
    }

    #[test]
    fn the_name_is_cut_by_characters_and_stripped_of_control_characters() {
        let long: String = "é".repeat(100);
        let name = session_name(&long);
        assert_eq!(name.chars().count(), NAME_PREFIX.len() + NAME_TITLE_CHARS);
        assert_eq!(session_name("a\nb"), "Switchyard: a b");
    }

    #[test]
    fn every_permission_mode_passes_its_wire_string() {
        for (mode, text) in [
            (PermissionMode::Default, "default"),
            (PermissionMode::AcceptEdits, "acceptEdits"),
            (PermissionMode::Auto, "auto"),
            (PermissionMode::BypassPermissions, "bypassPermissions"),
            (PermissionMode::DontAsk, "dontAsk"),
            (PermissionMode::Plan, "plan"),
        ] {
            let mut i = base(&[]);
            i.permission_mode = Some(mode);
            let a = s(&build_args(&i));
            let at = a.iter().position(|x| x == "--permission-mode").unwrap();
            assert_eq!(a[at + 1], text);
        }
    }
}
