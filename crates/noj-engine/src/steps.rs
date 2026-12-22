//! One handler per action kind (Step semantics). Placeholders are already resolved.
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use noj_core::options::{AssertCheck, WaitKind};
use noj_core::run::{DriverError, Evidence, ResolvedLocator, RunErrorCode, VisualDiffSummary};
use noj_core::testcase::{ActionKind, Locator, Step};
use noj_core::FileSystem;
use noj_driver::port::{Actionability, ClickKind, ElementRef, FrameTarget, KeyPress, TabTarget};

use crate::assertions::{assert_check, invalid, poll_sleep};
use crate::ctx::{failed, locate_once, map_driver_error, or_deadline, Located, StepCx, StepError};
use crate::evidence::{capture_screenshot, step_screenshot};
use crate::resolve::{raw, resolve_actionable};
use crate::waits::wait_for;

/// Mutable state shared by the steps of one attempt.
pub(crate) struct RunState {
    pub vars: BTreeMap<String, String>,
    pub fs: Arc<dyn FileSystem>,
    pub workspace_root: PathBuf,
    /// Element the current step resolved; read by the run loop for failure evidence.
    /// Source of the secret values to hide on screenshots.
    pub masker: std::sync::Arc<crate::mask::Masker>,
    pub element: Option<ElementRef>,
    /// Visual diff payload from a failed `screenshotMatches` assertion.
    pub visual_diff: Option<(VisualDiffSummary, String)>,
}

#[derive(Default)]
pub(crate) struct StepOutcome {
    pub locator: Option<ResolvedLocator>,
    pub evidence: Option<Evidence>,
}

const ACT: Actionability = Actionability {
    visible: true,
    enabled: true,
};
const REACH: Actionability = Actionability {
    visible: false,
    enabled: false,
};

fn locators_of(cx: &StepCx<'_>, step: &Step) -> Result<Vec<Locator>, StepError> {
    let t = step
        .target
        .as_ref()
        .filter(|t| t.is_set())
        .ok_or_else(|| invalid(format!("{} needs a target", step.action.name())))?;
    if let Some(l) = t.locators.as_ref().filter(|l| !l.is_empty()) {
        return Ok(l.clone());
    }
    let name = t.element.as_deref().unwrap_or_default();
    cx.elements.locators(name).ok_or_else(|| {
        failed(
            RunErrorCode::ElementNotFound,
            format!("Element \"{name}\" is not defined. Use a locator list in the target until the element repository exists"),
        )
    })
}

enum Act {
    Click(ClickKind),
    Hover,
    Type(String),
    Clear,
    Select(String),
    Checked(bool),
    Scroll,
    Upload(Vec<String>),
    /// Only wait for the element (pressKey with a target).
    None,
}

/// Resolve + auto-wait + act; `Detached`/`Obscured` restart resolution until the deadline.
async fn act(
    cx: &StepCx<'_>,
    rt: &mut RunState,
    step: &Step,
    need: Actionability,
    what: &Act,
) -> Result<Option<ResolvedLocator>, StepError> {
    let locators = locators_of(cx, step)?;
    loop {
        let (rl, el) = resolve_actionable(cx, &locators, need).await?;
        rt.element = Some(el.clone());
        let c = cx.call_ctx();
        let d = cx.driver;
        let r = match what {
            Act::Click(k) => raw(cx, &c, d.click(&c, &el, *k)).await?,
            Act::Hover => raw(cx, &c, d.hover(&c, &el)).await?,
            Act::Type(t) => raw(cx, &c, d.type_text(&c, &el, t)).await?,
            Act::Clear => raw(cx, &c, d.clear(&c, &el)).await?,
            Act::Select(v) => raw(cx, &c, d.select_option(&c, &el, v)).await?,
            Act::Checked(b) => raw(cx, &c, d.set_checked(&c, &el, *b)).await?,
            Act::Scroll => raw(cx, &c, d.scroll_into_view(&c, &el)).await?,
            Act::Upload(p) => raw(cx, &c, d.upload(&c, &el, p)).await?,
            Act::None => Ok(()),
        };
        match r {
            Ok(()) => return Ok(Some(rl)),
            Err(e @ (DriverError::Detached | DriverError::Obscured)) => {
                if cx.remaining().is_zero() {
                    return Err(map_driver_error(e));
                }
                poll_sleep(cx).await?;
                if cx.remaining().is_zero() {
                    return Err(map_driver_error(e));
                }
            }
            Err(e) => return Err(map_driver_error(e)),
        }
    }
}

/// Scrolls lazy or virtual lists while no locator matches anything. It never completes: the
/// resolving future beside it owns the outcome, including the not-found error.
async fn reveal(cx: &StepCx<'_>, locators: &[Locator]) -> Infallible {
    while poll_sleep(cx).await.is_ok() && !cx.remaining().is_zero() {
        match locate_once(cx, locators).await {
            Ok(Located::None { counts }) if counts.iter().all(|&n| n == 0) => {
                let c = cx.call_ctx();
                if cx.guard(&c, cx.driver.scroll_step(&c)).await.is_err() {
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    std::future::pending().await
}

fn out(locator: Option<ResolvedLocator>) -> StepOutcome {
    StepOutcome {
        locator,
        evidence: None,
    }
}

fn parse_key(v: &str) -> Result<KeyPress, StepError> {
    const NAMED: [&str; 14] = [
        "Enter",
        "Tab",
        "Escape",
        "Backspace",
        "Delete",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Space",
    ];
    let bad = || {
        invalid(format!(
            "Unknown key \"{v}\". Use a key like Enter or Control+A"
        ))
    };
    let (mods, key) = if v == "+" {
        ("", "+")
    } else if let Some(m) = v.strip_suffix("++") {
        (m, "+")
    } else {
        v.rsplit_once('+').unwrap_or(("", v))
    };
    if !NAMED.contains(&key) && key.chars().count() != 1 {
        return Err(bad());
    }
    let mut kp = KeyPress {
        key: key.to_owned(),
        ..KeyPress::default()
    };
    if !mods.is_empty() {
        for m in mods.split('+') {
            match m {
                "Control" => kp.control = true,
                "Shift" => kp.shift = true,
                "Alt" => kp.alt = true,
                "Meta" => kp.meta = true,
                _ => return Err(bad()),
            }
        }
    }
    Ok(kp)
}

fn check_url(v: &str) -> bool {
    let Some((scheme, rest)) = v.split_once(':') else {
        return false;
    };
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.strip_prefix("//").is_some_and(|r| !r.is_empty()),
        "file" => !rest.is_empty(),
        "about" => !rest.is_empty(),
        _ => false,
    }
}

/// Relative, no drive/UNC prefix, no `..`; `/` and `\\` both count as separators on every OS.
fn stays_inside(p: &str) -> bool {
    let norm = p.replace('\\', "/");
    let b = norm.as_bytes();
    if norm.starts_with('/') || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') {
        return false;
    }
    Path::new(&norm)
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn upload_paths(rt: &RunState, value: &str) -> Result<Vec<String>, StepError> {
    let mut paths = Vec::new();
    for raw_p in value.split('|').map(str::trim).filter(|p| !p.is_empty()) {
        if !stays_inside(raw_p) {
            return Err(invalid("uploadFile paths must stay inside the workspace"));
        }
        let full = rt.workspace_root.join(raw_p);
        if !rt.fs.is_file(&full) {
            return Err(failed(
                RunErrorCode::FileNotFound,
                format!("File not found: {}", full.display()),
            ));
        }
        let canon_root = rt
            .fs
            .canonicalize(&rt.workspace_root)
            .unwrap_or_else(|_| rt.workspace_root.clone());
        let canon_full = rt.fs.canonicalize(&full).unwrap_or_else(|_| full.clone());
        if !canon_full.starts_with(&canon_root) {
            return Err(invalid("uploadFile paths must stay inside the workspace"));
        }
        paths.push(canon_full.to_string_lossy().into_owned());
    }
    if paths.is_empty() {
        return Err(invalid("uploadFile needs at least one file path in value"));
    }
    Ok(paths)
}

async fn switch_tab(cx: &StepCx<'_>, value: &str) -> Result<(), StepError> {
    let to = if value.is_empty() || value == "latest" {
        TabTarget::Latest
    } else if let Some(t) = value.strip_prefix("url:") {
        TabTarget::UrlContains(t.to_owned())
    } else {
        TabTarget::Index(
            value
                .parse()
                .map_err(|_| invalid("switchTab value must be latest, a number or url:<text>"))?,
        )
    };
    loop {
        let c = cx.call_ctx();
        let r = or_deadline(
            raw(cx, &c, cx.driver.switch_tab(&c, to.clone())).await,
            || failed(RunErrorCode::ElementNotFound, "Tab not found"),
        )?;
        match r {
            Ok(()) => return Ok(()),
            Err(DriverError::NotFound) => {
                if cx.remaining().is_zero() {
                    return Err(failed(RunErrorCode::ElementNotFound, "Tab not found"));
                }
                poll_sleep(cx).await?;
                if cx.remaining().is_zero() {
                    return Err(failed(RunErrorCode::ElementNotFound, "Tab not found"));
                }
            }
            Err(e) => return Err(map_driver_error(e)),
        }
    }
}

pub(crate) async fn execute(
    cx: &StepCx<'_>,
    step: &Step,
    rt: &mut RunState,
) -> Result<StepOutcome, StepError> {
    use ActionKind as A;
    let value = step.value.as_deref().unwrap_or_default();
    let d = cx.driver;
    match step.action {
        A::Navigate => {
            if !check_url(value) {
                return Err(invalid(
                    "navigate needs an absolute http, https, file or about URL",
                ));
            }
            let c = cx.call_ctx();
            match raw(cx, &c, d.navigate(&c, value)).await? {
                Ok(()) => Ok(StepOutcome::default()),
                Err(
                    e @ (DriverError::Timeout | DriverError::BrowserGone | DriverError::Cancelled),
                ) => Err(map_driver_error(e)),
                Err(e) => Err(failed(
                    RunErrorCode::NavigationFailed,
                    format!("Navigation failed: {e}"),
                )),
            }
        }
        A::Click => act(cx, rt, step, ACT, &Act::Click(ClickKind::Single))
            .await
            .map(out),
        A::DoubleClick => act(cx, rt, step, ACT, &Act::Click(ClickKind::Double))
            .await
            .map(out),
        A::RightClick => act(cx, rt, step, ACT, &Act::Click(ClickKind::Right))
            .await
            .map(out),
        A::Hover => act(
            cx,
            rt,
            step,
            Actionability {
                visible: true,
                enabled: false,
            },
            &Act::Hover,
        )
        .await
        .map(out),
        A::Type => act(cx, rt, step, ACT, &Act::Type(value.to_owned()))
            .await
            .map(out),
        A::Clear => act(cx, rt, step, ACT, &Act::Clear).await.map(out),
        A::SelectOption => act(cx, rt, step, ACT, &Act::Select(value.to_owned()))
            .await
            .map(out),
        A::Check => act(cx, rt, step, ACT, &Act::Checked(true)).await.map(out),
        A::Uncheck => act(cx, rt, step, ACT, &Act::Checked(false)).await.map(out),
        A::PressKey => {
            let kp = parse_key(value)?;
            let loc = if step.target.as_ref().is_some_and(|t| t.is_set()) {
                // ponytail: pressKey with a target does not focus it, add a focus call when a real test needs it
                act(cx, rt, step, ACT, &Act::None).await?
            } else {
                None
            };
            let c = cx.call_ctx();
            cx.guard(&c, d.press_key(&c, &kp)).await?;
            Ok(out(loc))
        }
        A::ScrollTo => {
            let locators = locators_of(cx, step)?;
            tokio::select! {
                biased;
                r = act(cx, rt, step, REACH, &Act::Scroll) => r.map(out),
                never = reveal(cx, &locators) => match never {},
            }
        }
        A::UploadFile => {
            let paths = upload_paths(rt, value)?;
            // Dropzones keep their file input hidden.
            act(cx, rt, step, REACH, &Act::Upload(paths)).await.map(out)
        }
        A::SwitchFrame => {
            let has_target = step.target.as_ref().is_some_and(|t| t.is_set());
            let (to, loc) = if has_target {
                let locators = locators_of(cx, step)?;
                let (rl, el) = resolve_actionable(cx, &locators, REACH).await?;
                rt.element = Some(el.clone());
                (FrameTarget::Element(el), Some(rl))
            } else if value == "parent" {
                (FrameTarget::Parent, None)
            } else if value.is_empty() || value == "top" {
                (FrameTarget::Top, None)
            } else {
                return Err(invalid(
                    "switchFrame value must be parent or top, or give a target",
                ));
            };
            let c = cx.call_ctx();
            cx.guard(&c, d.switch_frame(&c, to)).await?;
            Ok(out(loc))
        }
        A::SwitchTab => switch_tab(cx, value).await.map(|()| StepOutcome::default()),
        A::HandleDialog => {
            let accept = match value {
                "" | "accept" => true,
                "dismiss" => false,
                _ => return Err(invalid("handleDialog value must be accept or dismiss")),
            };
            let text = step.option_str("text").map(str::to_owned);
            let c = cx.call_ctx();
            // ponytail: dialogs block the page thread, so a reactive handle after the opening step is not possible; revisit with Page.javascriptDialogOpening events if a real flow needs it
            cx.guard(&c, d.arm_dialog(&c, accept, text)).await?;
            Ok(StepOutcome::default())
        }
        A::WaitFor => {
            let kind = step
                .option_str("kind")
                .and_then(WaitKind::from_name)
                .ok_or_else(|| {
                    invalid("Wait for needs options.kind, one of: element, url, networkIdle, time")
                })?;
            let locators = if kind == WaitKind::Element {
                locators_of(cx, step)?
            } else {
                Vec::new()
            };
            let state = step.option_str("state").unwrap_or("visible");
            let mode = step.option_str("match").unwrap_or("equals");
            let quiet = Duration::from_millis(u64::from(step.option_u32("quietMs").unwrap_or(500)));
            wait_for(cx, kind, &locators, value, state, mode, quiet)
                .await
                .map(out)
        }
        A::Assert => {
            if step.option_str("check") == Some("download") {
                let c = cx.call_ctx();
                let dl = or_deadline(
                    cx.guard(&c, cx.driver.wait_download(&c, cx.remaining()))
                        .await,
                    || {
                        failed(
                            RunErrorCode::AssertionFailed,
                            "No download completed before the step timed out",
                        )
                    },
                )?;
                let contains = step
                    .option_str("filenameContains")
                    .or_else(|| (!value.is_empty()).then_some(value));
                if let Some(needle) = contains {
                    if !dl.suggested_name.contains(needle) {
                        return Err(failed(
                            RunErrorCode::AssertionFailed,
                            format!(
                                "Downloaded file '{}' does not contain '{needle}'",
                                dl.suggested_name
                            ),
                        ));
                    }
                }
                if let Some(min_bytes) = step.option_u32("minBytes") {
                    if dl.byte_size < u64::from(min_bytes) {
                        return Err(failed(
                            RunErrorCode::AssertionFailed,
                            format!(
                                "Downloaded file '{}' is {} bytes, expected at least {min_bytes}",
                                dl.suggested_name, dl.byte_size
                            ),
                        ));
                    }
                }
                return Ok(StepOutcome::default());
            }
            let check = step.option_str("check").and_then(AssertCheck::from_name).ok_or_else(|| {
                invalid("Assert needs options.check, one of: exists, notExists, visible, hidden, enabled, disabled, textEquals, textContains, valueEquals, attributeEquals, checked, count, urlEquals, urlMatches, titleEquals, titleContains, noConsoleErrors, screenshotMatches, download")
            })?;
            if check == AssertCheck::ScreenshotMatches {
                let baseline_name = value.trim();
                noj_core::visual::validate_baseline_name(baseline_name)
                    .map_err(|e| invalid(e.to_string()))?;
                let threshold = step.option_f64("threshold").unwrap_or(0.5);
                let actual_b64 = step_screenshot(cx, &rt.masker.secret_values()).await?;
                let actual_bytes = base64::engine::general_purpose::STANDARD
                    .decode(actual_b64.trim())
                    .map_err(|e| {
                        failed(
                            RunErrorCode::Internal,
                            format!("Invalid screenshot PNG: {e}"),
                        )
                    })?;
                let baseline_path = rt
                    .workspace_root
                    .join("baselines")
                    .join(format!("{baseline_name}.png"));
                let baseline_bytes = match rt.fs.read(&baseline_path) {
                    Ok(b) => b,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        rt.visual_diff = Some((
                            VisualDiffSummary {
                                baseline_name: baseline_name.to_owned(),
                                diff_percent: 100.0,
                                threshold_percent: threshold,
                                baseline_png_base64: None,
                                diff_png_base64: None,
                            },
                            actual_b64,
                        ));
                        return Err(failed(
                            RunErrorCode::AssertionFailed,
                            format!(
                                "Baseline '{baseline_name}' not found; accept actual screenshot to create it"
                            ),
                        ));
                    }
                    Err(e) => {
                        return Err(failed(
                            RunErrorCode::Internal,
                            format!("Failed to read baseline '{baseline_name}': {e}"),
                        ));
                    }
                };
                let diff = noj_core::visual::compare_png(&baseline_bytes, &actual_bytes, 4)
                    .map_err(|e| {
                        failed(
                            RunErrorCode::AssertionFailed,
                            format!("Visual diff failed for '{baseline_name}': {e}"),
                        )
                    })?;
                if diff.diff_percent > threshold {
                    let b64 = &base64::engine::general_purpose::STANDARD;
                    rt.visual_diff = Some((
                        VisualDiffSummary {
                            baseline_name: baseline_name.to_owned(),
                            diff_percent: diff.diff_percent,
                            threshold_percent: threshold,
                            baseline_png_base64: Some(b64.encode(&baseline_bytes)),
                            diff_png_base64: Some(b64.encode(&diff.diff_png_bytes)),
                        },
                        actual_b64,
                    ));
                    return Err(failed(
                        RunErrorCode::AssertionFailed,
                        format!(
                            "Screenshot diff {:.2}% exceeds threshold {:.2}% for baseline '{baseline_name}'",
                            diff.diff_percent, threshold
                        ),
                    ));
                }
                return Ok(StepOutcome::default());
            }
            let locators = if check.needs_target() {
                locators_of(cx, step)?
            } else {
                Vec::new()
            };
            assert_check(cx, check, &locators, value, step.option_str("attribute"))
                .await
                .map(out)
        }
        A::StoreValue => {
            let mut chars = value.chars();
            let ok = chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !ok {
                return Err(invalid(
                    "storeValue value must be a variable name like order_id",
                ));
            }
            let locators = locators_of(cx, step)?;
            let (rl, el) = resolve_actionable(cx, &locators, REACH).await?;
            rt.element = Some(el.clone());
            let c = cx.call_ctx();
            let stored = match step.option_str("from").unwrap_or("text") {
                "text" => cx.guard(&c, d.describe(&c, &el)).await?.text,
                "value" => cx
                    .guard(&c, d.describe(&c, &el))
                    .await?
                    .value
                    .ok_or_else(|| invalid("element has no value"))?,
                "attribute" => {
                    let name = step.option_str("attribute").ok_or_else(|| {
                        invalid("storeValue from attribute needs options.attribute")
                    })?;
                    cx.guard(&c, d.attribute(&c, &el, name))
                        .await?
                        .ok_or_else(|| {
                            failed(
                                RunErrorCode::ElementNotFound,
                                format!("Attribute {name} is not set"),
                            )
                        })?
                }
                _ => {
                    return Err(invalid(
                        "storeValue options.from must be text, value or attribute",
                    ))
                }
            };
            rt.vars.insert(value.to_owned(), stored);
            Ok(out(Some(rl)))
        }
        A::Screenshot => Ok(StepOutcome {
            locator: None,
            evidence: Some(capture_screenshot(cx, &rt.masker.secret_values()).await?),
        }),
        A::RunTest => Err(failed(
            RunErrorCode::Internal,
            "runTest is handled by the run loop",
        )),
        A::Pause => Err(failed(
            RunErrorCode::Internal,
            "pause is handled by the run loop",
        )),
        A::Widget => {
            let locs = locators_of(cx, step)?;
            let (rl, el) = resolve_actionable(cx, &locs, REACH).await?;
            crate::widgets::execute_widget(cx, step, &el, rl, rt).await
        }
        A::Script => Err(failed(
            RunErrorCode::UnsupportedAction,
            format!("Action {} is not supported yet", step.action.name()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_driver::fake::FakeDriver;
    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

    struct NoEl;
    impl noj_core::ElementSource for NoEl {
        fn locators(&self, _: &str) -> Option<Vec<Locator>> {
            None
        }
    }
    struct NoFs;
    impl FileSystem for NoFs {
        fn read(&self, _: &Path) -> std::io::Result<Vec<u8>> {
            Err(std::io::ErrorKind::NotFound.into())
        }
        fn create_new_synced(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn rename(&self, _: &Path, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn remove_file(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn read_dir(&self, _: &Path) -> std::io::Result<Vec<noj_core::DirEntryInfo>> {
            Ok(Vec::new())
        }
        fn is_file(&self, _: &Path) -> bool {
            false
        }
        fn is_dir(&self, _: &Path) -> bool {
            false
        }
    }

    #[tokio::test(start_paused = true)]
    async fn download_deadline_is_a_failed_assertion() {
        let d = FakeDriver::new();
        let t = CancellationToken::new();
        let cx = StepCx {
            driver: &d,
            cancel: &t,
            deadline: Instant::now(),
            elements: &NoEl,
            locator_order: &[],
            attempt_console_mark: 0,
            seen: Default::default(),
        };
        let mut rt = RunState {
            vars: BTreeMap::new(),
            fs: Arc::new(NoFs),
            workspace_root: PathBuf::new(),
            masker: Default::default(),
            element: None,
            visual_diff: None,
        };
        let step = Step {
            id: "s1".into(),
            action: ActionKind::Assert,
            target: None,
            value: None,
            options: serde_json::json!({ "check": "download" })
                .as_object()
                .cloned(),
            enabled: true,
            extra: Default::default(),
        };
        let Err(StepError::Failed(e)) = execute(&cx, &step, &mut rt).await else {
            panic!()
        };
        assert_eq!(e.code, RunErrorCode::AssertionFailed);
    }
}
