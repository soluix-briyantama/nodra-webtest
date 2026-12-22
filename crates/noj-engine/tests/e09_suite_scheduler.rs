//! Wave 3 (E09) + E15-S04/S06: parallel suite scheduler, ResourceProbe capping,
//! setup/teardown, storageState propagation, HTTP 429 warning, and 20-run stability harness.
#![allow(clippy::unwrap_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use noj_core::run::{DriverError, RunEvent, RunSelection, RunStatus};
use noj_core::testcase::{ActionKind, Locator, Step, Target, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, HostResources, ResourceProbe, RunObserver,
    TestId, TestLoadError, TestSource, DEFAULT_SECRET_ENV,
};
use noj_driver::fake::{FakeDriver, FakeElement};
use noj_driver::port::{BrowserDriver, StorageState};
use noj_engine::scheduler::{run_suite, DriverFactory, SuitePorts, SuiteRequest};
use noj_engine::RunRequest;
use tokio_util::sync::CancellationToken;

struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_700_000_000_000
    }
}

struct NoEl;
impl ElementSource for NoEl {
    fn locators(&self, _: &str) -> Option<Vec<Locator>> {
        None
    }
}

struct NoFs;
impl FileSystem for NoFs {
    fn read(&self, _: &Path) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::NotFound.into())
    }
    fn create_new_synced(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, _: &Path, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn remove_file(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn read_dir(&self, _: &Path) -> std::io::Result<Vec<DirEntryInfo>> {
        Ok(vec![])
    }
    fn is_file(&self, _: &Path) -> bool {
        false
    }
    fn is_dir(&self, _: &Path) -> bool {
        false
    }
}

struct MapTests(BTreeMap<String, Test>);
impl TestSource for MapTests {
    fn load(&self, path: &str) -> Result<Test, TestLoadError> {
        self.0.get(path).cloned().ok_or(TestLoadError::NotFound)
    }
}

struct FixedProbe(HostResources);
impl ResourceProbe for FixedProbe {
    fn probe(&self) -> HostResources {
        self.0
    }
}

struct NoopObs;
impl RunObserver for NoopObs {
    fn on_event(&self, _: RunEvent) {}
}

struct TrackingFactory {
    drivers: Mutex<Vec<Arc<FakeDriver>>>,
    setup_storage: Option<StorageState>,
    rate_limit_hits: u32,
    created: AtomicUsize,
}

impl TrackingFactory {
    fn new(setup_storage: Option<StorageState>, rate_limit_hits: u32) -> Self {
        Self {
            drivers: Mutex::new(Vec::new()),
            setup_storage,
            rate_limit_hits,
            created: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl DriverFactory for TrackingFactory {
    async fn create(&self) -> Result<Arc<dyn BrowserDriver>, DriverError> {
        let idx = self.created.fetch_add(1, Ordering::SeqCst);
        let mut d = FakeDriver::new().with_element(FakeElement {
            id: "ok".into(),
            matches: vec![Locator::css("#ok")],
            text: "hello".into(),
            ..FakeElement::default()
        });
        if idx == 0 {
            if let Some(st) = &self.setup_storage {
                d = d.with_storage_state(st.clone());
            }
        }
        if self.rate_limit_hits > 0 && idx == 1 {
            d = d.with_rate_limit_hits(self.rate_limit_hits);
        }
        let arc = Arc::new(d);
        self.drivers.lock().unwrap().push(arc.clone());
        Ok(arc)
    }
}

fn pass_test(name: &str) -> Test {
    let mut t = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        name.into(),
    );
    t.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Click,
        enabled: true,
        target: Some(Target {
            element: None,
            locators: Some(vec![Locator::css("#ok")]),
            extra: Default::default(),
        }),
        value: None,
        options: None,
        extra: Default::default(),
    }];
    t
}

fn fail_test(name: &str) -> Test {
    let mut t = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        name.into(),
    );
    t.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Click,
        enabled: true,
        target: Some(Target {
            element: None,
            locators: Some(vec![Locator::css("#missing")]),
            extra: Default::default(),
        }),
        value: None,
        options: None,
        extra: Default::default(),
    }];
    t
}

fn base_req() -> RunRequest {
    RunRequest {
        run_id: "suite-run".into(),
        test_path: String::new(),
        test: pass_test("placeholder"),
        selection: RunSelection::All,
        workspace_id: None,
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::new(),
        env_vars: BTreeMap::new(),
        secret_env: DEFAULT_SECRET_ENV.into(),
        secret_names: BTreeSet::new(),
        env_secret_names: BTreeSet::new(),
        data_rows: Vec::new(),
        seed: Some(1),
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 150,
        workspace_root: PathBuf::from("/ws"),
    }
}

type RowLog = Arc<Mutex<Vec<(String, u32, Option<u32>)>>>;

struct RowObs {
    role: String,
    attempt: u32,
    log: RowLog,
}
impl RunObserver for RowObs {
    fn on_event(&self, e: RunEvent) {
        if let RunEvent::Started { .. } = e {
            self.log
                .lock()
                .unwrap()
                .push((self.role.clone(), self.attempt, None));
        }
        if let RunEvent::AttemptStarted { data_row, .. } = e {
            self.log
                .lock()
                .unwrap()
                .push((self.role.clone(), self.attempt, data_row));
        }
    }
}

#[tokio::test]
async fn data_rows_drive_tests_only_and_each_attempt_gets_an_observer() {
    let mut map = BTreeMap::new();
    map.insert("setup".into(), pass_test("setup"));
    map.insert("t1".into(), fail_test("t1"));
    map.insert("teardown".into(), pass_test("teardown"));
    let log: RowLog = Arc::default();
    let sink = log.clone();
    let ports = SuitePorts {
        test_observer: Some(Arc::new(move |role: &str, attempt: u32, _: &Test| {
            Some(Arc::new(RowObs {
                role: role.to_owned(),
                attempt,
                log: sink.clone(),
            }) as Arc<dyn RunObserver>)
        })),
        clock: Arc::new(FixedClock),
        tests: Arc::new(MapTests(map)),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets: Arc::new(noj_core::NoSecrets),
        resource_probe: Arc::new(FixedProbe(HostResources {
            cpu_cores: 8,
            available_ram_mb: 8000,
        })),
    };
    let mut base = base_req();
    base.data_rows = (1..=2)
        .map(|index| noj_core::DataRow {
            index,
            label: None,
            values: BTreeMap::new(),
        })
        .collect();
    let req = SuiteRequest {
        run_id: "suite-run".into(),
        suite_name: "data".into(),
        test_paths: vec!["t1".into()],
        setup: Some("setup".into()),
        teardown: Some("teardown".into()),
        requested_workers: Some(1),
        fail_fast: false,
        retries: 1,
        login_rate_limit: None,
        base_request: base,
    };
    run_suite(
        Arc::new(TrackingFactory::new(None, 0)),
        ports,
        req,
        Arc::new(NoopObs),
        CancellationToken::new(),
    )
    .await;

    let log = log.lock().unwrap();
    assert!(log
        .iter()
        .all(|(role, _, row)| role == "test" || row.is_none()));
    assert!(log.contains(&("test".into(), 1, Some(2))));
    assert!(log.contains(&("test".into(), 2, Some(1))));
}

#[tokio::test]
async fn resource_probe_caps_workers_setup_propagates_storage_teardown_runs_on_failure_and_429_warns(
) {
    let mut map = BTreeMap::new();
    map.insert("auth/setup".into(), pass_test("setup"));
    map.insert("t1".into(), pass_test("t1"));
    map.insert("t2".into(), fail_test("t2"));
    map.insert("auth/teardown".into(), pass_test("teardown"));

    let mut origins = BTreeMap::new();
    origins.insert(
        "https://app.local".into(),
        BTreeMap::from([("token".into(), "jwt-abc".into())]),
    );
    let state = StorageState {
        cookies: serde_json::json!([{"name": "sid", "value": "xyz"}]),
        origins,
    };
    let factory = Arc::new(TrackingFactory::new(Some(state.clone()), 2));
    let ports = SuitePorts {
        test_observer: None,
        clock: Arc::new(FixedClock),
        tests: Arc::new(MapTests(map)),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets: Arc::new(noj_core::NoSecrets),
        resource_probe: Arc::new(FixedProbe(HostResources {
            cpu_cores: 8,
            available_ram_mb: 900,
        })),
    };
    let req = SuiteRequest {
        run_id: "suite-1".into(),
        suite_name: "smoke".into(),
        test_paths: vec!["t1".into(), "t2".into()],
        setup: Some("auth/setup".into()),
        teardown: Some("auth/teardown".into()),
        requested_workers: Some(6),
        fail_fast: false,
        retries: 0,
        login_rate_limit: None,
        base_request: base_req(),
    };
    let summary = run_suite(
        factory.clone(),
        ports,
        req,
        Arc::new(NoopObs),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(summary.worker_cap.effective, 2);
    assert!(summary.worker_cap.capped_reason.is_some());
    assert_eq!(summary.status, RunStatus::Failed);
    assert!(
        summary
            .outcomes
            .iter()
            .any(|o| o.role == "teardown" && o.status == RunStatus::Passed),
        "teardown must run even after test failure"
    );
    assert!(
        summary.warnings.iter().any(|w| w.contains("HTTP 429")),
        "expected HTTP 429 warning, got {:?}",
        summary.warnings
    );

    let drivers = factory.drivers.lock().unwrap();
    // Drivers 1..=3 (workers + teardown) should have received imported StorageState from setup (driver 0)
    assert!(drivers.len() >= 4);
    for d in drivers.iter().skip(1) {
        assert_eq!(d.imported_storage_state().as_ref(), Some(&state));
    }
}

#[tokio::test]
async fn twenty_consecutive_runs_meet_95_percent_stability_gate() {
    let mut map = BTreeMap::new();
    map.insert("smoke-a".into(), pass_test("smoke-a"));
    map.insert("smoke-b".into(), pass_test("smoke-b"));
    let tests: Arc<dyn TestSource> = Arc::new(MapTests(map));

    let mut passed = 0u32;
    for i in 0..20 {
        let factory = Arc::new(TrackingFactory::new(None, 0));
        let ports = SuitePorts {
            test_observer: None,
            clock: Arc::new(FixedClock),
            tests: tests.clone(),
            elements: Arc::new(NoEl),
            fs: Arc::new(NoFs),
            secrets: Arc::new(noj_core::NoSecrets),
            resource_probe: Arc::new(FixedProbe(HostResources {
                cpu_cores: 4,
                available_ram_mb: 4096,
            })),
        };
        let req = SuiteRequest {
            run_id: format!("stability-{i}"),
            suite_name: "smoke".into(),
            test_paths: vec!["smoke-a".into(), "smoke-b".into()],
            setup: None,
            teardown: None,
            requested_workers: Some(2),
            fail_fast: false,
            retries: 0,
            login_rate_limit: None,
            base_request: base_req(),
        };
        let summary = run_suite(
            factory,
            ports,
            req,
            Arc::new(NoopObs),
            CancellationToken::new(),
        )
        .await;
        if summary.status == RunStatus::Passed {
            passed += 1;
        }
    }
    assert!(passed >= 19, "stability gate failed: {passed}/20 passed");
    assert_eq!(passed, 20);
}
