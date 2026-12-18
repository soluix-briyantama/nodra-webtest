//! Ports implemented by adapter crates.
// ponytail: Store traits from clean-architecture CA-§3 are not added: the history recorder is a concrete `tl-store` type behind `RunObserver`; add Store traits with the first consumer that needs a fake.
use std::io;
use std::path::Path;

use crate::run::RunEvent;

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
    fn read_dir(&self, p: &Path) -> io::Result<Vec<DirEntryInfo>>;
    fn is_file(&self, p: &Path) -> bool;
    fn is_dir(&self, p: &Path) -> bool;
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
