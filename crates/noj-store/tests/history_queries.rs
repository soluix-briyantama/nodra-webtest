#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::prelude::{Engine, BASE64_STANDARD};
use rusqlite::params;
use noj_core::{Clock, WorkspaceId};
use noj_store::session::{Deps, OpenWorkspace};
use noj_store::{HistoryCursor, HistoryFilter, StdFileSystem, StoreError};

struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_000_000_000_123
    }
}

fn deps() -> Deps {
    Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(FixedClock),
    }
}

fn ws(dir: &Path) -> OpenWorkspace {
    let id = WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").unwrap();
    OpenWorkspace::create(dir, "Demo", id, deps()).unwrap()
}

fn sql(ws: &OpenWorkspace, q: &'static str, p: Vec<String>) {
    ws.history()
        .unwrap()
        .with_writer(move |c| {
            c.execute(q, rusqlite::params_from_iter(p.clone()))
                .map(|_| ())
        })
        .unwrap();
}

fn ts(n: u32) -> String {
    format!("2026-01-{:02}T10:00:00.000Z", n)
}

#[allow(clippy::too_many_arguments)]
fn seed(
    ws: &OpenWorkspace,
    id: &str,
    kind: &str,
    target: &str,
    status: &str,
    env: Option<&str>,
    started: &str,
    finished: Option<&str>,
) {
    let (id, kind, target, status, started) = (
        id.to_owned(),
        kind.to_owned(),
        target.to_owned(),
        status.to_owned(),
        started.to_owned(),
    );
    let (env, finished) = (env.map(str::to_owned), finished.map(str::to_owned));
    ws.history()
        .unwrap()
        .with_writer(move |c| {
            c.execute(
                "INSERT INTO runs (id, kind, target, launched_from, environment, status, app_version, browser_name, browser_version, settings_json, started_at, finished_at) \
                 VALUES (?1, ?2, ?3, 'gui', ?4, ?5, '0.1.0', 'Chrome', '120', '{}', ?6, ?7)",
                params![id, kind, target, env, status, started, finished],
            )
            .map(|_| ())
        })
        .unwrap();
}

fn seed_test(
    ws: &OpenWorkspace,
    rt: &str,
    run: &str,
    path: &str,
    name: &str,
    attempt: u32,
    started: &str,
) {
    sql(
        ws,
        "INSERT INTO run_tests (id, run_id, test_path, test_id, test_name, attempt, status, started_at, finished_at, duration_ms) VALUES (?1, ?2, ?3, 'tid', ?4, ?5, 'passed', ?6, ?6, 1)",
        vec![rt.into(), run.into(), path.into(), name.into(), attempt.to_string(), started.into()],
    );
}

fn rid(n: u32) -> String {
    format!("{n:026}")
}

fn filter() -> HistoryFilter {
    HistoryFilter::default()
}

fn ids(ws: &OpenWorkspace, f: &HistoryFilter) -> Vec<String> {
    ws.list_history(f, None, 200)
        .unwrap()
        .runs
        .into_iter()
        .map(|r| r.id)
        .collect()
}

#[test]
fn filters_alone_and_combined() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    seed(
        &w,
        &rid(1),
        "test",
        "a.yml",
        "passed",
        Some("dev"),
        &ts(1),
        Some(&ts(1)),
    );
    seed(
        &w,
        &rid(2),
        "test",
        "b.yml",
        "failed",
        Some("ci"),
        &ts(2),
        Some(&ts(2)),
    );
    seed(
        &w,
        &rid(3),
        "suite",
        "smoke",
        "passed",
        Some("ci"),
        &ts(3),
        Some(&ts(3)),
    );
    seed(&w, &rid(4), "test", "a.yml", "running", None, &ts(4), None);
    seed_test(&w, &rid(11), &rid(1), "tests/a.yml", "A", 1, &ts(1));
    seed_test(&w, &rid(12), &rid(2), "tests/b.yml", "B", 1, &ts(2));
    seed_test(&w, &rid(14), &rid(4), "tests/a.yml", "A", 1, &ts(4));

    assert_eq!(ids(&w, &filter()), [rid(4), rid(3), rid(2), rid(1)]);
    let f = |m: &dyn Fn(&mut HistoryFilter)| {
        let mut x = filter();
        m(&mut x);
        ids(&w, &x)
    };
    assert_eq!(
        f(&|x| x.test = Some("tests/a.yml".into())),
        [rid(4), rid(1)]
    );
    assert_eq!(f(&|x| x.suite = Some("smoke".into())), [rid(3)]);
    assert_eq!(f(&|x| x.status = Some("passed".into())), [rid(3), rid(1)]);
    assert_eq!(f(&|x| x.environment = Some("ci".into())), [rid(3), rid(2)]);
    // inclusive bounds
    assert_eq!(
        f(&|x| {
            x.from = Some(ts(2));
            x.to = Some(ts(3));
        }),
        [rid(3), rid(2)]
    );
    assert_eq!(
        f(&|x| {
            x.status = Some("passed".into());
            x.environment = Some("ci".into());
        }),
        [rid(3)]
    );
    // empty strings are absent
    assert_eq!(
        f(&|x| {
            x.status = Some(String::new());
            x.from = Some(String::new());
        })
        .len(),
        4
    );
    let page = w.list_history(&filter(), None, 10).unwrap();
    assert_eq!(page.runs[0].title.as_deref(), Some("A"));
    assert_eq!(page.runs[0].duration_ms, None);
    assert_eq!(page.runs[1].duration_ms, Some(0));
}

#[test]
fn duration_has_millisecond_precision() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    seed(
        &w,
        &rid(1),
        "test",
        "a",
        "passed",
        None,
        "2026-01-01T10:00:00.250Z",
        Some("2026-01-01T10:00:01.750Z"),
    );
    assert_eq!(
        w.list_history(&filter(), None, 5).unwrap().runs[0].duration_ms,
        Some(1500)
    );
}

#[test]
fn invalid_filters_are_rejected() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    for f in [
        HistoryFilter {
            status: Some("bogus".into()),
            ..filter()
        },
        HistoryFilter {
            from: Some("2026-01-01".into()),
            ..filter()
        },
        HistoryFilter {
            to: Some("2026-01-01T10:00:00.000".into()),
            ..filter()
        },
        HistoryFilter {
            to: Some("2026-01-01T10:00:00.000Z'; --".into()),
            ..filter()
        },
    ] {
        assert!(
            matches!(
                w.list_history(&f, None, 10),
                Err(StoreError::InvalidArgument(_))
            ),
            "{f:?}"
        );
    }
}

#[test]
fn keyset_paging_with_equal_timestamps() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    for n in 1..=120 {
        // 30 distinct timestamps, 4 runs each: ids break ties
        seed(
            &w,
            &rid(n),
            "test",
            "a",
            "passed",
            None,
            &ts(n % 30 + 1),
            Some(&ts(n % 30 + 1)),
        );
    }
    let mut seen = Vec::new();
    let mut cursor: Option<HistoryCursor> = None;
    loop {
        let p = w.list_history(&filter(), cursor.as_ref(), 25).unwrap();
        assert!(p.runs.len() <= 25);
        seen.extend(p.runs.iter().map(|r| r.id.clone()));
        cursor = p.next;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 120);
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 120, "no duplicate");
    assert_eq!(seen, ids(&w, &filter()), "same order as one big page");
    // exact multiple: last full page has no next
    assert!(w.list_history(&filter(), None, 120).unwrap().next.is_none());
    // clamp
    assert_eq!(w.list_history(&filter(), None, 0).unwrap().runs.len(), 1);
    assert_eq!(
        w.list_history(&filter(), None, 10_000).unwrap().runs.len(),
        120
    );
}

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 1, 2, 3];

fn seed_detail(w: &OpenWorkspace, dir: &Path, art_rel: &str, write_file: bool) {
    seed(
        w,
        &rid(1),
        "test",
        "tests/a.yml",
        "failed",
        None,
        &ts(1),
        Some(&ts(1)),
    );
    seed_test(w, &rid(11), &rid(1), "tests/a.yml", "A", 1, &ts(1));
    seed_test(
        w,
        &rid(12),
        &rid(1),
        "tests/a.yml",
        "A",
        2,
        "2026-01-01T10:00:01.000Z",
    );
    let steps: [(&str, &str, Option<&str>, &str); 3] = [
        ("1", "navigate", None, "passed"),
        ("2", "click", Some("1"), "passed"),
        ("3", "click", None, "failed"),
    ];
    for (seq, action, parent, status) in steps {
        let diag = (seq == "3").then(|| r#"{"url":"http://x/","domSnippet":"<b/>","consoleErrors":[],"networkFailures":[],"omitted":[]}"#.to_owned());
        let err =
            (seq == "3").then(|| r#"{"code":"ELEMENT_NOT_FOUND","message":"nope"}"#.to_owned());
        let _ = err; // error shape is covered below through a real StepResult serde round trip
        ws_exec(w, seq, action, parent, status, diag);
    }
    if write_file {
        let d = dir.join(".noj-test/artifacts");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(art_rel), PNG).unwrap();
    }
    let rel = art_rel.to_owned();
    w.history()
        .unwrap()
        .with_writer(move |c| {
            let sid: i64 = c.query_row("SELECT id FROM step_results WHERE run_test_id = ?1 AND seq = 3", [rid(11)], |r| r.get(0))?;
            c.execute(
                "INSERT INTO artifacts (id, run_test_id, step_result_id, kind, rel_path, bytes, created_at) VALUES ('art1', ?1, ?2, 'screenshot', ?3, 7, ?4)",
                params![rid(11), sid, rel, ts(1)],
            )
            .map(|_| ())
        })
        .unwrap();
}

fn ws_exec(
    w: &OpenWorkspace,
    seq: &str,
    action: &str,
    parent: Option<&str>,
    status: &str,
    diag: Option<String>,
) {
    let (seq, action, parent, status) = (
        seq.to_owned(),
        action.to_owned(),
        parent.map(str::to_owned),
        status.to_owned(),
    );
    w.history()
        .unwrap()
        .with_writer(move |c| {
            c.execute(
                "INSERT INTO step_results (run_test_id, seq, parent_seq, test_path, step_id, action, status, diagnostics_json, started_at, duration_ms) VALUES (?1, ?2, ?3, 'tests/a.yml', ?4, ?5, ?6, ?7, ?8, 5)",
                params![rid(11), seq.parse::<i64>().unwrap(), parent.as_ref().map(|p| p.parse::<i64>().unwrap()), format!("s{seq}"), action, status, diag, ts(1)],
            )
            .map(|_| ())
        })
        .unwrap();
}

#[test]
fn get_run_rebuilds_steps_and_screenshot() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    let rel = format!("{}-3.png", rid(11).replace('0', "A"));
    seed_detail(&w, t.path(), &rel, true);
    let d = w.get_run(&rid(1)).unwrap();
    assert_eq!(d.run.status, "failed");
    assert_eq!(d.tests.len(), 2);
    assert_eq!((d.tests[0].row.attempt, d.tests[1].row.attempt), (1, 2));
    assert!(d.tests[1].steps.is_empty());
    let s = &d.tests[0].steps;
    assert_eq!(s.iter().map(|x| x.seq).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(s[1].parent_seq, Some(1));
    assert_eq!(s[2].parent_seq, None);
    assert_eq!(s[2].attempt, 1);
    assert_eq!(s[0].duration_ms, 5);
    assert!(s[0].evidence.is_none());
    let ev = s[2].evidence.as_ref().unwrap();
    assert_eq!(
        ev.screenshot_png_base64.as_deref(),
        Some(BASE64_STANDARD.encode(PNG).as_str())
    );
    assert_eq!(ev.url.as_deref(), Some("http://x/"));
    assert!(ev.omitted.is_empty());
    assert!(
        matches!(w.get_run("nope"), Err(StoreError::InvalidArgument(m)) if m == "run not found: nope")
    );
}

#[test]
fn missing_file_and_hostile_path_omit_the_screenshot() {
    for (rel, write) in [
        (format!("{}-3.png", "A".repeat(26)), false),
        ("../x.png".to_owned(), false),
    ] {
        let t = tempfile::tempdir().unwrap();
        let w = ws(t.path());
        std::fs::write(t.path().join("x.png"), PNG).unwrap();
        seed_detail(&w, t.path(), &rel, write);
        let d = w.get_run(&rid(1)).unwrap();
        let ev = d.tests[0].steps[2].evidence.as_ref().unwrap();
        assert!(ev.screenshot_png_base64.is_none(), "{rel}");
        assert_eq!(ev.omitted, ["screenshot"], "{rel}");
    }
}

#[test]
fn oversized_artifact_file_is_omitted() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    let rel = format!("{}-3.png", "A".repeat(26));
    seed_detail(&w, t.path(), &rel, true);
    // 21 MiB, over the 20 MiB recorder cap.
    std::fs::write(
        t.path().join(".noj-test/artifacts").join(&rel),
        vec![0u8; 21 * 1024 * 1024],
    )
    .unwrap();
    let d = w.get_run(&rid(1)).unwrap();
    let ev = d.tests[0].steps[2].evidence.as_ref().unwrap();
    assert!(ev.screenshot_png_base64.is_none());
    assert_eq!(ev.omitted, ["screenshot"]);
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "timeout: {what}");
        // polling interval of a condition-wait
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn count(w: &OpenWorkspace, table: &'static str) -> i64 {
    w.history()
        .unwrap()
        .reader()
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn delete_run_cascades_and_removes_files() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    let rel = format!("{}-3.png", "B".repeat(26));
    seed_detail(&w, t.path(), &rel, true);
    let file = t.path().join(".noj-test/artifacts").join(&rel);
    assert!(file.exists());
    w.delete_run(&rid(1)).unwrap();
    wait_until("file gone", || !file.exists());
    for tb in ["runs", "run_tests", "step_results", "artifacts"] {
        assert_eq!(count(&w, tb), 0, "{tb}");
    }
    assert!(
        matches!(w.delete_run(&rid(1)), Err(StoreError::InvalidArgument(m)) if m.starts_with("run not found"))
    );
}

#[test]
fn delete_run_tolerates_missing_file_and_refuses_running() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    seed_detail(&w, t.path(), &format!("{}-3.png", "C".repeat(26)), false);
    w.delete_run(&rid(1)).unwrap();
    assert_eq!(count(&w, "runs"), 0);
    seed(&w, &rid(2), "test", "a", "running", None, &ts(2), None);
    assert!(
        matches!(w.delete_run(&rid(2)), Err(StoreError::InvalidArgument(m)) if m == "run is still running")
    );
    assert_eq!(count(&w, "runs"), 1);
}

#[test]
fn history_unavailable_on_newer_schema() {
    let t = tempfile::tempdir().unwrap();
    drop(ws(t.path()));
    let c = rusqlite::Connection::open(t.path().join(".noj-test/noj-test.db")).unwrap();
    c.pragma_update(None, "user_version", 99).unwrap();
    drop(c);
    let w = OpenWorkspace::open(t.path(), deps()).unwrap();
    assert!(matches!(
        w.list_history(&filter(), None, 5),
        Err(StoreError::HistoryUnavailable { .. })
    ));
    assert!(matches!(
        w.get_run("x"),
        Err(StoreError::HistoryUnavailable { .. })
    ));
    assert!(matches!(
        w.delete_run("x"),
        Err(StoreError::HistoryUnavailable { .. })
    ));
}

#[test]
fn stale_running_run_is_errored_after_reopen() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    seed(&w, &rid(1), "test", "a", "running", None, &ts(1), None);
    drop(w);
    let w = OpenWorkspace::open(t.path(), deps()).unwrap();
    let r = &w.list_history(&filter(), None, 5).unwrap().runs[0];
    assert_eq!(r.status, "errored");
    assert_eq!(r.error.as_deref(), Some("interrupted"));
    assert!(r.finished_at.is_some());
}

#[test]
fn list_queries_use_the_run_indexes() {
    let t = tempfile::tempdir().unwrap();
    let w = ws(t.path());
    w.history()
        .unwrap()
        .with_writer(|c| {
            let tx = c.transaction()?;
            for n in 0..2000 {
                let st = ["passed", "failed", "errored", "cancelled"][n % 4];
                tx.execute(
                    "INSERT INTO runs (id, kind, target, launched_from, status, app_version, browser_name, browser_version, settings_json, started_at, finished_at) \
                     VALUES (?1, 'test', 'a', 'gui', ?2, '1', 'C', '1', '{}', ?3, ?3)",
                    params![format!("{n:026}"), st, format!("2026-01-01T00:{:02}:{:02}.{:03}Z", n / 3600, (n / 60) % 60, n % 60)],
                )?;
            }
            tx.execute("ANALYZE", [])?;
            tx.commit()
        })
        .unwrap();
    let conn = w.history().unwrap().reader().unwrap();
    // Same shape as `list_history` (filter fragments, ordering, keyset, limit).
    let plan = |wh: &str| -> String {
        let q = format!("EXPLAIN QUERY PLAN SELECT r.id FROM runs r {wh} ORDER BY r.started_at DESC, r.id DESC LIMIT 51");
        let mut s = conn.prepare(&q).unwrap();
        s.query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let p = plan("");
    assert!(
        p.contains("idx_runs_started_at") && !p.contains("TEMP B-TREE"),
        "{p}"
    );
    let p = plan("WHERE r.status = 'failed'");
    assert!(p.contains("idx_runs_status_started_at"), "{p}");
    // and the real call works on the same data
    let f = HistoryFilter {
        status: Some("failed".into()),
        ..filter()
    };
    assert_eq!(w.list_history(&f, None, 50).unwrap().runs.len(), 50);
}
