//! The branch of a card's worktree (`commands.md` section 4.4, "Branch rule"):
//! `branchName = branchPrefix + slug(card title)`.
//!
//! The slug is transliterated to ASCII (`deunicode`), lowercased, every run of characters
//! outside `[a-z0-9]` becomes one `-`, leading and trailing `-` are removed, and the result
//! is cut to 50 characters at the last `-` within the first 51 characters (at 50 characters
//! when there is none). An empty slug becomes `card-<first 8 characters of the card ID>`.
//! Pure: nothing here touches git. The slug holds only `[a-z0-9-]`, so every reserved
//! sequence of `git check-ref-format` (`..`, `@{`, `.lock`, `~^:?*[\`, a leading or trailing
//! `/` or `.`) is impossible in it; the prefix is checked when it is entered.

const SLUG_MAX: usize = 50;
const ID_CHARS: usize = 8;

/// Emoji and pictographs. `deunicode` spells them out ("tada", "rocket"), which would put
/// words the user never typed in a branch name and make an emoji-only title a branch of
/// emoji names; they count as separators instead, and a title of nothing else gets the
/// `card-<id>` name.
fn is_pictograph(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1F000..=0x1FAFF   // mahjong to symbols and pictographs extended-A, regional indicators
        | 0x2300..=0x23FF   // miscellaneous technical (watch, hourglass, ...)
        | 0x2600..=0x27BF   // miscellaneous symbols, dingbats
        | 0x2B00..=0x2BFF   // miscellaneous symbols and arrows (star, ...)
        | 0x200D            // zero width joiner
        | 0x20E3            // combining enclosing keycap
        | 0xFE0E..=0xFE0F   // variation selectors
        | 0xE0020..=0xE007F // tag characters
    )
}

/// The slug of a card title. `card_id` is used only when the title leaves nothing.
pub fn card_slug(title: &str, card_id: &str) -> String {
    let text: String = title
        .chars()
        .map(|c| if is_pictograph(c) { ' ' } else { c })
        .collect();
    let ascii = deunicode::deunicode(&text).to_ascii_lowercase();
    let mut slug = String::with_capacity(ascii.len());
    for c in ascii.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    // Only ASCII is left, so byte offsets are character offsets.
    let cut = if slug.len() > SLUG_MAX {
        match slug[..=SLUG_MAX].rfind('-') {
            Some(at) => &slug[..at],
            None => &slug[..SLUG_MAX],
        }
    } else {
        slug
    };
    let cut = cut.trim_matches('-');
    if cut.is_empty() {
        let id: String = card_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(ID_CHARS)
            .collect();
        return format!("card-{id}");
    }
    cut.to_owned()
}

/// `branch_prefix + card_slug(title, card_id)`.
pub fn card_branch_name(branch_prefix: &str, title: &str, card_id: &str) -> String {
    format!("{branch_prefix}{}", card_slug(title, card_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const ID: &str = "0193a5e2-7c4b-7d3a-9f10-aabbccddeeff";

    fn slug(title: &str) -> String {
        card_slug(title, ID)
    }

    #[test]
    fn plain_titles() {
        assert_eq!(slug("Fix the login bug"), "fix-the-login-bug");
        assert_eq!(slug("  Fix   the -- login_bug!! "), "fix-the-login-bug");
        assert_eq!(slug("v2.0 release"), "v2-0-release");
        assert_eq!(slug("ALREADY-slug-1"), "already-slug-1");
    }

    #[test]
    fn an_empty_slug_becomes_card_and_the_first_eight_characters_of_the_id() {
        assert_eq!(slug(""), "card-0193a5e2");
        assert_eq!(slug("   "), "card-0193a5e2");
        assert_eq!(slug("!!! ??? ---"), "card-0193a5e2");
        assert_eq!(
            slug("🎉🔥"),
            "card-0193a5e2",
            "emoji only: {:?}",
            deunicode::deunicode("🎉🔥")
        );
    }

    #[test]
    fn non_ascii_is_transliterated() {
        assert_eq!(slug("Café société"), "cafe-societe");
        assert_eq!(slug("Straße"), "strasse");
        assert_eq!(slug("Ünïcödé"), "unicode");
        let cjk = slug("中文标题");
        assert!(!cjk.is_empty() && cjk.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
        assert!(!cjk.starts_with("card-"), "{cjk}");
    }

    #[test]
    fn a_title_with_emoji_keeps_its_words() {
        assert_eq!(slug("Ship it 🚀 now"), "ship-it-now");
    }

    #[test]
    fn long_titles_are_cut_at_a_word_boundary() {
        // 50 characters exactly is kept whole.
        let exact = format!("{}-{}", "a".repeat(24), "b".repeat(25));
        assert_eq!(exact.len(), 50);
        assert_eq!(slug(&exact), exact);
        // A dash at index 50 (the 51st character) allows a cut at 50.
        let at_51 = format!("{}-{}", "a".repeat(50), "tail");
        assert_eq!(slug(&at_51), "a".repeat(50));
        // Otherwise cut at the last dash within the first 51 characters.
        let words = "word ".repeat(20);
        let s = slug(&words);
        assert!(s.len() <= 50);
        assert_eq!(s, ["word"; 10].join("-")[..49].to_owned());
        let long = "implement the new authentication flow for the mobile application now";
        assert_eq!(slug(long), "implement-the-new-authentication-flow-for-the");
    }

    #[test]
    fn a_single_word_longer_than_fifty_is_cut_at_fifty() {
        let s = slug(&"x".repeat(80));
        assert_eq!(s, "x".repeat(50));
        let s = slug(&format!("{} tail", "y".repeat(60)));
        assert_eq!(s, "y".repeat(50));
    }

    #[test]
    fn reserved_characters_never_survive() {
        for title in [
            "a~b^c:d?e*f[g\\h",
            "a..b",
            "a@{b",
            "thing.lock",
            "ends with dot.",
            ".starts with dot",
            "a//b",
            "-leading",
            "@",
            "HEAD",
        ] {
            let s = slug(title);
            assert!(
                s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{title} -> {s}"
            );
            assert!(!s.starts_with('-') && !s.ends_with('-'), "{title} -> {s}");
        }
        assert_eq!(slug("thing.lock"), "thing-lock");
    }

    #[test]
    fn the_branch_is_prefix_plus_slug() {
        assert_eq!(card_branch_name("sy/", "Fix it", ID), "sy/fix-it");
        assert_eq!(card_branch_name("", "Fix it", ID), "fix-it");
        assert_eq!(card_branch_name("team/x-", "", ID), "team/x-card-0193a5e2");
    }

    /// Every branch produced with the default prefix passes git's own check.
    #[test]
    fn produced_branches_pass_git_check_ref_format() {
        let long = "x".repeat(200);
        let titles = [
            "",
            "🎉",
            "Fix the login bug",
            "Café Straße 中文",
            "a~b^c:d?e*f[g\\h",
            "a..b",
            "a@{b",
            "thing.lock",
            ".hidden",
            "trailing.",
            "@",
            "HEAD",
            "-",
            "--force",
            "a/b",
            long.as_str(),
        ];
        for title in titles {
            for prefix in ["sy/", ""] {
                let branch = card_branch_name(prefix, title, ID);
                let out = Command::new("git")
                    .args(["check-ref-format", "--branch", &branch])
                    .output()
                    .expect("git");
                assert!(out.status.success(), "{title:?} -> {branch:?}");
            }
        }
    }
}
