//! Command line of the relay (`adapter.md` section 4).
//!
//! ```text
//! switchyard-relay hook       --url <url> --token-file <path>
//! switchyard-relay statusline --url <url> --token-file <path> [--chain-file <path>]
//! ```

use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Hook {
        url: String,
        token_file: PathBuf,
    },
    StatusLine {
        url: String,
        token_file: PathBuf,
        chain_file: Option<PathBuf>,
    },
}

/// Why the arguments were refused. The text names no value, only the shape of the mistake.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError(pub &'static str);

/// `args` excludes the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, UsageError> {
    let mut it = args.into_iter();
    let sub = it.next().ok_or(UsageError("missing subcommand"))?;
    let (mut url, mut token_file, mut chain_file) = (None, None, None);
    while let Some(flag) = it.next() {
        let value = it.next().ok_or(UsageError("flag without a value"))?;
        match flag.as_str() {
            "--url" => url = Some(value),
            "--token-file" => token_file = Some(PathBuf::from(value)),
            "--chain-file" if sub == "statusline" => chain_file = Some(PathBuf::from(value)),
            _ => return Err(UsageError("unknown flag")),
        }
    }
    let url = url.ok_or(UsageError("missing --url"))?;
    let token_file = token_file.ok_or(UsageError("missing --token-file"))?;
    match sub.as_str() {
        "hook" => Ok(Command::Hook { url, token_file }),
        "statusline" => Ok(Command::StatusLine {
            url,
            token_file,
            chain_file,
        }),
        _ => Err(UsageError("unknown subcommand")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Command, UsageError> {
        parse(args.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn parses_hook_and_statusline() {
        assert_eq!(
            p(&["hook", "--url", "http://h/p", "--token-file", "/t"]),
            Ok(Command::Hook {
                url: "http://h/p".into(),
                token_file: "/t".into()
            })
        );
        assert_eq!(
            p(&[
                "statusline",
                "--url",
                "u",
                "--token-file",
                "/t",
                "--chain-file",
                "/c"
            ]),
            Ok(Command::StatusLine {
                url: "u".into(),
                token_file: "/t".into(),
                chain_file: Some("/c".into())
            })
        );
    }

    #[test]
    fn refuses_bad_shapes() {
        assert!(p(&[]).is_err());
        assert!(p(&["hook"]).is_err());
        assert!(p(&["hook", "--url", "u"]).is_err());
        assert!(p(&["hook", "--url"]).is_err());
        assert!(
            p(&[
                "hook",
                "--url",
                "u",
                "--token-file",
                "t",
                "--chain-file",
                "c"
            ])
            .is_err()
        );
        assert!(p(&["other", "--url", "u", "--token-file", "t"]).is_err());
    }
}
