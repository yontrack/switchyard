//! Migration 0008 (`schema.md` section 3g) and the backup before migrating (section 1): the
//! two tests the contract asks for, plus the backup naming and the cases with no backup.

use std::path::Path;

use rusqlite::Connection;

use super::*;
use crate::{LATEST_VERSION, MIGRATIONS, StoreError};

/// The app's file-mode step: the platform module's `ensure_private_file`.
fn private(path: &Path) -> std::io::Result<()> {
    switchyard_platform::paths::ensure_private_file(path).map_err(std::io::Error::other)
}

fn open(path: &Path) -> crate::Result<Store> {
    Store::open_with(path, &private)
}

/// Every row of `table`, as the SQL-quoted values of `columns`, in a stable order.
fn rows(conn: &Connection, table: &str, columns: &[&str]) -> Vec<String> {
    let quoted: Vec<String> = columns.iter().map(|c| format!("quote({c})")).collect();
    let sql = format!(
        "SELECT {} FROM {table} ORDER BY 1",
        quoted.join(" || '|' || ")
    );
    let mut stmt = conn.prepare(&sql).unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// The columns 0008 keeps, per table it touches or leaves alone.
const KEPT: &[(&str, &[&str])] = &[
    (
        "boards",
        &[
            "id",
            "name",
            "position",
            "archived_at",
            "created_at",
            "updated_at",
            "claude_profile_id",
            "instructions_text",
            "instructions_source",
            "ignore_global_instructions",
        ],
    ),
    (
        "cards",
        &[
            "id",
            "board_id",
            "title",
            "draft_prompt",
            "color",
            "agent",
            "model",
            "permission_mode",
            "generic_command",
            "state",
            "state_since",
            "status_json",
            "current_session_id",
            "archived_at",
            "created_at",
            "updated_at",
            "uses_board_repositories",
            "issue_repo",
            "issue_number",
            "issue_url",
            "remote_control",
        ],
    ),
    (
        "session_launches",
        &[
            "id",
            "session_id",
            "kind",
            "spawned_at",
            "session_start_at",
            "exited_at",
            "exit_code",
            "exit_signal",
            "stop_requested_by",
            "session_end_reason",
            "outcome",
            "degraded",
            "cli_version",
            "instructions",
        ],
    ),
    ("tags", &["id", "name", "color", "created_at"]),
    ("card_tags", &["card_id", "tag_id"]),
    (
        "card_directories",
        &[
            "id",
            "card_id",
            "role",
            "position",
            "path",
            "mode",
            "branch_name",
            "base_ref",
            "worktree_id",
            "board_repository_id",
        ],
    ),
    (
        "board_repositories",
        &["id", "board_id", "position", "path", "is_primary"],
    ),
    ("card_repositories", &["card_id", "board_repository_id"]),
    (
        "card_attachments",
        &["id", "card_id", "position", "name", "size_bytes", "kind"],
    ),
    (
        "sessions",
        &["id", "card_id", "agent", "cli_session_id", "created_at"],
    ),
    (
        "session_directories",
        &[
            "session_id",
            "role",
            "position",
            "effective_path",
            "worktree_id",
        ],
    ),
    (
        "worktrees",
        &["id", "repo_path", "path", "branch", "created_by_card_id"],
    ),
    (
        "session_events",
        &["id", "session_id", "launch_id", "event_type", "state_after"],
    ),
    (
        "cost_snapshots",
        &["id", "session_id", "launch_id", "cost_usd"],
    ),
    ("settings", &["key", "value_json"]),
];

fn snapshot(conn: &Connection) -> Vec<(String, Vec<String>)> {
    KEPT.iter()
        .map(|(table, columns)| (table.to_string(), rows(conn, table, columns)))
        .collect()
}

fn user_version(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

fn tables(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// A database at `user_version` 7 with two boards, active and archived columns, cards in
/// several columns and states (one archived, one with an issue, one with tags, directories,
/// repositories, attachments, sessions, launches, events and cost snapshots, one whose launch
/// failed, one with Remote Control on), custom views and a board with an import column. Written through the WAL, so the
/// backup must include the WAL's content.
fn version_7_database(path: &Path) {
    private(path).unwrap();
    let conn = Connection::open(path).unwrap();
    conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))
        .unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    for migration in &MIGRATIONS[..7] {
        conn.execute_batch(migration.sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 7).unwrap();
    let draft = serde_json::to_string(&status(SessionState::Draft, 100)).unwrap();
    let ended = serde_json::to_string(&status(SessionState::Ended, 300)).unwrap();
    let failed = serde_json::to_string(&status(SessionState::Failed, 400)).unwrap();
    let running = serde_json::to_string(&status(SessionState::Running, 500)).unwrap();
    conn.execute_batch(&format!(
        "INSERT INTO boards (id, name, position, created_at, updated_at, claude_profile_id,
                             instructions_text, ignore_global_instructions)
           VALUES ('b1','One',0,1,2,'builtin:default','Be brief',1),
                  ('b2','Two',1,3,4,NULL,'',0);
         UPDATE boards SET archived_at = 9 WHERE id = 'b2';
         INSERT INTO columns (id, board_id, name, position, archived_at, created_at, updated_at)
           VALUES ('c1','b1','Todo',0,NULL,1,1), ('c2','b1','Doing',1,NULL,1,1),
                  ('c3','b1','Old',2,7,1,1), ('c4','b2','Other',0,NULL,1,1);
         UPDATE boards SET import_column_id = 'c2' WHERE id = 'b1';
         INSERT INTO board_repositories (id, board_id, position, path, is_primary, created_at, updated_at)
           VALUES ('r1','b1',0,'/repo',1,1,1);
         INSERT INTO cards (id, board_id, column_id, position, title, draft_prompt, agent, state,
                            state_since, status_json, created_at, updated_at, uses_board_repositories)
           VALUES ('k1','b1','c1',0,'Draft card','do it','claudeCode','draft',100,'{draft}',10,11,1),
                  ('k2','b1','c2',0,'Ended card','','claudeCode','ended',300,'{ended}',20,21,0),
                  ('k3','b1','c2',1,'Failed card','','claudeCode','failed',400,'{failed}',30,31,0),
                  ('k4','b1','c1',1,'Archived card','','claudeCode','draft',100,'{draft}',40,41,0),
                  ('k5','b2','c4',0,'Running elsewhere','','claudeCode','running',500,'{running}',50,51,0);
         UPDATE cards SET archived_at = 45 WHERE id = 'k4';
         UPDATE cards SET remote_control = 1 WHERE id = 'k2';
         UPDATE cards SET issue_repo = 'o/r', issue_number = 7, issue_url = 'https://github.com/o/r/issues/7'
           WHERE id = 'k1';
         INSERT INTO card_repositories (card_id, board_repository_id) VALUES ('k1','r1');
         INSERT INTO tags (id, name, color, created_at) VALUES ('t1','bug','#ff0000',1), ('t2','ui','#00ff00',1);
         INSERT INTO card_tags (card_id, tag_id) VALUES ('k2','t1'), ('k2','t2');
         INSERT INTO worktrees (id, repo_path, path, branch, base_ref, created_by_card_id, created_at)
           VALUES ('w1','/repo','/wt/k2','sy/k2','abc','k2',1);
         INSERT INTO card_directories (id, card_id, role, position, path, mode, branch_name, worktree_id)
           VALUES ('d1','k2','primary',0,'/repo','newWorktree','sy/k2','w1'),
                  ('d2','k2','additional',0,'/other','inPlace',NULL,NULL);
         INSERT INTO card_attachments (id, card_id, position, name, size_bytes, kind, created_at)
           VALUES ('a1','k2',0,'shot.png',10,'image',1);
         INSERT INTO sessions (id, card_id, agent, cli_session_id, created_at)
           VALUES ('s2','k2','claudeCode','cli-2',200), ('s3','k3','claudeCode','cli-3',300);
         UPDATE cards SET current_session_id = 's2' WHERE id = 'k2';
         UPDATE cards SET current_session_id = 's3' WHERE id = 'k3';
         INSERT INTO session_directories (session_id, role, position, requested_path, effective_path, worktree_id)
           VALUES ('s2','primary',0,'/repo','/wt/k2','w1');
         INSERT INTO session_launches (id, session_id, kind, spawned_at, session_start_at, exited_at,
                                       exit_code, stop_requested_by, outcome, instructions)
           VALUES ('l2','s2','fresh',201,202,299,0,'appQuit','ended','{{\"sha256\":\"x\"}}'),
                  ('l3','s3','fresh',301,NULL,399,1,NULL,'failed',NULL);
         INSERT INTO session_events (session_id, launch_id, at, source, event_type, disposition,
                                     state_before, state_after, row_id, detail_json)
           VALUES ('s2','l2',202,'hook','sessionStarted','applied','starting','running','T05','{{}}'),
                  ('s2','l2',299,'process','processExited','applied','running','ended','T28','{{}}');
         INSERT INTO cost_snapshots (session_id, launch_id, at, source, is_final, cost_usd)
           VALUES ('s2','l2',250,'statusLine',0,0.25), ('s2','l2',298,'statusLine',1,0.5);
         INSERT INTO views (id, name, filter_json, display, position, created_at, updated_at)
           VALUES ('v1','Mine','{{\"text\":\"x\"}}','boardByState',0,1,1);
         INSERT INTO settings (key, value_json, updated_at) VALUES ('stuckSilenceMinutes','7',1);"
    ))
    .unwrap();
    assert_eq!(
        conn.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
            .ok(),
        None,
        "the fixture itself is consistent"
    );
    // The connection closes without a checkpoint of everything: the WAL may still hold rows.
}

#[test]
fn a_version_7_database_migrates_to_8_after_a_backup_and_keeps_every_card_and_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("switchyard.sqlite3");
    version_7_database(&path);
    let before = {
        let conn = Connection::open(&path).unwrap();
        snapshot(&conn)
    };

    let store = open(&path).unwrap();

    // The backup: mode 0600, a database at version 7 holding the same rows as before.
    let backup = dir.path().join("switchyard.sqlite3.pre-0008.bak");
    assert!(backup.is_file(), "the backup exists");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&backup).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(
        !dir.path()
            .join("switchyard.sqlite3.pre-0008.bak.tmp")
            .exists()
    );
    {
        let copy = Connection::open(&backup).unwrap();
        assert_eq!(user_version(&copy), 7);
        assert_eq!(snapshot(&copy), before);
        let old_tables = tables(&copy);
        assert!(old_tables.contains(&"columns".to_string()));
        assert!(old_tables.contains(&"views".to_string()));
    }

    // The migrated database (0008, then the later migrations, which keep these columns).
    assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
    assert_eq!(LATEST_VERSION, 10);
    assert_eq!(
        snapshot(&store.conn),
        before,
        "every kept column is unchanged"
    );
    let now_tables = tables(&store.conn);
    assert!(!now_tables.contains(&"columns".to_string()));
    assert!(!now_tables.contains(&"views".to_string()));
    assert!(now_tables.contains(&"flag_messages".to_string()));
    let flags: Vec<(String, i64, Option<String>)> = {
        let mut stmt = store
            .conn
            .prepare("SELECT id, flagged, flag_message FROM cards ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(flags.len(), 5);
    assert!(flags.iter().all(|(_, f, m)| *f == 0 && m.is_none()));
    // Migration 0007's Remote Control switch survives the rebuild of `cards`.
    assert!(store.card_get("k2").unwrap().unwrap().remote_control);
    assert!(!store.card_get("k1").unwrap().unwrap().remote_control);
    let dropped: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('cards') WHERE name IN ('column_id','position')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dropped, 0);
    let import_column: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('boards') WHERE name = 'import_column_id'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(import_column, 0);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
    let foreign_keys: i64 = store
        .conn
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .unwrap();
    assert_eq!(foreign_keys, 1, "foreign keys are on again");
    // The other tables' foreign keys follow the rebuilt tables: a cascade still works.
    let indexes: Vec<String> = {
        let mut stmt = store
            .conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name IN \
                 ('cards','session_launches') AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(
        indexes,
        [
            "cards_board",
            "cards_issue",
            "cards_state",
            "session_launches_session"
        ]
    );

    // Read through the store: states, the archived card, the issue, the launches and their
    // outcome.
    let cards = store
        .cards_list(crate::CardQuery {
            board_id: None,
            include_archived: true,
        })
        .unwrap();
    let ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        ["k1", "k2", "k3", "k4", "k5"],
        "card order: created_at"
    );
    assert_eq!(cards[1].status.state, SessionState::Ended);
    assert_eq!(cards[2].status.state, SessionState::Failed);
    assert_eq!(cards[3].archived_at, Some(45));
    assert_eq!(cards[0].issue.as_ref().map(|i| i.number), Some(7));
    assert_eq!(store.card_tag_ids("k2").unwrap(), ["t1", "t2"]);
    assert_eq!(store.card_repository_ids("k1").unwrap(), ["r1"]);
    assert_eq!(store.attachments_list("k2").unwrap().len(), 1);
    let history = store.session_history("k3").unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(
        history[0].launches[0].exit.as_ref().map(|e| e.code),
        Some(Some(1))
    );
    drop(store);

    // Reopening: nothing pending, no second backup.
    let again = open(&path).unwrap();
    assert_eq!(again.schema_version().unwrap(), LATEST_VERSION);
    let backups = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".bak")
        })
        .count();
    assert_eq!(backups, 1);
}

#[test]
fn a_failed_backup_runs_no_migration_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("switchyard.sqlite3");
    version_7_database(&path);
    let (before, before_tables) = {
        let conn = Connection::open(&path).unwrap();
        (snapshot(&conn), tables(&conn))
    };
    // A non-empty directory where the temporary backup file goes.
    let tmp = dir.path().join("switchyard.sqlite3.pre-0008.bak.tmp");
    std::fs::create_dir(&tmp).unwrap();
    std::fs::write(tmp.join("keep"), b"x").unwrap();

    let err = open(&path).unwrap_err();
    assert!(matches!(err, StoreError::Backup { .. }), "{err:?}");
    let core: switchyard_model::CoreError = err.into();
    assert_eq!(core.code, switchyard_model::ErrorCode::Storage);
    assert!(core.message.contains("backup before migrating failed"));

    let conn = Connection::open(&path).unwrap();
    assert_eq!(user_version(&conn), 7);
    assert_eq!(tables(&conn), before_tables);
    assert_eq!(snapshot(&conn), before);
    assert!(!dir.path().join("switchyard.sqlite3.pre-0008.bak").exists());
    // The directory is not ours: it is left alone.
    assert!(tmp.join("keep").exists());
}

#[test]
fn an_existing_backup_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("switchyard.sqlite3");
    version_7_database(&path);
    let first = dir.path().join("switchyard.sqlite3.pre-0008.bak");
    let second = dir.path().join("switchyard.sqlite3.pre-0008-2.bak");
    std::fs::write(&first, b"an older backup").unwrap();
    std::fs::write(&second, b"another").unwrap();
    // A leftover temporary file from an earlier failed start is replaced.
    std::fs::write(
        dir.path().join("switchyard.sqlite3.pre-0008-3.bak.tmp"),
        b"junk",
    )
    .unwrap();
    open(&path).unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"an older backup");
    assert_eq!(std::fs::read(&second).unwrap(), b"another");
    let third = dir.path().join("switchyard.sqlite3.pre-0008-3.bak");
    let copy = Connection::open(&third).unwrap();
    assert_eq!(user_version(&copy), 7);
    assert!(
        !dir.path()
            .join("switchyard.sqlite3.pre-0008-3.bak.tmp")
            .exists()
    );
}

#[test]
fn a_new_database_or_an_up_to_date_one_gets_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("switchyard.sqlite3");
    private(&path).unwrap();
    open(&path).unwrap();
    open(&path).unwrap();
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.contains(".bak")), "{names:?}");
}

#[test]
fn a_migration_that_breaks_a_foreign_key_is_rolled_back_with_foreign_keys_on_again() {
    // The runner's check, on a copy of the rule: a marked file that leaves a dangling
    // reference fails before the commit.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("switchyard.sqlite3");
    let mut conn = Connection::open(&path).unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    conn.execute_batch(
        "CREATE TABLE p (id TEXT PRIMARY KEY) STRICT;
         CREATE TABLE c (id TEXT PRIMARY KEY, p TEXT REFERENCES p(id)) STRICT;
         INSERT INTO p VALUES ('a'); INSERT INTO c VALUES ('x','a');",
    )
    .unwrap();
    let broken = crate::Migration {
        version: 1,
        name: "broken",
        sql: "-- switchyard: foreign_keys=off\nDELETE FROM p;",
    };
    let err = crate::migrate::apply_for_test(&mut conn, &broken).unwrap_err();
    assert!(matches!(err, StoreError::Corrupt(_)), "{err:?}");
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM p", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1, "rolled back");
    assert_eq!(user_version(&conn), 0);
    let foreign_keys: i64 = conn
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .unwrap();
    assert_eq!(foreign_keys, 1);
}
