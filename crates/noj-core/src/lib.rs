//! Domain types and rules; no IO, no async.
#![forbid(unsafe_code)]

pub mod data;
pub mod edit;
pub mod element;
pub mod environment;
pub mod error;
pub mod heal;
pub mod ids;
pub mod import;
pub mod locator;
pub mod options;
pub mod ports;
pub mod profile;
pub mod run;
pub mod schema;
pub mod secrets;
pub mod suite;
pub mod testcase;
pub mod time;
pub mod validate;
pub mod vars;
pub mod visual;
pub mod workspace;

pub use data::{parse_csv, parse_json_rows, DataError, DataRow};
pub use edit::{apply, next_step_id, Applied, EditCommand, EditError, StepField};
pub use element::{
    compute_element_usage, ElementEntry, ElementFile, ElementKeyError, ElementRefKey, ElementUsage,
    ELEMENT_SCHEMA_VERSION,
};
pub use environment::{
    validate_environment_name, EnvironmentFile, LoginRateLimit, ENV_SCHEMA_VERSION,
};
pub use error::ErrorCode;
pub use heal::{score_candidates, DomNodeSnapshot, HealCandidate};
pub use ids::{IdError, TestId, WorkspaceId};
pub use import::{
    export_playwright_ts, export_selenium_py, parse_katalon_script, parse_side_json, ImportError,
    ImportReport, SkippedStep, SnippetExport, UnmappedItem, KATALON_SUPPORTED_COMMANDS,
};
pub use locator::{
    fragile_reasons, rank_candidates, rank_locators, resolve_locator_order, CandidateLocator,
    FragileReason, LocatorKind, DEFAULT_LOCATOR_ORDER,
};
pub use options::{AssertCheck, WaitKind};
pub use ports::{
    Clock, DirEntryInfo, ElementSource, FileSystem, HostResources, ResourceProbe, RunObserver,
    SecretStore, TestLoadError, TestSource,
};
pub use profile::{
    device, has_errors, validate_profile, validate_profile_name, BrowserKind, Device,
    IssueSeverity, ProfileIssue, ProfileIssueCode, DEVICES, PERMISSION_KEYS,
};
pub use run::{
    ConsoleEntry, DriverError, Evidence, NetworkFailure, NetworkRequestEntry, PauseReason,
    ResolvedLocator, RunControl, RunError, RunErrorCode, RunEvent, RunSelection, RunStatus,
    ScreenshotMode, StepResult, StepStatus, VideoMode, VisualDiffSummary,
};
pub use schema::{classify_schema, SchemaError, SchemaStatus, WORKSPACE_SCHEMA_VERSION};
pub use secrets::{
    secret_entry_key, validate_secret_name, NoSecrets, Secret, SecretError, DEFAULT_SECRET_ENV,
    SECRET_MASK, SECRET_MIN_LEN,
};
pub use suite::{
    match_tag_expression, validate_suite, validate_suite_name, SuiteFile, WorkersSpec,
    SUITE_SCHEMA_VERSION,
};
pub use testcase::{
    ActionKind, Locator, Param, Step, Target, Test, TestHeader, TestMeta, TEST_SCHEMA_VERSION,
};
pub use time::format_utc_millis;
pub use validate::{
    callee_paths, find_cycle, validate_test, Callee, IssueCode, ValidationContext, ValidationIssue,
};
pub use vars::{
    resolve_json, resolve_json_with_dynamic, resolve_text, resolve_text_with_dynamic, DynamicCtx,
    VarError, VarScope,
};
pub use visual::{
    compare_png, validate_baseline_name, validate_png_bytes, VisualDiff, VisualDiffError,
};
pub use workspace::{
    Extra, Geolocation, Profile, Retention, Settings, Viewport, Workspace, WorkspaceHeader,
};
