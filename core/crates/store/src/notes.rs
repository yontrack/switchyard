//! Notes on a card (`commands.md` section 4.17, `schema.md` section 3i, issue #32).
//!
//! A note is private user text, stored exactly as typed. It never reaches the state machine,
//! the session or the agent. Bodies are never logged: `Debug` prints lengths only, and no
//! error produced here carries a body.

use rusqlite::{OptionalExtension, Row, params};
use switchyard_state::EpochMs;

use crate::Store;
use crate::cards::{board_is_active, require_card};
use crate::error::{Result, StoreError};

/// The longest body, in bytes of UTF-8.
pub const CARD_NOTE_MAX_BYTES: usize = 65_536;

/// Why a body is refused (`invalidArgument`, `field: 'body'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteBodyError {
    /// Empty after `trim`.
    Empty,
    /// Over [`CARD_NOTE_MAX_BYTES`].
    TooLong,
}

impl NoteBodyError {
    /// The `reason` of the wire error.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::TooLong => "tooLong",
        }
    }
}

/// The body rules of `commands.md` section 4.17.
pub fn validate_note_body(body: &str) -> std::result::Result<(), NoteBodyError> {
    if body.trim().is_empty() {
        Err(NoteBodyError::Empty)
    } else if body.len() > CARD_NOTE_MAX_BYTES {
        Err(NoteBodyError::TooLong)
    } else {
        Ok(())
    }
}

/// A note as stored.
#[derive(Clone, PartialEq, Eq)]
pub struct CardNoteRow {
    pub id: String,
    pub card_id: String,
    /// As typed, not trimmed. User text: never logged.
    pub body: String,
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
}

impl std::fmt::Debug for CardNoteRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardNoteRow")
            .field("id", &self.id)
            .field("card_id", &self.card_id)
            .field("body_len", &self.body.len())
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

const SELECT: &str = "SELECT id, card_id, body, created_at, updated_at FROM card_notes";

fn from_row(row: &Row<'_>) -> rusqlite::Result<CardNoteRow> {
    Ok(CardNoteRow {
        id: row.get(0)?,
        card_id: row.get(1)?,
        body: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

pub(crate) fn invalid_body(e: NoteBodyError) -> StoreError {
    StoreError::Invalid(format!("note body: {}", e.reason()))
}

pub(crate) fn load_card_note(conn: &rusqlite::Connection, id: &str) -> Result<Option<CardNoteRow>> {
    Ok(conn
        .query_row(&format!("{SELECT} WHERE id = ?1"), params![id], from_row)
        .optional()?)
}

/// The card exists, is not archived and its board is not archived: the notes are writable.
fn require_writable_card(conn: &rusqlite::Connection, card_id: &str) -> Result<()> {
    let card = require_card(conn, card_id)?;
    if card.archived_at.is_some() || !board_is_active(conn, &card.board_id)? {
        return Err(StoreError::NotFound("card"));
    }
    Ok(())
}

impl Store {
    /// The card's notes, newest first: `created_at` descending, then `id` descending. An
    /// archived card is listed too. An unknown card is `NotFound("card")`.
    pub fn card_notes_list(&self, card_id: &str) -> Result<Vec<CardNoteRow>> {
        require_card(&self.conn, card_id)?;
        let mut stmt = self.conn.prepare(&format!(
            "{SELECT} WHERE card_id = ?1 ORDER BY created_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map(params![card_id], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One note, or `None`.
    pub fn card_note_get(&self, id: &str) -> Result<Option<CardNoteRow>> {
        load_card_note(&self.conn, id)
    }

    /// Adds a note with `created_at = updated_at = now`. The card must be active, on an active
    /// board (`NotFound("card")`); the body must pass [`validate_note_body`]
    /// (`StoreError::Invalid`, the message names the reason, never the body). The card itself is
    /// not touched.
    pub fn card_note_create(
        &mut self,
        id: &str,
        card_id: &str,
        body: &str,
        now: EpochMs,
    ) -> Result<CardNoteRow> {
        validate_note_body(body).map_err(invalid_body)?;
        let tx = self.conn.transaction()?;
        require_writable_card(&tx, card_id)?;
        tx.execute(
            "INSERT INTO card_notes (id, card_id, body, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, card_id, body, now],
        )?;
        let row = load_card_note(&tx, id)?.ok_or(StoreError::NotFound("note"))?;
        tx.commit()?;
        Ok(row)
    }

    /// Replaces the body. `updated_at` becomes `now` only when the body differs from the stored
    /// one (and never goes below `created_at`); an identical body changes nothing. Returns the
    /// note and whether it changed. A note of an archived card, or of a card of an archived
    /// board, is `NotFound("note")`.
    pub fn card_note_update(
        &mut self,
        id: &str,
        body: &str,
        now: EpochMs,
    ) -> Result<(CardNoteRow, bool)> {
        validate_note_body(body).map_err(invalid_body)?;
        let tx = self.conn.transaction()?;
        let current = load_card_note(&tx, id)?.ok_or(StoreError::NotFound("note"))?;
        require_writable_card(&tx, &current.card_id).map_err(|_| StoreError::NotFound("note"))?;
        if current.body == body {
            return Ok((current, false));
        }
        let updated_at = now.max(current.created_at);
        tx.execute(
            "UPDATE card_notes SET body = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, body, updated_at],
        )?;
        let row = load_card_note(&tx, id)?.ok_or(StoreError::NotFound("note"))?;
        tx.commit()?;
        Ok((row, true))
    }

    /// Deletes a note and returns its card's ID. Same refusals as [`Store::card_note_update`].
    pub fn card_note_delete(&mut self, id: &str) -> Result<String> {
        let tx = self.conn.transaction()?;
        let current = load_card_note(&tx, id)?.ok_or(StoreError::NotFound("note"))?;
        require_writable_card(&tx, &current.card_id).map_err(|_| StoreError::NotFound("note"))?;
        tx.execute("DELETE FROM card_notes WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(current.card_id)
    }
}
