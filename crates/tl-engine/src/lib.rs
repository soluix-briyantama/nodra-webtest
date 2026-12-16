//! Run engine: steps, plans and run state, driven through the driver port.
mod assertions;
mod control;
mod ctx;
mod evidence;
mod observer;
mod resolve;
mod run;
mod steps;
mod waits;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use tl_core::run::{RunError, RunSelection, RunStatus};
use tl_core::testcase::Test;
use tl_core::{Clock, ElementSource, FileSystem, TestSource};
use tl_driver::port::BrowserDriver;

pub use control::RunHandle;
pub use observer::RunObserver;
pub use run::start;

/// Everything the engine reaches outside itself through.
pub struct EnginePorts {
    pub driver: Arc<dyn BrowserDriver>,
    pub clock: Arc<dyn Clock>,
    pub tests: Arc<dyn TestSource>,
    pub elements: Arc<dyn ElementSource>,
    pub fs: Arc<dyn FileSystem>,
}

pub struct RunRequest {
    pub run_id: String,
    pub test_path: String,
    pub test: Test,
    pub selection: RunSelection,
    pub workspace_vars: BTreeMap<String, String>,
    pub default_timeout_ms: u32,
    pub workspace_root: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub status: RunStatus,
    pub error: Option<RunError>,
}
