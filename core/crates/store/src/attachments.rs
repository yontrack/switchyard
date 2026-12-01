//! Files attached to a card's draft prompt (`commands.md` section 4.13, `schema.md` section 3c).
//!
//! The store keeps the rows only. The file of a row is `<data dir>/attachments/<card id>/<name>`
//! and the core owns it; no path is stored.

use rusqlite::{Connection, Row, params};
use switchyard_model::{AttachmentKind, AttachmentWarning};
use switchyard_state::EpochMs;

use crate::Store;
use crate::cards::require_card;
use crate::error::{Result, StoreError};
use crate::util::{enum_from, enum_str, opt_enum_from, opt_enum_str, to_i64};

/// An attachment row, in `position` order.
#[derive(Clone, PartialEq, Eq)]
pub struct AttachmentRow {
    pub id: String,
    pub card_id: String,
    /// Dense from 0 per card.
    pub position: u32,
    pub name: String,
    pub size_bytes: u64,
    pub kind: AttachmentKind,
    pub warning: Option<AttachmentWarning>,
    pub created_at: EpochMs,
}

// The name is a user's file name.
impl std::fmt::Debug for AttachmentRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentRow")
            .field("id", &self.id)
            .field("card_id", &self.card_id)
            .field("position", &self.position)
            .field("size_bytes", &self.size_bytes)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Input of [`Store::attachments_add`].
#[derive(Clone, PartialEq, Eq)]
pub struct NewAttachment {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub kind: AttachmentKind,
    pub warning: Option<AttachmentWarning>,
}

impl std::fmt::Debug for NewAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewAttachment")
            .field("id", &self.id)
            .field("size_bytes", &self.size_bytes)
            .finish_non_exhaustive()
    }
}

const SELECT: &str = "SELECT id, card_id, position, name, size_bytes, kind, warning, created_at \
                      FROM card_attachments";

fn from_row(row: &Row<'_>) -> rusqlite::Result<Result<AttachmentRow>> {
    let position: i64 = row.get(2)?;
    let size: i64 = row.get(4)?;
    let kind: String = row.get(5)?;
    let warning: Option<String> = row.get(6)?;
    let build = || -> Result<AttachmentRow> {
        Ok(AttachmentRow {
            id: row.get(0)?,
            card_id: row.get(1)?,
            position: u32::try_from(position)
                .map_err(|_| StoreError::Corrupt("attachment position out of range".into()))?,
            name: row.get(3)?,
            size_bytes: u64::try_from(size)
                .map_err(|_| StoreError::Corrupt("attachment size out of range".into()))?,
            kind: enum_from(&kind)?,
            warning: opt_enum_from(warning)?,
            created_at: row.get(7)?,
        })
    };
    Ok(build())
}

pub(crate) fn list(conn: &Connection, card_id: &str) -> Result<Vec<AttachmentRow>> {
    let mut stmt = conn.prepare(&format!("{SELECT} WHERE card_id = ?1 ORDER BY position"))?;
    let rows = stmt.query_map(params![card_id], from_row)?;
    rows.map(|r| r?).collect()
}

fn touch(conn: &Connection, card_id: &str, now: EpochMs) -> Result<()> {
    conn.execute(
        "UPDATE cards SET updated_at = ?2 WHERE id = ?1",
        params![card_id, now],
    )?;
    Ok(())
}

impl Store {
    /// The card's attachments in order. A card without any, or an unknown card, gives none.
    pub fn attachments_list(&self, card_id: &str) -> Result<Vec<AttachmentRow>> {
        list(&self.conn, card_id)
    }

    /// One attachment of the card, or `None` (also when it belongs to another card).
    pub fn attachment_get(&self, card_id: &str, id: &str) -> Result<Option<AttachmentRow>> {
        use rusqlite::OptionalExtension;
        self.conn
            .query_row(
                &format!("{SELECT} WHERE card_id = ?1 AND id = ?2"),
                params![card_id, id],
                from_row,
            )
            .optional()?
            .transpose()
    }

    /// Appends the attachments, in order, in one transaction: all of them or none. The card
    /// must exist (`NotFound`); a name already on the card, compared ignoring case, is refused
    /// by the unique index (`Constraint`). The caller has applied the limits and chosen the
    /// names. Returns the card's attachments after the insert.
    pub fn attachments_add(
        &mut self,
        card_id: &str,
        items: &[NewAttachment],
        now: EpochMs,
    ) -> Result<Vec<AttachmentRow>> {
        let tx = self.conn.transaction()?;
        require_card(&tx, card_id)?;
        let existing: i64 = tx.query_row(
            "SELECT COUNT(*) FROM card_attachments WHERE card_id = ?1",
            params![card_id],
            |r| r.get(0),
        )?;
        for (index, item) in items.iter().enumerate() {
            let size = i64::try_from(item.size_bytes)
                .map_err(|_| StoreError::Invalid("attachment size out of range".into()))?;
            tx.execute(
                "INSERT INTO card_attachments (id, card_id, position, name, size_bytes, kind, \
                 warning, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    item.id,
                    card_id,
                    existing + to_i64(index),
                    item.name,
                    size,
                    enum_str(&item.kind),
                    opt_enum_str(&item.warning),
                    now,
                ],
            )?;
        }
        touch(&tx, card_id, now)?;
        let rows = list(&tx, card_id)?;
        tx.commit()?;
        Ok(rows)
    }

    /// Deletes one attachment row and renumbers the card's remaining positions in the same
    /// transaction. `NotFound("attachment")` when the card has no such attachment. Returns the
    /// deleted row (its name locates the file) and the remaining attachments.
    pub fn attachment_remove(
        &mut self,
        card_id: &str,
        id: &str,
        now: EpochMs,
    ) -> Result<(AttachmentRow, Vec<AttachmentRow>)> {
        let tx = self.conn.transaction()?;
        require_card(&tx, card_id)?;
        let removed = list(&tx, card_id)?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or(StoreError::NotFound("attachment"))?;
        tx.execute(
            "DELETE FROM card_attachments WHERE id = ?1 AND card_id = ?2",
            params![id, card_id],
        )?;
        tx.execute(
            "UPDATE card_attachments SET position = position - 1 \
             WHERE card_id = ?1 AND position > ?2",
            params![card_id, i64::from(removed.position)],
        )?;
        touch(&tx, card_id, now)?;
        let rows = list(&tx, card_id)?;
        tx.commit()?;
        Ok((removed, rows))
    }
}

impl Store {
    /// Every attachment's `(card_id, name)`, for the clean-up of folders and files left
    /// behind at start-up (`commands.md` section 4.13).
    pub fn attachments_all_names(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT card_id, name FROM card_attachments")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
