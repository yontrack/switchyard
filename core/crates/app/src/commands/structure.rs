//! Boards (`commands.md` section 4.2). A board's columns are the fixed state groups of
//! `commands.md` section 3, grouped by the UI; the core stores no column (issue #26).

use switchyard_model::{
    Board, BoardArchiveRequest, BoardCreateRequest, BoardGetRequest, BoardRenameRequest,
    BoardReorderRequest, BoardSetIconRequest, BoardUnarchiveRequest, BoardView, BoardsListRequest,
    CoreError, DataChangeOp, DataEntity, ErrorCode,
};
use switchyard_store::CardQuery;

use super::common::{check_color, clean_name};
use crate::core::AppCore;
use crate::error::{err, invalid, not_found};
use crate::inner::{change, new_id};

const NAME_MAX: usize = 200;

impl AppCore {
    /// `boards_list`.
    pub async fn boards_list(&self, req: BoardsListRequest) -> Result<Vec<Board>, CoreError> {
        let include = req.include_archived.unwrap_or(false);
        self.inner.db(|s| s.boards_list(include))
    }

    /// `board_get`: the board and its non-archived cards, in card order (`commands.md`
    /// section 3). Takes the `seq` and the live copy first, then reads the database
    /// (`events.md` section 2, rule 4).
    pub async fn board_get(&self, req: BoardGetRequest) -> Result<BoardView, CoreError> {
        let ctx = self.inner.read_ctx_warm().await;
        let (board, rows) = self.inner.db(|s| {
            let board = s.board_get(&req.board_id)?;
            let rows = s.cards_list(CardQuery {
                board_id: Some(&req.board_id),
                include_archived: false,
            })?;
            Ok((board, rows))
        })?;
        let board = board
            .filter(|b| b.archived_at.is_none())
            .ok_or_else(|| not_found("board"))?;
        let cards = self.inner.summaries(&ctx, rows)?;
        Ok(BoardView {
            seq: ctx.seq,
            board,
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

    /// `board_set_icon`: the icon's text and colour; `null` (or blank text) returns to the
    /// derived value (`commands.md` section 4.2, "Space icon").
    pub async fn board_set_icon(&self, req: BoardSetIconRequest) -> Result<Board, CoreError> {
        let text = icon_text(req.text.as_deref())?;
        if let Some(color) = &req.color {
            check_color(color, "color")?;
        }
        let board = self.inner.db(|s| {
            s.board_set_icon(
                &req.board_id,
                text.as_deref(),
                req.color.as_deref(),
                self.inner.now(),
            )
        })?;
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
                "a card in the space has a live process",
            ));
        }
        let _shells = self.inner.close_shells_of(&cards).await;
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
}

/// The icon text of `board_set_icon`: trimmed; blank is `None`; else 1 or 2 characters, none
/// of them whitespace or a control character. Case is kept as given.
fn icon_text(raw: Option<&str>) -> Result<Option<String>, CoreError> {
    let Some(text) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > 2 {
        return Err(invalid("text", "must be at most 2 characters"));
    }
    if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid(
            "text",
            "must not contain spaces or control characters",
        ));
    }
    Ok(Some(text.to_string()))
}

#[cfg(test)]
mod icon_tests {
    use super::icon_text;

    #[test]
    fn icon_text_is_trimmed_blank_is_none_and_at_most_two_characters() {
        assert_eq!(icon_text(None).unwrap(), None);
        assert_eq!(icon_text(Some("  ")).unwrap(), None);
        assert_eq!(icon_text(Some(" Sy ")).unwrap().as_deref(), Some("Sy"));
        assert_eq!(icon_text(Some("É")).unwrap().as_deref(), Some("É"));
        assert!(icon_text(Some("abc")).is_err());
        assert!(icon_text(Some("a b")).is_err());
        assert!(icon_text(Some("a\u{7}")).is_err());
    }
}
