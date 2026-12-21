#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use noj_core::{Clock, ErrorCode, WorkspaceId};
use noj_store::manifest::{LAYOUT_DIRS, MANIFEST_FILE};
use noj_store::session::{Deps, HistoryStatus, OpenWorkspace};
use noj_store::{to_yaml, StdFileSystem, StoreError};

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

fn id() -> WorkspaceId {
    WorkspaceId::parse("01JF3Q8Y2K7M5N9R4T6V8W0XZB").unwrap()
}

fn created(dir: &Path) -> OpenWorkspace {
    OpenWorkspace::create(dir, "Demo", id(), deps()).unwrap()
}

fn manifest(dir: &Path) -> std::path::PathBuf {
    dir.join(MANIFEST_FILE)
}

fn has_temp(dir: &Path) -> bool {
    walk(dir)
}
fn walk(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().flatten().any(|e| {
        let p = e.path();
        p.to_string_lossy().ends_with(".tl-tmp") || (p.is_dir() && walk(&p))
    })
}

#[test]
fn create_builds_layout_and_golden_manifest() {
    let t = tempfile::tempdir().unwrap();
    let ws = created(t.path());
    for d in LAYOUT_DIRS {
        assert!(t.path().join(d).is_dir(), "{d}");
    }
    assert_eq!(
        fs::read(t.path().join(".noj-test/.gitignore")).unwrap(),
        b"*\n"
    );
    let golden = fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/workspace-minimal.yml"
    ))
    .unwrap();
    assert_eq!(fs::read(manifest(t.path())).unwrap(), golden);
    let conn = rusqlite::Connection::open_with_flags(
        t.path().join(".noj-test/noj-test.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let v: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 4);
    assert_eq!(ws.info().history, HistoryStatus::Ready);
}

#[test]
fn create_twice_fails() {
    let t = tempfile::tempdir().unwrap();
    drop(created(t.path()));
    let e = OpenWorkspace::create(t.path(), "Demo", id(), deps())
        .err()
        .unwrap();
    assert!(matches!(e, StoreError::WorkspaceExists { .. }));
}

#[test]
fn create_rejects_bad_names() {
    let t = tempfile::tempdir().unwrap();
    let e = OpenWorkspace::create(t.path(), "  ", id(), deps())
        .err()
        .unwrap();
    assert!(matches!(e, StoreError::InvalidArgument(_)));
}

#[test]
fn open_without_marker_is_not_a_workspace() {
    let t = tempfile::tempdir().unwrap();
    let e = OpenWorkspace::open(t.path(), deps()).err().unwrap();
    assert!(matches!(e, StoreError::NotAWorkspace { .. }));
}

#[test]
fn open_after_create_roundtrips() {
    let t = tempfile::tempdir().unwrap();
    drop(created(t.path()));
    let ws = OpenWorkspace::open(t.path(), deps()).unwrap();
    let i = ws.info();
    assert_eq!(i.name, "Demo");
    assert_eq!(i.id, Some(id()));
    assert_eq!(i.read_only, None);
    assert_eq!(i.history, HistoryStatus::Ready);
    assert!(ws.workspace().is_some() && ws.history().is_some());
}

#[test]
fn newer_schema_opens_read_only_with_zero_writes() {
    let t = tempfile::tempdir().unwrap();
    let body = "schemaVersion: 2\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: X\nweird: [1, 2]\n";
    fs::write(manifest(t.path()), body).unwrap();
    let mut ws = OpenWorkspace::open(t.path(), deps()).unwrap();
    let ro = ws.info().read_only.unwrap();
    assert_eq!((ro.found_version, ro.supported_version), (2, 1));
    assert_eq!(ws.info().name, "X");
    assert!(ws.workspace().is_none());
    let w = noj_core::Workspace::new(id(), "Y".into());
    let e = ws.save_workspace(&w).err().unwrap();
    assert!(matches!(
        e,
        StoreError::UnsupportedSchemaVersion {
            found: 2,
            supported: 1,
            ..
        }
    ));
    assert_eq!(fs::read_to_string(manifest(t.path())).unwrap(), body);
    assert!(!t.path().join(".noj-test").exists());
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
}

#[test]
fn save_then_reread_matches_and_leaves_no_temp() {
    let t = tempfile::tempdir().unwrap();
    let mut ws = created(t.path());
    let mut w = ws.workspace().unwrap().clone();
    w.name = "Renamed".into();
    w.variables.insert("b".into(), "2".into());
    w.variables.insert("a".into(), "1".into());
    ws.save_workspace(&w).unwrap();
    assert_eq!(
        fs::read_to_string(manifest(t.path())).unwrap(),
        to_yaml(&w).unwrap()
    );
    assert_eq!(ws.info().name, "Renamed");
    assert!(!has_temp(t.path()));
    // a second save works: baseline followed our own write
    ws.save_workspace(&w).unwrap();
}

#[test]
fn external_edit_blocks_save_reload_and_keep_flow() {
    let t = tempfile::tempdir().unwrap();
    let mut ws = created(t.path());
    let ext = "schemaVersion: 1\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: External\n";
    fs::write(manifest(t.path()), ext).unwrap();
    let w = ws.workspace().unwrap().clone();
    let e = ws.save_workspace(&w).err().unwrap();
    assert!(matches!(e, StoreError::FileChangedOnDisk { .. }));

    ws.set_dirty(MANIFEST_FILE, true);
    let e = ws.reload_file(MANIFEST_FILE, false).err().unwrap();
    assert!(matches!(e, StoreError::UnsavedEdits { .. }));
    // keep edits, then save succeeds and overwrites the external text
    ws.keep_edits(MANIFEST_FILE).unwrap();
    ws.save_workspace(&w).unwrap();
    assert_eq!(
        fs::read_to_string(manifest(t.path())).unwrap(),
        to_yaml(&w).unwrap()
    );

    fs::write(manifest(t.path()), ext).unwrap();
    ws.set_dirty(MANIFEST_FILE, true);
    let info = ws.reload_file(MANIFEST_FILE, true).unwrap();
    assert_eq!(info.name, "External");
    // dirty cleared: plain reload works now
    ws.reload_file(MANIFEST_FILE, false).unwrap();
}

#[test]
fn reload_flips_read_only_both_ways() {
    let t = tempfile::tempdir().unwrap();
    let mut ws = created(t.path());
    fs::write(manifest(t.path()), "schemaVersion: 5\nname: N\n").unwrap();
    let i = ws.reload_file(MANIFEST_FILE, false).unwrap();
    assert_eq!(i.read_only.unwrap().found_version, 5);
    fs::write(
        manifest(t.path()),
        "schemaVersion: 1\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: Back\n",
    )
    .unwrap();
    let i = ws.reload_file(MANIFEST_FILE, false).unwrap();
    assert_eq!(
        (i.read_only, i.history, i.name),
        (None, HistoryStatus::Ready, "Back".into())
    );
}

#[test]
fn reload_rejects_path_attack_and_unknown_file() {
    let t = tempfile::tempdir().unwrap();
    let mut ws = created(t.path());
    let e = ws.reload_file("../x", false).err().unwrap();
    assert!(matches!(e, StoreError::InvalidPath { .. }));
    let e = ws.reload_file("tests/a.yml", false).err().unwrap();
    assert!(matches!(e, StoreError::InvalidArgument(_)));
}

#[test]
fn watcher_ignores_own_save_but_reports_external_write() {
    let t = tempfile::tempdir().unwrap();
    let mut ws = created(t.path());
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    ws.watch(Arc::new(move |c| {
        let _ = tx.lock().unwrap().send(c);
    }))
    .unwrap();
    let mut w = ws.workspace().unwrap().clone();
    w.name = "Own".into();
    ws.save_workspace(&w).unwrap();
    // the one allowed fixed wait: 5 debounce windows
    assert!(rx.recv_timeout(Duration::from_millis(1500)).is_err());
    fs::write(
        manifest(t.path()),
        "schemaVersion: 1\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: Ext\n",
    )
    .unwrap();
    let c = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(c.path, MANIFEST_FILE);
    assert!(!c.conflict);
}

#[test]
fn open_removes_stale_temp() {
    let t = tempfile::tempdir().unwrap();
    drop(created(t.path()));
    let tmp = t.path().join("tests/.x.yml.1-0.tl-tmp");
    fs::write(&tmp, "half").unwrap();
    drop(OpenWorkspace::open(t.path(), deps()).unwrap());
    assert!(!tmp.exists());
}

#[test]
fn corrupt_db_degrades_history_only() {
    let t = tempfile::tempdir().unwrap();
    drop(created(t.path()));
    fs::write(t.path().join(".noj-test/noj-test.db"), vec![0xABu8; 4096]).unwrap();
    let _ = fs::remove_file(t.path().join(".noj-test/noj-test.db-wal"));
    let _ = fs::remove_file(t.path().join(".noj-test/noj-test.db-shm"));
    let ws = OpenWorkspace::open(t.path(), deps()).unwrap();
    match ws.info().history {
        HistoryStatus::Unavailable { code, .. } => {
            assert!(
                matches!(code, ErrorCode::Corrupt | ErrorCode::HistoryUnavailable),
                "{code:?}"
            )
        }
        HistoryStatus::Ready => panic!("expected unavailable"),
    }
    assert!(ws.history().is_none());
}

/// Directory link that works without privileges: junction on Windows, symlink on unix.
fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

#[test]
fn history_failure_never_fails_open() {
    let t = tempfile::tempdir().unwrap();
    drop(created(t.path()));
    fs::remove_dir_all(t.path().join(".noj-test")).unwrap();
    fs::write(t.path().join(".noj-test"), "file").unwrap();
    let ws = OpenWorkspace::open(t.path(), deps()).unwrap();
    assert!(matches!(
        ws.info().history,
        HistoryStatus::Unavailable { .. }
    ));
    assert!(ws.history().is_none());
}

#[test]
fn state_dir_link_escape_writes_nothing_outside() {
    let t = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    drop(created(t.path()));
    fs::remove_dir_all(t.path().join(".noj-test")).unwrap();
    if !link_dir(out.path(), &t.path().join(".noj-test")) {
        return; // cannot create a link on this machine
    }
    let ws = OpenWorkspace::open(t.path(), deps()).unwrap();
    assert!(matches!(
        ws.info().history,
        HistoryStatus::Unavailable { .. }
    ));
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn manifest_link_escape_fails_open() {
    let t = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    if !link_dir(out.path(), &t.path().join(MANIFEST_FILE)) {
        return; // cannot create a link on this machine
    }
    let e = OpenWorkspace::open(t.path(), deps()).err().unwrap();
    assert!(matches!(e, StoreError::InvalidPath { .. }), "{e:?}");
}

#[test]
fn newer_schema_with_odd_id_and_name_opens_read_only() {
    let t = tempfile::tempdir().unwrap();
    fs::write(
        manifest(t.path()),
        "schemaVersion: 2\nid: 12345\nname:\n  en: x\n",
    )
    .unwrap();
    let ws = OpenWorkspace::open(t.path(), deps()).unwrap();
    let i = ws.info();
    assert_eq!(i.read_only.unwrap().found_version, 2);
    assert_eq!(i.id, None);
    assert_eq!(i.name, t.path().file_name().unwrap().to_string_lossy());
}

#[test]
fn reload_to_newer_drops_history_and_blocks_save() {
    let t = tempfile::tempdir().unwrap();
    let mut ws = created(t.path());
    let v1 = fs::read_to_string(manifest(t.path())).unwrap();
    assert!(ws.history().is_some());
    fs::write(manifest(t.path()), "schemaVersion: 2\nname: N\n").unwrap();
    ws.reload_file(MANIFEST_FILE, true).unwrap();
    assert!(ws.history().is_none());
    let w = noj_core::Workspace::new(id(), "X".into());
    let e = ws.save_workspace(&w).err().unwrap();
    assert!(matches!(e, StoreError::UnsupportedSchemaVersion { .. }));
    assert_eq!(
        fs::read_to_string(manifest(t.path())).unwrap(),
        "schemaVersion: 2\nname: N\n"
    );
    fs::write(manifest(t.path()), v1).unwrap();
    let i = ws.reload_file(MANIFEST_FILE, true).unwrap();
    assert!(ws.history().is_some());
    assert_eq!(i.history, HistoryStatus::Ready);
}
