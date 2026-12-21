//! Step context: deadlines, guarded driver calls and error mapping.
#![allow(dead_code)] // wired by the run loop
use std::future::Future;
use std::time::Duration;

use noj_core::run::{DriverError, RunError, RunErrorCode};
use noj_core::testcase::Locator;
use noj_core::{ElementSource, LocatorKind};
use noj_driver::port::{BrowserDriver, CallCtx, ElementRef};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub(crate) const POLL: Duration = Duration::from_millis(100);
pub(crate) const HANG_GRACE: Duration = Duration::from_millis(1000);
pub(crate) const EVIDENCE_TIMEOUT: Duration = Duration::from_millis(3000);
pub(crate) const CLOSE_TIMEOUT: Duration = Duration::from_millis(1000);
pub(crate) const MAX_CALL_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum StepError {
    Failed(RunError),
    Errored(RunError),
    Cancelled,
    /// The driver gave up because the step deadline passed. Poll loops turn it into their
    /// own failure; anywhere else it is `Errored BROWSER_TIMEOUT` (see `into_final`).
    Deadline,
}

/// Replaces `Deadline` with the caller's own failure.
pub(crate) fn or_deadline<T>(
    r: Result<T, StepError>,
    f: impl FnOnce() -> StepError,
) -> Result<T, StepError> {
    match r {
        Err(StepError::Deadline) => Err(f()),
        r => r,
    }
}

impl StepError {
    /// A `Deadline` that no loop claimed is a browser that did not answer.
    pub(crate) fn into_final(self) -> Self {
        match self {
            Self::Deadline => map_driver_error(DriverError::Timeout),
            e => e,
        }
    }
}

pub(crate) fn run_error(code: RunErrorCode, message: impl Into<String>) -> RunError {
    RunError {
        code,
        message: message.into(),
        expected: None,
        actual: None,
    }
}

pub(crate) fn failed(code: RunErrorCode, message: impl Into<String>) -> StepError {
    StepError::Failed(run_error(code, message))
}

/// Maps a driver error to the step outcome (Step semantics).
pub(crate) fn map_driver_error(e: DriverError) -> StepError {
    use RunErrorCode as C;
    match e {
        DriverError::Timeout => {
            StepError::Errored(run_error(C::BrowserTimeout, "browser did not respond"))
        }
        DriverError::BrowserGone => StepError::Errored(run_error(
            C::BrowserGone,
            "the browser closed during the step",
        )),
        DriverError::Protocol(m) => StepError::Errored(run_error(C::ProtocolError, m)),
        DriverError::Cancelled => StepError::Cancelled,
        DriverError::NotFound | DriverError::Detached => {
            failed(C::ElementNotFound, "Element not found")
        }
        DriverError::Obscured => failed(C::ElementObscured, "Another element covers the target"),
        DriverError::NotActionable(r) => failed(C::NotActionable, format!("Element is {r}")),
        DriverError::Unsupported(m) if m == "not checkable" => failed(C::NotCheckable, m),
        DriverError::Unsupported(m) => failed(C::UnsupportedAction, m),
    }
}

pub(crate) struct StepCx<'a> {
    pub driver: &'a dyn BrowserDriver,
    pub cancel: &'a CancellationToken,
    /// Step deadline.
    pub deadline: Instant,
    pub elements: &'a dyn ElementSource,
    pub locator_order: &'a [LocatorKind],
    pub attempt_console_mark: u64,
    /// Last element a query resolved in this step (evidence for failed assert/wait).
    pub seen: std::sync::Mutex<Option<ElementRef>>,
}

impl StepCx<'_> {
    pub(crate) fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    pub(crate) fn remember(&self, el: &ElementRef) {
        if let Ok(mut g) = self.seen.lock() {
            *g = Some(el.clone());
        }
    }

    pub(crate) fn take_seen(&self) -> Option<ElementRef> {
        self.seen.lock().ok().and_then(|mut g| g.take())
    }

    pub(crate) fn call_ctx(&self) -> CallCtx {
        CallCtx {
            deadline: self.remaining(),
            cancel: self.cancel.clone(),
        }
    }

    /// Runs one driver call under `deadline + HANG_GRACE` and the run cancel token.
    pub(crate) async fn guard<T>(
        &self,
        ctx: &CallCtx,
        fut: impl Future<Output = Result<T, DriverError>>,
    ) -> Result<T, StepError> {
        let limit = ctx.deadline.saturating_add(HANG_GRACE);
        tokio::select! {
            () = self.cancel.cancelled() => Err(StepError::Cancelled),
            r = tokio::time::timeout(limit, fut) => match r {
                Ok(Err(DriverError::Timeout)) if self.remaining().is_zero() => {
                    Err(StepError::Deadline)
                }
                Ok(inner) => inner.map_err(map_driver_error),
                Err(_) => Err(map_driver_error(DriverError::Timeout)),
            },
        }
    }
}

pub(crate) enum Located {
    Found {
        rank: u32,
        locator: Locator,
        element: ElementRef,
    },
    /// Match count per locator, in order (0 or several).
    None { counts: Vec<usize> },
}

/// One pass over the locators: first with exactly one match wins.
pub(crate) async fn locate_once(
    cx: &StepCx<'_>,
    locators: &[Locator],
) -> Result<Located, StepError> {
    let mut counts = Vec::with_capacity(locators.len());
    for (i, l) in locators.iter().enumerate() {
        if l.kind == "near" {
            return Err(failed(
                RunErrorCode::UnsupportedLocator,
                "Locator kind near is not supported yet",
            ));
        }
        let c = cx.call_ctx();
        let m = cx.guard(&c, cx.driver.query(&c, l)).await?;
        if let (1, Some(element)) = (m.count, m.element) {
            cx.remember(&element);
            return Ok(Located::Found {
                rank: u32::try_from(i + 1).unwrap_or(u32::MAX),
                locator: l.clone(),
                element,
            });
        }
        counts.push(m.count);
    }
    Ok(Located::None { counts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_driver::fake::{FakeDriver, FakeElement};

    struct NoEl;
    impl ElementSource for NoEl {
        fn locators(&self, _: &str) -> Option<Vec<Locator>> {
            None
        }
    }

    fn loc(kind: &str) -> Locator {
        Locator {
            kind: kind.into(),
            extra: Default::default(),
        }
    }

    fn cx<'a>(d: &'a FakeDriver, t: &'a CancellationToken, ms: u64) -> StepCx<'a> {
        StepCx {
            driver: d,
            cancel: t,
            deadline: Instant::now() + Duration::from_millis(ms),
            elements: &NoEl,
            locator_order: &[],
            attempt_console_mark: 0,
            seen: Default::default(),
        }
    }

    fn el(id: &str, kind: &str) -> FakeElement {
        FakeElement {
            id: id.into(),
            matches: vec![loc(kind)],
            ..Default::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn guard_maps_hang_to_browser_timeout_after_grace() {
        let d = FakeDriver::new().hang("title");
        let t = CancellationToken::new();
        let c = cx(&d, &t, 2000);
        let start = Instant::now();
        let ctx = c.call_ctx();
        let r = c.guard(&ctx, d.title(&ctx)).await;
        assert_eq!(start.elapsed(), Duration::from_millis(3000));
        match r {
            Err(StepError::Errored(e)) => {
                assert_eq!(e.code, RunErrorCode::BrowserTimeout);
                assert_eq!(e.message, "browser did not respond");
            }
            _ => panic!("expected Errored"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_wins_over_pending_call() {
        let d = FakeDriver::new().hang("title");
        let t = CancellationToken::new();
        let c = cx(&d, &t, 60_000);
        let t2 = t.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            t2.cancel();
        });
        let start = Instant::now();
        let ctx = c.call_ctx();
        let r = c.guard(&ctx, d.title(&ctx)).await;
        assert_eq!(r.err(), Some(StepError::Cancelled));
        assert_eq!(start.elapsed(), Duration::from_millis(50));
    }

    #[test]
    fn driver_errors_map() {
        use RunErrorCode as C;
        let code = |e| match map_driver_error(e) {
            StepError::Failed(r) => ("failed", Some(r.code)),
            StepError::Errored(r) => ("errored", Some(r.code)),
            StepError::Cancelled => ("cancelled", None),
            StepError::Deadline => ("deadline", None),
        };
        assert_eq!(
            code(DriverError::BrowserGone),
            ("errored", Some(C::BrowserGone))
        );
        assert_eq!(
            code(DriverError::Protocol("x".into())),
            ("errored", Some(C::ProtocolError))
        );
        assert_eq!(code(DriverError::Cancelled), ("cancelled", None));
        assert_eq!(
            code(DriverError::Detached),
            ("failed", Some(C::ElementNotFound))
        );
        assert_eq!(
            code(DriverError::Obscured),
            ("failed", Some(C::ElementObscured))
        );
        assert_eq!(
            code(DriverError::Unsupported("not checkable".into())),
            ("failed", Some(C::NotCheckable))
        );
        assert_eq!(
            code(DriverError::Unsupported("y".into())),
            ("failed", Some(C::UnsupportedAction))
        );
        match map_driver_error(DriverError::NotActionable("not visible".into())) {
            StepError::Failed(r) => assert_eq!(r.message, "Element is not visible"),
            _ => panic!(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn locate_once_rank_ambiguity_and_near() {
        let d = FakeDriver::new()
            .with_element(el("a", "css"))
            .with_element(el("b", "text"))
            .with_element(el("c", "text"))
            .with_element(el("d", "role"));
        let t = CancellationToken::new();
        let c = cx(&d, &t, 1000);
        // zero matches then ambiguous then single: rank 3
        let ls = [loc("testid"), loc("text"), loc("role")];
        match locate_once(&c, &ls).await {
            Ok(Located::Found { rank, element, .. }) => {
                assert_eq!((rank, element.0.as_str()), (3, "d"))
            }
            _ => panic!("expected Found"),
        }
        match locate_once(&c, &[loc("testid"), loc("text")]).await {
            Ok(Located::None { counts }) => assert_eq!(counts, vec![0, 2]),
            _ => panic!("expected None"),
        }
        match locate_once(&c, &[loc("near")]).await {
            Err(StepError::Failed(e)) => assert_eq!(e.code, RunErrorCode::UnsupportedLocator),
            _ => panic!("expected near failure"),
        }
    }
}
