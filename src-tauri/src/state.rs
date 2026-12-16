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
    pub run: RunSlot,
}

pub struct ActiveRun {
    pub id: String,
    /// `None` while the run is still connecting to the browser.
    pub handle: Option<RunHandle>,
}

pub type RunSlot = Arc<Mutex<Option<ActiveRun>>>;

/// Owns the run slot for one run id; frees it on drop, only if the id still matches.
pub struct RunClaim {
    slot: RunSlot,
    id: String,
}

impl RunClaim {
    /// Claims an empty slot (in the starting state); `None` when occupied or poisoned.
    pub fn try_claim(slot: &RunSlot, id: &str) -> Option<Self> {
        let mut g = slot.lock().ok()?;
        if g.is_some() {
            return None;
        }
        *g = Some(ActiveRun {
            id: id.to_owned(),
            handle: None,
        });
        Some(Self {
            slot: Arc::clone(slot),
            id: id.to_owned(),
        })
    }

    /// Makes the run reachable by `run_control` and workspace close.
    pub fn set_handle(&self, handle: RunHandle) {
        if let Ok(mut g) = self.slot.lock() {
            if let Some(r) = g.as_mut().filter(|r| r.id == self.id) {
                r.handle = Some(handle);
            }
        }
    }
}

impl Drop for RunClaim {
    fn drop(&mut self) {
        if let Ok(mut g) = self.slot.lock() {
            if g.as_ref().is_some_and(|r| r.id == self.id) {
                *g = None;
            }
        }
    }
}

/// Element repository arrives with E06-S02; until then no element name resolves.
pub struct NoElements;

impl ElementSource for NoElements {
    fn locators(&self, _element: &str) -> Option<Vec<Locator>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot() -> RunSlot {
        Arc::new(Mutex::new(None))
    }

    #[test]
    fn second_claim_fails_until_first_drops() {
        let s = slot();
        let a = RunClaim::try_claim(&s, "a").unwrap();
        assert!(RunClaim::try_claim(&s, "b").is_none());
        drop(a);
        assert!(s.lock().unwrap().is_none());
        assert!(RunClaim::try_claim(&s, "b").is_some());
    }

    #[test]
    fn drop_clears_only_a_matching_id() {
        let s = slot();
        let a = RunClaim::try_claim(&s, "a").unwrap();
        *s.lock().unwrap() = Some(ActiveRun {
            id: "other".into(),
            handle: None,
        });
        drop(a);
        assert_eq!(s.lock().unwrap().as_ref().unwrap().id, "other");
    }
}
