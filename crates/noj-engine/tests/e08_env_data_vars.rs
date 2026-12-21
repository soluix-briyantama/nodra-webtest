//! Wave 1 (E08 S02-S06): variable precedence (all 8 layers), seeded dynamic vars,
//! CSV/JSON data-driven runs, and environment secret masking.
#![allow(clippy::unwrap_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use noj_core::run::{RunEvent, RunSelection, RunStatus};
use noj_core::testcase::{ActionKind, Locator, Step, Target, Test};
use noj_core::{
    parse_csv, parse_json_rows, Clock, DataRow, DirEntryInfo, ElementSource, FileSystem,
    RunObserver, Secret, SecretError, SecretStore, TestId, TestLoadError, TestSource, WorkspaceId,
    DEFAULT_SECRET_ENV,
};
use noj_driver::fake::{FakeDriver, FakeElement};
use noj_engine::{start, EnginePorts, RunRequest};

struct FixedClock(i64);
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        self.0
    }
}

struct NoTests;
impl TestSource for NoTests {
    fn load(&self, _: &str) -> Result<Test, TestLoadError> {
        Err(TestLoadError::NotFound)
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

#[derive(Default)]
struct MemSecrets(Mutex<BTreeMap<(String, String, String), String>>);
impl SecretStore for MemSecrets {
    fn get(
        &self,
        ws_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<Option<Secret>, SecretError> {
        self.0
            .lock()
            .unwrap()
            .get(&(ws_id.as_str().to_owned(), env.to_owned(), name.to_owned()))
            .cloned()
            .map(Secret::new)
            .transpose()
    }
    fn set(
        &self,
        ws_id: &WorkspaceId,
        env: &str,
        name: &str,
        value: &Secret,
    ) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(
            (ws_id.as_str().to_owned(), env.to_owned(), name.to_owned()),
            value.expose().to_owned(),
        );
        Ok(())
    }
    fn delete(&self, ws_id: &WorkspaceId, env: &str, name: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(&(
            ws_id.as_str().to_owned(),
            env.to_owned(),
            name.to_owned(),
        ));
        Ok(())
    }
    fn exists(&self, ws_id: &WorkspaceId, env: &str, name: &str) -> Result<bool, SecretError> {
        Ok(self.0.lock().unwrap().contains_key(&(
            ws_id.as_str().to_owned(),
            env.to_owned(),
            name.to_owned(),
        )))
    }
}

#[derive(Default)]
struct Collect(Mutex<Vec<RunEvent>>);
impl RunObserver for Collect {
    fn on_event(&self, e: RunEvent) {
        self.0.lock().unwrap().push(e);
    }
}

fn step(id: &str, action: ActionKind, value: Option<&str>, target: Option<Target>) -> Step {
    Step {
        id: id.into(),
        action,
        enabled: true,
        target,
        value: value.map(str::to_owned),
        options: None,
        extra: Default::default(),
    }
}

fn css_target(sel: &str) -> Option<Target> {
    Some(Target {
        element: None,
        locators: Some(vec![Locator::css(sel)]),
        extra: Default::default(),
    })
}

fn input_el(sel: &str) -> FakeElement {
    FakeElement {
        id: format!("el_{sel}"),
        matches: vec![Locator::css(sel)],
        ..FakeElement::default()
    }
}

#[tokio::test]
async fn precedence_row_before_store_value_and_run_after() {
    let ws_id = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap();
    let test_id = TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
    let mut test = Test::new(test_id, "precedence".into());

    let mut store_step = step("s2", ActionKind::StoreValue, Some("x"), css_target("#src"));
    store_step.options = Some(
        serde_json::json!({ "from": "text" })
            .as_object()
            .unwrap()
            .clone(),
    );

    test.steps = vec![
        step("s1", ActionKind::Type, Some("{{x}}"), css_target("#out1")),
        store_step,
        step("s3", ActionKind::Type, Some("{{x}}"), css_target("#out2")),
    ];

    let mut src_el = input_el("#src");
    src_el.text = "run".into();
    let driver = Arc::new(
        FakeDriver::new()
            .with_element(input_el("#out1"))
            .with_element(src_el)
            .with_element(input_el("#out2")),
    );
    let ports = EnginePorts {
        driver: driver.clone(),
        clock: Arc::new(FixedClock(1_700_000_000_000)),
        tests: Arc::new(NoTests),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets: Arc::new(noj_core::NoSecrets),
    };
    let req = RunRequest {
        run_id: "r-prec".into(),
        test_path: "precedence".into(),
        test,
        selection: RunSelection::All,
        workspace_id: Some(ws_id),
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::from([("x".into(), "ws".into())]),
        env_vars: BTreeMap::from([("x".into(), "env".into())]),
        secret_env: "staging".into(),
        secret_names: BTreeSet::new(),
        env_secret_names: BTreeSet::new(),
        data_rows: vec![DataRow {
            index: 1,
            label: Some("row1".into()),
            values: BTreeMap::from([("x".into(), "row".into())]),
        }],
        seed: Some(42),
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 2000,
        workspace_root: PathBuf::from("/ws"),
    };
    let obs = Arc::new(Collect::default());
    let (_h, join) = start(ports, req, obs);
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Passed);

    let typed: Vec<String> = driver
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("type_text "))
        .collect();
    assert_eq!(
        typed,
        vec!["type_text el_#out1 row", "type_text el_#out2 run"]
    );
}

#[tokio::test]
async fn seeded_dynamic_vars_are_reproducible() {
    let run_once = || async {
        let test_id = TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
        let mut test = Test::new(test_id, "dyn".into());
        test.steps = vec![step(
            "s1",
            ActionKind::Type,
            Some("{{$uuid}}|{{$timestamp}}|{{$nowIso}}|{{$randomInt}}|{{$randomEmail}}"),
            css_target("#box"),
        )];
        let driver = Arc::new(FakeDriver::new().with_element(input_el("#box")));
        let ports = EnginePorts {
            driver: driver.clone(),
            clock: Arc::new(FixedClock(1_700_000_000_500)),
            tests: Arc::new(NoTests),
            elements: Arc::new(NoEl),
            fs: Arc::new(NoFs),
            secrets: Arc::new(noj_core::NoSecrets),
        };
        let req = RunRequest {
            run_id: "r-dyn".into(),
            test_path: "dyn".into(),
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
            seed: Some(42),
            locator_order: vec![],
            interactive: true,
            allow_scripts: false,
            pause_on_failure: false,
            video_mode: noj_core::VideoMode::Off,
            screenshot_mode: noj_core::ScreenshotMode::OnFailure,
            default_timeout_ms: 2000,
            workspace_root: PathBuf::from("/ws"),
        };
        let obs = Arc::new(Collect::default());
        let (_h, join) = start(ports, req, obs);
        let summary = join.await.unwrap();
        assert_eq!(summary.status, RunStatus::Passed);
        driver
            .calls()
            .into_iter()
            .find(|c| c.starts_with("type_text "))
            .unwrap()
    };

    let first = run_once().await;
    let second = run_once().await;
    assert_eq!(first, second);
    assert!(first.contains("1700000000|2023-11-14T22:13:20.500Z|"));
    assert!(first.contains("@example.test"));
}

#[tokio::test]
async fn csv_data_driven_executes_three_rows_and_masks_env_secrets() {
    let ws_id = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap();
    let rows = parse_csv("label,user\nAdmin,alice\nCashier,bob\nGuest,carol\n").unwrap();
    assert_eq!(rows.len(), 3);
    let json_rows = parse_json_rows(r#"[{"label":"J1","user":"dave"}]"#).unwrap();
    assert_eq!(json_rows.len(), 1);

    let secrets = Arc::new(MemSecrets::default());
    let raw_secret = "EnvSuperSecret!99";
    secrets
        .set(
            &ws_id,
            "staging",
            "env_pass",
            &Secret::new(raw_secret.into()).unwrap(),
        )
        .unwrap();

    let test_id = TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
    let mut test = Test::new(test_id, "csv-test".into());
    test.steps = vec![
        step(
            "s1",
            ActionKind::Type,
            Some("{{user}}"),
            css_target("#user"),
        ),
        step(
            "s2",
            ActionKind::Type,
            Some("{{env_pass}}"),
            css_target("#pass"),
        ),
    ];

    let collect = Arc::new(Collect::default());
    let driver = Arc::new(
        FakeDriver::new()
            .with_element(input_el("#user"))
            .with_element(input_el("#pass")),
    );
    let ports = EnginePorts {
        driver: driver.clone(),
        clock: Arc::new(FixedClock(1_700_000_000_000)),
        tests: Arc::new(NoTests),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets,
    };
    let req = RunRequest {
        run_id: "r-csv".into(),
        test_path: "csv-test".into(),
        test,
        selection: RunSelection::All,
        workspace_id: Some(ws_id),
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::new(),
        env_vars: BTreeMap::new(),
        secret_env: "staging".into(),
        secret_names: BTreeSet::new(),
        env_secret_names: BTreeSet::from(["env_pass".into()]),
        data_rows: rows,
        seed: Some(7),
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 2000,
        workspace_root: PathBuf::from("/ws"),
    };
    let (_h, join) = start(ports, req, collect.clone());
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Passed);

    let events = collect.0.lock().unwrap().clone();
    let row_events: Vec<(Option<u32>, Option<String>)> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::AttemptStarted {
                data_row,
                data_label,
                ..
            } => Some((*data_row, data_label.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        row_events,
        vec![
            (Some(1), Some("Admin".into())),
            (Some(2), Some("Cashier".into())),
            (Some(3), Some("Guest".into())),
        ]
    );
    let dumped = serde_json::to_string(&events).unwrap();
    assert!(
        !dumped.contains(raw_secret),
        "env secret leaked into events"
    );
}
