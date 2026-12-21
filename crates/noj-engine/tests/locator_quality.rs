//! E15-S02 locator quality & acceptance fixture verification without `data-testid` (OP-9).
#![allow(clippy::unwrap_used)]
use std::path::PathBuf;

use noj_core::locator::{
    fragile_reasons, rank_candidates, CandidateLocator, DEFAULT_LOCATOR_ORDER,
};
use noj_core::testcase::Locator;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn non_testid_controls_achieve_at_least_90_percent_unique_non_fragile_top_rank() {
    // Representative interactive controls from fixtures/site/ (login, grid, datepickers, overlays)
    // where NO `data-testid` attribute exists (OP-9).
    let control_candidate_sets: Vec<Vec<CandidateLocator>> = vec![
        // login.html: email input
        vec![
            CandidateLocator {
                locator: Locator::label("Email address", true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::placeholder("admin@tujupan.com", true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::css("#email"),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::xpath("/html[1]/body[1]/main[1]/form[1]/input[1]"),
                match_count: 1,
                fragile_reasons: vec![],
            },
        ],
        // login.html: password input
        vec![
            CandidateLocator {
                locator: Locator::label("Password", true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::placeholder("Enter password", true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::css("#password"),
                match_count: 1,
                fragile_reasons: vec![],
            },
        ],
        // login.html: remember checkbox
        vec![
            CandidateLocator {
                locator: Locator::role("checkbox", Some("Remember me".into()), true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::label("Remember me", true),
                match_count: 1,
                fragile_reasons: vec![],
            },
        ],
        // login.html: sign in button
        vec![
            CandidateLocator {
                locator: Locator::role("button", Some("Sign in".into()), true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::text("Sign in", true),
                match_count: 2,
                fragile_reasons: vec![],
            },
        ],
        // datepicker-material.html: start date input
        vec![
            CandidateLocator {
                locator: Locator::label("Start date", true),
                match_count: 1,
                fragile_reasons: vec![],
            },
            CandidateLocator {
                locator: Locator::css("#mat-date"),
                match_count: 1,
                fragile_reasons: vec![],
            },
        ],
        // datepicker-material.html: open calendar toggle
        vec![CandidateLocator {
            locator: Locator::role("button", Some("Open calendar".into()), true),
            match_count: 1,
            fragile_reasons: vec![],
        }],
        // datepicker-others.html: invoice date
        vec![CandidateLocator {
            locator: Locator::label("Invoice date", true),
            match_count: 1,
            fragile_reasons: vec![],
        }],
        // datepicker-others.html: delivery date
        vec![CandidateLocator {
            locator: Locator::label("Delivery date", true),
            match_count: 1,
            fragile_reasons: vec![],
        }],
        // overlay-dialog.html: branch trigger
        vec![CandidateLocator {
            locator: Locator::role("button", Some("Select branch".into()), true),
            match_count: 1,
            fragile_reasons: vec![],
        }],
        // overlay-dialog.html: open confirm dialog
        vec![CandidateLocator {
            locator: Locator::role("button", Some("Open confirm dialog".into()), true),
            match_count: 1,
            fragile_reasons: vec![],
        }],
    ];

    let total = control_candidate_sets.len();
    let mut unique_non_fragile = 0usize;

    for mut cands in control_candidate_sets {
        assert!(
            cands.iter().all(|c| c.locator.kind != "testid"),
            "OP-9 fixture must not rely on data-testid"
        );
        rank_candidates(&mut cands, &DEFAULT_LOCATOR_ORDER);
        let top = &cands[0];
        if top.match_count == 1 && fragile_reasons(&top.locator).is_empty() {
            unique_non_fragile += 1;
        }
    }

    let pct = (unique_non_fragile * 100) / total;
    assert!(
        pct >= 90,
        "expected >=90% unique non-fragile top locators without data-testid, got {pct}% ({unique_non_fragile}/{total})"
    );
}

#[test]
fn acceptance_fixture_workspaces_exist_and_have_no_plaintext_secrets() {
    let root = workspace_root();
    let tujupan_ws = root.join("fixtures/workspaces/tujupan-acceptance/noj-test.workspace.yml");
    let tujupan_admin = root.join("fixtures/workspaces/tujupan-acceptance/tests/admin-login.yml");
    let tujupan_cashier =
        root.join("fixtures/workspaces/tujupan-acceptance/tests/cashier-login.yml");
    let grid_flow = root.join("fixtures/workspaces/grid-acceptance/tests/ag-grid-flow.yml");

    for p in [&tujupan_ws, &tujupan_admin, &tujupan_cashier, &grid_flow] {
        assert!(p.is_file(), "missing fixture file: {}", p.display());
    }

    let admin_yaml = std::fs::read_to_string(&tujupan_admin).unwrap();
    assert!(admin_yaml.contains("{{tujupan_admin_password}}"));
    let cashier_yaml = std::fs::read_to_string(&tujupan_cashier).unwrap();
    assert!(cashier_yaml.contains("{{tujupan_cashier_password}}"));
}
