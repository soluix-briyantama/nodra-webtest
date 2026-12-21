#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::sync::Arc;

use serde_json::json;
use noj_core::run::{ResolvedLocator, RunEvent, RunStatus, StepResult, StepStatus};
use noj_core::testcase::{ActionKind, Locator};
use noj_core::{Clock, ElementEntry, RunObserver, WorkspaceId};
use noj_store::{
    new_run_id, save_element, Deps, LaunchedFrom, OpenWorkspace, RunKind, RunMeta, StdFileSystem,
};

struct FixedClock;
impl Clock for FixedClock {
    fn now_utc_millis(&self) -> i64 {
        1_700_000_000_000
    }
}

fn loc(v: serde_json::Value) -> Locator {
    serde_json::from_value(v).unwrap()
}

#[test]
fn healing_proposals_unstable_elements_and_promotion_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let deps = Deps {
        fs: Arc::new(StdFileSystem),
        clock: Arc::new(FixedClock),
    };
    let ws = OpenWorkspace::create(
        dir.path(),
        "Heal Demo",
        WorkspaceId::parse("01ARZ3NDEKTSV4RRFFQ69G5FAV").unwrap(),
        deps.clone(),
    )
    .unwrap();

    let primary = loc(json!({"kind": "testid", "value": "old-btn"}));
    let fallback = loc(json!({"kind": "role", "role": "button", "name": "Submit"}));
    save_element(
        &StdFileSystem,
        ws.workspace_root(),
        "login.submit",
        ElementEntry {
            description: Some("Submit button".into()),
            locators: vec![primary.clone(), fallback.clone()],
            extra: Default::default(),
        },
    )
    .unwrap();

    // Record a run with a Healed step on login.submit and a Passed step on login.email.
    let run_id = new_run_id().unwrap();
    let meta = RunMeta {
        run_id: run_id.clone(),
        kind: RunKind::Test,
        target: "tests/login.yml".into(),
        launched_from: LaunchedFrom::Gui,
        environment: None,
        profile: None,
        app_version: "0.1.0".into(),
        browser_name: "chrome".into(),
        browser_version: "130".into(),
        settings_json: "{}".into(),
        test_id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
        test_name: "Login".into(),
    };
    let rec = ws.start_recording(meta).unwrap().unwrap();
    rec.on_event(RunEvent::Started {
        run_id: run_id.clone(),
        test_path: "tests/login.yml".into(),
        test_name: "Login".into(),
        started_at: "2026-12-20T10:00:00.000Z".into(),
        total_steps: 2,
    });
    rec.on_event(RunEvent::StepFinished {
        result: StepResult {
            seq: 1,
            parent_seq: None,
            test_path: "tests/login.yml".into(),
            step_id: "s1".into(),
            action: ActionKind::Click,
            status: StepStatus::Passed,
            soft: false,
            locator: None,
            error: None,
            evidence: None,
            started_at: "2026-12-20T10:00:01.000Z".into(),
            duration_ms: 10,
            attempt: 1,
            primary_locator: None,
            element_key: Some("login.email".into()),
            heal_candidates: Vec::new(),
        },
    });
    rec.on_event(RunEvent::StepFinished {
        result: StepResult {
            seq: 2,
            parent_seq: None,
            test_path: "tests/login.yml".into(),
            step_id: "s2".into(),
            action: ActionKind::Click,
            status: StepStatus::Healed,
            soft: false,
            locator: Some(ResolvedLocator {
                rank: 2,
                locator: fallback.clone(),
            }),
            error: None,
            evidence: None,
            started_at: "2026-12-20T10:00:02.000Z".into(),
            duration_ms: 15,
            attempt: 1,
            primary_locator: Some(primary.clone()),
            element_key: Some("login.submit".into()),
            heal_candidates: Vec::new(),
        },
    });
    rec.on_event(RunEvent::Finished {
        status: RunStatus::Passed,
        error: None,
        attempts: 1,
        duration_ms: 25,
    });
    drop(rec);
    std::thread::sleep(std::time::Duration::from_millis(80));

    let proposals = ws.list_heal_proposals(&run_id).unwrap();
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].element_key.as_deref(), Some("login.submit"));
    assert_eq!(proposals[0].fallback_locator, Some(fallback.clone()));

    let unstable = ws.list_unstable_elements(10).unwrap();
    assert_eq!(unstable.len(), 2);
    assert_eq!(unstable[0].element_key, "login.submit");
    assert_eq!(unstable[0].healed_count, 1);
    assert!((unstable[0].instability_rate - 1.0).abs() < 1e-6);
    assert_eq!(unstable[1].element_key, "login.email");
    assert!((unstable[1].instability_rate - 0.0).abs() < 1e-6);

    let updated = ws
        .apply_heal_promotion("login.submit", fallback.clone())
        .unwrap();
    assert_eq!(updated.entry.locators, vec![fallback, primary]);
}
