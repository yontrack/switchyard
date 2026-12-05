//! Validation of `Instructions` (`commands.md` section 4.15, "Validation").
//!
//! Every failure is a `(field, reason)` pair with the contract's values. A valid value comes
//! back normalised: the URL trimmed, an empty `ref` as `None`, the path trimmed of `/`.

use switchyard_model::{InstructionSource, Instructions};

use crate::LIMIT_BYTES;

/// Longest URL, in bytes.
const URL_MAX_BYTES: usize = 2048;

/// `invalidArgument` with `details.kind = 'validation'`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid {
    pub field: &'static str,
    pub reason: &'static str,
}

const fn bad(field: &'static str, reason: &'static str) -> Invalid {
    Invalid { field, reason }
}

const URL: &str = "instructions.source.url";
const REF: &str = "instructions.source.ref";
const PATH: &str = "instructions.source.path";

/// The normalised value, or the first failure: text, then URL, ref, path.
pub fn validate_instructions(value: &Instructions) -> Result<Instructions, Invalid> {
    if value.text.len() > LIMIT_BYTES {
        return Err(bad("instructions.text", "tooLong"));
    }
    let source = match &value.source {
        None => None,
        Some(source) => Some(InstructionSource {
            url: validate_url(&source.url)?,
            r#ref: validate_ref(source.r#ref.as_deref())?,
            path: validate_path(&source.path)?,
        }),
    };
    Ok(Instructions {
        text: value.text.clone(),
        source,
    })
}

/// The trimmed URL of one of the four accepted forms.
pub fn validate_url(raw: &str) -> Result<String, Invalid> {
    let unsupported = bad(URL, "unsupportedScheme");
    let url = raw.trim();
    if url.is_empty()
        || url.len() > URL_MAX_BYTES
        || url.starts_with('-')
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(unsupported);
    }
    if let Some(rest) = url.strip_prefix("https://") {
        check_authority_url(rest, false)?;
    } else if let Some(rest) = url.strip_prefix("ssh://") {
        check_authority_url(rest, true)?;
    } else if let Some(rest) = url.strip_prefix("file://") {
        // `file:///<absolute path>`: the host is empty, the path starts at the third slash.
        if !rest.starts_with('/') || rest.len() < 2 {
            return Err(unsupported);
        }
    } else if url.contains("://") {
        // http://, git://, ftp://, and any other scheme.
        return Err(unsupported);
    } else {
        check_scp_style(url)?;
    }
    Ok(url.to_string())
}

/// `[user[:password]@]host[:port]/path` after the scheme. A password is refused: Switchyard
/// never stores credentials.
fn check_authority_url(rest: &str, allow_port: bool) -> Result<(), Invalid> {
    let unsupported = bad(URL, "unsupportedScheme");
    let Some(slash) = rest.find('/') else {
        return Err(unsupported);
    };
    let authority = &rest[..slash];
    let (userinfo, host_port) = match authority.rfind('@') {
        Some(i) => (Some(&authority[..i]), &authority[i + 1..]),
        None => (None, authority),
    };
    if userinfo.is_some_and(|u| u.contains(':')) {
        return Err(bad(URL, "credentialsInUrl"));
    }
    if userinfo.is_some_and(str::is_empty) {
        return Err(unsupported);
    }
    let (host, port) = match host_port.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host_port, None),
    };
    if host.is_empty() {
        return Err(unsupported);
    }
    match port {
        None => Ok(()),
        Some(port)
            if allow_port && !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Ok(())
        }
        Some(_) => Err(unsupported),
    }
}

/// `[user@]host:path`: no `://`, the host before the first `:` has no `/`. A second colon
/// right after the first (`ext::command`) is a git transport, not a host.
fn check_scp_style(url: &str) -> Result<(), Invalid> {
    let unsupported = bad(URL, "unsupportedScheme");
    let Some((host, path)) = url.split_once(':') else {
        return Err(unsupported);
    };
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    if host.is_empty() || host.contains('/') || path.is_empty() || path.starts_with(':') {
        return Err(unsupported);
    }
    // `user:secret@host:path` is not a form git knows: the first colon would split inside the
    // user. Refuse it as a credential rather than guess.
    if url
        .split_once(':')
        .is_some_and(|(user, _)| !user.contains('@'))
        && path.contains('@')
    {
        let before_at = path.split('@').next().unwrap_or("");
        if !before_at.contains('/') {
            return Err(bad(URL, "credentialsInUrl"));
        }
    }
    Ok(())
}

/// `None`, or a ref name `git check-ref-format --allow-onelevel` accepts, not starting with
/// `-`. An empty string is `None`.
pub fn validate_ref(raw: Option<&str>) -> Result<Option<String>, Invalid> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let name = raw.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.starts_with('-') || !is_valid_ref_name(name) {
        return Err(bad(REF, "invalidRef"));
    }
    Ok(Some(name.to_string()))
}

/// The rules of `git check-ref-format --allow-onelevel`, in the order of its man page.
pub fn is_valid_ref_name(name: &str) -> bool {
    if name.is_empty() || name == "@" || name.ends_with('/') || name.ends_with('.') {
        return false;
    }
    if name.contains("..") || name.contains("@{") || name.starts_with('/') || name.contains("//") {
        return false;
    }
    if name.chars().any(|c| {
        c.is_ascii_control() || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return false;
    }
    name.split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// A path relative to the repository root: trimmed, leading and trailing `/` removed, no
/// `.` or `..` component, no empty component, no `\`, no control character.
pub fn validate_path(raw: &str) -> Result<String, Invalid> {
    let invalid = bad(PATH, "invalidPath");
    let path = raw.trim().trim_matches('/');
    if path.is_empty() {
        return Ok(String::new());
    }
    if path.contains('\\') || path.chars().any(char::is_control) {
        return Err(invalid);
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(invalid);
    }
    Ok(path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url_reason(url: &str) -> Option<&'static str> {
        validate_url(url).err().map(|e| {
            assert_eq!(e.field, URL);
            e.reason
        })
    }

    #[test]
    fn accepted_url_forms_are_returned_trimmed() {
        for (given, kept) in [
            (
                "  https://github.com/acme/rules.git \n",
                "https://github.com/acme/rules.git",
            ),
            ("https://host/x", "https://host/x"),
            ("https://user@host/x", "https://user@host/x"),
            (
                "ssh://git@github.com/acme/r.git",
                "ssh://git@github.com/acme/r.git",
            ),
            (
                "ssh://git@host:2222/acme/r.git",
                "ssh://git@host:2222/acme/r.git",
            ),
            ("ssh://host/r", "ssh://host/r"),
            (
                "git@github.com:acme/ai-rules.git",
                "git@github.com:acme/ai-rules.git",
            ),
            ("github.com:acme/r.git", "github.com:acme/r.git"),
            ("file:///Users/dev/rules", "file:///Users/dev/rules"),
        ] {
            assert_eq!(validate_url(given).as_deref(), Ok(kept), "{given}");
        }
    }

    #[test]
    fn other_schemes_and_shapes_are_unsupported() {
        for url in [
            "",
            "   ",
            "http://github.com/acme/r.git",
            "git://github.com/acme/r.git",
            "ftp://host/r",
            "ext::sh -c whoami",
            "ext::sh",
            "-oProxyCommand=x",
            "--upload-pack=x",
            "-x://host/y",
            "https://",
            "https://host",
            "https:///x",
            "ssh://host",
            "ssh://host:/r",
            "ssh://host:ab/r",
            "https://host:443/r",
            "file://host/x",
            "file://",
            "file:///",
            "just-a-name",
            "/abs/path/repo",
            "./relative",
            "host:",
            ":path",
            "ho st:path",
            "https://host/a b",
            "https://host/a\tb",
            "https://host/a\u{7}b",
        ] {
            assert_eq!(url_reason(url), Some("unsupportedScheme"), "{url:?}");
        }
        assert_eq!(
            url_reason(&format!("https://host/{}", "a".repeat(2048))),
            Some("unsupportedScheme")
        );
        assert!(validate_url(&format!("https://host/{}", "a".repeat(2048 - 13))).is_ok());
    }

    #[test]
    fn a_password_in_an_https_or_ssh_url_is_refused_as_a_credential() {
        for url in [
            "https://user:secret@github.com/acme/r.git",
            "ssh://git:secret@host/r",
            "https://user:@host/r",
            "https://:secret@host/r",
        ] {
            assert_eq!(url_reason(url), Some("credentialsInUrl"), "{url}");
        }
    }

    #[test]
    fn refs_follow_git_check_ref_format() {
        for good in [
            "main",
            "v1.2",
            "feature/x-y",
            "release_1",
            "a@b",
            "caf\u{e9}",
            "x.y/z",
            "HEAD2",
        ] {
            assert_eq!(
                validate_ref(Some(good)),
                Ok(Some(good.to_string())),
                "{good}"
            );
        }
        for bad_ref in [
            "-main", "-", "a..b", "a b", "a~b", "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b",
            "a\u{7f}b", "a\tb", "/a", "a/", "a//b", "a.", "@", "a@{b", ".hidden", "a/.b", "a.lock",
            "a.lock/b", "a/b.lock",
        ] {
            let got = validate_ref(Some(bad_ref));
            assert_eq!(got.unwrap_err().reason, "invalidRef", "{bad_ref:?}");
        }
    }

    #[test]
    fn a_ref_is_trimmed_and_an_empty_one_is_none() {
        assert_eq!(validate_ref(None), Ok(None));
        assert_eq!(validate_ref(Some("")), Ok(None));
        assert_eq!(validate_ref(Some("  \n")), Ok(None));
        assert_eq!(validate_ref(Some(" main ")), Ok(Some("main".into())));
        assert_eq!(validate_ref(Some(" -x ")).unwrap_err().field, REF);
    }

    #[test]
    fn the_ref_rules_agree_with_git() {
        // Skipped when git is absent; CI and developer machines have it.
        let Ok(probe) = std::process::Command::new("git").arg("--version").output() else {
            return;
        };
        if !probe.status.success() {
            return;
        }
        for name in [
            "main",
            "a..b",
            "a b",
            "a/",
            "/a",
            "a//b",
            "a.",
            "@",
            "a@{b",
            ".x",
            "x.lock",
            "a/b.lock",
            "v1.2",
            "caf\u{e9}",
            "a~",
            "a^",
            "a:",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "feature/x",
            "a@b",
        ] {
            let git = std::process::Command::new("git")
                .args(["check-ref-format", "--allow-onelevel", name])
                .output()
                .unwrap()
                .status
                .success();
            assert_eq!(is_valid_ref_name(name), git, "{name:?}");
        }
    }

    #[test]
    fn paths_lose_their_outer_slashes_and_keep_inner_ones() {
        for (given, kept) in [
            ("", ""),
            ("/", ""),
            ("  /a/b.md/  ", "a/b.md"),
            ("a", "a"),
            ("a/b/c.md", "a/b/c.md"),
            (".github/rules", ".github/rules"),
            ("a..b/c", "a..b/c"),
            ("caf\u{e9}/\u{1F4CB}.md", "caf\u{e9}/\u{1F4CB}.md"),
        ] {
            assert_eq!(validate_path(given).as_deref(), Ok(kept), "{given:?}");
        }
        for bad_path in [
            "..", "../x", "a/../b", "a/..", ".", "./a", "a/./b", "a//b", "a\\b", "a\u{0}b", "a\nb",
        ] {
            let got = validate_path(bad_path).unwrap_err();
            assert_eq!(
                (got.field, got.reason),
                (PATH, "invalidPath"),
                "{bad_path:?}"
            );
        }
    }

    #[test]
    fn the_text_limit_is_in_utf8_bytes() {
        let at_limit = Instructions {
            text: "a".repeat(LIMIT_BYTES),
            source: None,
        };
        assert!(validate_instructions(&at_limit).is_ok());
        let over = Instructions {
            text: "a".repeat(LIMIT_BYTES + 1),
            source: None,
        };
        let e = validate_instructions(&over).unwrap_err();
        assert_eq!((e.field, e.reason), ("instructions.text", "tooLong"));
        // 131073 two-byte characters are 262146 bytes though only 131073 characters.
        let wide = Instructions {
            text: "\u{e9}".repeat(LIMIT_BYTES / 2 + 1),
            source: None,
        };
        assert_eq!(validate_instructions(&wide).unwrap_err().reason, "tooLong");
    }

    #[test]
    fn a_valid_value_comes_back_normalised_with_the_text_untouched() {
        let value = Instructions {
            text: "  keep me \n".into(),
            source: Some(InstructionSource {
                url: " git@github.com:acme/r.git ".into(),
                r#ref: Some("  ".into()),
                path: "/a/b/".into(),
            }),
        };
        let kept = validate_instructions(&value).unwrap();
        assert_eq!(kept.text, "  keep me \n");
        assert_eq!(
            kept.source,
            Some(InstructionSource {
                url: "git@github.com:acme/r.git".into(),
                r#ref: None,
                path: "a/b".into(),
            })
        );
    }

    #[test]
    fn the_first_failing_field_is_reported_in_order_url_ref_path() {
        let source = |url: &str, r#ref: Option<&str>, path: &str| Instructions {
            text: String::new(),
            source: Some(InstructionSource {
                url: url.into(),
                r#ref: r#ref.map(Into::into),
                path: path.into(),
            }),
        };
        let e = validate_instructions(&source("nope", Some("a b"), "..")).unwrap_err();
        assert_eq!(e.field, URL);
        let e = validate_instructions(&source("file:///r", Some("a b"), "..")).unwrap_err();
        assert_eq!(e.field, REF);
        let e = validate_instructions(&source("file:///r", None, "..")).unwrap_err();
        assert_eq!(e.field, PATH);
    }
}
