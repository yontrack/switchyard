//! The folder of a new worktree (`adapter.md` section 8, "Worktree location"):
//!
//! ```text
//! <worktrees dir>/<repo slug>-<repo hash>/<branch slug>
//! ```
//!
//! Nothing here touches the user's repository. The names are safe on Windows as well.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use switchyard_platform::paths::canonical_for_compare;

const REPO_SLUG_CHARS: usize = 40;
const BRANCH_SLUG_CHARS: usize = 80;
const HASH_HEX_CHARS: usize = 8;

/// The last component of the repository root, with every character outside `[A-Za-z0-9._-]`
/// replaced by `-`, cut to 40 characters, never empty (`repo`).
pub fn repo_slug(repo_root: &Path) -> String {
    let name = repo_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(REPO_SLUG_CHARS)
        .collect();
    if slug.is_empty() {
        "repo".to_owned()
    } else {
        slug
    }
}

/// The first 8 lowercase hex digits of SHA-256 over the UTF-8 bytes of
/// `canonical_for_compare(repo_root)`.
fn repo_hash(repo_root: &Path) -> String {
    let canonical = canonical_for_compare(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let digest = Sha256::digest(canonical.to_string_lossy().as_bytes());
    let mut hex = String::with_capacity(HASH_HEX_CHARS);
    for byte in digest.iter().take(HASH_HEX_CHARS / 2) {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// A device name Windows refuses as a file name, with or without an extension, in any case.
fn is_windows_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

/// The branch name as one safe folder name: `/` and `\`, the characters `<>:"|?*` and control
/// characters (U+0000 to U+001F, U+007F) become `-`; trailing dots and spaces are removed; a
/// leading `.` becomes `_`; the result is cut to 80 characters (and trimmed again, since the
/// cut can end on a dot or a space); a Windows reserved name gets a `_` prefix.
///
/// Design choice: the contract does not say what a branch whose slug is empty becomes (a name
/// of dots and spaces only, which git refuses anyway). This returns `_`.
pub fn branch_slug(branch: &str) -> String {
    let replaced: String = branch
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
                || matches!(u32::from(c), 0..=0x1f | 0x7f)
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trim = |s: &str| s.trim_end_matches(['.', ' ']).to_owned();
    let mut slug = trim(&replaced);
    if let Some(rest) = slug.strip_prefix('.') {
        slug = format!("_{rest}");
    }
    let mut slug = trim(&slug.chars().take(BRANCH_SLUG_CHARS).collect::<String>());
    if slug.is_empty() {
        slug.push('_');
    }
    if is_windows_reserved(&slug) {
        slug.insert(0, '_');
    }
    slug
}

/// The folder for a new worktree of `branch`. `worktrees_dir` is
/// `platform::paths::DataDir::worktrees_dir()`; `canonical_repo_root` is the main checkout's
/// root (`RepoInfo::main_root`); `taken` says whether a candidate folder is already used by a
/// `worktrees` row, removed rows included. A folder that exists on disk counts as taken too.
/// While a candidate is taken, `-2`, `-3`, ... is appended to the branch slug.
///
/// The case-insensitive comparison of candidates against rows is `taken`'s to do; on disk it
/// is the file system's.
pub fn worktree_path(
    worktrees_dir: &Path,
    canonical_repo_root: &Path,
    branch: &str,
    taken: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    let repo_dir = worktrees_dir.join(format!(
        "{}-{}",
        repo_slug(canonical_repo_root),
        repo_hash(canonical_repo_root)
    ));
    let slug = branch_slug(branch);
    let is_taken = |p: &Path| taken(p) || p.symlink_metadata().is_ok();
    let first = repo_dir.join(&slug);
    if !is_taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| repo_dir.join(format!("{slug}-{n}")))
        .find(|p| !is_taken(p))
        .expect("an unbounded counter finds a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_slugs() {
        let s = |p: &str| repo_slug(Path::new(p));
        assert_eq!(s("/home/u/switchyard"), "switchyard");
        assert_eq!(s("/home/u/my repo (2)"), "my-repo--2-");
        assert_eq!(s("/home/u/été"), "-t-");
        assert_eq!(s("/home/u/a.b_c-d"), "a.b_c-d");
        assert_eq!(s("/"), "repo");
        assert_eq!(s(""), "repo");
        assert_eq!(s(&format!("/x/{}", "a".repeat(100))).len(), 40);
    }

    #[test]
    fn branch_slugs_replace_separators_and_forbidden_characters() {
        assert_eq!(
            branch_slug("switchyard/fix-login-1a2b3c"),
            "switchyard-fix-login-1a2b3c"
        );
        assert_eq!(branch_slug("a\\b/c"), "a-b-c");
        assert_eq!(branch_slug("a<b>c:d\"e|f?g*h"), "a-b-c-d-e-f-g-h");
        assert_eq!(branch_slug("tab\there\u{1}\u{7f}x"), "tab-here--x");
        assert_eq!(branch_slug("with space"), "with space");
        assert_eq!(branch_slug("héllo"), "héllo");
    }

    #[test]
    fn branch_slugs_trim_dots_and_spaces() {
        assert_eq!(branch_slug("name."), "name");
        assert_eq!(branch_slug("name. . "), "name");
        assert_eq!(branch_slug(".hidden"), "_hidden");
        assert_eq!(branch_slug("..x"), "_.x");
        assert_eq!(branch_slug("x/"), "x-");
        assert_eq!(branch_slug("..."), "_");
        assert_eq!(branch_slug(""), "_");
    }

    #[test]
    fn branch_slugs_are_cut_to_80_characters_and_trimmed_again() {
        assert_eq!(branch_slug(&"a".repeat(200)).len(), 80);
        let ends_on_dot = format!("{}.{}", "a".repeat(79), "b".repeat(20));
        assert_eq!(branch_slug(&ends_on_dot), "a".repeat(79));
        let multibyte = "é".repeat(100);
        assert_eq!(branch_slug(&multibyte).chars().count(), 80);
    }

    #[test]
    fn windows_reserved_names_get_a_prefix() {
        for name in [
            "con",
            "CON",
            "Prn",
            "aux",
            "NUL",
            "com1",
            "COM9",
            "lpt1",
            "LPT9",
            "con.txt",
            "aux.tar.gz",
            "Nul.",
        ] {
            let slug = branch_slug(name);
            assert!(slug.starts_with('_'), "{name} -> {slug}");
        }
        for name in [
            "com0", "com10", "lpt0", "console", "conx", "com", "xcon", "con-1",
        ] {
            assert!(!branch_slug(name).starts_with('_'), "{name}");
        }
        // The name is the whole branch slug: "feature/con" is "feature-con".
        assert_eq!(branch_slug("feature/con"), "feature-con");
    }

    #[test]
    fn repo_hash_is_eight_lowercase_hex_digits_of_sha256() {
        // SHA-256("") starts with e3b0c442; canonical_for_compare of a non-existent path is
        // absolute, so test the hash through a path whose canonical form we control.
        let dir = std::env::temp_dir();
        let h = repo_hash(&dir);
        assert_eq!(h.len(), 8);
        assert!(
            h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert_eq!(h, repo_hash(&dir), "deterministic");
        assert_ne!(h, repo_hash(&dir.join("other")));
    }

    #[test]
    fn the_path_has_the_documented_shape() {
        let wt = std::env::temp_dir().join("sy-slug-shape-wt");
        let root = std::env::temp_dir().join("sy-slug-shape-repo");
        let p = worktree_path(&wt, &root, "switchyard/x-1", &|_| false);
        assert_eq!(p.parent().unwrap().parent().unwrap(), wt);
        let repo_dir = p.parent().unwrap().file_name().unwrap().to_string_lossy();
        assert_eq!(repo_dir, format!("sy-slug-shape-repo-{}", repo_hash(&root)));
        assert_eq!(p.file_name().unwrap(), "switchyard-x-1");
    }

    #[test]
    fn taken_folders_get_a_numeric_suffix() {
        let wt = std::env::temp_dir().join("sy-slug-taken-wt");
        let root = std::env::temp_dir().join("sy-slug-taken-repo");
        let free = worktree_path(&wt, &root, "b", &|_| false);
        let t1 = free.clone();
        let second = worktree_path(&wt, &root, "b", &|p| p == t1);
        assert_eq!(second.file_name().unwrap(), "b-2");
        let t2 = second.clone();
        let third = worktree_path(&wt, &root, "b", &|p| p == t1 || p == t2);
        assert_eq!(third.file_name().unwrap(), "b-3");
        // Different branches whose slugs collide.
        let slash = worktree_path(&wt, &root, "a/b", &|_| false);
        let dash = worktree_path(&wt, &root, "a-b", &|p| p == slash);
        assert_eq!(dash.file_name().unwrap(), "a-b-2");
    }

    #[test]
    fn a_folder_on_disk_is_taken_even_when_no_row_says_so() {
        let tmp = std::env::temp_dir().join(format!("sy-slug-disk-{}", std::process::id()));
        let root = tmp.join("repo");
        let wt = tmp.join("wt");
        let first = worktree_path(&wt, &root, "x", &|_| false);
        std::fs::create_dir_all(&first).unwrap();
        let next = worktree_path(&wt, &root, "x", &|_| false);
        assert_eq!(next.file_name().unwrap(), "x-2");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
