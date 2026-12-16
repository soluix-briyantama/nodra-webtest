//! Target resolution with auto-wait: poll, actionability, restart on detach/obscured.
use std::future::Future;

use tl_core::run::{DriverError, ResolvedLocator, RunErrorCode};
use tl_core::testcase::Locator;
use tl_driver::port::{Actionability, CallCtx, ElementRef};
use tokio::time::Instant;

use crate::assertions::poll_sleep;
use crate::ctx::{failed, locate_once, map_driver_error, Located, StepCx, StepError};

/// Like `StepCx::guard`, but a driver error stays inspectable for callers that branch on it.
pub(crate) async fn raw<T>(
    cx: &StepCx<'_>,
    c: &CallCtx,
    fut: impl Future<Output = Result<T, DriverError>>,
) -> Result<Result<T, DriverError>, StepError> {
    cx.guard(c, async { Ok(fut.await) }).await
}

fn elapsed_ms(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Finds the single-match locator and waits until the element is actionable.
pub(crate) async fn resolve_actionable(
    cx: &StepCx<'_>,
    locators: &[Locator],
    need: Actionability,
) -> Result<(ResolvedLocator, ElementRef), StepError> {
    let started = Instant::now();
    let mut counts: Vec<usize> = Vec::new();
    loop {
        let restart: Option<DriverError>;
        match locate_once(cx, locators).await? {
            Located::Found {
                rank,
                locator,
                element,
            } => {
                let c = cx.call_ctx();
                match raw(cx, &c, cx.driver.wait_actionable(&c, &element, need)).await? {
                    Ok(()) => return Ok((ResolvedLocator { rank, locator }, element)),
                    Err(e @ (DriverError::Detached | DriverError::Obscured)) => restart = Some(e),
                    Err(DriverError::NotActionable(r)) => {
                        return Err(failed(
                            RunErrorCode::NotActionable,
                            format!("Element is {r} after {} ms", elapsed_ms(started)),
                        ))
                    }
                    Err(e) => return Err(map_driver_error(e)),
                }
            }
            Located::None { counts: c } => {
                counts = c;
                restart = None;
            }
        }
        poll_sleep(cx).await?;
        if cx.remaining().is_zero() {
            return Err(match restart {
                Some(e) => map_driver_error(e),
                None => not_found(&counts, started),
            });
        }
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
