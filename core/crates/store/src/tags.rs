//! Tags (`commands.md` section 4.5, `schema.md` `tags`). Tags are global.

use rusqlite::{Connection, OptionalExtension, params};
use switchyard_model::Tag;
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::{Result, StoreError};

fn load_tag(conn: &Connection, id: &str) -> Result<Option<Tag>> {
    Ok(conn
        .query_row(
            "SELECT id, name, color FROM tags WHERE id = ?1",
            params![id],
            |r| {
                Ok(Tag {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                })
            },
        )
        .optional()?)
}

impl Store {
    /// The database refuses a duplicate name ignoring case, an empty name, a name over 50
    /// characters and a colour that is not lowercase `#rrggbb` ([`StoreError::Constraint`]).
    pub fn tag_create(&mut self, id: &str, name: &str, color: &str, now: EpochMs) -> Result<Tag> {
        self.conn.execute(
            "INSERT INTO tags (id, name, color, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, color, now],
        )?;
        load_tag(&self.conn, id)?.ok_or(StoreError::NotFound("tag"))
    }

    pub fn tag_get(&self, id: &str) -> Result<Option<Tag>> {
        load_tag(&self.conn, id)
    }

    /// By name, ignoring case.
    pub fn tags_list(&self) -> Result<Vec<Tag>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, color FROM tags ORDER BY name COLLATE NOCASE, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn tag_update(&mut self, id: &str, name: Option<&str>, color: Option<&str>) -> Result<Tag> {
        let tx = self.conn.transaction()?;
        if load_tag(&tx, id)?.is_none() {
            return Err(StoreError::NotFound("tag"));
        }
        if let Some(name) = name {
            tx.execute("UPDATE tags SET name = ?2 WHERE id = ?1", params![id, name])?;
        }
        if let Some(color) = color {
            tx.execute(
                "UPDATE tags SET color = ?2 WHERE id = ?1",
                params![id, color],
            )?;
        }
        let tag = load_tag(&tx, id)?.ok_or(StoreError::NotFound("tag"))?;
        tx.commit()?;
        Ok(tag)
    }

    /// Removes the tag from every card (`card_tags` cascades).
    pub fn tag_delete(&mut self, id: &str) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM tags WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(StoreError::NotFound("tag"));
        }
        Ok(())
    }
}
