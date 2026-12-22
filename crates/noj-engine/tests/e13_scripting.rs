#![cfg(feature = "scripting")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use noj_core::ports::{DirEntryInfo, TestLoadError};
use noj_core::run::{RunErrorCode, RunEvent, RunSelection, RunStatus, StepStatus};
use noj_core::testcase::{ActionKind, Step, Test};
use noj_core::{
    Clock, ElementSource, FileSystem, RunObserver, Secret, SecretStore, TestId, TestSource,
    WorkspaceId,
};
use noj_driver::fake::FakeDriver;
use noj_engine::{start, EnginePorts, RunRequest};
use serde_json::json;
use tokio::sync::mpsc;

struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_700_000_000_000
    }
}

struct EmptyTests;
impl TestSource for EmptyTests {
    fn load(&self, _path: &str) -> Result<Test, TestLoadError> {
        Err(TestLoadError::NotFound)
    }
}

struct EmptyElements;
impl ElementSource for EmptyElements {
    fn locators(&self, _name: &str) -> Option<Vec<noj_core::testcase::Locator>> {
        None
    }
}

struct MemSecrets(BTreeMap<String, String>);
impl SecretStore for MemSecrets {
    fn get(
        &self,
        _ws: &WorkspaceId,
        _env: &str,
        name: &str,
    ) -> Result<Option<Secret>, noj_core::SecretError> {
        Ok(self
            .0
            .get(name)
            .map(|v| Secret::new(v.clone()).expect("valid secret")))
    }
    fn set(
        &self,
        _ws: &WorkspaceId,
        _env: &str,
        _name: &str,
        _val: &Secret,
    ) -> Result<(), noj_core::SecretError> {
        Ok(())
    }
    fn delete(
        &self,
        _ws: &WorkspaceId,
        _env: &str,
        _name: &str,
    ) -> Result<(), noj_core::SecretError> {
        Ok(())
    }
}

struct NoopFs;
impl FileSystem for NoopFs {
    fn read(&self, _path: &Path) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "noop"))
    }
    fn create_new_synced(&self, _path: &Path, _bytes: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, _from: &Path, _to: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn remove_file(&self, _path: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn is_file(&self, _path: &Path) -> bool {
        false
    }
    fn is_dir(&self, _path: &Path) -> bool {
        false
    }
    fn read_dir(&self, _path: &Path) -> std::io::Result<Vec<DirEntryInfo>> {
        Ok(vec![])
    }
}

struct ChanObs(mpsc::UnboundedSender<RunEvent>);
impl RunObserver for ChanObs {
    fn on_event(&self, e: RunEvent) {
        let _ = self.0.send(e);
    }
}

fn script_step(id: &str, code: &str, opts: BTreeMap<String, serde_json::Value>) -> Step {
    let options = if opts.is_empty() {
        None
    } else {
        Some(opts.into_iter().collect())
    };
    Step {
        id: id.into(),
        action: ActionKind::Script,
        target: None,
        value: Some(code.into()),
        options,
        enabled: true,
        extra: serde_json::Map::new(),
    }
}

fn make_test(steps: Vec<Step>) -> Test {
    let mut t = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "Script Test".into(),
    );
    t.steps = steps;
    t
}

fn make_req(test: Test, allow_scripts: bool) -> RunRequest {
    let mut workspace_vars = BTreeMap::new();
    workspace_vars.insert("base".into(), "https://example.test".into());
    RunRequest {
        run_id: "r-script".into(),
        test_path: "tests/script.yml".into(),
        test,
        selection: RunSelection::All,
        workspace_id: Some(WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap()),
        cli_overrides: BTreeMap::new(),
        workspace_vars,
        env_vars: BTreeMap::new(),
        secret_env: "default".into(),
        secret_names: BTreeSet::from(["api_token".into()]),
        env_secret_names: BTreeSet::new(),
        data_rows: vec![],
        seed: None,
        locator_order: vec![],
        interactive: false,
        allow_scripts,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 5_000,
        workspace_root: PathBuf::from("/ws"),
    }
}

fn make_ports(driver: Arc<FakeDriver>, secrets: BTreeMap<String, String>) -> EnginePorts {
    EnginePorts {
        driver,
        tests: Arc::new(EmptyTests),
        elements: Arc::new(EmptyElements),
        secrets: Arc::new(MemSecrets(secrets)),
        fs: Arc::new(NoopFs),
        clock: Arc::new(FixedClock),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restricted_mode_refuses_script_step() {
    let driver = Arc::new(FakeDriver::new());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let t = make_test(vec![script_step(
        "s1",
        "vars.set('x', '1');",
        BTreeMap::new(),
    )]);
    let (_h, join) = start(
        make_ports(driver, BTreeMap::new()),
        make_req(t, false),
        Arc::new(ChanObs(tx)),
    );
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Failed);
    let mut err_code = None;
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            err_code = result.error.map(|e| e.code);
        }
    }
    assert_eq!(err_code, Some(RunErrorCode::UnsupportedAction));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn script_api_vars_log_assert_page_evaluate_and_sandbox_isolation() {
    let driver = Arc::new(FakeDriver::new());
    driver.push_eval_result(json!({ "sum": 42 }));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let code = r#"
        assert(typeof require === 'undefined', 'no require');
        assert(typeof process === 'undefined', 'no process');
        assert(typeof fetch === 'undefined', 'no fetch');
        const base = vars.get('base');
        assert(base === 'https://example.test', 'expected base var');
        assert(vars.get('api_token') === undefined, 'undeclared secret must be hidden');
        const res = page.evaluate('() => ({ sum: 42 })');
        assert(res.sum === 42, 'page.evaluate result');
        vars.set('computed', String(res.sum));
        log('computed=' + vars.get('computed'));
    "#;
    let t = make_test(vec![script_step("s1", code, BTreeMap::new())]);
    let mut secrets = BTreeMap::new();
    secrets.insert("api_token".into(), "super-secret-token-12345".into());
    let (_h, join) = start(
        make_ports(driver, secrets),
        make_req(t, true),
        Arc::new(ChanObs(tx)),
    );
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Passed);
    let mut logged = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            assert_eq!(result.status, StepStatus::Passed);
            if let Some(ev) = result.evidence {
                logged.extend(ev.console_errors.into_iter().map(|c| c.text));
            }
        }
    }
    assert_eq!(logged, vec!["computed=42"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn script_assert_and_log_accept_any_value() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let code = "assert('title', 'truthy'); assert(1, 2); log(123); assert(0, 42);";
    let t = make_test(vec![script_step("s1", code, BTreeMap::new())]);
    let (_h, join) = start(
        make_ports(Arc::new(FakeDriver::new()), BTreeMap::new()),
        make_req(t, true),
        Arc::new(ChanObs(tx)),
    );
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Failed);
    let mut error = None;
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            error = result.error;
        }
    }
    let error = error.unwrap();
    assert_eq!(error.code, RunErrorCode::AssertionFailed);
    assert_eq!(error.message, "42");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn declared_secret_is_readable_and_masked_in_logs() {
    let driver = Arc::new(FakeDriver::new());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut opts = BTreeMap::new();
    opts.insert("secrets".into(), json!(["api_token"]));
    let code = r#"
        const tok = vars.get('api_token');
        assert(tok && tok.length > 8, 'declared secret readable');
        log('token=' + tok);
    "#;
    let t = make_test(vec![script_step("s1", code, opts)]);
    let mut secrets = BTreeMap::new();
    secrets.insert("api_token".into(), "super-secret-token-12345".into());
    let (_h, join) = start(
        make_ports(driver, secrets),
        make_req(t, true),
        Arc::new(ChanObs(tx)),
    );
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Passed);
    let mut logged = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            if let Some(ev) = result.evidence {
                logged.extend(ev.console_errors.into_iter().map(|c| c.text));
            }
        }
    }
    assert_eq!(logged.len(), 1);
    assert!(!logged[0].contains("super-secret-token-12345"));
    assert!(logged[0].contains("***"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn infinite_loop_hits_time_limit() {
    let driver = Arc::new(FakeDriver::new());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut opts = BTreeMap::new();
    opts.insert("timeoutMs".into(), json!(100));
    let t = make_test(vec![script_step("s1", "while (true) {}", opts)]);
    let (_h, join) = start(
        make_ports(driver, BTreeMap::new()),
        make_req(t, true),
        Arc::new(ChanObs(tx)),
    );
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Failed);
    let mut err = None;
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            err = result.error;
        }
    }
    let err = err.expect("expected timeout error");
    assert_eq!(err.code, RunErrorCode::Timeout);
    assert!(err.message.contains("time limit"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn memory_exhaustion_hits_memory_limit() {
    let driver = Arc::new(FakeDriver::new());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut opts = BTreeMap::new();
    opts.insert("memoryLimitMb".into(), json!(2));
    let code = "let a = []; for (let i = 0; i < 100000; i++) { a.push('x'.repeat(1024)); }";
    let t = make_test(vec![script_step("s1", code, opts)]);
    let (_h, join) = start(
        make_ports(driver, BTreeMap::new()),
        make_req(t, true),
        Arc::new(ChanObs(tx)),
    );
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Failed);
    let mut err = None;
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            err = result.error;
        }
    }
    let err = err.expect("expected memory limit error");
    assert_eq!(err.code, RunErrorCode::ScriptError);
    assert!(err.message.to_ascii_lowercase().contains("memory"));
}
