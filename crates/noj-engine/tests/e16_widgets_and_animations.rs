//! Wave 4 (E16) widget adapter & animation settling behavior tests.
#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use noj_core::run::{RunErrorCode, RunEvent, RunSelection, RunStatus};
use noj_core::testcase::{ActionKind, Locator, Step, Target, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, NoSecrets, RunObserver, TestId, TestLoadError,
    TestSource, DEFAULT_SECRET_ENV,
};
use noj_driver::fake::{FakeDriver, FakeElement};
use noj_engine::{start, EnginePorts, RunRequest};

struct Clk;
impl Clock for Clk {
    fn now_utc_millis(&self) -> i64 {
        1_700_000_000_000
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
    fn read(&self, _: &Path) -> io::Result<Vec<u8>> {
        Err(io::Error::new(io::ErrorKind::NotFound, "no"))
    }
    fn create_new_synced(&self, _: &Path, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn remove_file(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn create_dir_all(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn read_dir(&self, _: &Path) -> io::Result<Vec<DirEntryInfo>> {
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
struct Obs(Mutex<Vec<RunEvent>>);
impl RunObserver for Obs {
    fn on_event(&self, e: RunEvent) {
        self.0.lock().unwrap().push(e);
    }
}

async fn run_steps(
    driver: Arc<FakeDriver>,
    steps: Vec<Step>,
    timeout_ms: u32,
) -> (RunStatus, Vec<RunEvent>) {
    let mut test = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "e16".into(),
    );
    test.steps = steps;
    let obs = Arc::new(Obs::default());
    let ports = EnginePorts {
        driver,
        clock: Arc::new(Clk),
        tests: Arc::new(NoTests),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets: Arc::new(NoSecrets),
    };
    let req = RunRequest {
        run_id: "r1".into(),
        test_path: "t".into(),
        test,
        selection: RunSelection::All,
        workspace_id: None,
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::new(),
        env_vars: BTreeMap::new(),
        secret_env: DEFAULT_SECRET_ENV.into(),
        secret_names: Default::default(),
        env_secret_names: Default::default(),
        data_rows: Vec::new(),
        seed: None,
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: timeout_ms,
        workspace_root: "/ws".into(),
    };
    let (_h, join) = start(ports, req, obs.clone());
    let summary = join.await.unwrap();
    let events = obs.0.lock().unwrap().clone();
    (summary.status, events)
}

fn target(sel: &str) -> Option<Target> {
    Some(Target {
        element: None,
        locators: Some(vec![Locator::css(sel)]),
        extra: Default::default(),
    })
}

#[tokio::test(start_paused = true)]
async fn executes_ag_grid_datepicker_and_overlay_widgets() {
    let driver = Arc::new(
        FakeDriver::new()
            .with_element(FakeElement {
                id: "grid".into(),
                matches: vec![Locator::css(".ag-root-wrapper")],
                text: "INC-042".into(),
                ..Default::default()
            })
            .with_element(FakeElement {
                id: "dp".into(),
                matches: vec![Locator::css("#mat-date")],
                ..Default::default()
            })
            .with_element(FakeElement {
                id: "ov".into(),
                matches: vec![Locator::css("#branch-trigger")],
                text: "Bandung".into(),
                ..Default::default()
            }),
    );

    let steps = vec![
        Step {
            id: "s1".into(),
            action: ActionKind::Widget,
            target: target(".ag-root-wrapper"),
            value: Some("INC-042".into()),
            options: Some(
                serde_json::json!({"adapter": "ag-grid", "op": "readCell", "column": "code", "storeAs": "picked_code"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            enabled: true,
            extra: Default::default(),
        },
        Step {
            id: "s2".into(),
            action: ActionKind::Widget,
            target: target("#mat-date"),
            value: Some("2026-12-20".into()),
            options: Some(
                serde_json::json!({"adapter": "mat-datepicker", "op": "setDate"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            enabled: true,
            extra: Default::default(),
        },
        Step {
            id: "s3".into(),
            action: ActionKind::Widget,
            target: target("#branch-trigger"),
            value: Some("Bandung".into()),
            options: Some(
                serde_json::json!({"adapter": "overlay", "op": "selectPortalOption"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            enabled: true,
            extra: Default::default(),
        },
    ];

    let (status, _) = run_steps(driver, steps, 2000).await;
    assert_eq!(status, RunStatus::Passed);
}

#[tokio::test(start_paused = true)]
async fn unknown_widget_adapter_fails_with_unsupported_action() {
    let driver = Arc::new(FakeDriver::new().with_element(FakeElement {
        id: "w".into(),
        matches: vec![Locator::css("#w")],
        ..Default::default()
    }));
    let steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Widget,
        target: target("#w"),
        value: None,
        options: Some(
            serde_json::json!({"adapter": "custom-unknown", "op": "doThing"})
                .as_object()
                .unwrap()
                .clone(),
        ),
        enabled: true,
        extra: Default::default(),
    }];
    let (status, events) = run_steps(driver, steps, 1000).await;
    assert_eq!(status, RunStatus::Failed);
    let err = events
        .iter()
        .find_map(|e| match e {
            RunEvent::StepFinished { result } => result.error.as_ref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(err.code, RunErrorCode::UnsupportedAction);
    assert!(err.message.contains("custom-unknown"));
}

#[tokio::test(start_paused = true)]
async fn waits_for_animation_to_settle_or_fails_not_actionable() {
    // 1) Settles before deadline -> passes
    let ok_driver = Arc::new(FakeDriver::new().with_element(FakeElement {
        id: "b1".into(),
        matches: vec![Locator::css("#anim")],
        animating_until: Duration::from_millis(150),
        ..Default::default()
    }));
    let click_step = Step {
        id: "s1".into(),
        action: ActionKind::Click,
        target: target("#anim"),
        value: None,
        options: None,
        enabled: true,
        extra: Default::default(),
    };
    let (status, _) = run_steps(ok_driver, vec![click_step.clone()], 500).await;
    assert_eq!(status, RunStatus::Passed);

    // 2) Animates past deadline -> fails with NotActionable
    let stuck_driver = Arc::new(FakeDriver::new().with_element(FakeElement {
        id: "b2".into(),
        matches: vec![Locator::css("#anim")],
        animating_until: Duration::from_secs(10),
        ..Default::default()
    }));
    let (status, events) = run_steps(stuck_driver, vec![click_step], 200).await;
    assert_eq!(status, RunStatus::Failed);
    let err = events
        .iter()
        .find_map(|e| match e {
            RunEvent::StepFinished { result } => result.error.as_ref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(err.code, RunErrorCode::NotActionable);
}
