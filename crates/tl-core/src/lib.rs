//! Domain types and rules; no IO, no async.
#![forbid(unsafe_code)]

pub mod edit;
pub mod element;
pub mod error;
pub mod ids;
pub mod locator;
pub mod options;
pub mod ports;
pub mod profile;
pub mod run;
pub mod schema;
pub mod secrets;
pub mod testcase;
pub mod time;
pub mod validate;
pub mod vars;
pub mod workspace;

pub use edit::{apply, next_step_id, Applied, EditCommand, EditError, StepField};
pub use element::{
    compute_element_usage, ElementEntry, ElementFile, ElementKeyError, ElementRefKey, ElementUsage,
    ELEMENT_SCHEMA_VERSION,
};
pub use error::ErrorCode;
pub use ids::{IdError, TestId, WorkspaceId};
pub use locator::{
    fragile_reasons, rank_candidates, rank_locators, resolve_locator_order, CandidateLocator,
    FragileReason, LocatorKind, DEFAULT_LOCATOR_ORDER,
};
pub use options::{AssertCheck, WaitKind};
pub use ports::{
    Clock, DirEntryInfo, ElementSource, FileSystem, RunObserver, SecretStore, TestLoadError,
    TestSource,
};
pub use profile::{
    device, has_errors, validate_profile, validate_profile_name, BrowserKind, Device,
    IssueSeverity, ProfileIssue, ProfileIssueCode, DEVICES, PERMISSION_KEYS,
};
pub use run::{
    ConsoleEntry, DriverError, Evidence, NetworkFailure, PauseReason, ResolvedLocator, RunControl,
    RunError, RunErrorCode, RunEvent, RunSelection, RunStatus, StepResult, StepStatus,
};
pub use schema::{classify_schema, SchemaError, SchemaStatus, WORKSPACE_SCHEMA_VERSION};
pub use secrets::{
    secret_entry_key, validate_secret_name, NoSecrets, Secret, SecretError, DEFAULT_SECRET_ENV,
    SECRET_MASK, SECRET_MIN_LEN,
};
pub use testcase::{
    ActionKind, Locator, Param, Step, Target, Test, TestHeader, TestMeta, TEST_SCHEMA_VERSION,
};
pub use time::format_utc_millis;
pub use validate::{
    callee_paths, find_cycle, validate_test, Callee, IssueCode, ValidationContext, ValidationIssue,
};
pub use vars::{resolve_json, resolve_text, VarError, VarScope};
pub use workspace::{
    Extra, Geolocation, Profile, Retention, Settings, Viewport, Workspace, WorkspaceHeader,
};
