//! Board repositories and the card selection (`commands.md` sections 4.2 and 4.4, issue #4),
//! with real git repositories and the production `GitWorktreeOps`.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;

fn code<T: std::fmt::Debug>(result: Result<T, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn canon(p: impl AsRef<Path>) -> PathBuf {
    std::fs::canonicalize(p).unwrap()
}

fn input(path: &Path) -> BoardRepositoryInput {
    BoardRepositoryInput {
        path: path.to_string_lossy().into_owned(),
        display_name: None,
        base_ref: None,
        branch_prefix: None,
        primary: None,
    }
}

async fn board_with(h: &Harness, repos: Vec<BoardRepositoryInput>) -> (Board, Column) {
    let board = h
        .core()
        .board_create(BoardCreateRequest {
            name: "B".into(),
            repositories: Some(repos),
        })
        .await
        .unwrap();
    let column = h
        .core()
        .column_create(ColumnCreateRequest {
            board_id: board.id.clone(),
            name: "Todo".into(),
            to_index: None,
        })
        .await
        .unwrap();
    (board, column)
}

fn repo_dir(h: &Harness, name: &str) -> PathBuf {
    let dir = h.tmp.path().join(name);
    init_repo(&dir);
    dir
}

async fn new_card(h: &Harness, board: &Board, column: &Column, title: &str) -> CardDetail {
    h.core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: title.into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: None,
        })
        .await
        .unwrap()
}

async fn get(h: &Harness, id: &str) -> CardDetail {
    h.core()
        .card_get(CardGetRequest { card_id: id.into() })
        .await
        .unwrap()
}

async fn select(h: &Harness, card: &str, ids: &[&str]) -> Result<CardDetail, CoreError> {
    h.core()
        .card_set_repositories(CardSetRepositoriesRequest {
            card_id: card.into(),
            repository_ids: ids.iter().map(|s| (*s).to_string()).collect(),
        })
        .await
}

async fn rename(h: &Harness, id: &str, title: &str) -> Result<CardDetail, CoreError> {
    h.core()
        .card_update(CardUpdateRequest {
            card_id: id.into(),
            patch: CardPatch {
                title: Some(title.into()),
                ..Default::default()
            },
        })
        .await
}

fn dir_paths(card: &CardDetail) -> Vec<(DirectoryRole, String)> {
    card.directories
        .iter()
        .map(|d| (d.role, d.effective_path.clone()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn repositories_are_added_updated_reordered_flagged_and_removed() {
    let h = Harness::new().await;
    let (a, b, c) = (repo_dir(&h, "a"), repo_dir(&h, "b"), repo_dir(&h, "c"));
    let (board, _col) = board_with(&h, vec![]).await;
    assert!(board.repositories.is_empty());
    let mut last = board.updated_at;
    let mut bumped = |board: &Board| {
        assert!(board.updated_at > last, "updatedAt is bumped");
        last = board.updated_at;
    };

    // A folder inside the repository is stored as its top level.
    std::fs::create_dir_all(a.join("sub/dir")).unwrap();
    h.clock.advance(1000).await;
    let board = h
        .core()
        .board_repository_add(BoardRepositoryAddRequest {
            board_id: board.id.clone(),
            repository: BoardRepositoryInput {
                path: a.join("sub/dir").to_string_lossy().into_owned(),
                display_name: Some("  Alpha  ".into()),
                base_ref: Some("  ".into()),
                branch_prefix: None,
                primary: Some(true),
            },
        })
        .await
        .unwrap();
    bumped(&board);
    let r1 = board.repositories[0].clone();
    assert_eq!(canon(&r1.path), canon(&a));
    assert_eq!(r1.display_name.as_deref(), Some("Alpha"));
    assert_eq!(r1.base_ref, None);
    assert_eq!(r1.branch_prefix, "sy/");
    assert!(r1.primary);

    for dir in [&b, &c] {
        h.clock.advance(1000).await;
        let board = h
            .core()
            .board_repository_add(BoardRepositoryAddRequest {
                board_id: board.id.clone(),
                repository: input(dir),
            })
            .await
            .unwrap();
        bumped(&board);
    }
    let board = h
        .core()
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap()
        .board;
    assert_eq!(board.repositories.len(), 3);
    let ids: Vec<String> = board.repositories.iter().map(|r| r.id.clone()).collect();
    assert_eq!(
        board
            .repositories
            .iter()
            .map(|r| r.position)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );

    // The same folder twice on one board is allowed.
    let twice = h
        .core()
        .board_repository_add(BoardRepositoryAddRequest {
            board_id: board.id.clone(),
            repository: input(&c),
        })
        .await
        .unwrap();
    assert_eq!(twice.repositories.len(), 4);
    h.core()
        .board_repository_remove(BoardRepositoryRemoveRequest {
            repository_id: twice.repositories[3].id.clone(),
        })
        .await
        .unwrap();

    // Update: tri-state patch and prefix check.
    h.clock.advance(1000).await;
    let updated = h
        .core()
        .board_repository_update(BoardRepositoryUpdateRequest {
            repository_id: ids[1].clone(),
            patch: BoardRepositoryPatch {
                display_name: Some(Some("Beta".into())),
                base_ref: Some(Some("main".into())),
                branch_prefix: Some("feature/".into()),
            },
        })
        .await
        .unwrap();
    bumped(&updated);
    assert_eq!(updated.repositories[1].branch_prefix, "feature/");
    let cleared = h
        .core()
        .board_repository_update(BoardRepositoryUpdateRequest {
            repository_id: ids[1].clone(),
            patch: BoardRepositoryPatch {
                display_name: Some(None),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(cleared.repositories[1].display_name, None);
    assert_eq!(cleared.repositories[1].base_ref.as_deref(), Some("main"));
    let empty_prefix = h
        .core()
        .board_repository_update(BoardRepositoryUpdateRequest {
            repository_id: ids[1].clone(),
            patch: BoardRepositoryPatch {
                branch_prefix: Some(String::new()),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(empty_prefix.repositories[1].branch_prefix, "");
    for bad in ["a..b/", "sp ace/", "x~", "/lead"] {
        let e = h
            .core()
            .board_repository_update(BoardRepositoryUpdateRequest {
                repository_id: ids[1].clone(),
                patch: BoardRepositoryPatch {
                    branch_prefix: Some(bad.into()),
                    ..Default::default()
                },
            })
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidArgument, "{bad}");
    }
    assert_eq!(
        code(
            h.core()
                .board_repository_update(BoardRepositoryUpdateRequest {
                    repository_id: "nope".into(),
                    patch: BoardRepositoryPatch::default()
                })
                .await
        ),
        ErrorCode::NotFound
    );

    // Reorder, primary.
    h.clock.advance(1000).await;
    let reordered = h
        .core()
        .board_repository_reorder(BoardRepositoryReorderRequest {
            repository_id: ids[2].clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    bumped(&reordered);
    let order: Vec<&str> = reordered
        .repositories
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(order, [&ids[2], &ids[0], &ids[1]]);
    h.clock.advance(1000).await;
    let flagged = h
        .core()
        .board_repository_set_primary(BoardRepositorySetPrimaryRequest {
            board_id: board.id.clone(),
            repository_id: Some(ids[1].clone()),
        })
        .await
        .unwrap();
    bumped(&flagged);
    assert_eq!(
        flagged
            .repositories
            .iter()
            .filter(|r| r.primary)
            .map(|r| r.id.clone())
            .collect::<Vec<_>>(),
        [ids[1].clone()]
    );
    let none = h
        .core()
        .board_repository_set_primary(BoardRepositorySetPrimaryRequest {
            board_id: board.id.clone(),
            repository_id: None,
        })
        .await
        .unwrap();
    assert!(none.repositories.iter().all(|r| !r.primary));
    let other = board_with(&h, vec![input(&a)]).await.0;
    assert_eq!(
        code(
            h.core()
                .board_repository_set_primary(BoardRepositorySetPrimaryRequest {
                    board_id: board.id.clone(),
                    repository_id: Some(other.repositories[0].id.clone()),
                })
                .await
        ),
        ErrorCode::NotFound,
        "a repository of another board"
    );

    // Remove: positions are renumbered.
    h.clock.advance(1000).await;
    let removed = h
        .core()
        .board_repository_remove(BoardRepositoryRemoveRequest {
            repository_id: ids[2].clone(),
        })
        .await
        .unwrap();
    bumped(&removed);
    assert_eq!(
        removed
            .repositories
            .iter()
            .map(|r| r.position)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        code(
            h.core()
                .board_repository_remove(BoardRepositoryRemoveRequest {
                    repository_id: ids[2].clone()
                })
                .await
        ),
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_is_not_a_git_repository_is_refused() {
    let h = Harness::new().await;
    let plain = h.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let repo = repo_dir(&h, "ok");
    let (board, _) = board_with(&h, vec![]).await;
    let add = |p: PathBuf| BoardRepositoryAddRequest {
        board_id: board.id.clone(),
        repository: input(&p),
    };
    assert_eq!(
        code(h.core().board_repository_add(add(plain.clone())).await),
        ErrorCode::NotAGitRepository
    );
    assert_eq!(
        code(
            h.core()
                .board_repository_add(add(h.tmp.path().join("missing")))
                .await
        ),
        ErrorCode::DirectoryNotFound
    );
    assert_eq!(
        code(
            h.core()
                .board_repository_add(BoardRepositoryAddRequest {
                    board_id: "nope".into(),
                    repository: input(&repo)
                })
                .await
        ),
        ErrorCode::NotFound
    );
    let mut bad_prefix = input(&repo);
    bad_prefix.branch_prefix = Some("a b/".into());
    assert_eq!(
        code(
            h.core()
                .board_repository_add(BoardRepositoryAddRequest {
                    board_id: board.id.clone(),
                    repository: bad_prefix
                })
                .await
        ),
        ErrorCode::InvalidArgument
    );
    // board_create validates everything first and creates nothing on a failure.
    let before = h
        .core()
        .boards_list(BoardsListRequest {
            include_archived: None,
        })
        .await
        .unwrap()
        .len();
    for inputs in [
        vec![input(&repo), input(&plain)],
        vec![
            BoardRepositoryInput {
                primary: Some(true),
                ..input(&repo)
            },
            BoardRepositoryInput {
                primary: Some(true),
                ..input(&repo)
            },
        ],
    ] {
        let e = h
            .core()
            .board_create(BoardCreateRequest {
                name: "X".into(),
                repositories: Some(inputs),
            })
            .await
            .unwrap_err();
        assert!(matches!(
            e.code,
            ErrorCode::NotAGitRepository | ErrorCode::InvalidArgument
        ));
    }
    let after = h
        .core()
        .boards_list(BoardsListRequest {
            include_archived: None,
        })
        .await
        .unwrap()
        .len();
    assert_eq!(before, after);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_card_checks_the_primary_and_its_directories_are_computed() {
    let h = Harness::new().await;
    let (a, b) = (repo_dir(&h, "a"), repo_dir(&h, "b"));
    let mut second = input(&b);
    second.primary = Some(true);
    second.branch_prefix = Some("feat/".into());
    second.base_ref = Some("main".into());
    let (board, column) = board_with(&h, vec![input(&a), second]).await;
    let (ra, rb) = (board.repositories[0].clone(), board.repositories[1].clone());

    let card = new_card(&h, &board, &column, "Fix the Login").await;
    assert!(card.uses_board_repositories);
    assert_eq!(card.directories.len(), 1);
    let d = &card.directories[0];
    assert_eq!(d.role, DirectoryRole::Primary);
    assert_eq!(d.id, rb.id);
    assert_eq!(d.board_repository_id.as_deref(), Some(rb.id.as_str()));
    assert_eq!(d.mode, DirectoryMode::NewWorktree);
    assert_eq!(d.branch_name.as_deref(), Some("feat/fix-the-login"));
    assert_eq!(d.base_ref.as_deref(), Some("main"));
    assert_eq!(card.branch_name.as_deref(), Some("feat/fix-the-login"));
    assert_eq!(card.primary_path.as_deref(), Some(rb.path.as_str()));

    // Both checked: the board primary leads, the other is additional.
    let both = select(&h, &card.id, &[&ra.id, &rb.id]).await.unwrap();
    assert_eq!(
        both.directories[0].board_repository_id.as_deref(),
        Some(rb.id.as_str())
    );
    assert_eq!(both.directories[1].role, DirectoryRole::Additional);
    assert_eq!(
        both.directories[1].branch_name.as_deref(),
        Some("sy/fix-the-login")
    );
    assert_eq!(both.summary.repository_paths.len(), 2);

    // Nothing checked.
    let none = select(&h, &card.id, &[]).await.unwrap();
    assert!(none.directories.is_empty());
    assert_eq!(none.primary_path, None);
    assert_eq!(none.branch_name, None);

    // Another board's repository, and both explicit lists.
    let (other, ocol) = board_with(&h, vec![input(&a)]).await;
    assert_eq!(
        code(select(&h, &card.id, &[&other.repositories[0].id]).await),
        ErrorCode::NotFound
    );
    let mut req = new_card_req(&board, &column);
    req.repository_ids = Some(vec![other.repositories[0].id.clone()]);
    assert_eq!(code(h.core().card_create(req).await), ErrorCode::NotFound);
    let mut req = new_card_req(&board, &column);
    req.repository_ids = Some(vec![]);
    req.directories = Some(vec![]);
    assert_eq!(
        code(h.core().card_create(req).await),
        ErrorCode::InvalidArgument
    );
    let mut req = new_card_req(&board, &column);
    req.repository_ids = Some(vec![]);
    assert!(
        h.core()
            .card_create(req)
            .await
            .unwrap()
            .directories
            .is_empty()
    );
    let _ = ocol;
    h.finish().await;
}

fn new_card_req(board: &Board, column: &Column) -> CardCreateRequest {
    CardCreateRequest {
        remote_control: None,
        board_id: board.id.clone(),
        column_id: column.id.clone(),
        title: "t".into(),
        model: None,
        permission_mode: None,
        to_index: None,
        draft_prompt: None,
        agent: None,
        generic_command: None,
        color: None,
        tag_ids: None,
        repository_ids: None,
        directories: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn starting_with_the_primary_unchecked_uses_the_first_checked_in_board_order() {
    let h = Harness::new().await;
    let (a, b, c) = (repo_dir(&h, "a"), repo_dir(&h, "b"), repo_dir(&h, "c"));
    let mut primary = input(&b);
    primary.primary = Some(true);
    let (board, column) = board_with(&h, vec![input(&a), primary, input(&c)]).await;
    let ids: Vec<String> = board.repositories.iter().map(|r| r.id.clone()).collect();
    let card = new_card(&h, &board, &column, "Do it").await;
    // Uncheck the primary; check the third and the first.
    select(&h, &card.id, &[&ids[2], &ids[0]]).await.unwrap();
    h.start(&card.id).await;
    let started = get(&h, &card.id).await;
    assert_eq!(started.directories.len(), 2);
    let primary = &started.directories[0];
    assert_eq!(primary.role, DirectoryRole::Primary);
    assert_eq!(
        primary.board_repository_id.as_deref(),
        Some(ids[0].as_str())
    );
    let wt = primary.worktree.as_ref().expect("a worktree was created");
    assert_eq!(wt.branch, "sy/do-it");
    assert_eq!(started.primary_path.as_deref(), Some(wt.path.as_str()));
    let extra = &started.directories[1];
    assert_eq!(extra.role, DirectoryRole::Additional);
    assert_eq!(extra.board_repository_id.as_deref(), Some(ids[2].as_str()));
    assert!(extra.worktree.is_some());
    assert_eq!(canon(&wt.repo_path), canon(&a));
    // The stored directories got their own IDs, not the repositories'.
    assert!(ids.iter().all(|i| *i != primary.id));
    // Frozen: a rename and a change of the board no longer reach the card.
    rename(&h, &card.id, "Another name").await.unwrap();
    h.core()
        .board_repository_set_primary(BoardRepositorySetPrimaryRequest {
            board_id: board.id.clone(),
            repository_id: Some(ids[2].clone()),
        })
        .await
        .unwrap();
    let later = get(&h, &card.id).await;
    assert_eq!(later.directories, started.directories);
    assert_eq!(later.branch_name.as_deref(), Some("sy/do-it"));
    // Removing a repository does not affect the started card; the link becomes null.
    h.core()
        .board_repository_remove(BoardRepositoryRemoveRequest {
            repository_id: ids[0].clone(),
        })
        .await
        .unwrap();
    let after = get(&h, &card.id).await;
    assert_eq!(after.directories.len(), 2);
    assert_eq!(after.directories[0].board_repository_id, None);
    assert_eq!(
        after.directories[0].worktree,
        started.directories[0].worktree
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_branch_follows_the_title_until_the_first_start() {
    let h = Harness::new().await;
    let a = repo_dir(&h, "a");
    let mut r = input(&a);
    r.primary = Some(true);
    let (board, column) = board_with(&h, vec![r]).await;
    let card = new_card(&h, &board, &column, "First title").await;
    assert_eq!(card.branch_name.as_deref(), Some("sy/first-title"));
    let renamed = rename(&h, &card.id, "Café Ünïcode 🎉").await.unwrap();
    assert_eq!(renamed.branch_name.as_deref(), Some("sy/cafe-unicode"));
    assert_eq!(
        renamed.directories[0].branch_name.as_deref(),
        Some("sy/cafe-unicode")
    );
    let blank = rename(&h, &card.id, "🎉").await.unwrap();
    assert_eq!(
        blank.branch_name,
        Some(format!("sy/card-{}", &card.id[..8]))
    );
    // The board's summary shows it too.
    let view = h
        .core()
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(view.cards[0].branch_name, blank.branch_name);
    rename(&h, &card.id, "Final").await.unwrap();
    h.start(&card.id).await;
    let started = get(&h, &card.id).await;
    assert_eq!(started.branch_name.as_deref(), Some("sy/final"));
    rename(&h, &card.id, "After start").await.unwrap();
    assert_eq!(
        get(&h, &card.id).await.branch_name.as_deref(),
        Some("sy/final")
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_existing_branch_gets_a_numeric_suffix_stored_on_the_directory() {
    let h = Harness::new().await;
    let a = repo_dir(&h, "a");
    sh(&a, &["branch", "sy/taken"]);
    sh(&a, &["branch", "sy/taken-2"]);
    let mut r = input(&a);
    r.primary = Some(true);
    let (board, column) = board_with(&h, vec![r]).await;
    let card = new_card(&h, &board, &column, "Taken").await;
    // Computed as is until the start.
    assert_eq!(card.branch_name.as_deref(), Some("sy/taken"));
    h.start(&card.id).await;
    let started = get(&h, &card.id).await;
    assert_eq!(
        started.directories[0].branch_name.as_deref(),
        Some("sy/taken-3")
    );
    assert_eq!(
        started.directories[0].worktree.as_ref().unwrap().branch,
        "sy/taken-3"
    );
    assert_eq!(started.branch_name.as_deref(), Some("sy/taken-3"));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_repository_listed_twice_gets_two_branches_in_one_start() {
    let h = Harness::new().await;
    let a = repo_dir(&h, "a");
    let mut first = input(&a);
    first.primary = Some(true);
    let (board, column) = board_with(&h, vec![first, input(&a)]).await;
    let card = new_card(&h, &board, &column, "Twice").await;
    let ids: Vec<&str> = board.repositories.iter().map(|r| r.id.as_str()).collect();
    select(&h, &card.id, &ids).await.unwrap();
    h.start(&card.id).await;
    let started = get(&h, &card.id).await;
    let branches: Vec<_> = started
        .directories
        .iter()
        .map(|d| d.worktree.as_ref().unwrap().branch.clone())
        .collect();
    assert_eq!(
        branches,
        vec!["sy/twice".to_string(), "sy/twice-2".to_string()]
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_board_with_no_repository_or_nothing_checked_cannot_start() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = new_card(&h, &board, &column, "x").await;
    assert!(card.directories.is_empty());
    let e = h
        .core()
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    assert!(matches!(
        e.details.as_deref(),
        Some(ErrorDetails::Validation { field, reason }) if field == "directories" && reason == "noPrimaryDirectory"
    ));
    let repo = repo_dir(&h, "a");
    let board = h
        .core()
        .board_repository_add(BoardRepositoryAddRequest {
            board_id: board.id.clone(),
            repository: input(&repo),
        })
        .await
        .unwrap();
    // Nothing checked yet (the board had no primary when the card was made).
    let e = h
        .core()
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    select(&h, &card.id, &[&board.repositories[0].id])
        .await
        .unwrap();
    h.start(&card.id).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_with_explicit_directories_starts_in_place_and_can_switch() {
    let h = Harness::new().await;
    let repo = repo_dir(&h, "a");
    let (board, column) = board_with(&h, vec![input(&repo)]).await;
    let legacy = h.card_in(&board, &column, "Legacy", &h.work).await;
    assert!(!legacy.uses_board_repositories);
    assert_eq!(legacy.directories[0].mode, DirectoryMode::InPlace);
    assert_eq!(legacy.directories[0].board_repository_id, None);
    assert_eq!(legacy.branch_name, None);

    let started = h.card_in(&board, &column, "Legacy two", &h.work).await;
    h.start(&started.id).await;
    let after = get(&h, &started.id).await;
    assert_eq!(
        after.directories[0].effective_path,
        h.work.to_string_lossy()
    );
    assert!(after.directories[0].worktree.is_none());
    // A card with a session cannot switch.
    assert_eq!(
        code(select(&h, &started.id, &[]).await),
        ErrorCode::InvalidState
    );

    // The draft switches: explicit directories are discarded and it follows the board.
    let switched = select(&h, &legacy.id, &[&board.repositories[0].id])
        .await
        .unwrap();
    assert!(switched.uses_board_repositories);
    assert_eq!(switched.directories.len(), 1);
    assert_eq!(switched.directories[0].mode, DirectoryMode::NewWorktree);
    assert_eq!(
        switched.directories[0].branch_name.as_deref(),
        Some("sy/legacy")
    );
    // card_set_directories makes it explicit again.
    let back = h
        .core()
        .card_set_directories(CardSetDirectoriesRequest {
            card_id: legacy.id.clone(),
            directories: vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: h.work.to_string_lossy().into_owned(),
                mode: DirectoryMode::InPlace,
                branch_name: None,
                base_ref: None,
            }],
        })
        .await
        .unwrap();
    assert!(!back.uses_board_repositories);
    assert_eq!(
        dir_paths(&back),
        [(
            DirectoryRole::Primary,
            h.work.to_string_lossy().into_owned()
        )]
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_repository_unchecks_it_on_drafts_and_events_name_the_cards() {
    let h = Harness::new().await;
    let (a, b) = (repo_dir(&h, "a"), repo_dir(&h, "b"));
    let mut first = input(&a);
    first.primary = Some(true);
    let (board, column) = board_with(&h, vec![first, input(&b)]).await;
    let ids: Vec<String> = board.repositories.iter().map(|r| r.id.clone()).collect();
    let draft = new_card(&h, &board, &column, "Draft").await;
    select(&h, &draft.id, &[&ids[0], &ids[1]]).await.unwrap();
    let started = new_card(&h, &board, &column, "Started").await;
    h.start(&started.id).await;
    let explicit = h.card_in(&board, &column, "Explicit", &h.work).await;

    h.events.clear();
    h.core()
        .board_repository_remove(BoardRepositoryRemoveRequest {
            repository_id: ids[0].clone(),
        })
        .await
        .unwrap();
    let changed = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::DataChanged(d) if d.changes.iter().any(|c| c.entity == DataEntity::Board)))
        .await;
    let CoreEvent::DataChanged(event) = changed else {
        unreachable!()
    };
    let boards: Vec<_> = event
        .changes
        .iter()
        .filter(|c| c.entity == DataEntity::Board)
        .collect();
    assert_eq!(boards[0].ids, std::slice::from_ref(&board.id));
    assert_eq!(boards[0].op, DataChangeOp::Upsert);
    let cards: Vec<_> = event
        .changes
        .iter()
        .filter(|c| c.entity == DataEntity::Card)
        .collect();
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].ids,
        std::slice::from_ref(&draft.id),
        "only drafts that follow the board"
    );
    assert!(!cards[0].ids.contains(&started.id) && !cards[0].ids.contains(&explicit.id));

    let draft = get(&h, &draft.id).await;
    assert_eq!(draft.directories.len(), 1);
    assert_eq!(
        draft.directories[0].board_repository_id.as_deref(),
        Some(ids[1].as_str())
    );
    // The remaining one is now the first checked, hence primary.
    assert_eq!(draft.directories[0].role, DirectoryRole::Primary);
    let started = get(&h, &started.id).await;
    assert_eq!(started.directories.len(), 1);
    assert_eq!(started.directories[0].board_repository_id, None);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_a_draft_to_another_board_resets_its_selection() {
    let h = Harness::new().await;
    let (a, b) = (repo_dir(&h, "a"), repo_dir(&h, "b"));
    let mut pa = input(&a);
    pa.primary = Some(true);
    let (board1, col1) = board_with(&h, vec![pa, input(&b)]).await;
    let mut pb = input(&b);
    pb.primary = Some(true);
    let (board2, col2) = board_with(&h, vec![pb]).await;
    let (board3, col3) = board_with(&h, vec![input(&a)]).await;
    let ids1: Vec<String> = board1.repositories.iter().map(|r| r.id.clone()).collect();
    let card = new_card(&h, &board1, &col1, "Mover").await;
    select(&h, &card.id, &[&ids1[0], &ids1[1]]).await.unwrap();

    let moved = h
        .core()
        .card_move(CardMoveRequest {
            card_id: card.id.clone(),
            to_board_id: board2.id.clone(),
            to_column_id: col2.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(
        moved.primary_path.as_deref(),
        Some(board2.repositories[0].path.as_str())
    );
    let detail = get(&h, &card.id).await;
    assert_eq!(detail.directories.len(), 1);
    assert_eq!(
        detail.directories[0].board_repository_id.as_deref(),
        Some(board2.repositories[0].id.as_str())
    );
    // A board with no primary leaves nothing checked.
    let moved = h
        .core()
        .card_move(CardMoveRequest {
            card_id: card.id.clone(),
            to_board_id: board3.id.clone(),
            to_column_id: col3.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(moved.primary_path, None);
    assert!(get(&h, &card.id).await.directories.is_empty());
    h.finish().await;
}
