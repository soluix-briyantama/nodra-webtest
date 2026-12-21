//! Run controls: pause, resume, step over, stop.
#![allow(dead_code)] // wired by the run loop
use noj_core::run::{PauseReason, RunControl, RunEvent};
use noj_core::testcase::Step;
use noj_core::RunObserver;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub(crate) enum ControlMsg {
    Basic(RunControl),
    TryStep(Step),
    ReplaceAndResume(Step),
}

/// Handle given to the caller of `start`.
#[derive(Clone)]
pub struct RunHandle {
    tx: mpsc::UnboundedSender<ControlMsg>,
    cancel: CancellationToken,
}

impl RunHandle {
    pub fn control(&self, c: RunControl) {
        if c == RunControl::Stop {
            self.stop();
        } else {
            // A closed channel means the run is over: nothing to control.
            let _ = self.tx.send(ControlMsg::Basic(c));
        }
    }

    /// Executes a single ad-hoc step against the paused session without advancing the run cursor (E06-S06).
    pub fn try_step(&self, step: Step) {
        let _ = self.tx.send(ControlMsg::TryStep(step));
    }

    /// Replaces the current paused failed step and retries it to resume the run (E06-S06).
    pub fn replace_and_resume(&self, step: Step) {
        let _ = self.tx.send(ControlMsg::ReplaceAndResume(step));
    }

    pub fn stop(&self) {
        self.cancel.cancel();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Gate {
    Go,
    Stop,
    TryStep(Step),
    ReplaceAndResume(Step),
}

pub(crate) struct Controller {
    rx: mpsc::UnboundedReceiver<ControlMsg>,
    cancel: CancellationToken,
    /// Pause requested while running.
    pending: Option<PauseReason>,
    /// The step about to run is the single step of a step over.
    stepping: bool,
}

pub(crate) fn channel() -> (RunHandle, Controller) {
    let (tx, rx) = mpsc::unbounded_channel();
    let cancel = CancellationToken::new();
    (
        RunHandle {
            tx,
            cancel: cancel.clone(),
        },
        Controller {
            rx,
            cancel,
            pending: None,
            stepping: false,
        },
    )
}

impl Controller {
    pub(crate) fn cancel_token(&self) -> CancellationToken {
        self.cancel.clone()
    }

    /// Call after the last step: a pause requested meanwhile is dropped.
    pub(crate) fn drop_pending_pause(&mut self) {
        self.pending = None;
        while self.rx.try_recv().is_ok() {}
    }

    pub(crate) fn step_done(&mut self) {
        if self.stepping {
            self.stepping = false;
            self.pending = Some(PauseReason::StepOver);
        }
    }

    fn absorb(&mut self) {
        while let Ok(c) = self.rx.try_recv() {
            match c {
                ControlMsg::Basic(RunControl::Pause) => self.pending = Some(PauseReason::Requested),
                ControlMsg::Basic(RunControl::StepOver) => {
                    self.pending.get_or_insert(PauseReason::Requested);
                }
                ControlMsg::Basic(RunControl::Resume | RunControl::Stop)
                | ControlMsg::TryStep(_)
                | ControlMsg::ReplaceAndResume(_) => {}
            }
        }
    }

    pub(crate) async fn wait_paused(
        &mut self,
        next_seq: u32,
        reason: PauseReason,
        prompt: Option<String>,
        emit_paused: bool,
        observer: &dyn RunObserver,
    ) -> Gate {
        if emit_paused {
            observer.on_event(RunEvent::Paused {
                next_seq,
                reason,
                prompt,
            });
        }
        loop {
            tokio::select! {
                () = self.cancel.cancelled() => return Gate::Stop,
                c = self.rx.recv() => match c {
                    Some(ControlMsg::Basic(RunControl::Resume)) => {
                        observer.on_event(RunEvent::Resumed);
                        return Gate::Go;
                    }
                    Some(ControlMsg::Basic(RunControl::StepOver)) => {
                        observer.on_event(RunEvent::Resumed);
                        self.stepping = true;
                        return Gate::Go;
                    }
                    Some(ControlMsg::TryStep(step)) => {
                        return Gate::TryStep(step);
                    }
                    Some(ControlMsg::ReplaceAndResume(step)) => {
                        observer.on_event(RunEvent::Resumed);
                        return Gate::ReplaceAndResume(step);
                    }
                    Some(ControlMsg::Basic(RunControl::Pause)) => {}
                    None | Some(ControlMsg::Basic(RunControl::Stop)) => return Gate::Stop,
                },
            }
        }
    }

    pub(crate) async fn before_step(&mut self, next_seq: u32, observer: &dyn RunObserver) -> Gate {
        if self.cancel.is_cancelled() {
            return Gate::Stop;
        }
        self.absorb();
        let Some(reason) = self.pending.take() else {
            return Gate::Go;
        };
        self.wait_paused(next_seq, reason, None, true, observer)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observer::CollectingObserver;
    use std::sync::Arc;

    #[tokio::test(start_paused = true)]
    async fn pause_step_over_resume_sequence() {
        let (h, mut c) = channel();
        let o = Arc::new(CollectingObserver::new());
        assert_eq!(c.before_step(1, &*o).await, Gate::Go);
        c.step_done();
        h.control(RunControl::Pause);
        let h2 = h.clone();
        let t = tokio::spawn(async move {
            tokio::task::yield_now().await;
            h2.control(RunControl::StepOver);
        });
        assert_eq!(c.before_step(2, &*o).await, Gate::Go);
        t.await.unwrap();
        c.step_done();
        let h3 = h.clone();
        let t = tokio::spawn(async move {
            tokio::task::yield_now().await;
            h3.control(RunControl::Resume);
        });
        assert_eq!(c.before_step(3, &*o).await, Gate::Go);
        t.await.unwrap();
        c.step_done();
        assert_eq!(c.before_step(4, &*o).await, Gate::Go);
        assert_eq!(
            o.events(),
            vec![
                RunEvent::Paused {
                    next_seq: 2,
                    reason: PauseReason::Requested,
                    prompt: None,
                },
                RunEvent::Resumed,
                RunEvent::Paused {
                    next_seq: 3,
                    reason: PauseReason::StepOver,
                    prompt: None,
                },
                RunEvent::Resumed,
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn resume_while_running_is_ignored_and_running_step_over_pauses() {
        let (h, mut c) = channel();
        let o = CollectingObserver::new();
        h.control(RunControl::Resume);
        assert_eq!(c.before_step(1, &o).await, Gate::Go);
        assert!(o.events().is_empty());
        h.control(RunControl::StepOver);
        let h2 = h.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            h2.control(RunControl::Resume);
        });
        assert_eq!(c.before_step(2, &o).await, Gate::Go);
        assert_eq!(
            o.events()[0],
            RunEvent::Paused {
                next_seq: 2,
                reason: PauseReason::Requested,
                prompt: None,
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stop_while_paused_returns_stop() {
        let (h, mut c) = channel();
        let o = CollectingObserver::new();
        h.control(RunControl::Pause);
        let h2 = h.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            h2.stop();
        });
        assert_eq!(c.before_step(1, &o).await, Gate::Stop);
        assert!(c.cancel_token().is_cancelled());
    }

    #[tokio::test(start_paused = true)]
    async fn pause_during_last_step_is_dropped() {
        let (h, mut c) = channel();
        let o = CollectingObserver::new();
        h.control(RunControl::Pause);
        c.drop_pending_pause();
        assert_eq!(c.before_step(1, &o).await, Gate::Go);
        assert!(o.events().is_empty());
    }
}
