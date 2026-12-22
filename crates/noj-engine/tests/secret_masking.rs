//! End-to-end engine secret resolution and masking tests (E08-S01, SEC-34..SEC-41).
#![allow(clippy::unwrap_used)]
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use noj_core::run::{NetworkFailure, RunEvent, RunSelection, RunStatus};
use noj_core::testcase::{ActionKind, Locator, Step, Target, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, RunObserver, Secret, SecretError, SecretStore,
    TestId, TestLoadError, TestSource, WorkspaceId, DEFAULT_SECRET_ENV, SECRET_MASK,
};
use noj_driver::fake::{FakeDriver, FakeElement};
use noj_engine::{start, EnginePorts, RunRequest};
use std::time::Duration;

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
struct MapSecrets(Mutex<BTreeMap<String, Secret>>);
impl SecretStore for MapSecrets {
    fn get(&self, _: &WorkspaceId, _: &str, name: &str) -> Result<Option<Secret>, SecretError> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn set(&self, _: &WorkspaceId, _: &str, name: &str, value: &Secret) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(name.into(), value.clone());
        Ok(())
    }
    fn delete(&self, _: &WorkspaceId, _: &str, name: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

#[derive(Default)]
struct Obs(Mutex<Vec<RunEvent>>);
impl RunObserver for Obs {
    fn on_event(&self, e: RunEvent) {
        self.0.lock().unwrap().push(e);
    }
}

fn css(sel: &str) -> Target {
    let mut extra = serde_json::Map::new();
    extra.insert("value".into(), sel.into());
    Target {
        element: None,
        locators: Some(vec![Locator {
            kind: "css".into(),
            extra,
        }]),
        extra: Default::default(),
    }
}

#[tokio::test(start_paused = true)]
async fn masks_secret_across_events_errors_and_evidence() {
    let raw = "S3cr3t!Pass";
    let url_enc = "S3cr3t%21Pass";
    let b64 = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());

    let ws_id = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap();
    let secrets = Arc::new(MapSecrets::default());
    secrets
        .set(
            &ws_id,
            DEFAULT_SECRET_ENV,
            "admin_pass",
            &Secret::new(raw.into()).unwrap(),
        )
        .unwrap();

    let driver = Arc::new(
        FakeDriver::new()
            .with_url(&format!("https://app.test/login?pw={url_enc}"))
            .with_element(FakeElement {
                id: "pw".into(),
                matches: vec![css("#pw").locators.unwrap().pop().unwrap()],
                text: format!("leaked {raw} and {b64}"),
                ..FakeElement::default()
            })
            .console_error_at(
                Duration::from_millis(10),
                &format!("console leaked {raw} and {url_enc}"),
            )
            .network_failure_at(
                Duration::from_millis(10),
                NetworkFailure {
                    url: format!("https://api.test/auth?token={url_enc}"),
                    status: Some(401),
                    reason: format!("bad {b64}"),
                    request_headers: None,
                    response_headers: None,
                },
            ),
    );

    let mut test = Test::new(
        TestId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        "secret-masking".into(),
    );
    test.steps = vec![
        Step {
            id: "s1".into(),
            action: ActionKind::Type,
            target: Some(css("#pw")),
            value: Some("{{admin_pass}}".into()),
            options: None,
            enabled: true,
            extra: Default::default(),
        },
        Step {
            id: "s2".into(),
            action: ActionKind::Assert,
            target: Some(css("#pw")),
            value: Some("{{admin_pass}}".into()),
            options: Some(
                serde_json::json!({"check": "textEquals"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            enabled: true,
            extra: Default::default(),
        },
    ];

    let obs = Arc::new(Obs::default());
    let ports = EnginePorts {
        driver: driver.clone(),
        clock: Arc::new(Clk),
        tests: Arc::new(NoTests),
        elements: Arc::new(NoEl),
        fs: Arc::new(NoFs),
        secrets,
    };
    let req = RunRequest {
        run_id: "r1".into(),
        test_path: "t".into(),
        test,
        selection: RunSelection::All,
        workspace_id: Some(ws_id),
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::new(),
        env_vars: BTreeMap::new(),
        secret_env: DEFAULT_SECRET_ENV.into(),
        secret_names: BTreeSet::from(["admin_pass".into()]),
        env_secret_names: Default::default(),
        data_rows: Vec::new(),
        seed: None,
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        default_timeout_ms: 500,
        workspace_root: "/ws".into(),
    };

    let (_h, join) = start(ports, req, obs.clone());
    let summary = join.await.unwrap();
    assert_eq!(summary.status, RunStatus::Failed);

    let serialized_events = serde_json::to_string(&*obs.0.lock().unwrap()).unwrap();
    let serialized_summary = serde_json::to_string(&summary.error).unwrap();

    for blob in [&serialized_events, &serialized_summary] {
        assert!(!blob.contains(raw), "raw secret leaked: {blob}");
        assert!(!blob.contains(url_enc), "url-encoded secret leaked: {blob}");
        assert!(!blob.contains(&b64), "base64 secret leaked: {blob}");
    }
    assert!(
        serialized_events.contains(SECRET_MASK),
        "expected mask in events: {serialized_events}"
    );
}
