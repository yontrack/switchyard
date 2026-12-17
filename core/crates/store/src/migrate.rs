//! Versioned migrations and the backup taken before them (`schema.md` section 1).

use std::path::{Path, PathBuf};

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

/// The first line of a migration that rebuilds tables with foreign keys off (`schema.md`
/// section 1, "Table rebuilds").
pub const FOREIGN_KEYS_OFF_MARKER: &str = "-- switchyard: foreign_keys=off";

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
    Migration {
        version: 8,
        name: "spaces_stopped_flags",
        sql: include_str!("../migrations/0008_spaces_stopped_flags.sql"),
    },
    Migration {
        version: 9,
        name: "board_icon",
        sql: include_str!("../migrations/0009_board_icon.sql"),
    },
    Migration {
        version: 10,
        name: "card_notes",
        sql: include_str!("../migrations/0010_card_notes.sql"),
    },
    Migration {
        version: 11,
        name: "card_favourite",
        sql: include_str!("../migrations/0011_card_favourite.sql"),
    },
    Migration {
        version: 12,
        name: "board_notes",
        sql: include_str!("../migrations/0012_board_notes.sql"),
    },
];

/// The highest version this build knows.
pub const LATEST_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].version;

impl Migration {
    /// The file starts with [`FOREIGN_KEYS_OFF_MARKER`].
    pub fn foreign_keys_off(&self) -> bool {
        self.sql.lines().next() == Some(FOREIGN_KEYS_OFF_MARKER)
    }
}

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

/// The first migration above the current `user_version`, if any.
pub(crate) fn first_pending(conn: &Connection) -> Result<Option<i64>> {
    let current = user_version(conn)?;
    Ok(MIGRATIONS
        .iter()
        .map(|m| m.version)
        .find(|version| *version > current))
}

/// Applies every migration above the current `user_version`, each in its own transaction.
/// Idempotent: on an up-to-date database it does nothing.
pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    refuse_newer_schema(conn)?;
    let current = user_version(conn)?;
    for migration in MIGRATIONS.iter().filter(|m| m.version > current) {
        apply(conn, migration)?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn apply_for_test(conn: &mut Connection, migration: &Migration) -> Result<()> {
    apply(conn, migration)
}

/// One migration in one transaction. A file with the marker runs with foreign keys off,
/// switched before `BEGIN` (the pragma is a no-op inside a transaction), is checked with
/// `PRAGMA foreign_key_check` before the commit, and foreign keys are switched back on
/// whatever happened.
fn apply(conn: &mut Connection, migration: &Migration) -> Result<()> {
    if !migration.foreign_keys_off() {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.pragma_update(None, "user_version", migration.version)?;
        tx.commit()?;
        return Ok(());
    }
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let result = (|| -> Result<()> {
        // Dropping the transaction without a commit rolls it back.
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        let violations: usize = {
            let mut stmt = tx.prepare("PRAGMA foreign_key_check")?;
            let mut rows = stmt.query([])?;
            let mut count = 0;
            while rows.next()?.is_some() {
                count += 1;
            }
            count
        };
        if violations > 0 {
            return Err(StoreError::Corrupt(format!(
                "migration {:04} left {violations} rows that break a foreign key",
                migration.version
            )));
        }
        tx.pragma_update(None, "user_version", migration.version)?;
        tx.commit()?;
        Ok(())
    })();
    let restored = conn.pragma_update(None, "foreign_keys", "ON");
    result?;
    restored?;
    Ok(())
}

/// The free backup name for `first_pending`: `<file>.pre-NNNN.bak`, then `-2`, `-3`, ...
/// before `.bak` until one is free (`schema.md` section 1). An existing backup is never
/// overwritten.
pub(crate) fn backup_path(db: &Path, first_pending: i64) -> PathBuf {
    let file_name = db
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "switchyard.sqlite3".to_string());
    let mut n = 1u32;
    loop {
        let name = if n == 1 {
            format!("{file_name}.pre-{first_pending:04}.bak")
        } else {
            format!("{file_name}.pre-{first_pending:04}-{n}.bak")
        };
        let candidate = db.with_file_name(name);
        if std::fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
        n += 1;
    }
}

/// The temporary name the backup is written under before the rename.
fn tmp_path(backup: &Path) -> PathBuf {
    let mut name = backup.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Copies the open database to its backup name with `VACUUM INTO` (a consistent copy that
/// includes the WAL), through a `.tmp` file made private by `make_private` before and after
/// the copy, then renamed. On any failure the `.tmp` file is removed and the error says which
/// step failed, with the I/O error kind only.
pub(crate) fn backup(
    conn: &Connection,
    db: &Path,
    first_pending: i64,
    make_private: &dyn Fn(&Path) -> std::io::Result<()>,
) -> Result<PathBuf> {
    let target = backup_path(db, first_pending);
    let tmp = tmp_path(&target);
    let fail = |step: &'static str, kind: String| StoreError::Backup { step, kind };
    // A leftover from an earlier failed start.
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(fail("remove the leftover temporary file", kind_of(&e))),
    }
    let result = (|| -> Result<()> {
        // Created empty and private first, so the copy is never readable by others, even for
        // an instant; `VACUUM INTO` accepts an empty target file.
        make_private(&tmp).map_err(|e| fail("create the temporary file", kind_of(&e)))?;
        let tmp_text = tmp
            .to_str()
            .ok_or_else(|| fail("name the temporary file", "invalidPath".into()))?;
        conn.execute("VACUUM INTO ?1", [tmp_text])
            .map_err(|e| fail("copy the database", sqlite_kind(&e)))?;
        make_private(&tmp).map_err(|e| fail("set the file mode", kind_of(&e)))?;
        std::fs::rename(&tmp, &target).map_err(|e| fail("rename", kind_of(&e)))?;
        Ok(())
    })();
    if result.is_err() {
        // A directory there (the failure test) is not ours to remove; a file is.
        if std::fs::symlink_metadata(&tmp).is_ok_and(|m| m.is_file()) {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    result.map(|()| target)
}

fn kind_of(e: &std::io::Error) -> String {
    format!("{:?}", e.kind())
}

/// The SQLite error code, never its message (which could name the path).
fn sqlite_kind(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(failure, _) => format!("{:?}", failure.code),
        _ => "sqlite".to_string(),
    }
}
