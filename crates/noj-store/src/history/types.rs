//! Plain data crossing the history API.
use noj_core::heal::HealCandidate;
use noj_core::run::StepResult;
use noj_core::testcase::Locator;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Test,
    Suite,
}

impl RunKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Suite => "suite",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchedFrom {
    Gui,
    Cli,
}

impl LaunchedFrom {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gui => "gui",
            Self::Cli => "cli",
        }
    }
}

/// What the caller knows before the first event of a run.
#[derive(Debug, Clone)]
pub struct RunMeta {
    pub run_id: String,
    pub kind: RunKind,
    pub target: String,
    pub launched_from: LaunchedFrom,
    pub environment: Option<String>,
    pub profile: Option<String>,
    pub app_version: String,
    pub browser_name: String,
    pub browser_version: String,
    /// Valid JSON, never holds secrets.
    pub settings_json: String,
    pub test_id: String,
    pub test_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRow {
    pub id: String,
    pub kind: String,
    pub target: String,
    /// First `run_tests.test_name` of the run.
    pub title: Option<String>,
    pub launched_from: String,
    pub environment: Option<String>,
    pub profile: Option<String>,
    /// `running|passed|failed|errored|cancelled`
    pub status: String,
    pub error: Option<String>,
    pub app_version: String,
    pub browser_name: String,
    pub browser_version: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunTestRow {
    pub id: String,
    pub test_path: String,
    pub test_id: String,
    pub test_name: String,
    pub data_row: u32,
    pub data_label: Option<String>,
    pub attempt: u32,
    pub status: String,
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunTestDetail {
    pub row: RunTestRow,
    /// Evidence is rebuilt, including the screenshot from its artifact file.
    pub steps: Vec<StepResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDetail {
    pub run: RunRow,
    pub tests: Vec<RunTestDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_rel_path: Option<String>,
}

/// Empty strings count as absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryFilter {
    /// Test path: runs having a `run_tests` row with it.
    pub test: Option<String>,
    /// `kind = 'suite'` and `target`.
    pub suite: Option<String>,
    pub status: Option<String>,
    pub environment: Option<String>,
    /// Inclusive, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub from: Option<String>,
    /// Inclusive, same format.
    pub to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryCursor {
    pub started_at: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPage {
    pub runs: Vec<RunRow>,
    pub next: Option<HistoryCursor>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealProposal {
    pub run_id: String,
    pub step_id: String,
    pub test_path: String,
    pub element_key: Option<String>,
    pub status: String,
    pub primary_locator: Option<Locator>,
    pub fallback_locator: Option<Locator>,
    pub candidates: Vec<HealCandidate>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementHealth {
    pub element_key: String,
    pub total_runs: u64,
    pub passed_primary: u64,
    pub healed_count: u64,
    pub failed_count: u64,
    pub instability_rate: f64,
    pub last_failure_at: Option<String>,
}
