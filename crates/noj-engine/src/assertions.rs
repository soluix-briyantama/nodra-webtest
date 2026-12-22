//! `assert` step: re-evaluates a check every `POLL` until it passes or the step deadline.
use noj_core::options::AssertCheck;
use noj_core::run::{ResolvedLocator, RunErrorCode};
use noj_core::testcase::Locator;
use noj_driver::port::ElementRef;

use crate::ctx::{failed, locate_once, Located, StepCx, StepError, POLL};

/// Sleeps one poll interval, never past the deadline; cancellable.
pub(crate) async fn poll_sleep(cx: &StepCx<'_>) -> Result<(), StepError> {
    tokio::select! {
        () = cx.cancel.cancelled() => Err(StepError::Cancelled),
        () = tokio::time::sleep(POLL.min(cx.remaining())) => Ok(()),
    }
}

/// A `Failed ELEMENT_NOT_FOUND` from a driver call means the element went away: `None`.
pub(crate) fn gone<T>(r: Result<T, StepError>) -> Result<Option<T>, StepError> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(StepError::Failed(e)) if e.code == RunErrorCode::ElementNotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) struct Found {
    pub count: usize,
    pub resolved: Option<(ResolvedLocator, ElementRef)>,
}

/// Query of the first locator (rank order) with any match; count 0 when none match.
pub(crate) async fn first_match(cx: &StepCx<'_>, locators: &[Locator]) -> Result<Found, StepError> {
    for (i, l) in locators.iter().enumerate() {
        if l.kind == "near" {
            return Err(failed(
                RunErrorCode::UnsupportedLocator,
                "Locator kind near is not supported yet",
            ));
        }
        let c = cx.call_ctx();
        let m = cx.guard(&c, cx.driver.query(&c, l)).await?;
        if m.count > 0 {
            if let Some(e) = &m.element {
                cx.remember(e);
            }
            let rank = u32::try_from(i + 1).unwrap_or(u32::MAX);
            let resolved = m.element.map(|e| {
                (
                    ResolvedLocator {
                        rank,
                        locator: l.clone(),
                    },
                    e,
                )
            });
            return Ok(Found {
                count: m.count,
                resolved,
            });
        }
    }
    Ok(Found {
        count: 0,
        resolved: None,
    })
}

struct Eval {
    pass: bool,
    actual: String,
    resolved: Option<ResolvedLocator>,
}

fn eval(
    pass: bool,
    actual: impl Into<String>,
    resolved: Option<ResolvedLocator>,
) -> Result<Eval, StepError> {
    Ok(Eval {
        pass,
        actual: actual.into(),
        resolved,
    })
}

pub(crate) fn invalid(msg: impl Into<String>) -> StepError {
    failed(RunErrorCode::InvalidStep, msg)
}

/// Regex via the linear-time `regex` crate; invalid pattern is an `INVALID_STEP`.
pub(crate) fn compile(pattern: &str) -> Result<regex::Regex, StepError> {
    regex::Regex::new(pattern).map_err(|e| invalid(format!("Invalid regular expression: {e}")))
}

pub(crate) async fn assert_check(
    cx: &StepCx<'_>,
    check: AssertCheck,
    locators: &[Locator],
    expected: &str,
    attribute: Option<&str>,
) -> Result<Option<ResolvedLocator>, StepError> {
    // Validate once so a bad step fails immediately, not at the deadline.
    let count_expected = match check {
        AssertCheck::Count => Some(
            expected
                .trim()
                .parse::<usize>()
                .map_err(|_| invalid("count needs a non-negative integer value"))?,
        ),
        _ => None,
    };
    let re = match check {
        AssertCheck::UrlMatches => Some(compile(expected)?),
        _ => None,
    };
    if check == AssertCheck::AttributeEquals && attribute.is_none() {
        return Err(invalid("attributeEquals needs options.attribute"));
    }
    let shown = match check {
        AssertCheck::Exists => "at least 1 element".to_string(),
        AssertCheck::NotExists => "no elements".to_string(),
        AssertCheck::Visible
        | AssertCheck::Hidden
        | AssertCheck::Enabled
        | AssertCheck::Disabled
        | AssertCheck::Checked => check.name().to_string(),
        AssertCheck::NoConsoleErrors => "no console errors".to_string(),
        _ => expected.to_string(),
    };

    let mut last = String::from("no result before the deadline");
    loop {
        let r = evaluate(
            cx,
            check,
            locators,
            expected,
            attribute,
            count_expected,
            re.as_ref(),
        )
        .await;
        match r {
            Ok(ev) if ev.pass => return Ok(ev.resolved),
            Ok(ev) => last = ev.actual,
            // Out of step time mid-evaluation: report the last value seen.
            Err(StepError::Deadline) => {}
            Err(e) => return Err(e),
        }
        if cx.remaining().is_zero() {
            let mut e = crate::ctx::run_error(
                RunErrorCode::AssertionFailed,
                format!("Assertion {} failed", check.name()),
            );
            e.expected = Some(shown);
            e.actual = Some(last);
            return Err(StepError::Failed(e));
        }
        poll_sleep(cx).await?;
    }
}

async fn evaluate(
    cx: &StepCx<'_>,
    check: AssertCheck,
    locators: &[Locator],
    expected: &str,
    attribute: Option<&str>,
    count_expected: Option<usize>,
    re: Option<&regex::Regex>,
) -> Result<Eval, StepError> {
    use AssertCheck as A;
    match check {
        A::Exists | A::NotExists | A::Count => {
            let f = first_match(cx, locators).await?;
            let pass = match check {
                A::Exists => f.count >= 1,
                A::NotExists => f.count == 0,
                _ => Some(f.count) == count_expected,
            };
            eval(
                pass,
                format!("{} elements", f.count),
                f.resolved.map(|r| r.0),
            )
        }
        A::Hidden => {
            let f = first_match(cx, locators).await?;
            let Some((rl, el)) = f.resolved else {
                return eval(f.count == 0, format!("{} elements", f.count), None);
            };
            let c = cx.call_ctx();
            match gone(cx.guard(&c, cx.driver.describe(&c, &el)).await)? {
                None => eval(true, "detached", Some(rl)),
                Some(i) => eval(
                    !i.visible,
                    if i.visible { "visible" } else { "hidden" },
                    Some(rl),
                ),
            }
        }
        A::UrlEquals | A::UrlMatches => {
            let c = cx.call_ctx();
            let url = cx.guard(&c, cx.driver.current_url(&c)).await?;
            let pass = re.map_or_else(|| url == expected, |r| r.is_match(&url));
            eval(pass, url, None)
        }
        A::ScreenshotMatches => Err(invalid("screenshotMatches is handled in steps.rs")),
        A::TitleEquals | A::TitleContains => {
            let c = cx.call_ctx();
            let t = cx.guard(&c, cx.driver.title(&c)).await?;
            let pass = if check == A::TitleEquals {
                t == expected
            } else {
                t.contains(expected)
            };
            eval(pass, t, None)
        }
        A::NoConsoleErrors => {
            if !cx.driver.capabilities().console_capture {
                return Err(failed(
                    RunErrorCode::UnsupportedAction,
                    "noConsoleErrors needs console capture, which this browser does not support",
                ));
            }
            let c = cx.call_ctx();
            let d = cx
                .guard(&c, cx.driver.diagnostics_since(&c, cx.attempt_console_mark))
                .await?;
            let texts: Vec<&str> = d.console_errors.iter().map(|e| e.text.as_str()).collect();
            eval(
                texts.is_empty(),
                if texts.is_empty() {
                    "no console errors".to_string()
                } else {
                    texts.join("; ")
                },
                None,
            )
        }
        A::Visible
        | A::Enabled
        | A::Disabled
        | A::TextEquals
        | A::TextContains
        | A::ValueEquals
        | A::AttributeEquals
        | A::Checked => {
            let (rank, locator, el) = match locate_once(cx, locators).await? {
                Located::Found {
                    rank,
                    locator,
                    element,
                } => (rank, locator, element),
                Located::None { counts } => {
                    let actual = match counts.iter().find(|n| **n > 1) {
                        Some(k) => format!("matches {k} elements"),
                        None => "element not found".to_string(),
                    };
                    return eval(false, actual, None);
                }
            };
            let rl = Some(ResolvedLocator { rank, locator });
            let c = cx.call_ctx();
            if check == A::AttributeEquals {
                let name = attribute.unwrap_or_default();
                let Some(v) = gone(cx.guard(&c, cx.driver.attribute(&c, &el, name)).await)? else {
                    return eval(false, "element detached", rl);
                };
                return eval(
                    v.as_deref() == Some(expected),
                    v.unwrap_or_else(|| "(no attribute)".into()),
                    rl,
                );
            }
            let Some(i) = gone(cx.guard(&c, cx.driver.describe(&c, &el)).await)? else {
                return eval(false, "element detached", rl);
            };
            match check {
                A::Visible => eval(i.visible, if i.visible { "visible" } else { "hidden" }, rl),
                A::Enabled => eval(
                    i.enabled,
                    if i.enabled { "enabled" } else { "disabled" },
                    rl,
                ),
                A::Disabled => eval(
                    !i.enabled,
                    if i.enabled { "enabled" } else { "disabled" },
                    rl,
                ),
                A::TextEquals => {
                    let t = i.text.trim().to_string();
                    eval(t == expected, t, rl)
                }
                A::TextContains => eval(i.text.contains(expected), i.text, rl),
                A::ValueEquals => match i.value {
                    Some(v) => eval(v == expected, v, rl),
                    None => eval(false, "no value", rl),
                },
                _ => {
                    let actual = match i.checked {
                        Some(true) => "checked",
                        Some(false) => "unchecked",
                        None => "not checkable",
                    };
                    eval(i.checked == Some(true), actual, rl)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::ElementSource;
    use noj_driver::fake::{FakeDriver, FakeElement};
    use std::collections::BTreeMap;
    use std::time::Duration;
    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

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

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn driver() -> FakeDriver {
        FakeDriver::new()
            .with_url("http://a/x")
            .with_title("Home page")
            .with_element(FakeElement {
                id: "e1".into(),
                matches: vec![loc("css")],
                text: " Hello ".into(),
                value: Some("v".into()),
                attrs: BTreeMap::from([("a".to_string(), "1".to_string())]),
                checked: Some(true),
                ..Default::default()
            })
    }

    async fn run(
        d: &FakeDriver,
        check: AssertCheck,
        expected: &str,
        attr: Option<&str>,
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
        assert_check(&cx, check, &[loc("css")], expected, attr).await
    }

    #[tokio::test(start_paused = true)]
    async fn every_check_passes_and_fails() {
        use AssertCheck as A;
        // (check, expected, attribute, passes against `driver()`)
        let rows = [
            (A::Exists, "", None, true),
            (A::NotExists, "", None, false),
            (A::Visible, "", None, true),
            (A::Hidden, "", None, false),
            (A::Enabled, "", None, true),
            (A::Disabled, "", None, false),
            (A::TextEquals, "Hello", None, true),
            (A::TextEquals, "Hell", None, false),
            (A::TextContains, "ell", None, true),
            (A::TextContains, "xyz", None, false),
            (A::ValueEquals, "v", None, true),
            (A::ValueEquals, "w", None, false),
            (A::AttributeEquals, "1", Some("a"), true),
            (A::AttributeEquals, "2", Some("a"), false),
            (A::Checked, "", None, true),
            (A::Count, "1", None, true),
            (A::Count, "2", None, false),
            (A::UrlEquals, "http://a/x", None, true),
            (A::UrlEquals, "http://a/y", None, false),
            (A::UrlMatches, r"^http://a/\w$", None, true),
            (A::UrlMatches, r"^https", None, false),
            (A::TitleEquals, "Home page", None, true),
            (A::TitleEquals, "Home", None, false),
            (A::TitleContains, "page", None, true),
            (A::TitleContains, "zzz", None, false),
            (A::NoConsoleErrors, "", None, true),
        ];
        for (check, exp, attr, pass) in rows {
            let r = run(&driver(), check, exp, attr, 300).await;
            assert_eq!(r.is_ok(), pass, "{check:?} {exp}");
            if let Err(StepError::Failed(e)) = r {
                assert_eq!(e.code, RunErrorCode::AssertionFailed);
                assert!(e.actual.is_some() && e.expected.is_some());
            }
        }
        // opposites on other states
        let d = FakeDriver::new().console_error_at(ms(0), "boom");
        assert!(run(&d, AssertCheck::NoConsoleErrors, "", None, 300)
            .await
            .is_err());
        let d = FakeDriver::new();
        assert!(run(&d, AssertCheck::NotExists, "", None, 300).await.is_ok());
        assert!(run(&d, AssertCheck::Hidden, "", None, 300).await.is_ok());
        assert!(run(&d, AssertCheck::Count, "0", None, 300).await.is_ok());
        assert!(run(&d, AssertCheck::Exists, "", None, 300).await.is_err());
        let d = FakeDriver::new().with_element(FakeElement {
            id: "e1".into(),
            matches: vec![loc("css")],
            visible_at: Duration::from_secs(3600),
            enabled_at: Duration::from_secs(3600),
            checked: Some(false),
            ..Default::default()
        });
        assert!(run(&d, AssertCheck::Hidden, "", None, 300).await.is_ok());
        assert!(run(&d, AssertCheck::Disabled, "", None, 300).await.is_ok());
        assert!(run(&d, AssertCheck::Visible, "", None, 300).await.is_err());
        assert!(run(&d, AssertCheck::Checked, "", None, 300).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn retries_until_it_passes() {
        let d = FakeDriver::new().with_element(FakeElement {
            id: "e1".into(),
            matches: vec![loc("css")],
            visible_at: ms(450),
            ..Default::default()
        });
        let start = Instant::now();
        let r = run(&d, AssertCheck::Visible, "", None, 5000).await;
        assert_eq!(r.unwrap().unwrap().rank, 1);
        assert!(start.elapsed() >= ms(450) && start.elapsed() < ms(600));
    }

    #[tokio::test(start_paused = true)]
    async fn timeout_reports_expected_and_actual_without_overshoot() {
        let start = Instant::now();
        let Err(StepError::Failed(e)) =
            run(&driver(), AssertCheck::TextEquals, "nope", None, 1000).await
        else {
            panic!("expected failure");
        };
        assert_eq!(e.expected.as_deref(), Some("nope"));
        assert_eq!(e.actual.as_deref(), Some("Hello"));
        assert_eq!(start.elapsed(), ms(1000));
    }

    #[tokio::test(start_paused = true)]
    async fn invalid_inputs_fail_fast() {
        for (c, v) in [(AssertCheck::UrlMatches, "("), (AssertCheck::Count, "x")] {
            let Err(StepError::Failed(e)) = run(&driver(), c, v, None, 1000).await else {
                panic!()
            };
            assert_eq!(e.code, RunErrorCode::InvalidStep);
        }
        let Err(StepError::Failed(e)) =
            run(&driver(), AssertCheck::AttributeEquals, "1", None, 1000).await
        else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::InvalidStep);
    }

    #[tokio::test(start_paused = true)]
    async fn ambiguous_reports_match_count_and_cancel_wins() {
        let el = |id: &str| FakeElement {
            id: id.into(),
            matches: vec![loc("css")],
            ..Default::default()
        };
        let d = FakeDriver::new()
            .with_element(el("a"))
            .with_element(el("b"));
        let Err(StepError::Failed(e)) = run(&d, AssertCheck::Visible, "", None, 200).await else {
            panic!()
        };
        assert_eq!(e.actual.as_deref(), Some("matches 2 elements"));
        assert_eq!(
            run(&d, AssertCheck::Count, "2", None, 200)
                .await
                .unwrap()
                .unwrap()
                .rank,
            1
        );

        let t = CancellationToken::new();
        let cx = StepCx {
            driver: &d,
            cancel: &t,
            deadline: Instant::now() + ms(5000),
            elements: &NoEl,
            locator_order: &[],
            attempt_console_mark: 0,
            seen: Default::default(),
        };
        t.cancel();
        assert_eq!(
            assert_check(&cx, AssertCheck::Visible, &[loc("css")], "", None)
                .await
                .err(),
            Some(StepError::Cancelled)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn no_console_errors_needs_console_capture() {
        let d = driver().with_capabilities(noj_driver::port::Capabilities {
            console_capture: false,
            network_capture: false,
            recording: false,
        });
        let Err(StepError::Failed(e)) = run(&d, AssertCheck::NoConsoleErrors, "", None, 100).await
        else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::UnsupportedAction);
    }
}
