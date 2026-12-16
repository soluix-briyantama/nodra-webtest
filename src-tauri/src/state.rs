//! Process-wide state managed by Tauri.
use std::sync::{Arc, Mutex};

use tl_core::{ElementSource, Locator};
use tl_engine::RunHandle;
use tl_store::{Deps, OpenWorkspace, RecentWorkspaces};

#[derive(Clone)]
pub struct AppState {
    pub current: Arc<Mutex<Option<OpenWorkspace>>>,
    pub recent: Arc<RecentWorkspaces>,
    pub deps: Deps,
    /// Serializes open/create/close so build+install is atomic between them.
    pub op_lock: Arc<Mutex<()>>,
    /// The single active run, if any.
    pub run: Arc<Mutex<Option<ActiveRun>>>,
}

pub struct ActiveRun {
    pub id: String,
    pub handle: RunHandle,
}

/// Element repository arrives with E06-S02; until then no element name resolves.
pub struct NoElements;

impl ElementSource for NoElements {
    fn locators(&self, _element: &str) -> Option<Vec<Locator>> {
        None
    }
}
