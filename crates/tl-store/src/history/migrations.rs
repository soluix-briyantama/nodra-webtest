//! Numbered SQL migrations; version lives in `PRAGMA user_version` (database-standards §3).
use crate::StoreError;
use rusqlite::{Connection, ErrorCode};
use std::path::{Path, PathBuf};

pub const MIGRATIONS: &[(u32, &str)] = &[
    (
        1,
        include_str!("../../migrations/0001_runs_and_run_tests.sql"),
    ),
    (
        2,
        include_str!("../../migrations/0002_step_results_and_artifacts.sql"),
    ),
    (3, include_str!("../../migrations/0003_recorder_drafts.sql")),
    (
        4,
        include_str!("../../migrations/0004_healing_and_locator_health.sql"),
    ),
];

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
    fn v1_database_upgrades_to_v2_keeping_rows() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        assert_eq!(apply(&mut conn, &MIGRATIONS[..1]).unwrap(), 1);
        conn.execute_batch(
            "INSERT INTO runs (id,kind,target,launched_from,status,app_version,browser_name,browser_version,settings_json,started_at,finished_at) VALUES ('r1','test','t','gui','passed','0','c','1','{}','2001-01-01T00:00:00.000Z','2001-01-01T00:00:01.000Z');
             INSERT INTO run_tests (id,run_id,test_path,test_id,test_name,status,started_at) VALUES ('t1','r1','a','i','n','passed','2001-01-01T00:00:00.000Z');",
        )
        .unwrap();
        assert_eq!(apply(&mut conn, MIGRATIONS).unwrap(), 3);
        let v: u32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, 3);
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('step_results','artifacts')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 2);
        let rows: i64 = conn
            .query_row(
                "SELECT (SELECT count(*) FROM runs) + (SELECT count(*) FROM run_tests)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rows, 2);
        assert!(conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query([])
            .unwrap()
            .next()
            .unwrap()
            .is_none());
        let ic: String = conn
            .pragma_query_value(None, "integrity_check", |r| r.get(0))
            .unwrap();
        assert_eq!(ic, "ok");
    }

    #[test]
    fn bundled_sqlite_supports_subsec_unixepoch() {
        let conn = Connection::open_in_memory().unwrap();
        let ms: i64 = conn
            .query_row(
                "SELECT CAST(round((unixepoch('2001-01-01T00:00:01.250Z','subsec') - unixepoch('2001-01-01T00:00:00.000Z','subsec')) * 1000) AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ms, 1250);
    }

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
