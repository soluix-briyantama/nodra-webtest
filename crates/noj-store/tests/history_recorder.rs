#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::prelude::{Engine, BASE64_STANDARD};
use noj_core::run::{
    Evidence, RunError, RunErrorCode, RunEvent, RunStatus, StepResult, StepStatus,
};
use noj_core::testcase::ActionKind;
use noj_core::{Clock, RunObserver, WorkspaceId};
use noj_store::session::{Deps, OpenWorkspace};
use noj_store::{LaunchedFrom, RunKind, RunMeta, StdFileSystem};
use rusqlite::Connection;

struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_000_000_000_123
    }
}

fn open(dir: &Path) -> OpenWorkspace {
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(FixedClock),
    };
    OpenWorkspace::create(
        dir,
        "Demo",
        WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").unwrap(),
        deps,
    )
    .unwrap()
}

const RUN: &str = "01JF3Q8Y2K7M5N9R4T6V8W0RUN";

fn meta() -> RunMeta {
    RunMeta {
        run_id: RUN.into(),
        kind: RunKind::Test,
        target: "login".into(),
        launched_from: LaunchedFrom::Gui,
        environment: None,
        profile: None,
        app_version: "0.0.0".into(),
        browser_name: "Chrome".into(),
        browser_version: "1".into(),
        settings_json: "{}".into(),
        test_id: "01JF3Q8Y2K7M5N9R4T6V8W0TST".into(),
        test_name: "Login".into(),
    }
}

fn started(run_id: &str) -> RunEvent {
    RunEvent::Started {
        run_id: run_id.into(),
        test_path: "login".into(),
        test_name: "Login".into(),
        started_at: "2001-09-09T01:46:40.123Z".into(),
        total_steps: 3,
    }
}

fn step(seq: u32, status: StepStatus) -> StepResult {
    StepResult {
        seq,
        parent_seq: None,
        test_path: "login".into(),
        step_id: format!("s{seq}"),
        action: ActionKind::Click,
        status,
        soft: false,
        locator: None,
        error: None,
        evidence: None,
        started_at: "2001-09-09T01:46:40.123Z".into(),
        duration_ms: 10 + seq,
        attempt: 1,
        primary_locator: None,
        element_key: None,
        heal_candidates: Vec::new(),
    }
}

fn finished(status: RunStatus, msg: Option<&str>) -> RunEvent {
    RunEvent::Finished {
        status,
        error: msg.map(|m| RunError {
            code: RunErrorCode::Timeout,
            message: m.into(),
            expected: None,
            actual: None,
        }),
        attempts: 1,
        duration_ms: 5,
    }
}

fn db(dir: &Path) -> Connection {
    Connection::open(dir.join(".noj-test/noj-test.db")).unwrap()
}

fn q<T: rusqlite::types::FromSql>(dir: &Path, sql: &str) -> T {
    db(dir).query_row(sql, [], |r| r.get(0)).unwrap()
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "timeout: {what}");
        // Polling a background writer thread; no event to wait on.
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn record(dir: &Path, events: Vec<RunEvent>) {
    let ws = open(dir);
    let rec = ws.start_recording(meta()).unwrap().unwrap();
    for e in events {
        rec.on_event(e);
    }
    drop(rec); // joins the recorder thread: everything is flushed
    drop(ws);
}

fn row_started(row: u32) -> RunEvent {
    RunEvent::AttemptStarted {
        attempt: 1,
        of: 1,
        data_row: Some(row),
        data_label: None,
    }
}

#[test]
fn a_passing_data_row_is_not_marked_with_an_earlier_rows_error() {
    let t = tempfile::tempdir().unwrap();
    record(
        t.path(),
        vec![
            started(RUN),
            row_started(1),
            RunEvent::StepFinished {
                result: step(1, StepStatus::Errored),
            },
            row_started(2),
            RunEvent::StepFinished {
                result: step(1, StepStatus::Passed),
            },
            finished(RunStatus::Errored, Some("row one broke")),
        ],
    );
    let rows: String = q(
        t.path(),
        "SELECT group_concat(data_row||':'||status||':'||coalesce(error,'-')) FROM (SELECT * FROM run_tests ORDER BY data_row)",
    );
    assert_eq!(rows, "1:errored:-,2:passed:-");
    assert_eq!(q::<String>(t.path(), "SELECT status FROM runs"), "errored");
}

#[test]
fn finish_writes_everything_and_prune_keeps_referenced_screenshots() {
    let t = tempfile::tempdir().unwrap();
    let ws = open(t.path());
    let rec = ws.start_recording(meta()).unwrap().unwrap();
    let mut s = step(1, StepStatus::Failed);
    s.evidence = Some(Evidence {
        screenshot_png_base64: Some(BASE64_STANDARD.encode(b"\x89PNG\r\n\x1a\nx")),
        ..Evidence::default()
    });
    rec.on_event(started(RUN));
    rec.on_event(RunEvent::StepFinished { result: s });
    rec.on_event(finished(RunStatus::Failed, None));
    rec.finish();
    assert_eq!(ws.get_run(RUN).unwrap().run.status, "failed");

    assert_eq!(ws.prune_runs(50).unwrap().files_deleted, 0);
    let dir = t.path().join(".noj-test/artifacts");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    assert_eq!(ws.prune_runs(0).unwrap().files_deleted, 1);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn suite_recorder_keeps_interleaved_tests_apart_and_records_load_failures() {
    let t = tempfile::tempdir().unwrap();
    let ws = open(t.path());
    let mut m = meta();
    m.kind = RunKind::Suite;
    let suite = ws.start_suite_recording(m).unwrap().unwrap();
    let a = suite.test("test", 1, "01JF3Q8Y2K7M5N9R4T6V8W0TST").unwrap();
    let b = suite.test("test", 2, "01JF3Q8Y2K7M5N9R4T6V8W0TST").unwrap();
    a.on_event(started(RUN));
    b.on_event(started(RUN));
    a.on_event(RunEvent::StepFinished {
        result: step(1, StepStatus::Failed),
    });
    b.on_event(RunEvent::StepFinished {
        result: step(1, StepStatus::Passed),
    });
    a.on_event(finished(RunStatus::Failed, None));
    b.on_event(finished(RunStatus::Passed, None));
    suite
        .finish(RunStatus::Errored, &[("gone", "test", "not found")])
        .unwrap();

    let run = ws.get_run(RUN).unwrap();
    assert_eq!(run.run.status, "errored");
    let mut got: Vec<_> = run
        .tests
        .iter()
        .map(|t| {
            (
                t.row.test_path.as_str(),
                t.row.attempt,
                t.row.status.as_str(),
            )
        })
        .collect();
    got.sort_unstable();
    assert_eq!(
        got,
        [
            ("gone", 1, "errored"),
            ("login", 1, "failed"),
            ("login", 2, "passed")
        ]
    );
}

#[test]
fn passing_run_with_three_steps() {
    let t = tempfile::tempdir().unwrap();
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::StepFinished {
                result: step(1, StepStatus::Passed),
            },
            RunEvent::StepFinished {
                result: step(2, StepStatus::Passed),
            },
            RunEvent::StepFinished {
                result: step(3, StepStatus::Passed),
            },
            finished(RunStatus::Passed, None),
        ],
    );
    let p = t.path();
    assert_eq!(q::<String>(p, "SELECT status FROM runs"), "passed");
    assert!(q::<Option<String>>(p, "SELECT finished_at FROM runs").is_some());
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM run_tests"), 1);
    assert_eq!(q::<String>(p, "SELECT status FROM run_tests"), "passed");
    assert_eq!(q::<i64>(p, "SELECT attempt FROM run_tests"), 1);
    let seqs: String = q(p, "SELECT group_concat(seq||':'||duration_ms||':'||status) FROM (SELECT * FROM step_results ORDER BY seq)");
    assert_eq!(seqs, "1:11:passed,2:12:passed,3:13:passed");
    assert_eq!(
        q::<String>(p, "SELECT action FROM step_results WHERE seq=1"),
        "click"
    );
}

#[test]
fn failing_run_stores_screenshot_file_and_slim_diagnostics() {
    let t = tempfile::tempdir().unwrap();
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    let mut s = step(1, StepStatus::Failed);
    s.error = Some(RunError {
        code: RunErrorCode::ElementNotFound,
        message: "nope".into(),
        expected: None,
        actual: None,
    });
    s.evidence = Some(Evidence {
        screenshot_png_base64: Some(BASE64_STANDARD.encode(&png)),
        url: Some("http://x/".into()),
        dom_snippet: Some("<b>".into()),
        ..Evidence::default()
    });
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::StepFinished { result: s },
            finished(RunStatus::Failed, Some("nope")),
        ],
    );
    let p = t.path();
    assert_eq!(q::<String>(p, "SELECT status FROM runs"), "failed");
    assert_eq!(q::<String>(p, "SELECT error FROM runs"), "nope");
    assert_eq!(q::<String>(p, "SELECT status FROM step_results"), "failed");
    let rel: String = q(p, "SELECT rel_path FROM artifacts");
    let rt: String = q(p, "SELECT id FROM run_tests");
    assert_eq!(rel, format!("{rt}-1.png"));
    assert_eq!(
        q::<i64>(p, "SELECT bytes FROM artifacts"),
        i64::try_from(png.len()).unwrap()
    );
    assert_eq!(
        q::<i64>(
            p,
            "SELECT count(*) FROM artifacts a JOIN step_results s ON s.id=a.step_result_id"
        ),
        1
    );
    assert_eq!(
        std::fs::read(p.join(".noj-test/artifacts").join(&rel)).unwrap(),
        png
    );
    let diag: String = q(p, "SELECT diagnostics_json FROM step_results");
    let v: serde_json::Value = serde_json::from_str(&diag).unwrap();
    assert!(v["screenshotPngBase64"].is_null(), "{diag}");
    assert!(diag.contains("http://x/") && diag.contains("domSnippet"));
    assert!(q::<String>(p, "SELECT error_json FROM step_results").contains("nope"));
}

#[test]
fn retries_make_one_run_test_per_attempt() {
    let t = tempfile::tempdir().unwrap();
    let mut s2 = step(1, StepStatus::Passed);
    s2.attempt = 2;
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::AttemptStarted {
                attempt: 1,
                of: 2,
                data_row: None,
                data_label: None,
            },
            RunEvent::StepFinished {
                result: step(1, StepStatus::Failed),
            },
            RunEvent::AttemptStarted {
                attempt: 2,
                of: 2,
                data_row: None,
                data_label: None,
            },
            RunEvent::StepFinished { result: s2 },
            finished(RunStatus::Passed, None),
        ],
    );
    let p = t.path();
    let tests: String = q(
        p,
        "SELECT group_concat(attempt||':'||status) FROM (SELECT * FROM run_tests ORDER BY attempt)",
    );
    assert_eq!(tests, "1:failed,2:passed");
    assert_eq!(q::<String>(p, "SELECT status FROM runs"), "passed");
    let seqs: String = q(p, "SELECT group_concat(seq) FROM step_results");
    assert_eq!(seqs, "1,1");
}

#[test]
fn cancelled_run() {
    let t = tempfile::tempdir().unwrap();
    record(
        t.path(),
        vec![started(RUN), finished(RunStatus::Cancelled, None)],
    );
    assert_eq!(
        q::<String>(t.path(), "SELECT status FROM runs"),
        "cancelled"
    );
    assert_eq!(
        q::<String>(t.path(), "SELECT status FROM run_tests"),
        "cancelled"
    );
}

#[test]
fn nested_steps_keep_parent_and_test_path() {
    let t = tempfile::tempdir().unwrap();
    let mut c = step(2, StepStatus::Passed);
    c.parent_seq = Some(1);
    c.test_path = "common/login".into();
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::StepFinished {
                result: step(1, StepStatus::Passed),
            },
            RunEvent::StepFinished { result: c },
            finished(RunStatus::Passed, None),
        ],
    );
    let p = t.path();
    assert_eq!(
        q::<i64>(p, "SELECT parent_seq FROM step_results WHERE seq=2"),
        1
    );
    assert_eq!(
        q::<String>(p, "SELECT test_path FROM step_results WHERE seq=2"),
        "common/login"
    );
    assert_eq!(
        q::<Option<i64>>(p, "SELECT parent_seq FROM step_results WHERE seq=1"),
        None
    );
}

#[test]
fn drop_without_finished_marks_interrupted() {
    let t = tempfile::tempdir().unwrap();
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::StepFinished {
                result: step(1, StepStatus::Passed),
            },
        ],
    );
    let p = t.path();
    assert_eq!(q::<String>(p, "SELECT status FROM runs"), "errored");
    assert_eq!(q::<String>(p, "SELECT error FROM runs"), "interrupted");
    assert_eq!(q::<String>(p, "SELECT status FROM run_tests"), "errored");
    assert_eq!(q::<String>(p, "SELECT error FROM run_tests"), "interrupted");
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM step_results"), 1);
    // Reopen: nothing left to mark.
    let ws = open_again(p);
    assert_eq!(ws.history().unwrap().stale_runs_marked(), 0);
}

fn open_again(dir: &Path) -> OpenWorkspace {
    OpenWorkspace::open(
        dir,
        Deps {
            fs: Arc::new(StdFileSystem),
            clock: Arc::new(FixedClock),
        },
    )
    .unwrap()
}

#[test]
fn events_of_another_run_are_ignored() {
    let t = tempfile::tempdir().unwrap();
    record(
        t.path(),
        vec![
            started("OTHER"),
            RunEvent::StepFinished {
                result: step(1, StepStatus::Passed),
            },
            finished(RunStatus::Passed, None),
        ],
    );
    // Without a `Started` of its own, only the drop path runs.
    let p = t.path();
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM run_tests"), 0);
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM step_results"), 0);
}

#[test]
fn undecodable_screenshot_is_omitted() {
    let t = tempfile::tempdir().unwrap();
    let mut s = step(1, StepStatus::Failed);
    s.evidence = Some(Evidence {
        screenshot_png_base64: Some("!!!not base64".into()),
        ..Evidence::default()
    });
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::StepFinished { result: s },
            finished(RunStatus::Failed, None),
        ],
    );
    let p = t.path();
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM artifacts"), 0);
    assert!(q::<String>(p, "SELECT diagnostics_json FROM step_results").contains("\"screenshot\""));
    let n = std::fs::read_dir(p.join(".noj-test/artifacts"))
        .unwrap()
        .count();
    assert_eq!(n, 0);
}

#[test]
fn start_recording_inserts_running_row_synchronously() {
    // Recording on a healthy workspace inserts the running row synchronously.
    let t = tempfile::tempdir().unwrap();
    let ws = open(t.path());
    let rec = ws.start_recording(meta()).unwrap().unwrap();
    assert_eq!(rec.run_id(), RUN);
    assert_eq!(q::<String>(t.path(), "SELECT status FROM runs"), "running");
    drop(rec);
    drop(ws);
}

#[test]
fn thousand_steps_do_not_block_and_all_land() {
    let t = tempfile::tempdir().unwrap();
    let ws = open(t.path());
    let rec = ws.start_recording(meta()).unwrap().unwrap();
    rec.on_event(started(RUN));
    let start = Instant::now();
    for i in 1..=1000 {
        rec.on_event(RunEvent::StepFinished {
            result: step(i, StepStatus::Passed),
        });
    }
    assert!(
        start.elapsed() < Duration::from_millis(200),
        "{:?}",
        start.elapsed()
    );
    let p = t.path().to_path_buf();
    wait_until("1000 rows", || {
        q::<i64>(&p, "SELECT count(*) FROM step_results") == 1000
    });
    rec.on_event(finished(RunStatus::Passed, None));
    drop(rec);
    drop(ws);
    assert_eq!(q::<String>(t.path(), "SELECT status FROM runs"), "passed");
}

#[test]
fn workspace_drop_waits_for_recorder_and_keeps_final_status() {
    let t = tempfile::tempdir().unwrap();
    let ws = open(t.path());
    let rec = ws.start_recording(meta()).unwrap().unwrap();
    rec.on_event(started(RUN));
    let dropper = std::thread::spawn(move || drop(ws));
    // Events keep arriving while the workspace is being dropped.
    rec.on_event(RunEvent::StepFinished {
        result: step(1, StepStatus::Passed),
    });
    rec.on_event(finished(RunStatus::Cancelled, None));
    dropper.join().unwrap();
    drop(rec);
    let p = t.path();
    wait_until("final status", || {
        q::<String>(p, "SELECT status FROM runs") == "cancelled"
    });
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM step_results"), 1);
    assert_eq!(q::<Option<String>>(p, "SELECT error FROM runs"), None);
}

#[test]
fn failed_flush_removes_its_screenshots_and_keeps_the_final_status() {
    let t = tempfile::tempdir().unwrap();
    let shot = |seq| {
        let mut s = step(seq, StepStatus::Failed);
        s.evidence = Some(Evidence {
            screenshot_png_base64: Some(BASE64_STANDARD.encode(b"\x89PNG\r\n\x1a\nx")),
            ..Evidence::default()
        });
        s
    };
    // Same seq twice in one batch: the UNIQUE (run_test_id, seq) insert fails and the batch rolls back.
    record(
        t.path(),
        vec![
            started(RUN),
            RunEvent::StepFinished { result: shot(1) },
            RunEvent::StepFinished { result: shot(1) },
            finished(RunStatus::Failed, Some("boom")),
        ],
    );
    let p = t.path();
    assert_eq!(q::<String>(p, "SELECT status FROM runs"), "failed");
    assert_eq!(q::<String>(p, "SELECT error FROM runs"), "boom");
    assert_eq!(q::<i64>(p, "SELECT count(*) FROM step_results"), 0);
    let left = std::fs::read_dir(p.join(".noj-test/artifacts"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(left, 0, "orphan screenshot files");
}
