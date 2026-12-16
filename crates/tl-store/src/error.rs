use std::io;
use std::path::PathBuf;
use tl_core::ErrorCode;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not a workspace: {}", path.display())]
    NotAWorkspace { path: PathBuf },
    #[error("workspace already exists: {}", path.display())]
    WorkspaceExists { path: PathBuf },
    #[error("invalid path {path:?}: {reason}")]
    InvalidPath { path: String, reason: &'static str },
    #[error("cannot parse {path}{}: {message}", loc(*line, *column))]
    Parse {
        path: String,
        line: Option<u32>,
        column: Option<u32>,
        message: String,
    },
    #[error("{path} has schema version {found}, this build supports {supported}")]
    UnsupportedSchemaVersion {
        path: String,
        found: u32,
        supported: u32,
    },
    #[error("I/O error on {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("corrupt data in {}: {message}", path.display())]
    Corrupt { path: PathBuf, message: String },
    #[error("database is locked by another process")]
    DbLocked,
    #[error("history unavailable: {reason}")]
    HistoryUnavailable { reason: String },
    #[error("{path} changed on disk")]
    FileChangedOnDisk { path: String },
    #[error("{path} has unsaved edits")]
    UnsavedEdits { path: String },
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

fn loc(line: Option<u32>, column: Option<u32>) -> String {
    match (line, column) {
        (Some(l), Some(c)) => format!(" at line {l}, column {c}"),
        (Some(l), None) => format!(" at line {l}"),
        _ => String::new(),
    }
}

impl StoreError {
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotAWorkspace { .. } => ErrorCode::NotAWorkspace,
            Self::WorkspaceExists { .. } => ErrorCode::WorkspaceExists,
            Self::InvalidPath { .. } => ErrorCode::InvalidPath,
            Self::Parse { .. } => ErrorCode::ParseError,
            Self::UnsupportedSchemaVersion { .. } => ErrorCode::UnsupportedSchemaVersion,
            Self::Io { .. } => ErrorCode::Io,
            Self::Corrupt { .. } => ErrorCode::Corrupt,
            Self::DbLocked => ErrorCode::DbLocked,
            Self::HistoryUnavailable { .. } => ErrorCode::HistoryUnavailable,
            Self::FileChangedOnDisk { .. } => ErrorCode::FileChangedOnDisk,
            Self::UnsavedEdits { .. } => ErrorCode::UnsavedEdits,
            Self::InvalidArgument(_) => ErrorCode::InvalidArgument,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let p = StoreError::Parse {
            path: "a".into(),
            line: Some(1),
            column: Some(2),
            message: "x".into(),
        };
        assert_eq!(p.code(), ErrorCode::ParseError);
        assert!(p.to_string().contains("line 1, column 2"));
        assert_eq!(StoreError::DbLocked.code(), ErrorCode::DbLocked);
        assert_eq!(
            StoreError::io("p", io::Error::other("e")).code(),
            ErrorCode::Io
        );
    }
}
