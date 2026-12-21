//! Stable error codes shared by store, IPC and UI.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[non_exhaustive]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ErrorCode {
    NotAWorkspace,
    WorkspaceExists,
    InvalidPath,
    ParseError,
    UnsupportedSchemaVersion,
    Io,
    Corrupt,
    DbLocked,
    HistoryUnavailable,
    FileChangedOnDisk,
    UnsavedEdits,
    InvalidArgument,
    NoOpenWorkspace,
    Internal,
    CircularCall,
    TestNotFound,
    BrowserUnavailable,
    RunInProgress,
    BrowserLaunchFailed,
    UpdateFailed,
    SecretStoreUnavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_screaming_snake() {
        assert_eq!(
            serde_json::to_string(&ErrorCode::UnsupportedSchemaVersion).unwrap(),
            "\"UNSUPPORTED_SCHEMA_VERSION\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::CircularCall).unwrap(),
            "\"CIRCULAR_CALL\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::TestNotFound).unwrap(),
            "\"TEST_NOT_FOUND\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::BrowserUnavailable).unwrap(),
            "\"BROWSER_UNAVAILABLE\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::RunInProgress).unwrap(),
            "\"RUN_IN_PROGRESS\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::BrowserLaunchFailed).unwrap(),
            "\"BROWSER_LAUNCH_FAILED\""
        );
    }
}
