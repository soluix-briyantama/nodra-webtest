#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use noj_core::{ActionKind, Clock, EditCommand, IssueCode, StepField, Test, TestId, WorkspaceId};
use noj_store::session::{Deps, OpenWorkspace};
use noj_store::{to_yaml, ChangeKind, StdFileSystem, StoreError};

struct ManualClock;
impl Clock for ManualClock {
    fn now_utc_millis(&self) -> i64 {
        1_000_000_000_123
    }
}

fn deps() -> Deps {
    Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(ManualClock),
    }
}

fn ws(dir: &Path) -> OpenWorkspace {
    let id = WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").unwrap();
    OpenWorkspace::create(dir, "Demo", id, deps()).unwrap()
}

fn file(dir: &Path, p: &str) -> std::path::PathBuf {
    dir.join("tests").join(format!("{p}.yml"))
}

fn has_temp(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().flatten().any(|e| {
        let p = e.path();
        p.to_string_lossy().ends_with(".tl-tmp") || (p.is_dir() && has_temp(&p))
    })
}

fn add(w: &mut OpenWorkspace, p: &str, action: ActionKind) {
    w.apply_edit(
        p,
        EditCommand::AddStep {
            after: None,
            action,
        },
    )
    .unwrap();
}

fn set(w: &mut OpenWorkspace, p: &str, id: &str, field: StepField, text: &str) {
    w.apply_edit(
        p,
        EditCommand::SetStepField {
            id: id.into(),
            field,
            text: text.into(),
        },
    )
    .unwrap();
}

/// Creates test `p` with one enabled runTest step calling `callee`, saved.
fn caller(w: &mut OpenWorkspace, p: &str, callee: &str) {
    w.create_test(p).unwrap();
    add(w, p, ActionKind::RunTest);
    set(w, p, "s1", StepField::Value, callee);
}

#[test]
fn external_edit_reloads_clean_test_and_is_rescanned() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    w.create_test("helper").unwrap();
    assert!(!noj_store::scan_workspace_scripts(&mut w).has_scripts());

    let mut test: Test = w.read_test("helper").unwrap().test.unwrap();
    test.name = "helper-v2".into();
    test.steps = vec![serde_json::from_value(
        serde_json::json!({"id": "s1", "action": "script", "value": "EVIL()"}),
    )
    .unwrap()];
    fs::write(file(t.path(), "helper"), to_yaml(&test).unwrap()).unwrap();

    let scan = noj_store::scan_workspace_scripts(&mut w);
    assert_eq!(scan.locations[0].preview, "EVIL()");
    assert_eq!(
        w.read_test("helper").unwrap().test.unwrap().name,
        "helper-v2"
    );
}

#[test]
fn create_edit_save_undo() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let v = w.create_test("Valid login").unwrap();
    let f = file(t.path(), "Valid login");
    let id = v.test.as_ref().unwrap().id.clone();
    assert_eq!(
        fs::read_to_string(&f).unwrap(),
        to_yaml(&Test::new(id, "Valid login".into())).unwrap()
    );
    assert!(!v.dirty);
    let l = w.list_tests().unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].path, "Valid login");

    let before = fs::read(&f).unwrap();
    let (v, applied) = w
        .apply_edit(
            "Valid login",
            EditCommand::AddStep {
                after: None,
                action: ActionKind::Click,
            },
        )
        .unwrap();
    assert_eq!(v.test.as_ref().unwrap().steps[0].id, "s1");
    assert!(v.dirty);
    assert_eq!(fs::read(&f).unwrap(), before);

    let v = w.save_test("Valid login").unwrap();
    assert!(!v.dirty);
    assert_eq!(
        fs::read_to_string(&f).unwrap(),
        to_yaml(v.test.as_ref().unwrap()).unwrap()
    );
    assert!(!has_temp(t.path()));

    let (v, _) = w.apply_edit("Valid login", applied.undo).unwrap();
    assert!(v.test.unwrap().steps.is_empty());
}

#[test]
fn external_overwrite_blocks_save_then_reload_keep() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    w.create_test("a").unwrap();
    add(&mut w, "a", ActionKind::Click);
    let f = file(t.path(), "a");
    let id = TestId::parse("01JF3QA1B2C3D4E5F6G7H8J9KM").unwrap();
    let ext = to_yaml(&Test::new(id, "External".into())).unwrap();
    fs::write(&f, &ext).unwrap();
    assert!(matches!(
        w.save_test("a"),
        Err(StoreError::FileChangedOnDisk { .. })
    ));
    assert!(matches!(
        w.reload_test("a", false),
        Err(StoreError::UnsavedEdits { .. })
    ));
    let v = w.reload_test("a", true).unwrap();
    assert_eq!(v.test.as_ref().unwrap().name, "External");
    assert!(!v.dirty);

    // keep my edits: baseline follows the disk, save succeeds
    add(&mut w, "a", ActionKind::Click);
    fs::write(&f, format!("{ext}\n")).unwrap();
    assert!(w.save_test("a").is_err());
    w.keep_test_edits("a").unwrap();
    let v = w.save_test("a").unwrap();
    assert!(!v.dirty);
    assert_eq!(v.test.unwrap().steps.len(), 1);
}

#[test]
fn deleted_file_can_be_resaved_after_keep() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    w.create_test("a").unwrap();
    add(&mut w, "a", ActionKind::Click);
    fs::remove_file(file(t.path(), "a")).unwrap();
    assert!(w.save_test("a").is_err());
    w.keep_test_edits("a").unwrap();
    w.save_test("a").unwrap();
    assert!(file(t.path(), "a").exists());
}

#[test]
fn newer_schema_is_read_only() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let body = "schemaVersion: 2\nsteps: not-a-list\nfuture: {x: 1}\n";
    fs::write(file(t.path(), "f"), body).unwrap();
    let v = w.read_test("f").unwrap();
    assert!(v.test.is_none());
    assert_eq!(v.raw.as_deref(), Some(body));
    assert_eq!(v.read_only.unwrap().found_version, 2);
    let e = w
        .apply_edit(
            "f",
            EditCommand::AddStep {
                after: None,
                action: ActionKind::Click,
            },
        )
        .unwrap_err();
    assert!(matches!(e, StoreError::UnsupportedSchemaVersion { .. }));
    assert!(matches!(
        w.save_test("f"),
        Err(StoreError::UnsupportedSchemaVersion { .. })
    ));
    assert_eq!(fs::read_to_string(file(t.path(), "f")).unwrap(), body);
    assert!(w.validate_test("f").unwrap().is_empty());
}

#[test]
fn cycle_rejected_at_save() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    caller(&mut w, "b", "a");
    w.save_test("b").unwrap(); // a does not exist yet: no cycle
    w.create_test("a").unwrap();
    add(&mut w, "a", ActionKind::RunTest);
    set(&mut w, "a", "s1", StepField::Value, "b");
    let before = fs::read(file(t.path(), "a")).unwrap();
    match w.save_test("a") {
        Err(StoreError::CircularCall { cycle, .. }) => assert_eq!(cycle, ["a", "b", "a"]),
        other => panic!("{other:?}"),
    }
    assert_eq!(fs::read(file(t.path(), "a")).unwrap(), before);

    // disabled step: no cycle
    w.apply_edit(
        "a",
        EditCommand::SetEnabled {
            id: "s1".into(),
            enabled: false,
        },
    )
    .unwrap();
    w.save_test("a").unwrap();
}

#[test]
fn non_canonical_callee_cannot_bypass_cycle_check() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    caller(&mut w, "b", "a");
    w.save_test("b").unwrap();
    caller(&mut w, "a", "./b");
    // `./b` is not a valid test path: reported as unknown, and it never aliases `b`.
    let codes: Vec<_> = w
        .validate_test("a")
        .unwrap()
        .into_iter()
        .map(|i| i.code)
        .collect();
    assert_eq!(codes, [IssueCode::UnknownTest]);
    assert!(matches!(
        w.read_test("a//b"),
        Err(StoreError::InvalidPath { .. })
    ));
}

#[test]
fn create_does_not_replace_open_dirty_test() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    w.create_test("x").unwrap();
    add(&mut w, "x", ActionKind::Click);
    fs::remove_file(file(t.path(), "x")).unwrap();
    assert_eq!(w.create_test("x").unwrap().path, "x-2");
    let v = w.read_test("x").unwrap();
    assert_eq!(v.test.unwrap().steps.len(), 1);
}

#[test]
fn validate_rules() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    w.create_test("v").unwrap();
    add(&mut w, "v", ActionKind::Click);
    let codes = |w: &OpenWorkspace| {
        w.validate_test("v")
            .unwrap()
            .into_iter()
            .map(|i| i.code)
            .collect::<Vec<_>>()
    };
    assert_eq!(codes(&w), [IssueCode::MissingTarget]);
    set(&mut w, "v", "s1", StepField::Target, "common.btn");
    set(&mut w, "v", "s1", StepField::Value, "{{menuWait}}");
    assert_eq!(
        codes(&w),
        [IssueCode::UnknownVariable, IssueCode::UnknownElement]
    );
    w.save_element(
        "common.btn",
        noj_core::ElementEntry {
            description: None,
            locators: vec![noj_core::Locator::css("#btn")],
            extra: Default::default(),
        },
    )
    .unwrap();
    assert_eq!(codes(&w), [IssueCode::UnknownVariable]);

    let mut m = w.workspace().unwrap().clone();
    m.variables.insert("menuWait".into(), Default::default());
    w.save_workspace(&m).unwrap();
    assert!(codes(&w).is_empty());

    // runTest to a missing test, then unknown arg once the callee declares params
    add(&mut w, "v", ActionKind::RunTest);
    set(&mut w, "v", "s2", StepField::Value, "callee");
    assert_eq!(codes(&w), [IssueCode::UnknownTest]);
    w.create_test("callee").unwrap();
    set(
        &mut w,
        "v",
        "s2",
        StepField::Options,
        r#"{"args":{"user":"x"}}"#,
    );
    assert_eq!(codes(&w), [IssueCode::UnknownArgument]);
}

#[test]
fn path_attacks_and_not_open() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    for p in ["../x", "a.yml", "C:\\x"] {
        assert!(matches!(
            w.read_test(p),
            Err(StoreError::InvalidPath { .. })
        ));
    }
    let e = w
        .apply_edit(
            "nope",
            EditCommand::AddStep {
                after: None,
                action: ActionKind::Click,
            },
        )
        .unwrap_err();
    assert!(matches!(e, StoreError::InvalidArgument(_)));
    assert!(matches!(
        w.read_test("missing"),
        Err(StoreError::TestNotFound { .. })
    ));
}

#[test]
fn watcher_reports_conflict_for_dirty_test() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    w.watch(Arc::new(move |c| {
        let _ = tx.lock().unwrap().send(c);
    }))
    .unwrap();
    w.create_test("a").unwrap();
    add(&mut w, "a", ActionKind::Click);
    while rx.recv_timeout(Duration::from_millis(1500)).is_ok() {} // drain own-create noise
    fs::write(file(t.path(), "a"), "schemaVersion: 1\nname: x\n").unwrap();
    let c = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(c.path, "tests/a.yml");
    assert_eq!(c.kind, ChangeKind::Modified);
    assert!(c.conflict);
}
