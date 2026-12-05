//! Versioned migrations (`schema.md` section 1).

use rusqlite::Connection;

use crate::error::{Result, StoreError};

/// One migration file. `version` is the number in its file name; `PRAGMA user_version` is set
/// to it by the transaction that applies it.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

/// Every migration, in order, numbered from 1 without gaps. Files are never edited once on
/// `main`; a change is a new file added here.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "init",
        sql: include_str!("../migrations/0001_init.sql"),
    },
    Migration {
        version: 2,
        name: "board_repositories",
        sql: include_str!("../migrations/0002_board_repositories.sql"),
    },
    Migration {
        version: 3,
        name: "card_issues",
        sql: include_str!("../migrations/0003_card_issues.sql"),
    },
    Migration {
        version: 4,
        name: "card_attachments",
        sql: include_str!("../migrations/0004_card_attachments.sql"),
    },
    Migration {
        version: 5,
        name: "claude_profiles",
        sql: include_str!("../migrations/0005_claude_profiles.sql"),
    },
    Migration {
        version: 6,
        name: "instructions",
        sql: include_str!("../migrations/0006_instructions.sql"),
    },
    Migration {
        version: 7,
        name: "card_remote_control",
        sql: include_str!("../migrations/0007_card_remote_control.sql"),
    },
];

/// The highest version this build knows.
pub const LATEST_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].version;

pub(crate) fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Fails with [`StoreError::SchemaTooNew`] when a newer app wrote the database. Reads only.
pub(crate) fn refuse_newer_schema(conn: &Connection) -> Result<()> {
    let found = user_version(conn)?;
    if found > LATEST_VERSION {
        return Err(StoreError::SchemaTooNew {
            found,
            supported: LATEST_VERSION,
        });
    }
    Ok(())
}

/// Applies every migration above the current `user_version`, each in its own transaction.
/// Idempotent: on an up-to-date database it does nothing.
pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    refuse_newer_schema(conn)?;
    let current = user_version(conn)?;
    for migration in MIGRATIONS.iter().filter(|m| m.version > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.pragma_update(None, "user_version", migration.version)?;
        tx.commit()?;
    }
    Ok(())
}
