//! Wave 2 (E07 S04-S06 + OP-5): HTML/JUnit/JSON report generation & retention pruning.
#![allow(clippy::unwrap_used)]
use std::sync::Arc;

use noj_core::run::{
    ConsoleEntry, Evidence, NetworkFailure, RunError, RunErrorCode, RunEvent, RunStatus,
    StepResult, StepStatus,
};
use noj_core::testcase::ActionKind;
use noj_core::{Clock, RunObserver, WorkspaceId, SECRET_MASK};
use noj_store::{
    export_report, new_run_id, render_report, Deps, HistoryFilter, LaunchedFrom, OpenWorkspace,
    ReportFormat, RunKind, RunMeta, StdFileSystem,
};

struct StepClock(std::sync::atomic::AtomicI64);
impl StepClock {
    fn new(start: i64) -> Self {
        Self(std::sync::atomic::AtomicI64::new(start))
    }
}
impl Clock for StepClock {
    fn now_utc_millis(&self) -> i64 {
        self.0.fetch_add(1000, std::sync::atomic::Ordering::SeqCst)
    }
}

fn record_run(
    ws: &OpenWorkspace,
    run_id: &str,
    status: RunStatus,
    finish: bool,
    with_video: bool,
    screenshot_b64: Option<&str>,
) {
    let meta = RunMeta {
        run_id: run_id.to_owned(),
        kind: RunKind::Test,
        target: "login".into(),
        launched_from: LaunchedFrom::Cli,
        environment: Some("staging".into()),
        profile: Some("chrome".into()),
        app_version: "0.2.0".into(),
        browser_name: "Chrome".into(),
        browser_version: "131.0".into(),
        settings_json: "{}".into(),
        test_id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
        test_name: "Login flow".into(),
    };
    let rec = ws.start_recording(meta).unwrap().unwrap();
    rec.on_event(RunEvent::Started {
        run_id: run_id.to_owned(),
        test_path: "login".into(),
        test_name: "Login flow".into(),
        started_at: "2026-12-20T10:00:00.000Z".into(),
        total_steps: 1,
    });
    let evidence = screenshot_b64.map(|b64| Evidence {
        url: Some("https://app.local/login".into()),
        screenshot_png_base64: Some(b64.to_owned()),
        dom_snippet: Some("<button>Sign in</button>".into()),
        console_errors: vec![ConsoleEntry {
            level: "error".into(),
            text: format!("Auth failed for {SECRET_MASK}"),
        }],
        network_failures: vec![NetworkFailure {
            url: "https://app.local/api/login".into(),
            status: Some(401),
            reason: "Unauthorized".into(),
            request_headers: None,
            response_headers: None,
        }],
        omitted: vec![],
        visual_diff: None,
        ..Evidence::default()
    });
    rec.on_event(RunEvent::StepFinished {
        result: StepResult {
            seq: 1,
            parent_seq: None,
            test_path: "login".into(),
            step_id: "s1".into(),
            action: ActionKind::Click,
            status: if status == RunStatus::Passed {
                StepStatus::Passed
            } else {
                StepStatus::Failed
            },
            soft: false,
            locator: None,
            error: if status == RunStatus::Passed {
                None
            } else {
                Some(RunError {
                    code: RunErrorCode::AssertionFailed,
                    message: format!("Expected dashboard, got {SECRET_MASK}"),
                    expected: None,
                    actual: None,
                })
            },
            evidence,
            started_at: "2026-12-20T10:00:01.000Z".into(),
            duration_ms: 120,
            attempt: 1,
            primary_locator: None,
            element_key: None,
            heal_candidates: Vec::new(),
        },
    });
    if with_video {
        let rel = format!(".noj-test/artifacts/{run_id}-video.mp4");
        let abs = ws.canonical_root().join(&rel);
        std::fs::write(&abs, b"fake-mp4-bytes").unwrap();
        rec.on_event(RunEvent::ArtifactRecorded {
            artifact_kind: "video".into(),
            rel_path: rel,
            mime: "video/mp4".into(),
            byte_size: 14,
        });
    }
    if finish {
        rec.on_event(RunEvent::Finished {
            status,
            error: None,
            attempts: 1,
            duration_ms: 150,
        });
        drop(rec);
        // Drop does not join the recorder thread: wait until the final status is written.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while ws.get_run(run_id).unwrap().run.status == "running" {
            assert!(
                std::time::Instant::now() < deadline,
                "run {run_id} never finished"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let downloads = ws
            .canonical_root()
            .join(format!(".noj-test/downloads/{run_id}-t"));
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::write(downloads.join("f.txt"), b"x").unwrap();
    } else {
        // Keep the run in `running` state by leaking/forgetting? No, dropping marks it interrupted;
        // instead update status back to 'running' after flushing via history store if needed.
        // Better: just keep `rec` alive? We'll test `running` via a separate helper in the test!
        std::mem::forget(rec);
    }
}

#[test]
fn reports_html_junit_json_are_offline_escaped_and_masked() {
    let tmp = tempfile::tempdir().unwrap();
    let ws_id = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(StepClock::new(1_700_000_000_000)),
    };
    let ws = OpenWorkspace::create(tmp.path(), "RepWs", ws_id, deps).unwrap();

    let run_id = new_run_id().unwrap();
    // 1x1 transparent PNG base64
    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
    record_run(&ws, &run_id, RunStatus::Failed, true, true, Some(png_b64));

    let detail = ws.get_run(&run_id).unwrap();
    assert!(detail.video_rel_path.is_some());

    let html = render_report(&detail, ReportFormat::Html);
    assert!(html.contains("data:image/png;base64,"));
    assert!(html.contains(SECRET_MASK));
    assert!(html.contains("<video controls"));
    assert!(!html.contains("<script src="));
    assert!(!html.contains("<link rel=\"stylesheet\" href=\"http"));

    let junit = render_report(&detail, ReportFormat::Junit);
    assert!(junit.contains("<testsuite"));
    assert!(junit.contains("<testcase"));
    assert!(junit.contains("<failure"));
    assert!(junit.contains(SECRET_MASK));

    let json_path = tmp.path().join("out/report.json");
    export_report(&detail, ReportFormat::Json, &json_path, &StdFileSystem).unwrap();
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert_eq!(parsed["run"]["id"], run_id);
}

#[test]
fn retention_prunes_oldest_finished_runs_and_artifact_files_preserving_running() {
    let tmp = tempfile::tempdir().unwrap();
    let ws_id = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(StepClock::new(1_700_000_000_000)),
    };
    let ws = OpenWorkspace::create(tmp.path(), "RetWs", ws_id, deps).unwrap();

    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
    let mut finished_ids = Vec::new();
    for _ in 0..5 {
        let id = new_run_id().unwrap();
        record_run(&ws, &id, RunStatus::Failed, true, true, Some(png_b64));
        finished_ids.push(id);
    }

    // Create 1 active `running` run (keep recorder alive during prune!)
    let running_id = new_run_id().unwrap();
    let active_rec = ws
        .start_recording(RunMeta {
            run_id: running_id.clone(),
            kind: RunKind::Test,
            target: "login".into(),
            launched_from: LaunchedFrom::Gui,
            environment: None,
            profile: None,
            app_version: "0.2.0".into(),
            browser_name: "Chrome".into(),
            browser_version: "131.0".into(),
            settings_json: "{}".into(),
            test_id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
            test_name: "Active run".into(),
        })
        .unwrap()
        .unwrap();

    let report = ws.prune_runs(2).unwrap();
    assert_eq!(report.runs_deleted, 3);
    assert!(
        report.files_deleted >= 6,
        "expected 3 png + 3 mp4 deleted, got {}",
        report.files_deleted
    );

    let page = ws
        .list_history(&HistoryFilter::default(), None, 50)
        .unwrap();
    assert_eq!(page.runs.len(), 3, "2 newest finished + 1 running");
    let remaining: Vec<&str> = page.runs.iter().map(|r| r.id.as_str()).collect();
    assert!(remaining.contains(&running_id.as_str()));
    assert!(remaining.contains(&finished_ids[3].as_str()));
    assert!(remaining.contains(&finished_ids[4].as_str()));
    for (i, id) in finished_ids.iter().enumerate() {
        let dir = ws
            .canonical_root()
            .join(format!(".noj-test/downloads/{id}-t"));
        assert_eq!(dir.exists(), i >= 3, "downloads of run {i}");
    }

    for old_id in &finished_ids[0..3] {
        assert!(
            !ws.canonical_root()
                .join(format!(".noj-test/artifacts/{old_id}-video.mp4"))
                .exists(),
            "old video should be removed"
        );
    }
    drop(active_rec);
}
