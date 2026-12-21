#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fs;
use std::sync::Arc;

use noj_core::{Clock, IssueSeverity, Profile, ProfileIssueCode, Viewport, WorkspaceId};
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

fn manifest(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("noj-test.workspace.yml")
}

fn flags(f: &[&str]) -> Profile {
    Profile {
        flags: f.iter().map(|s| (*s).to_owned()).collect(),
        ..Profile::default()
    }
}

#[test]
fn save_writes_profile_and_default() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let p = Profile {
        browser: Some("edge".into()),
        headless: Some(true),
        ..Profile::default()
    };
    let r = w.save_profile("ci", p, true).unwrap();
    assert!(r.saved && r.issues.is_empty());
    let text = fs::read_to_string(manifest(t.path())).unwrap();
    assert!(text.contains("defaultProfile: ci"), "{text}");
    drop(w);
    let w = OpenWorkspace::open(t.path(), deps()).unwrap();
    let (list, def) = w.list_profiles();
    assert_eq!(def.as_deref(), Some("ci"));
    assert_eq!(list[0].1.browser.as_deref(), Some("edge"));
}

#[test]
fn invalid_input_is_not_saved() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let before = fs::read(manifest(t.path())).unwrap();
    let bad_viewport = Profile {
        viewport: Some(Viewport {
            width: 5,
            height: 600,
        }),
        ..Profile::default()
    };
    for (name, p) in [
        ("ok", flags(&["--remote-debugging-port=1"])),
        ("bad/name", Profile::default()),
        ("ok", bad_viewport),
    ] {
        let r = w.save_profile(name, p, true).unwrap();
        assert!(!r.saved);
        assert!(r.issues.iter().any(|i| i.severity == IssueSeverity::Error));
    }
    assert_eq!(fs::read(manifest(t.path())).unwrap(), before);
    assert!(w.list_profiles().0.is_empty());
}

#[test]
fn warnings_do_not_block_save() {
    let t = tempfile::tempdir().unwrap();
    let mut w = ws(t.path());
    let inside = t.path().canonicalize().unwrap().join("prof");
    let p = Profile {
        flags: vec!["--no-sandbox".into()],
        user_data_dir: Some(inside.to_string_lossy().into_owned()),
        ..Profile::default()
    };
    let r = w.save_profile("w", p, false).unwrap();
    assert!(r.saved);
    let codes: Vec<_> = r.issues.iter().map(|i| i.code).collect();
    assert!(codes.contains(&ProfileIssueCode::RiskyFlag));
    assert!(codes.contains(&ProfileIssueCode::ProfileDirInWorkspace));
    let msg = &r
        .issues
        .iter()
        .find(|i| i.code == ProfileIssueCode::ProfileDirInWorkspace)
        .unwrap()
        .message;
    assert_eq!(
        msg,
        "The profile directory is inside the workspace folder. Git would pick up its cookies and history"
    );
    assert!(!fs::read_to_string(manifest(t.path()))
        .unwrap()
        .contains("defaultProfile"));
}

/// Long-form path without the verbatim prefix: what a user types. `tempdir()` may return an
/// 8.3 short name on CI runners, which `canonicalize` expands.
fn plain_root(t: &tempfile::TempDir) -> String {
    let c = t
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    c.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(c)
}

fn warns_for(t: &tempfile::TempDir, dir: String) -> bool {
    let mut w = ws(t.path());
    let p = Profile {
        user_data_dir: Some(dir),
        ..Profile::default()
    };
    let r = w.save_profile("w", p, false).unwrap();
    r.issues
        .iter()
        .any(|i| i.code == ProfileIssueCode::ProfileDirInWorkspace)
}

#[test]
fn non_canonical_inside_path_warns() {
    let t = tempfile::tempdir().unwrap();
    let d = format!("{}/prof", plain_root(&t));
    assert!(warns_for(&t, d));
}

#[cfg(windows)]
#[test]
fn uppercased_inside_path_warns_on_windows() {
    let t = tempfile::tempdir().unwrap();
    let d = format!("{}/prof", plain_root(&t)).to_uppercase();
    assert!(warns_for(&t, d));
}

#[test]
fn sibling_with_same_prefix_does_not_warn() {
    let t = tempfile::tempdir().unwrap();
    let d = format!("{}2/prof", plain_root(&t));
    assert!(!warns_for(&t, d));
}

#[test]
fn unknown_keys_survive_edit_and_list_is_ordered() {
    let t = tempfile::tempdir().unwrap();
    drop(ws(t.path()));
    let m = manifest(t.path());
    let s = fs::read_to_string(&m).unwrap();
    fs::write(
        &m,
        format!("{s}settings:\n  defaultProfile: b\nprofiles:\n  b:\n    browser: chrome\n    future: 7\n  a:\n    headless: true\n"),
    )
    .unwrap();
    let mut w = OpenWorkspace::open(t.path(), deps()).unwrap();
    let (list, def) = w.list_profiles();
    assert_eq!(
        list.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(def.as_deref(), Some("b"));
    let p = Profile {
        browser: Some("edge".into()),
        ..Profile::default()
    };
    assert!(w.save_profile("b", p, false).unwrap().saved);
    let text = fs::read_to_string(&m).unwrap();
    assert!(text.contains("future: 7"), "{text}");
    assert!(text.contains("browser: edge"), "{text}");
}

#[test]
fn newer_schema_blocks_save_and_lists_nothing() {
    let t = tempfile::tempdir().unwrap();
    drop(ws(t.path()));
    fs::write(manifest(t.path()), "schemaVersion: 99\nname: N\n").unwrap();
    let mut w = OpenWorkspace::open(t.path(), deps()).unwrap();
    assert!(w.list_profiles().0.is_empty());
    assert!(matches!(
        w.save_profile("x", Profile::default(), false),
        Err(StoreError::UnsupportedSchemaVersion { .. })
    ));
}
