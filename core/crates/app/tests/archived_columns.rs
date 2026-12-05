//! `board_get` with `includeArchived`, `column_unarchive`, and `card_unarchive` on an archived
//! board (`commands.md` sections 4.2 to 4.4; errata 33).

mod common;

use common::*;
use switchyard_model::*;

fn column_req(board: &Board, name: &str) -> ColumnCreateRequest {
    ColumnCreateRequest {
        board_id: board.id.clone(),
        name: name.into(),
        to_index: None,
    }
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
        repository_ids: None,
        directories: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn board_get_lists_archived_columns_on_request_and_they_can_be_restored() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, first) = h.board().await;
    let second = core
        .column_create(column_req(&board, "Second"))
        .await
        .unwrap();
    let third = core
        .column_create(column_req(&board, "Third"))
        .await
        .unwrap();
    let view = |include: Option<bool>| {
        core.board_get(BoardGetRequest {
            board_id: board.id.clone(),
            include_archived: include,
        })
    };
    let ids = |v: &BoardView| v.columns.iter().map(|c| c.id.clone()).collect::<Vec<_>>();

    // Archive Second, then First: the newest archive comes first. (Time never moves backwards;
    // equal readings fall back to the ID, so the order is deterministic.)
    for column in [&second, &first] {
        core.column_archive(ColumnArchiveRequest {
            column_id: column.id.clone(),
        })
        .await
        .unwrap();
    }
    let archived_at = |id: &str| {
        let id = id.to_owned();
        async move {
            let v = view(Some(true)).await.unwrap();
            v.columns
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| c.archived_at)
                .expect("archived")
        }
    };
    let (a_first, a_second) = (archived_at(&first.id).await, archived_at(&second.id).await);
    assert!(a_first >= a_second);

    for absent_or_false in [None, Some(false)] {
        let v = view(absent_or_false).await.unwrap();
        assert_eq!(ids(&v), vec![third.id.clone()]);
    }
    let v = view(Some(true)).await.unwrap();
    let archived: Vec<_> = v.columns[1..].iter().map(|c| c.id.clone()).collect();
    assert_eq!(v.columns[0].id, third.id, "active columns come first");
    assert!(v.columns[0].archived_at.is_none());
    assert!(v.columns[1..].iter().all(|c| c.archived_at.is_some()));
    if a_first > a_second {
        assert_eq!(archived, vec![first.id.clone(), second.id.clone()]);
    } else {
        let mut expected = vec![first.id.clone(), second.id.clone()];
        expected.sort();
        assert_eq!(archived, expected);
    }
    assert!(v.columns[1..].iter().all(|c| c.card_count == 0));
    assert!(v.cards.is_empty(), "archived columns return no cards");

    // Restoring appends the column last among the active ones.
    let back = core
        .column_unarchive(ColumnUnarchiveRequest {
            column_id: first.id.clone(),
        })
        .await
        .unwrap();
    assert!(back.archived_at.is_none());
    assert_eq!(back.position, 1);
    let v = view(Some(true)).await.unwrap();
    assert_eq!(v.columns[0].id, third.id);
    assert_eq!(v.columns[1].id, first.id);
    assert!(v.columns[1].archived_at.is_none());
    assert_eq!(v.columns[2].id, second.id);
    assert!(v.columns[2].archived_at.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn card_unarchive_refuses_while_the_board_is_archived() {
    let h = Harness::new().await;
    let core = h.core();
    let (board, column) = h.board().await;
    let card = core
        .card_create(card_req(&board, &column, "c"))
        .await
        .unwrap();
    core.card_archive(CardArchiveRequest {
        card_id: card.id.clone(),
    })
    .await
    .unwrap();
    core.board_archive(BoardArchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    let error = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: card.id.clone(),
            to_column_id: None,
        })
        .await
        .expect_err("the board is archived");
    assert_eq!(error.code, ErrorCode::InvalidState);
    assert!(error.message.contains("restore the board"), "{error:?}");

    core.board_unarchive(BoardUnarchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    let back = core
        .card_unarchive(CardUnarchiveRequest {
            card_id: card.id.clone(),
            to_column_id: None,
        })
        .await
        .unwrap();
    assert!(back.archived_at.is_none());
}
