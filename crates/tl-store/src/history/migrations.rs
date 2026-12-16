//! Numbered SQL migrations; version lives in `PRAGMA user_version` (database-standards §3).
use crate::StoreError;
use rusqlite::{Connection, ErrorCode};
use std::path::{Path, PathBuf};

pub const MIGRATIONS: &[(u32, &str)] = &[(
    1,
    include_str!("../../migrations/0001_runs_and_run_tests.sql"),
)];

const DB: &str = "<database>";

/// SQLite corruption / not-a-database -> `Corrupt`; everything else -> `HistoryUnavailable`.
pub(super) fn map_sqlite(e: rusqlite::Error) -> StoreError {
    match e.sqlite_error_code() {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => StoreError::Corrupt {
            path: PathBuf::from(DB),
            message: e.to_string(),
        },
        _ => StoreError::HistoryUnavailable {
            reason: e.to_string(),
        },
    }
}

/// Replaces the placeholder path in path-carrying errors with the real database file.
pub(super) fn with_db_path(e: StoreError, db: &Path) -> StoreError {
    match e {
        StoreError::Corrupt { message, .. } => StoreError::Corrupt {
            path: db.to_path_buf(),
            message,
        },
        StoreError::UnsupportedSchemaVersion {
            found, supported, ..
        } => StoreError::UnsupportedSchemaVersion {
            path: db.to_string_lossy().into_owned(),
            found,
            supported,
        },
        other => other,
    }
}

/// Applies pending migrations in one transaction; returns the resulting version.
pub fn apply(conn: &mut Connection, list: &[(u32, &str)]) -> Result<u32, StoreError> {
    let v: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(map_sqlite)?;
    let highest = list.iter().map(|m| m.0).max().unwrap_or(0);
    if v > highest {
        return Err(StoreError::UnsupportedSchemaVersion {
            path: DB.into(),
            found: v,
            supported: highest,
        });
    }
    if v == highest {
        return Ok(v);
    }
    let tx = conn.transaction().map_err(map_sqlite)?;
    for (_, sql) in list.iter().filter(|m| m.0 > v) {
        tx.execute_batch(sql).map_err(map_sqlite)?;
    }
    tx.pragma_update(None, "user_version", highest)
        .map_err(map_sqlite)?;
    tx.commit().map_err(map_sqlite)?;
    Ok(highest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failing_migration_rolls_back_everything() {
        let mut conn = Connection::open_in_memory().unwrap();
        let err = apply(
            &mut conn,
            &[(1, "CREATE TABLE a (x INTEGER);"), (2, "NOT SQL")],
        );
        assert!(err.is_err());
        let v: u32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, 0);
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
    }
}
