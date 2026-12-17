//! Notes on a space (`commands.md` section 4.19, `schema.md` section 3k).
//!
//! A space note is private user text, stored exactly as typed, ordered by a dense `position`
//! within its space. It never reaches the state machine, a session or the agent except through
//! `board_note_start`. Bodies are never logged: `Debug` prints lengths only, and no error
//! produced here carries a body.

use rusqlite::{OptionalExtension, Row, params};
use switchyard_state::EpochMs;

use crate::cards::{board_is_active, insert_card, require_card};
use crate::error::{Result, StoreError};
use crate::notes::{invalid_body, validate_note_body};
use crate::ordering::{Scope, place, renumber};
use crate::util::to_u32;
use crate::{CardRow, NewCard, Store};

/// A space note as stored.
#[derive(Clone, PartialEq, Eq)]
pub struct BoardNoteRow {
    pub id: String,
    pub board_id: String,
    /// As typed, not trimmed. User text: never logged.
    pub body: String,
    /// Dense from 0 within the space.
    pub position: u32,
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
}

impl std::fmt::Debug for BoardNoteRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoardNoteRow")
            .field("id", &self.id)
            .field("board_id", &self.board_id)
            .field("body_len", &self.body.len())
            .field("position", &self.position)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

const SELECT: &str = "SELECT id, board_id, body, position, created_at, updated_at FROM board_notes";

fn from_row(row: &Row<'_>) -> rusqlite::Result<(BoardNoteRow, i64)> {
    let position: i64 = row.get(3)?;
    Ok((
        BoardNoteRow {
            id: row.get(0)?,
            board_id: row.get(1)?,
            body: row.get(2)?,
            position: 0,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
        },
        position,
    ))
}

fn finish((mut row, position): (BoardNoteRow, i64)) -> Result<BoardNoteRow> {
    row.position = to_u32(position)?;
    Ok(row)
}

fn load(conn: &rusqlite::Connection, id: &str) -> Result<Option<BoardNoteRow>> {
    conn.query_row(&format!("{SELECT} WHERE id = ?1"), params![id], from_row)
        .optional()?
        .map(finish)
        .transpose()
}

fn load_all(conn: &rusqlite::Connection, board_id: &str) -> Result<Vec<BoardNoteRow>> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT} WHERE board_id = ?1 ORDER BY position, id"
    ))?;
    let rows = stmt.query_map(params![board_id], from_row)?;
    rows.map(|r| finish(r?)).collect()
}

fn require_board(conn: &rusqlite::Connection, board_id: &str) -> Result<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM boards WHERE id = ?1)",
        params![board_id],
        |r| r.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(StoreError::NotFound("board"))
    }
}

/// The note, on an active board; otherwise `NotFound("note")`.
fn require_writable_note(conn: &rusqlite::Connection, id: &str) -> Result<BoardNoteRow> {
    let note = load(conn, id)?.ok_or(StoreError::NotFound("note"))?;
    if !board_is_active(conn, &note.board_id)? {
        return Err(StoreError::NotFound("note"));
    }
    Ok(note)
}

fn insert_note(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    board_id: &str,
    body: &str,
    to_index: Option<u32>,
    created_at: EpochMs,
    updated_at: EpochMs,
) -> Result<BoardNoteRow> {
    // The position is final after `place`; the placeholder is never visible.
    tx.execute(
        "INSERT INTO board_notes (id, board_id, body, position, created_at, updated_at) \
         VALUES (?1, ?2, ?3, 0, ?4, ?5)",
        params![id, board_id, body, created_at, updated_at],
    )?;
    place(
        tx,
        Scope::BoardNotes { board_id },
        id,
        Some(to_index.unwrap_or(0)),
    )?;
    load(tx, id)?.ok_or(StoreError::NotFound("note"))
}

impl Store {
    /// The space's notes by position. An archived space is listed too; an unknown one is
    /// `NotFound("board")`.
    pub fn board_notes_list(&self, board_id: &str) -> Result<Vec<BoardNoteRow>> {
        require_board(&self.conn, board_id)?;
        load_all(&self.conn, board_id)
    }

    /// One note, or `None`.
    pub fn board_note_get(&self, id: &str) -> Result<Option<BoardNoteRow>> {
        load(&self.conn, id)
    }

    /// Adds a note at `to_index` (default 0, the top; above the count means last) and
    /// renumbers. The board must be active (`NotFound("board")`); the body must pass
    /// [`validate_note_body`] (`StoreError::Invalid`, the message never holds the body).
    pub fn board_note_create(
        &mut self,
        id: &str,
        board_id: &str,
        body: &str,
        to_index: Option<u32>,
        now: EpochMs,
    ) -> Result<BoardNoteRow> {
        validate_note_body(body).map_err(invalid_body)?;
        let tx = self.conn.transaction()?;
        if !board_is_active(&tx, board_id)? {
            return Err(StoreError::NotFound("board"));
        }
        let row = insert_note(&tx, id, board_id, body, to_index, now, now)?;
        tx.commit()?;
        Ok(row)
    }

    /// Replaces the body. `updated_at` becomes `now` only when the body differs (and never goes
    /// below `created_at`); the position never changes. Returns the note and whether it
    /// changed. A note of an archived board is `NotFound("note")`.
    pub fn board_note_update(
        &mut self,
        id: &str,
        body: &str,
        now: EpochMs,
    ) -> Result<(BoardNoteRow, bool)> {
        validate_note_body(body).map_err(invalid_body)?;
        let tx = self.conn.transaction()?;
        let current = require_writable_note(&tx, id)?;
        if current.body == body {
            return Ok((current, false));
        }
        let updated_at = now.max(current.created_at);
        tx.execute(
            "UPDATE board_notes SET body = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, body, updated_at],
        )?;
        let row = load(&tx, id)?.ok_or(StoreError::NotFound("note"))?;
        tx.commit()?;
        Ok((row, true))
    }

    /// Deletes a note, renumbers the rest and returns its board's ID.
    pub fn board_note_delete(&mut self, id: &str) -> Result<String> {
        let tx = self.conn.transaction()?;
        let current = require_writable_note(&tx, id)?;
        tx.execute("DELETE FROM board_notes WHERE id = ?1", params![id])?;
        renumber(
            &tx,
            Scope::BoardNotes {
                board_id: &current.board_id,
            },
        )?;
        tx.commit()?;
        Ok(current.board_id)
    }

    /// Moves a note to `to_index` (above the count means last) and returns the space's notes
    /// by position.
    pub fn board_note_move(&mut self, id: &str, to_index: u32) -> Result<Vec<BoardNoteRow>> {
        let tx = self.conn.transaction()?;
        let current = require_writable_note(&tx, id)?;
        place(
            &tx,
            Scope::BoardNotes {
                board_id: &current.board_id,
            },
            id,
            Some(to_index),
        )?;
        let rows = load_all(&tx, &current.board_id)?;
        tx.commit()?;
        Ok(rows)
    }

    /// The commit of `board_note_start` (`commands.md` section 4.19 step 4), in one
    /// transaction: re-reads the note (gone or on an archived board: `NotFound("note")`,
    /// nothing changed), creates the card on the note's board with the note's body, as stored
    /// now, as its draft prompt (`new.draft_prompt` and `new.board_id` are replaced), makes it
    /// follow its board with `repository_ids`, deletes the note and renumbers the rest.
    pub fn board_note_start_commit(
        &mut self,
        note_id: &str,
        new: &NewCard,
        repository_ids: &[String],
    ) -> Result<CardRow> {
        let tx = self.conn.transaction()?;
        let note = require_writable_note(&tx, note_id)?;
        let mut new = new.clone();
        new.board_id = note.board_id.clone();
        new.draft_prompt = note.body;
        insert_card(&tx, &new)?;
        tx.execute(
            "UPDATE cards SET uses_board_repositories = 1 WHERE id = ?1",
            params![new.id],
        )?;
        crate::board_repositories::write_selection(&tx, &new.id, &new.board_id, repository_ids)?;
        tx.execute("DELETE FROM board_notes WHERE id = ?1", params![note_id])?;
        renumber(
            &tx,
            Scope::BoardNotes {
                board_id: &new.board_id,
            },
        )?;
        let card = require_card(&tx, &new.id)?;
        tx.commit()?;
        Ok(card)
    }

    /// `card_note_move_to_board`: in one transaction, deletes the card note and inserts a space
    /// note with the same body, `created_at` and `updated_at` at index 0 of the card's space,
    /// with the new ID. Same refusals as [`Store::card_note_update`]: the card or its board
    /// archived is `NotFound("note")`. Returns the new note.
    pub fn card_note_move_to_board(
        &mut self,
        card_note_id: &str,
        new_id: &str,
    ) -> Result<BoardNoteRow> {
        let tx = self.conn.transaction()?;
        let current =
            crate::notes::load_card_note(&tx, card_note_id)?.ok_or(StoreError::NotFound("note"))?;
        let card = require_card(&tx, &current.card_id).map_err(|_| StoreError::NotFound("note"))?;
        if card.archived_at.is_some() || !board_is_active(&tx, &card.board_id)? {
            return Err(StoreError::NotFound("note"));
        }
        tx.execute(
            "DELETE FROM card_notes WHERE id = ?1",
            params![card_note_id],
        )?;
        let row = insert_note(
            &tx,
            new_id,
            &card.board_id,
            &current.body,
            Some(0),
            current.created_at,
            current.updated_at,
        )?;
        tx.commit()?;
        Ok(row)
    }
}
