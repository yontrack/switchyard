//! The directories of a card that follows its board (`commands.md` section 4.4, "Board
//! selection"). Pure: the same inputs always give the same rows, and nothing here touches the
//! database or git.

use switchyard_model::{BoardRepository, DirectoryMode, DirectoryRole};
use switchyard_store::DirectoryRow;
use switchyard_worktree::card_branch_name;

/// The directories of a card that follows its board and has no session yet.
///
/// - `repositories` are the board's, in board order; `selected` holds the repository IDs the
///   card has checked (any order; IDs that are not on the board are ignored).
/// - The primary directory is the board's primary repository if it is selected, else the first
///   selected repository in board order. The others are additional, in board order.
/// - Each directory is a `newWorktree` one with the repository's path and base ref, and the
///   branch `branchPrefix + slug(title)`.
/// - Its `id` is the board repository's ID while nothing is stored for it. A `stored` row that
///   holds a worktree (created by a start that failed later) for a still-selected repository is
///   kept as it is: its ID, path, base ref, branch and worktree. Stored rows without a
///   worktree are recomputed, so the branch follows the title until a worktree exists.
///
/// Primary first, then the additional ones, as the store reads them.
pub(crate) fn resolve_following(
    card_id: &str,
    title: &str,
    repositories: &[BoardRepository],
    selected: &[String],
    stored: &[DirectoryRow],
) -> Vec<DirectoryRow> {
    let chosen: Vec<&BoardRepository> = repositories
        .iter()
        .filter(|r| selected.contains(&r.id))
        .collect();
    let primary_index = chosen.iter().position(|r| r.primary).unwrap_or(0);
    let mut rows = Vec::with_capacity(chosen.len());
    let mut additional = 0u32;
    for (index, repo) in chosen.iter().enumerate() {
        let (role, position) = if index == primary_index {
            (DirectoryRole::Primary, 0)
        } else {
            additional += 1;
            (DirectoryRole::Additional, additional - 1)
        };
        let kept = stored.iter().find(|d| {
            d.worktree_id.is_some() && d.board_repository_id.as_deref() == Some(repo.id.as_str())
        });
        let row = match kept {
            Some(kept) => DirectoryRow {
                role,
                position,
                mode: DirectoryMode::NewWorktree,
                ..kept.clone()
            },
            None => DirectoryRow {
                id: repo.id.clone(),
                card_id: card_id.to_string(),
                role,
                position,
                path: repo.path.clone(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some(card_branch_name(&repo.branch_prefix, title, card_id)),
                base_ref: repo.base_ref.clone(),
                worktree_id: None,
                board_repository_id: Some(repo.id.clone()),
            },
        };
        rows.push(row);
    }
    rows.sort_by_key(|d| (d.role != DirectoryRole::Primary, d.position));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = "0193a5e2-7c4b-7d3a-9f10-aabbccddeeff";

    fn repo(id: &str, position: u32, primary: bool, prefix: &str) -> BoardRepository {
        BoardRepository {
            id: id.into(),
            board_id: "b".into(),
            position,
            path: format!("/repos/{id}"),
            display_name: None,
            base_ref: (id == "r2").then(|| "develop".to_string()),
            branch_prefix: prefix.into(),
            primary,
        }
    }

    fn board() -> Vec<BoardRepository> {
        vec![
            repo("r1", 0, false, "sy/"),
            repo("r2", 1, true, "feat/"),
            repo("r3", 2, false, ""),
        ]
    }

    fn ids(rows: &[DirectoryRow]) -> Vec<(&str, DirectoryRole, u32)> {
        rows.iter()
            .map(|d| (d.id.as_str(), d.role, d.position))
            .collect()
    }

    fn sel(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn the_board_primary_is_primary_when_selected_and_the_others_follow_in_board_order() {
        let rows = resolve_following(CARD, "Fix it", &board(), &sel(&["r3", "r1", "r2"]), &[]);
        assert_eq!(
            ids(&rows),
            [
                ("r2", DirectoryRole::Primary, 0),
                ("r1", DirectoryRole::Additional, 0),
                ("r3", DirectoryRole::Additional, 1),
            ]
        );
    }

    #[test]
    fn without_the_primary_selected_the_first_selected_in_board_order_leads() {
        let rows = resolve_following(CARD, "Fix it", &board(), &sel(&["r3", "r1"]), &[]);
        assert_eq!(
            ids(&rows),
            [
                ("r1", DirectoryRole::Primary, 0),
                ("r3", DirectoryRole::Additional, 0),
            ]
        );
        // The same when the board has no primary at all.
        let mut no_primary = board();
        no_primary[1].primary = false;
        let rows = resolve_following(CARD, "Fix it", &no_primary, &sel(&["r2", "r3"]), &[]);
        assert_eq!(rows[0].id, "r2");
        assert_eq!(rows[0].role, DirectoryRole::Primary);
    }

    #[test]
    fn nothing_selected_means_no_directory_and_foreign_ids_are_ignored() {
        assert!(resolve_following(CARD, "t", &board(), &[], &[]).is_empty());
        assert!(resolve_following(CARD, "t", &board(), &sel(&["x9"]), &[]).is_empty());
        assert!(resolve_following(CARD, "t", &[], &sel(&["r1"]), &[]).is_empty());
    }

    #[test]
    fn each_directory_takes_its_repository_settings_and_the_shared_slug() {
        let rows = resolve_following(
            CARD,
            "Fix the Login",
            &board(),
            &sel(&["r1", "r2", "r3"]),
            &[],
        );
        let by_id = |id: &str| rows.iter().find(|d| d.id == id).unwrap();
        assert_eq!(by_id("r1").branch_name.as_deref(), Some("sy/fix-the-login"));
        assert_eq!(
            by_id("r2").branch_name.as_deref(),
            Some("feat/fix-the-login")
        );
        assert_eq!(by_id("r3").branch_name.as_deref(), Some("fix-the-login"));
        assert_eq!(by_id("r2").base_ref.as_deref(), Some("develop"));
        assert_eq!(by_id("r1").base_ref, None);
        assert_eq!(by_id("r1").path, "/repos/r1");
        for d in &rows {
            assert_eq!(d.mode, DirectoryMode::NewWorktree);
            assert_eq!(d.board_repository_id.as_deref(), Some(d.id.as_str()));
            assert_eq!(d.card_id, CARD);
            assert_eq!(d.worktree_id, None);
        }
    }

    #[test]
    fn an_empty_title_gets_the_card_name() {
        let rows = resolve_following(CARD, "", &board(), &sel(&["r1"]), &[]);
        assert_eq!(rows[0].branch_name.as_deref(), Some("sy/card-0193a5e2"));
    }

    fn stored(id: &str, repo: Option<&str>, worktree: Option<&str>, branch: &str) -> DirectoryRow {
        DirectoryRow {
            id: id.into(),
            card_id: CARD.into(),
            role: DirectoryRole::Additional,
            position: 7,
            path: format!("/stored/{id}"),
            mode: DirectoryMode::NewWorktree,
            branch_name: Some(branch.into()),
            base_ref: Some("old".into()),
            worktree_id: worktree.map(str::to_string),
            board_repository_id: repo.map(str::to_string),
        }
    }

    #[test]
    fn a_stored_row_with_a_worktree_is_kept_for_a_still_selected_repository() {
        let rows = resolve_following(
            CARD,
            "New title",
            &board(),
            &sel(&["r1", "r2"]),
            &[
                stored("d1", Some("r1"), Some("w1"), "sy/old-title-2"),
                stored("d2", Some("r2"), None, "feat/old-title"),
                stored("d3", Some("r3"), Some("w3"), "old"),
            ],
        );
        assert_eq!(rows.len(), 2);
        // r2 is the board primary and has no worktree: recomputed from the new title.
        assert_eq!(rows[0].id, "r2");
        assert_eq!(rows[0].branch_name.as_deref(), Some("feat/new-title"));
        assert_eq!(rows[0].worktree_id, None);
        // r1 keeps its stored identity, branch and worktree; the role follows the selection.
        assert_eq!(rows[1].id, "d1");
        assert_eq!(rows[1].branch_name.as_deref(), Some("sy/old-title-2"));
        assert_eq!(rows[1].worktree_id.as_deref(), Some("w1"));
        assert_eq!(rows[1].path, "/stored/d1");
        assert_eq!(rows[1].role, DirectoryRole::Additional);
        assert_eq!(rows[1].position, 0);
        // r3 is not selected any more: its stored row is dropped.
        assert!(rows.iter().all(|d| d.id != "d3"));
    }

    #[test]
    fn a_kept_row_can_become_the_primary() {
        let rows = resolve_following(
            CARD,
            "t",
            &board(),
            &sel(&["r1", "r3"]),
            &[stored("d3", Some("r3"), Some("w3"), "kept")],
        );
        assert_eq!(ids(&rows)[0], ("r1", DirectoryRole::Primary, 0));
        assert_eq!(ids(&rows)[1], ("d3", DirectoryRole::Additional, 0));
    }

    #[test]
    fn a_stored_row_of_another_board_or_without_a_link_is_not_reused() {
        let rows = resolve_following(
            CARD,
            "t",
            &board(),
            &sel(&["r1"]),
            &[stored("d9", None, Some("w9"), "explicit")],
        );
        assert_eq!(rows[0].id, "r1");
        assert_eq!(rows[0].worktree_id, None);
    }

    #[test]
    fn it_is_deterministic() {
        let a = resolve_following(CARD, "Same", &board(), &sel(&["r1", "r3"]), &[]);
        let b = resolve_following(CARD, "Same", &board(), &sel(&["r3", "r1"]), &[]);
        assert_eq!(a, b);
    }
}
