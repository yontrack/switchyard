//! Tests against temporary databases. Every test opens its own file in its own temporary
//! directory, so they run in parallel and leave nothing behind.

use rusqlite::params;
use switchyard_model::AgentKind;
use switchyard_state::{EpochMs, SessionState, SessionStatus, SignalMode};
use tempfile::TempDir;

use crate::{NewCard, Store};

mod attachments;
mod cards;
mod claude_profiles;
mod costs;
mod events;
mod instructions;
mod issues;
mod ordering;
mod repositories;
mod schema;
mod sessions;
mod settings;
mod transaction;
mod worktrees;

/// A database file in a temporary directory. Keep the `TempDir` alive as long as the store.
pub(crate) fn open_temp() -> (TempDir, Store) {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = Store::open(&dir.path().join("switchyard.sqlite3")).expect("open store");
    (dir, store)
}

pub(crate) fn status(state: SessionState, since: EpochMs) -> SessionStatus {
    SessionStatus {
        state,
        since,
        tool_in_flight: None,
        stuck_reason: None,
        mode: SignalMode::Hooks,
        last_signal_at: None,
        stop_requested_by: None,
        exit: None,
        background_tasks: 0,
    }
}

pub(crate) fn new_card(id: &str, board: &str, column: &str) -> NewCard {
    NewCard {
        id: id.into(),
        board_id: board.into(),
        column_id: column.into(),
        to_index: None,
        title: format!("card {id}"),
        draft_prompt: String::new(),
        color: None,
        agent: AgentKind::ClaudeCode,
        model: None,
        permission_mode: None,
        generic_command: None,
        status: status(SessionState::Draft, 1_000),
        remote_control: false,
        now: 1_000,
    }
}

/// One board with one column.
pub(crate) fn board_with_column(store: &mut Store, board: &str, column: &str) {
    store.board_create(board, "Board", 1).unwrap();
    store
        .column_create(board, column, "Column", None, 2)
        .unwrap();
}

/// A card with a session, a launch and (optionally) nothing else.
pub(crate) fn card_with_session(store: &mut Store, card: &str, session: &str) {
    use crate::{NewLaunch, NewSession};
    use switchyard_model::LaunchRecordKind;
    store.card_create(&new_card(card, "b1", "c1")).unwrap();
    store
        .session_create(&NewSession {
            id: session.into(),
            card_id: card.into(),
            agent: AgentKind::ClaudeCode,
            cli_session_id: Some(format!("cli-{session}")),
            model_requested: None,
            permission_mode_requested: None,
            created_at: 10,
            claude_config_dir: None,
            directories: vec![],
        })
        .unwrap();
    store
        .launch_insert(&NewLaunch {
            id: format!("l-{session}"),
            session_id: session.into(),
            kind: LaunchRecordKind::Fresh,
            spawned_at: 11,
            cli_version: None,
            instructions: None,
        })
        .unwrap();
}

/// Every scope is dense (0, 1, 2, ... among the non-archived rows) and tie-free.
pub(crate) fn assert_dense(store: &Store) {
    let groups: [(&str, &str); 4] = [
        (
            "boards",
            "SELECT 'all', position FROM boards WHERE archived_at IS NULL ORDER BY 1, 2",
        ),
        (
            "columns",
            "SELECT board_id, position FROM columns WHERE archived_at IS NULL ORDER BY 1, 2",
        ),
        (
            "cards",
            "SELECT column_id, position FROM cards WHERE archived_at IS NULL ORDER BY 1, 2",
        ),
        ("views", "SELECT 'all', position FROM views ORDER BY 1, 2"),
    ];
    for (name, sql) in groups {
        let mut stmt = store.conn.prepare(sql).unwrap();
        let rows: Vec<(String, i64)> = stmt
            .query_map(params![], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut expected: Option<(String, i64)> = None;
        for (group, position) in rows {
            let next = match &expected {
                Some((g, next)) if *g == group => *next,
                _ => 0,
            };
            assert_eq!(position, next, "{name}: group {group} is not dense");
            expected = Some((group, next + 1));
        }
    }
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
}
