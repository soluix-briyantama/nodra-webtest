//! Workspace files and SQLite persistence.

pub mod app_settings;
pub mod archive;
pub mod atomic;
pub mod baselines;
pub mod clock;
pub mod data;
pub mod drafts;
pub mod elements;
pub mod environments;
pub mod error;
pub mod fs;
pub mod history;
pub mod ids;
pub mod manifest;
pub mod path;
pub mod recent;
pub mod registry;
pub mod reports;
pub mod secrets;
pub mod session;
pub mod state_dir;
pub mod suites;
pub mod test_files;
pub mod trust;
pub mod watch;
pub mod yaml;

pub use app_settings::{AppSettings, AppSettingsStore};
pub use archive::{
    commit_import_report, detect_conflicts, export_workspace_zip, import_workspace_zip,
    preview_workspace_zip, ImportCommitSummary, ZipExportSummary, ZipImportSummary, ZipPreview,
};
pub use atomic::{atomic_write, clean_stale_temps, TEMP_SUFFIX};
pub use baselines::{delete_baseline, list_baselines, read_baseline, save_baseline, BASELINES_DIR};
pub use clock::SystemClock;
pub use data::load_data_file;
pub use drafts::RecorderDraft;
pub use elements::{
    delete_element, element_keys, list_elements, load_element_source, read_element_file,
    save_element, FsElementSource, StoredElement, ELEMENTS_DIR,
};
pub use environments::{
    delete_environment, list_environments, read_environment, save_environment, ENVIRONMENTS_DIR,
};
pub use error::StoreError;
pub use fs::StdFileSystem;
pub use history::{
    ElementHealth, HealProposal, HistoryCursor, HistoryFilter, HistoryPage, HistoryWriter,
    LaunchedFrom, PruneReport, RunDetail, RunKind, RunMeta, RunRecorder, RunRow, RunTestDetail,
    RunTestRow, SqliteHistoryStore, SuiteRecorder, DEFAULT_KEEP_RUNS,
};
pub use ids::{new_run_id, new_test_id, new_workspace_id};
pub use manifest::{create_layout, read_manifest, ManifestLoad, LAYOUT_DIRS, MANIFEST_FILE};
pub use path::{WorkspacePath, WorkspaceRoot};
pub use recent::{RecentEntry, RecentWorkspaces};
pub use registry::{hash_bytes, FileRegistry};
pub use reports::{export_report, render_report, ReportFormat};
pub use secrets::{ChainSecretStore, EnvSecretStore, KeyringSecretStore, MemorySecretStore};
pub use session::{
    Deps, HistoryStatus, OpenWorkspace, ProfileSave, ReadOnly, RunSnapshot, TestView, WorkspaceInfo,
};
pub use state_dir::{ensure_state_dir, STATE_DIR};
pub use suites::{
    delete_suite, list_suites, read_suite, resolve_suite_tests, save_suite, SUITES_DIR,
};
pub use test_files::{
    call_graph, callee_info, create_test_file, list_tests, read_test, write_test, FsTestSource,
    TestLoad, TestSummary, TESTS_DIR,
};
pub use trust::{scan_workspace_scripts, ScriptLocation, ScriptScan, WorkspaceTrustStore};
pub use watch::{ChangeKind, ChangeSink, WorkspaceChange, WorkspaceWatcher};
pub use yaml::{from_yaml, to_yaml};
