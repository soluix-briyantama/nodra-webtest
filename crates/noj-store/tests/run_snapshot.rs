#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::sync::Arc;

use noj_core::{ActionKind, Clock, EditCommand, TestLoadError, TestSource, WorkspaceId};
use noj_store::session::{Deps, OpenWorkspace};
use noj_store::{StdFileSystem, StoreError};

struct C;
impl Clock for C {
    fn now_utc_millis(&self) -> i64 {
        1_000_000_000_123
    }
}

fn deps() -> Deps {
    Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(C),
    }
}

fn ws(dir: &std::path::Path) -> OpenWorkspace {
    let id = WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").unwrap();
    OpenWorkspace::create(dir, "Demo", id, deps()).unwrap()
}

fn set_manifest(dir: &std::path::Path, extra: &str) {
    let p = dir.join("noj-test.workspace.yml");
    let s = fs::read_to_string(&p).unwrap();
    fs::write(&p, format!("{s}{extra}")).unwrap();
}

#[test]
fn snapshot_carries_unsaved_edits_variables_and_settings() {
    let t = tempfile::tempdir().unwrap();
    drop(ws(t.path()));
    set_manifest(
        t.path(),
        "variables:\n  host: example.test\nsettings:\n  timeoutMs: 2500\n  testIdAttribute: data-qa\n",
    );
    let mut w = OpenWorkspace::open(t.path(), deps()).unwrap();
    let v = w.create_test("a").unwrap();
    w.apply_edit(
        &v.path,
        EditCommand::AddStep {
            after: None,
            action: ActionKind::Click,
        },
    )
    .unwrap();
    let snap = w.run_snapshot(&v.path).unwrap();
    assert_eq!(snap.test.steps.len(), 1, "unsaved edit present");
    assert_eq!(
        snap.variables.get("host").map(String::as_str),
        Some("example.test")
    );
    assert_eq!(snap.default_timeout_ms, 2500);
    assert_eq!(snap.test_id_attribute, "data-qa");
    assert!(snap.workspace_root.is_dir());
}

#[test]
fn snapshot_defaults_without_settings() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let v = w.create_test("a").unwrap();
    let snap = w.run_snapshot(&v.path).unwrap();
    assert_eq!(snap.default_timeout_ms, 10_000);
    assert_eq!(snap.test_id_attribute, "data-testid");
    assert!(snap.variables.is_empty());
}

#[test]
fn snapshot_errors_not_open_and_newer_schema() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    match w.run_snapshot("nope") {
        Err(StoreError::InvalidArgument(m)) => assert_eq!(m, "test is not open: nope"),
        _ => panic!("expected InvalidArgument"),
    }
    fs::write(
        t.path().join("tests/f.yml"),
        "schemaVersion: 99\nsteps: x\n",
    )
    .unwrap();
    w.read_test("f").unwrap();
    assert!(matches!(
        w.run_snapshot("f"),
        Err(StoreError::UnsupportedSchemaVersion { .. })
    ));
}

#[test]
fn fs_test_source_not_found_unreadable_ok() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let v = w.create_test("a").unwrap();
    w.save_test(&v.path).unwrap();
    fs::write(t.path().join("tests/new.yml"), "schemaVersion: 99\n").unwrap();
    fs::write(
        t.path().join("tests/bad.yml"),
        "schemaVersion: 1\nsteps: [[[\n",
    )
    .unwrap();
    let src = w.run_snapshot(&v.path).unwrap().test_source;
    assert!(src.load(&v.path).is_ok());
    assert_eq!(src.load("missing"), Err(TestLoadError::NotFound));
    assert!(matches!(src.load("new"), Err(TestLoadError::Unreadable(_))));
    assert!(matches!(src.load("bad"), Err(TestLoadError::Unreadable(_))));
}

#[test]
fn snapshot_resolves_default_profile_by_name() {
    let t = tempfile::tempdir().unwrap();
    drop(ws(t.path()));
    set_manifest(
        t.path(),
        "settings:\n  defaultProfile: fast\nprofiles:\n  fast:\n    browser: edge\n    headless: true\n",
    );
    let mut w = OpenWorkspace::open(t.path(), deps()).unwrap();
    let v = w.create_test("a").unwrap();
    let snap = w.run_snapshot(&v.path).unwrap();
    assert_eq!(snap.profile_name.as_deref(), Some("fast"));
    assert_eq!(snap.profile.browser.as_deref(), Some("edge"));
    assert_eq!(snap.profile.headless, Some(true));
}

#[test]
fn snapshot_profile_missing_name_errors_and_none_is_default() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let v = w.create_test("a").unwrap();
    let snap = w.run_snapshot(&v.path).unwrap();
    assert_eq!(snap.profile, noj_core::Profile::default());
    assert_eq!(snap.profile_name, None);
    drop(w);
    set_manifest(t.path(), "settings:\n  defaultProfile: ghost\n");
    let mut w = OpenWorkspace::open(t.path(), deps()).unwrap();
    let v = w.create_test("b").unwrap();
    match w.run_snapshot(&v.path) {
        Err(StoreError::InvalidArgument(m)) => {
            assert_eq!(m, "profile ghost is not defined in the workspace")
        }
        _ => panic!("expected InvalidArgument"),
    }
}
