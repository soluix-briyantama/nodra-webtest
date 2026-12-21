//! Wave 2 (E06) behavior tests: locator ranking, test_locator masking, try_step & replace_and_resume.
#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use noj_core::run::{PauseReason, RunEvent, RunSelection, RunStatus, StepStatus};
use noj_core::testcase::{ActionKind, Locator, Step, Target, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, NoSecrets, RunObserver, Secret, TestId,
    TestLoadError, TestSource, DEFAULT_SECRET_ENV, SECRET_MASK,
};
use noj_driver::fake::{FakeDriver, FakeElement};
use noj_engine::{start, test_locator, EnginePorts, Masker, RunRequest};
use tokio::sync::mpsc;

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

#[tokio::test(start_paused = true)]
async fn test_locator_returns_count_and_masks_samples() {
    let secret = Secret::new("TopSecret99".into()).unwrap();
    let masker = Masker::new();
    masker.register(&secret);

    let loc = Locator::css(".row");
    let driver = FakeDriver::new()
        .with_element(FakeElement {
            id: "e1".into(),
            matches: vec![loc.clone()],
            text: "token TopSecret99".into(),
            ..Default::default()
        })
        .with_element(FakeElement {
            id: "e2".into(),
            matches: vec![loc.clone()],
            text: "safe row".into(),
            ..Default::default()
        });

    let res = test_locator(&driver, &masker, &loc, Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(res.count, 2);
    assert_eq!(res.samples[0], format!("token {SECRET_MASK}"));
    assert_eq!(res.samples[1], "safe row");
}

#[tokio::test(start_paused = true)]
async fn pause_on_failure_allows_try_step_and_replace_and_resume() {
    let good_loc = Locator::role("button", Some("Submit".into()), true);
    let bad_loc = Locator::css("#missing");
    let driver = Arc::new(FakeDriver::new().with_element(FakeElement {
        id: "btn".into(),
        matches: vec![good_loc.clone()],
        text: "Submit".into(),
        ..Default::default()
    }));

    let mut test = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "recover".into(),
    );
    test.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Click,
        target: Some(Target {
            element: None,
            locators: Some(vec![bad_loc]),
            extra: Default::default(),
        }),
        value: None,
        options: None,
        enabled: true,
        extra: Default::default(),
    }];

    struct ChanObs(mpsc::UnboundedSender<RunEvent>, Arc<Mutex<Vec<RunEvent>>>);
    impl RunObserver for ChanObs {
        fn on_event(&self, e: RunEvent) {
            self.1.lock().unwrap().push(e.clone());
            let _ = self.0.send(e);
        }
    }

    let (tx, mut rx) = mpsc::unbounded_channel();
    let all = Arc::new(Mutex::new(Vec::new()));
    let obs = Arc::new(ChanObs(tx, all.clone()));

    let ports = EnginePorts {
        driver: driver.clone(),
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
        pause_on_failure: true,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 200,
        workspace_root: "/ws".into(),
    };

    let (handle, join) = start(ports, req, obs);

    // Wait for Paused { reason: Failure }
    while let Some(ev) = rx.recv().await {
        if matches!(
            ev,
            RunEvent::Paused {
                reason: PauseReason::Failure,
                ..
            }
        ) {
            break;
        }
    }

    let fixed = Step {
        id: "s1".into(),
        action: ActionKind::Click,
        target: Some(Target {
            element: None,
            locators: Some(vec![good_loc]),
            extra: Default::default(),
        }),
        value: None,
        options: None,
        enabled: true,
        extra: Default::default(),
    };

    // First try the fixed step without advancing the run
    handle.try_step(fixed.clone());
    while let Some(ev) = rx.recv().await {
        if let RunEvent::TryStepFinished { result } = ev {
            assert_eq!(result.status, StepStatus::Passed);
            break;
        }
    }

    // Now replace and resume to complete the run as Passed
    handle.replace_and_resume(fixed);
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Passed);
}
