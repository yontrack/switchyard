//! Cost snapshots and the cost rule (`commands.md` section 4.10, `schema.md` `cost_snapshots`).
//!
//! Every value is an API-equivalent estimate, never a bill.

use std::collections::HashMap;

use rusqlite::{Row, params};
use switchyard_model::{CostSource, CostTotal};
use switchyard_state::EpochMs;

use crate::Store;
use crate::error::Result;
use crate::util::{enum_from, enum_str};

/// Input of [`Store::cost_snapshot_insert`]. Write rates (`schema.md` section 6: every
/// `costState`, `statusLine` at most once per 10 s per session plus the last before exit) are
/// the caller's.
#[derive(Debug, Clone, PartialEq)]
pub struct NewCostSnapshot {
    pub session_id: String,
    pub launch_id: String,
    pub cli_session_id: Option<String>,
    pub at: EpochMs,
    pub source: CostSource,
    pub is_final: bool,
    pub cost_usd: f64,
    /// The CLI reported `hasUnknownModelCost`.
    pub incomplete: bool,
    pub model_id: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_read_tokens: Option<i64>,
    pub cache_creation_tokens: Option<i64>,
    pub thinking_tokens: Option<i64>,
    pub total_duration_ms: Option<i64>,
    pub api_duration_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CostSnapshotRow {
    pub id: i64,
    pub snapshot: NewCostSnapshot,
}

/// A card's cost under the rule of `commands.md` section 4.10.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardCost {
    pub usd: f64,
    pub incomplete: bool,
}

const COST_SELECT: &str = "SELECT id, session_id, launch_id, cli_session_id, at, source, \
     is_final, cost_usd, incomplete, model_id, input_tokens, output_tokens, cache_read_tokens, \
     cache_creation_tokens, thinking_tokens, total_duration_ms, api_duration_ms \
     FROM cost_snapshots";

fn cost_from_row(row: &Row<'_>) -> rusqlite::Result<Result<CostSnapshotRow>> {
    let source: String = row.get(5)?;
    let build = || -> Result<CostSnapshotRow> {
        Ok(CostSnapshotRow {
            id: row.get(0)?,
            snapshot: NewCostSnapshot {
                session_id: row.get(1)?,
                launch_id: row.get(2)?,
                cli_session_id: row.get(3)?,
                at: row.get(4)?,
                source: enum_from(&source)?,
                is_final: row.get(6)?,
                cost_usd: row.get(7)?,
                incomplete: row.get(8)?,
                model_id: row.get(9)?,
                input_tokens: row.get(10)?,
                output_tokens: row.get(11)?,
                cache_read_tokens: row.get(12)?,
                cache_creation_tokens: row.get(13)?,
                thinking_tokens: row.get(14)?,
                total_duration_ms: row.get(15)?,
                api_duration_ms: row.get(16)?,
            },
        })
    };
    Ok(build())
}

impl Store {
    pub fn cost_snapshot_insert(&mut self, new: &NewCostSnapshot) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO cost_snapshots (session_id, launch_id, cli_session_id, at, source, \
             is_final, cost_usd, incomplete, model_id, input_tokens, output_tokens, \
             cache_read_tokens, cache_creation_tokens, thinking_tokens, total_duration_ms, \
             api_duration_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, \
             ?14, ?15, ?16)",
            params![
                new.session_id,
                new.launch_id,
                new.cli_session_id,
                new.at,
                enum_str(&new.source),
                new.is_final,
                new.cost_usd,
                new.incomplete,
                new.model_id,
                new.input_tokens,
                new.output_tokens,
                new.cache_read_tokens,
                new.cache_creation_tokens,
                new.thinking_tokens,
                new.total_duration_ms,
                new.api_duration_ms,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The newest snapshot of the session (latest `at`, then latest ID).
    pub fn latest_cost_snapshot(&self, session_id: &str) -> Result<Option<CostSnapshotRow>> {
        let sql = format!("{COST_SELECT} WHERE session_id = ?1 ORDER BY at DESC, id DESC LIMIT 1");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query_map(params![session_id], cost_from_row)?;
        rows.next().transpose()?.transpose()
    }

    /// A session's snapshots, oldest first.
    pub fn cost_snapshots(&self, session_id: &str) -> Result<Vec<CostSnapshotRow>> {
        let sql = format!("{COST_SELECT} WHERE session_id = ?1 ORDER BY at, id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![session_id], cost_from_row)?;
        rows.map(|r| r?).collect()
    }

    /// Every card's cost: the sum, over its distinct CLI session IDs, of the latest snapshot of
    /// each (the CLI's figures are cumulative across resumes, so launches are never summed).
    /// The CLI session ID is the snapshot's own, else the session's, else (Generic) the session
    /// record itself. Cards with no snapshot are absent. A cost is `incomplete` if any
    /// included snapshot is. Archived cards are included: the caller picks the cards.
    pub fn all_card_costs(&self) -> Result<HashMap<String, CardCost>> {
        let mut stmt = self.conn.prepare(
            "WITH ranked AS ( \
               SELECT s.card_id AS card_id, cs.cost_usd AS cost_usd, cs.incomplete AS incomplete, \
                      ROW_NUMBER() OVER ( \
                        PARTITION BY s.card_id, COALESCE(cs.cli_session_id, s.cli_session_id, s.id) \
                        ORDER BY cs.at DESC, cs.id DESC) AS rn \
               FROM cost_snapshots cs JOIN sessions s ON s.id = cs.session_id) \
             SELECT card_id, SUM(cost_usd), MAX(incomplete) FROM ranked WHERE rn = 1 \
             GROUP BY card_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (card_id, usd, incomplete) = row?;
            map.insert(card_id, CardCost { usd, incomplete });
        }
        Ok(map)
    }

    /// The total of the given cards (`CostTotal`): `cardCount` is the number of IDs,
    /// `cardsWithCost` those with a snapshot. The caller passes the non-archived cards of the
    /// board or view.
    pub fn cost_total(&self, card_ids: &[String]) -> Result<CostTotal> {
        let costs = self.all_card_costs()?;
        let mut total = CostTotal {
            usd: 0.0,
            card_count: u32::try_from(card_ids.len()).unwrap_or(u32::MAX),
            cards_with_cost: 0,
            incomplete: false,
        };
        for id in card_ids {
            if let Some(cost) = costs.get(id) {
                total.usd += cost.usd;
                total.cards_with_cost += 1;
                total.incomplete |= cost.incomplete;
            }
        }
        Ok(total)
    }
}
