//! Target resolution with auto-wait: poll, actionability, restart on detach/obscured.
use std::future::Future;

use noj_core::run::{DriverError, ResolvedLocator, RunErrorCode};
use noj_core::testcase::Locator;
use noj_driver::port::{Actionability, CallCtx, ElementRef};
use tokio::time::Instant;

use crate::assertions::poll_sleep;
use crate::ctx::{failed, locate_once, map_driver_error, Located, StepCx, StepError};

/// Like `StepCx::guard`, but a driver error stays inspectable for callers that branch on it.
pub(crate) async fn raw<T>(
    cx: &StepCx<'_>,
    c: &CallCtx,
    fut: impl Future<Output = Result<T, DriverError>>,
) -> Result<Result<T, DriverError>, StepError> {
    match cx.guard(c, async { Ok(fut.await) }).await? {
        Err(DriverError::Timeout) if cx.remaining().is_zero() => Err(StepError::Deadline),
        r => Ok(r),
    }
}

fn elapsed_ms(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

enum Once {
    Done(ResolvedLocator, ElementRef),
    /// Retry after a poll: the restart reason or the per-locator counts.
    Retry(Option<DriverError>, Vec<usize>),
}

async fn once(
    cx: &StepCx<'_>,
    locators: &[Locator],
    need: Actionability,
    started: Instant,
) -> Result<Once, StepError> {
    match locate_once(cx, locators).await? {
        Located::Found {
            rank,
            locator,
            element,
        } => {
            let c = cx.call_ctx();
            match raw(cx, &c, cx.driver.wait_actionable(&c, &element, need)).await? {
                Ok(()) => {
                    let c2 = cx.call_ctx();
                    match raw(cx, &c2, cx.driver.wait_settled(&c2, &element)).await? {
                        Ok(()) => Ok(Once::Done(ResolvedLocator { rank, locator }, element)),
                        Err(e @ (DriverError::Detached | DriverError::Obscured)) => {
                            Ok(Once::Retry(Some(e), Vec::new()))
                        }
                        Err(DriverError::NotActionable(r)) => Err(failed(
                            RunErrorCode::NotActionable,
                            format!("Element is {r} after {} ms", elapsed_ms(started)),
                        )),
                        Err(e) => Err(map_driver_error(e)),
                    }
                }
                Err(e @ (DriverError::Detached | DriverError::Obscured)) => {
                    Ok(Once::Retry(Some(e), Vec::new()))
                }
                Err(DriverError::NotActionable(r)) => Err(failed(
                    RunErrorCode::NotActionable,
                    format!("Element is {r} after {} ms", elapsed_ms(started)),
                )),
                Err(e) => Err(map_driver_error(e)),
            }
        }
        Located::None { counts } => Ok(Once::Retry(None, counts)),
    }
}

/// Finds the single-match locator and waits until the element is actionable.
pub(crate) async fn resolve_actionable(
    cx: &StepCx<'_>,
    locators: &[Locator],
    need: Actionability,
) -> Result<(ResolvedLocator, ElementRef), StepError> {
    let ranked = noj_core::rank_locators(locators, cx.locator_order);
    let started = Instant::now();
    let mut restart: Option<DriverError> = None;
    let mut counts: Vec<usize> = Vec::new();
    loop {
        match once(cx, &ranked, need, started).await {
            Ok(Once::Done(rl, el)) => return Ok((rl, el)),
            Ok(Once::Retry(r, c)) => {
                restart = r;
                counts = c;
            }
            // Out of step time mid-poll: report what the loop last saw.
            Err(StepError::Deadline) => return Err(exhausted(restart, &counts, started)),
            Err(e) => return Err(e),
        }
        poll_sleep(cx).await?;
        if cx.remaining().is_zero() {
            return Err(exhausted(restart, &counts, started));
        }
    }
}

fn exhausted(restart: Option<DriverError>, counts: &[usize], started: Instant) -> StepError {
    match restart {
        Some(e) => map_driver_error(e),
        None => not_found(counts, started),
    }
}

fn not_found(counts: &[usize], started: Instant) -> StepError {
    match counts.iter().max() {
        Some(&k) if k > 1 => failed(
            RunErrorCode::ElementAmbiguous,
            format!("Ambiguous: matches {k} elements"),
        ),
        _ => failed(
            RunErrorCode::ElementNotFound,
            format!("Element not found within {} ms", elapsed_ms(started)),
        ),
    }
}
