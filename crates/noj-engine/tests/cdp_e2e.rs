//! L3: a 6-step test through `noj_engine::start` with the real `CdpDriver`.
//! ponytail: shared L3 support via #[path]; extract a test-support crate if a third user appears.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../noj-driver/tests/support/mod.rs"]
mod support;

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

use noj_core::run::{RunEvent, RunSelection, RunStatus, StepStatus};
use noj_core::testcase::Test;
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, RunObserver, TestLoadError, TestSource,
};
use noj_engine::{start, EnginePorts, RunRequest};
use serde_json::json;

struct SysClock;
impl Clock for SysClock {
    fn now_utc_millis(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
    }
}

struct StdFs;
impl FileSystem for StdFs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(p)
    }
    fn create_new_synced(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        std::fs::write(p, b)
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        std::fs::rename(a, b)
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        std::fs::remove_file(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        std::fs::create_dir_all(p)
    }
    fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntryInfo>> {
        std::fs::read_dir(p)?
            .map(|e| {
                let e = e?;
                Ok(DirEntryInfo {
                    name: e.file_name().to_string_lossy().into_owned(),
                    is_dir: e.path().is_dir(),
                })
            })
            .collect()
    }
    fn is_file(&self, p: &Path) -> bool {
        p.is_file()
    }
    fn is_dir(&self, p: &Path) -> bool {
        p.is_dir()
    }
}

struct NoTests;
impl TestSource for NoTests {
    fn load(&self, _: &str) -> Result<Test, TestLoadError> {
        Err(TestLoadError::NotFound)
    }
}
struct NoElements;
impl ElementSource for NoElements {
    fn locators(&self, _: &str) -> Option<Vec<noj_core::testcase::Locator>> {
        None
    }
}

#[derive(Default)]
struct Collect(Mutex<Vec<RunEvent>>);
impl RunObserver for Collect {
    fn on_event(&self, e: RunEvent) {
        self.0.lock().unwrap().push(e);
    }
}

const PAGES: &[(&str, &str)] = &[(
    "/form",
    r#"<title>form</title><body><input id="name" data-testid="name">
<button id="go" onclick="document.getElementById('out').textContent='Hello '+document.getElementById('name').value">Go</button>
<div id="out"></div>"#,
)];

#[test]
fn engine_runs_a_test_through_cdp() {
    support::each_browser(PAGES, |env| async move {
        let driver = env.driver().await;
        let sel = |s: &str| json!({"locators": [{"kind": "css", "value": s}]});
        let test: Test = serde_json::from_value(json!({
            "schemaVersion": 1,
            "id": "01JF3QA1B2C3D4E5F6G7H8J9KM",
            "name": "e2e",
            "steps": [
                {"id": "s1", "action": "navigate", "value": env.a("/form")},
                {"id": "s2", "action": "type", "target": sel("#name"), "value": "Ada"},
                {"id": "s3", "action": "click", "target": sel("#go")},
                {"id": "s4", "action": "assert", "target": sel("#out"), "value": "Hello Ada", "options": {"check": "textEquals"}},
                {"id": "s5", "action": "storeValue", "target": sel("#out"), "value": "greeting"},
                {"id": "s6", "action": "screenshot"}
            ]
        }))
        .expect("test json");
        let ports = EnginePorts {
            driver: Arc::new(driver),
            clock: Arc::new(SysClock),
            tests: Arc::new(NoTests),
            elements: Arc::new(NoElements),
            fs: Arc::new(StdFs),
            secrets: Arc::new(noj_core::NoSecrets),
        };
        let req = RunRequest {
            run_id: "run-e2e".into(),
            test_path: "e2e".into(),
            test,
            selection: RunSelection::All,
            workspace_id: None,
            cli_overrides: Default::default(),
            workspace_vars: Default::default(),
            env_vars: Default::default(),
            secret_env: noj_core::DEFAULT_SECRET_ENV.into(),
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
            default_timeout_ms: 10_000,
            workspace_root: std::env::temp_dir(),
        };
        let obs = Arc::new(Collect::default());
        let (_h, join) = start(ports, req, obs.clone());
        let summary = join.await.expect("run task");
        let events = obs.0.lock().unwrap().clone();
        assert_eq!(
            summary.status,
            RunStatus::Passed,
            "{summary:?}\n{events:#?}"
        );
        let results: Vec<_> = events
            .iter()
            .filter_map(|e| {
                if let RunEvent::StepFinished { result } = e {
                    Some(result)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(results.len(), 6, "{results:#?}");
        assert!(
            results.iter().all(|r| r.status == StepStatus::Passed),
            "{results:#?}"
        );
        let shot = results[5]
            .evidence
            .as_ref()
            .and_then(|e| e.screenshot_png_base64.as_ref());
        assert!(
            shot.is_some_and(|s| s.starts_with("iVBORw0KGgo")),
            "screenshot evidence missing"
        );
    });
}
