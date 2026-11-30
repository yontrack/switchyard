//! Boards and columns (`commands.md` sections 4.2 and 4.3).

use switchyard_model::{
    Board, BoardArchiveRequest, BoardCreateRequest, BoardGetRequest, BoardRenameRequest,
    BoardReorderRequest, BoardUnarchiveRequest, BoardView, BoardsListRequest, Column,
    ColumnArchiveRequest, ColumnCreateRequest, ColumnRenameRequest, ColumnReorderRequest,
    ColumnUnarchiveRequest, CoreError, DataChangeOp, DataEntity, ErrorCode,
};
use switchyard_store::CardQuery;

use super::common::clean_name;
use crate::core::AppCore;
use crate::error::{err, not_found};
use crate::inner::{change, new_id};

const NAME_MAX: usize = 200;

impl AppCore {
    /// `boards_list`.
    pub async fn boards_list(&self, req: BoardsListRequest) -> Result<Vec<Board>, CoreError> {
        let include = req.include_archived.unwrap_or(false);
        self.inner.db(|s| s.boards_list(include))
    }

    /// `board_get`: the board, its non-archived columns and cards; with `includeArchived`, the
    /// archived columns follow the active ones (newest archive first). An archived column holds
    /// no non-archived card (`column_archive` refuses otherwise, and unarchiving a column does
    /// not restore its archived cards), so its `cardCount` is 0 and no card of it is returned.
    /// Takes the `seq` and the live
    /// copy first, then reads the database (`events.md` section 2, rule 4).
    pub async fn board_get(&self, req: BoardGetRequest) -> Result<BoardView, CoreError> {
        let ctx = self.inner.read_ctx_warm().await;
        let (board, columns, rows) = self.inner.db(|s| {
            let board = s.board_get(&req.board_id)?;
            let columns = s.columns_list(&req.board_id, req.include_archived.unwrap_or(false))?;
            let rows = s.cards_list(CardQuery {
                board_id: Some(&req.board_id),
                include_archived: false,
            })?;
            Ok((board, columns, rows))
        })?;
        let board = board
            .filter(|b| b.archived_at.is_none())
            .ok_or_else(|| not_found("board"))?;
        let cards = self.inner.summaries(&ctx, rows)?;
        Ok(BoardView {
            seq: ctx.seq,
            board,
            columns,
            cards,
        })
    }

    /// `board_create`.
    pub async fn board_create(&self, req: BoardCreateRequest) -> Result<Board, CoreError> {
        let name = clean_name(&req.name, "name", NAME_MAX)?;
        let id = new_id();
        // All repositories are validated before anything is created.
        let repositories = match req.repositories {
            Some(inputs) if !inputs.is_empty() => self.inner.validate_repositories(inputs).await?,
            _ => Vec::new(),
        };
        let board = self.inner.db(|s| {
            s.board_create_with_repositories(&id, &name, &repositories, self.inner.now())
        })?;
        self.inner.data_changed(vec![change(
            DataEntity::Board,
            &[&id],
            DataChangeOp::Upsert,
        )]);
        Ok(board)
    }

    /// `board_rename`.
    pub async fn board_rename(&self, req: BoardRenameRequest) -> Result<Board, CoreError> {
        let name = clean_name(&req.name, "name", NAME_MAX)?;
        let board = self
            .inner
            .db(|s| s.board_rename(&req.board_id, &name, self.inner.now()))?;
        self.inner.data_changed(vec![change(
            DataEntity::Board,
            &[&req.board_id],
            DataChangeOp::Upsert,
        )]);
        Ok(board)
    }

    /// `board_reorder`: all active boards, in the new order.
    pub async fn board_reorder(&self, req: BoardReorderRequest) -> Result<Vec<Board>, CoreError> {
        let boards = self
            .inner
            .db(|s| s.board_reorder(&req.board_id, req.to_index, self.inner.now()))?;
        let ids: Vec<&str> = boards.iter().map(|b| b.id.as_str()).collect();
        self.inner
            .data_changed(vec![change(DataEntity::Board, &ids, DataChangeOp::Upsert)]);
        Ok(boards)
    }

    /// `board_archive`: refused while a card on it has a live process.
    pub async fn board_archive(&self, req: BoardArchiveRequest) -> Result<Board, CoreError> {
        let cards = self.inner.db(|s| {
            s.board_get(&req.board_id)?
                .ok_or(switchyard_store::StoreError::NotFound("board"))?;
            s.board_active_card_ids(&req.board_id)
        })?;
        if cards.iter().any(|c| self.inner.is_live(c)) {
            return Err(err(
                ErrorCode::SessionActive,
                "a card on the board has a live process",
            ));
        }
        let board = self
            .inner
            .db(|s| s.board_archive(&req.board_id, self.inner.now()))?;
        self.inner.data_changed(vec![change(
            DataEntity::Board,
            &[&req.board_id],
            DataChangeOp::Upsert,
        )]);
        Ok(board)
    }

    /// `board_unarchive`: appended last.
    pub async fn board_unarchive(&self, req: BoardUnarchiveRequest) -> Result<Board, CoreError> {
        let board = self
            .inner
            .db(|s| s.board_unarchive(&req.board_id, self.inner.now()))?;
        self.inner.data_changed(vec![change(
            DataEntity::Board,
            &[&req.board_id],
            DataChangeOp::Upsert,
        )]);
        Ok(board)
    }

    /// `column_create`.
    pub async fn column_create(&self, req: ColumnCreateRequest) -> Result<Column, CoreError> {
        let name = clean_name(&req.name, "name", NAME_MAX)?;
        let id = new_id();
        let column = self.inner.db(|s| {
            let board = s
                .board_get(&req.board_id)?
                .filter(|b| b.archived_at.is_none())
                .ok_or(switchyard_store::StoreError::NotFound("board"))?;
            s.column_create(&board.id, &id, &name, req.to_index, self.inner.now())
        })?;
        self.inner.data_changed(vec![change(
            DataEntity::Column,
            &[&id],
            DataChangeOp::Upsert,
        )]);
        Ok(column)
    }

    /// `column_rename`.
    pub async fn column_rename(&self, req: ColumnRenameRequest) -> Result<Column, CoreError> {
        let name = clean_name(&req.name, "name", NAME_MAX)?;
        let column = self
            .inner
            .db(|s| s.column_rename(&req.column_id, &name, self.inner.now()))?;
        self.inner.data_changed(vec![change(
            DataEntity::Column,
            &[&req.column_id],
            DataChangeOp::Upsert,
        )]);
        Ok(column)
    }

    /// `column_reorder`: the board's active columns, in the new order.
    pub async fn column_reorder(
        &self,
        req: ColumnReorderRequest,
    ) -> Result<Vec<Column>, CoreError> {
        let columns = self
            .inner
            .db(|s| s.column_reorder(&req.column_id, req.to_index, self.inner.now()))?;
        let ids: Vec<&str> = columns.iter().map(|c| c.id.as_str()).collect();
        self.inner
            .data_changed(vec![change(DataEntity::Column, &ids, DataChangeOp::Upsert)]);
        Ok(columns)
    }

    /// `column_archive`: `columnNotEmpty` while it holds active cards.
    pub async fn column_archive(&self, req: ColumnArchiveRequest) -> Result<Column, CoreError> {
        let column = self
            .inner
            .db(|s| s.column_archive(&req.column_id, self.inner.now()))?;
        self.inner.data_changed(vec![change(
            DataEntity::Column,
            &[&req.column_id],
            DataChangeOp::Upsert,
        )]);
        Ok(column)
    }

    /// `column_unarchive`: appended last.
    pub async fn column_unarchive(&self, req: ColumnUnarchiveRequest) -> Result<Column, CoreError> {
        let column = self
            .inner
            .db(|s| s.column_unarchive(&req.column_id, self.inner.now()))?;
        self.inner.data_changed(vec![change(
            DataEntity::Column,
            &[&req.column_id],
            DataChangeOp::Upsert,
        )]);
        Ok(column)
    }
}
