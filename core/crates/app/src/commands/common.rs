//! Validation shared by the commands, and the card filter.

use switchyard_model::{CardFilter, CardSummary, CoreError, TagMode};
use switchyard_state::SessionState;
use switchyard_store::CardQuery;

use crate::assemble::{ReadCtx, sort_card_order};
use crate::error::invalid;
use crate::inner::Inner;

/// `ended`, `stopped` or `failed`: a card whose launch is over. `stopped` is treated exactly
/// like `ended` by every rule that accepts an ended card (`commands.md` section 4.7).
pub(crate) fn ended_like(state: SessionState) -> bool {
    matches!(
        state,
        SessionState::Ended | SessionState::Stopped | SessionState::Failed
    )
}

/// A name: trimmed with Rust's `trim`, 1 to `max` characters, any Unicode (`commands.md`
/// section 4.2; the store never trims, errata 19).
pub(crate) fn clean_name(raw: &str, field: &str, max: usize) -> Result<String, CoreError> {
    let name = raw.trim();
    let count = name.chars().count();
    if count == 0 {
        return Err(invalid(field, "must not be empty"));
    }
    if count > max {
        return Err(invalid(field, &format!("must be at most {max} characters")));
    }
    Ok(name.to_string())
}

/// `#rrggbb`, lowercase.
pub(crate) fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn check_color(color: &str, field: &str) -> Result<(), CoreError> {
    if valid_color(color) {
        Ok(())
    } else {
        Err(invalid(field, "must be a lowercase #rrggbb colour"))
    }
}

/// A conservative, pure approximation of `git check-ref-format --branch`, so a card can be
/// rejected at creation without running git. Git stays the judge at creation of the worktree.
pub(crate) fn valid_branch_name(name: &str) -> bool {
    if name.is_empty()
        || name == "@"
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
        || name.ends_with(".lock")
        || name.contains("..")
        || name.contains("@{")
        || name.contains("//")
    {
        return false;
    }
    if name.chars().any(|c| {
        c.is_control() || c == ' ' || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return false;
    }
    name.split('/')
        .all(|part| !part.starts_with('.') && !part.ends_with(".lock"))
}

const FILTER_TEXT_MAX: usize = 1000;
const FILTER_LIST_MAX: usize = 1000;

/// `cards_search` and views: validation settled by contract errata 32: the text is
/// at most 1,000 characters and each list at most 1,000 entries.
pub(crate) fn validate_filter(filter: &CardFilter) -> Result<(), CoreError> {
    if filter
        .text
        .as_ref()
        .is_some_and(|t| t.chars().count() > FILTER_TEXT_MAX)
    {
        return Err(invalid("text", "is too long"));
    }
    let too_long = |len: Option<usize>| len.is_some_and(|n| n > FILTER_LIST_MAX);
    if too_long(filter.tag_ids.as_ref().map(Vec::len))
        || too_long(filter.states.as_ref().map(Vec::len))
        || too_long(filter.models.as_ref().map(Vec::len))
        || too_long(filter.repositories.as_ref().map(Vec::len))
        || too_long(filter.board_ids.as_ref().map(Vec::len))
    {
        return Err(invalid("filter", "a list is too long"));
    }
    Ok(())
}

fn non_empty<T>(list: &Option<Vec<T>>) -> Option<&Vec<T>> {
    list.as_ref().filter(|l| !l.is_empty())
}

impl Inner {
    /// The cards a filter selects, in card order (`commands.md` section 3). An empty list in
    /// the filter means "no constraint". States and `endedWithinMs` use the live copy.
    pub(crate) fn cards_matching(
        &self,
        ctx: &ReadCtx,
        filter: &CardFilter,
    ) -> Result<Vec<CardSummary>, CoreError> {
        validate_filter(filter)?;
        let include_archived = filter.include_archived.unwrap_or(false);
        let rows = self.db(|s| {
            s.cards_list(CardQuery {
                board_id: None,
                include_archived,
            })
        })?;
        let text = filter
            .text
            .as_ref()
            // A substring, not trimmed (`commands.md` section 3: "case-insensitive substring").
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty());
        let now = self.now();
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|row| {
                let state = ctx
                    .live
                    .get(&row.id)
                    .map_or(row.status.state, |l| l.status.state);
                let since = ctx
                    .live
                    .get(&row.id)
                    .map_or(row.status.since, |l| l.status.since);
                if let Some(boards) = non_empty(&filter.board_ids)
                    && !boards.contains(&row.board_id)
                {
                    return false;
                }
                if let Some(text) = &text
                    && !row.title.to_lowercase().contains(text)
                    && !row.draft_prompt.to_lowercase().contains(text)
                {
                    return false;
                }
                if let Some(models) = non_empty(&filter.models) {
                    let wanted: Vec<String> = models.iter().map(|m| m.to_lowercase()).collect();
                    let by_card = row.model.as_ref().map(|m| m.to_lowercase());
                    let by_cli = row.resolved_model.as_ref().map(|m| m.id.to_lowercase());
                    if !by_card
                        .iter()
                        .chain(by_cli.iter())
                        .any(|m| wanted.contains(m))
                    {
                        return false;
                    }
                }
                if let Some(states) = non_empty(&filter.states)
                    && !states.contains(&state)
                {
                    return false;
                }
                if let Some(flagged) = filter.flagged
                    && row.flagged != flagged
                {
                    return false;
                }
                if let Some(window) = filter.ended_within_ms {
                    let ended = ended_like(state);
                    let window = i64::try_from(window).unwrap_or(i64::MAX);
                    if !ended || now.saturating_sub(since) > window {
                        return false;
                    }
                }
                true
            })
            .collect();
        let mut cards = self.summaries(ctx, rows)?;
        if let Some(tags) = non_empty(&filter.tag_ids) {
            let all = filter.tag_mode == Some(TagMode::All);
            cards.retain(|c| {
                if all {
                    tags.iter().all(|t| c.tag_ids.contains(t))
                } else {
                    tags.iter().any(|t| c.tag_ids.contains(t))
                }
            });
        }
        if let Some(repos) = non_empty(&filter.repositories) {
            cards.retain(|c| c.repository_paths.iter().any(|p| repos.contains(p)));
        }
        sort_card_order(&mut cards);
        Ok(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(clean_name("  hi  ", "name", 5).unwrap(), "hi");
        assert!(clean_name("   ", "name", 5).is_err());
        assert!(clean_name("abcdef", "name", 5).is_err());
        assert_eq!(clean_name("日本語", "name", 3).unwrap(), "日本語");
    }

    #[test]
    fn colours() {
        assert!(valid_color("#0a1b2c"));
        assert!(!valid_color("#0A1B2C"));
        assert!(!valid_color("0a1b2c"));
        assert!(!valid_color("#0a1b2"));
        assert!(!valid_color("#0a1b2g"));
    }

    #[test]
    fn branch_names() {
        for good in ["main", "feature/x-1", "switchyard/fix_it", "a.b"] {
            assert!(valid_branch_name(good), "{good}");
        }
        for bad in [
            "", "-x", "a..b", "a b", "a~b", "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b", "x/", "x.",
            "x.lock", "a//b", "@", "a@{b", ".x", "a/.b", "/a",
        ] {
            assert!(!valid_branch_name(bad), "{bad}");
        }
    }
}
