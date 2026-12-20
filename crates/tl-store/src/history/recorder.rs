//! Records one run into the history database: observer in, batched transactions out.
use super::{HistoryWriter, RunMeta};
use crate::session::OpenWorkspace;
use crate::{atomic_write, new_run_id, StoreError};
use base64::prelude::{Engine, BASE64_STANDARD};
use rusqlite::params;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tl_core::run::{Evidence, RunEvent, StepResult};
use tl_core::{format_utc_millis, Clock, FileSystem, RunObserver};

const FLUSH_EVERY: Duration = Duration::from_millis(250);
pub(super) const MAX_SCREENSHOT_BYTES: usize = 20 * 1024 * 1024;
const ARTIFACTS_DIR: &str = ".testlite/artifacts";

/// Sends events to a per-run thread; `on_event` never blocks.
pub struct RunRecorder {
    run_id: String,
    tx: Mutex<Option<Sender<RunEvent>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl RunRecorder {
    pub fn run_id(&self) -> &str {
        &self.run_id
    }
}

impl RunObserver for RunRecorder {
    fn on_event(&self, event: RunEvent) {
        if let Ok(g) = self.tx.lock() {
            if let Some(tx) = g.as_ref() {
                // Thread gone means recording stopped; the run goes on.
                let _ = tx.send(event);
            }
        }
    }
}

impl Drop for RunRecorder {
    fn drop(&mut self) {
        if let Ok(mut g) = self.tx.lock() {
            g.take();
        }
        if let Ok(mut t) = self.thread.lock() {
            // Detached: Drop may run on an async worker, and the thread ends by itself (it marks an
            // unfinished run interrupted when the channel closes). The store's writer join still waits for it.
            t.take();
        }
    }
}

impl OpenWorkspace {
    /// `None` when the workspace has no history. Inserts the `running` row before returning.
    pub fn start_recording(&self, meta: RunMeta) -> Result<Option<Arc<RunRecorder>>, StoreError> {
        let Some(store) = self.history() else {
            return Ok(None);
        };
        let deps = self.deps();
        let dir = self.workspace_root().resolve(ARTIFACTS_DIR)?;
        deps.fs
            .create_dir_all(dir.abs())
            .map_err(|e| StoreError::io(dir.abs(), e))?;
        let writer = store.writer()?;
        let started = format_utc_millis(deps.clock.now_utc_millis());
        let m = meta.clone();
        writer.with_writer(move |c| {
            c.execute(
                "INSERT INTO runs (id,kind,target,launched_from,environment,profile,status,app_version,browser_name,browser_version,settings_json,started_at) VALUES (?1,?2,?3,?4,?5,?6,'running',?7,?8,?9,?10,?11)",
                params![
                    m.run_id, m.kind.as_str(), m.target, m.launched_from.as_str(), m.environment,
                    m.profile, m.app_version, m.browser_name, m.browser_version, m.settings_json, started
                ],
            )
            .map(|_| ())
        })?;
        let (tx, rx) = channel();
        let mut worker = Worker {
            writer,
            fs: deps.fs.clone(),
            clock: deps.clock.clone(),
            dir: dir.abs().to_path_buf(),
            meta: meta.clone(),
            open: None,
            names: (String::new(), String::new()),
            pending: Vec::new(),
            last_flush: Instant::now(),
            active: false,
            finished: false,
            broken: false,
        };
        let thread = std::thread::Builder::new()
            .name("tl-run-recorder".into())
            .spawn(move || worker.run(&rx))
            .map_err(|e| StoreError::HistoryUnavailable {
                reason: e.to_string(),
            })?;
        Ok(Some(Arc::new(RunRecorder {
            run_id: meta.run_id,
            tx: Mutex::new(Some(tx)),
            thread: Mutex::new(Some(thread)),
        })))
    }
}

struct OpenTest {
    id: String,
    attempt: u32,
    started: Instant,
}

struct Pending {
    run_test_id: String,
    result: StepResult,
    diagnostics: Option<String>,
    /// `(rel_path, bytes)` of the screenshot file already written.
    artifact: Option<(String, i64)>,
}

struct Worker {
    writer: HistoryWriter,
    fs: Arc<dyn FileSystem>,
    clock: Arc<dyn Clock>,
    dir: PathBuf,
    meta: RunMeta,
    open: Option<OpenTest>,
    /// `(test_path, test_name)` from `Started`, reused for retry attempts.
    names: (String, String),
    pending: Vec<Pending>,
    last_flush: Instant,
    /// A `Started` for this run was seen.
    active: bool,
    finished: bool,
    /// A write failed; later events are dropped.
    // ponytail: a failed history write is not surfaced to the UI; the run row stays as far as written and the next open marks a still-`running` row errored.
    broken: bool,
}

fn lc<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn json<T: Serialize>(v: &Option<T>) -> Option<String> {
    v.as_ref().and_then(|v| serde_json::to_string(v).ok())
}

impl Worker {
    fn now(&self) -> String {
        format_utc_millis(self.clock.now_utc_millis())
    }

    fn run(&mut self, rx: &std::sync::mpsc::Receiver<RunEvent>) {
        loop {
            let ev = if self.pending.is_empty() {
                rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                rx.recv_timeout(FLUSH_EVERY.saturating_sub(self.last_flush.elapsed()))
            };
            match ev {
                Ok(e) => {
                    if self.handle(e).is_err() {
                        self.broken = true;
                        self.pending.clear();
                    }
                    if self.finished {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if self.flush().is_err() {
                        self.broken = true;
                        self.pending.clear();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.interrupt();
    }

    fn handle(&mut self, ev: RunEvent) -> Result<(), StoreError> {
        match ev {
            RunEvent::Started {
                run_id,
                test_path,
                test_name,
                started_at,
                ..
            } => {
                self.active = run_id == self.meta.run_id;
                if self.active && !self.broken {
                    self.names = (test_path.clone(), test_name.clone());
                    let test_id = self.meta.test_id.clone();
                    self.insert_test(test_path, test_id, test_name, started_at, 1)?;
                }
            }
            _ if !self.active => {}
            // After a failed write only the final status is still tried: it must not turn into `interrupted`.
            _ if self.broken && !matches!(ev, RunEvent::Finished { .. }) => {}
            RunEvent::AttemptStarted { attempt, .. } => {
                let same = self.open.as_ref().is_some_and(|o| o.attempt == attempt);
                if !same {
                    self.flush()?;
                    self.close_test("failed", None)?;
                    let (path, name) = self.names.clone();
                    let test_id = self.meta.test_id.clone();
                    let at = self.now();
                    self.insert_test(path, test_id, name, at, attempt)?;
                }
            }
            RunEvent::StepFinished { result } => {
                self.buffer(result);
                if self.last_flush.elapsed() >= FLUSH_EVERY {
                    self.flush()?;
                }
            }
            RunEvent::Finished { status, error, .. } => {
                if !self.broken && self.flush().is_err() {
                    self.broken = true;
                    self.pending.clear();
                }
                let st = lc(&status);
                let msg = error.map(|e| e.message);
                self.close_test(&st, msg.clone())?;
                let (id, now) = (self.meta.run_id.clone(), self.now());
                self.writer.with_writer(move |c| {
                    c.execute(
                        "UPDATE runs SET status=?1, error=?2, finished_at=?3 WHERE id=?4",
                        params![st, msg, now, id],
                    )
                    .map(|_| ())
                })?;
                self.finished = true;
            }
            RunEvent::StepStarted { .. }
            | RunEvent::Paused { .. }
            | RunEvent::Resumed
            | RunEvent::TryStepFinished { .. }
            | RunEvent::DiagnosticsUpdated { .. } => {}
        }
        Ok(())
    }

    fn insert_test(
        &mut self,
        test_path: String,
        test_id: String,
        test_name: String,
        started_at: String,
        attempt: u32,
    ) -> Result<(), StoreError> {
        let id = new_run_id()?;
        let (rid, tid) = (self.meta.run_id.clone(), id.clone());
        self.writer.with_writer(move |c| {
            c.execute(
                "INSERT INTO run_tests (id,run_id,test_path,test_id,test_name,attempt,status,started_at) VALUES (?1,?2,?3,?4,?5,?6,'running',?7)",
                params![tid, rid, test_path, test_id, test_name, attempt, started_at],
            )
            .map(|_| ())
        })?;
        self.open = Some(OpenTest {
            id,
            attempt,
            started: Instant::now(),
        });
        Ok(())
    }

    fn close_test(&mut self, status: &str, error: Option<String>) -> Result<(), StoreError> {
        let Some(o) = self.open.take() else {
            return Ok(());
        };
        let (st, now) = (status.to_owned(), self.now());
        let ms = i64::try_from(o.started.elapsed().as_millis()).unwrap_or(i64::MAX);
        self.writer.with_writer(move |c| {
            c.execute(
                "UPDATE run_tests SET status=?1, error=?2, finished_at=?3, duration_ms=?4 WHERE id=?5",
                params![st, error, now, ms, o.id],
            )
            .map(|_| ())
        })
    }

    fn buffer(&mut self, result: StepResult) {
        let Some(open) = &self.open else { return };
        let run_test_id = open.id.clone();
        let mut artifact = None;
        let mut ev: Option<Evidence> = result.evidence.clone();
        if let Some(e) = ev.as_mut() {
            if let Some(b64) = e.screenshot_png_base64.take() {
                let rel = format!("{run_test_id}-{}.png", result.seq);
                match self.write_screenshot(&b64, &rel) {
                    Some(n) => artifact = Some((rel, n)),
                    None => e.omitted.push("screenshot".into()),
                }
            }
        }
        self.pending.push(Pending {
            run_test_id,
            diagnostics: json(&ev),
            result,
            artifact,
        });
    }

    fn write_screenshot(&self, b64: &str, rel: &str) -> Option<i64> {
        if b64.len() > MAX_SCREENSHOT_BYTES / 3 * 4 + 4 {
            return None;
        }
        let bytes = BASE64_STANDARD.decode(b64).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_SCREENSHOT_BYTES {
            return None;
        }
        atomic_write(self.fs.as_ref(), &self.dir.join(rel), &bytes).ok()?;
        i64::try_from(bytes.len()).ok()
    }

    fn flush(&mut self) -> Result<(), StoreError> {
        self.last_flush = Instant::now();
        if self.pending.is_empty() {
            return Ok(());
        }
        let batch = std::mem::take(&mut self.pending);
        let files: Vec<String> = batch
            .iter()
            .filter_map(|p| p.artifact.as_ref().map(|a| a.0.clone()))
            .collect();
        let now = self.now();
        let art_ids: Vec<String> = batch
            .iter()
            .map(|_| new_run_id())
            .collect::<Result<_, _>>()?;
        let res = self.writer.with_writer(move |c| {
            let tx = c.transaction()?;
            for (p, art_id) in batch.iter().zip(&art_ids) {
                let r = &p.result;
                tx.execute(
                    "INSERT INTO step_results (run_test_id,seq,parent_seq,test_path,step_id,action,status,soft,locator_json,error_json,diagnostics_json,started_at,duration_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![
                        p.run_test_id, r.seq, r.parent_seq, r.test_path, r.step_id, lc(&r.action),
                        lc(&r.status), r.soft, json(&r.locator), json(&r.error), p.diagnostics,
                        r.started_at, r.duration_ms
                    ],
                )?;
                if let Some((rel, bytes)) = &p.artifact {
                    let sid = tx.last_insert_rowid();
                    tx.execute(
                        "INSERT INTO artifacts (id,run_test_id,step_result_id,kind,rel_path,bytes,created_at) VALUES (?1,?2,?3,'screenshot',?4,?5,?6)",
                        params![art_id, p.run_test_id, sid, rel, bytes, now],
                    )?;
                }
            }
            tx.commit()
        });
        if res.is_err() {
            // The rows rolled back, so the screenshot files have no owner: nothing would ever delete them.
            for rel in files {
                // Best effort: a file that stays is only wasted disk.
                let _ = self.fs.remove_file(&self.dir.join(rel));
            }
        }
        res
    }

    /// Channel closed: mark whatever is still `running` as interrupted.
    fn interrupt(&mut self) {
        if self.finished {
            return;
        }
        if !self.broken {
            let _ = self.flush();
        }
        let (id, now) = (self.meta.run_id.clone(), self.now());
        // Best effort: if this write fails too, the next workspace open marks the run.
        let _ = self.writer.with_writer(move |c| {
            let tx = c.transaction()?;
            tx.execute(
                "UPDATE run_tests SET status='errored', error='interrupted', finished_at=?1 WHERE run_id=?2 AND status='running'",
                params![now, id],
            )?;
            tx.execute(
                "UPDATE runs SET status='errored', error='interrupted', finished_at=?1 WHERE id=?2 AND status='running'",
                params![now, id],
            )?;
            tx.commit()
        });
    }
}
