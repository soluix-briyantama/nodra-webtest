#![allow(clippy::unwrap_used, clippy::expect_used)]
//! L2 behavior suite: the engine against `FakeDriver` on tokio virtual time.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use noj_core::run::{DriverError, NetworkFailure};
use noj_core::run::{
    PauseReason, RunControl, RunErrorCode as C, RunEvent, RunSelection, RunStatus, StepResult,
    StepStatus,
};
use noj_core::testcase::{ActionKind as A, Locator, Param, Step, Target, Test};
use noj_core::{
    Clock, DirEntryInfo, ElementSource, FileSystem, RunObserver, TestId, TestLoadError, TestSource,
};
use noj_driver::fake::{FakeDriver, FakeEffect, FakeElement};
use noj_driver::port::Capabilities;
use noj_engine::{start, EnginePorts, RunRequest, RunSummary};
use serde_json::{json, Value};
use tokio::time::Instant;

// ---------- local port fakes ----------

struct Clk;
impl Clock for Clk {
    fn now_utc_millis(&self) -> i64 {
        0
    }
}

#[derive(Default)]
struct Tests(BTreeMap<String, Test>);
impl TestSource for Tests {
    fn load(&self, path: &str) -> Result<Test, TestLoadError> {
        self.0.get(path).cloned().ok_or(TestLoadError::NotFound)
    }
}

struct NoEl;
impl ElementSource for NoEl {
    fn locators(&self, _: &str) -> Option<Vec<Locator>> {
        None
    }
}

#[derive(Default)]
struct Files(Vec<PathBuf>);
impl FileSystem for Files {
    fn read(&self, _: &Path) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::NotFound.into())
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
        Ok(Vec::new())
    }
    fn is_file(&self, p: &Path) -> bool {
        self.0.iter().any(|f| f == p)
    }
    fn is_dir(&self, _: &Path) -> bool {
        false
    }
}

#[derive(Default)]
struct Obs(Mutex<Vec<(std::time::Instant, RunEvent)>>);
impl RunObserver for Obs {
    fn on_event(&self, e: RunEvent) {
        self.0.lock().unwrap().push((std::time::Instant::now(), e));
    }
}
impl Obs {
    fn events(&self) -> Vec<RunEvent> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(_, e)| e.clone())
            .collect()
    }
}

// ---------- builders ----------

fn css(v: &str) -> Locator {
    let mut extra = serde_json::Map::new();
    extra.insert("value".into(), v.into());
    Locator {
        kind: "css".into(),
        extra,
    }
}

fn el(id: &str, sel: &str) -> FakeElement {
    FakeElement {
        id: id.into(),
        matches: vec![css(sel)],
        ..FakeElement::default()
    }
}

fn st(id: &str, action: A) -> Step {
    Step {
        id: id.into(),
        action,
        target: None,
        value: None,
        options: None,
        enabled: true,
        extra: serde_json::Map::new(),
    }
}

trait StepExt {
    fn val(self, v: &str) -> Self;
    fn at(self, sel: &str) -> Self;
    fn opt(self, k: &str, v: Value) -> Self;
    fn off(self) -> Self;
}
impl StepExt for Step {
    fn val(mut self, v: &str) -> Self {
        self.value = Some(v.into());
        self
    }
    fn at(mut self, sel: &str) -> Self {
        self.target = Some(Target {
            locators: Some(vec![css(sel)]),
            ..Target::default()
        });
        self
    }
    fn opt(mut self, k: &str, v: Value) -> Self {
        self.options
            .get_or_insert_with(Default::default)
            .insert(k.into(), v);
        self
    }
    fn off(mut self) -> Self {
        self.enabled = false;
        self
    }
}

fn test_of(steps: Vec<Step>) -> Test {
    let mut t = Test::new(
        TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").unwrap(),
        "t".into(),
    );
    t.steps = steps;
    t
}

fn asrt(id: &str, check: &str) -> Step {
    st(id, A::Assert).opt("check", json!(check))
}

#[derive(Default)]
struct Env {
    tests: BTreeMap<String, Test>,
    files: Vec<PathBuf>,
}

struct Rig {
    handle: noj_engine::RunHandle,
    join: tokio::task::JoinHandle<RunSummary>,
    obs: Arc<Obs>,
}

fn launch(env: Env, test: Test, d: &Arc<FakeDriver>, selection: RunSelection) -> Rig {
    let obs = Arc::new(Obs::default());
    let ports = EnginePorts {
        driver: d.clone(),
        clock: Arc::new(Clk),
        tests: Arc::new(Tests(env.tests)),
        elements: Arc::new(NoEl),
        fs: Arc::new(Files(env.files)),
        secrets: Arc::new(noj_core::NoSecrets),
    };
    let req = RunRequest {
        run_id: "run1".into(),
        test_path: "main".into(),
        test,
        selection,
        workspace_id: None,
        cli_overrides: BTreeMap::new(),
        workspace_vars: BTreeMap::new(),
        env_vars: BTreeMap::new(),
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
        workspace_root: PathBuf::from("/ws"),
    };
    let (handle, join) = start(ports, req, obs.clone());
    Rig { handle, join, obs }
}

async fn run_env(
    env: Env,
    test: Test,
    d: &Arc<FakeDriver>,
    sel: RunSelection,
) -> (RunSummary, Vec<RunEvent>) {
    let r = launch(env, test, d, sel);
    let s = r.join.await.unwrap();
    (s, r.obs.events())
}

async fn run(test: Test, d: &Arc<FakeDriver>, sel: RunSelection) -> (RunSummary, Vec<RunEvent>) {
    run_env(Env::default(), test, d, sel).await
}

async fn one(step: Step, d: FakeDriver) -> (RunSummary, StepResult, Arc<FakeDriver>) {
    let d = Arc::new(d);
    let (s, ev) = run(test_of(vec![step]), &d, RunSelection::All).await;
    (s, results(&ev).remove(0), d)
}

fn results(ev: &[RunEvent]) -> Vec<StepResult> {
    ev.iter()
        .filter_map(|e| match e {
            RunEvent::StepFinished { result } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

fn code(r: &StepResult) -> C {
    r.error.as_ref().expect("step has an error").code
}

fn msg(r: &StepResult) -> &str {
    &r.error.as_ref().expect("step has an error").message
}

fn finished(ev: &[RunEvent]) -> (RunStatus, Option<noj_core::run::RunError>, u32) {
    match ev.last() {
        Some(RunEvent::Finished {
            status,
            error,
            attempts,
            ..
        }) => (*status, error.clone(), *attempts),
        other => panic!("last event is not Finished: {other:?}"),
    }
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

// ---------- tests ----------

#[tokio::test(start_paused = true)]
async fn steps_run_in_order_and_events_are_ordered() {
    let d = Arc::new(
        FakeDriver::new()
            .with_element(el("b", ".b"))
            .with_element(el("i", ".i")),
    );
    let t = test_of(vec![
        st("s1", A::Navigate).val("https://a.test/"),
        st("s2", A::Click).at(".b"),
        st("s3", A::Type).at(".i").val("hi"),
    ]);
    let (s, ev) = run(t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Passed);
    assert_eq!(s.error, None);
    assert!(matches!(
        &ev[0],
        RunEvent::Started { run_id, test_path, test_name, total_steps: 3, .. }
            if run_id == "run1" && test_path == "main" && test_name == "t"
    ));
    let mut kinds = Vec::new();
    for e in &ev[1..ev.len() - 1] {
        match e {
            RunEvent::StepStarted {
                seq,
                step_id,
                parent_seq: None,
                ..
            } => kinds.push(format!("start {seq} {step_id}")),
            RunEvent::StepFinished { result } => {
                assert_eq!(result.status, StepStatus::Passed);
                kinds.push(format!("fin {} {}", result.seq, result.step_id));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(
        kinds,
        [
            "start 1 s1",
            "fin 1 s1",
            "start 2 s2",
            "fin 2 s2",
            "start 3 s3",
            "fin 3 s3"
        ]
    );
    assert_eq!(finished(&ev), (RunStatus::Passed, None, 1));
    let calls = d.calls();
    assert_eq!(
        calls.iter().filter(|c| c.starts_with("navigate")).count(),
        1
    );
    assert!(calls.contains(&"click b".to_string()));
    assert!(calls.contains(&"type_text i hi".to_string()));
}

#[tokio::test(start_paused = true)]
async fn disabled_step_is_skipped_with_a_result() {
    let d = Arc::new(FakeDriver::new().with_element(el("b", ".b")));
    let t = test_of(vec![
        st("s1", A::Click).at(".b").off(),
        st("s2", A::Navigate).val("about:blank"),
    ]);
    let (s, ev) = run(t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Passed);
    let r = results(&ev);
    assert_eq!(r[0].status, StepStatus::Skipped);
    assert_eq!(r[0].error, None);
    assert_eq!(r[1].status, StepStatus::Passed);
    assert!(!d
        .calls()
        .iter()
        .any(|c| c.starts_with("click") || c.starts_with("query")));
}

#[tokio::test(start_paused = true)]
async fn auto_wait_waits_for_visible_enabled_stable() {
    let mut b = el("b", ".b");
    b.visible_at = ms(1500);
    b.enabled_at = ms(2500);
    b.stable_at = ms(2000);
    let (s, r, d) = one(
        st("s1", A::Click).at(".b"),
        FakeDriver::new().with_element(b),
    )
    .await;
    assert_eq!(s.status, RunStatus::Passed);
    assert_eq!(r.status, StepStatus::Passed);
    assert!(r.duration_ms >= 2500, "duration {}", r.duration_ms);
    let calls = d.calls();
    let w = calls.iter().position(|c| c == "wait_actionable b").unwrap();
    let c = calls.iter().position(|c| c == "click b").unwrap();
    assert!(w < c);
}

#[tokio::test(start_paused = true)]
async fn auto_wait_times_out_with_not_actionable() {
    let mut b = el("b", ".b");
    b.enabled_at = Duration::from_secs(3600);
    let (s, r, d) = one(
        st("s1", A::Click).at(".b").opt("timeoutMs", json!(1000)),
        FakeDriver::new().with_element(b),
    )
    .await;
    assert_eq!(s.status, RunStatus::Failed);
    assert_eq!(r.status, StepStatus::Failed);
    assert_eq!(code(&r), C::NotActionable);
    assert_eq!(msg(&r), "Element is not enabled after 1000 ms");
    assert!(!d.calls().contains(&"click b".to_string()));
}

#[tokio::test(start_paused = true)]
async fn locator_fallback_records_rank_2() {
    let mut s1 = st("s1", A::Click);
    s1.target = Some(Target {
        locators: Some(vec![css(".missing"), css(".b")]),
        ..Target::default()
    });
    let (_, r, d) = one(s1, FakeDriver::new().with_element(el("b", ".b"))).await;
    assert_eq!(r.status, StepStatus::Healed);
    let l = r.locator.unwrap();
    assert_eq!(l.rank, 2);
    assert_eq!(l.locator, css(".b"));
    assert!(d.calls().contains(&"click b".to_string()));
}

#[tokio::test(start_paused = true)]
async fn ambiguous_locators_fail_element_ambiguous() {
    let d = FakeDriver::new()
        .with_element(el("a", ".x"))
        .with_element(el("b", ".x"));
    let (_, r, d) = one(st("s1", A::Click).at(".x").opt("timeoutMs", json!(500)), d).await;
    assert_eq!(r.status, StepStatus::Failed);
    assert_eq!(code(&r), C::ElementAmbiguous);
    assert_eq!(msg(&r), "Ambiguous: matches 2 elements");
    assert!(!d.calls().iter().any(|c| c.starts_with("click")));
}

#[tokio::test(start_paused = true)]
async fn element_ref_without_repository_fails_with_message() {
    let mut s1 = st("s1", A::Click);
    s1.target = Some(Target {
        element: Some("login".into()),
        ..Target::default()
    });
    let (_, r, _) = one(s1, FakeDriver::new()).await;
    assert_eq!(r.status, StepStatus::Failed);
    assert_eq!(code(&r), C::ElementNotFound);
    assert_eq!(
        msg(&r),
        "Element \"login\" is not defined. Use a locator list in the target until the element repository exists"
    );
}

#[tokio::test(start_paused = true)]
async fn unresolved_variable_fails_before_acting() {
    let d = FakeDriver::new().with_element(el("i", ".i"));
    let (s, r, d) = one(st("s1", A::Type).at(".i").val("{{nope}}"), d).await;
    assert_eq!(s.status, RunStatus::Failed);
    assert_eq!(code(&r), C::UnresolvedVariable);
    assert_eq!(
        msg(&r),
        "Unknown variable {{nope}}. Define it in the environment"
    );
    let calls = d.calls();
    assert!(
        !calls.iter().any(|c| c.starts_with("click")
            || c.starts_with("type_text")
            || c.starts_with("query")),
        "{calls:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn stored_value_feeds_later_placeholder() {
    let mut src = el("src", ".src");
    src.text = "A-42".into();
    let d = Arc::new(
        FakeDriver::new()
            .with_element(src)
            .with_element(el("inp", ".inp")),
    );
    let t = test_of(vec![
        st("s1", A::StoreValue).at(".src").val("order_id"),
        st("s2", A::Type).at(".inp").val("id={{order_id}}"),
    ]);
    let (s, _) = run(t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Passed);
    assert!(
        d.calls().contains(&"type_text inp id=A-42".to_string()),
        "{:?}",
        d.calls()
    );
}

#[tokio::test(start_paused = true)]
async fn assert_retries_until_it_passes() {
    let mut b = el("b", ".b");
    b.visible_at = Duration::from_secs(2);
    let (s, r, d) = one(
        asrt("s1", "visible").at(".b"),
        FakeDriver::new().with_element(b),
    )
    .await;
    assert_eq!(s.status, RunStatus::Passed);
    assert!(r.duration_ms >= 2000, "duration {}", r.duration_ms);
    assert!(d.calls().iter().filter(|c| *c == "describe b").count() >= 2);
}

#[tokio::test(start_paused = true)]
async fn assert_failure_reports_expected_and_actual() {
    let mut b = el("b", ".b");
    b.text = "a".into();
    let (s, r, _) = one(
        asrt("s1", "textEquals")
            .at(".b")
            .val("b")
            .opt("timeoutMs", json!(500)),
        FakeDriver::new().with_element(b),
    )
    .await;
    assert_eq!(s.status, RunStatus::Failed);
    assert_eq!(code(&r), C::AssertionFailed);
    let e = r.error.unwrap();
    assert_eq!(e.expected.as_deref(), Some("b"));
    assert_eq!(e.actual.as_deref(), Some("a"));
}

#[tokio::test(start_paused = true)]
async fn every_assert_check_pass_and_fail() {
    fn base() -> FakeElement {
        let mut e = el("e", ".e");
        e.text = "Hello".into();
        e.value = Some("v1".into());
        e.attrs.insert("title".into(), "T".into());
        e.checked = Some(true);
        e
    }
    fn driver(e: FakeElement) -> FakeDriver {
        FakeDriver::new()
            .with_element(e)
            .with_url("http://x.test/a/1")
            .with_title("My Title")
            .console_error_at(ms(100), "late boom")
    }
    let hour = Duration::from_secs(3600);
    // (check, locator css, value, attribute, element tweak applied for the FAIL variant, pass-variant tweak)
    type Tweak = fn(&mut FakeElement);
    let none: Tweak = |_| {};
    struct Case {
        check: &'static str,
        sel: Option<&'static str>,
        val: Option<&'static str>,
        attr: Option<&'static str>,
        pass: Tweak,
        fail_val: Option<&'static str>,
        fail_sel: Option<&'static str>,
        fail: Tweak,
    }
    let c = |check, sel, val, attr, pass, fail_val, fail_sel, fail| Case {
        check,
        sel,
        val,
        attr,
        pass,
        fail_val,
        fail_sel,
        fail,
    };
    let _ = hour;
    let cases = vec![
        c(
            "exists",
            Some(".e"),
            None,
            None,
            none,
            None,
            Some(".none"),
            none,
        ),
        c(
            "notExists",
            Some(".none"),
            None,
            None,
            none,
            None,
            Some(".e"),
            none,
        ),
        c("visible", Some(".e"), None, None, none, None, None, |e| {
            e.visible_at = Duration::from_secs(3600)
        }),
        c(
            "hidden",
            Some(".none"),
            None,
            None,
            none,
            None,
            Some(".e"),
            none,
        ),
        c("enabled", Some(".e"), None, None, none, None, None, |e| {
            e.enabled_at = Duration::from_secs(3600)
        }),
        c(
            "disabled",
            Some(".e"),
            None,
            None,
            |e| e.enabled_at = Duration::from_secs(3600),
            None,
            None,
            none,
        ),
        c(
            "textEquals",
            Some(".e"),
            Some("Hello"),
            None,
            none,
            Some("Nope"),
            None,
            none,
        ),
        c(
            "textContains",
            Some(".e"),
            Some("ell"),
            None,
            none,
            Some("zzz"),
            None,
            none,
        ),
        c(
            "valueEquals",
            Some(".e"),
            Some("v1"),
            None,
            none,
            Some("v2"),
            None,
            none,
        ),
        c(
            "attributeEquals",
            Some(".e"),
            Some("T"),
            Some("title"),
            none,
            Some("U"),
            None,
            none,
        ),
        c("checked", Some(".e"), None, None, none, None, None, |e| {
            e.checked = Some(false)
        }),
        c(
            "count",
            Some(".e"),
            Some("1"),
            None,
            none,
            Some("2"),
            None,
            none,
        ),
        c(
            "urlEquals",
            None,
            Some("http://x.test/a/1"),
            None,
            none,
            Some("http://y.test/"),
            None,
            none,
        ),
        c(
            "urlMatches",
            None,
            Some(r"/a/\d+$"),
            None,
            none,
            Some("^nomatch$"),
            None,
            none,
        ),
        c(
            "titleEquals",
            None,
            Some("My Title"),
            None,
            none,
            Some("Other"),
            None,
            none,
        ),
        c(
            "titleContains",
            None,
            Some("Title"),
            None,
            none,
            Some("zzz"),
            None,
            none,
        ),
        c("noConsoleErrors", None, None, None, none, None, None, none),
    ];
    assert_eq!(cases.len(), 17);
    for k in &cases {
        let build = |sel: Option<&str>, val: Option<&str>| {
            let mut s = asrt("s", k.check).opt("timeoutMs", json!(300));
            if let Some(sel) = sel {
                s = s.at(sel);
            }
            if let Some(v) = val {
                s = s.val(v);
            }
            if let Some(a) = k.attr {
                s = s.opt("attribute", json!(a));
            }
            s
        };
        if k.check != "noConsoleErrors" {
            let mut e = base();
            (k.pass)(&mut e);
            let (s, r, _) = one(build(k.sel, k.val), driver(e)).await;
            assert_eq!(
                (s.status, r.status),
                (RunStatus::Passed, StepStatus::Passed),
                "pass {}",
                k.check
            );
        } else {
            // No console error has happened yet when the attempt starts: passes on a quiet page.
            let (s, _, _) = one(build(None, None), FakeDriver::new()).await;
            assert_eq!(s.status, RunStatus::Passed, "pass noConsoleErrors");
        }
        let mut e = base();
        (k.fail)(&mut e);
        let (s, r) = if k.check == "noConsoleErrors" {
            // The scripted console error lands at 100 ms, after the attempt's mark; wait past it.
            let d = Arc::new(driver(e));
            let t = test_of(vec![
                st("w", A::WaitFor).opt("kind", json!("time")).val("200"),
                build(None, None),
            ]);
            let (s, ev) = run(t, &d, RunSelection::All).await;
            (s, results(&ev).remove(1))
        } else {
            let (s, r, _) = one(build(k.fail_sel.or(k.sel), k.fail_val.or(k.val)), driver(e)).await;
            (s, r)
        };
        assert_eq!(s.status, RunStatus::Failed, "fail {}", k.check);
        assert_eq!(r.status, StepStatus::Failed, "fail {}", k.check);
        assert_eq!(code(&r), C::AssertionFailed, "fail {}", k.check);
        assert!(
            r.error.as_ref().unwrap().actual.is_some(),
            "actual {}",
            k.check
        );
    }
}

#[tokio::test(start_paused = true)]
async fn soft_assert_continues_and_test_fails() {
    let mut b = el("b", ".b");
    b.text = "a".into();
    let d = Arc::new(FakeDriver::new().with_element(b));
    let t = test_of(vec![
        asrt("s1", "textEquals")
            .at(".b")
            .val("zzz")
            .opt("timeoutMs", json!(200))
            .opt("soft", json!(true)),
        st("s2", A::Click).at(".b"),
    ]);
    let (s, ev) = run(t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Failed);
    assert_eq!(s.error, None);
    let r = results(&ev);
    assert_eq!(r.len(), 2);
    assert_eq!((r[0].status, r[0].soft), (StepStatus::Failed, true));
    assert_eq!(r[1].status, StepStatus::Passed);
    assert!(d.calls().contains(&"click b".to_string()));
}

#[tokio::test(start_paused = true)]
async fn wait_for_url_matches_regex() {
    let w = |id: &str, pat: &str| {
        st(id, A::WaitFor)
            .opt("kind", json!("url"))
            .opt("match", json!("matches"))
            .val(pat)
            .opt("timeoutMs", json!(300))
    };
    let d = || FakeDriver::new().with_url("http://x.test/items/42");
    let (s, r, _) = one(w("s1", r"/items/\d+$"), d()).await;
    assert_eq!(
        (s.status, r.status),
        (RunStatus::Passed, StepStatus::Passed)
    );
    let (_, r, _) = one(w("s1", r"^/never$"), d()).await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::Timeout));
    let (_, r, _) = one(w("s1", "("), d()).await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::InvalidStep));
}

#[tokio::test(start_paused = true)]
async fn wait_for_element_states() {
    let w = |sel: &str, state: &str| {
        st("s1", A::WaitFor)
            .opt("kind", json!("element"))
            .opt("state", json!(state))
            .at(sel)
            .opt("timeoutMs", json!(300))
    };
    let mut late = el("b", ".b");
    late.visible_at = Duration::from_secs(1);
    let (_, r, _) = one(
        w(".b", "visible").opt("timeoutMs", json!(5000)),
        FakeDriver::new().with_element(late),
    )
    .await;
    assert_eq!(r.status, StepStatus::Passed);
    assert!(r.duration_ms >= 1000, "duration {}", r.duration_ms);
    let (_, r, _) = one(
        w(".b", "attached"),
        FakeDriver::new().with_element(el("b", ".b")),
    )
    .await;
    assert_eq!(r.status, StepStatus::Passed);
    let mut hidden = el("b", ".b");
    hidden.visible_at = Duration::from_secs(3600);
    let (_, r, _) = one(w(".b", "hidden"), FakeDriver::new().with_element(hidden)).await;
    assert_eq!(r.status, StepStatus::Passed);
    let (_, r, _) = one(w(".gone", "detached"), FakeDriver::new()).await;
    assert_eq!(r.status, StepStatus::Passed);
    let (_, r, _) = one(
        w(".b", "hidden"),
        FakeDriver::new().with_element(el("b", ".b")),
    )
    .await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::Timeout));
    assert_eq!(
        msg(&r),
        "Timed out after 300 ms waiting for the element to be hidden"
    );
}

#[tokio::test(start_paused = true)]
async fn fixed_wait_sleeps_virtual_time() {
    let t0 = Instant::now();
    let (s, r, d) = one(
        st("s1", A::WaitFor).opt("kind", json!("time")).val("5000"),
        FakeDriver::new(),
    )
    .await;
    assert_eq!(s.status, RunStatus::Passed);
    assert_eq!(r.status, StepStatus::Passed);
    assert!(t0.elapsed() >= Duration::from_secs(5));
    assert!(r.duration_ms >= 5000);
    assert_eq!(d.calls()[1..], ["close"]); // after set_download_dir
}

#[tokio::test(start_paused = true)]
async fn network_idle_wait_delegates() {
    let t0 = Instant::now();
    let (s, _, d) = one(
        st("s1", A::WaitFor)
            .opt("kind", json!("networkIdle"))
            .opt("quietMs", json!(700)),
        FakeDriver::new(),
    )
    .await;
    assert_eq!(s.status, RunStatus::Passed);
    assert!(d.calls().contains(&"wait_network_idle".to_string()));
    assert!(t0.elapsed() >= ms(700));
}

#[tokio::test(start_paused = true)]
async fn hung_call_errors_within_timeout_plus_grace() {
    let t0 = Instant::now();
    let (s, r, _) = one(
        st("s1", A::Navigate)
            .val("https://a.test/")
            .opt("timeoutMs", json!(2000)),
        FakeDriver::new().hang("navigate"),
    )
    .await;
    let el = t0.elapsed();
    assert_eq!(s.status, RunStatus::Errored);
    assert_eq!(r.status, StepStatus::Errored);
    assert_eq!(code(&r), C::BrowserTimeout);
    assert_eq!(msg(&r), "browser did not respond");
    assert!(el >= ms(3000) && el < ms(3500), "elapsed {el:?}");
    assert_eq!(s.error.unwrap().code, C::BrowserTimeout);
}

#[tokio::test(start_paused = true)]
async fn browser_gone_errors_the_run() {
    let d =
        FakeDriver::new()
            .with_element(el("b", ".b"))
            .fail("click", DriverError::BrowserGone, 1);
    let (s, r, _) = one(st("s1", A::Click).at(".b"), d).await;
    assert_eq!(s.status, RunStatus::Errored);
    assert_eq!(r.status, StepStatus::Errored);
    assert_eq!(code(&r), C::BrowserGone);
    assert_eq!(msg(&r), "the browser closed during the step");
}

#[tokio::test(start_paused = true)]
async fn stop_ends_the_run_within_two_seconds() {
    let d = Arc::new(FakeDriver::new().with_element(el("b", ".b")).hang("click"));
    let rig = launch(
        Env::default(),
        test_of(vec![st("s1", A::Click).at(".b")]),
        &d,
        RunSelection::All,
    );
    // Let the run reach the hung click (virtual time, so this is free).
    tokio::time::sleep(ms(300)).await;
    assert!(d.calls().contains(&"click b".to_string()));
    let t0 = Instant::now();
    rig.handle.stop();
    let s = rig.join.await.unwrap();
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "elapsed {:?}",
        t0.elapsed()
    );
    assert_eq!(s.status, RunStatus::Cancelled);
    let ev = rig.obs.events();
    assert_eq!(finished(&ev).0, RunStatus::Cancelled);
    assert!(d.calls().contains(&"close".to_string()));
}

#[tokio::test(start_paused = true)]
async fn pause_resume_and_step_over_sequence() {
    let d = Arc::new(FakeDriver::new());
    let steps = (1..=4)
        .map(|i| st(&format!("s{i}"), A::Navigate).val("about:blank"))
        .collect();
    let rig = launch(Env::default(), test_of(steps), &d, RunSelection::All);
    rig.handle.control(RunControl::Pause);
    // Virtual-time sleep: lets the run task reach its pause gate.
    tokio::time::sleep(ms(50)).await;
    let paused = |n: u32, r: PauseReason| RunEvent::Paused {
        next_seq: n,
        reason: r,
        prompt: None,
    };
    assert_eq!(
        rig.obs.events().last(),
        Some(&paused(1, PauseReason::Requested))
    );
    assert!(results(&rig.obs.events()).is_empty());
    rig.handle.control(RunControl::StepOver);
    tokio::time::sleep(ms(50)).await;
    let ev = rig.obs.events();
    assert_eq!(ev.last(), Some(&paused(2, PauseReason::StepOver)));
    assert_eq!(results(&ev).len(), 1);
    rig.handle.control(RunControl::Resume);
    let s = rig.join.await.unwrap();
    assert_eq!(s.status, RunStatus::Passed);
    let ev = rig.obs.events();
    assert_eq!(results(&ev).len(), 4);
    let ctl: Vec<_> = ev
        .iter()
        .filter(|e| matches!(e, RunEvent::Paused { .. } | RunEvent::Resumed))
        .cloned()
        .collect();
    assert_eq!(
        ctl,
        vec![
            paused(1, PauseReason::Requested),
            RunEvent::Resumed,
            paused(2, PauseReason::StepOver),
            RunEvent::Resumed
        ]
    );
}

fn three() -> Test {
    test_of(vec![
        st("s1", A::Navigate).val("about:blank"),
        st("s2", A::Navigate).val("about:blank"),
        st("s3", A::Navigate).val("about:blank"),
    ])
}

fn ids(ev: &[RunEvent]) -> Vec<String> {
    results(ev).into_iter().map(|r| r.step_id).collect()
}

#[tokio::test(start_paused = true)]
async fn run_from_here_skips_earlier_steps() {
    let d = Arc::new(FakeDriver::new());
    let (s, ev) = run(
        three(),
        &d,
        RunSelection::From {
            step_id: "s2".into(),
        },
    )
    .await;
    assert_eq!(s.status, RunStatus::Passed);
    assert_eq!(ids(&ev), ["s2", "s3"]);
    assert!(matches!(&ev[0], RunEvent::Started { total_steps: 2, .. }));
    assert_eq!(d.calls().len(), 4); // download dir, two steps, close
}

#[tokio::test(start_paused = true)]
async fn run_selected_step_only() {
    let d = Arc::new(FakeDriver::new());
    let (_, ev) = run(
        three(),
        &d,
        RunSelection::Steps {
            step_ids: vec!["s2".into()],
        },
    )
    .await;
    assert_eq!(ids(&ev), ["s2"]);
    let d = Arc::new(FakeDriver::new());
    let (_, ev) = run(
        three(),
        &d,
        RunSelection::Steps {
            step_ids: vec!["s3".into(), "s1".into()],
        },
    )
    .await;
    assert_eq!(
        ids(&ev),
        ["s1", "s3"],
        "listed root steps run in test order"
    );
}

#[tokio::test(start_paused = true)]
async fn unknown_selected_step_errors_before_launch() {
    let d = Arc::new(FakeDriver::new());
    let (s, ev) = run(
        three(),
        &d,
        RunSelection::Steps {
            step_ids: vec!["nope".into()],
        },
    )
    .await;
    assert_eq!(s.status, RunStatus::Errored);
    assert_eq!(ev.len(), 2);
    assert!(matches!(&ev[0], RunEvent::Started { .. }));
    let (st_, err, _) = finished(&ev);
    assert_eq!(st_, RunStatus::Errored);
    let err = err.unwrap();
    assert_eq!(err.code, C::InvalidStep);
    assert_eq!(err.message, "step nope is not in the test");
    assert!(d.calls().is_empty(), "{:?}", d.calls());
}

#[tokio::test(start_paused = true)]
async fn retry_reruns_the_whole_test_and_passes_on_attempt_2() {
    // The button appears at 1.5 s: attempt 1 gives up at 1 s, attempt 2 finds it.
    let mut b = el("b", ".b");
    b.appears_at = ms(1500);
    let d = Arc::new(FakeDriver::new().with_element(b));
    let mut t = test_of(vec![st("s1", A::Click)
        .at(".b")
        .opt("timeoutMs", json!(1000))]);
    t.retries = Some(1);
    let (s, ev) = run(t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Passed);
    let attempts: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            RunEvent::AttemptStarted { attempt, of, .. } => Some((*attempt, *of)),
            _ => None,
        })
        .collect();
    assert_eq!(attempts, [(1, 2), (2, 2)]);
    let r = results(&ev);
    assert_eq!((r[0].status, r[0].attempt), (StepStatus::Failed, 1));
    assert_eq!((r[1].status, r[1].attempt), (StepStatus::Passed, 2));
    assert_eq!(finished(&ev), (RunStatus::Passed, None, 2));
}

#[tokio::test(start_paused = true)]
async fn errored_run_is_not_retried() {
    let d = Arc::new(FakeDriver::new().with_element(el("b", ".b")).fail(
        "click",
        DriverError::BrowserGone,
        9,
    ));
    let mut t = test_of(vec![st("s1", A::Click).at(".b")]);
    t.retries = Some(2);
    let (s, ev) = run(t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Errored);
    assert_eq!(finished(&ev).2, 1);
    assert_eq!(results(&ev).len(), 1);
    assert_eq!(d.calls().iter().filter(|c| *c == "click b").count(), 1);
}

#[tokio::test(start_paused = true)]
async fn failure_evidence_is_attached() {
    let mut b = el("b", ".b");
    b.text = "x".into();
    let d = FakeDriver::new()
        .with_element(b)
        .with_url("http://x.test/page")
        .console_error_at(ms(100), "boom")
        .network_failure_at(
            ms(150),
            NetworkFailure {
                url: "http://x.test/api".into(),
                status: Some(404),
                reason: "Not Found".into(),
                request_headers: None,
                response_headers: None,
            },
        );
    let (_, r, _) = one(
        asrt("s1", "textEquals")
            .at(".b")
            .val("y")
            .opt("timeoutMs", json!(500)),
        d,
    )
    .await;
    assert_eq!(r.status, StepStatus::Failed);
    let ev = r.evidence.expect("evidence");
    assert_eq!(ev.screenshot_png_base64.as_deref(), Some("ZmFrZQ=="));
    assert_eq!(ev.url.as_deref(), Some("http://x.test/page"));
    assert_eq!(ev.console_errors.len(), 1);
    assert_eq!(ev.console_errors[0].text, "boom");
    assert_eq!(ev.network_failures.len(), 1);
    assert_eq!(ev.network_failures[0].status, Some(404));
    assert!(ev.omitted.is_empty(), "{:?}", ev.omitted);
    assert!(ev
        .dom_snippet
        .expect("dom snippet of the resolved element")
        .contains("id=\"b\""));
}

#[tokio::test(start_paused = true)]
async fn evidence_omitted_when_capability_absent() {
    let d = FakeDriver::new()
        .with_element(el("b", ".b"))
        .with_capabilities(Capabilities {
            console_capture: false,
            network_capture: false,
            recording: false,
        });
    let (_, r, _) = one(
        asrt("s1", "textEquals")
            .at(".b")
            .val("y")
            .opt("timeoutMs", json!(200)),
        d,
    )
    .await;
    let ev = r.evidence.expect("evidence");
    assert!(
        ev.omitted.contains(&"consoleErrors".to_string()),
        "{:?}",
        ev.omitted
    );
    assert!(
        ev.omitted.contains(&"networkFailures".to_string()),
        "{:?}",
        ev.omitted
    );
    assert!(ev.console_errors.is_empty() && ev.network_failures.is_empty());
    assert!(ev.screenshot_png_base64.is_some());
}

#[tokio::test(start_paused = true)]
async fn run_test_calls_callee_with_args_and_parent_seq() {
    let mut sub = test_of(vec![st("c1", A::Type).at(".inp").val("{{who}}")]);
    sub.params = vec![Param {
        name: "who".into(),
        default_value: Some("nobody".into()),
        extra: Default::default(),
    }];
    let mut env = Env::default();
    env.tests.insert("sub".into(), sub);
    let d = Arc::new(FakeDriver::new().with_element(el("inp", ".inp")));
    let t = test_of(vec![
        st("s1", A::RunTest)
            .val("sub")
            .opt("args", json!({"who": "Ann"})),
        st("s2", A::RunTest).val("sub"),
    ]);
    let (s, ev) = run_env(env, t, &d, RunSelection::All).await;
    assert_eq!(s.status, RunStatus::Passed);
    let r = results(&ev);
    let by = |seq| r.iter().find(|x| x.seq == seq).unwrap();
    assert_eq!(
        (
            by(1).step_id.as_str(),
            by(1).parent_seq,
            by(1).test_path.as_str()
        ),
        ("s1", None, "main")
    );
    assert_eq!(
        (
            by(2).step_id.as_str(),
            by(2).parent_seq,
            by(2).test_path.as_str()
        ),
        ("c1", Some(1), "sub")
    );
    assert_eq!((by(3).step_id.as_str(), by(3).parent_seq), ("s2", None));
    assert_eq!((by(4).step_id.as_str(), by(4).parent_seq), ("c1", Some(3)));
    // The callee's StepFinished arrives before its caller's.
    let pos = |seq| {
        ev.iter()
            .position(|e| matches!(e, RunEvent::StepFinished { result } if result.seq == seq))
            .unwrap()
    };
    assert!(pos(2) < pos(1));
    let typed: Vec<_> = d
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("type_text"))
        .collect();
    assert_eq!(typed, ["type_text inp Ann", "type_text inp nobody"]);
}

#[tokio::test(start_paused = true)]
async fn circular_call_at_runtime_fails() {
    let mut env = Env::default();
    env.tests
        .insert("a".into(), test_of(vec![st("a1", A::RunTest).val("b")]));
    env.tests
        .insert("b".into(), test_of(vec![st("b1", A::RunTest).val("a")]));
    let d = Arc::new(FakeDriver::new());
    let (s, ev) = run_env(
        env,
        test_of(vec![st("s1", A::RunTest).val("a")]),
        &d,
        RunSelection::All,
    )
    .await;
    assert_eq!(s.status, RunStatus::Failed);
    let r = results(&ev);
    let inner = r.iter().find(|x| x.step_id == "b1").unwrap();
    assert_eq!(code(inner), C::CircularCall);
    assert_eq!(msg(inner), "circular call main -> a -> b -> a");
    let outer = r.iter().find(|x| x.step_id == "s1").unwrap();
    assert_eq!(outer.status, StepStatus::Failed);
    assert!(d.calls().iter().all(|c| !c.starts_with("click")));
}

#[tokio::test(start_paused = true)]
async fn call_depth_exceeded() {
    let mut env = Env::default();
    for i in 1..=20 {
        env.tests.insert(
            format!("t{i}"),
            test_of(vec![st("c", A::RunTest).val(&format!("t{}", i + 1))]),
        );
    }
    let d = Arc::new(FakeDriver::new());
    let (s, ev) = run_env(
        env,
        test_of(vec![st("s1", A::RunTest).val("t1")]),
        &d,
        RunSelection::All,
    )
    .await;
    assert_eq!(s.status, RunStatus::Failed);
    let r = results(&ev);
    let deep = r.iter().find(|x| {
        x.error
            .as_ref()
            .is_some_and(|e| e.code == C::CallDepthExceeded)
    });
    assert!(
        deep.is_some(),
        "no CALL_DEPTH_EXCEEDED in {:?}",
        r.iter().map(|x| x.error.clone()).collect::<Vec<_>>()
    );
    assert!(r
        .iter()
        .all(|x| x.error.as_ref().is_none_or(|e| e.code != C::TestNotFound)));
}

#[tokio::test(start_paused = true)]
async fn upload_relative_path_inside_workspace_and_missing_file() {
    let mk = |v: &str| st("s1", A::UploadFile).at(".f").val(v);
    let d = || FakeDriver::new().with_element(el("f", ".f"));
    let go = |v: &'static str| async move {
        let mut env = Env::default();
        env.files.push(Path::new("/ws").join("files/a.txt"));
        let d = Arc::new(d());
        let (_, ev) = run_env(env, test_of(vec![mk(v)]), &d, RunSelection::All).await;
        (results(&ev).remove(0), d)
    };
    let (r, d) = go("files/a.txt").await;
    assert_eq!(r.status, StepStatus::Passed);
    let up = d
        .calls()
        .into_iter()
        .find(|c| c.starts_with("upload f "))
        .expect("upload call");
    assert!(up.contains("a.txt") && up.contains("ws"), "{up}");
    let (r, d) = go("files/missing.txt").await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::FileNotFound));
    assert!(msg(&r).contains("missing.txt"), "{}", msg(&r));
    assert!(!d.calls().iter().any(|c| c.starts_with("upload")));
    let (r, _) = go("../secret.txt").await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::InvalidStep));
}

#[tokio::test(start_paused = true)]
async fn press_key_parsing_and_invalid_key() {
    let (s, _, d) = one(st("s1", A::PressKey).val("Control+A"), FakeDriver::new()).await;
    assert_eq!(s.status, RunStatus::Passed);
    assert!(d.calls().contains(&"press_key A".to_string()));
    let (_, _, d) = one(st("s1", A::PressKey).val("Enter"), FakeDriver::new()).await;
    assert!(d.calls().contains(&"press_key Enter".to_string()));
    for bad in ["Bogus", "Hyper+A", "control+a", ""] {
        let (_, r, d) = one(st("s1", A::PressKey).val(bad), FakeDriver::new()).await;
        assert_eq!(
            (r.status, code(&r)),
            (StepStatus::Failed, C::InvalidStep),
            "{bad:?}"
        );
        assert!(
            !d.calls().iter().any(|c| c.starts_with("press_key")),
            "{bad:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn navigate_scheme_check() {
    for ok in [
        "https://a.test/",
        "http://a.test",
        "file:///tmp/x.html",
        "about:blank",
    ] {
        let (s, _, d) = one(st("s1", A::Navigate).val(ok), FakeDriver::new()).await;
        assert_eq!(s.status, RunStatus::Passed, "{ok}");
        assert!(d.calls().contains(&format!("navigate {ok}")));
    }
    for bad in [
        "ftp://a.test/",
        "example.com",
        "/relative",
        "javascript:alert(1)",
        "",
    ] {
        let (_, r, d) = one(st("s1", A::Navigate).val(bad), FakeDriver::new()).await;
        assert_eq!(
            (r.status, code(&r)),
            (StepStatus::Failed, C::InvalidStep),
            "{bad}"
        );
        assert_eq!(
            msg(&r),
            "navigate needs an absolute http, https, file or about URL"
        );
        assert!(!d.calls().iter().any(|c| c.starts_with("navigate")));
    }
    let _ = FakeEffect::SetUrl(String::new());
}

#[tokio::test(start_paused = true)]
async fn script_is_refused_in_restricted_mode() {
    let (s, r, _) = one(st("s1", A::Script).at(".x"), FakeDriver::new()).await;
    assert_eq!(s.status, RunStatus::Failed);
    assert_eq!(code(&r), C::UnsupportedAction);
    assert!(msg(&r).contains("restricted mode"));
}

#[tokio::test]
#[ignore = "timing budget R12.4; run with --release"]
async fn overhead_per_step_p95_under_20ms() {
    let d = Arc::new(FakeDriver::new().with_element(el("b", ".b")));
    let steps = (0..1000)
        .map(|i| st(&format!("s{i}"), A::Click).at(".b"))
        .collect();
    let rig = launch(Env::default(), test_of(steps), &d, RunSelection::All);
    let s = rig.join.await.unwrap();
    assert_eq!(s.status, RunStatus::Passed);
    let evs = rig.obs.0.lock().unwrap();
    let mut started = BTreeMap::new();
    let mut spans = Vec::new();
    for (t, e) in evs.iter() {
        match e {
            RunEvent::StepStarted { seq, .. } => {
                started.insert(*seq, *t);
            }
            RunEvent::StepFinished { result } => spans.push(t.duration_since(started[&result.seq])),
            _ => {}
        }
    }
    assert_eq!(spans.len(), 1000);
    spans.sort();
    let p95 = spans[949];
    #[allow(clippy::print_stderr)] // measured value is the point of the ignored benchmark
    {
        eprintln!("overhead p95 per step: {p95:?}");
    }
    assert!(p95 < Duration::from_millis(20), "p95 {p95:?}");
}

// ---------- review fixes ----------

#[tokio::test(start_paused = true)]
async fn driver_is_closed_for_every_terminal_status() {
    let passed = one(st("s1", A::Navigate).val("about:blank"), FakeDriver::new()).await;
    let failed = one(st("s1", A::Navigate).val("nope"), FakeDriver::new()).await;
    let errored = one(
        st("s1", A::Click).at(".b"),
        FakeDriver::new()
            .with_element(el("b", ".b"))
            .fail("click", DriverError::BrowserGone, 1),
    )
    .await;
    for (s, want) in [
        (&passed, RunStatus::Passed),
        (&failed, RunStatus::Failed),
        (&errored, RunStatus::Errored),
    ] {
        assert_eq!(s.0.status, want);
        let n = s.2.calls().iter().filter(|c| *c == "close").count();
        assert_eq!(n, 1, "{want:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn retry_closes_the_driver_once_at_the_end() {
    let d = Arc::new(FakeDriver::new());
    let mut t = test_of(vec![st("s1", A::Navigate).val("nope")]);
    t.retries = Some(2);
    run(t, &d, RunSelection::All).await;
    assert_eq!(d.calls().iter().filter(|c| *c == "close").count(), 1);
}

#[tokio::test(start_paused = true)]
async fn stop_during_failure_evidence_is_prompt() {
    let d = Arc::new(
        FakeDriver::new()
            .with_element(el("b", ".b"))
            .hang("click")
            .hang("screenshot"),
    );
    let t0 = Instant::now();
    let rig = launch(
        Env::default(),
        test_of(vec![st("s1", A::Click)
            .at(".b")
            .opt("timeoutMs", json!(1000))]),
        &d,
        RunSelection::All,
    );
    // Click hangs to deadline + grace (2 s); evidence then hangs on the screenshot.
    tokio::time::sleep(ms(2500)).await;
    assert!(d.calls().iter().any(|c| c.starts_with("screenshot")));
    rig.handle.stop();
    let s = rig.join.await.unwrap();
    assert_eq!(s.status, RunStatus::Cancelled);
    assert!(t0.elapsed() < ms(4100), "elapsed {:?}", t0.elapsed());
}

#[tokio::test(start_paused = true)]
async fn poll_loops_end_with_their_own_failure_under_strict_deadline() {
    let mut b = el("b", ".b");
    b.text = "x".into();
    let strict = || FakeDriver::new().with_element(b.clone()).strict_deadline();
    let (s, r, _) = one(
        asrt("s1", "textEquals")
            .at(".b")
            .val("y")
            .opt("timeoutMs", json!(1000)),
        strict(),
    )
    .await;
    assert_eq!(s.status, RunStatus::Failed);
    assert_eq!(code(&r), C::AssertionFailed);
    let e = r.error.unwrap();
    assert_eq!(
        (e.expected.as_deref(), e.actual.as_deref()),
        (Some("y"), Some("x"))
    );
    let (_, r, _) = one(
        st("s1", A::WaitFor)
            .opt("kind", json!("url"))
            .val("http://never/")
            .opt("timeoutMs", json!(1000)),
        strict(),
    )
    .await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::Timeout));
    let (_, r, _) = one(
        st("s1", A::WaitFor)
            .opt("kind", json!("element"))
            .at(".missing")
            .opt("timeoutMs", json!(1000)),
        strict(),
    )
    .await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::Timeout));
    let (_, r, _) = one(
        st("s1", A::Click)
            .at(".missing")
            .opt("timeoutMs", json!(1000)),
        strict(),
    )
    .await;
    assert_eq!(
        (r.status, code(&r)),
        (StepStatus::Failed, C::ElementNotFound)
    );
    // A genuinely hung call is still a browser timeout.
    let (_, r, _) = one(
        st("s1", A::Click).at(".b").opt("timeoutMs", json!(1000)),
        strict().hang("click"),
    )
    .await;
    assert_eq!(
        (r.status, code(&r)),
        (StepStatus::Errored, C::BrowserTimeout)
    );
}

#[tokio::test(start_paused = true)]
async fn upload_paths_must_stay_inside_the_workspace() {
    for bad in [
        r"C:\Windows\win.ini",
        r"\Windows\win.ini",
        "C:win.ini",
        "/etc/passwd",
        "../x",
        "a/../../x",
        r"\\server\share\f",
    ] {
        let (_, r, d) = one(
            st("s1", A::UploadFile).at(".f").val(bad),
            FakeDriver::new().with_element(el("f", ".f")),
        )
        .await;
        assert_eq!(
            (r.status, code(&r)),
            (StepStatus::Failed, C::InvalidStep),
            "{bad}"
        );
        assert_eq!(msg(&r), "uploadFile paths must stay inside the workspace");
        assert!(d.calls().iter().all(|c| !c.starts_with("upload")), "{bad}");
    }
}

#[tokio::test(start_paused = true)]
async fn missing_value_is_explicit() {
    let d = || FakeDriver::new().with_element(el("b", ".b"));
    let (_, r, _) = one(
        st("s1", A::StoreValue)
            .at(".b")
            .val("v")
            .opt("from", json!("value")),
        d(),
    )
    .await;
    assert_eq!((r.status, code(&r)), (StepStatus::Failed, C::InvalidStep));
    assert_eq!(msg(&r), "element has no value");
    let (_, r, _) = one(
        asrt("s1", "valueEquals")
            .at(".b")
            .val("")
            .opt("timeoutMs", json!(300)),
        d(),
    )
    .await;
    assert_eq!(
        (r.status, code(&r)),
        (StepStatus::Failed, C::AssertionFailed)
    );
    assert_eq!(r.error.unwrap().actual.as_deref(), Some("no value"));
}
