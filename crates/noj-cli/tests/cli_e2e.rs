//! Wave 4 (E10): headless noj-cli binary E2E tests (list, validate, exit codes, reports).
#![allow(clippy::unwrap_used)]
use std::process::Command;
use std::sync::Arc;

use noj_core::testcase::{ActionKind, Step, Test};
use noj_core::{EnvironmentFile, SuiteFile, WorkspaceId};
use noj_store::{Deps, OpenWorkspace, StdFileSystem, SystemClock};

fn cli_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_noj-cli"))
}

fn setup_workspace() -> (tempfile::TempDir, OpenWorkspace) {
    let tmp = tempfile::tempdir().unwrap();
    let ws_id = WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAW").unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(SystemClock),
    };
    let mut ws = OpenWorkspace::create(tmp.path(), "CliWs", ws_id, deps).unwrap();
    let mut tv = ws.create_test("hello").unwrap();
    let test = tv.test.as_mut().unwrap();
    test.tags = vec!["smoke".into()];
    test.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Navigate,
        enabled: true,
        target: None,
        value: Some("about:blank".into()),
        options: None,
        extra: Default::default(),
    }];
    ws.apply_edit(
        &tv.path,
        noj_core::EditCommand::AddStep {
            after: None,
            action: ActionKind::Navigate,
        },
    )
    .unwrap();
    ws.save_test(&tv.path).unwrap();

    let mut env = EnvironmentFile::new("staging".into());
    env.base_url = Some("https://example.test".into());
    ws.save_environment(&env).unwrap();

    let mut suite = SuiteFile::new("smoke".into());
    suite.tests = vec![tv.path];
    ws.save_suite(&suite).unwrap();

    (tmp, ws)
}

#[test]
fn cli_list_and_validate_succeed_with_exit_0() {
    let (tmp, _ws) = setup_workspace();
    let out = cli_bin()
        .args(["list", tmp.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("CliWs"));
    assert!(stdout.contains("hello"));
    assert!(stdout.contains("staging"));
    assert!(stdout.contains("smoke"));

    let val = cli_bin()
        .args(["validate", tmp.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        val.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&val.stderr)
    );
}

#[test]
fn cli_exits_2_on_invalid_args_missing_workspace_or_script_step() {
    // Missing selector on `run`
    let (tmp, _ws) = setup_workspace();
    let out = cli_bin()
        .args(["run", tmp.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    // Non-existent workspace
    let out2 = cli_bin()
        .args(["list", tmp.path().join("does-not-exist").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(2));

    // Script step validates cleanly in Fase 4, but `run` refuses without `--allow-scripts` (SEC-57).
    let test_file = tmp.path().join("tests/bad.yml");
    let mut bad = Test::new(noj_store::new_test_id().unwrap(), "bad-script".into());
    bad.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Script,
        enabled: true,
        target: None,
        value: Some("log('hi')".into()),
        options: None,
        extra: Default::default(),
    }];
    std::fs::write(&test_file, noj_store::to_yaml(&bad).unwrap()).unwrap();

    let val = cli_bin()
        .args(["validate", tmp.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(val.status.code(), Some(0));

    let run_refused = cli_bin()
        .args(["run", tmp.path().to_str().unwrap(), "--test", "bad"])
        .output()
        .unwrap();
    assert_eq!(run_refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run_refused.stderr).contains("--allow-scripts"));
}

// All of these stop before a browser is looked for.
#[test]
fn cli_suite_and_tag_selection_errors_are_not_skipped() {
    let (tmp, ws) = setup_workspace();
    let root = tmp.path().to_str().unwrap();
    let run = |args: &[&str]| {
        let out = cli_bin().args(["run", root]).args(args).output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };

    let mut suite = SuiteFile::new("mobile".into());
    suite.tests = vec!["hello".into()];
    suite.profile = Some("does-not-exist".into());
    ws.save_suite(&suite).unwrap();
    let (code, err) = run(&["--suite", "mobile"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("does-not-exist"), "{err}");

    let manifest = tmp.path().join("noj-test.workspace.yml");
    let yaml = std::fs::read_to_string(&manifest).unwrap();
    assert!(!yaml.contains("settings:"), "{yaml}");
    std::fs::write(
        &manifest,
        format!("{yaml}settings:\n  defaultEnvironment: nope\n"),
    )
    .unwrap();
    let (code, err) = run(&["--suite", "smoke"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("environment 'nope'"), "{err}");

    std::fs::write(tmp.path().join("tests/broken.yml"), "action: [oops").unwrap();
    let (code, err) = run(&["--tag", "smoke"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("broken"), "{err}");
}

#[test]
fn cli_validate_warns_but_passes_on_fixed_waits_and_data_columns() {
    let (tmp, _ws) = setup_workspace();
    let mut test = Test::new(noj_store::new_test_id().unwrap(), "data".into());
    test.steps = vec![
        Step {
            id: "s1".into(),
            action: ActionKind::Navigate,
            enabled: true,
            target: None,
            value: Some("{{user}}".into()),
            options: None,
            extra: Default::default(),
        },
        Step {
            id: "s2".into(),
            action: ActionKind::WaitFor,
            enabled: true,
            target: None,
            value: Some("10".into()),
            options: Some([("kind".to_owned(), "time".into())].into_iter().collect()),
            extra: Default::default(),
        },
    ];
    std::fs::write(
        tmp.path().join("tests/data.yml"),
        noj_store::to_yaml(&test).unwrap(),
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("data")).unwrap();
    std::fs::write(tmp.path().join("data/u.csv"), "user\nann\n").unwrap();

    let out = cli_bin()
        .args(["validate", tmp.path().to_str().unwrap()])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert!(err.contains("warning:"), "{err}");
}

#[test]
fn cli_exits_3_when_no_browser_is_available() {
    let (tmp, _ws) = setup_workspace();
    let out = cli_bin()
        .env_clear()
        .args(["run", tmp.path().to_str().unwrap(), "--test", "hello"])
        .env("PATH", "")
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("ProgramFiles", tmp.path())
        .env("ProgramFiles(x86)", tmp.path())
        .env("LOCALAPPDATA", tmp.path())
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(3),
        "expected exit 3 when browser unavailable; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn cli_run_pass_fail_and_report_export_when_browser_installed() {
    let env = noj_driver::detect::DetectEnv::from_process();
    if noj_driver::detect::detect(&StdFileSystem, &env).is_empty() {
        return; // No Chrome/Edge installed in this CI container
    }
    let (tmp, mut ws) = setup_workspace();

    // Create a clean passing test: navigate to about:blank
    let mut pass_test = Test::new(noj_store::new_test_id().unwrap(), "pass-blank".into());
    pass_test.steps = vec![Step {
        id: "s1".into(),
        action: ActionKind::Navigate,
        enabled: true,
        target: None,
        value: Some("about:blank".into()),
        options: None,
        extra: Default::default(),
    }];
    std::fs::write(
        tmp.path().join("tests/pass-blank.yml"),
        noj_store::to_yaml(&pass_test).unwrap(),
    )
    .unwrap();

    let html_path = tmp.path().join("out/report.html");
    let junit_path = tmp.path().join("out/report.xml");
    let json_path = tmp.path().join("out/report.json");

    let out = cli_bin()
        .args([
            "run",
            tmp.path().to_str().unwrap(),
            "--test",
            "pass-blank",
            "--report-html",
            html_path.to_str().unwrap(),
            "--report-junit",
            junit_path.to_str().unwrap(),
            "--report-json",
            json_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected exit 0; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(std::fs::read_to_string(&html_path)
        .unwrap()
        .contains("<!doctype html>"));
    assert!(std::fs::read_to_string(&junit_path)
        .unwrap()
        .contains("<testsuite"));
    assert!(std::fs::read_to_string(&json_path)
        .unwrap()
        .contains("pass-blank"));

    // Failing test (navigate with missing URL -> exit 1)
    let _ = &mut ws;
    let out_fail = cli_bin()
        .args(["run", tmp.path().to_str().unwrap(), "--test", "hello"])
        .output()
        .unwrap();
    assert_eq!(out_fail.status.code(), Some(1));
}
