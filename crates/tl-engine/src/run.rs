//! Run loop: attempts, selection, step pipeline, `runTest` recursion, events.
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;
use tl_core::run::{
    RunError, RunErrorCode, RunEvent, RunSelection, RunStatus, StepResult, StepStatus,
};
use tl_core::testcase::{ActionKind, Step, Test};
use tl_core::{
    format_utc_millis, resolve_json, resolve_text, RunObserver, TestLoadError, VarError, VarScope,
};
use tl_driver::port::CallCtx;
use tokio::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

use crate::control::{channel, Controller, Gate, RunHandle};
use crate::ctx::{failed, run_error, StepCx, StepError, CLOSE_TIMEOUT, MAX_CALL_DEPTH};
use crate::evidence::capture_failure;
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
    ports: EnginePorts,
    req: RunRequest,
    observer: Arc<dyn RunObserver>,
    ctl: Controller,
    cancel: CancellationToken,
    state: RunState,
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

/// Placeholders in `value`, `target.element`, locator string leaves and `options.args`.
fn resolve_step(step: &Step, scope: &VarScope) -> Result<Step, StepError> {
    let mut s = step.clone();
    if let Some(v) = &step.value {
        s.value = Some(resolve_text(v, scope).map_err(unresolved)?);
    }
    if let Some(t) = s.target.as_mut() {
        if let Some(e) = &t.element {
            t.element = Some(resolve_text(e, scope).map_err(unresolved)?);
        }
        for l in t.locators.iter_mut().flatten() {
            if let Value::Object(m) =
                resolve_json(&Value::Object(l.extra.clone()), scope).map_err(unresolved)?
            {
                l.extra = m;
            }
        }
    }
    if let Some(args) = s.options.as_mut().and_then(|o| o.get_mut("args")) {
        *args = resolve_json(args, scope).map_err(unresolved)?;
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
        let state = RunState {
            vars: BTreeMap::new(),
            fs: ports.fs.clone(),
            workspace_root: req.workspace_root.clone(),
            element: None,
        };
        Self {
            cancel: ctl.cancel_token(),
            ports,
            req,
            observer,
            ctl,
            state,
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
        let (status, error) = match selected {
            Err(id) => (
                RunStatus::Errored,
                Some(run_error(
                    RunErrorCode::InvalidStep,
                    format!("step {id} is not in the test"),
                )),
            ),
            Ok(indices) => self.attempts(&indices).await,
        };
        if launched {
            self.close_driver().await;
        }
        self.emit(RunEvent::Finished {
            status,
            error: error.clone(),
            attempts: self.attempt,
            duration_ms: millis_u32(t0.elapsed()),
        });
        RunSummary { status, error }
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

    async fn attempts(&mut self, indices: &[usize]) -> (RunStatus, Option<RunError>) {
        let retries = self.req.test.retries.unwrap_or(0);
        let of = retries.saturating_add(1);
        let test = self.req.test.clone();
        let mut stack = vec![self.req.test_path.clone()];
        let params = param_defaults(&test);
        loop {
            self.attempt += 1;
            self.seq = 0;
            self.soft_failed = false;
            self.state.vars.clear();
            if retries > 0 {
                self.emit(RunEvent::AttemptStarted {
                    attempt: self.attempt,
                    of,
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
            if self.attempt >= of {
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
            for i in indices {
                let Some(step) = test.steps.get(i) else {
                    continue;
                };
                self.step_one(step, test, params, parent, stack).await?;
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
        stack: &mut Vec<String>,
    ) -> Result<(), Stop> {
        if self.ctl.before_step(self.seq + 1, &*self.observer).await == Gate::Stop {
            return Err(Stop::Cancelled);
        }
        self.seq += 1;
        let seq = self.seq;
        let test_path = stack.last().cloned().unwrap_or_default();
        let soft = step.option_bool("soft").unwrap_or(false);
        let mut result = StepResult {
            seq,
            parent_seq: parent,
            test_path: test_path.clone(),
            step_id: step.id.clone(),
            action: step.action,
            status: StepStatus::Skipped,
            soft,
            locator: None,
            error: None,
            evidence: None,
            started_at: self.now(),
            duration_ms: 0,
            attempt: self.attempt,
        };
        if !step.enabled {
            self.emit(RunEvent::StepFinished { result });
            self.ctl.step_done();
            return Ok(());
        }
        self.emit(RunEvent::StepStarted {
            seq,
            parent_seq: parent,
            test_path,
            step_id: step.id.clone(),
            action: step.action,
        });
        let t0 = Instant::now();
        let mark = self.ports.driver.diagnostics_mark();
        self.state.element = None;
        let outcome = self.perform(step, test, params, seq, stack).await;
        result.duration_ms = millis_u32(t0.elapsed());
        let (status, err) = match outcome {
            Ok(o) => {
                result.locator = o.locator;
                result.evidence = o.evidence;
                result.status = StepStatus::Passed;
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
        if step.action != ActionKind::RunTest {
            result.evidence = Some(
                capture_failure(
                    &*self.ports.driver,
                    &self.cancel,
                    mark,
                    self.state.element.as_ref(),
                )
                .await,
            );
        }
        result.error = Some(err.clone());
        self.emit(RunEvent::StepFinished { result });
        self.ctl.step_done();
        // stop() during evidence capture wins over the step's own status.
        if self.cancel.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        match status {
            StepStatus::Failed if soft => {
                self.soft_failed = true;
                Ok(())
            }
            StepStatus::Failed => Err(Stop::Failed(err)),
            _ => Err(Stop::Errored(err)),
        }
    }

    async fn perform(
        &mut self,
        step: &Step,
        test: &Test,
        params: &BTreeMap<String, String>,
        seq: u32,
        stack: &mut Vec<String>,
    ) -> Result<StepOutcome, StepError> {
        let scope = VarScope {
            run: &self.state.vars,
            params,
            workspace: &self.req.workspace_vars,
        };
        let rs = resolve_step(step, &scope)?;
        if rs.action == ActionKind::RunTest {
            self.call_test(&rs, seq, stack).await?;
            return Ok(StepOutcome::default());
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
            attempt_console_mark: self.console_mark,
            seen: Default::default(),
        };
        let out = execute(&cx, &rs, &mut self.state).await;
        if self.state.element.is_none() {
            self.state.element = cx.take_seen();
        }
        out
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
    use std::path::PathBuf;
    use tl_core::testcase::{Locator, Target};
    use tl_core::TestId;
    use tl_core::{Clock, ElementSource, FileSystem, TestSource};
    use tl_driver::fake::{FakeDriver, FakeElement};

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
        fn read_dir(&self, _: &std::path::Path) -> std::io::Result<Vec<tl_core::DirEntryInfo>> {
            Ok(Vec::new())
        }
        fn is_file(&self, _: &std::path::Path) -> bool {
            false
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

    async fn run_with(steps: Vec<Step>, driver: Arc<FakeDriver>) -> (RunSummary, Vec<RunEvent>) {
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
        };
        let req = RunRequest {
            run_id: "r".into(),
            test_path: "t".into(),
            test,
            selection: RunSelection::All,
            workspace_vars: BTreeMap::new(),
            default_timeout_ms: 2000,
            workspace_root: PathBuf::new(),
        };
        let (_h, join) = start(ports, req, obs.clone());
        (join.await.unwrap(), obs.events())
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
