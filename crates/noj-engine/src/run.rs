//! Run loop: attempts, selection, step pipeline, `runTest` recursion, events.
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use noj_core::run::{
    Evidence, PauseReason, RunError, RunErrorCode, RunEvent, RunSelection, RunStatus,
    ScreenshotMode, StepResult, StepStatus, VideoMode,
};
use noj_core::testcase::{ActionKind, Step, Test};
use noj_core::vars::placeholders;
use noj_core::{
    format_utc_millis, resolve_json_with_dynamic, resolve_text_with_dynamic, DynamicCtx,
    RunObserver, TestLoadError, VarError, VarScope, DEFAULT_SECRET_ENV,
};
use noj_driver::port::CallCtx;
use serde_json::Value;
use tokio::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

use crate::control::{channel, Controller, Gate, RunHandle};
use crate::ctx::{failed, run_error, StepCx, StepError, CLOSE_TIMEOUT, MAX_CALL_DEPTH};
use crate::evidence::{capture_failure, capture_step_screenshot};
use crate::mask::{Masker, MaskingObserver};
use crate::steps::{execute, RunState, StepOutcome};
use crate::{EnginePorts, RunRequest, RunSummary};

/// Spawns the run on the current tokio runtime.
pub fn start(
    ports: EnginePorts,
    req: RunRequest,
    observer: Arc<dyn RunObserver>,
) -> (RunHandle, tokio::task::JoinHandle<RunSummary>) {
    let (handle, ctl) = channel();
    let join = tokio::spawn(async move { Engine::new(ports, req, observer, ctl).run().await });
    (handle, join)
}

/// Why a step list stopped early.
enum Stop {
    Failed(RunError),
    Errored(RunError),
    Cancelled,
}

impl From<StepError> for Stop {
    fn from(e: StepError) -> Self {
        match e {
            StepError::Failed(e) => Self::Failed(e),
            StepError::Errored(e) => Self::Errored(e),
            StepError::Cancelled => Self::Cancelled,
            e @ StepError::Deadline => match e.into_final() {
                StepError::Errored(e) => Self::Errored(e),
                _ => Self::Cancelled,
            },
        }
    }
}

impl From<Stop> for StepError {
    fn from(s: Stop) -> Self {
        match s {
            Stop::Failed(e) => Self::Failed(e),
            Stop::Errored(e) => Self::Errored(e),
            Stop::Cancelled => Self::Cancelled,
        }
    }
}

struct Engine {
    /// Number of secrets hidden from the running video; `None` when no video is recorded.
    video_guard: Option<usize>,
    /// A secret could not be hidden, so the video must not be saved.
    video_leaks: bool,
    ports: EnginePorts,
    req: RunRequest,
    masker: Arc<Masker>,
    observer: Arc<dyn RunObserver>,
    ctl: Controller,
    cancel: CancellationToken,
    state: RunState,
    resolved_env_secrets: BTreeMap<String, String>,
    resolved_workspace_secrets: BTreeMap<String, String>,
    current_data_row: BTreeMap<String, String>,
    dyn_ctx: DynamicCtx,
    seq: u32,
    attempt: u32,
    console_mark: u64,
    /// A soft failure happened in the current attempt.
    soft_failed: bool,
}

type StepsFuture<'a> = Pin<Box<dyn Future<Output = Result<(), Stop>> + Send + 'a>>;

fn millis_u32(d: Duration) -> u32 {
    u32::try_from(d.as_millis()).unwrap_or(u32::MAX)
}

fn param_defaults(test: &Test) -> BTreeMap<String, String> {
    test.params
        .iter()
        .filter_map(|p| Some((p.name.clone(), p.default_value.clone()?)))
        .collect()
}

fn unresolved(e: VarError) -> StepError {
    let msg = match e {
        VarError::Unknown(n) => {
            format!("Unknown variable {{{{{n}}}}}. Define it in the environment")
        }
        VarError::Dynamic(n) => format!("Dynamic variable {{{{{n}}}}} is not available yet"),
    };
    failed(RunErrorCode::UnresolvedVariable, msg)
}

fn collect_json_placeholders<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.extend(placeholders(s)),
        Value::Array(a) => {
            for x in a {
                collect_json_placeholders(x, out);
            }
        }
        Value::Object(m) => {
            for (_, x) in m {
                collect_json_placeholders(x, out);
            }
        }
        _ => {}
    }
}

fn step_placeholders(step: &Step) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(v) = &step.value {
        names.extend(placeholders(v));
    }
    if let Some(t) = &step.target {
        if let Some(e) = &t.element {
            names.extend(placeholders(e));
        }
        for l in t.locators.iter().flatten() {
            for (_, v) in &l.extra {
                collect_json_placeholders(v, &mut names);
            }
        }
    }
    if let Some(args) = step.options.as_ref().and_then(|o| o.get("args")) {
        collect_json_placeholders(args, &mut names);
    }
    names.into_iter().map(str::to_owned).collect()
}

/// Placeholders in `value`, `target.element`, locator string leaves, `options.args` and, for
/// widget steps, every option (`rowText`, `date`, ...).
fn resolve_step(
    step: &Step,
    scope: &VarScope<'_>,
    dyn_ctx: &mut DynamicCtx,
) -> Result<Step, StepError> {
    let mut s = step.clone();
    if let Some(v) = &step.value {
        s.value = Some(resolve_text_with_dynamic(v, scope, dyn_ctx).map_err(unresolved)?);
    }
    if let Some(t) = s.target.as_mut() {
        if let Some(e) = &t.element {
            t.element = Some(resolve_text_with_dynamic(e, scope, dyn_ctx).map_err(unresolved)?);
        }
        for l in t.locators.iter_mut().flatten() {
            if let Value::Object(m) =
                resolve_json_with_dynamic(&Value::Object(l.extra.clone()), scope, dyn_ctx)
                    .map_err(unresolved)?
            {
                l.extra = m;
            }
        }
    }
    let widget = s.action == ActionKind::Widget;
    for (key, v) in s.options.iter_mut().flatten() {
        if widget || key == "args" {
            *v = resolve_json_with_dynamic(v, scope, dyn_ctx).map_err(unresolved)?;
        }
    }
    Ok(s)
}

impl Engine {
    fn new(
        ports: EnginePorts,
        req: RunRequest,
        observer: Arc<dyn RunObserver>,
        ctl: Controller,
    ) -> Self {
        let masker = Arc::new(Masker::new());
        let observer: Arc<dyn RunObserver> =
            Arc::new(MaskingObserver::new(observer, masker.clone()));
        let state = RunState {
            vars: BTreeMap::new(),
            fs: ports.fs.clone(),
            workspace_root: req.workspace_root.clone(),
            masker: masker.clone(),
            element: None,
            visual_diff: None,
        };
        let now_ms = ports.clock.now_utc_millis();
        let seed = req.seed.unwrap_or(now_ms as u64);
        Self {
            cancel: ctl.cancel_token(),
            video_guard: None,
            video_leaks: false,
            ports,
            req,
            masker,
            observer,
            ctl,
            state,
            resolved_env_secrets: BTreeMap::new(),
            resolved_workspace_secrets: BTreeMap::new(),
            current_data_row: BTreeMap::new(),
            dyn_ctx: DynamicCtx::new(now_ms, seed),
            seq: 0,
            attempt: 0,
            console_mark: 0,
            soft_failed: false,
        }
    }

    fn emit(&self, e: RunEvent) {
        self.observer.on_event(e);
    }

    fn now(&self) -> String {
        format_utc_millis(self.ports.clock.now_utc_millis())
    }

    fn step_locators(&self, step: &Step) -> Vec<noj_core::testcase::Locator> {
        let Some(t) = step.target.as_ref() else {
            return Vec::new();
        };
        if let Some(locs) = t.locators.as_ref().filter(|l| !l.is_empty()) {
            return locs.clone();
        }
        t.element
            .as_deref()
            .and_then(|name| self.ports.elements.locators(name))
            .unwrap_or_default()
    }

    /// Root step indices selected to run; `Err` names the unknown step id.
    fn select(&self) -> Result<Vec<usize>, String> {
        let steps = &self.req.test.steps;
        let pos = |id: &str| {
            steps
                .iter()
                .position(|s| s.id == id)
                .ok_or_else(|| id.to_owned())
        };
        Ok(match &self.req.selection {
            RunSelection::All => (0..steps.len()).collect(),
            RunSelection::From { step_id } => (pos(step_id)?..steps.len()).collect(),
            RunSelection::Steps { step_ids } => {
                let mut v = step_ids
                    .iter()
                    .map(|i| pos(i))
                    .collect::<Result<Vec<_>, _>>()?;
                v.sort_unstable();
                v.dedup();
                v
            }
        })
    }

    async fn run(mut self) -> RunSummary {
        let t0 = Instant::now();
        let selected = self.select();
        self.emit(RunEvent::Started {
            run_id: self.req.run_id.clone(),
            test_path: self.req.test_path.clone(),
            test_name: self.req.test.name.clone(),
            started_at: self.now(),
            total_steps: selected
                .as_ref()
                .map_or(0, |v| u32::try_from(v.len()).unwrap_or(u32::MAX)),
        });
        let launched = selected.is_ok();
        let video_active = launched
            && self.req.video_mode != VideoMode::Off
            && noj_driver::video::detect_ffmpeg().available;
        if video_active {
            let cx = CallCtx {
                deadline: Duration::from_secs(3),
                cancel: CancellationToken::new(),
            };
            let _ = self.ports.driver.start_screencast(&cx).await;
            self.video_guard = Some(0);
        }
        let download_dir = self.download_dir();
        if launched {
            self.prepare_downloads(&download_dir).await;
        }
        let (status, mut error) = match selected {
            Err(id) => (
                RunStatus::Errored,
                Some(run_error(
                    RunErrorCode::InvalidStep,
                    format!("step {id} is not in the test"),
                )),
            ),
            Ok(indices) => self.run_all_rows(&indices).await,
        };
        let mut video_rel_path: Option<String> = None;
        if video_active {
            let cx = CallCtx {
                deadline: Duration::from_secs(3),
                cancel: CancellationToken::new(),
            };
            if let Ok(frames) = self.ports.driver.stop_screencast(&cx).await {
                let should_save_video = match self.req.video_mode {
                    VideoMode::Off => false,
                    VideoMode::OnFailure => status != RunStatus::Passed,
                    VideoMode::Always => true,
                };
                if should_save_video && !self.video_leaks && !frames.is_empty() {
                    let rel = self.video_rel_path();
                    let dest = self.req.workspace_root.join(&rel);
                    if let Some(parent) = dest.parent() {
                        let _ = self.ports.fs.create_dir_all(parent);
                    }
                    let encode_res = tokio::task::spawn_blocking(move || {
                        noj_driver::video::encode_frames_to_mp4(&frames, 5, &dest).and_then(|_| {
                            std::fs::metadata(&dest)
                                .map(|m| m.len())
                                .map_err(|e| e.to_string())
                        })
                    })
                    .await;
                    if let Ok(Ok(byte_size)) = encode_res {
                        self.emit(RunEvent::ArtifactRecorded {
                            artifact_kind: "video".to_owned(),
                            rel_path: rel.clone(),
                            mime: "video/mp4".to_owned(),
                            byte_size,
                        });
                        video_rel_path = Some(rel);
                    }
                }
            }
        }
        if let Some(err) = error.as_mut() {
            self.masker.mask_error(err);
        }
        if launched {
            self.close_driver().await;
            // Best effort, after the browser released the files (SEC-66).
            let _ = self.ports.fs.remove_dir_all(&download_dir);
        }
        self.emit(RunEvent::Finished {
            status,
            error: error.clone(),
            attempts: self.attempt,
            duration_ms: millis_u32(t0.elapsed()),
        });
        self.resolved_env_secrets.clear();
        self.resolved_workspace_secrets.clear();
        RunSummary {
            status,
            error,
            video_rel_path,
        }
    }

    /// Per-run download folder in the OS temp folder, outside the workspace (R18.6, SEC-66).
    fn download_dir(&self) -> PathBuf {
        std::env::temp_dir().join(format!(
            "noj-test-downloads-{}-{}",
            self.req.run_id,
            self.req.test.id.as_str()
        ))
    }

    /// Points the browser at the download folder, so `assert download` sees files.
    async fn prepare_downloads(&self, dir: &Path) {
        let _ = self.ports.fs.create_dir_all(dir);
        // Windows temp is already per user; a Unix `/tmp` is shared.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        let cx = CallCtx {
            deadline: Duration::from_secs(3),
            cancel: self.cancel.clone(),
        };
        // A failure only matters to a download assertion, which then fails by itself.
        let _ =
            tokio::time::timeout(cx.deadline, self.ports.driver.set_download_dir(&cx, dir)).await;
    }

    /// `{run_id}-{test_id}-{attempt}-video.mp4`; suite retries run in a fresh engine with the
    /// same ids, so the attempt number moves past files already there.
    fn video_rel_path(&self) -> String {
        let mut attempt = self.attempt.max(1);
        loop {
            let rel = format!(
                ".noj-test/artifacts/{}-{}-{attempt}-video.mp4",
                self.req.run_id,
                self.req.test.id.as_str()
            );
            if !self.ports.fs.is_file(&self.req.workspace_root.join(&rel)) {
                return rel;
            }
            attempt += 1;
        }
    }

    async fn close_driver(&self) {
        let c = CallCtx {
            deadline: CLOSE_TIMEOUT,
            cancel: CancellationToken::new(),
        };
        // The adapter may be hung: bound the call. The result is dropped on purpose: the run
        // already has its final status and a failed close cannot change it.
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, self.ports.driver.close(&c)).await;
    }

    async fn run_all_rows(&mut self, indices: &[usize]) -> (RunStatus, Option<RunError>) {
        if self.req.data_rows.is_empty() {
            self.current_data_row.clear();
            return self.attempts(indices, None, None).await;
        }
        let rows = self.req.data_rows.clone();
        let mut overall_status = RunStatus::Passed;
        let mut first_error: Option<RunError> = None;
        for row in rows {
            self.current_data_row = row.values;
            let (st, err) = self
                .attempts(indices, Some(row.index), row.label.clone())
                .await;
            match st {
                RunStatus::Cancelled => return (RunStatus::Cancelled, None),
                RunStatus::Errored => {
                    overall_status = RunStatus::Errored;
                    if first_error.is_none() {
                        first_error = err;
                    }
                }
                RunStatus::Failed => {
                    if overall_status == RunStatus::Passed {
                        overall_status = RunStatus::Failed;
                    }
                    if first_error.is_none() {
                        first_error = err;
                    }
                }
                RunStatus::Passed => {}
            }
        }
        self.current_data_row.clear();
        (overall_status, first_error)
    }

    async fn attempts(
        &mut self,
        indices: &[usize],
        data_row: Option<u32>,
        data_label: Option<String>,
    ) -> (RunStatus, Option<RunError>) {
        let retries = self.req.test.retries.unwrap_or(0);
        let of = retries.saturating_add(1);
        let test = self.req.test.clone();
        let mut stack = vec![self.req.test_path.clone()];
        let params = param_defaults(&test);
        let mut row_attempt = 0u32;
        loop {
            row_attempt += 1;
            self.attempt += 1;
            self.seq = 0;
            self.soft_failed = false;
            self.state.vars.clear();
            if retries > 0 || data_row.is_some() {
                self.emit(RunEvent::AttemptStarted {
                    attempt: row_attempt,
                    of,
                    data_row,
                    data_label: data_label.clone(),
                });
            }
            self.console_mark = self.ports.driver.diagnostics_mark();
            // ponytail: retry reuses the browser session of the run; a fresh browser per attempt needs a driver factory port, add it when a test needs it
            let r = self
                .run_steps(&test, &params, None, indices.to_vec(), &mut stack)
                .await;
            self.ctl.drop_pending_pause();
            match r {
                Err(Stop::Cancelled) => return (RunStatus::Cancelled, None),
                Err(Stop::Errored(e)) => return (RunStatus::Errored, Some(e)),
                Err(Stop::Failed(_)) => {}
                Ok(()) if self.soft_failed => {}
                Ok(()) => return (RunStatus::Passed, None),
            }
            if row_attempt >= of {
                return (RunStatus::Failed, None);
            }
        }
    }

    fn run_steps<'a>(
        &'a mut self,
        test: &'a Test,
        params: &'a BTreeMap<String, String>,
        parent: Option<u32>,
        indices: Vec<usize>,
        stack: &'a mut Vec<String>,
    ) -> StepsFuture<'a> {
        Box::pin(async move {
            let last_enabled_top = if parent.is_none() {
                indices
                    .iter()
                    .copied()
                    .rev()
                    .find(|&i| test.steps.get(i).is_some_and(|s| s.enabled))
            } else {
                None
            };
            for i in indices {
                let Some(step) = test.steps.get(i) else {
                    continue;
                };
                let is_last_top_level = last_enabled_top == Some(i);
                self.step_one(step, test, params, parent, is_last_top_level, stack)
                    .await?;
            }
            Ok(())
        })
    }

    async fn step_one(
        &mut self,
        step: &Step,
        test: &Test,
        params: &BTreeMap<String, String>,
        parent: Option<u32>,
        is_last_top_level: bool,
        stack: &mut Vec<String>,
    ) -> Result<(), Stop> {
        let mut active_step = step.clone();
        let mut gate = self.ctl.before_step(self.seq + 1, &*self.observer).await;
        loop {
            match gate {
                Gate::Stop => return Err(Stop::Cancelled),
                Gate::Go => break,
                Gate::ReplaceAndResume(replacement) => {
                    active_step = replacement;
                    break;
                }
                Gate::TryStep(try_s) => {
                    self.run_try_step(&try_s, test, params, stack).await;
                    gate = self
                        .ctl
                        .wait_paused(
                            self.seq + 1,
                            PauseReason::Requested,
                            None,
                            false,
                            &*self.observer,
                        )
                        .await;
                }
            }
        }
        self.seq += 1;
        let seq = self.seq;
        let test_path = stack.last().cloned().unwrap_or_default();
        loop {
            let soft = active_step.option_bool("soft").unwrap_or(false);
            let element_key = active_step.target.as_ref().and_then(|t| t.element.clone());
            let mut result = StepResult {
                seq,
                parent_seq: parent,
                test_path: test_path.clone(),
                step_id: active_step.id.clone(),
                action: active_step.action,
                status: StepStatus::Skipped,
                soft,
                locator: None,
                error: None,
                evidence: None,
                started_at: self.now(),
                duration_ms: 0,
                attempt: self.attempt,
                primary_locator: None,
                element_key: element_key.clone(),
                heal_candidates: Vec::new(),
            };
            if !active_step.enabled {
                self.emit(RunEvent::StepFinished { result });
                self.ctl.step_done();
                return Ok(());
            }
            self.emit(RunEvent::StepStarted {
                seq,
                parent_seq: parent,
                test_path: test_path.clone(),
                step_id: active_step.id.clone(),
                action: active_step.action,
            });
            let t0 = Instant::now();
            let mark = self.ports.driver.diagnostics_mark();
            self.state.element = None;
            self.state.visual_diff = None;
            let outcome = self.perform(&active_step, test, params, seq, stack).await;
            result.duration_ms = millis_u32(t0.elapsed());
            let (status, err) = match outcome {
                Ok(o) => {
                    let healed_fallback = o.locator.as_ref().is_some_and(|rl| rl.rank > 1);
                    if healed_fallback {
                        let raw_locs = self.step_locators(&active_step);
                        let ranked = noj_core::rank_locators(&raw_locs, &self.req.locator_order);
                        result.primary_locator = ranked.into_iter().next();
                        result.status = StepStatus::Healed;
                    } else {
                        result.status = StepStatus::Passed;
                    }
                    result.locator = o.locator;
                    let mut evidence = o.evidence;
                    let want_shot = match self.req.screenshot_mode {
                        ScreenshotMode::Always => active_step.action != ActionKind::RunTest,
                        ScreenshotMode::OnFinish => {
                            is_last_top_level
                                && matches!(result.status, StepStatus::Passed | StepStatus::Healed)
                        }
                        ScreenshotMode::OnFailure => false,
                    };
                    let has_shot = evidence
                        .as_ref()
                        .is_some_and(|ev| ev.screenshot_png_base64.is_some());
                    if want_shot && !has_shot {
                        if let Some(png) = capture_step_screenshot(
                            &*self.ports.driver,
                            &self.cancel,
                            &self.masker.secret_values(),
                        )
                        .await
                        {
                            let ev = evidence.get_or_insert_with(Evidence::default);
                            ev.screenshot_png_base64 = Some(png);
                        }
                    }
                    result.evidence = evidence;
                    self.emit(RunEvent::StepFinished { result });
                    self.ctl.step_done();
                    return Ok(());
                }
                Err(StepError::Cancelled) => return Err(Stop::Cancelled),
                Err(StepError::Failed(e)) => (StepStatus::Failed, e),
                Err(StepError::Errored(e)) => (StepStatus::Errored, e),
                Err(e @ StepError::Deadline) => match e.into_final() {
                    StepError::Errored(e) => (StepStatus::Errored, e),
                    _ => return Err(Stop::Cancelled),
                },
            };
            result.status = status;
            // The called test's own failing step already carries the evidence.
            if active_step.action != ActionKind::RunTest {
                let mut ev = capture_failure(
                    &*self.ports.driver,
                    &self.cancel,
                    mark,
                    self.state.element.as_ref(),
                    &self.masker.secret_values(),
                )
                .await;
                if let Some((vd, actual_b64)) = self.state.visual_diff.take() {
                    ev.visual_diff = Some(vd);
                    ev.screenshot_png_base64 = Some(actual_b64);
                }
                self.emit(RunEvent::DiagnosticsUpdated {
                    url: ev.url.clone(),
                    console_errors: ev.console_errors.clone(),
                    network_failures: ev.network_failures.clone(),
                });
                result.evidence = Some(ev);
            }
            if status == StepStatus::Failed && err.code == RunErrorCode::ElementNotFound {
                let failed_locs = self.step_locators(&active_step);
                if !failed_locs.is_empty() {
                    let call_cx = noj_driver::port::CallCtx {
                        deadline: Duration::from_millis(1500),
                        cancel: self.cancel.clone(),
                    };
                    if let Ok(Ok(snap)) = tokio::time::timeout(
                        Duration::from_millis(1500),
                        self.ports.driver.dom_snapshot(&call_cx),
                    )
                    .await
                    {
                        result.heal_candidates = noj_core::score_candidates(&failed_locs, &snap, 5);
                    }
                }
            }
            result.error = Some(err.clone());
            self.emit(RunEvent::StepFinished { result });
            self.ctl.step_done();
            // stop() during evidence capture wins over the step's own status.
            if self.cancel.is_cancelled() {
                return Err(Stop::Cancelled);
            }
            if status == StepStatus::Failed && soft {
                self.soft_failed = true;
                return Ok(());
            }
            if self.req.pause_on_failure && status == StepStatus::Failed {
                let mut first = true;
                loop {
                    let g = self
                        .ctl
                        .wait_paused(seq, PauseReason::Failure, None, first, &*self.observer)
                        .await;
                    first = false;
                    match g {
                        Gate::TryStep(try_s) => {
                            self.run_try_step(&try_s, test, params, stack).await;
                        }
                        Gate::ReplaceAndResume(fixed) => {
                            active_step = fixed;
                            break;
                        }
                        Gate::Go => return Err(Stop::Failed(err)),
                        Gate::Stop => return Err(Stop::Cancelled),
                    }
                }
                continue;
            }
            return match status {
                StepStatus::Failed => Err(Stop::Failed(err)),
                _ => Err(Stop::Errored(err)),
            };
        }
    }

    async fn run_try_step(
        &mut self,
        step: &Step,
        test: &Test,
        params: &BTreeMap<String, String>,
        stack: &mut Vec<String>,
    ) {
        let t0 = Instant::now();
        let mark = self.ports.driver.diagnostics_mark();
        let mut result = StepResult {
            seq: 0,
            parent_seq: None,
            test_path: stack.last().cloned().unwrap_or_default(),
            step_id: step.id.clone(),
            action: step.action,
            status: StepStatus::Passed,
            soft: false,
            locator: None,
            error: None,
            evidence: None,
            started_at: self.now(),
            duration_ms: 0,
            attempt: self.attempt,
            primary_locator: None,
            element_key: step.target.as_ref().and_then(|t| t.element.clone()),
            heal_candidates: Vec::new(),
        };
        match self.perform(step, test, params, 0, stack).await {
            Ok(o) => {
                result.locator = o.locator;
                result.evidence = o.evidence;
            }
            Err(StepError::Cancelled) => return,
            Err(StepError::Failed(e)) => {
                result.status = StepStatus::Failed;
                result.error = Some(e);
                result.evidence = Some(
                    capture_failure(
                        &*self.ports.driver,
                        &self.cancel,
                        mark,
                        self.state.element.as_ref(),
                        &self.masker.secret_values(),
                    )
                    .await,
                );
            }
            Err(StepError::Errored(e)) => {
                result.status = StepStatus::Errored;
                result.error = Some(e);
            }
            Err(e @ StepError::Deadline) => {
                result.status = StepStatus::Errored;
                if let StepError::Errored(err) = e.into_final() {
                    result.error = Some(err);
                }
            }
        }
        result.duration_ms = millis_u32(t0.elapsed());
        self.emit(RunEvent::TryStepFinished { result });
    }

    /// Hides newly resolved secrets from the running video; if that fails the video is dropped.
    async fn guard_video(&mut self) {
        let Some(guarded) = self.video_guard else {
            return;
        };
        let values = self.masker.secret_values();
        if values.len() == guarded {
            return;
        }
        let cx = CallCtx {
            deadline: Duration::from_secs(3),
            cancel: self.cancel.clone(),
        };
        let applied = self.ports.driver.set_video_guard(&cx, &values).await;
        self.video_guard = applied.is_ok().then_some(values.len());
        self.video_leaks |= applied.is_err();
    }

    fn load_referenced_secrets(
        &mut self,
        step: &Step,
        params: &BTreeMap<String, String>,
    ) -> Result<(), StepError> {
        let Some(ws_id) = self.req.workspace_id.as_ref() else {
            return Ok(());
        };
        for name in step_placeholders(step) {
            if name.starts_with('$') {
                continue;
            }
            if self.req.cli_overrides.contains_key(&name)
                || self.state.vars.contains_key(&name)
                || self.current_data_row.contains_key(&name)
                || params.contains_key(&name)
            {
                continue;
            }
            // 1. Environment secret (under active secret_env when distinct from default, or declared in env_secret_names).
            if !self.resolved_env_secrets.contains_key(&name)
                && (self.req.env_secret_names.contains(&name)
                    || (self.req.secret_env != DEFAULT_SECRET_ENV
                        && !self.req.env_vars.contains_key(&name)))
            {
                match self.ports.secrets.get(ws_id, &self.req.secret_env, &name) {
                    Ok(Some(secret)) => {
                        self.masker.register(&secret);
                        self.resolved_env_secrets
                            .insert(name.clone(), secret.expose().to_owned());
                        continue;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        return Err(StepError::Errored(run_error(
                            RunErrorCode::Internal,
                            format!("Secret store unavailable for {{{{{name}}}}}: {e}"),
                        )));
                    }
                }
            }
            if self.resolved_env_secrets.contains_key(&name)
                || self.req.env_vars.contains_key(&name)
            {
                continue;
            }
            // 2. Workspace secret (under DEFAULT_SECRET_ENV, or secret_env when no env is active).
            if !self.resolved_workspace_secrets.contains_key(&name)
                && (self.req.secret_names.contains(&name)
                    || !self.req.workspace_vars.contains_key(&name))
            {
                let env_key = if self.req.secret_env != DEFAULT_SECRET_ENV {
                    DEFAULT_SECRET_ENV
                } else {
                    self.req.secret_env.as_str()
                };
                match self.ports.secrets.get(ws_id, env_key, &name) {
                    Ok(Some(secret)) => {
                        // Register in Masker BEFORE exposing into variable scope (SEC-34).
                        self.masker.register(&secret);
                        self.resolved_workspace_secrets
                            .insert(name, secret.expose().to_owned());
                    }
                    Ok(None) => {}
                    Err(e) => {
                        return Err(StepError::Errored(run_error(
                            RunErrorCode::Internal,
                            format!("Secret store unavailable for {{{{{name}}}}}: {e}"),
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    async fn perform(
        &mut self,
        step: &Step,
        test: &Test,
        params: &BTreeMap<String, String>,
        seq: u32,
        stack: &mut Vec<String>,
    ) -> Result<StepOutcome, StepError> {
        if step.action == ActionKind::Script {
            return self.run_script_step(step, params).await;
        }
        self.load_referenced_secrets(step, params)?;
        self.guard_video().await;
        self.dyn_ctx.now_utc_millis = self.ports.clock.now_utc_millis();
        let scope = VarScope {
            overrides: &self.req.cli_overrides,
            run: &self.state.vars,
            data_row: &self.current_data_row,
            params,
            env_secrets: &self.resolved_env_secrets,
            env_vars: &self.req.env_vars,
            workspace_secrets: &self.resolved_workspace_secrets,
            workspace: &self.req.workspace_vars,
        };
        let rs = resolve_step(step, &scope, &mut self.dyn_ctx)?;
        if rs.action == ActionKind::RunTest {
            self.call_test(&rs, seq, stack).await?;
            return Ok(StepOutcome::default());
        }
        if rs.action == ActionKind::Pause {
            if !self.req.interactive {
                return Err(failed(
                    RunErrorCode::UnsupportedAction,
                    "Manual pause step cannot resume in headless CLI; use saved storageState or a non-captcha environment",
                ));
            }
            let prompt = rs.value.clone().filter(|s| !s.trim().is_empty());
            let mut first = true;
            loop {
                let g = self
                    .ctl
                    .wait_paused(
                        seq,
                        PauseReason::ManualStep,
                        prompt.clone(),
                        first,
                        &*self.observer,
                    )
                    .await;
                first = false;
                match g {
                    Gate::Go | Gate::ReplaceAndResume(_) => return Ok(StepOutcome::default()),
                    Gate::Stop => return Err(StepError::Cancelled),
                    Gate::TryStep(try_s) => {
                        Box::pin(self.run_try_step(&try_s, test, params, stack)).await;
                    }
                }
            }
        }
        let ms = rs
            .option_u32("timeoutMs")
            .filter(|m| (1..=600_000).contains(m))
            .or(test.timeout_ms)
            .unwrap_or(self.req.default_timeout_ms);
        let cx = StepCx {
            driver: &*self.ports.driver,
            cancel: &self.cancel,
            deadline: Instant::now() + Duration::from_millis(u64::from(ms)),
            elements: &*self.ports.elements,
            locator_order: &self.req.locator_order,
            attempt_console_mark: self.console_mark,
            seen: Default::default(),
        };
        let out = execute(&cx, &rs, &mut self.state).await;
        if self.state.element.is_none() {
            self.state.element = cx.take_seen();
        }
        out
    }

    async fn run_script_step(
        &mut self,
        step: &Step,
        params: &BTreeMap<String, String>,
    ) -> Result<StepOutcome, StepError> {
        if !self.req.allow_scripts {
            return Err(failed(
                RunErrorCode::UnsupportedAction,
                "Workspace is in restricted mode: script execution is disabled until trusted (or pass --allow-scripts in CLI)",
            ));
        }

        // Build readable variable map (lowest -> highest precedence); secrets only if explicitly declared in options.secrets (SEC-53).
        let mut readable: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in &self.req.workspace_vars {
            readable.insert(k.clone(), v.clone());
        }
        for (k, v) in &self.req.env_vars {
            readable.insert(k.clone(), v.clone());
        }
        for (k, v) in params {
            readable.insert(k.clone(), v.clone());
        }
        for (k, v) in &self.current_data_row {
            readable.insert(k.clone(), v.clone());
        }
        for (k, v) in &self.state.vars {
            readable.insert(k.clone(), v.clone());
        }
        for (k, v) in &self.req.cli_overrides {
            readable.insert(k.clone(), v.clone());
        }

        if let Some(arr) = step
            .options
            .as_ref()
            .and_then(|o| o.get("secrets"))
            .and_then(serde_json::Value::as_array)
        {
            if let Some(ws_id) = &self.req.workspace_id {
                for item in arr {
                    let Some(name) = item.as_str() else { continue };
                    let mut val: Option<String> = None;
                    if self.req.secret_env != DEFAULT_SECRET_ENV {
                        if let Ok(Some(sec)) =
                            self.ports.secrets.get(ws_id, &self.req.secret_env, name)
                        {
                            self.masker.register(&sec);
                            val = Some(sec.expose().to_owned());
                        }
                    }
                    if val.is_none() {
                        let env_key = if self.req.secret_env != DEFAULT_SECRET_ENV {
                            DEFAULT_SECRET_ENV
                        } else {
                            self.req.secret_env.as_str()
                        };
                        if let Ok(Some(sec)) = self.ports.secrets.get(ws_id, env_key, name) {
                            self.masker.register(&sec);
                            val = Some(sec.expose().to_owned());
                        }
                    }
                    if let Some(v) = val {
                        readable.insert(name.to_owned(), v);
                    }
                }
            }
        }

        let timeout_ms = step
            .option_u32("timeoutMs")
            .map(u64::from)
            .unwrap_or(crate::script::DEFAULT_SCRIPT_TIMEOUT_MS)
            .clamp(10, crate::script::MAX_SCRIPT_TIMEOUT_MS);
        let mem_mb = step
            .option_u32("memoryLimitMb")
            .map(u64::from)
            .unwrap_or(crate::script::DEFAULT_SCRIPT_MEMORY_MB)
            .clamp(1, crate::script::MAX_SCRIPT_MEMORY_MB);

        let out = crate::script::execute_script(crate::script::ScriptInput {
            code: step.value.as_deref().unwrap_or_default(),
            timeout: Duration::from_millis(timeout_ms),
            memory_limit_bytes: (mem_mb as usize) * 1024 * 1024,
            readable_vars: readable,
            driver: Arc::clone(&self.ports.driver),
            cancel: &self.cancel,
            masker: Arc::clone(&self.masker),
        })
        .await?;

        for (k, v) in out.var_writes {
            self.state.vars.insert(k, v);
        }
        Ok(out.outcome)
    }

    async fn call_test(
        &mut self,
        rs: &Step,
        seq: u32,
        stack: &mut Vec<String>,
    ) -> Result<(), StepError> {
        let path = rs.value.clone().unwrap_or_default();
        if stack.contains(&path) {
            return Err(failed(
                RunErrorCode::CircularCall,
                format!("circular call {} -> {path}", stack.join(" -> ")),
            ));
        }
        if stack.len() > MAX_CALL_DEPTH {
            return Err(failed(
                RunErrorCode::CallDepthExceeded,
                format!("Calls are nested deeper than {MAX_CALL_DEPTH} tests"),
            ));
        }
        let callee = self.ports.tests.load(&path).map_err(|e| match e {
            TestLoadError::NotFound => failed(
                RunErrorCode::TestNotFound,
                format!("Test \"{path}\" was not found"),
            ),
            TestLoadError::Unreadable(m) => failed(
                RunErrorCode::TestNotFound,
                format!("Test \"{path}\" could not be read: {m}"),
            ),
        })?;
        let mut params = param_defaults(&callee);
        if let Some(Value::Object(args)) = rs.options.as_ref().and_then(|o| o.get("args")) {
            for (k, v) in args {
                let s = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                params.insert(k.clone(), s);
            }
        }
        stack.push(path);
        let indices = (0..callee.steps.len()).collect();
        let r = self
            .run_steps(&callee, &params, Some(seq), indices, stack)
            .await;
        stack.pop();
        r.map_err(StepError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observer::CollectingObserver;
    use noj_core::testcase::{Locator, Target};
    use noj_core::TestId;
    use noj_core::{Clock, ElementSource, FileSystem, TestSource};
    use noj_driver::fake::{FakeDriver, FakeElement};
    use std::path::PathBuf;

    struct Clk;
    impl Clock for Clk {
        fn now_utc_millis(&self) -> i64 {
            0
        }
    }
    struct NoEl;
    impl ElementSource for NoEl {
        fn locators(&self, _: &str) -> Option<Vec<Locator>> {
            None
        }
    }
    struct NoTests;
    impl TestSource for NoTests {
        fn load(&self, _: &str) -> Result<Test, TestLoadError> {
            Err(TestLoadError::NotFound)
        }
    }
    struct NoFs;
    impl FileSystem for NoFs {
        fn read(&self, _: &std::path::Path) -> std::io::Result<Vec<u8>> {
            Err(std::io::ErrorKind::NotFound.into())
        }
        fn create_new_synced(&self, _: &std::path::Path, _: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn rename(&self, _: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
            Ok(())
        }
        fn remove_file(&self, _: &std::path::Path) -> std::io::Result<()> {
            Ok(())
        }
        fn create_dir_all(&self, _: &std::path::Path) -> std::io::Result<()> {
            Ok(())
        }
        fn read_dir(&self, _: &std::path::Path) -> std::io::Result<Vec<noj_core::DirEntryInfo>> {
            Ok(Vec::new())
        }
        /// One earlier attempt's video, for `video_name_skips_earlier_attempts`.
        fn is_file(&self, p: &std::path::Path) -> bool {
            p.ends_with(".noj-test/artifacts/r-01ARZ3NDEKTSV4RRFFQ69G5FAV-1-video.mp4")
        }
        fn is_dir(&self, _: &std::path::Path) -> bool {
            false
        }
    }

    fn loc(css: &str) -> Locator {
        let mut extra = serde_json::Map::new();
        extra.insert("value".into(), css.into());
        Locator {
            kind: "css".into(),
            extra,
        }
    }

    fn step(id: &str, action: ActionKind, value: Option<&str>, css: Option<&str>) -> Step {
        Step {
            id: id.into(),
            action,
            target: css.map(|c| Target {
                locators: Some(vec![loc(c)]),
                ..Target::default()
            }),
            value: value.map(Into::into),
            options: None,
            enabled: true,
            extra: serde_json::Map::new(),
        }
    }

    fn setup(
        steps: Vec<Step>,
        driver: Arc<FakeDriver>,
    ) -> (EnginePorts, RunRequest, Arc<CollectingObserver>) {
        let id = TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
        let mut test = Test::new(id, "t".into());
        test.steps = steps;
        let obs = Arc::new(CollectingObserver::new());
        let ports = EnginePorts {
            driver,
            clock: Arc::new(Clk),
            tests: Arc::new(NoTests),
            elements: Arc::new(NoEl),
            fs: Arc::new(NoFs),
            secrets: Arc::new(noj_core::NoSecrets),
        };
        let req = RunRequest {
            run_id: "r".into(),
            test_path: "t".into(),
            test,
            selection: RunSelection::All,
            workspace_id: None,
            cli_overrides: BTreeMap::new(),
            workspace_vars: BTreeMap::new(),
            env_vars: BTreeMap::new(),
            secret_env: noj_core::DEFAULT_SECRET_ENV.into(),
            secret_names: Default::default(),
            env_secret_names: Default::default(),
            data_rows: Vec::new(),
            seed: None,
            locator_order: vec![],
            interactive: true,
            allow_scripts: false,
            pause_on_failure: false,
            video_mode: VideoMode::Off,
            screenshot_mode: ScreenshotMode::OnFailure,
            default_timeout_ms: 2000,
            workspace_root: PathBuf::new(),
        };
        (ports, req, obs)
    }

    async fn run_with(steps: Vec<Step>, driver: Arc<FakeDriver>) -> (RunSummary, Vec<RunEvent>) {
        let (ports, req, obs) = setup(steps, driver);
        let (_h, join) = start(ports, req, obs.clone());
        (join.await.unwrap(), obs.events())
    }

    #[tokio::test]
    async fn video_name_skips_earlier_attempts() {
        let (ports, req, obs) = setup(Vec::new(), Arc::new(FakeDriver::new()));
        let (_h, ctl) = channel();
        let engine = Engine::new(ports, req, obs, ctl);
        assert_eq!(
            engine.video_rel_path(),
            ".noj-test/artifacts/r-01ARZ3NDEKTSV4RRFFQ69G5FAV-2-video.mp4"
        );
    }

    fn button() -> FakeElement {
        FakeElement {
            id: "el1".into(),
            matches: vec![loc("#b")],
            ..FakeElement::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn navigate_and_click_pass() {
        let d = Arc::new(FakeDriver::new().with_element(button()));
        let steps = vec![
            step("s1", ActionKind::Navigate, Some("about:blank"), None),
            step("s2", ActionKind::Click, None, Some("#b")),
        ];
        let (sum, ev) = run_with(steps, d.clone()).await;
        assert_eq!(sum.status, RunStatus::Passed);
        assert!(matches!(
            ev.first(),
            Some(RunEvent::Started { total_steps: 2, .. })
        ));
        assert!(matches!(
            ev.last(),
            Some(RunEvent::Finished {
                status: RunStatus::Passed,
                ..
            })
        ));
        assert!(d.calls().iter().any(|c| c.starts_with("click")));
    }

    #[tokio::test(start_paused = true)]
    async fn missing_element_fails_the_run() {
        let d = Arc::new(FakeDriver::new());
        let steps = vec![
            step("s1", ActionKind::Click, None, Some("#nope")),
            step("s2", ActionKind::Navigate, Some("about:blank"), None),
        ];
        let (sum, ev) = run_with(steps, d.clone()).await;
        assert_eq!(sum.status, RunStatus::Failed);
        let finished: Vec<_> = ev
            .iter()
            .filter_map(|e| match e {
                RunEvent::StepFinished { result } => Some(result),
                _ => None,
            })
            .collect();
        assert_eq!(finished.len(), 1);
        assert_eq!(
            finished[0].error.as_ref().map(|e| e.code),
            Some(RunErrorCode::ElementNotFound)
        );
        assert!(!d.calls().iter().any(|c| c.starts_with("navigate")));
    }

    #[tokio::test(start_paused = true)]
    async fn download_dir_is_in_temp_set_before_the_first_step_and_removed() {
        let d = Arc::new(FakeDriver::new());
        let steps = vec![step("s1", ActionKind::Navigate, Some("about:blank"), None)];
        run_with(steps, d.clone()).await;
        let calls = d.calls();
        let at = |p: &str| calls.iter().position(|c| c.starts_with(p));
        assert!(at("set_download_dir ").unwrap() < at("navigate").unwrap());
        let dir = std::path::Path::new(
            &calls[at("set_download_dir ").unwrap()]["set_download_dir ".len()..],
        );
        assert!(dir.starts_with(std::env::temp_dir()));
        assert!(dir
            .to_string_lossy()
            .contains("r-01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(!dir.exists());
    }

    #[tokio::test(start_paused = true)]
    async fn unresolved_variable_never_reaches_the_driver() {
        let d = Arc::new(FakeDriver::new().with_element(button()));
        let (sum, ev) = run_with(
            vec![step("s1", ActionKind::Type, Some("{{nope}}"), Some("#b"))],
            d.clone(),
        )
        .await;
        assert_eq!(sum.status, RunStatus::Failed);
        assert!(ev.iter().any(|e| matches!(e, RunEvent::StepFinished { result }
            if result.error.as_ref().is_some_and(|x| x.message == "Unknown variable {{nope}}. Define it in the environment"))));
        assert!(!d.calls().iter().any(|c| c.starts_with("type")));
    }
}
