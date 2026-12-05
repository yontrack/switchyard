//! The store's error type and its mapping to `CoreError`.

use switchyard_model::{CoreError, ErrorCode};

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database was written by a newer app: `PRAGMA user_version` is above the highest
    /// migration this build knows. The app refuses to open it (`schema.md` section 1).
    #[error(
        "this database was written by a newer version of Switchyard (schema {found}, this build \
         supports up to {supported}); update Switchyard to open it"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    /// The row does not exist, or is archived where the operation needs an active one.
    #[error("not found: {0}")]
    NotFound(&'static str),
    /// The backup before migrating failed (`schema.md` section 1): no migration ran and the
    /// database is as it was. `kind` is the I/O or SQLite error kind, never content.
    #[error("the backup before migrating failed ({step}: {kind}); the database was not changed")]
    Backup { step: &'static str, kind: String },
    /// A CHECK, UNIQUE, NOT NULL or foreign key constraint refused the write. SQLite's
    /// message names the constraint, never a value.
    #[error("constraint failed: {0}")]
    Constraint(String),
    /// The caller passed something the store refuses before touching the database.
    #[error("invalid argument: {0}")]
    Invalid(String),
    /// A stored value cannot be read back (an unknown enum string, malformed JSON). Never
    /// produced by this crate's own writes; means the file was edited or is corrupt.
    #[error("corrupt row: {0}")]
    Corrupt(String),
    #[error("sqlite error: {0}")]
    Sqlite(rusqlite::Error),
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        match &e {
            rusqlite::Error::SqliteFailure(failure, message)
                if failure.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                StoreError::Constraint(message.clone().unwrap_or_else(|| failure.to_string()))
            }
            _ => StoreError::Sqlite(e),
        }
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        // The error text of serde can quote the offending value (`invalid type: string "..."`),
        // so only its category and position are kept.
        let kind = match e.classify() {
            serde_json::error::Category::Io => "io",
            serde_json::error::Category::Syntax => "syntax",
            serde_json::error::Category::Data => "data",
            serde_json::error::Category::Eof => "eof",
        };
        StoreError::Corrupt(format!("json {kind} error at {}:{}", e.line(), e.column()))
    }
}

impl From<StoreError> for CoreError {
    fn from(e: StoreError) -> CoreError {
        match &e {
            StoreError::NotFound(what) => CoreError::new(
                ErrorCode::NotFound,
                // A board is a space to the user.
                format!(
                    "not found: {}",
                    if *what == "board" { "space" } else { what }
                ),
            ),
            StoreError::Constraint(_) | StoreError::Invalid(_) => {
                CoreError::new(ErrorCode::InvalidArgument, e.to_string())
            }
            StoreError::SchemaTooNew { .. }
            | StoreError::Backup { .. }
            | StoreError::Corrupt(_)
            | StoreError::Sqlite(_) => CoreError::new(ErrorCode::Storage, e.to_string()),
        }
    }
}
