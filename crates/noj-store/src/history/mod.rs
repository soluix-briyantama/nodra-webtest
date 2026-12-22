//! Per-workspace SQLite history: one writer thread, short-lived read-only readers.
pub(crate) mod migrations;
mod queries;
pub mod recorder;
pub mod retention;
pub mod types;

pub use recorder::{RunRecorder, SuiteRecorder};
pub use retention::{PruneReport, DEFAULT_KEEP_RUNS};
pub use types::{
    ElementHealth, HealProposal, HistoryCursor, HistoryFilter, HistoryPage, LaunchedFrom,
    RunDetail, RunKind, RunMeta, RunRow, RunTestDetail, RunTestRow,
};

use crate::StoreError;
use migrations::{map_sqlite, with_db_path, MIGRATIONS};
use noj_core::{format_utc_millis, Clock};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

pub struct SqliteHistoryStore {
    db_path: PathBuf,
    tx: Mutex<Option<SyncSender<Job>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    stale_runs: usize,
}

fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

fn unavailable(reason: &str) -> StoreError {
    StoreError::HistoryUnavailable {
        reason: reason.into(),
    }
}

impl SqliteHistoryStore {
    /// Caller creates the parent directory (`ensure_state_dir`).
    pub fn open(db_path: &Path, clock: Arc<dyn Clock>) -> Result<Self, StoreError> {
        Self::open_inner(db_path, clock).map_err(|e| with_db_path(e, db_path))
    }

    fn open_inner(db_path: &Path, clock: Arc<dyn Clock>) -> Result<Self, StoreError> {
        let mut conn = Connection::open(db_path).map_err(map_sqlite)?;
        let mode: String = conn
            .pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))
            .map_err(map_sqlite)?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StoreError::HistoryUnavailable {
                reason: format!("journal_mode is {mode}, not wal (network share?)"),
            });
        }
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(map_sqlite)?;
        conn.pragma_update(None, "foreign_keys", true)
            .map_err(map_sqlite)?;
        conn.pragma_update(None, "busy_timeout", 5000)
            .map_err(map_sqlite)?;
        migrations::apply(&mut conn, MIGRATIONS)?;
        let stale_runs = mark_stale_runs(&mut conn, clock.as_ref())?;

        let (tx, rx) = sync_channel::<Job>(64);
        let thread = std::thread::Builder::new()
            .name("noj-store-writer".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job(&mut conn);
                }
                // Best effort: a failed checkpoint only leaves a larger -wal file.
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
            })
            .map_err(|e| unavailable(&e.to_string()))?;
        Ok(Self {
            db_path: db_path.to_path_buf(),
            tx: Mutex::new(Some(tx)),
            thread: Mutex::new(Some(thread)),
            stale_runs,
        })
    }

    /// Runs `f` on the writer thread. BUSY/LOCKED is retried once, then `DbLocked`.
    pub fn with_writer<R: Send + 'static>(
        &self,
        f: impl Fn(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
    ) -> Result<R, StoreError> {
        let sender = self
            .tx
            .lock()
            .map_err(|_| unavailable("writer lock poisoned"))?
            .clone()
            .ok_or_else(|| unavailable("writer closed"))?;
        run_on_writer(&sender, &self.db_path, f)
    }

    /// Handle that outlives borrows of the store. The writer thread (and so the drop of the
    /// store) lives until the last handle is dropped.
    pub fn writer(&self) -> Result<HistoryWriter, StoreError> {
        let sender = self
            .tx
            .lock()
            .map_err(|_| unavailable("writer lock poisoned"))?
            .clone()
            .ok_or_else(|| unavailable("writer closed"))?;
        Ok(HistoryWriter {
            tx: sender,
            db_path: self.db_path.clone(),
        })
    }

    /// New read-only connection.
    pub fn reader(&self) -> Result<Connection, StoreError> {
        let open = || {
            let conn = Connection::open_with_flags(
                &self.db_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(map_sqlite)?;
            conn.pragma_update(None, "busy_timeout", 5000)
                .map_err(map_sqlite)?;
            Ok(conn)
        };
        open().map_err(|e| with_db_path(e, &self.db_path))
    }

    /// Runs left `running` by a crash, marked `errored` at open.
    pub fn stale_runs_marked(&self) -> usize {
        self.stale_runs
    }

    pub fn save_draft(&self, draft: crate::drafts::RecorderDraft) -> Result<(), StoreError> {
        let writer = self.writer()?;
        writer.with_writer(move |conn| {
            let steps_json = serde_json::to_string(&draft.steps).unwrap_or_else(|_| "[]".into());
            conn.execute(
                "INSERT OR REPLACE INTO recorder_drafts (id, created_at, start_url, steps_json)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![draft.id, draft.created_at, draft.start_url, steps_json],
            )?;
            Ok(())
        })
    }

    pub fn list_drafts(&self) -> Result<Vec<crate::drafts::RecorderDraft>, StoreError> {
        let conn = self.reader()?;
        crate::drafts::list_drafts(&conn)
    }

    pub fn get_draft(&self, id: &str) -> Result<Option<crate::drafts::RecorderDraft>, StoreError> {
        let conn = self.reader()?;
        crate::drafts::get_draft(&conn, id)
    }

    pub fn delete_draft(&self, id: String) -> Result<(), StoreError> {
        let writer = self.writer()?;
        writer.with_writer(move |conn| {
            conn.execute("DELETE FROM recorder_drafts WHERE id = ?1", [id.as_str()])?;
            Ok(())
        })
    }
}

/// Owned handle to the writer thread, see [`SqliteHistoryStore::writer`].
#[derive(Clone)]
pub struct HistoryWriter {
    tx: SyncSender<Job>,
    db_path: PathBuf,
}

impl HistoryWriter {
    /// Same semantics as [`SqliteHistoryStore::with_writer`].
    pub fn with_writer<R: Send + 'static>(
        &self,
        f: impl Fn(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
    ) -> Result<R, StoreError> {
        run_on_writer(&self.tx, &self.db_path, f)
    }
}

fn run_on_writer<R: Send + 'static>(
    sender: &SyncSender<Job>,
    db_path: &Path,
    f: impl Fn(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
) -> Result<R, StoreError> {
    let (rtx, rrx) = std::sync::mpsc::channel();
    let job: Job = Box::new(move |conn| {
        let mut r = f(conn);
        if matches!(&r, Err(e) if is_busy(e)) {
            r = f(conn);
        }
        // Receiver gone means the caller stopped waiting; nothing to do.
        let _ = rtx.send(r);
    });
    sender
        .send(job)
        .map_err(|_| unavailable("writer thread stopped"))?;
    match rrx
        .recv()
        .map_err(|_| unavailable("writer thread stopped"))?
    {
        Ok(v) => Ok(v),
        Err(e) if is_busy(&e) => Err(StoreError::DbLocked),
        Err(e) => Err(with_db_path(map_sqlite(e), db_path)),
    }
}

impl Drop for SqliteHistoryStore {
    fn drop(&mut self) {
        if let Ok(mut tx) = self.tx.lock() {
            tx.take();
        }
        if let Ok(mut t) = self.thread.lock() {
            if let Some(h) = t.take() {
                // A panicked writer has nothing left to clean up.
                let _ = h.join();
            }
        }
    }
}

fn mark_stale_runs(conn: &mut Connection, clock: &dyn Clock) -> Result<usize, StoreError> {
    let now = format_utc_millis(clock.now_utc_millis());
    let tx = conn.transaction().map_err(map_sqlite)?;
    tx.execute(
        "UPDATE run_tests SET status='errored', error='interrupted', finished_at=?1 WHERE status='running'",
        [&now],
    )
    .map_err(map_sqlite)?;
    let n = tx
        .execute(
            "UPDATE runs SET status='errored', error='interrupted', finished_at=?1 WHERE status='running'",
            [&now],
        )
        .map_err(map_sqlite)?;
    tx.commit().map_err(map_sqlite)?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    struct ManualClock {
        ms: AtomicI64,
    }
    impl Clock for ManualClock {
        fn now_utc_millis(&self) -> i64 {
            self.ms.load(Ordering::SeqCst)
        }
    }
    fn clock() -> Arc<dyn Clock> {
        Arc::new(ManualClock {
            ms: AtomicI64::new(1_000_000_000_123),
        })
    }
    const INS_RUN: &str = "INSERT INTO runs (id,kind,target,launched_from,status,app_version,browser_name,browser_version,settings_json,started_at,finished_at) VALUES (?1,'test','t','gui',?2,'0','c','1','{}','2001-01-01T00:00:00.000Z',?3)";

    fn pragma(conn: &Connection, name: &str) -> String {
        conn.query_row(&format!("PRAGMA {name}"), [], |r| {
            r.get::<_, rusqlite::types::Value>(0)
        })
        .map(|v| match v {
            rusqlite::types::Value::Integer(i) => i.to_string(),
            rusqlite::types::Value::Text(s) => s,
            o => format!("{o:?}"),
        })
        .unwrap()
    }

    #[test]
    fn fresh_db_is_configured_and_reopen_is_noop() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("noj-test.db");
        let s = SqliteHistoryStore::open(&p, clock()).unwrap();
        assert_eq!(s.stale_runs_marked(), 0);
        let fk = s
            .with_writer(|c| c.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0)))
            .unwrap();
        assert_eq!(fk, 1);
        let r = s.reader().unwrap();
        assert_eq!(pragma(&r, "user_version"), "4");
        assert_eq!(pragma(&r, "journal_mode"), "wal");
        assert_eq!(pragma(&r, "integrity_check"), "ok");
        let tables: i64 = r
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name IN ('runs','run_tests','step_results','artifacts')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 4);
        assert!(r
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query([])
            .unwrap()
            .next()
            .unwrap()
            .is_none());
        drop(r);
        drop(s);
        let s = SqliteHistoryStore::open(&p, clock()).unwrap();
        assert_eq!(pragma(&s.reader().unwrap(), "user_version"), "4");
    }

    #[test]
    fn newer_db_is_rejected_untouched() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("noj-test.db");
        {
            let c = Connection::open(&p).unwrap();
            c.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))
                .unwrap();
            c.pragma_update(None, "user_version", 99).unwrap();
        }
        let before = std::fs::read(&p).unwrap();
        let err = SqliteHistoryStore::open(&p, clock()).err().unwrap();
        assert!(matches!(
            err,
            StoreError::UnsupportedSchemaVersion {
                found: 99,
                supported: 4,
                ..
            }
        ));
        match err {
            StoreError::UnsupportedSchemaVersion { path, .. } => {
                assert_eq!(path, p.to_string_lossy())
            }
            _ => unreachable!(),
        }
        assert_eq!(std::fs::read(&p).unwrap(), before);
    }

    #[test]
    fn garbage_file_is_an_error() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("noj-test.db");
        std::fs::write(&p, vec![0xAB; 4096]).unwrap();
        let err = SqliteHistoryStore::open(&p, clock()).err().unwrap();
        assert!(matches!(
            err,
            StoreError::Corrupt { .. } | StoreError::HistoryUnavailable { .. }
        ));
    }

    #[test]
    fn stale_running_rows_become_errored() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("noj-test.db");
        let s = SqliteHistoryStore::open(&p, clock()).unwrap();
        s.with_writer(|c| {
            c.execute("DELETE FROM runs", [])?;
            c.execute(
                "INSERT INTO runs (id,kind,target,launched_from,status,app_version,browser_name,browser_version,settings_json,started_at) VALUES ('r1','test','t','gui','running','0','c','1','{}','2001-01-01T00:00:00.000Z')",
                [],
            )?;
            c.execute(INS_RUN, rusqlite::params!["r2", "passed", "2001-01-01T00:00:01.000Z"])?;
            c.execute(
                "INSERT INTO run_tests (id,run_id,test_path,test_id,test_name,status,started_at) VALUES ('t1','r1','a','i','n','running','2001-01-01T00:00:00.000Z')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        drop(s);
        let s = SqliteHistoryStore::open(&p, clock()).unwrap();
        assert_eq!(s.stale_runs_marked(), 1);
        let r = s.reader().unwrap();
        let row = |sql: &str| -> (String, Option<String>, Option<String>) {
            r.query_row(sql, [], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
                .unwrap()
        };
        let want = Some("2001-09-09T01:46:40.123Z".to_string());
        assert_eq!(
            row("SELECT status,error,finished_at FROM runs WHERE id='r1'"),
            ("errored".into(), Some("interrupted".into()), want.clone())
        );
        assert_eq!(
            row("SELECT status,error,finished_at FROM run_tests WHERE id='t1'"),
            ("errored".into(), Some("interrupted".into()), want)
        );
        assert_eq!(
            row("SELECT status,error,finished_at FROM runs WHERE id='r2'"),
            (
                "passed".into(),
                None,
                Some("2001-01-01T00:00:01.000Z".into())
            )
        );
    }

    #[test]
    fn writer_handle_outlives_the_store_and_the_thread_ends_with_the_last_handle() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("noj-test.db");
        let s = SqliteHistoryStore::open(&p, clock()).unwrap();
        let w1 = s.writer().unwrap();
        let w2 = w1.clone();
        let (dtx, drx) = std::sync::mpsc::channel();
        let dropper = std::thread::spawn(move || {
            drop(s); // joins the writer thread: blocks while w1/w2 live
            dtx.send(()).unwrap();
        });
        // A blocked drop must not stop the handles from working.
        assert_eq!(
            w1.with_writer(|c| c.execute("DELETE FROM runs", []))
                .unwrap(),
            0
        );
        assert_eq!(
            w2.with_writer(|c| c.execute("DELETE FROM runs", []))
                .unwrap(),
            0
        );
        // The drop stays blocked while a handle lives (no event to wait for, so a bounded wait).
        assert!(drx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err());
        drop(w1);
        drop(w2);
        drx.recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        dropper.join().unwrap();
    }

    #[test]
    fn concurrent_writes_all_succeed() {
        let t = tempfile::tempdir().unwrap();
        let s = Arc::new(SqliteHistoryStore::open(&t.path().join("noj-test.db"), clock()).unwrap());
        let hs: Vec<_> = (0..4)
            .map(|i| {
                let s = s.clone();
                std::thread::spawn(move || {
                    s.with_writer(move |c| {
                        c.execute(
                            "INSERT INTO runs (id,kind,target,launched_from,status,app_version,browser_name,browser_version,settings_json,started_at) VALUES (?1,'test','t','gui','running','0','c','1','{}','x')",
                            [format!("r{i}")],
                        )
                    })
                })
            })
            .collect();
        for h in hs {
            assert_eq!(h.join().unwrap().unwrap(), 1);
        }
        let n: i64 = s
            .reader()
            .unwrap()
            .query_row("SELECT count(*) FROM runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 4);
    }
}
