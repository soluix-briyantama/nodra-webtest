//! Receiver of run events.
use tl_core::run::RunEvent;

/// Gets every event of a run, in order. Must not block.
pub trait RunObserver: Send + Sync {
    fn on_event(&self, event: RunEvent);
}

#[cfg(test)]
#[allow(dead_code)] // used by the run-loop tests
pub(crate) struct CollectingObserver(std::sync::Mutex<Vec<RunEvent>>);

#[cfg(test)]
#[allow(dead_code)] // used by the run-loop tests
impl CollectingObserver {
    pub(crate) fn new() -> Self {
        Self(std::sync::Mutex::new(Vec::new()))
    }

    pub(crate) fn events(&self) -> Vec<RunEvent> {
        self.0.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
impl RunObserver for CollectingObserver {
    fn on_event(&self, event: RunEvent) {
        if let Ok(mut g) = self.0.lock() {
            g.push(event);
        }
    }
}
