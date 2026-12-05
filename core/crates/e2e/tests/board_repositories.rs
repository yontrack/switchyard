//! Board repositories end to end (issue #4): cards that follow their board start in new
//! worktrees, with the fake CLI as the agent and real git repositories under a temp tree.
//! Needs the built `switchyard-fake-cli` and `switchyard-relay`.

use switchyard_e2e::rig::Rig;
use switchyard_e2e::run::permit;
use switchyard_model::*;

async fn rig() -> Rig {
    let mut rig = Rig::new(None).await;
    rig.prepare_board().await;
    rig
}

fn input(path: &std::path::Path, primary: bool) -> BoardRepositoryInput {
    BoardRepositoryInput {
        path: path.to_string_lossy().into_owned(),
        display_name: None,
        base_ref: None,
        branch_prefix: None,
        primary: Some(primary),
    }
}

/// A board with `repos`, one column, and a draft card on it that runs `app-quit`.
async fn board_and_card(
    rig: &Rig,
    repos: Vec<BoardRepositoryInput>,
    title: &str,
    repository_ids: impl Fn(&Board) -> Option<Vec<String>>,
) -> (Board, CardDetail) {
    let board = rig
        .core()
        .board_create(BoardCreateRequest {
            name: "Repos".into(),
            repositories: Some(repos),
        })
        .await
        .unwrap();
    let column = rig
        .core()
        .column_create(ColumnCreateRequest {
            board_id: board.id.clone(),
            name: "Work".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let card = rig
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id,
            title: title.into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: Some("@scenario app-quit".into()),
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: repository_ids(&board),
            directories: None,
        })
        .await
        .unwrap();
    (board, card)
}

async fn stop(rig: &Rig, card: &str) {
    rig.core()
        .session_stop(SessionStopRequest {
            card_id: card.to_owned(),
        })
        .await
        .unwrap();
    rig.wait_exits(card, 1).await;
}

/// The primary repository is unchecked: the session runs in the first checked repository's
/// worktree and the other one is an additional directory.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_with_the_primary_unchecked() {
    let _permit = permit().await;
    let rig = rig().await;
    let (a, b, c) = (rig.repo("a"), rig.repo("b"), rig.repo("c"));
    let (board, card) = board_and_card(
        &rig,
        vec![input(&a, false), input(&b, true), input(&c, false)],
        "Add the thing",
        |board| {
            // Check the third and the first; the primary (second) stays unchecked.
            Some(vec![
                board.repositories[2].id.clone(),
                board.repositories[0].id.clone(),
            ])
        },
    )
    .await;
    assert_eq!(card.directories.len(), 2);
    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let running = rig.card(&card.id).await;
    let primary = &running.directories[0];
    assert_eq!(primary.role, DirectoryRole::Primary);
    assert_eq!(
        primary.board_repository_id.as_deref(),
        Some(board.repositories[0].id.as_str())
    );
    let wt = primary.worktree.as_ref().expect("worktree");
    assert_eq!(wt.branch, "sy/add-the-thing");
    assert_eq!(running.primary_path.as_deref(), Some(wt.path.as_str()));
    assert!(std::path::Path::new(&wt.path).is_dir());
    let extra = &running.directories[1];
    assert_eq!(extra.role, DirectoryRole::Additional);
    assert_eq!(
        extra.board_repository_id.as_deref(),
        Some(board.repositories[2].id.as_str())
    );
    assert!(extra.worktree.is_some());
    // The unchecked primary got nothing.
    assert!(rig.card(&card.id).await.directories.len() == 2);
    stop(&rig, &card.id).await;
}

/// A branch of the computed name exists already: the start takes `-2` and stores it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_with_an_existing_branch() {
    let _permit = permit().await;
    let rig = rig().await;
    let a = rig.repo("a");
    rig.git(&a, &["branch", "sy/fix-it"]);
    let (_board, card) = board_and_card(&rig, vec![input(&a, true)], "Fix it", |_| None).await;
    assert_eq!(card.branch_name.as_deref(), Some("sy/fix-it"));
    rig.start(&card.id).await;
    rig.wait_state(&card.id, "running").await;
    let running = rig.card(&card.id).await;
    assert_eq!(running.branch_name.as_deref(), Some("sy/fix-it-2"));
    assert_eq!(
        running.directories[0].worktree.as_ref().unwrap().branch,
        "sy/fix-it-2"
    );
    stop(&rig, &card.id).await;
}

/// A card with explicit directories (created before this change) starts in place; switching
/// it to its board is refused once it has a session and works on a draft.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_legacy_card_starts_in_place_and_a_draft_can_switch() {
    let _permit = permit().await;
    let rig = rig().await;
    let dir = rig.work_dir("plain");
    let legacy = rig.scenario_card("Legacy", "app-quit", &dir).await;
    assert!(!legacy.uses_board_repositories);
    rig.start(&legacy.id).await;
    rig.wait_state(&legacy.id, "running").await;
    let running = rig.card(&legacy.id).await;
    assert_eq!(running.directories[0].mode, DirectoryMode::InPlace);
    assert_eq!(
        running.primary_path.as_deref(),
        Some(dir.to_string_lossy().as_ref())
    );
    assert!(running.directories[0].worktree.is_none());
    let refused = rig
        .core()
        .card_set_repositories(CardSetRepositoriesRequest {
            card_id: legacy.id.clone(),
            repository_ids: vec![],
        })
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidState);
    stop(&rig, &legacy.id).await;

    // A draft of the same kind switches to the board and then runs in a worktree.
    let repo = rig.repo("r");
    let board = rig.board.clone().unwrap();
    let added = rig
        .core()
        .board_repository_add(BoardRepositoryAddRequest {
            board_id: board.id.clone(),
            repository: input(&repo, true),
        })
        .await
        .unwrap();
    let draft = rig.scenario_card("Switch", "app-quit", &dir).await;
    let switched = rig
        .core()
        .card_set_repositories(CardSetRepositoriesRequest {
            card_id: draft.id.clone(),
            repository_ids: vec![added.repositories[0].id.clone()],
        })
        .await
        .unwrap();
    assert!(switched.uses_board_repositories);
    rig.start(&draft.id).await;
    rig.wait_state(&draft.id, "running").await;
    let running = rig.card(&draft.id).await;
    assert_eq!(running.directories[0].mode, DirectoryMode::NewWorktree);
    assert_eq!(
        running.directories[0].worktree.as_ref().unwrap().branch,
        "sy/switch"
    );
    stop(&rig, &draft.id).await;
}
