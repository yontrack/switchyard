//! Parsers for git's machine-readable output. Pure, so they are tested without git.

use std::path::PathBuf;

use crate::GitWorktree;

/// `git worktree list --porcelain -z`: attribute lines end with NUL, records are separated
/// by an empty line (two NULs in a row). Attributes read: `worktree`, `HEAD`, `branch`,
/// `prunable`. `detached`, `bare`, `locked` and unknown attributes are skipped.
pub(crate) fn parse_worktree_list(out: &[u8]) -> Vec<GitWorktree> {
    let mut all = Vec::new();
    let mut current: Option<GitWorktree> = None;
    for token in out.split(|b| *b == 0) {
        if token.is_empty() {
            all.extend(current.take());
            continue;
        }
        let text = String::from_utf8_lossy(token);
        if let Some(path) = text.strip_prefix("worktree ") {
            all.extend(current.take());
            current = Some(GitWorktree {
                path: PathBuf::from(path),
                head: None,
                branch: None,
                prunable: false,
            });
        } else if let Some(w) = current.as_mut() {
            if let Some(head) = text.strip_prefix("HEAD ") {
                w.head = Some(head.to_owned());
            } else if let Some(branch) = text.strip_prefix("branch ") {
                w.branch = Some(
                    branch
                        .strip_prefix("refs/heads/")
                        .unwrap_or(branch)
                        .to_owned(),
                );
            } else if text == "prunable" || text.starts_with("prunable ") {
                w.prunable = true;
            }
        }
    }
    all.extend(current);
    all
}

/// `git status --porcelain=v1 -z`: one `XY <path>` token per entry; a rename or copy (`R` or
/// `C` in either column) is followed by one extra token, the original path, which is not an
/// entry of its own.
pub(crate) fn count_status_entries(out: &[u8]) -> u32 {
    let mut count = 0u32;
    let mut skip_next = false;
    for token in out.split(|b| *b == 0) {
        if token.is_empty() {
            continue;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        count = count.saturating_add(1);
        if token.len() >= 2 && (matches!(token[0], b'R' | b'C') || matches!(token[1], b'R' | b'C'))
        {
            skip_next = true;
        }
    }
    count
}

/// Standard output of a one-value git command: the text without its single trailing line end.
pub(crate) fn one_line(out: &[u8]) -> String {
    let text = String::from_utf8_lossy(out);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    text.strip_suffix('\r').unwrap_or(text).to_owned()
}

/// The first line of git's standard error, capped, for [`crate::WorktreeError::Git`].
pub(crate) fn first_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().next().unwrap_or("").trim();
    line.chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nul(lines: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for l in lines {
            out.extend_from_slice(l.as_bytes());
            out.push(0);
        }
        out
    }

    #[test]
    fn worktree_list_records() {
        let out = nul(&[
            "worktree /r/main",
            "HEAD aaaa",
            "branch refs/heads/main",
            "",
            "worktree /r/with space/feat",
            "HEAD bbbb",
            "branch refs/heads/feat/x y",
            "locked reason text",
            "",
            "worktree /r/gone",
            "HEAD cccc",
            "detached",
            "prunable gitdir file points to non-existent location",
            "",
        ]);
        let list = parse_worktree_list(&out);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].path, PathBuf::from("/r/main"));
        assert_eq!(list[0].branch.as_deref(), Some("main"));
        assert!(!list[0].prunable);
        assert_eq!(list[1].path, PathBuf::from("/r/with space/feat"));
        assert_eq!(list[1].branch.as_deref(), Some("feat/x y"));
        assert_eq!(list[1].head.as_deref(), Some("bbbb"));
        assert_eq!(list[2].branch, None);
        assert!(list[2].prunable);
    }

    #[test]
    fn worktree_list_without_a_final_blank_and_when_empty() {
        let out = nul(&["worktree /r/a", "HEAD h", "branch refs/heads/b"]);
        assert_eq!(parse_worktree_list(&out).len(), 1);
        assert!(parse_worktree_list(b"").is_empty());
        assert!(parse_worktree_list(b"\0\0").is_empty());
    }

    #[test]
    fn a_bare_prunable_word_counts() {
        let out = nul(&["worktree /r/a", "prunable", ""]);
        assert!(parse_worktree_list(&out)[0].prunable);
    }

    #[test]
    fn status_entries() {
        assert_eq!(count_status_entries(b""), 0);
        assert_eq!(count_status_entries(&nul(&[" M a", "?? b", "A  c"])), 3);
        // A rename has the original path as an extra token.
        assert_eq!(count_status_entries(&nul(&["R  new", "old", " M a"])), 2);
        assert_eq!(count_status_entries(&nul(&[" R new", "old"])), 1);
        assert_eq!(count_status_entries(&nul(&["C  new", "old", "?? x"])), 2);
        // A path that happens to start like a status is still one token.
        assert_eq!(count_status_entries(&nul(&["?? R"])), 1);
    }

    #[test]
    fn one_line_and_first_line() {
        assert_eq!(one_line(b"/a b/c\n"), "/a b/c");
        assert_eq!(one_line(b"/a b/c"), "/a b/c");
        assert_eq!(one_line(b"x\r\n"), "x");
        assert_eq!(one_line(b" keep \n"), " keep ");
        assert_eq!(first_line(b"fatal: nope\nhint: more\n"), "fatal: nope");
        assert_eq!(first_line(b""), "");
        assert_eq!(first_line("é".repeat(400).as_bytes()).chars().count(), 300);
    }
}
