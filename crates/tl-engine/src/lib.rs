//! Run engine: steps, plans and run state, driven through the driver port.
mod assertions;
mod control;
mod ctx;
mod evidence;
pub mod mask;
mod observer;
pub mod recorder;
mod resolve;
mod run;
mod steps;
mod waits;
pub mod widgets;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use std::time::Duration;

use tl_core::run::{DriverError, RunError, RunSelection, RunStatus};
use tl_core::testcase::{Locator, Test};
use tl_core::{
    Clock, ElementSource, FileSystem, LocatorKind, SecretStore, TestSource, WorkspaceId,
};
use tl_driver::port::{BrowserDriver, CallCtx, LocatorTestResult};
use tokio_util::sync::CancellationToken;

pub use control::RunHandle;
pub use mask::{Masker, MaskingObserver};
pub use observer::TeeObserver;
pub use recorder::{
    spawn_recorder, RecorderControl, RecorderEvent, RecorderHandle, RecorderService,
};
pub use run::start;

/// Everything the engine reaches outside itself through.
pub struct EnginePorts {
    pub driver: Arc<dyn BrowserDriver>,
    pub clock: Arc<dyn Clock>,
    pub tests: Arc<dyn TestSource>,
    pub elements: Arc<dyn ElementSource>,
    pub fs: Arc<dyn FileSystem>,
    pub secrets: Arc<dyn SecretStore>,
}

pub struct RunRequest {
    pub run_id: String,
    pub test_path: String,
    pub test: Test,
    pub selection: RunSelection,
    pub workspace_id: Option<WorkspaceId>,
    pub workspace_vars: BTreeMap<String, String>,
    pub secret_env: String,
    pub secret_names: BTreeSet<String>,
    pub locator_order: Vec<LocatorKind>,
    pub pause_on_failure: bool,
    pub default_timeout_ms: u32,
    pub workspace_root: PathBuf,
}

/// Tests a single locator against a live browser driver, highlighting matches and masking samples (E06-S05).
pub async fn test_locator(
    driver: &dyn BrowserDriver,
    masker: &Masker,
    locator: &Locator,
    timeout: Duration,
) -> Result<LocatorTestResult, DriverError> {
    let cx = CallCtx {
        deadline: timeout,
        cancel: CancellationToken::new(),
    };
    let mut res = driver.highlight_locator(&cx, locator).await?;
    for sample in &mut res.samples {
        *sample = masker.mask_str(sample);
    }
    Ok(res)
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub status: RunStatus,
    pub error: Option<RunError>,
}
