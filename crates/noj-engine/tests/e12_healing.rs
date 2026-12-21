#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use noj_core::heal::DomNodeSnapshot;
use noj_core::run::{RunErrorCode, RunEvent, RunSelection, RunStatus, StepResult, StepStatus};
use noj_core::testcase::{ActionKind, Locator, Step, Target, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, NoSecrets, RunObserver, TestId, TestLoadError,
    TestSource, DEFAULT_SECRET_ENV,
};
use noj_driver::fake::{FakeDriver, FakeElement};
use noj_engine::{start, EnginePorts, RunRequest};
use serde_json::json;

struct NoTests;
impl TestSource for NoTests {
    fn load(&self, _: &str) -> Result<Test, TestLoadError> {
        Err(TestLoadError::NotFound)
    }
}
struct MapEl(BTreeMap<String, Vec<Locator>>);
impl ElementSource for MapEl {
    fn locators(&self, k: &str) -> Option<Vec<Locator>> {
        self.0.get(k).cloned()
    }
}
struct NoFs;
impl FileSystem for NoFs {
    fn read(&self, _: &Path) -> Result<Vec<u8>, std::io::Error> {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "nf"))
    }
    fn create_new_synced(&self, _: &Path, _: &[u8]) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn rename(&self, _: &Path, _: &Path) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn remove_file(&self, _: &Path) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn create_dir_all(&self, _: &Path) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn read_dir(&self, _: &Path) -> Result<Vec<DirEntryInfo>, std::io::Error> {
        Ok(vec![])
    }
    fn is_file(&self, _: &Path) -> bool {
        false
    }
    fn is_dir(&self, _: &Path) -> bool {
        false
    }
}
struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_700_000_000_000
    }
}

#[derive(Default)]
struct Collect(Mutex<Vec<RunEvent>>);
impl RunObserver for Collect {
    fn on_event(&self, e: RunEvent) {
        self.0.lock().unwrap().push(e);
    }
}

fn loc(v: serde_json::Value) -> Locator {
    serde_json::from_value(v).unwrap()
}

fn click_el_test(el_key: &str) -> Test {
    let mut t = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "Heal test".into(),
    );
    t.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Click,
        target: Some(Target {
            element: Some(el_key.into()),
            locators: None,
            extra: Default::default(),
        }),
        value: None,
        options: None,
        enabled: true,
        extra: Default::default(),
    }];
    t
}

async fn run_with(
    driver: Arc<FakeDriver>,
    elements: BTreeMap<String, Vec<Locator>>,
    test: Test,
) -> (RunStatus, StepResult) {
    let ports = EnginePorts {
        driver,
        clock: Arc::new(FixedClock),
        tests: Arc::new(NoTests),
        elements: Arc::new(MapEl(elements)),
        fs: Arc::new(NoFs),
        secrets: Arc::new(NoSecrets),
    };
    let req = RunRequest {
        run_id: "r-heal".into(),
        test_path: "tests/heal.yml".into(),
        test,
        selection: RunSelection::All,
        workspace_id: None,
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::new(),
        env_vars: BTreeMap::new(),
        secret_env: DEFAULT_SECRET_ENV.into(),
        secret_names: BTreeSet::new(),
        env_secret_names: BTreeSet::new(),
        data_rows: Vec::new(),
        seed: None,
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 150,
        workspace_root: PathBuf::from("/ws"),
    };
    let obs = Arc::new(Collect::default());
    let (_h, join) = start(ports, req, obs.clone());
    let summary = join.await.unwrap();
    let step = obs
        .0
        .lock()
        .unwrap()
        .iter()
        .find_map(|e| match e {
            RunEvent::StepFinished { result } => Some(result.clone()),
            _ => None,
        })
        .expect("StepFinished");
    (summary.status, step)
}

#[tokio::test]
async fn fallback_locator_sets_step_status_healed_and_records_primary() {
    let primary = loc(json!({"kind": "testid", "value": "old-submit"}));
    let fallback = loc(json!({"kind": "role", "role": "button", "name": "Submit"}));
    let driver = Arc::new(FakeDriver::new().with_element(FakeElement {
        id: "btn1".into(),
        matches: vec![fallback.clone()],
        ..FakeElement::default()
    }));
    let mut els = BTreeMap::new();
    els.insert(
        "login.submit".into(),
        vec![primary.clone(), fallback.clone()],
    );

    let (status, step) = run_with(driver, els, click_el_test("login.submit")).await;
    assert_eq!(status, RunStatus::Passed);
    assert_eq!(step.status, StepStatus::Healed);
    assert_eq!(step.element_key.as_deref(), Some("login.submit"));
    assert_eq!(step.primary_locator, Some(primary));
    assert_eq!(step.locator.as_ref().map(|r| r.rank), Some(2));
}

#[tokio::test]
async fn all_locators_fail_populates_deterministic_candidates_without_auto_applying() {
    let primary = loc(json!({"kind": "testid", "value": "login-submit"}));
    let driver = Arc::new(FakeDriver::new());
    driver.set_dom_snapshot(vec![DomNodeSnapshot {
        tag: "button".into(),
        role: Some("button".into()),
        name: Some("Login Submit".into()),
        text: Some("Login Submit".into()),
        test_id: Some("login-submit-v2".into()),
        css: "button.submit".into(),
        ..Default::default()
    }]);
    let mut els = BTreeMap::new();
    els.insert("login.submit".into(), vec![primary]);

    let (status, step) = run_with(driver, els, click_el_test("login.submit")).await;
    assert_eq!(status, RunStatus::Failed);
    assert_eq!(step.status, StepStatus::Failed);
    assert_eq!(
        step.error.as_ref().unwrap().code,
        RunErrorCode::ElementNotFound
    );
    assert!(!step.heal_candidates.is_empty());
    assert_eq!(step.heal_candidates[0].locator.kind, "testid");
    assert_eq!(
        step.heal_candidates[0]
            .locator
            .extra
            .get("value")
            .and_then(|v| v.as_str()),
        Some("login-submit-v2")
    );
}
