#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use noj_core::run::{
    PauseReason, RunControl, RunErrorCode, RunEvent, RunSelection, RunStatus, StepStatus,
};
use noj_core::testcase::{ActionKind, Step, Test};
use noj_core::workspace::Profile;
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, NoSecrets, RunObserver, TestId, TestLoadError,
    TestSource, DEFAULT_SECRET_ENV,
};
use noj_driver::fake::FakeDriver;
use noj_driver::launch::launch_args;
use noj_engine::{start, EnginePorts, RunRequest};
use tokio::sync::mpsc;

struct NoTests;
impl TestSource for NoTests {
    fn load(&self, _: &str) -> Result<Test, TestLoadError> {
        Err(TestLoadError::NotFound)
    }
}
struct NoEl;
impl ElementSource for NoEl {
    fn locators(&self, _: &str) -> Option<Vec<noj_core::testcase::Locator>> {
        None
    }
}
struct NoFs;
impl FileSystem for NoFs {
    fn read(&self, _: &Path) -> Result<Vec<u8>, std::io::Error> {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "not found",
        ))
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

struct ChanObs(mpsc::UnboundedSender<RunEvent>);
impl RunObserver for ChanObs {
    fn on_event(&self, e: RunEvent) {
        let _ = self.0.send(e);
    }
}

fn pause_test(prompt: Option<&str>) -> Test {
    let mut t = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "Captcha pause".into(),
    );
    t.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Pause,
        target: None,
        value: prompt.map(str::to_owned),
        options: None,
        enabled: true,
        extra: Default::default(),
    }];
    t
}

fn make_req(test: Test, interactive: bool) -> RunRequest {
    RunRequest {
        run_id: "r-pause".into(),
        test_path: "tests/pause.yml".into(),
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
        interactive,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 2000,
        workspace_root: PathBuf::from("/ws"),
    }
}

fn make_ports() -> EnginePorts {
    EnginePorts {
        driver: Arc::new(FakeDriver::new()),
        clock: Arc::new(FixedClock),
        tests: Arc::new(NoTests),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets: Arc::new(NoSecrets),
    }
}

#[tokio::test]
async fn interactive_pause_emits_manual_step_and_resumes() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (handle, join) = start(
        make_ports(),
        make_req(pause_test(Some("Solve captcha now")), true),
        Arc::new(ChanObs(tx)),
    );

    let mut saw_manual_pause = false;
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("timed out waiting for pause event")
    {
        if let RunEvent::Paused {
            next_seq,
            reason,
            prompt,
        } = ev
        {
            assert_eq!(next_seq, 1);
            assert_eq!(reason, PauseReason::ManualStep);
            assert_eq!(prompt.as_deref(), Some("Solve captcha now"));
            saw_manual_pause = true;
            handle.control(RunControl::Resume);
            break;
        }
    }
    assert!(saw_manual_pause);

    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Passed);

    let mut step_passed = false;
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            if result.step_id == "s1" && result.status == StepStatus::Passed {
                step_passed = true;
            }
        }
    }
    assert!(step_passed);
}

#[tokio::test]
async fn headless_pause_fails_immediately_without_hanging() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (_handle, join) = start(
        make_ports(),
        make_req(pause_test(Some("Solve captcha")), false),
        Arc::new(ChanObs(tx)),
    );
    let summary = tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("headless pause must not hang")
        .unwrap();
    assert_eq!(summary.status, RunStatus::Failed);
    let mut step_err = None;
    while let Ok(ev) = rx.try_recv() {
        if let RunEvent::StepFinished { result } = ev {
            if result.step_id == "s1" {
                step_err = result.error;
            }
        }
    }
    let err = step_err.expect("expected step error");
    assert_eq!(err.code, RunErrorCode::UnsupportedAction);
    assert!(err.message.contains("headless CLI"));
}

#[test]
fn softphone_permissions_inject_fake_media_stream_flags() {
    let mut profile = Profile {
        browser: Some("chrome".into()),
        ..Profile::default()
    };
    profile
        .permissions
        .insert("microphone".into(), "allow".into());
    let args = launch_args(&profile, Path::new("/tmp/noj-prof"));
    assert!(args.iter().any(|a| a == "--use-fake-ui-for-media-stream"));
    assert!(args
        .iter()
        .any(|a| a == "--use-fake-device-for-media-stream"));
    assert!(!args.iter().any(|a| a == "--deny-permission-prompts"));

    let mut deny_only = Profile::default();
    deny_only
        .permissions
        .insert("notifications".into(), "deny".into());
    let deny_args = launch_args(&deny_only, Path::new("/tmp/noj-prof"));
    assert!(deny_args.iter().any(|a| a == "--deny-permission-prompts"));
    assert!(!deny_args
        .iter()
        .any(|a| a == "--use-fake-ui-for-media-stream"));
}
