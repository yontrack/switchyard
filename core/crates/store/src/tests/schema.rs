//! Migrations, pragmas and every CHECK, UNIQUE and foreign key of migration 0001.

use rusqlite::Connection;

use super::*;
use crate::{LATEST_VERSION, MIGRATIONS, StoreError};

#[test]
fn migration_from_empty_reaches_the_latest_version_with_no_dangling_foreign_keys() {
    let (_dir, store) = open_temp();
    assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
    assert_eq!(LATEST_VERSION, 12);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
    let mut stmt = store
        .conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        tables,
        [
            "board_notes",
            "board_repositories",
            "boards",
            "card_attachments",
            "card_directories",
            "card_notes",
            "card_repositories",
            "card_tags",
            "cards",
            "claude_profiles",
            "cost_snapshots",
            "flag_messages",
            "instruction_fetches",
            "session_directories",
            "session_events",
            "session_launches",
            "sessions",
            "settings",
            "tags",
            "worktrees",
        ]
    );
}

#[test]
fn every_table_is_strict() {
    let (_dir, store) = open_temp();
    let mut stmt = store.conn.prepare("PRAGMA table_list").unwrap();
    let mut rows = stmt.query([]).unwrap();
    let mut checked = 0;
    while let Some(row) = rows.next().unwrap() {
        let name: String = row.get(1).unwrap();
        let kind: String = row.get(2).unwrap();
        let strict: i64 = row.get(5).unwrap();
        if kind == "table" && !name.starts_with("sqlite_") {
            assert_eq!(strict, 1, "{name} is not STRICT");
            checked += 1;
        }
    }
    assert_eq!(checked, 20);
}

#[test]
fn migrations_are_numbered_from_one_without_gaps() {
    for (index, migration) in MIGRATIONS.iter().enumerate() {
        assert_eq!(migration.version, index as i64 + 1, "{}", migration.name);
        assert!(!migration.sql.trim().is_empty());
    }
    assert_eq!(LATEST_VERSION, MIGRATIONS.len() as i64);
}

/// Migration 0001 is the contract's DDL, byte for byte (comments and spacing included).
/// If the contract changes after Gate 1 the migration changes by a new file, never by
/// editing this one, and this test is updated with the orchestrator's ruling.
#[test]
fn migration_0001_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0001_init.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[0].sql, &contract[start..end]);
}

/// Migration 0002 is the contract's DDL, byte for byte.
#[test]
fn migration_0002_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0002_board_repositories.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[1].sql, &contract[start..end]);
}

/// Migration 0003 is the contract's DDL, byte for byte.
#[test]
fn migration_0003_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0003_card_issues.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[2].sql, &contract[start..end]);
}

/// Migration 0004 is the contract's DDL, byte for byte.
#[test]
fn migration_0004_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0004_card_attachments.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[3].sql, &contract[start..end]);
}

/// Migration 0005 is the contract's DDL, byte for byte.
#[test]
fn migration_0005_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0005_claude_profiles.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[4].sql, &contract[start..end]);
}

/// Migration 0006 is the contract's DDL, byte for byte.
#[test]
fn migration_0006_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0006_instructions.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[5].sql, &contract[start..end]);
}

/// Migration 0008 is the contract's DDL, byte for byte, and starts with the marker that runs
/// it with foreign keys off (`schema.md` section 1).
#[test]
fn migration_0008_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- switchyard: foreign_keys=off\n-- 0008_spaces_stopped_flags.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[7].sql, &contract[start..end]);
    assert!(MIGRATIONS[7].foreign_keys_off());
    assert!(MIGRATIONS[..7].iter().all(|m| !m.foreign_keys_off()));
}

/// A database at version 3 with a card migrates: the card has no attachment.
#[test]
fn a_version_3_database_migrates_and_its_cards_have_no_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let conn = Connection::open(&path).unwrap();
        for migration in &MIGRATIONS[..3] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 3).unwrap();
        let status = serde_json::to_string(&status(SessionState::Draft, 0)).unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO boards (id, name, position, created_at, updated_at) VALUES ('b1','B',0,0,0);
             INSERT INTO columns (id, board_id, name, position, created_at, updated_at) VALUES ('c1','b1','C',0,0,0);
             INSERT INTO cards (id, board_id, column_id, position, title, agent, state_since, status_json, created_at, updated_at, uses_board_repositories)
               VALUES ('k1','b1','c1',0,'Old card','claudeCode',0,'{status}',0,0,1);"
        ))
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
    let card = store.card_get("k1").unwrap().unwrap();
    assert_eq!(card.title, "Old card");
    assert_eq!(card.attachment_count, 0);
    assert!(store.attachments_list("k1").unwrap().is_empty());
}

/// A database at version 2 with a card migrates: the card keeps its fields and has no issue,
/// the board has no import column, and the new columns and index exist.
#[test]
fn a_version_2_database_migrates_and_its_cards_have_no_issue() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(MIGRATIONS[0].sql).unwrap();
        conn.execute_batch(MIGRATIONS[1].sql).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        let status = serde_json::to_string(&status(SessionState::Draft, 0)).unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO boards (id, name, position, created_at, updated_at) VALUES ('b1','B',0,0,0);
             INSERT INTO columns (id, board_id, name, position, created_at, updated_at) VALUES ('c1','b1','C',0,0,0);
             INSERT INTO cards (id, board_id, column_id, position, title, agent, state_since, status_json, created_at, updated_at, uses_board_repositories)
               VALUES ('k1','b1','c1',0,'#14 Imported by hand','claudeCode',0,'{status}',0,0,1);"
        ))
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
    let card = store.card_get("k1").unwrap().unwrap();
    assert_eq!(card.title, "#14 Imported by hand");
    assert!(card.uses_board_repositories);
    assert_eq!(card.issue, None, "a title is not an issue reference");
    assert!(!store.board_has_issue("b1", "o/r", 14).unwrap());
    let index: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'cards_issue'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(index, 1);
}

/// A database at version 1 with a card and its directories migrates and keeps them; the card
/// does not follow its board.
#[test]
fn a_version_1_database_migrates_and_keeps_its_cards_and_directories() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(MIGRATIONS[0].sql).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        let status = serde_json::to_string(&status(SessionState::Draft, 0)).unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO boards (id, name, position, created_at, updated_at) VALUES ('b1','B',0,0,0);
             INSERT INTO columns (id, board_id, name, position, created_at, updated_at) VALUES ('c1','b1','C',0,0,0);
             INSERT INTO cards (id, board_id, column_id, position, title, agent, state_since, status_json, created_at, updated_at)
               VALUES ('k1','b1','c1',0,'T','claudeCode',0,'{status}',0,0);
             INSERT INTO card_directories (id, card_id, role, position, path, mode)
               VALUES ('d1','k1','primary',0,'/p','inPlace'), ('d2','k1','additional',0,'/q','inPlace');"
        ))
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
    let card = store.card_get("k1").unwrap().unwrap();
    assert!(!card.uses_board_repositories);
    let dirs = store.card_directories("k1").unwrap();
    assert_eq!(dirs.len(), 2);
    assert_eq!(dirs[0].path, "/p");
    assert!(dirs.iter().all(|d| d.board_repository_id.is_none()));
    let boards = store.boards_list(false).unwrap();
    assert_eq!(boards.len(), 1);
    assert!(boards[0].repositories.is_empty());
}

#[test]
fn reopening_is_idempotent_and_keeps_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let mut store = Store::open(&path).unwrap();
        store.board_create("b1", "Kept", 5).unwrap();
    }
    for _ in 0..3 {
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
        let boards = store.boards_list(false).unwrap();
        assert_eq!(boards.len(), 1);
        assert_eq!(boards[0].name, "Kept");
    }
}

#[test]
fn a_database_from_a_newer_app_is_refused_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();
    }
    let err = Store::open(&path).unwrap_err();
    match &err {
        StoreError::SchemaTooNew { found, supported } => {
            assert_eq!((*found, *supported), (999, LATEST_VERSION));
        }
        other => panic!("{other:?}"),
    }
    assert!(err.to_string().contains("newer version of Switchyard"));
    // The error maps to the storage code.
    let core: switchyard_model::CoreError = err.into();
    assert_eq!(core.code, switchyard_model::ErrorCode::Storage);

    // Nothing was created or changed.
    let conn = Connection::open(&path).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 999);
    let tables: i64 = conn
        .query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tables, 0);
    let mode: String = conn
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_ne!(mode, "wal");
}

#[test]
fn an_older_version_is_upgraded_in_place() {
    // A database at user_version 0 with tables from nowhere is not valid; the realistic
    // case is "at version N, newer migrations pending". With one migration the only older
    // state is empty, so this checks that a half-applied file (version 0, no tables) is
    // migrated and that a failing migration leaves version 0.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE boards (id TEXT)").unwrap();
    }
    // A clash with an existing table makes migration 0001 fail as a whole...
    assert!(Store::open(&path).is_err());
    let conn = Connection::open(&path).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(
        version, 0,
        "a failed migration must not advance user_version"
    );
    // ...and rolls back completely: only the pre-existing table is there.
    let tables: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 1);
}

#[test]
fn connection_pragmas_follow_the_contract() {
    let (_dir, store) = open_temp();
    let pragma = |name: &str| -> i64 {
        store
            .conn
            .pragma_query_value(None, name, |r| r.get(0))
            .unwrap()
    };
    assert_eq!(pragma("foreign_keys"), 1);
    assert_eq!(pragma("busy_timeout"), 5000);
    assert_eq!(pragma("synchronous"), 1); // NORMAL
    let mode: String = store
        .conn
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

// ---- Constraints -------------------------------------------------------------------------

fn insert_sql(table: &str, defaults: &[(&str, &str)], overrides: &[(&str, &str)]) -> String {
    let mut columns: Vec<(&str, &str)> = defaults.to_vec();
    for (name, value) in overrides {
        match columns.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value,
            None => columns.push((name, value)),
        }
    }
    let names: Vec<&str> = columns.iter().map(|(n, _)| *n).collect();
    let values: Vec<&str> = columns.iter().map(|(_, v)| *v).collect();
    format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        names.join(", "),
        values.join(", ")
    )
}

fn rejects(store: &Store, sql: &str) {
    let err = store.conn.execute_batch(sql).expect_err(sql);
    match StoreError::from(err) {
        StoreError::Constraint(_) => {}
        other => panic!("{sql}: expected a constraint failure, got {other:?}"),
    }
}

fn accepts(store: &Store, sql: &str) {
    store
        .conn
        .execute_batch(sql)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

const BOARD: &[(&str, &str)] = &[
    ("id", "'bx'"),
    ("name", "'n'"),
    ("position", "9"),
    ("created_at", "0"),
    ("updated_at", "0"),
];
const TAG: &[(&str, &str)] = &[
    ("id", "'tx'"),
    ("name", "'Bug'"),
    ("color", "'#aabbcc'"),
    ("created_at", "0"),
];
const CARD: &[(&str, &str)] = &[
    ("id", "'kx'"),
    ("board_id", "'b1'"),
    ("title", "'t'"),
    ("agent", "'claudeCode'"),
    ("state_since", "0"),
    ("status_json", "'{}'"),
    ("created_at", "0"),
    ("updated_at", "0"),
];
const DIRECTORY: &[(&str, &str)] = &[
    ("id", "'dx'"),
    ("card_id", "'k1'"),
    ("role", "'primary'"),
    ("position", "0"),
    ("path", "'/p'"),
    ("mode", "'inPlace'"),
];
const SESSION: &[(&str, &str)] = &[
    ("id", "'sx'"),
    ("card_id", "'k1'"),
    ("agent", "'claudeCode'"),
    ("created_at", "0"),
];
const LAUNCH: &[(&str, &str)] = &[
    ("id", "'lx'"),
    ("session_id", "'s1'"),
    ("kind", "'fresh'"),
    ("spawned_at", "0"),
];
const SNAPSHOT: &[(&str, &str)] = &[
    ("session_id", "'s1'"),
    ("launch_id", "'l-s1'"),
    ("at", "0"),
    ("source", "'statusLine'"),
    ("is_final", "0"),
    ("cost_usd", "0.5"),
];
const EVENT: &[(&str, &str)] = &[
    ("session_id", "'s1'"),
    ("launch_id", "'l-s1'"),
    ("at", "0"),
    ("source", "'hook'"),
    ("event_type", "'launched'"),
    ("disposition", "'applied'"),
    ("state_before", "'draft'"),
    ("state_after", "'starting'"),
    ("detail_json", "'{}'"),
];

/// A store with board b1, card k1 (primary directory not yet added), session s1
/// and launch l-s1, ready for raw inserts.
fn seeded() -> (TempDir, Store) {
    let (dir, mut store) = open_temp();
    one_board(&mut store, "b1");
    card_with_session(&mut store, "k1", "s1");
    (dir, store)
}

#[test]
fn positive_controls_the_default_rows_are_accepted() {
    let (_dir, store) = seeded();
    accepts(&store, &insert_sql("boards", BOARD, &[]));
    accepts(&store, &insert_sql("tags", TAG, &[]));
    accepts(&store, &insert_sql("cards", CARD, &[]));
    accepts(&store, &insert_sql("card_directories", DIRECTORY, &[]));
    accepts(&store, &insert_sql("sessions", SESSION, &[]));
    accepts(&store, &insert_sql("session_launches", LAUNCH, &[]));
    accepts(&store, &insert_sql("cost_snapshots", SNAPSHOT, &[]));
    accepts(&store, &insert_sql("session_events", EVENT, &[]));
    assert_eq!(store.foreign_key_violations().unwrap(), 0);
}

#[test]
fn board_names_are_checked() {
    let (_dir, store) = seeded();
    let long = format!("'{}'", "x".repeat(201));
    let ok_long = format!("'{}'", "x".repeat(200));
    // SQLite's trim() strips spaces only, so the CHECK sees "\t\n" as non-empty: the core
    // trims names itself (`commands.md` section 4.2) before they reach the store.
    for name in ["''", "'   '", long.as_str()] {
        rejects(&store, &insert_sql("boards", BOARD, &[("name", name)]));
    }
    accepts(
        &store,
        &insert_sql("boards", BOARD, &[("name", ok_long.as_str())]),
    );
    rejects(
        &store,
        &insert_sql("boards", BOARD, &[("position", "NULL")]),
    );
}

#[test]
fn tag_names_colours_and_uniqueness_are_checked() {
    let (_dir, store) = seeded();
    for color in [
        "'red'",
        "'#AABBCC'",
        "'#abc'",
        "'#aabbcg'",
        "'aabbcc'",
        "'#aabbccd'",
    ] {
        rejects(&store, &insert_sql("tags", TAG, &[("color", color)]));
    }
    let long = format!("'{}'", "x".repeat(51));
    for name in ["''", "'  '", long.as_str()] {
        rejects(&store, &insert_sql("tags", TAG, &[("name", name)]));
    }
    accepts(&store, &insert_sql("tags", TAG, &[]));
    // Case-insensitive uniqueness.
    rejects(
        &store,
        &insert_sql("tags", TAG, &[("id", "'ty'"), ("name", "'bUG'")]),
    );
    accepts(
        &store,
        &insert_sql("tags", TAG, &[("id", "'ty'"), ("name", "'Bugs'")]),
    );
}

#[test]
fn card_columns_are_checked() {
    let (_dir, store) = seeded();
    rejects(&store, &insert_sql("cards", CARD, &[("agent", "'robot'")]));
    // Generic needs a command.
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("agent", "'generic'")]),
    );
    accepts(
        &store,
        &insert_sql(
            "cards",
            CARD,
            &[("agent", "'generic'"), ("generic_command", "'[\"sh\"]'")],
        ),
    );
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("id", "'k3'"), ("state", "'sleeping'")]),
    );
    rejects(
        &store,
        &insert_sql(
            "cards",
            CARD,
            &[("id", "'k3'"), ("permission_mode", "'yolo'")],
        ),
    );
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("id", "'k3'"), ("color", "'#GGGGGG'")]),
    );
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("id", "'k3'"), ("color", "'#ABCDEF'")]),
    );
    let long = format!("'{}'", "x".repeat(501));
    for title in ["''", "'  '", long.as_str()] {
        rejects(
            &store,
            &insert_sql("cards", CARD, &[("id", "'k3'"), ("title", title)]),
        );
    }
    for mode in [
        "default",
        "acceptEdits",
        "auto",
        "bypassPermissions",
        "dontAsk",
        "plan",
    ] {
        let id = format!("'m-{mode}'");
        let value = format!("'{mode}'");
        accepts(
            &store,
            &insert_sql(
                "cards",
                CARD,
                &[("id", id.as_str()), ("permission_mode", value.as_str())],
            ),
        );
    }
    for state in [
        "draft",
        "starting",
        "running",
        "needsPermission",
        "waitingForMe",
        "stuck",
        "failed",
        "ended",
        "stopped",
    ] {
        let id = format!("'s-{state}'");
        let value = format!("'{state}'");
        accepts(
            &store,
            &insert_sql(
                "cards",
                CARD,
                &[("id", id.as_str()), ("state", value.as_str())],
            ),
        );
    }
    // Flags (`schema.md` section 3g): 0 or 1; a message only with the flag, 1 to 200
    // characters.
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("id", "'f1'"), ("flagged", "2")]),
    );
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("id", "'f1'"), ("flag_message", "'x'")]),
    );
    rejects(
        &store,
        &insert_sql(
            "cards",
            CARD,
            &[("id", "'f1'"), ("flagged", "1"), ("flag_message", "''")],
        ),
    );
    let long = format!("'{}'", "é".repeat(201));
    let ok_long = format!("'{}'", "é".repeat(200));
    rejects(
        &store,
        &insert_sql(
            "cards",
            CARD,
            &[
                ("id", "'f1'"),
                ("flagged", "1"),
                ("flag_message", long.as_str()),
            ],
        ),
    );
    accepts(
        &store,
        &insert_sql(
            "cards",
            CARD,
            &[
                ("id", "'f1'"),
                ("flagged", "1"),
                ("flag_message", ok_long.as_str()),
            ],
        ),
    );
    accepts(
        &store,
        &insert_sql("cards", CARD, &[("id", "'f2'"), ("flagged", "1")]),
    );
    rejects(
        &store,
        "INSERT INTO flag_messages (message, last_used_at) VALUES ('', 0)",
    );
    accepts(
        &store,
        "INSERT INTO flag_messages (message, last_used_at) VALUES ('m', 0)",
    );
}

#[test]
fn foreign_keys_are_enforced() {
    let (_dir, store) = seeded();
    // Missing parents.
    rejects(
        &store,
        &insert_sql("cards", CARD, &[("board_id", "'missing'")]),
    );
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("card_id", "'missing'")]),
    );
    rejects(
        &store,
        "INSERT INTO card_tags (card_id, tag_id) VALUES ('k1', 'missing')",
    );
    rejects(
        &store,
        "INSERT INTO card_tags (card_id, tag_id) VALUES ('missing', 'missing')",
    );
    rejects(
        &store,
        &insert_sql("sessions", SESSION, &[("card_id", "'missing'")]),
    );
    rejects(
        &store,
        &insert_sql("session_launches", LAUNCH, &[("session_id", "'missing'")]),
    );
    rejects(
        &store,
        &insert_sql("cost_snapshots", SNAPSHOT, &[("launch_id", "'missing'")]),
    );
    rejects(
        &store,
        &insert_sql("session_events", EVENT, &[("session_id", "'missing'")]),
    );
    rejects(
        &store,
        "UPDATE cards SET current_session_id = 'missing' WHERE id = 'k1'",
    );
    // RESTRICT: a board that holds cards cannot be deleted.
    rejects(&store, "DELETE FROM boards WHERE id = 'b1'");
}

#[test]
fn card_directory_rules_are_checked() {
    let (_dir, store) = seeded();
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("role", "'third'")]),
    );
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("mode", "'weird'")]),
    );
    // inPlace: no branch, no worktree.
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("branch_name", "'b'")]),
    );
    store
        .conn
        .execute_batch(
            "INSERT INTO worktrees (id, repo_path, path, branch, base_ref, created_at) \
             VALUES ('w1', '/r', '/wt/1', 'br', 'abc', 0)",
        )
        .unwrap();
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("worktree_id", "'w1'")]),
    );
    // newWorktree: a branch is required.
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("mode", "'newWorktree'")]),
    );
    accepts(
        &store,
        &insert_sql(
            "card_directories",
            DIRECTORY,
            &[
                ("mode", "'newWorktree'"),
                ("branch_name", "'b'"),
                ("worktree_id", "'w1'"),
            ],
        ),
    );
    // At most one primary per card.
    rejects(
        &store,
        &insert_sql("card_directories", DIRECTORY, &[("id", "'dy'")]),
    );
    accepts(
        &store,
        &insert_sql(
            "card_directories",
            DIRECTORY,
            &[("id", "'dy'"), ("role", "'additional'")],
        ),
    );
    // Worktree paths are unique, so a removed row keeps its folder reserved.
    rejects(
        &store,
        "INSERT INTO worktrees (id, repo_path, path, branch, base_ref, created_at) \
         VALUES ('w2', '/r', '/wt/1', 'br2', 'abc', 0)",
    );
}

#[test]
fn session_launch_snapshot_and_event_enums_are_checked() {
    let (_dir, store) = seeded();

    rejects(
        &store,
        &insert_sql("sessions", SESSION, &[("agent", "'robot'")]),
    );
    rejects(
        &store,
        &insert_sql(
            "sessions",
            SESSION,
            &[("permission_mode_requested", "'yolo'")],
        ),
    );
    rejects(
        &store,
        &insert_sql(
            "sessions",
            SESSION,
            &[("permission_mode_observed", "'manual'")],
        ),
    );
    rejects(
        &store,
        &insert_sql(
            "sessions",
            SESSION,
            &[("cli_session_confirmed_by", "'guess'")],
        ),
    );
    for by in ["sessionStart", "hook", "statusLine", "transcript"] {
        let id = format!("'s-{by}'");
        let value = format!("'{by}'");
        accepts(
            &store,
            &insert_sql(
                "sessions",
                SESSION,
                &[
                    ("id", id.as_str()),
                    ("cli_session_confirmed_by", value.as_str()),
                ],
            ),
        );
    }

    rejects(
        &store,
        &insert_sql(
            "session_directories",
            &[
                ("session_id", "'s1'"),
                ("role", "'third'"),
                ("position", "0"),
                ("requested_path", "'/a'"),
                ("effective_path", "'/a'"),
            ],
            &[],
        ),
    );

    rejects(
        &store,
        &insert_sql("session_launches", LAUNCH, &[("kind", "'again'")]),
    );
    rejects(
        &store,
        &insert_sql(
            "session_launches",
            LAUNCH,
            &[("stop_requested_by", "'cat'")],
        ),
    );
    rejects(
        &store,
        &insert_sql("session_launches", LAUNCH, &[("outcome", "'crashed'")]),
    );
    for (id, outcome) in [
        ("'o1'", "'ended'"),
        ("'o2'", "'stopped'"),
        ("'o3'", "'failed'"),
    ] {
        accepts(
            &store,
            &insert_sql(
                "session_launches",
                LAUNCH,
                &[("id", id), ("outcome", outcome)],
            ),
        );
    }
    rejects(
        &store,
        &insert_sql("session_launches", LAUNCH, &[("degraded", "2")]),
    );

    rejects(
        &store,
        &insert_sql("cost_snapshots", SNAPSHOT, &[("source", "'guess'")]),
    );
    rejects(
        &store,
        &insert_sql("cost_snapshots", SNAPSHOT, &[("is_final", "2")]),
    );
    rejects(
        &store,
        &insert_sql("cost_snapshots", SNAPSHOT, &[("incomplete", "2")]),
    );

    rejects(
        &store,
        &insert_sql("session_events", EVENT, &[("source", "'guess'")]),
    );
    rejects(
        &store,
        &insert_sql("session_events", EVENT, &[("disposition", "'maybe'")]),
    );
    rejects(
        &store,
        &insert_sql("session_events", EVENT, &[("detail_json", "NULL")]),
    );
}

#[test]
fn strict_tables_refuse_values_of_the_wrong_type() {
    let (_dir, store) = seeded();
    // STRICT: a text value in an INTEGER column is an error, not silently stored.
    rejects(
        &store,
        &insert_sql("boards", BOARD, &[("position", "'first'")]),
    );
}

/// Migration 0007 is the contract's DDL, byte for byte.
#[test]
fn migration_0007_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0007_card_remote_control.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[6].sql, &contract[start..end]);
}

/// Migration 0009 is the contract's DDL, byte for byte.
#[test]
fn migration_0009_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0009_board_icon.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[8].sql, &contract[start..end]);
}

/// Migration 0010 is the contract's DDL, byte for byte.
#[test]
fn migration_0010_is_the_ddl_of_the_contract() {
    let contract = include_str!("../../../../../docs/contracts/schema.md");
    let start = contract
        .find("```sql\n-- 0010_card_notes.sql")
        .expect("contract DDL")
        + "```sql\n".len();
    let end = start + contract[start..].find("```").expect("end of DDL block");
    assert_eq!(MIGRATIONS[9].sql, &contract[start..end]);
}

/// A database at version 6 with a card migrates: the card has the switch off.
#[test]
fn a_version_6_database_migrates_and_its_cards_have_remote_control_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite3");
    {
        let conn = Connection::open(&path).unwrap();
        for migration in &MIGRATIONS[..6] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 6).unwrap();
        let status = serde_json::to_string(&status(SessionState::Draft, 0)).unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO boards (id, name, position, created_at, updated_at) VALUES ('b1','B',0,0,0);
             INSERT INTO columns (id, board_id, name, position, created_at, updated_at) VALUES ('c1','b1','C',0,0,0);
             INSERT INTO cards (id, board_id, column_id, position, title, agent, state_since, status_json, created_at, updated_at, uses_board_repositories)
               VALUES ('k1','b1','c1',0,'Old card','claudeCode',0,'{status}',0,0,1);"
        ))
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), LATEST_VERSION);
    assert!(!store.card_get("k1").unwrap().unwrap().remote_control);
    // The column refuses anything but 0 and 1.
    assert!(
        store
            .conn
            .execute("UPDATE cards SET remote_control = 2", [])
            .is_err()
    );
}
