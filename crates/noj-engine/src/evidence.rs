//! Failure evidence: best effort, never fails a step.
#![allow(dead_code)] // wired by the run loop
use noj_core::run::{DriverError, Evidence};
use noj_driver::port::{BrowserDriver, CallCtx, ElementRef};
use tokio_util::sync::CancellationToken;

use crate::ctx::{StepCx, StepError, EVIDENCE_TIMEOUT, HANG_GRACE};

/// One evidence call under its own deadline, the run token and a hard outer bound.
async fn bounded<T, Fut: std::future::Future<Output = Result<T, DriverError>>>(
    cancel: &CancellationToken,
    f: impl FnOnce(CallCtx) -> Fut,
) -> Option<T> {
    let cx = CallCtx {
        deadline: EVIDENCE_TIMEOUT,
        cancel: cancel.clone(),
    };
    tokio::select! {
        () = cancel.cancelled() => None,
        r = tokio::time::timeout(EVIDENCE_TIMEOUT + HANG_GRACE, f(cx)) => r.ok()?.ok(),
    }
}

async fn set_mask(
    driver: &dyn BrowserDriver,
    cancel: &CancellationToken,
    values: &[String],
) -> Option<()> {
    bounded(cancel, |c| async move {
        driver.set_value_mask(&c, values).await
    })
    .await
}

/// Screenshot with `secrets` hidden on the page. Fails closed: no mask, no screenshot.
async fn masked_shot(
    driver: &dyn BrowserDriver,
    cancel: &CancellationToken,
    secrets: &[String],
) -> Option<String> {
    if secrets.is_empty() {
        return bounded(
            cancel,
            |c| async move { driver.screenshot_png_base64(&c).await },
        )
        .await;
    }
    let shot = match set_mask(driver, cancel, secrets).await {
        Some(()) => {
            bounded(
                cancel,
                |c| async move { driver.screenshot_png_base64(&c).await },
            )
            .await
        }
        None => None,
    };
    // Fresh token: the page is restored even when the run was cancelled meanwhile.
    set_mask(driver, &CancellationToken::new(), &[]).await;
    shot
}

/// Screenshot, URL, element DOM, diagnostics since `console_mark`. Calls run concurrently,
/// so a hung driver delays reporting by at most `EVIDENCE_TIMEOUT + HANG_GRACE`.
pub(crate) async fn capture_failure(
    driver: &dyn BrowserDriver,
    cancel: &CancellationToken,
    console_mark: u64,
    element: Option<&ElementRef>,
    secrets: &[String],
) -> Evidence {
    let mut ev = Evidence::default();
    if cancel.is_cancelled() {
        return ev;
    }
    let caps = driver.capabilities();
    let want_diag = caps.console_capture || caps.network_capture;
    let (shot, url, title, dom, diag) = tokio::join!(
        masked_shot(driver, cancel, secrets),
        bounded(cancel, |c| async move { driver.current_url(&c).await }),
        bounded(cancel, |c| async move { driver.title(&c).await }),
        async {
            match element {
                Some(el) => {
                    Some(bounded(cancel, |c| async move { driver.dom_snippet(&c, el).await }).await)
                }
                None => None,
            }
        },
        async {
            if want_diag {
                bounded(cancel, |c| async move {
                    driver.diagnostics_since(&c, console_mark).await
                })
                .await
            } else {
                None
            }
        },
    );
    ev.screenshot_png_base64 = shot;
    if ev.screenshot_png_base64.is_none() {
        ev.omitted.push("screenshot".into());
    }
    ev.url = url;
    if ev.url.is_none() {
        ev.omitted.push("url".into());
    }
    ev.page_title = title.filter(|t| !t.is_empty());
    match dom {
        Some(Some(s)) => ev.dom_snippet = Some(s),
        Some(None) => ev.omitted.push("domSnippet".into()),
        None => {}
    }
    // Missing capability or a failed diagnostics call: list as omitted, never invent.
    match diag {
        Some(d) => {
            ev.console_errors = d.console_errors;
            ev.network_failures = d.network_failures;
            ev.recent_requests = d.recent_requests;
            if !caps.console_capture {
                ev.omitted.push("consoleErrors".into());
            }
            if !caps.network_capture {
                ev.omitted.push("networkFailures".into());
            }
        }
        None => {
            ev.omitted.push("consoleErrors".into());
            ev.omitted.push("networkFailures".into());
        }
    }
    ev
}

/// Best-effort bounded screenshot for passing/finishing steps (`ScreenshotMode::Always` / `OnFinish`).
pub(crate) async fn capture_step_screenshot(
    driver: &dyn BrowserDriver,
    cancel: &CancellationToken,
    secrets: &[String],
) -> Option<String> {
    if cancel.is_cancelled() {
        return None;
    }
    masked_shot(driver, cancel, secrets).await
}

/// Step-level screenshot (errors fail the step) with `secrets` hidden on the page.
pub(crate) async fn step_screenshot(
    cx: &StepCx<'_>,
    secrets: &[String],
) -> Result<String, StepError> {
    if secrets.is_empty() {
        let c = cx.call_ctx();
        return cx.guard(&c, cx.driver.screenshot_png_base64(&c)).await;
    }
    let c = cx.call_ctx();
    let shot = match cx.guard(&c, cx.driver.set_value_mask(&c, secrets)).await {
        Ok(()) => {
            let c = cx.call_ctx();
            cx.guard(&c, cx.driver.screenshot_png_base64(&c)).await
        }
        Err(e) => Err(e),
    };
    set_mask(cx.driver, &CancellationToken::new(), &[]).await;
    shot
}

/// Evidence for a `screenshot` step: only the PNG. A failed call fails the step.
pub(crate) async fn capture_screenshot(
    cx: &StepCx<'_>,
    secrets: &[String],
) -> Result<Evidence, StepError> {
    let png = step_screenshot(cx, secrets).await?;
    Ok(Evidence {
        screenshot_png_base64: Some(png),
        ..Evidence::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::run::DriverError;
    use noj_driver::fake::{FakeDriver, FakeElement};
    use noj_driver::port::Capabilities;
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn full_evidence_without_omissions() {
        let d = FakeDriver::new()
            .with_url("http://x/")
            .with_element(FakeElement {
                id: "el1".into(),
                ..FakeElement::default()
            })
            .console_error_at(Duration::ZERO, "boom");
        let t = CancellationToken::new();
        let ev = capture_failure(&d, &t, 0, Some(&ElementRef("el1".into())), &[]).await;
        assert_eq!(ev.url.as_deref(), Some("http://x/"));
        assert!(ev.screenshot_png_base64.is_some());
        assert!(ev.dom_snippet.is_some());
        assert_eq!(ev.console_errors.len(), 1);
        assert!(ev.omitted.is_empty(), "{:?}", ev.omitted);
    }

    #[tokio::test(start_paused = true)]
    async fn omitted_names_and_no_element_is_not_omitted() {
        let d = FakeDriver::new()
            .with_capabilities(Capabilities {
                console_capture: false,
                network_capture: false,
                recording: false,
            })
            .fail("screenshot", DriverError::Protocol("x".into()), 1);
        let ev = capture_failure(&d, &CancellationToken::new(), 0, None, &[]).await;
        assert_eq!(
            ev.omitted,
            ["screenshot", "consoleErrors", "networkFailures"]
        );
        assert!(ev.dom_snippet.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn hung_driver_is_bounded() {
        let d = FakeDriver::new().hang("screenshot").hang("current_url");
        let t0 = tokio::time::Instant::now();
        let ev = capture_failure(&d, &CancellationToken::new(), 0, None, &[]).await;
        assert!(t0.elapsed() <= EVIDENCE_TIMEOUT + HANG_GRACE);
        assert_eq!(ev.omitted, ["screenshot", "url"]);
    }

    #[tokio::test(start_paused = true)]
    async fn cancelled_run_skips_evidence() {
        let t = CancellationToken::new();
        t.cancel();
        let ev = capture_failure(&FakeDriver::new(), &t, 0, None, &[]).await;
        assert_eq!(ev, Evidence::default());
    }

    #[tokio::test(start_paused = true)]
    async fn screenshots_hide_secrets_and_restore() {
        let d = FakeDriver::new();
        let secrets = ["pw".to_string()];
        let shot = capture_step_screenshot(&d, &CancellationToken::new(), &secrets).await;
        assert!(shot.is_some());
        assert_eq!(
            d.calls(),
            ["set_value_mask pw", "screenshot", "set_value_mask"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn failed_mask_omits_the_screenshot() {
        let d = FakeDriver::new().fail("set_value_mask", DriverError::Protocol("x".into()), 1);
        let secrets = ["pw".to_string()];
        let ev = capture_failure(&d, &CancellationToken::new(), 0, None, &secrets).await;
        assert!(ev.screenshot_png_base64.is_none());
        assert!(ev.omitted.contains(&"screenshot".to_string()));
    }
}
