#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::sync::Arc;

use noj_core::import::parse_side_json;
use noj_core::{Clock, WorkspaceId};
use noj_store::{
    commit_import_report, detect_conflicts, export_workspace_zip, import_workspace_zip,
    preview_workspace_zip, Deps, OpenWorkspace, StdFileSystem,
};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_700_000_000_000
    }
}

#[test]
fn workspace_zip_excludes_noj_test_dir_and_enforces_conflict_confirmation() {
    let dir1 = tempfile::tempdir().unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(FixedClock),
    };
    let ws1 = OpenWorkspace::create(
        dir1.path(),
        "Export WS",
        WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        deps.clone(),
    )
    .unwrap();
    std::fs::write(
        ws1.canonical_root().join("tests/demo.yml"),
        "schemaVersion: 1\nname: Demo\n",
    )
    .unwrap();
    std::fs::write(
        ws1.canonical_root().join(".noj-test/secret-marker.txt"),
        "private",
    )
    .unwrap();

    let zip_path = dir1.path().join("export.zip");
    let exp = export_workspace_zip(ws1.workspace_root(), &zip_path).unwrap();
    assert!(exp.file_count >= 2);

    // Import into second workspace with an existing conflicting tests/demo.yml.
    let dir2 = tempfile::tempdir().unwrap();
    let ws2 = OpenWorkspace::create(
        dir2.path(),
        "Import WS",
        WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap(),
        deps,
    )
    .unwrap();
    std::fs::write(ws2.canonical_root().join("tests/demo.yml"), "EXISTING").unwrap();

    let preview = preview_workspace_zip(ws2.workspace_root(), &zip_path).unwrap();
    assert!(!preview.files.iter().any(|f| f.starts_with(".noj-test/")));
    assert!(preview.conflicts.contains(&"tests/demo.yml".to_owned()));

    // Without overwrite approval, tests/demo.yml is skipped and preserved.
    let res1 = import_workspace_zip(
        &StdFileSystem,
        ws2.workspace_root(),
        &zip_path,
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(res1.skipped.contains(&"tests/demo.yml".to_owned()));
    assert_eq!(
        std::fs::read_to_string(ws2.canonical_root().join("tests/demo.yml")).unwrap(),
        "EXISTING"
    );

    // With explicit overwrite approval, tests/demo.yml is updated.
    let mut ov = BTreeMap::new();
    ov.insert("tests/demo.yml".into(), true);
    let res2 = import_workspace_zip(&StdFileSystem, ws2.workspace_root(), &zip_path, &ov).unwrap();
    assert!(res2.written.contains(&"tests/demo.yml".to_owned()));
    assert!(
        std::fs::read_to_string(ws2.canonical_root().join("tests/demo.yml"))
            .unwrap()
            .contains("name: Demo")
    );
}

#[test]
fn preview_workspace_zip_rejects_zip_slip_and_noj_test_entries() {
    let dir = tempfile::tempdir().unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(FixedClock),
    };
    let ws = OpenWorkspace::create(
        dir.path(),
        "Safe WS",
        WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAX").unwrap(),
        deps,
    )
    .unwrap();

    let evil_zip = dir.path().join("evil.zip");
    {
        let f = File::create(&evil_zip).unwrap();
        let mut z = ZipWriter::new(f);
        z.start_file(
            "../escape.yml",
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        z.write_all(b"bad").unwrap();
        z.finish().unwrap();
    }
    assert!(preview_workspace_zip(ws.workspace_root(), &evil_zip).is_err());

    let state_zip = dir.path().join("state.zip");
    {
        let f = File::create(&state_zip).unwrap();
        let mut z = ZipWriter::new(f);
        z.start_file(
            ".noj-test/noj-test.db",
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        z.write_all(b"db").unwrap();
        z.finish().unwrap();
    }
    assert!(preview_workspace_zip(ws.workspace_root(), &state_zip).is_err());
}

#[test]
fn side_import_commit_checks_conflicts_before_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(FixedClock),
    };
    let ws = OpenWorkspace::create(
        dir.path(),
        "Side WS",
        WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAY").unwrap(),
        deps,
    )
    .unwrap();
    let side = r#"{"url":"https://demo.local","tests":[{"name":"Checkout","commands":[{"command":"open","target":"/cart","value":""}]}]}"#;
    let rep = parse_side_json(side).unwrap();
    let rels: Vec<String> = rep.tests.iter().map(|(p, _)| p.clone()).collect();
    assert!(detect_conflicts(ws.workspace_root(), &rels).is_empty());

    let c1 =
        commit_import_report(&StdFileSystem, ws.workspace_root(), &rep, &BTreeMap::new()).unwrap();
    assert_eq!(c1.written_tests, vec!["tests/checkout.yml"]);

    assert_eq!(
        detect_conflicts(ws.workspace_root(), &rels),
        vec!["tests/checkout.yml"]
    );
    let c2 =
        commit_import_report(&StdFileSystem, ws.workspace_root(), &rep, &BTreeMap::new()).unwrap();
    assert_eq!(c2.skipped, vec!["tests/checkout.yml"]);
}
