//! `commands.md` section 4.17: private notes on a card.
//!
//! A note never reaches the state machine, the card's state, the session or the agent, and its
//! body is user text: never logged, never in an error message.

use switchyard_model::{
    BoardNote, CardNote, CardNoteCreateRequest, CardNoteDeleteRequest, CardNoteMoveToBoardRequest,
    CardNoteUpdateRequest, CardNotesListRequest, CoreError, DataChangeOp, DataEntity,
};
use switchyard_store::{CardNoteRow, validate_note_body};

use crate::core::AppCore;
use crate::error::invalid;
use crate::inner::{change, new_id};

fn dto(row: CardNoteRow) -> CardNote {
    CardNote {
        id: row.id,
        card_id: row.card_id,
        body: row.body,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

/// `invalidArgument` with `field: 'body'`, `reason: 'empty'` or `'tooLong'`.
fn check_body(body: &str) -> Result<(), CoreError> {
    validate_note_body(body).map_err(|e| invalid("body", e.reason()))
}

impl AppCore {
    /// `card_notes_list`: newest first. An archived card is listed too.
    pub async fn card_notes_list(
        &self,
        req: CardNotesListRequest,
    ) -> Result<Vec<CardNote>, CoreError> {
        let rows = self.inner.db(|s| s.card_notes_list(&req.card_id))?;
        Ok(rows.into_iter().map(dto).collect())
    }

    /// `card_note_create`: refused (`notFound`) on an archived card or a card of an archived
    /// board.
    pub async fn card_note_create(
        &self,
        req: CardNoteCreateRequest,
    ) -> Result<CardNote, CoreError> {
        let inner = &self.inner;
        check_body(&req.body)?;
        let row =
            inner.db(|s| s.card_note_create(&new_id(), &req.card_id, &req.body, inner.now()))?;
        inner.data_changed(vec![
            change(DataEntity::Card, &[&row.card_id], DataChangeOp::Upsert),
            change(DataEntity::CardNotes, &[&row.card_id], DataChangeOp::Upsert),
        ]);
        Ok(dto(row))
    }

    /// `card_note_update`: `updatedAt` moves only when the body differs; an identical body
    /// changes nothing and emits nothing.
    pub async fn card_note_update(
        &self,
        req: CardNoteUpdateRequest,
    ) -> Result<CardNote, CoreError> {
        let inner = &self.inner;
        check_body(&req.body)?;
        let (row, changed) =
            inner.db(|s| s.card_note_update(&req.note_id, &req.body, inner.now()))?;
        if changed {
            inner.data_changed(vec![change(
                DataEntity::CardNotes,
                &[&row.card_id],
                DataChangeOp::Upsert,
            )]);
        }
        Ok(dto(row))
    }

    /// `card_note_delete`.
    pub async fn card_note_delete(&self, req: CardNoteDeleteRequest) -> Result<(), CoreError> {
        let inner = &self.inner;
        let card_id = inner.db(|s| s.card_note_delete(&req.note_id))?;
        inner.data_changed(vec![
            change(DataEntity::Card, &[&card_id], DataChangeOp::Upsert),
            change(DataEntity::CardNotes, &[&card_id], DataChangeOp::Upsert),
        ]);
        Ok(())
    }

    /// `card_note_move_to_board` (`commands.md` section 4.19): in one transaction, deletes the
    /// card note and adds a space note with the same body and times at the top of the card's
    /// space. Refused (`notFound`) when the card or its space is archived.
    pub async fn card_note_move_to_board(
        &self,
        req: CardNoteMoveToBoardRequest,
    ) -> Result<BoardNote, CoreError> {
        let inner = &self.inner;
        let card_id = inner
            .db(|s| s.card_note_get(&req.note_id))?
            .ok_or_else(|| crate::error::not_found("note"))?
            .card_id;
        let row = inner.db(|s| s.card_note_move_to_board(&req.note_id, &new_id()))?;
        inner.data_changed(vec![
            change(DataEntity::Card, &[&card_id], DataChangeOp::Upsert),
            change(DataEntity::CardNotes, &[&card_id], DataChangeOp::Upsert),
            change(
                DataEntity::BoardNotes,
                &[&row.board_id],
                DataChangeOp::Upsert,
            ),
        ]);
        Ok(super::board_notes::dto(row))
    }
}
