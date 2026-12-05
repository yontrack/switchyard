//! Boards, columns, cards, tags, views, settings, costs: every success path and each error
//! code of `commands.md` sections 4.2 to 4.6, 4.10 and 4.11, through the `AppCore` API.

mod common;

use common::*;
use switchyard_app::{AgentPolicy, CoreEvent};
use switchyard_model::*;
use switchyard_state::SessionState;

fn code(result: Result<impl std::fmt::Debug, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

fn card_req(board: &Board, column: &Column, title: &str) -> CardCreateRequest {
    CardCreateRequest {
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
        directories: None,
        repository_ids: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn boards_crud_reorder_archive() {
    let h = Harness::new().await;
    let core = h.core();
    let a = core
        .board_create(BoardCreateRequest {
            name: "  A  ".into(),
            repositories: None,
        })
        .await
        .unwrap();
    assert_eq!(a.name, "A");
    assert_eq!(a.position, 0);
    let b = core
        .board_create(BoardCreateRequest {
            name: "B".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let c = core
        .board_create(BoardCreateRequest {
            name: "C".into(),
            repositories: None,
        })
        .await
        .unwrap();
    assert_eq!(
        code(
            core.board_create(BoardCreateRequest {
                name: "   ".into(),
                repositories: None
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.board_create(BoardCreateRequest {
                name: "x".repeat(201),
                repositories: None
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    // Duplicates are allowed.
    core.board_create(BoardCreateRequest {
        name: "A".into(),
        repositories: None,
    })
    .await
    .unwrap();

    let renamed = core
        .board_rename(BoardRenameRequest {
            board_id: b.id.clone(),
            name: "Bee".into(),
        })
        .await
        .unwrap();
    assert_eq!(renamed.name, "Bee");
    assert_eq!(
        code(
            core.board_rename(BoardRenameRequest {
                board_id: "nope".into(),
                name: "x".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.board_rename(BoardRenameRequest {
                board_id: b.id.clone(),
                name: "".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );

    let order = core
        .board_reorder(BoardReorderRequest {
            board_id: c.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(order[0].id, c.id);
    assert_eq!(
        order.iter().map(|b| b.position).collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    assert_eq!(
        code(
            core.board_reorder(BoardReorderRequest {
                board_id: "nope".into(),
                to_index: 0
            })
            .await
        ),
        ErrorCode::NotFound
    );

    let archived = core
        .board_archive(BoardArchiveRequest {
            board_id: a.id.clone(),
        })
        .await
        .unwrap();
    assert!(archived.archived_at.is_some());
    let listed = core
        .boards_list(BoardsListRequest {
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(listed.len(), 3);
    assert_eq!(
        listed.iter().map(|b| b.position).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    let all = core
        .boards_list(BoardsListRequest {
            include_archived: Some(true),
        })
        .await
        .unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(
        code(
            core.board_get(BoardGetRequest {
                board_id: a.id.clone(),
                include_archived: None,
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let back = core
        .board_unarchive(BoardUnarchiveRequest {
            board_id: a.id.clone(),
        })
        .await
        .unwrap();
    assert!(back.archived_at.is_none());
    assert_eq!(back.position, 3);
    assert_eq!(
        code(
            core.board_archive(BoardArchiveRequest {
                board_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.board_unarchive(BoardUnarchiveRequest {
                board_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn columns_crud_reorder_archive() {
    let h = Harness::new().await;
    let core = h.core();
    let board = core
        .board_create(BoardCreateRequest {
            name: "B".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let mk = |name: &str, to: Option<u32>| ColumnCreateRequest {
        board_id: board.id.clone(),
        name: name.into(),
        to_index: to,
    };
    let a = core.column_create(mk("A", None)).await.unwrap();
    let b = core.column_create(mk("B", None)).await.unwrap();
    let c = core.column_create(mk("C", Some(0))).await.unwrap();
    assert_eq!(c.position, 0);
    assert_eq!(
        code(
            core.column_create(ColumnCreateRequest {
                board_id: "nope".into(),
                name: "x".into(),
                to_index: None
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(core.column_create(mk(" ", None)).await),
        ErrorCode::InvalidArgument
    );
    let renamed = core
        .column_rename(ColumnRenameRequest {
            column_id: a.id.clone(),
            name: "Alpha".into(),
        })
        .await
        .unwrap();
    assert_eq!(renamed.name, "Alpha");
    assert_eq!(
        code(
            core.column_rename(ColumnRenameRequest {
                column_id: "nope".into(),
                name: "x".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let order = core
        .column_reorder(ColumnReorderRequest {
            column_id: b.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(order[0].id, b.id);
    assert_eq!(
        order.iter().map(|c| c.position).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );

    // Archiving a column that holds a card is refused; an empty one is archived.
    let card = h.card(&board, &a, "card").await;
    assert_eq!(
        code(
            core.column_archive(ColumnArchiveRequest {
                column_id: a.id.clone()
            })
            .await
        ),
        ErrorCode::ColumnNotEmpty
    );
    let gone = core
        .column_archive(ColumnArchiveRequest {
            column_id: c.id.clone(),
        })
        .await
        .unwrap();
    assert!(gone.archived_at.is_some());
    let view = core
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(view.columns.len(), 2);
    assert_eq!(view.cards.len(), 1);
    assert_eq!(view.cards[0].id, card.id);
    let back = core
        .column_unarchive(ColumnUnarchiveRequest {
            column_id: c.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(back.position, 2);
    assert_eq!(
        code(
            core.column_archive(ColumnArchiveRequest {
                column_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.column_unarchive(ColumnUnarchiveRequest {
                column_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn card_create_validation_and_defaults() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let other = core
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let other_col = core
        .column_create(ColumnCreateRequest {
            board_id: other.id.clone(),
            name: "X".into(),
            to_index: None,
        })
        .await
        .unwrap();

    let card = core
        .card_create(card_req(&board, &column, "  Title  "))
        .await
        .unwrap();
    assert_eq!(card.title, "Title");
    assert_eq!(card.status.state, SessionState::Draft);
    assert_eq!(card.agent, AgentKind::ClaudeCode);
    assert!(!card.has_session && !card.resumable && !card.restartable);
    assert_eq!(card.draft_prompt, "");

    assert_eq!(
        code(core.card_create(card_req(&board, &other_col, "x")).await),
        ErrorCode::InvalidArgument
    );
    let mut bad_board = card_req(&board, &column, "x");
    bad_board.board_id = "nope".into();
    assert_eq!(code(core.card_create(bad_board).await), ErrorCode::NotFound);
    let mut bad_col = card_req(&board, &column, "x");
    bad_col.column_id = "nope".into();
    assert_eq!(code(core.card_create(bad_col).await), ErrorCode::NotFound);
    assert_eq!(
        code(core.card_create(card_req(&board, &column, "   ")).await),
        ErrorCode::InvalidArgument
    );
    let mut generic = card_req(&board, &column, "g");
    generic.agent = Some(AgentKind::Generic);
    assert_eq!(
        code(core.card_create(generic.clone()).await),
        ErrorCode::InvalidArgument
    );
    generic.generic_command = Some(vec![]);
    assert_eq!(
        code(core.card_create(generic.clone()).await),
        ErrorCode::InvalidArgument
    );
    generic.generic_command = Some(vec!["sh".into()]);
    let g = core.card_create(generic).await.unwrap();
    assert_eq!(g.generic_command, Some(vec!["sh".to_string()]));
    let mut colour = card_req(&board, &column, "c");
    colour.color = Some("#ABCDEF".into());
    assert_eq!(
        code(core.card_create(colour).await),
        ErrorCode::InvalidArgument
    );
    let mut tags = card_req(&board, &column, "t");
    tags.tag_ids = Some(vec!["nope".into()]);
    assert_eq!(code(core.card_create(tags).await), ErrorCode::NotFound);

    // Directories: missing path, two primaries, a worktree outside a repository.
    let dir_in = |role, path: &std::path::Path, mode, branch: Option<&str>| CardDirectoryInput {
        role,
        path: path.to_string_lossy().into_owned(),
        mode,
        branch_name: branch.map(str::to_string),
        base_ref: None,
    };
    let mut dirs = card_req(&board, &column, "d");
    dirs.directories = Some(vec![dir_in(
        DirectoryRole::Primary,
        &h.work.join("missing"),
        DirectoryMode::InPlace,
        None,
    )]);
    assert_eq!(
        code(core.card_create(dirs.clone()).await),
        ErrorCode::DirectoryNotFound
    );
    dirs.directories = Some(vec![
        dir_in(
            DirectoryRole::Primary,
            &h.work,
            DirectoryMode::InPlace,
            None,
        ),
        dir_in(
            DirectoryRole::Primary,
            &h.work,
            DirectoryMode::InPlace,
            None,
        ),
    ]);
    assert_eq!(
        code(core.card_create(dirs.clone()).await),
        ErrorCode::InvalidArgument
    );
    dirs.directories = Some(vec![dir_in(
        DirectoryRole::Primary,
        &h.work,
        DirectoryMode::NewWorktree,
        Some("b"),
    )]);
    assert_eq!(
        code(core.card_create(dirs.clone()).await),
        ErrorCode::NotAGitRepository
    );
    dirs.directories = Some(vec![dir_in(
        DirectoryRole::Primary,
        &h.work,
        DirectoryMode::NewWorktree,
        None,
    )]);
    assert_eq!(
        code(core.card_create(dirs.clone()).await),
        ErrorCode::InvalidArgument
    );
    dirs.directories = Some(vec![dir_in(
        DirectoryRole::Primary,
        &h.work,
        DirectoryMode::NewWorktree,
        Some("a b"),
    )]);
    assert_eq!(
        code(core.card_create(dirs.clone()).await),
        ErrorCode::InvalidArgument
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn card_update_rules() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "t").await;
    let patch = |p: CardPatch| CardUpdateRequest {
        card_id: card.id.clone(),
        patch: p,
    };

    let updated = core
        .card_update(patch(CardPatch {
            title: Some(" New ".into()),
            draft_prompt: Some("do it".into()),
            model: Some(Some("opus".into())),
            permission_mode: Some(Some(PermissionMode::Plan)),
            ..Default::default()
        }))
        .await
        .unwrap();
    assert_eq!(updated.title, "New");
    assert_eq!(updated.draft_prompt, "do it");
    assert_eq!(updated.model.as_deref(), Some("opus"));
    assert_eq!(updated.permission_mode, Some(PermissionMode::Plan));
    // null clears.
    let cleared = core
        .card_update(patch(CardPatch {
            model: Some(None),
            ..Default::default()
        }))
        .await
        .unwrap();
    assert_eq!(cleared.model, None);
    assert_eq!(
        code(
            core.card_update(patch(CardPatch {
                title: Some("".into()),
                ..Default::default()
            }))
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.card_update(CardUpdateRequest {
                card_id: "nope".into(),
                patch: CardPatch::default()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    // Generic without a command.
    assert_eq!(
        code(
            core.card_update(patch(CardPatch {
                agent: Some(AgentKind::Generic),
                ..Default::default()
            }))
            .await
        ),
        ErrorCode::InvalidArgument
    );
    let g = core
        .card_update(patch(CardPatch {
            agent: Some(AgentKind::Generic),
            generic_command: Some(Some(vec!["sh".into()])),
            ..Default::default()
        }))
        .await
        .unwrap();
    assert_eq!(g.agent, AgentKind::Generic);

    // A live card: title yes; model and mode `sessionActive`; the prompt `invalidState`.
    h.adapter.set_script("sleep 60");
    let live = h.card(&board, &column, "live").await;
    h.start(&live.id).await;
    let req = |p: CardPatch| CardUpdateRequest {
        card_id: live.id.clone(),
        patch: p,
    };
    core.card_update(req(CardPatch {
        title: Some("renamed".into()),
        ..Default::default()
    }))
    .await
    .unwrap();
    assert_eq!(
        code(
            core.card_update(req(CardPatch {
                model: Some(Some("x".into())),
                ..Default::default()
            }))
            .await
        ),
        ErrorCode::SessionActive
    );
    assert_eq!(
        code(
            core.card_update(req(CardPatch {
                permission_mode: Some(None),
                ..Default::default()
            }))
            .await
        ),
        ErrorCode::SessionActive
    );
    assert_eq!(
        code(
            core.card_update(req(CardPatch {
                draft_prompt: Some("x".into()),
                ..Default::default()
            }))
            .await
        ),
        ErrorCode::InvalidState
    );
    assert_eq!(
        code(
            core.card_update(req(CardPatch {
                agent: Some(AgentKind::Generic),
                ..Default::default()
            }))
            .await
        ),
        ErrorCode::InvalidState
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn card_directories_rules() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let card = core
        .card_create(card_req(&board, &column, "t"))
        .await
        .unwrap();
    let extra = h.tmp.path().join("extra");
    std::fs::create_dir_all(&extra).unwrap();
    let input = |role, path: &std::path::Path| CardDirectoryInput {
        role,
        path: path.to_string_lossy().into_owned(),
        mode: DirectoryMode::InPlace,
        branch_name: None,
        base_ref: None,
    };
    let detail = core
        .card_set_directories(CardSetDirectoriesRequest {
            card_id: card.id.clone(),
            directories: vec![
                input(DirectoryRole::Primary, &h.work),
                input(DirectoryRole::Additional, &extra),
            ],
        })
        .await
        .unwrap();
    assert_eq!(detail.directories.len(), 2);
    assert_eq!(detail.directories[0].role, DirectoryRole::Primary);
    assert_eq!(detail.directories[1].position, 0);
    assert_eq!(
        detail.primary_path.as_deref(),
        Some(h.work.to_str().unwrap())
    );
    assert_eq!(
        code(
            core.card_set_directories(CardSetDirectoriesRequest {
                card_id: card.id.clone(),
                directories: vec![input(DirectoryRole::Primary, &h.work.join("missing"))],
            })
            .await
        ),
        ErrorCode::DirectoryNotFound
    );
    assert_eq!(
        code(
            core.card_set_directories(CardSetDirectoriesRequest {
                card_id: "nope".into(),
                directories: vec![]
            })
            .await
        ),
        ErrorCode::NotFound
    );
    // Locked once a session exists.
    h.start(&card.id).await;
    assert_eq!(
        code(
            core.card_set_directories(CardSetDirectoriesRequest {
                card_id: card.id.clone(),
                directories: vec![]
            })
            .await
        ),
        ErrorCode::InvalidState
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reorder_and_move_invariants_through_the_api() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, todo) = h.board().await;
    let done = core
        .column_create(ColumnCreateRequest {
            board_id: board.id.clone(),
            name: "Done".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let other = core
        .board_create(BoardCreateRequest {
            name: "Other".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let other_col = core
        .column_create(ColumnCreateRequest {
            board_id: other.id.clone(),
            name: "X".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let mut ids = Vec::new();
    for n in 0..4 {
        ids.push(h.card(&board, &todo, &format!("c{n}")).await.id.clone());
    }
    let positions = |view: &BoardView, col: &str| -> Vec<(String, u32)> {
        let mut v: Vec<_> = view
            .cards
            .iter()
            .filter(|c| c.column_id == col)
            .map(|c| (c.id.clone(), c.position))
            .collect();
        v.sort_by_key(|(_, p)| *p);
        v
    };
    // Within a column: to the top.
    core.card_move(CardMoveRequest {
        card_id: ids[3].clone(),
        to_board_id: board.id.clone(),
        to_column_id: todo.id.clone(),
        to_index: 0,
    })
    .await
    .unwrap();
    let view = core
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    let p = positions(&view, &todo.id);
    assert_eq!(
        p.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    assert_eq!(p[0].0, ids[3]);
    // Across columns, index past the end means last; the source is renumbered.
    let moved = core
        .card_move(CardMoveRequest {
            card_id: ids[0].clone(),
            to_board_id: board.id.clone(),
            to_column_id: done.id.clone(),
            to_index: 99,
        })
        .await
        .unwrap();
    assert_eq!(moved.column_id, done.id);
    assert_eq!(moved.position, 0);
    let view = core
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    assert_eq!(
        positions(&view, &todo.id)
            .iter()
            .map(|(_, n)| *n)
            .collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    // Across boards, keeping tags and colour.
    let tag = core
        .tag_create(TagCreateRequest {
            name: "t".into(),
            color: "#112233".into(),
        })
        .await
        .unwrap();
    core.card_set_tags(CardSetTagsRequest {
        card_id: ids[1].clone(),
        tag_ids: vec![tag.id.clone()],
    })
    .await
    .unwrap();
    core.card_set_color(CardSetColorRequest {
        card_id: ids[1].clone(),
        color: Some("#445566".into()),
    })
    .await
    .unwrap();
    let crossed = core
        .card_move(CardMoveRequest {
            card_id: ids[1].clone(),
            to_board_id: other.id.clone(),
            to_column_id: other_col.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(crossed.board_id, other.id);
    assert_eq!(crossed.tag_ids, vec![tag.id.clone()]);
    assert_eq!(crossed.color.as_deref(), Some("#445566"));
    // Errors.
    let mv = |card: &str, board: &str, column: &str| CardMoveRequest {
        card_id: card.into(),
        to_board_id: board.into(),
        to_column_id: column.into(),
        to_index: 0,
    };
    assert_eq!(
        code(core.card_move(mv(&ids[2], &board.id, &other_col.id)).await),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(core.card_move(mv("nope", &board.id, &todo.id)).await),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(core.card_move(mv(&ids[2], &board.id, "nope")).await),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(core.card_move(mv(&ids[2], "nope", &todo.id)).await),
        ErrorCode::NotFound
    );
    // An archived board or column is `notFound` as a destination.
    core.column_archive(ColumnArchiveRequest {
        column_id: other_col.id.clone(),
    })
    .await
    .unwrap_err();
    let spare = core
        .column_create(ColumnCreateRequest {
            board_id: other.id.clone(),
            name: "Spare".into(),
            to_index: None,
        })
        .await
        .unwrap();
    core.card_move(mv(&ids[1], &other.id, &spare.id))
        .await
        .unwrap();
    core.column_archive(ColumnArchiveRequest {
        column_id: other_col.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        code(core.card_move(mv(&ids[2], &other.id, &other_col.id)).await),
        ErrorCode::NotFound
    );
    core.board_archive(BoardArchiveRequest {
        board_id: other.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        code(core.card_move(mv(&ids[2], &other.id, &spare.id)).await),
        ErrorCode::NotFound
    );
    // An archived card cannot be moved; unarchive appends it last in its column.
    core.card_archive(CardArchiveRequest {
        card_id: ids[2].clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        code(core.card_move(mv(&ids[2], &board.id, &todo.id)).await),
        ErrorCode::NotFound
    );
    let back = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: ids[2].clone(),
            to_column_id: None,
        })
        .await
        .unwrap();
    assert!(back.archived_at.is_none());
    let view = core
        .board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: None,
        })
        .await
        .unwrap();
    let p = positions(&view, &back.column_id);
    assert_eq!(p.last().unwrap().0, ids[2]);
    assert_eq!(
        p.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        (0..p.len() as u32).collect::<Vec<_>>()
    );
    assert_eq!(
        code(
            core.card_unarchive(CardUnarchiveRequest {
                card_id: "nope".into(),
                to_column_id: None
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.card_archive(CardArchiveRequest {
                card_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tags_views_search_and_costs() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;

    // Tags.
    let t1 = core
        .tag_create(TagCreateRequest {
            name: "Bug".into(),
            color: "#ff0000".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        code(
            core.tag_create(TagCreateRequest {
                name: "bug".into(),
                color: "#00ff00".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.tag_create(TagCreateRequest {
                name: " ".into(),
                color: "#00ff00".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.tag_create(TagCreateRequest {
                name: "x".repeat(51),
                color: "#00ff00".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.tag_create(TagCreateRequest {
                name: "ok".into(),
                color: "red".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    let t2 = core
        .tag_create(TagCreateRequest {
            name: "Alpha".into(),
            color: "#00ff00".into(),
        })
        .await
        .unwrap();
    let names: Vec<_> = core
        .tags_list()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, vec!["Alpha", "Bug"]);
    let upd = core
        .tag_update(TagUpdateRequest {
            tag_id: t1.id.clone(),
            name: Some("Defect".into()),
            color: Some("#0000ff".into()),
        })
        .await
        .unwrap();
    assert_eq!(
        (upd.name.as_str(), upd.color.as_str()),
        ("Defect", "#0000ff")
    );
    assert_eq!(
        code(
            core.tag_update(TagUpdateRequest {
                tag_id: "nope".into(),
                name: None,
                color: None
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.tag_update(TagUpdateRequest {
                tag_id: t1.id.clone(),
                name: Some("alpha".into()),
                color: None
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );

    // Cards to search.
    let a = h.card(&board, &column, "Fix the login bug").await;
    let b = h.card(&board, &column, "Write docs").await;
    let c = h.card(&board, &column, "Refactor").await;
    core.card_update(CardUpdateRequest {
        card_id: c.id.clone(),
        patch: CardPatch {
            draft_prompt: Some("mentions LOGIN too".into()),
            model: Some(Some("Opus".into())),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    core.card_set_tags(CardSetTagsRequest {
        card_id: a.id.clone(),
        tag_ids: vec![t1.id.clone(), t2.id.clone()],
    })
    .await
    .unwrap();
    core.card_set_tags(CardSetTagsRequest {
        card_id: b.id.clone(),
        tag_ids: vec![t2.id.clone()],
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.card_set_tags(CardSetTagsRequest {
                card_id: a.id.clone(),
                tag_ids: vec!["nope".into()]
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.card_set_color(CardSetColorRequest {
                card_id: a.id.clone(),
                color: Some("zzz".into())
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.card_set_color(CardSetColorRequest {
                card_id: "nope".into(),
                color: None
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let search = |f: CardFilter| async {
        core.cards_search(CardsSearchRequest { filter: f })
            .await
            .unwrap()
    };
    let ids = |v: Vec<CardSummary>| -> Vec<String> {
        let mut x: Vec<_> = v.into_iter().map(|c| c.id).collect();
        x.sort();
        x
    };
    let mut all = vec![a.id.clone(), b.id.clone(), c.id.clone()];
    all.sort();
    assert_eq!(ids(search(CardFilter::default()).await), all);
    assert_eq!(
        ids(search(CardFilter {
            text: Some("LOGIN".into()),
            ..Default::default()
        })
        .await),
        {
            let mut x = vec![a.id.clone(), c.id.clone()];
            x.sort();
            x
        }
    );
    // The text is a substring as given: spaces count, they are not trimmed away.
    assert!(
        search(CardFilter {
            text: Some("   ".into()),
            ..Default::default()
        })
        .await
        .is_empty()
    );
    assert_eq!(
        ids(search(CardFilter {
            tag_ids: Some(vec![t1.id.clone(), t2.id.clone()]),
            tag_mode: Some(TagMode::All),
            ..Default::default()
        })
        .await),
        vec![a.id.clone()]
    );
    assert_eq!(
        ids(search(CardFilter {
            tag_ids: Some(vec![t1.id.clone(), t2.id.clone()]),
            tag_mode: Some(TagMode::Any),
            ..Default::default()
        })
        .await),
        {
            let mut x = vec![a.id.clone(), b.id.clone()];
            x.sort();
            x
        }
    );
    assert_eq!(
        ids(search(CardFilter {
            models: Some(vec!["opus".into()]),
            ..Default::default()
        })
        .await),
        vec![c.id.clone()]
    );
    assert_eq!(
        ids(search(CardFilter {
            states: Some(vec![SessionState::Running]),
            ..Default::default()
        })
        .await),
        Vec::<String>::new()
    );
    assert_eq!(
        ids(search(CardFilter {
            repositories: Some(vec![h.work.to_string_lossy().into_owned()]),
            ..Default::default()
        })
        .await)
        .len(),
        3
    );
    assert_eq!(
        ids(search(CardFilter {
            board_ids: Some(vec!["other".into()]),
            ..Default::default()
        })
        .await),
        Vec::<String>::new()
    );
    let archived = core
        .card_archive(CardArchiveRequest {
            card_id: b.id.clone(),
        })
        .await
        .unwrap();
    assert!(archived.archived_at.is_some());
    assert_eq!(ids(search(CardFilter::default()).await).len(), 2);
    assert_eq!(
        ids(search(CardFilter {
            include_archived: Some(true),
            ..Default::default()
        })
        .await)
        .len(),
        3
    );
    assert_eq!(
        code(
            core.cards_search(CardsSearchRequest {
                filter: CardFilter {
                    text: Some("x".repeat(1001)),
                    ..Default::default()
                }
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );

    // Views: built-ins with counts, custom CRUD.
    let views = core.views_list().await.unwrap();
    assert_eq!(
        views.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
        vec![
            "builtin:needsMe",
            "builtin:allRunning",
            "builtin:recentlyEnded"
        ]
    );
    assert!(
        views
            .iter()
            .all(|v| v.built_in && v.display == ViewDisplay::List)
    );
    assert!(views.iter().all(|v| v.count == 0 && !v.highlight));
    let custom = core
        .view_create(ViewCreateRequest {
            name: "Login".into(),
            filter: CardFilter {
                text: Some("login".into()),
                ..Default::default()
            },
            display: ViewDisplay::BoardByState,
        })
        .await
        .unwrap();
    assert_eq!(custom.count, 2);
    assert!(!custom.built_in);
    assert_eq!(
        code(
            core.view_create(ViewCreateRequest {
                name: " ".into(),
                filter: CardFilter::default(),
                display: ViewDisplay::List
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    let second = core
        .view_create(ViewCreateRequest {
            name: "All".into(),
            filter: CardFilter::default(),
            display: ViewDisplay::List,
        })
        .await
        .unwrap();
    let cards = core
        .view_cards(ViewCardsRequest {
            view_id: custom.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(cards.len(), 2);
    assert_eq!(
        core.view_cards(ViewCardsRequest {
            view_id: "builtin:needsMe".into()
        })
        .await
        .unwrap()
        .len(),
        0
    );
    assert_eq!(
        code(
            core.view_cards(ViewCardsRequest {
                view_id: "nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.view_cards(ViewCardsRequest {
                view_id: "builtin:nope".into()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let updated = core
        .view_update(ViewUpdateRequest {
            view_id: custom.id.clone(),
            name: Some("Logins".into()),
            filter: None,
            display: Some(ViewDisplay::List),
        })
        .await
        .unwrap();
    assert_eq!(
        (updated.name.as_str(), updated.display),
        ("Logins", ViewDisplay::List)
    );
    assert_eq!(
        code(
            core.view_update(ViewUpdateRequest {
                view_id: "builtin:needsMe".into(),
                name: Some("x".into()),
                filter: None,
                display: None
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.view_update(ViewUpdateRequest {
                view_id: "nope".into(),
                name: None,
                filter: None,
                display: None
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let reordered = core
        .view_reorder(ViewReorderRequest {
            view_id: second.id.clone(),
            to_index: 0,
        })
        .await
        .unwrap();
    assert_eq!(reordered[3].id, second.id);
    assert_eq!(
        code(
            core.view_reorder(ViewReorderRequest {
                view_id: "builtin:needsMe".into(),
                to_index: 0
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            core.view_reorder(ViewReorderRequest {
                view_id: "nope".into(),
                to_index: 0
            })
            .await
        ),
        ErrorCode::NotFound
    );
    core.view_delete(ViewDeleteRequest {
        view_id: custom.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.view_delete(ViewDeleteRequest {
                view_id: custom.id.clone()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.view_delete(ViewDeleteRequest {
                view_id: "builtin:allRunning".into()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );

    // Costs: no snapshots yet; errors.
    let total = core
        .costs_totals(CostsTotalsRequest {
            scope: CostScope::Board {
                board_id: board.id.clone(),
            },
        })
        .await
        .unwrap();
    assert_eq!(
        (total.card_count, total.cards_with_cost, total.usd),
        (2, 0, 0.0)
    );
    assert_eq!(
        code(
            core.costs_totals(CostsTotalsRequest {
                scope: CostScope::Board {
                    board_id: "nope".into()
                }
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.costs_totals(CostsTotalsRequest {
                scope: CostScope::View {
                    view_id: "nope".into()
                }
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let vt = core
        .costs_totals(CostsTotalsRequest {
            scope: CostScope::View {
                view_id: second.id.clone(),
            },
        })
        .await
        .unwrap();
    assert_eq!(vt.card_count, 2);

    // Deleting a tag removes it from the cards.
    core.tag_delete(TagDeleteRequest {
        tag_id: t2.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.tag_delete(TagDeleteRequest {
                tag_id: t2.id.clone()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    let a_after = core
        .card_get(CardGetRequest {
            card_id: a.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(a_after.tag_ids, vec![t1.id.clone()]);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_validation_and_patch_semantics() {
    let h = Harness::new().await;
    let core = h.core();
    assert_eq!(core.settings_get().await.unwrap(), Settings::default());
    let updated = core
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                stuck_silence_minutes: Some(7),
                notifications: Some(NotificationSwitchesPatch {
                    stuck: Some(false),
                    ..Default::default()
                }),
                default_model: Some(Some("m".into())),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(updated.stuck_silence_minutes, 7);
    assert!(!updated.notifications.stuck && updated.notifications.failed);
    assert_eq!(updated.default_model.as_deref(), Some("m"));
    let cleared = core
        .settings_update(SettingsUpdateRequest {
            patch: SettingsPatch {
                default_model: Some(None),
                ..Default::default()
            },
        })
        .await
        .unwrap();
    assert_eq!(cleared.default_model, None);
    assert_eq!(cleared.stuck_silence_minutes, 7);
    let bad = |p: SettingsPatch| core.settings_update(SettingsUpdateRequest { patch: p });
    assert_eq!(
        code(
            bad(SettingsPatch {
                stuck_silence_minutes: Some(0),
                ..Default::default()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            bad(SettingsPatch {
                tool_failure_threshold: Some(1),
                ..Default::default()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            bad(SettingsPatch {
                startup_notice_seconds: Some(100),
                degraded_after_seconds: Some(50),
                ..Default::default()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    // A bad patch changed nothing.
    assert_eq!(core.settings_get().await.unwrap().stuck_silence_minutes, 7);
    // claudePath: a missing file, a directory, a non-executable file, an executable one.
    assert_eq!(
        code(
            bad(SettingsPatch {
                claude_path: Some(Some("/nonexistent/claude".into())),
                ..Default::default()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(
            bad(SettingsPatch {
                claude_path: Some(Some(h.work.to_string_lossy().into_owned())),
                ..Default::default()
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    #[cfg(unix)]
    {
        let plain = h.work.join("plain");
        std::fs::write(&plain, "x").unwrap();
        assert_eq!(
            code(
                bad(SettingsPatch {
                    claude_path: Some(Some(plain.to_string_lossy().into_owned())),
                    ..Default::default()
                })
                .await
            ),
            ErrorCode::InvalidArgument
        );
        let ok = bad(SettingsPatch {
            claude_path: Some(Some("/bin/sh".into())),
            ..Default::default()
        })
        .await
        .unwrap();
        assert_eq!(ok.claude_path.as_deref(), Some("/bin/sh"));
        let off = bad(SettingsPatch {
            claude_path: Some(None),
            ..Default::default()
        })
        .await
        .unwrap();
        assert_eq!(off.claude_path, None);
    }
    // The change is an event, and persists across a relaunch.
    h.events
        .wait_for(|e| matches!(e, CoreEvent::DataChanged(d) if d.changes.iter().any(|c| c.entity == DataEntity::Settings)))
        .await;
    let mut h = h;
    h.crash_and_reopen().await;
    assert_eq!(
        h.core().settings_get().await.unwrap().stuck_silence_minutes,
        7
    );
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_test_mode_guard_refuses_any_program_but_the_fake() {
    let mut h = Harness::new().await;
    let fake = h.tmp.path().join("fake");
    std::fs::write(&fake, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let core = h.core.take().unwrap();
    drop(core);
    let mut config = h.config();
    config.agent_policy = AgentPolicy::TestOnly {
        fake_cli: fake.clone(),
    };
    let core = switchyard_app::AppCore::open_with(config, h.deps())
        .await
        .unwrap();
    let patch = |p: &str| SettingsUpdateRequest {
        patch: SettingsPatch {
            claude_path: Some(Some(p.to_string())),
            ..Default::default()
        },
    };
    assert_eq!(
        code(core.settings_update(patch("/bin/sh")).await),
        ErrorCode::InvalidArgument
    );
    core.settings_update(patch(fake.to_str().unwrap()))
        .await
        .unwrap();
    drop(core);
}

/// Under `TestOnly` the real `claude` is never looked up on any PATH and never launched, even
/// when one sits first on the PATH: the probe reports it unavailable, and the launch is refused.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn test_mode_never_resolves_or_runs_claude_from_the_path() {
    use std::os::unix::fs::PermissionsExt;
    let mut h = Harness::new().await;
    let bin = h.tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let marker = h.tmp.path().join("claude-ran");
    let claude = bin.join("claude");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\necho 2.1.300 '(Claude Code)'\ntouch {}\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let fake = h.tmp.path().join("fake");
    std::fs::write(&fake, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

    drop(h.core.take());
    let mut config = h.config();
    config.agent_policy = AgentPolicy::TestOnly { fake_cli: fake };
    config.path_override = Some(format!("{}:/usr/bin:/bin", bin.display()).into());
    // The real adapters, so the real probe rules are the ones tested.
    let core = switchyard_app::AppCore::open_with(config, switchyard_app::AppDeps::default())
        .await
        .unwrap();
    let agents = core.agents_list().await.unwrap();
    let claude_info = agents
        .iter()
        .find(|a| a.kind == AgentKind::ClaudeCode)
        .unwrap();
    assert!(!claude_info.available && claude_info.program_path.is_none());
    let board = core
        .board_create(BoardCreateRequest {
            name: "B".into(),
            repositories: None,
        })
        .await
        .unwrap();
    let column = core
        .column_create(ColumnCreateRequest {
            board_id: board.id.clone(),
            name: "C".into(),
            to_index: None,
        })
        .await
        .unwrap();
    let card = core
        .card_create(card_req(&board, &column, "guard"))
        .await
        .unwrap();
    core.card_set_directories(CardSetDirectoriesRequest {
        card_id: card.id.clone(),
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
    let e = core
        .session_start(SessionStartRequest {
            card_id: card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentUnavailable);
    // A `claudePath` pointing at it is refused too.
    assert_eq!(
        code(
            core.settings_update(SettingsUpdateRequest {
                patch: SettingsPatch {
                    claude_path: Some(Some(claude.to_string_lossy().into_owned())),
                    ..Default::default()
                },
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    assert!(!marker.exists(), "the real claude must never run");
    drop(core);
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshot_agents_dialog_and_inspect() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    h.card(&board, &column, "c").await;
    let snap = core.app_snapshot().await.unwrap();
    assert_eq!(snap.boards.len(), 1);
    assert_eq!(snap.views.len(), 3);
    assert_eq!(snap.settings, Settings::default());
    assert_eq!(snap.agents.len(), 2);
    let claude = snap
        .agents
        .iter()
        .find(|a| a.kind == AgentKind::ClaudeCode)
        .unwrap();
    assert!(claude.available && claude.version_tested);
    assert_eq!(claude.version.as_deref(), Some("2.1.300"));
    assert!(claude.capabilities.hooks);
    let generic = snap
        .agents
        .iter()
        .find(|a| a.kind == AgentKind::Generic)
        .unwrap();
    assert!(!generic.capabilities.hooks);
    let again = core.agents_list().await.unwrap();
    assert_eq!(again.len(), 2);

    assert_eq!(
        core.dialog_pick_directory(DialogPickDirectoryRequest { title: None })
            .await
            .unwrap(),
        None
    );
    *h.dialogs.0.lock().unwrap() = Some(h.work.clone());
    assert_eq!(
        core.dialog_pick_directory(DialogPickDirectoryRequest {
            title: Some("pick".into())
        })
        .await
        .unwrap(),
        Some(h.work.to_string_lossy().into_owned())
    );
    let info = core
        .directory_inspect(DirectoryInspectRequest {
            path: h.work.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    assert!(info.exists && info.is_directory && info.git_root.is_none());
    let missing = core
        .directory_inspect(DirectoryInspectRequest {
            path: h.work.join("x").to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    assert!(!missing.exists && !missing.is_directory);
    init_repo(&h.work.join("repo"));
    let repo = core
        .directory_inspect(DirectoryInspectRequest {
            path: h.work.join("repo").to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    assert!(repo.git_root.is_some());
    assert_eq!(repo.current_branch.as_deref(), Some("main"));
    assert!(!repo.is_worktree);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_asks_before_removing_a_card_with_a_session() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let plain = h.card(&board, &column, "plain").await;
    core.card_delete(CardDeleteRequest {
        card_id: plain.id.clone(),
        confirmed: false,
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.card_get(CardGetRequest {
                card_id: plain.id.clone()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.card_delete(CardDeleteRequest {
                card_id: plain.id.clone(),
                confirmed: true
            })
            .await
        ),
        ErrorCode::NotFound
    );

    let card = h.card(&board, &column, "with session").await;
    h.start(&card.id).await;
    // Live: refused outright.
    assert_eq!(
        code(
            core.card_delete(CardDeleteRequest {
                card_id: card.id.clone(),
                confirmed: true
            })
            .await
        ),
        ErrorCode::SessionActive
    );
    assert_eq!(
        code(
            core.card_archive(CardArchiveRequest {
                card_id: card.id.clone()
            })
            .await
        ),
        ErrorCode::SessionActive
    );
    assert_eq!(
        code(
            core.board_archive(BoardArchiveRequest {
                board_id: board.id.clone()
            })
            .await
        ),
        ErrorCode::SessionActive
    );
    core.session_stop(SessionStopRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    h.events.wait_state(&card.id, SessionState::Ended).await;
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card.id))
        .await;
    // Ended with a session: asks first.
    let err = core
        .card_delete(CardDeleteRequest {
            card_id: card.id.clone(),
            confirmed: false,
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::ConfirmationRequired);
    match err.details.as_deref() {
        Some(ErrorDetails::Confirmation {
            confirmation,
            card_ids,
            token,
            ..
        }) => {
            assert_eq!(*confirmation, ConfirmationKind::DeleteCardWithSession);
            assert_eq!(card_ids.as_deref(), Some(&[card.id.clone()][..]));
            assert!(token.is_none());
        }
        other => panic!("unexpected details {other:?}"),
    }
    core.card_delete(CardDeleteRequest {
        card_id: card.id.clone(),
        confirmed: true,
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.card_get(CardGetRequest {
                card_id: card.id.clone()
            })
            .await
        ),
        ErrorCode::NotFound
    );
    h.finish().await;
}

// ---- url_open (commands.md 4.1, issue #21) ---------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn url_open_hands_web_urls_to_the_opener_and_refuses_the_rest() {
    let h = Harness::new().await;
    let core = h.core();
    for url in ["https://example.com/a?b=c#d", "http://localhost:3000/"] {
        core.url_open(UrlOpenRequest { url: url.into() })
            .await
            .unwrap();
    }
    assert_eq!(
        *h.dialogs.1.lock().unwrap(),
        ["https://example.com/a?b=c#d", "http://localhost:3000/"]
    );
    let long = format!("https://example.com/{}", "a".repeat(8192));
    for bad in [
        "",
        "https://",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "-a Calculator",
        "ssh://host",
        "https://x y",
        "https://x\n",
        long.as_str(),
    ] {
        assert_eq!(
            code(core.url_open(UrlOpenRequest { url: bad.into() }).await),
            ErrorCode::InvalidArgument,
            "{bad}"
        );
    }
    assert_eq!(h.dialogs.1.lock().unwrap().len(), 2);
    // The opener refuses: internal.
    *h.dialogs.2.lock().unwrap() = true;
    assert_eq!(
        code(
            core.url_open(UrlOpenRequest {
                url: "https://example.com".into()
            })
            .await
        ),
        ErrorCode::Internal
    );
    h.finish().await;
}
