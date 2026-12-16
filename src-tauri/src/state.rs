//! Process-wide state managed by Tauri.
use std::sync::{Arc, Mutex};

use tl_store::{Deps, OpenWorkspace, RecentWorkspaces};

#[derive(Clone)]
pub struct AppState {
    pub current: Arc<Mutex<Option<OpenWorkspace>>>,
    pub recent: Arc<RecentWorkspaces>,
    pub deps: Deps,
}
