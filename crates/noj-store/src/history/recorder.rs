//! Records one run into the history database: observer in, batched transactions out.
use super::{HistoryWriter, RunMeta};
use crate::session::OpenWorkspace;
use crate::{atomic_write, new_run_id, StoreError};
use base64::prelude::{Engine, BASE64_STANDARD};
use noj_core::run::{Evidence, RunEvent, RunStatus, StepResult};
use noj_core::{format_utc_millis, Clock, FileSystem, RunObserver};
use rusqlite::params;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const FLUSH_EVERY: Duration = Duration::from_millis(250);
pub(super) const MAX_SCREENSHOT_BYTES: usize = 20 * 1024 * 1024;
const ARTIFACTS_DIR: &str = ".noj-test/artifacts";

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

    /// Closes the channel and waits until every event is written. Blocks; later events are dropped.
    pub fn finish(&self) {
        if let Ok(mut g) = self.tx.lock() {
            g.take();
        }
        let thread = self.thread.lock().ok().and_then(|mut t| t.take());
        if let Some(t) = thread {
            // A panicked recorder thread leaves a `running` row, which the next open marks.
            let _ = t.join();
        }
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

/// What every recorder thread of one run shares.
#[derive(Clone)]
struct Sink {
    writer: HistoryWriter,
    fs: Arc<dyn FileSystem>,
    clock: Arc<dyn Clock>,
    dir: PathBuf,
    meta: RunMeta,
}

impl Sink {
    /// `owns_run`: the thread also writes the final status of the `runs` row.
    fn spawn(
        self,
        role: &'static str,
        attempt_base: u32,
        owns_run: bool,
    ) -> Result<Arc<RunRecorder>, StoreError> {
        let run_id = self.meta.run_id.clone();
        let (tx, rx) = channel();
        let mut worker = Worker {
            writer: self.writer,
            fs: self.fs,
            clock: self.clock,
            dir: self.dir,
            meta: self.meta,
            role,
            attempt_base,
            owns_run,
            open: None,
            names: (String::new(), String::new()),
            pending: Vec::new(),
            last_flush: Instant::now(),
            active: false,
            finished: false,
            broken: false,
        };
        let thread = std::thread::Builder::new()
            .name("noj-run-recorder".into())
            .spawn(move || worker.run(&rx))
            .map_err(|e| StoreError::HistoryUnavailable {
                reason: e.to_string(),
            })?;
        Ok(Arc::new(RunRecorder {
            run_id,
            tx: Mutex::new(Some(tx)),
            thread: Mutex::new(Some(thread)),
        }))
    }
}

/// One history run with many tests (suite or tag): one [`RunRecorder`] per test attempt.
pub struct SuiteRecorder {
    sink: Sink,
    tests: Mutex<Vec<Arc<RunRecorder>>>,
}

impl SuiteRecorder {
    /// Recorder for one attempt (1-based) of one test. `role` is `test`, `setup` or `teardown`.
    pub fn test(&self, role: &str, attempt: u32, test_id: &str) -> Option<Arc<RunRecorder>> {
        let role = match role {
            "setup" => "setup",
            "teardown" => "teardown",
            _ => "test",
        };
        let mut sink = self.sink.clone();
        sink.meta.test_id = test_id.to_owned();
        let rec = sink.spawn(role, attempt.max(1), false).ok()?;
        self.tests.lock().ok()?.push(Arc::clone(&rec));
        Some(rec)
    }

    /// Flushes every test, then closes the run. `failures` are `(test_path, role, message)`; one
    /// with no recorded row (load or browser failure) gets an `errored` row. Blocks.
    pub fn finish(
        &self,
        status: RunStatus,
        failures: &[(&str, &str, &str)],
    ) -> Result<(), StoreError> {
        if let Ok(mut tests) = self.tests.lock() {
            for t in tests.drain(..) {
                t.finish();
            }
        }
        let now = format_utc_millis(self.sink.clock.now_utc_millis());
        for (path, role, message) in failures {
            let (id, rid) = (new_run_id()?, self.sink.meta.run_id.clone());
            let (path, role) = ((*path).to_owned(), (*role).to_owned());
            let (message, at) = ((*message).to_owned(), now.clone());
            self.sink.writer.with_writer(move |c| {
                c.execute(
                    "INSERT INTO run_tests (id,run_id,test_path,test_id,test_name,role,status,error,started_at,finished_at) \
                     SELECT ?1,?2,?3,'',?3,?4,'errored',?5,?6,?6 \
                     WHERE NOT EXISTS (SELECT 1 FROM run_tests WHERE run_id=?2 AND role=?4 AND test_path=?3)",
                    params![id, rid, path, role, message, at],
                )
                .map(|_| ())
            })?;
        }
        let (id, st) = (self.sink.meta.run_id.clone(), lc(&status));
        let error = failures.first().map(|f| f.2.to_owned());
        self.sink.writer.with_writer(move |c| {
            c.execute(
                "UPDATE runs SET status=?1, error=?2, finished_at=?3 WHERE id=?4",
                params![st, error, now, id],
            )
            .map(|_| ())
        })
    }
}

impl OpenWorkspace {
    /// `None` when the workspace has no history. Inserts the `running` row before returning.
    pub fn start_recording(&self, meta: RunMeta) -> Result<Option<Arc<RunRecorder>>, StoreError> {
        self.start_sink(meta)?
            .map(|s| s.spawn("test", 1, true))
            .transpose()
    }

    /// Like [`Self::start_recording`] for a run of several tests; `meta.test_id` is unused.
    pub fn start_suite_recording(
        &self,
        meta: RunMeta,
    ) -> Result<Option<SuiteRecorder>, StoreError> {
        Ok(self.start_sink(meta)?.map(|sink| SuiteRecorder {
            sink,
            tests: Mutex::new(Vec::new()),
        }))
    }

    fn start_sink(&self, meta: RunMeta) -> Result<Option<Sink>, StoreError> {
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
        Ok(Some(Sink {
            writer,
            fs: deps.fs.clone(),
            clock: deps.clock.clone(),
            dir: dir.abs().to_path_buf(),
            meta,
        }))
    }
}

struct OpenTest {
    id: String,
    attempt: u32,
    data_row: u32,
    has_steps: bool,
    failed: bool,
    errored: bool,
    /// Message of the first failed or errored step.
    error: Option<String>,
    started: Instant,
}

impl OpenTest {
    fn bad_status(&self) -> Option<&'static str> {
        if self.errored {
            Some("errored")
        } else if self.failed {
            Some("failed")
        } else {
            None
        }
    }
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
    role: &'static str,
    /// Run attempt number of the engine's attempt 1 (suite retries restart the engine).
    attempt_base: u32,
    owns_run: bool,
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
                    self.insert_test(test_path, test_id, test_name, started_at, 1, 0, None)?;
                }
            }
            _ if !self.active => {}
            // After a failed write only the final status is still tried: it must not turn into `interrupted`.
            _ if self.broken && !matches!(ev, RunEvent::Finished { .. }) => {}
            RunEvent::AttemptStarted {
                attempt,
                data_row,
                data_label,
                ..
            } => {
                let row_idx = data_row.unwrap_or(0);
                // If Started just created a placeholder (data_row=0, no steps yet), label it in place.
                if row_idx > 0
                    && self
                        .open
                        .as_ref()
                        .is_some_and(|o| o.data_row == 0 && !o.has_steps && o.attempt == attempt)
                {
                    if let Some(o) = self.open.as_mut() {
                        o.data_row = row_idx;
                        let id = o.id.clone();
                        let label = data_label.clone();
                        self.writer.with_writer(move |c| {
                            c.execute(
                                "UPDATE run_tests SET data_row=?1, data_label=?2 WHERE id=?3",
                                params![row_idx, label, id],
                            )
                            .map(|_| ())
                        })?;
                    }
                } else {
                    let same = self
                        .open
                        .as_ref()
                        .is_some_and(|o| o.attempt == attempt && o.data_row == row_idx);
                    if !same {
                        self.flush()?;
                        let (status, error) = self.open.as_ref().map_or(("failed", None), |o| {
                            let fallback = if o.data_row != row_idx {
                                "passed"
                            } else {
                                "failed"
                            };
                            (o.bad_status().unwrap_or(fallback), o.error.clone())
                        });
                        self.close_test(status, error)?;
                        let (path, name) = self.names.clone();
                        let test_id = self.meta.test_id.clone();
                        let at = self.now();
                        self.insert_test(path, test_id, name, at, attempt, row_idx, data_label)?;
                    }
                }
            }
            RunEvent::StepFinished { result } => {
                if let Some(o) = self.open.as_mut() {
                    o.has_steps = true;
                    if matches!(
                        result.status,
                        noj_core::run::StepStatus::Failed | noj_core::run::StepStatus::Errored
                    ) {
                        o.failed = true;
                        o.errored |= result.status == noj_core::run::StepStatus::Errored;
                        if o.error.is_none() {
                            o.error = result.error.as_ref().map(|e| e.message.clone());
                        }
                    }
                }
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
                // The run status is the worst over all data rows; a row's own steps decide its status.
                let row = self
                    .open
                    .as_ref()
                    .filter(|o| o.data_row > 0 && o.has_steps && status != RunStatus::Cancelled)
                    .map(|o| (o.bad_status().unwrap_or("passed"), o.error.clone()));
                match row {
                    Some((row_status, row_error)) => self.close_test(row_status, row_error)?,
                    None => self.close_test(&st, msg.clone())?,
                }
                if self.owns_run {
                    let (id, now) = (self.meta.run_id.clone(), self.now());
                    self.writer.with_writer(move |c| {
                        c.execute(
                            "UPDATE runs SET status=?1, error=?2, finished_at=?3 WHERE id=?4",
                            params![st, msg, now, id],
                        )
                        .map(|_| ())
                    })?;
                }
                self.finished = true;
            }
            RunEvent::ArtifactRecorded {
                artifact_kind,
                rel_path,
                byte_size,
                ..
            } => {
                if let Some(o) = self.open.as_ref() {
                    if matches!(artifact_kind.as_str(), "screenshot" | "video" | "download") {
                        let art_id = new_run_id()?;
                        let run_test_id = o.id.clone();
                        let created_at = self.now();
                        let bytes = i64::try_from(byte_size).unwrap_or(i64::MAX);
                        self.writer.with_writer(move |c| {
                            c.execute(
                                "INSERT OR IGNORE INTO artifacts (id, run_test_id, step_result_id, kind, rel_path, bytes, created_at) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6)",
                                params![art_id, run_test_id, artifact_kind, rel_path, bytes, created_at],
                            )
                            .map(|_| ())
                        })?;
                    }
                }
            }
            RunEvent::StepStarted { .. }
            | RunEvent::Paused { .. }
            | RunEvent::Resumed
            | RunEvent::TryStepFinished { .. }
            | RunEvent::DiagnosticsUpdated { .. } => {}
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_test(
        &mut self,
        test_path: String,
        test_id: String,
        test_name: String,
        started_at: String,
        attempt: u32,
        data_row: u32,
        data_label: Option<String>,
    ) -> Result<(), StoreError> {
        let id = new_run_id()?;
        let (rid, tid) = (self.meta.run_id.clone(), id.clone());
        let (role, run_attempt) = (self.role, self.attempt_base + attempt - 1);
        self.writer.with_writer(move |c| {
            c.execute(
                "INSERT INTO run_tests (id,run_id,test_path,test_id,test_name,data_row,data_label,attempt,status,started_at,role) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'running',?9,?10)",
                params![tid, rid, test_path, test_id, test_name, data_row, data_label, run_attempt, started_at, role],
            )
            .map(|_| ())
        })?;
        self.open = Some(OpenTest {
            id,
            attempt,
            data_row,
            has_steps: false,
            failed: false,
            errored: false,
            error: None,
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
                let healed_flag = i32::from(r.status == noj_core::run::StepStatus::Healed);
                let heal_cands_json = if r.heal_candidates.is_empty() {
                    None
                } else {
                    serde_json::to_string(&r.heal_candidates).ok()
                };
                tx.execute(
                    "INSERT INTO step_results (run_test_id,seq,parent_seq,test_path,step_id,action,status,soft,healed,locator_json,error_json,diagnostics_json,element_key,primary_locator_json,heal_candidates_json,started_at,duration_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
                    params![
                        p.run_test_id, r.seq, r.parent_seq, r.test_path, r.step_id, lc(&r.action),
                        lc(&r.status), r.soft, healed_flag, json(&r.locator), json(&r.error), p.diagnostics,
                        r.element_key, json(&r.primary_locator), heal_cands_json,
                        r.started_at, r.duration_ms
                    ],
                )?;
                if let Some(el_key) = &r.element_key {
                    let passed_inc = i64::from(r.status == noj_core::run::StepStatus::Passed);
                    let healed_inc = i64::from(r.status == noj_core::run::StepStatus::Healed);
                    let failed_inc = i64::from(matches!(
                        r.status,
                        noj_core::run::StepStatus::Failed | noj_core::run::StepStatus::Errored
                    ));
                    let fail_at = if failed_inc > 0 {
                        Some(r.started_at.as_str())
                    } else {
                        None
                    };
                    tx.execute(
                        "INSERT INTO locator_health (element_key, total_runs, passed_primary, healed_count, failed_count, last_failure_at) \
                         VALUES (?1, 1, ?2, ?3, ?4, ?5) \
                         ON CONFLICT(element_key) DO UPDATE SET \
                           total_runs = total_runs + 1, \
                           passed_primary = passed_primary + excluded.passed_primary, \
                           healed_count = healed_count + excluded.healed_count, \
                           failed_count = failed_count + excluded.failed_count, \
                           last_failure_at = COALESCE(excluded.last_failure_at, locator_health.last_failure_at)",
                        params![el_key, passed_inc, healed_inc, failed_inc, fail_at],
                    )?;
                }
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
        if !self.owns_run {
            // Sibling tests of the suite are still writing: only this one is interrupted.
            let _ = self.close_test("errored", Some("interrupted".into()));
            return;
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
