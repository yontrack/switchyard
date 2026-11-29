//! Custom views (`commands.md` section 4.6, `schema.md` `views`). Built-in views are not stored.

use rusqlite::{Connection, OptionalExtension, Row, params};
use switchyard_model::{CardFilter, ViewDisplay};
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::{Result, StoreError};
use crate::ordering::{Scope, place, renumber};
use crate::util::{enum_from, enum_str, json_text, to_u32};

/// A stored custom view. `count` and `highlight` of the wire `View` are computed by the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewRow {
    pub id: String,
    pub name: String,
    pub filter: CardFilter,
    pub display: ViewDisplay,
    pub position: u32,
    pub created_at: EpochMs,
    pub updated_at: EpochMs,
}

const VIEW_SELECT: &str =
    "SELECT id, name, filter_json, display, position, created_at, updated_at FROM views";

fn view_from_row(row: &Row<'_>) -> rusqlite::Result<Result<ViewRow>> {
    let filter_json: String = row.get(2)?;
    let display: String = row.get(3)?;
    let position: i64 = row.get(4)?;
    let build = || -> Result<ViewRow> {
        Ok(ViewRow {
            id: row.get(0)?,
            name: row.get(1)?,
            filter: serde_json::from_str(&filter_json)?,
            display: enum_from(&display)?,
            position: to_u32(position)?,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    };
    Ok(build())
}

fn load_view(conn: &Connection, id: &str) -> Result<Option<ViewRow>> {
    let sql = format!("{VIEW_SELECT} WHERE id = ?1");
    conn.query_row(&sql, params![id], view_from_row)
        .optional()?
        .transpose()
}

fn all_views(conn: &Connection) -> Result<Vec<ViewRow>> {
    let sql = format!("{VIEW_SELECT} ORDER BY position, id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], view_from_row)?;
    rows.map(|r| r?).collect()
}

impl Store {
    /// A new custom view, appended last.
    pub fn view_create(
        &mut self,
        id: &str,
        name: &str,
        filter: &CardFilter,
        display: ViewDisplay,
        now: EpochMs,
    ) -> Result<ViewRow> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO views (id, name, filter_json, display, position, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![
                id,
                name,
                json_text(filter)?,
                enum_str(&display),
                i64::MAX,
                now
            ],
        )?;
        place(&tx, Scope::Views, id, None)?;
        let view = load_view(&tx, id)?.ok_or(StoreError::NotFound("view"))?;
        tx.commit()?;
        Ok(view)
    }

    pub fn view_get(&self, id: &str) -> Result<Option<ViewRow>> {
        load_view(&self.conn, id)
    }

    /// Custom views by position.
    pub fn views_list(&self) -> Result<Vec<ViewRow>> {
        all_views(&self.conn)
    }

    pub fn view_update(
        &mut self,
        id: &str,
        name: Option<&str>,
        filter: Option<&CardFilter>,
        display: Option<ViewDisplay>,
        now: EpochMs,
    ) -> Result<ViewRow> {
        let tx = self.conn.transaction()?;
        if load_view(&tx, id)?.is_none() {
            return Err(StoreError::NotFound("view"));
        }
        if let Some(name) = name {
            tx.execute(
                "UPDATE views SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?;
        }
        if let Some(filter) = filter {
            tx.execute(
                "UPDATE views SET filter_json = ?2 WHERE id = ?1",
                params![id, json_text(filter)?],
            )?;
        }
        if let Some(display) = display {
            tx.execute(
                "UPDATE views SET display = ?2 WHERE id = ?1",
                params![id, enum_str(&display)],
            )?;
        }
        tx.execute(
            "UPDATE views SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let view = load_view(&tx, id)?.ok_or(StoreError::NotFound("view"))?;
        tx.commit()?;
        Ok(view)
    }

    /// Returns every custom view in the new order.
    pub fn view_reorder(&mut self, id: &str, to_index: u32, now: EpochMs) -> Result<Vec<ViewRow>> {
        let tx = self.conn.transaction()?;
        if load_view(&tx, id)?.is_none() {
            return Err(StoreError::NotFound("view"));
        }
        place(&tx, Scope::Views, id, Some(to_index))?;
        tx.execute(
            "UPDATE views SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let views = all_views(&tx)?;
        tx.commit()?;
        Ok(views)
    }

    pub fn view_delete(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute("DELETE FROM views WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(StoreError::NotFound("view"));
        }
        renumber(&tx, Scope::Views)?;
        tx.commit()?;
        Ok(())
    }
}
