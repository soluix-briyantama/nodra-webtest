//! Ports implemented by adapter crates.
// ponytail: Store traits from clean-architecture CA-§3 are not added: the history recorder is a concrete `noj-store` type behind `RunObserver`; add Store traits with the first consumer that needs a fake.
use std::io;
use std::path::{Path, PathBuf};

use crate::ids::WorkspaceId;
use crate::run::RunEvent;
use crate::secrets::{Secret, SecretError};

/// Gets every event of a run, in order. Must not block.
pub trait RunObserver: Send + Sync {
    fn on_event(&self, event: RunEvent);
}

pub trait Clock: Send + Sync {
    fn now_utc_millis(&self) -> i64;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub name: String,
    pub is_dir: bool,
}

pub trait FileSystem: Send + Sync {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
    /// Create-new + write_all + fsync.
    fn create_new_synced(&self, p: &Path, bytes: &[u8]) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, p: &Path) -> io::Result<()>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        std::fs::remove_dir_all(p)
    }
    fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntryInfo>>;
    fn is_file(&self, p: &Path) -> bool;
    fn is_dir(&self, p: &Path) -> bool;
    /// Byte length of a file; default reads the file for minimal test stubs.
    fn len(&self, p: &Path) -> io::Result<u64> {
        self.read(p).map(|b| b.len() as u64)
    }
    /// Canonical path resolving symlinks; default returns the input path for in-memory stubs.
    fn canonicalize(&self, p: &Path) -> io::Result<PathBuf> {
        Ok(p.to_path_buf())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestLoadError {
    NotFound,
    Unreadable(String),
}

/// Loads called tests; `path` is the test path without `.yml`.
pub trait TestSource: Send + Sync {
    fn load(&self, path: &str) -> Result<crate::testcase::Test, TestLoadError>;
}

/// Element repository lookup (arrives with E06-S02).
pub trait ElementSource: Send + Sync {
    fn locators(&self, element: &str) -> Option<Vec<crate::testcase::Locator>>;
}

/// OS credential store / environment / memory secret storage port (E08-S01).
pub trait SecretStore: Send + Sync {
    fn get(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<Option<Secret>, SecretError>;
    fn set(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
        value: &Secret,
    ) -> Result<(), SecretError>;
    fn delete(&self, workspace_id: &WorkspaceId, env: &str, name: &str) -> Result<(), SecretError>;
    fn exists(
        &self,
        workspace_id: &WorkspaceId,
        env: &str,
        name: &str,
    ) -> Result<bool, SecretError> {
        Ok(self.get(workspace_id, env, name)?.is_some())
    }
}

/// Snapshot of host CPU and RAM used to cap parallel browser workers (E09).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostResources {
    pub cpu_cores: u32,
    pub available_ram_mb: u64,
}

pub trait ResourceProbe: Send + Sync {
    fn probe(&self) -> HostResources;
}
