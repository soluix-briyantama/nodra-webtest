//! R18.3-R18.6 against `fixtures/site` in real headless Chrome/Edge, plus the 20-run stability gate.
//! ponytail: shared L3 support via #[path]; extract a test-support crate if a third user appears.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../noj-driver/tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use noj_core::run::{DriverError, RunEvent, RunSelection, RunStatus, StepStatus};
use noj_core::testcase::{Locator, Test};
use noj_core::{
    Clock, ElementSource, HostResources, ResourceProbe, RunObserver, TestLoadError, TestSource,
};
use noj_driver::port::{BrowserDriver, CallCtx};
use noj_engine::scheduler::{run_suite, DriverFactory, SuitePorts, SuiteRequest};
use noj_engine::RunRequest;
use serde_json::{json, Value};
use support::{Env, RealFs};
use tokio_util::sync::CancellationToken;

const TEST_ID: &str = "01JF3QA1B2C3D4E5F6G7H8J9KM";
const UPLOAD: &str = "hello nodra\n";
const CSV: &str = "id,status\n1,ok\n2,ok\n";

/// A list in its own scroll box that appends rows only as the user nears the end.
const LAZY: &str = r#"<div id="box" style="height:200px;overflow:auto"></div><script>
const box = document.getElementById('box');
let n = 0;
const more = () => { for (let i = 0; i < 20; i++) box.insertAdjacentHTML('beforeend', `<div id="item-${++n}" style="height:30px">item ${n}</div>`); };
more();
box.addEventListener('scroll', () => {
  if (n < 200 && box.scrollTop + box.clientHeight >= box.scrollHeight - 5) setTimeout(more, 100);
});
</script>"#;

const SUITE: &[&str] = &[
    "grid-virtual-scroll",
    "grid-wait-rows",
    "date-pickers",
    "date-rmdp",
    "date-native",
    "overlay-select",
    "overlay-select-animation",
    "overlay-dialog-animation",
    "overlay-menu-animation",
    "upload-native",
    "upload-dropzone",
    "download",
];

fn css(selector: &str) -> Value {
    json!({"locators": [{"kind": "css", "value": selector}]})
}

fn nav(env: &Env, page: &str) -> Value {
    json!({"action": "navigate", "value": env.a(page)})
}

fn click(selector: &str) -> Value {
    json!({"action": "click", "target": css(selector)})
}

fn check(check: &str, selector: &str, value: &str) -> Value {
    json!({"action": "assert", "target": css(selector), "value": value, "options": {"check": check}})
}

fn no_early_clicks() -> Value {
    json!({"action": "assert", "target": css("body"), "value": "0",
        "options": {"check": "attributeEquals", "attribute": "data-early-clicks"}})
}

fn grid(options: Value) -> Value {
    let mut options = options;
    options["adapter"] = json!("ag-grid");
    json!({"action": "widget", "target": css(".ag-root-wrapper"), "options": options})
}

fn set_date(adapter: &str, selector: &str, iso: &str) -> Value {
    json!({"action": "widget", "target": css(selector), "value": iso,
        "options": {"adapter": adapter, "op": "setDate"}})
}

fn overlay(op: &str, selector: &str, text: &str) -> Value {
    json!({"action": "widget", "target": css(selector), "value": text,
        "options": {"adapter": "overlay", "op": op}})
}

fn upload(selector: &str) -> Value {
    json!({"action": "uploadFile", "target": css(selector), "value": "doc.txt"})
}

fn steps(env: &Env, name: &str) -> Vec<Value> {
    match name {
        // R18.3: row 80 is not in the DOM until the viewport scrolls to it.
        "grid-virtual-scroll" => vec![
            nav(env, "/grid.html"),
            check("notExists", ".ag-row[row-index='79']", ""),
            grid(
                json!({"op": "readCell", "column": "code", "rowText": "INC-080",
                "targetColumn": "dealer", "storeAs": "dealer"}),
            ),
            json!({"action": "type", "target": css("#echo"), "value": "{{dealer}}"}),
            check("valueEquals", "#echo", "Dealer 80"),
            grid(
                json!({"op": "clickCell", "column": "code", "rowText": "INC-090",
                "targetColumn": "action"}),
            ),
            check("textEquals", "#clicked", "Opened INC-090"),
            // A checkbox column has no text; variables in widget options are resolved.
            grid(
                json!({"op": "readCell", "column": "code", "rowText": "INC-090",
                "targetColumn": "active", "storeAs": "active"}),
            ),
            json!({"action": "clear", "target": css("#echo")}),
            json!({"action": "type", "target": css("#echo"), "value": "{{active}}"}),
            check("valueEquals", "#echo", "false"),
            grid(json!({"op": "findRow", "column": "dealer", "rowText": "{{dealer}}"})),
        ],
        // R18.3: readCell right after waitRows only works if waitRows really waited.
        "grid-wait-rows" => vec![
            nav(env, "/grid.html?delay=1500"),
            grid(json!({"op": "waitRows"})),
            grid(
                json!({"op": "readCell", "column": "code", "rowText": "INC-001",
                "targetColumn": "dealer", "storeAs": "dealer"}),
            ),
            json!({"action": "type", "target": css("#echo"), "value": "{{dealer}}"}),
            check("valueEquals", "#echo", "Dealer 1"),
        ],
        // R18.4
        "date-pickers" => vec![
            nav(env, "/datepicker-material.html"),
            set_date("mat-datepicker", "#mat-date", "2027-03-15"),
            check("valueEquals", "#mat-date", "2027-03-15"),
            json!({"action": "assert", "target": css(".mat-calendar"), "value": "3",
                "options": {"check": "attributeEquals", "attribute": "data-month"}}),
            check("hidden", ".mat-datepicker-content", ""),
            nav(env, "/datepicker-others.html"),
            set_date("primeng-calendar", "#prime-date", "2027-04-20"),
            check("valueEquals", "#prime-date", "2027-04-20"),
        ],
        // What the BCAF apps use: the browser's own date input.
        "date-native" => vec![
            nav(env, "/native-date.html"),
            json!({"action": "type", "target": css("#d"), "value": "2026-12-22"}),
            check("valueEquals", "#d", "2026-12-22"),
        ],
        // The real library the CRM Portal ships: icon trigger, no input.
        "date-rmdp" => vec![
            nav(env, "/datepicker-rmdp.html"),
            set_date("multi-date-picker", "#day .rmdp-container", "2027-05-25"),
            check("textEquals", "#day output", "2027-05-25"),
            set_date("multi-date-picker", "#day .rmdp-container", "2025-01-03"),
            check("textEquals", "#day output", "2025-01-03"),
            set_date("multi-date-picker", "#month .rmdp-container", "2028-03-01"),
            check("textEquals", "#month output", "2028-03-01"),
            set_date("multi-date-picker", "#year .rmdp-container", "2041-01-01"),
            check("textContains", "#year output", "2041-"),
        ],
        // R18.4/R18.5: option list rendered in a portal.
        "overlay-select" => vec![
            nav(env, "/overlay-dialog.html"),
            overlay("selectPortalOption", "#branch-trigger", "Bandung"),
            check("textEquals", "#selected-branch", "Bandung"),
            check("notExists", "[role='listbox']", ""),
        ],
        // R18.5: animation wait, one test per overlay kind.
        "overlay-select-animation" => vec![
            nav(env, "/overlay-dialog.html"),
            overlay("selectPortalOption", "#branch-trigger", "Surabaya"),
            check("textEquals", "#selected-branch", "Surabaya"),
            no_early_clicks(),
        ],
        "overlay-dialog-animation" => vec![
            nav(env, "/overlay-dialog.html"),
            click("#open-dialog"),
            overlay("targetOverlay", "[role='dialog']", "Confirm"),
            check(
                "textEquals",
                "#portal-root [role='status']",
                "Submission confirmed",
            ),
            no_early_clicks(),
        ],
        "overlay-menu-animation" => vec![
            nav(env, "/overlay-dialog.html"),
            click("#open-menu"),
            click("[role='menuitem']"),
            check("textEquals", "#menu-result", "Exported"),
            no_early_clicks(),
        ],
        // R18.6
        "upload-native" => vec![
            nav(env, "/files.html"),
            upload("#file-upload"),
            check(
                "textEquals",
                "#upload-status",
                "Uploaded: doc.txt (12 bytes)",
            ),
        ],
        "upload-dropzone" => vec![
            nav(env, "/files.html"),
            upload("#dropzone input"),
            check(
                "textContains",
                "#dropzone-status",
                "Dropped: doc.txt: hello nodra",
            ),
        ],
        "download" => vec![
            nav(env, "/files.html"),
            click("#download-btn"),
            json!({"action": "assert", "options": {"check": "download",
                "filenameContains": "report.csv", "minBytes": CSV.len()}}),
        ],
        "lazy-scroll" => vec![
            nav(env, "/lazy.html"),
            json!({"action": "scrollTo", "timeoutMs": 20000,
                "target": css("#item-150")}),
            check("textContains", "#item-150", "item 150"),
        ],
        other => panic!("unknown test {other}"),
    }
}

struct SysClock;
impl Clock for SysClock {
    fn now_utc_millis(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
    }
}

struct MapTests(BTreeMap<String, Test>);
impl TestSource for MapTests {
    fn load(&self, path: &str) -> Result<Test, TestLoadError> {
        self.0.get(path).cloned().ok_or(TestLoadError::NotFound)
    }
}

struct NoElements;
impl ElementSource for NoElements {
    fn locators(&self, _: &str) -> Option<Vec<Locator>> {
        None
    }
}

struct OneWorker;
impl ResourceProbe for OneWorker {
    fn probe(&self) -> HostResources {
        HostResources {
            cpu_cores: 2,
            available_ram_mb: 4096,
        }
    }
}

/// Keeps the steps that did not pass, for the failure message.
#[derive(Default)]
struct Failures(Mutex<Vec<String>>);
impl RunObserver for Failures {
    fn on_event(&self, e: RunEvent) {
        if let RunEvent::StepFinished { result } = e {
            if result.status != StepStatus::Passed {
                self.0.lock().unwrap().push(format!("{result:?}"));
            }
        }
    }
}

/// One tab per test in the shared browser; the tabs are closed after each suite run.
struct CdpFactory {
    env: Env,
    open: Mutex<Vec<Arc<dyn BrowserDriver>>>,
}

#[async_trait]
impl DriverFactory for CdpFactory {
    async fn create(&self) -> Result<Arc<dyn BrowserDriver>, DriverError> {
        let driver: Arc<dyn BrowserDriver> = Arc::new(self.env.driver().await);
        self.open.lock().unwrap().push(driver.clone());
        Ok(driver)
    }
}

/// Runs `names` as one suite; `Err` carries the failed steps.
async fn run(env: &Env, names: &[&str], run_id: &str) -> Result<(), String> {
    let ws = tempfile::tempdir().expect("workspace");
    std::fs::write(ws.path().join("doc.txt"), UPLOAD).expect("upload file");
    let tests = names
        .iter()
        .map(|name| {
            let mut steps = steps(env, name);
            for (i, step) in steps.iter_mut().enumerate() {
                step["id"] = json!(format!("s{}", i + 1));
            }
            let test: Test = serde_json::from_value(
                json!({"schemaVersion": 1, "id": TEST_ID, "name": name, "steps": steps}),
            )
            .expect("test json");
            ((*name).to_owned(), test)
        })
        .collect::<BTreeMap<_, _>>();
    let base_request = RunRequest {
        run_id: run_id.into(),
        test_path: String::new(),
        test: tests[names[0]].clone(),
        selection: RunSelection::All,
        workspace_id: None,
        cli_overrides: Default::default(),
        workspace_vars: Default::default(),
        env_vars: Default::default(),
        secret_env: noj_core::DEFAULT_SECRET_ENV.into(),
        secret_names: Default::default(),
        env_secret_names: Default::default(),
        data_rows: Vec::new(),
        seed: Some(1),
        locator_order: vec![],
        interactive: true,
        allow_scripts: false,
        pause_on_failure: false,
        video_mode: noj_core::VideoMode::Off,
        screenshot_mode: noj_core::ScreenshotMode::OnFailure,
        // Navigation on a cold CI runner can take longer than 5 s.
        default_timeout_ms: 30_000,
        workspace_root: ws.path().to_path_buf(),
    };
    let ports = SuitePorts {
        test_observer: None,
        clock: Arc::new(SysClock),
        tests: Arc::new(MapTests(tests)),
        elements: Arc::new(NoElements),
        fs: Arc::new(RealFs),
        secrets: Arc::new(noj_core::NoSecrets),
        resource_probe: Arc::new(OneWorker),
    };
    let factory = Arc::new(CdpFactory {
        env: env.clone(),
        open: Mutex::default(),
    });
    let failures = Arc::new(Failures::default());
    let summary = run_suite(
        factory.clone(),
        ports,
        SuiteRequest {
            run_id: run_id.into(),
            suite_name: "r18".into(),
            test_paths: names.iter().map(|n| (*n).to_owned()).collect(),
            setup: None,
            teardown: None,
            requested_workers: Some(1),
            fail_fast: false,
            retries: 0,
            login_rate_limit: None,
            base_request,
        },
        failures.clone(),
        CancellationToken::new(),
    )
    .await;

    let open = std::mem::take(&mut *factory.open.lock().unwrap());
    for driver in open {
        let cx = CallCtx {
            deadline: Duration::from_secs(5),
            cancel: CancellationToken::new(),
        };
        let _ = driver.close(&cx).await;
    }

    if summary.status != RunStatus::Passed {
        let failed = failures.0.lock().unwrap().join("\n");
        return Err(format!("{:#?}\n{failed}", summary.outcomes));
    }
    Ok(())
}

/// Serves `fixtures/site` from disk and runs `f` once per installed browser.
fn with_fixtures<F, Fut>(limit: Duration, f: F)
where
    F: Fn(Env) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/site");
    let pages: Vec<(String, String)> = [
        "grid.html",
        "datepicker-material.html",
        "datepicker-others.html",
        "datepicker-rmdp.html",
        "vendor/react.production.min.js",
        "vendor/react-dom.production.min.js",
        "vendor/react-date-object.js",
        "vendor/react-element-popper.min.js",
        "vendor/react-multi-date-picker.min.js",
        "vendor/react-multi-date-picker-icon.min.js",
        "overlay-dialog.html",
        "files.html",
    ]
    .iter()
    .map(|file| {
        let body = std::fs::read_to_string(dir.join(file)).expect("fixture");
        (format!("/{file}"), body)
    })
    .chain([
        ("/lazy.html".to_owned(), LAZY.to_owned()),
        (
            "/native-date.html".to_owned(),
            r#"<input type="date" id="d">"#.to_owned(),
        ),
    ])
    .collect();
    let pages: Vec<(&str, &str)> = pages
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_str()))
        .collect();
    support::each_browser_within(limit, &pages, f);
}

fn single(name: &str) {
    with_fixtures(Duration::from_secs(120), |env| async move {
        if let Err(e) = run(&env, &[name], "r18").await {
            panic!("{}: {name}: {e}", env.browser.name);
        }
    });
}

#[test]
fn r18_3_grid_reads_and_clicks_a_row_behind_virtual_scroll() {
    single("grid-virtual-scroll");
}

#[test]
fn r18_3_grid_wait_rows_waits_for_late_rows() {
    single("grid-wait-rows");
}

#[test]
fn r18_4_set_date_on_all_three_pickers() {
    single("date-pickers");
}

#[test]
fn r18_4_set_date_drives_the_real_react_multi_date_picker() {
    single("date-rmdp");
}

#[test]
fn type_fills_a_native_date_input() {
    single("date-native");
}

#[test]
fn r18_5_portal_option_is_selected() {
    single("overlay-select");
}

#[test]
fn r18_5_portal_option_waits_for_animation() {
    single("overlay-select-animation");
}

#[test]
fn r18_5_dialog_waits_for_animation() {
    single("overlay-dialog-animation");
}

#[test]
fn r18_5_menu_waits_for_animation() {
    single("overlay-menu-animation");
}

#[test]
fn r18_6_upload_through_native_input() {
    single("upload-native");
}

#[test]
fn r18_6_upload_through_dropzone() {
    single("upload-dropzone");
}

#[test]
fn scroll_to_reaches_a_lazy_loaded_item() {
    single("lazy-scroll");
}

#[test]
fn r18_6_download_name_and_content() {
    single("download");
}

/// R18.12: at least 19 of 20 consecutive runs of the whole fixture suite pass. First browser only.
#[test]
#[ignore = "takes several minutes: cargo test -p noj-engine --test r18_fixtures_e2e -- --ignored"]
fn r18_12_fixture_suite_passes_95_percent_of_twenty_runs() {
    let first = support::browsers().first().map(|b| b.name.clone());
    with_fixtures(Duration::from_secs(1500), |env| {
        let skip = first.as_deref() != Some(env.browser.name.as_str());
        async move {
            if skip {
                return;
            }
            let mut failures = Vec::new();
            for i in 1..=20 {
                if let Err(e) = run(&env, SUITE, &format!("stability-{i}")).await {
                    failures.push(format!("run {i}: {e}"));
                    // Two failures already put the gate below 95%.
                    assert!(
                        failures.len() < 2,
                        "stability gate failed:\n{}",
                        failures.join("\n")
                    );
                }
            }
        }
    });
}
