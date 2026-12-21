//! Fan-out of run events to several observers.
use std::sync::Arc;

use noj_core::run::RunEvent;
use noj_core::RunObserver;

/// Delivers every event to every member, in member order.
pub struct TeeObserver(Vec<Arc<dyn RunObserver>>);

impl TeeObserver {
    pub fn new(members: Vec<Arc<dyn RunObserver>>) -> Self {
        Self(members)
    }
}

impl RunObserver for TeeObserver {
    fn on_event(&self, event: RunEvent) {
        if let Some((last, rest)) = self.0.split_last() {
            for m in rest {
                m.on_event(event.clone());
            }
            last.on_event(event);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::run::{PauseReason, RunEvent};

    #[test]
    fn tee_delivers_every_event_to_every_member_in_order() {
        let a = Arc::new(CollectingObserver::new());
        let b = Arc::new(CollectingObserver::new());
        let c = Arc::new(CollectingObserver::new());
        let tee = TeeObserver::new(vec![a.clone(), b.clone(), c.clone()]);
        let evs = [
            RunEvent::Paused {
                next_seq: 1,
                reason: PauseReason::StepOver,
                prompt: None,
            },
            RunEvent::Resumed,
            RunEvent::AttemptStarted {
                attempt: 2,
                of: 2,
                data_row: None,
                data_label: None,
            },
        ];
        for e in evs.clone() {
            tee.on_event(e);
        }
        for o in [&a, &b, &c] {
            assert_eq!(o.events(), evs.to_vec());
        }
    }

    #[test]
    fn empty_tee_is_a_noop() {
        TeeObserver::new(vec![]).on_event(RunEvent::Resumed);
    }
}
