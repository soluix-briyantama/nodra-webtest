//! `waitFor` step: element states, URL, network idle and fixed time.
use std::time::Duration;

use noj_core::options::WaitKind;
use noj_core::run::{ResolvedLocator, RunErrorCode};
use noj_core::testcase::Locator;

use crate::assertions::{compile, first_match, gone, invalid, poll_sleep};
use crate::ctx::{failed, or_deadline, StepCx, StepError};

pub(crate) async fn wait_for(
    cx: &StepCx<'_>,
    kind: WaitKind,
    locators: &[Locator],
    value: &str,
    state: &str,
    match_mode: &str,
    quiet: Duration,
) -> Result<Option<ResolvedLocator>, StepError> {
    let total_ms = cx.remaining().as_millis();
    match kind {
        WaitKind::Time => {
            let n: u64 = value
                .trim()
                .parse()
                .ok()
                .filter(|n| *n <= 600_000)
                .ok_or_else(|| invalid("time needs a whole number of milliseconds, 0 to 600000"))?;
            tokio::select! {
                () = cx.cancel.cancelled() => Err(StepError::Cancelled),
                () = tokio::time::sleep(Duration::from_millis(n)) => Ok(None),
            }
        }
        WaitKind::NetworkIdle => {
            let c = cx.call_ctx();
            or_deadline(
                cx.guard(&c, cx.driver.wait_network_idle(&c, quiet)).await,
                || timeout(total_ms, "the network to be idle"),
            )?;
            Ok(None)
        }
        WaitKind::Url => {
            let re = match match_mode {
                "equals" | "" | "contains" => None,
                "matches" => Some(compile(value)?),
                other => {
                    return Err(invalid(format!(
                        "match must be equals, contains or matches, not {other}"
                    )))
                }
            };
            loop {
                let c = cx.call_ctx();
                let url = or_deadline(cx.guard(&c, cx.driver.current_url(&c)).await, || {
                    timeout(total_ms, "the URL to match")
                })?;
                let ok = match (&re, match_mode) {
                    (Some(r), _) => r.is_match(&url),
                    (None, "contains") => url.contains(value),
                    _ => url == value,
                };
                if ok {
                    return Ok(None);
                }
                if cx.remaining().is_zero() {
                    return Err(timeout(total_ms, "the URL to match"));
                }
                poll_sleep(cx).await?;
            }
        }
        WaitKind::Element => {
            if !matches!(state, "attached" | "visible" | "hidden" | "detached") {
                return Err(invalid(format!(
                    "state must be attached, visible, hidden or detached, not {state}"
                )));
            }
            loop {
                let it = async {
                    let f = first_match(cx, locators).await?;
                    Ok(match (state, f.resolved) {
                        ("detached", r) => (f.count == 0, r.map(|r| r.0)),
                        ("attached", r) => (f.count > 0, r.map(|r| r.0)),
                        ("hidden", None) => (f.count == 0, None),
                        (_, None) => (false, None),
                        (s, Some((rl, el))) => {
                            let c = cx.call_ctx();
                            let vis = gone(cx.guard(&c, cx.driver.describe(&c, &el)).await)?
                                .map(|i| i.visible);
                            let ok = match (s, vis) {
                                ("hidden", v) => v != Some(true),
                                (_, v) => v == Some(true),
                            };
                            (ok, Some(rl))
                        }
                    })
                };
                let (ok, rl) = or_deadline(it.await, || {
                    timeout(total_ms, &format!("the element to be {state}"))
                })?;
                if ok {
                    return Ok(rl);
                }
                if cx.remaining().is_zero() {
                    return Err(timeout(total_ms, &format!("the element to be {state}")));
                }
                poll_sleep(cx).await?;
            }
        }
    }
}

fn timeout(ms: u128, what: &str) -> StepError {
    failed(
        RunErrorCode::Timeout,
        format!("Timed out after {ms} ms waiting for {what}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::ElementSource;
    use noj_driver::fake::{FakeDriver, FakeElement};
    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

    struct NoEl;
    impl ElementSource for NoEl {
        fn locators(&self, _: &str) -> Option<Vec<Locator>> {
            None
        }
    }

    fn loc() -> Locator {
        Locator {
            kind: "css".into(),
            extra: Default::default(),
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    async fn wait(
        d: &FakeDriver,
        kind: WaitKind,
        value: &str,
        state: &str,
        mode: &str,
        timeout: u64,
    ) -> Result<Option<ResolvedLocator>, StepError> {
        let t = CancellationToken::new();
        let cx = StepCx {
            driver: d,
            cancel: &t,
            deadline: Instant::now() + ms(timeout),
            elements: &NoEl,
            locator_order: &[],
            attempt_console_mark: 0,
            seen: Default::default(),
        };
        wait_for(&cx, kind, &[loc()], value, state, mode, ms(500)).await
    }

    fn el(visible_at: u64, detach_at: Option<u64>) -> FakeDriver {
        FakeDriver::new().with_element(FakeElement {
            id: "e1".into(),
            matches: vec![loc()],
            visible_at: ms(visible_at),
            detach_at: detach_at.map(ms),
            ..Default::default()
        })
    }

    #[tokio::test(start_paused = true)]
    async fn element_states() {
        let w = |d: FakeDriver, s: &'static str, t: u64| async move {
            wait(&d, WaitKind::Element, "", s, "", t).await
        };
        assert!(w(el(0, None), "visible", 500).await.is_ok());
        assert!(w(el(300, None), "visible", 2000).await.is_ok());
        assert!(w(el(5000, None), "attached", 500).await.is_ok());
        assert!(w(el(5000, None), "hidden", 500).await.is_ok());
        assert!(w(FakeDriver::new(), "hidden", 500).await.is_ok());
        assert!(w(FakeDriver::new(), "detached", 500).await.is_ok());
        assert!(w(el(0, None), "hidden", 500).await.is_err());
        assert!(w(el(0, None), "detached", 500).await.is_err());
        assert!(w(FakeDriver::new(), "attached", 500).await.is_err());
        let Err(StepError::Failed(e)) = w(FakeDriver::new(), "visible", 1000).await else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::Timeout);
        assert_eq!(
            e.message,
            "Timed out after 1000 ms waiting for the element to be visible"
        );
        let Err(StepError::Failed(e)) = w(el(0, None), "bogus", 1000).await else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::InvalidStep);
    }

    #[tokio::test(start_paused = true)]
    async fn detached_element_leaves() {
        let d = el(0, Some(400));
        assert!(wait(&d, WaitKind::Element, "", "detached", "", 3000)
            .await
            .is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn url_modes() {
        let d = FakeDriver::new().with_url("http://a/path?q=1");
        let u = |v: &'static str, m: &'static str| {
            let d = &d;
            async move { wait(d, WaitKind::Url, v, "", m, 300).await }
        };
        assert!(u("http://a/path?q=1", "equals").await.is_ok());
        assert!(u("http://a/path?q=1", "").await.is_ok());
        assert!(u("path", "equals").await.is_err());
        assert!(u("path", "contains").await.is_ok());
        assert!(u(r"q=\d$", "matches").await.is_ok());
        assert!(u(r"^https", "matches").await.is_err());
        let Err(StepError::Failed(e)) = u("(", "matches").await else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::InvalidStep);
    }

    #[tokio::test(start_paused = true)]
    async fn time_and_network_idle() {
        let d = FakeDriver::new();
        let start = Instant::now();
        assert!(wait(&d, WaitKind::Time, "2500", "", "", 60_000)
            .await
            .is_ok());
        assert_eq!(start.elapsed(), ms(2500));
        let Err(StepError::Failed(e)) = wait(&d, WaitKind::Time, "x", "", "", 1000).await else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::InvalidStep);
        assert!(wait(&d, WaitKind::NetworkIdle, "", "", "", 5000)
            .await
            .is_ok());
        assert!(d.calls().iter().any(|c| c.starts_with("wait_network_idle")));
    }

    #[tokio::test(start_paused = true)]
    async fn network_idle_deadline_is_a_step_timeout() {
        let d = FakeDriver::new().fail("wait_network_idle", noj_core::run::DriverError::Timeout, 1);
        let Err(StepError::Failed(e)) = wait(&d, WaitKind::NetworkIdle, "", "", "", 0).await else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::Timeout);
    }
}
