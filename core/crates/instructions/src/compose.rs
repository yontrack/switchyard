//! The composition of the instructions text (`commands.md` section 4.15, "Composition").
//!
//! Pure and deterministic: the same inputs give the same bytes. Parts, in order: global
//! repository, global inline, board repository, board inline.

use switchyard_model::InstructionSource;

/// The content read from a source's cached copy, and the commit it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceContent {
    pub text: String,
    /// The full commit SHA; the first 12 characters are shown.
    pub commit: String,
}

/// One level: its inline text, its repository source and what was read from that source.
#[derive(Debug, Clone, Copy)]
pub struct LevelInput<'a> {
    pub text: &'a str,
    pub source: Option<&'a InstructionSource>,
    /// `None`: the source has no usable content (never fetched, path missing, not UTF-8).
    pub content: Option<&'a SourceContent>,
}

const OVERRIDE_LINE: &str = "Space instructions override global instructions where they conflict.";

/// The blocks of one level, without its heading. Empty when the level has nothing.
fn level_blocks(level: &LevelInput<'_>) -> Vec<String> {
    let mut blocks = Vec::new();
    if let (Some(source), Some(content)) = (level.source, level.content) {
        let body = content.text.trim_end();
        if !body.trim().is_empty() {
            let reference = source.r#ref.as_deref().unwrap_or("default branch");
            let commit: String = content.commit.chars().take(12).collect();
            let path = if source.path.is_empty() {
                "/"
            } else {
                source.path.as_str()
            };
            blocks.push(format!(
                "Source: {} @ {reference} ({commit}), {path}",
                source.url
            ));
            blocks.push(body.to_string());
        }
    }
    let inline = level.text.trim();
    if !inline.is_empty() {
        blocks.push(inline.to_string());
    }
    blocks
}

/// The text a launch on a board passes. `board` is the board's name and level; `None` for the
/// global level alone (the preview of no board). With `ignore_global`, the global parts are
/// dropped. `''` when every part is empty; otherwise the blocks are separated by one blank
/// line and the whole ends with exactly one `\n`.
pub fn compose(
    global: &LevelInput<'_>,
    board: Option<(&str, &LevelInput<'_>)>,
    ignore_global: bool,
) -> String {
    let global_blocks = if ignore_global {
        Vec::new()
    } else {
        level_blocks(global)
    };
    let board_blocks = board
        .map(|(_, level)| level_blocks(level))
        .unwrap_or_default();
    let mut blocks: Vec<String> = Vec::new();
    if !global_blocks.is_empty() && !board_blocks.is_empty() {
        blocks.push(OVERRIDE_LINE.to_string());
    }
    if !global_blocks.is_empty() {
        blocks.push("## Global instructions".to_string());
        blocks.extend(global_blocks);
    }
    if !board_blocks.is_empty() {
        let name = board.map_or("", |(name, _)| name);
        blocks.push(format!("## Space instructions \u{2014} {name}"));
        blocks.extend(board_blocks);
    }
    if blocks.is_empty() {
        return String::new();
    }
    let mut text = blocks.join("\n\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "3b18e512dba79e4c8300dd08aeb37f8e728b8dad";

    fn source(url: &str, r#ref: Option<&str>, path: &str) -> InstructionSource {
        InstructionSource {
            url: url.into(),
            r#ref: r#ref.map(Into::into),
            path: path.into(),
        }
    }

    fn content(text: &str) -> SourceContent {
        SourceContent {
            text: text.into(),
            commit: COMMIT.into(),
        }
    }

    fn inline(text: &str) -> LevelInput<'_> {
        LevelInput {
            text,
            source: None,
            content: None,
        }
    }

    const NONE: LevelInput<'static> = LevelInput {
        text: "",
        source: None,
        content: None,
    };

    #[test]
    fn nothing_composes_to_the_empty_string() {
        assert_eq!(compose(&NONE, None, false), "");
        assert_eq!(compose(&NONE, Some(("B", &NONE)), false), "");
        assert_eq!(
            compose(&inline("  \n\t "), Some(("B", &inline("\n"))), false),
            ""
        );
    }

    #[test]
    fn a_whitespace_only_level_leaves_the_other_one_alone() {
        assert_eq!(
            compose(&inline(" \n"), Some(("B", &inline("Be kind."))), false),
            "## Space instructions \u{2014} B\n\nBe kind.\n"
        );
    }

    #[test]
    fn global_inline_alone_has_one_heading_and_one_final_newline() {
        assert_eq!(
            compose(&inline("\n  Answer in British English.  \n\n"), None, false),
            "## Global instructions\n\nAnswer in British English.\n"
        );
    }

    #[test]
    fn the_board_alone_has_no_override_line() {
        assert_eq!(
            compose(&NONE, Some(("Backlog", &inline("Use make."))), false),
            "## Space instructions \u{2014} Backlog\n\nUse make.\n"
        );
    }

    #[test]
    fn both_levels_get_the_override_line_first_and_global_comes_before_board() {
        assert_eq!(
            compose(
                &inline("Global."),
                Some(("Backlog", &inline("Board."))),
                false
            ),
            "Space instructions override global instructions where they conflict.\n\n\
             ## Global instructions\n\nGlobal.\n\n\
             ## Space instructions \u{2014} Backlog\n\nBoard.\n"
        );
    }

    #[test]
    fn ignoring_the_global_level_drops_both_global_parts_and_the_override_line() {
        let src = source("file:///r", None, "");
        let c = content("From the repo.");
        let global = LevelInput {
            text: "Inline global.",
            source: Some(&src),
            content: Some(&c),
        };
        assert_eq!(
            compose(&global, Some(("B", &inline("Board."))), true),
            "## Space instructions \u{2014} B\n\nBoard.\n"
        );
        assert_eq!(compose(&global, Some(("B", &NONE)), true), "");
        assert_eq!(compose(&global, None, true), "");
    }

    #[test]
    fn the_fixture_text_is_reproduced_byte_for_byte() {
        // fixtures/contract/InstructionsPreview.json, "global inline and a board repository".
        let src = source(
            "git@github.com:acme/ai-rules.git",
            Some("main"),
            "switchyard/backend.md",
        );
        let c = content("Use the repository's Makefile.\n\n");
        let board = LevelInput {
            text: "",
            source: Some(&src),
            content: Some(&c),
        };
        assert_eq!(
            compose(
                &inline("Answer in British English."),
                Some(("Backlog \u{1F4CB}", &board)),
                false
            ),
            "Space instructions override global instructions where they conflict.\n\n\
             ## Global instructions\n\nAnswer in British English.\n\n\
             ## Space instructions \u{2014} Backlog \u{1F4CB}\n\n\
             Source: git@github.com:acme/ai-rules.git @ main (3b18e512dba7), \
             switchyard/backend.md\n\nUse the repository's Makefile.\n"
        );
    }

    #[test]
    fn a_repository_part_names_the_default_branch_and_the_root_and_keeps_leading_space() {
        let src = source("https://github.com/acme/rules.git", None, "");
        let c = content("  indented first line\nsecond  \n\n\t\n");
        let level = LevelInput {
            text: "",
            source: Some(&src),
            content: Some(&c),
        };
        assert_eq!(
            compose(&level, None, false),
            "## Global instructions\n\n\
             Source: https://github.com/acme/rules.git @ default branch (3b18e512dba7), /\n\n\
             \x20 indented first line\nsecond\n"
        );
    }

    #[test]
    fn the_repository_part_comes_before_the_inline_part_of_its_level() {
        let src = source("file:///r", Some("v1"), "a");
        let c = content("Repo.");
        let level = LevelInput {
            text: "Inline.",
            source: Some(&src),
            content: Some(&c),
        };
        assert_eq!(
            compose(&NONE, Some(("B", &level)), false),
            "## Space instructions \u{2014} B\n\n\
             Source: file:///r @ v1 (3b18e512dba7), a\n\nRepo.\n\nInline.\n"
        );
    }

    #[test]
    fn a_source_without_content_contributes_nothing_but_its_inline_text_stays() {
        let src = source("file:///r", None, "gone.md");
        let level = LevelInput {
            text: "Inline.",
            source: Some(&src),
            content: None,
        };
        assert_eq!(
            compose(&level, None, false),
            "## Global instructions\n\nInline.\n"
        );
        let empty = content(" \n");
        let level = LevelInput {
            text: "",
            source: Some(&src),
            content: Some(&empty),
        };
        assert_eq!(compose(&level, None, false), "");
    }

    #[test]
    fn a_short_commit_is_shown_whole() {
        let src = source("file:///r", None, "");
        let c = SourceContent {
            text: "x".into(),
            commit: "abc".into(),
        };
        let level = LevelInput {
            text: "",
            source: Some(&src),
            content: Some(&c),
        };
        assert!(compose(&level, None, false).contains("(abc), /"));
    }

    #[test]
    fn a_source_with_content_but_the_global_part_ignored_does_not_count_for_the_override_line() {
        let src = source("file:///r", None, "");
        let c = content("R.");
        let global = LevelInput {
            text: "",
            source: Some(&src),
            content: Some(&c),
        };
        let text = compose(&global, Some(("B", &inline("b"))), true);
        assert!(!text.contains("override"));
    }
}
