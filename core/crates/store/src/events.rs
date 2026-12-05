//! The per-session event log (`schema.md` `session_events`, section 5 and 6).
//!
//! The log is replayable: `(at, event_type, detail_json)` deserialises back to the exact
//! `MachineInput`, because `detail_json` is the serialised `MachineEvent` without its `type`
//! tag. Its keys are therefore exactly the event fields of `state-machine.md` section 4, and
//! this module refuses any other key, so no prompt, tool input or terminal content can reach
//! the table through it.

use rusqlite::{Connection, Row, params};
use serde_json::{Map, Value};
use switchyard_model::CauseSource;
use switchyard_state::{Disposition, EpochMs, MachineEvent, SessionState};

use crate::Store;
use crate::error::{Result, StoreError};
use crate::util::{enum_from, enum_str};

/// The only keys `detail_json` may hold (`schema.md` section 5). `reason` is the `SessionEnd`
/// reason or the auto-mode classifier's denial reason, `error` the `StopFailure` error type,
/// `name` the hook name (`Notification:<type>`). None carries prompt, tool input or terminal
/// content.
pub const EVENT_DETAIL_KEYS: &[&str] = &[
    "resume",
    "initialPrompt",
    "hooksExpected",
    "source",
    "subagent",
    "toolUseId",
    "toolName",
    "isInterrupt",
    "rejectedCalls",
    "backgroundAgents",
    "reason",
    "error",
    "name",
    "beforeRun",
    "hasInterruptedMessageId",
    "by",
    "code",
    "signal",
    "timer",
    "generation",
];

/// Input of [`Store::session_event_insert`]: one machine input fed to a card's session, with
/// what the machine did with it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSessionEvent<'a> {
    pub session_id: &'a str,
    pub launch_id: &'a str,
    pub at: EpochMs,
    pub source: CauseSource,
    pub event: &'a MachineEvent,
    pub disposition: Disposition,
    pub state_before: SessionState,
    pub state_after: SessionState,
    /// `StepOutput.row`, for example `T17`; `None` under D0.
    pub row_id: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionEventRow {
    pub id: i64,
    pub session_id: String,
    pub launch_id: String,
    pub at: EpochMs,
    pub source: CauseSource,
    pub disposition: Disposition,
    pub state_before: SessionState,
    pub state_after: SessionState,
    pub row_id: Option<String>,
    /// Rebuilt from `event_type` and `detail_json`: the exact input that was fed.
    pub event: MachineEvent,
}

/// Splits a serialised `MachineEvent` into its type name and its detail object, and refuses a
/// detail key outside [`EVENT_DETAIL_KEYS`].
pub(crate) fn split_event(event: &MachineEvent) -> Result<(String, Map<String, Value>)> {
    let Value::Object(mut map) = serde_json::to_value(event)? else {
        return Err(StoreError::Invalid(
            "event does not serialise to an object".into(),
        ));
    };
    let Some(Value::String(event_type)) = map.remove("type") else {
        return Err(StoreError::Invalid("event has no type tag".into()));
    };
    check_detail_keys(&map)?;
    Ok((event_type, map))
}

/// Refuses any key outside the allowlist.
pub fn check_detail_keys(detail: &Map<String, Value>) -> Result<()> {
    for key in detail.keys() {
        if !EVENT_DETAIL_KEYS.contains(&key.as_str()) {
            return Err(StoreError::Invalid(format!(
                "event detail key {key:?} is not allowed in the event log"
            )));
        }
    }
    Ok(())
}

const EVENT_SELECT: &str = "SELECT id, session_id, launch_id, at, source, event_type, \
     disposition, state_before, state_after, row_id, detail_json FROM session_events";

fn event_from_row(row: &Row<'_>) -> rusqlite::Result<Result<SessionEventRow>> {
    let source: String = row.get(4)?;
    let event_type: String = row.get(5)?;
    let disposition: String = row.get(6)?;
    let before: String = row.get(7)?;
    let after: String = row.get(8)?;
    let detail: String = row.get(10)?;
    let build = || -> Result<SessionEventRow> {
        let Value::Object(mut map) = serde_json::from_str::<Value>(&detail)? else {
            return Err(StoreError::Corrupt("event detail is not an object".into()));
        };
        check_detail_keys(&map)?;
        map.insert("type".into(), Value::String(event_type));
        Ok(SessionEventRow {
            id: row.get(0)?,
            session_id: row.get(1)?,
            launch_id: row.get(2)?,
            at: row.get(3)?,
            source: enum_from(&source)?,
            disposition: enum_from(&disposition)?,
            state_before: enum_from(&before)?,
            state_after: enum_from(&after)?,
            row_id: row.get(9)?,
            event: serde_json::from_value(Value::Object(map))?,
        })
    };
    Ok(build())
}

fn events_of(conn: &Connection, session_id: &str) -> Result<Vec<SessionEventRow>> {
    let sql = format!("{EVENT_SELECT} WHERE session_id = ?1 ORDER BY id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![session_id], event_from_row)?;
    rows.map(|r| r?).collect()
}

fn is_active(state: SessionState) -> bool {
    matches!(
        state,
        SessionState::Running | SessionState::NeedsPermission | SessionState::Stuck
    )
}

impl Store {
    /// Appends one row to the session's log. The `detail_json` is the event's own fields; a
    /// key outside the allowlist is refused ([`StoreError::Invalid`]) and nothing is written.
    pub fn session_event_insert(&mut self, new: &NewSessionEvent<'_>) -> Result<i64> {
        let (event_type, detail) = split_event(new.event)?;
        self.conn.execute(
            "INSERT INTO session_events (session_id, launch_id, at, source, event_type, \
             disposition, state_before, state_after, row_id, detail_json) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                new.session_id,
                new.launch_id,
                new.at,
                enum_str(&new.source),
                event_type,
                enum_str(&new.disposition),
                enum_str(&new.state_before),
                enum_str(&new.state_after),
                new.row_id,
                serde_json::to_string(&Value::Object(detail))?,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The session's log in insertion order, each event rebuilt as the exact input that was fed.
    pub fn session_events(&self, session_id: &str) -> Result<Vec<SessionEventRow>> {
        events_of(&self.conn, session_id)
    }

    /// `activeDurationMs` (`commands.md` section 3): the time the session spent in `running`,
    /// `needsPermission` and `stuck`, from the log. Each event starts the state it ended in at
    /// its `at`, which lasts until the next event; a final state that is still active lasts
    /// until `now`.
    pub fn active_duration_ms(&self, session_id: &str, now: EpochMs) -> Result<u64> {
        let events = events_of(&self.conn, session_id)?;
        let mut total: i64 = 0;
        let mut current: Option<(SessionState, EpochMs)> = None;
        for event in &events {
            if let Some((state, since)) = current
                && is_active(state)
            {
                total += (event.at - since).max(0);
            }
            current = Some((event.state_after, event.at));
        }
        if let Some((state, since)) = current
            && is_active(state)
        {
            total += (now - since).max(0);
        }
        Ok(u64::try_from(total).unwrap_or(0))
    }
}
