//! The error text recorded for a failed fetch: git's first stderr line, any `user:secret@`
//! removed, at most 500 characters (`commands.md` section 4.15).

/// Longest error text kept.
pub const MAX_ERROR_CHARS: usize = 500;

/// Removes the `user:secret@` part of every `scheme://user:secret@host` in `text`. A user
/// name alone (`ssh://git@host`) stays: it is not a secret and helps to read the error.
pub fn strip_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(tail.len());
        let authority = &tail[..end];
        match authority.rfind('@') {
            Some(i) if authority[..i].contains(':') => out.push_str(&authority[i + 1..]),
            _ => out.push_str(authority),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// The first non-empty line of `stderr`, credentials removed, cut to 500 characters.
pub fn first_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    cap(&strip_credentials(line))
}

/// `text` cut to 500 characters.
pub fn cap(text: &str) -> String {
    text.chars().take(MAX_ERROR_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_removed_wherever_the_url_appears() {
        assert_eq!(
            strip_credentials(
                "fatal: unable to access 'https://bob:s3cret@host.example/r.git/': 403"
            ),
            "fatal: unable to access 'https://host.example/r.git/': 403"
        );
        assert_eq!(
            strip_credentials("a https://u:p@h/x b ssh://v:q@k:22/y"),
            "a https://h/x b ssh://k:22/y"
        );
    }

    #[test]
    fn a_password_with_an_at_sign_is_removed_whole() {
        assert_eq!(
            strip_credentials("https://bob:p@ss@host/r"),
            "https://host/r"
        );
    }

    #[test]
    fn a_user_without_a_password_and_plain_text_stay() {
        assert_eq!(strip_credentials("ssh://git@host/r"), "ssh://git@host/r");
        assert_eq!(strip_credentials("fatal: nope"), "fatal: nope");
        assert_eq!(
            strip_credentials("git@github.com:a/b.git"),
            "git@github.com:a/b.git"
        );
    }

    #[test]
    fn the_first_line_is_capped_at_500_characters() {
        assert_eq!(first_line(b"\nfatal: one\nhint: two\n"), "fatal: one");
        assert_eq!(first_line(b""), "");
        let long = "é".repeat(600);
        assert_eq!(first_line(long.as_bytes()).chars().count(), 500);
    }
}
