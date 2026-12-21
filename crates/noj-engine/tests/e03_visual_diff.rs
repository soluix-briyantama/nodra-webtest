#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use noj_core::run::{RunErrorCode, RunEvent, RunSelection, RunStatus, StepResult};
use noj_core::testcase::{ActionKind, Step, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, NoSecrets, RunObserver, TestId, TestLoadError,
    TestSource, DEFAULT_SECRET_ENV,
};
use noj_driver::fake::FakeDriver;
use noj_engine::{start, EnginePorts, RunRequest};
use serde_json::json;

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
struct LocalFs;
impl FileSystem for LocalFs {
    fn read(&self, p: &Path) -> Result<Vec<u8>, std::io::Error> {
        std::fs::read(p)
    }
    fn create_new_synced(&self, p: &Path, b: &[u8]) -> Result<(), std::io::Error> {
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, b)
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), std::io::Error> {
        std::fs::rename(from, to)
    }
    fn remove_file(&self, p: &Path) -> Result<(), std::io::Error> {
        std::fs::remove_file(p)
    }
    fn create_dir_all(&self, p: &Path) -> Result<(), std::io::Error> {
        std::fs::create_dir_all(p)
    }
    fn read_dir(&self, _: &Path) -> Result<Vec<DirEntryInfo>, std::io::Error> {
        Ok(vec![])
    }
    fn is_file(&self, p: &Path) -> bool {
        p.is_file()
    }
    fn is_dir(&self, p: &Path) -> bool {
        p.is_dir()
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

fn solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        pixels.extend_from_slice(&rgba);
    }
    noj_core::visual::encode_rgba_png(w, h, &pixels).unwrap()
}

fn visual_test(baseline: &str, threshold: f64) -> Test {
    let mut t = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "Visual diff test".into(),
    );
    let mut opts = serde_json::Map::new();
    opts.insert("check".into(), json!("screenshotMatches"));
    opts.insert("threshold".into(), json!(threshold));
    t.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Assert,
        target: None,
        value: Some(baseline.into()),
        options: Some(opts),
        enabled: true,
        extra: Default::default(),
    }];
    t
}

async fn run_once(ws_root: PathBuf, screenshot_b64: String, test: Test) -> (RunStatus, StepResult) {
    let driver = Arc::new(FakeDriver::new());
    driver.set_screenshot_base64(screenshot_b64);
    let ports = EnginePorts {
        driver,
        clock: Arc::new(FixedClock),
        tests: Arc::new(NoTests),
        elements: Arc::new(NoEl),
        fs: Arc::new(LocalFs),
        secrets: Arc::new(NoSecrets),
    };
    let req = RunRequest {
        run_id: "r-vis".into(),
        test_path: "tests/vis.yml".into(),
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
        default_timeout_ms: 2000,
        workspace_root: ws_root,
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
        .expect("expected StepFinished");
    (summary.status, step)
}

#[tokio::test]
async fn missing_baseline_fails_then_accept_makes_it_pass_and_diff_fails() {
    let dir = tempfile::tempdir().unwrap();
    let img_a_bytes = solid_png(4, 4, [20, 40, 60, 255]);
    let img_b_bytes = solid_png(4, 4, [200, 10, 10, 255]);
    let b64 = &base64::engine::general_purpose::STANDARD;
    let img_a = b64.encode(&img_a_bytes);
    let img_b = b64.encode(&img_b_bytes);

    // 1. Missing baseline fails with visual_diff summary and actual screenshot.
    let (status, step) = run_once(
        dir.path().to_path_buf(),
        img_a.clone(),
        visual_test("hero-banner", 0.5),
    )
    .await;
    assert_eq!(status, RunStatus::Failed);
    assert_eq!(
        step.error.as_ref().unwrap().code,
        RunErrorCode::AssertionFailed
    );
    let ev = step.evidence.expect("expected evidence");
    let vd = ev.visual_diff.expect("expected visual_diff");
    assert_eq!(vd.baseline_name, "hero-banner");
    assert_eq!(vd.diff_percent, 100.0);
    assert!(vd.baseline_png_base64.is_none());
    assert_eq!(ev.screenshot_png_base64.as_deref(), Some(img_a.as_str()));

    // 2. Write baseline -> identical screenshot passes.
    let baselines_dir = dir.path().join("baselines");
    std::fs::create_dir_all(&baselines_dir).unwrap();
    std::fs::write(baselines_dir.join("hero-banner.png"), &img_a_bytes).unwrap();
    let (status2, _step2) = run_once(
        dir.path().to_path_buf(),
        img_a.clone(),
        visual_test("hero-banner", 0.5),
    )
    .await;
    assert_eq!(status2, RunStatus::Passed);

    // 3. Modified screenshot exceeds threshold -> fails with baseline + diff PNGs.
    let (status3, step3) = run_once(
        dir.path().to_path_buf(),
        img_b,
        visual_test("hero-banner", 0.5),
    )
    .await;
    assert_eq!(status3, RunStatus::Failed);
    let vd3 = step3.evidence.unwrap().visual_diff.unwrap();
    assert!((vd3.diff_percent - 100.0).abs() < 1e-6);
    assert!(vd3.baseline_png_base64.is_some());
    assert!(vd3.diff_png_base64.is_some());
}
