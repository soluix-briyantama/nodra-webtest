//! Scripted in-memory `BrowserDriver` on tokio time (virtual under `start_paused`).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use noj_core::run::{ConsoleEntry, DriverError, NetworkFailure};
use noj_core::testcase::Locator;
use tokio::time::{sleep, Instant};

use crate::port::{
    Actionability, BrowserDriver, CallCtx, Capabilities, ClickKind, Diagnostics, DownloadedFile,
    ElementInfo, ElementRef, FrameTarget, KeyPress, Match, StorageState, TabTarget,
};

#[derive(Debug, Clone, PartialEq)]
pub enum FakeEffect {
    SetUrl(String),
    /// Element id, new text.
    SetText(String, String),
    /// Element id.
    Remove(String),
}

#[derive(Debug, Clone, Default)]
pub struct FakeElement {
    pub id: String,
    pub matches: Vec<Locator>,
    pub appears_at: Duration,
    pub visible_at: Duration,
    pub enabled_at: Duration,
    pub stable_at: Duration,
    pub detach_at: Option<Duration>,
    pub obscured_until: Duration,
    pub animating_until: Duration,
    pub text: String,
    pub value: Option<String>,
    pub attrs: BTreeMap<String, String>,
    pub checked: Option<bool>,
    pub on_click: Vec<FakeEffect>,
}

enum Event {
    Console(ConsoleEntry),
    Network(NetworkFailure),
}

struct Inner {
    elements: Vec<FakeElement>,
    url: String,
    title: String,
    caps: Capabilities,
    timeline: Vec<(Duration, Event)>,
    fails: Vec<(&'static str, DriverError, u32)>,
    hangs: Vec<&'static str>,
    calls: Vec<String>,
    strict_deadline: bool,
    recorder_tx: Option<tokio::sync::mpsc::UnboundedSender<crate::recorder::RawEvent>>,
    storage_state: StorageState,
    imported_storage: Option<StorageState>,
    download: Option<DownloadedFile>,
    rate_limit_hits: u32,
    screenshot_b64: Option<String>,
    dom_snapshot: Vec<noj_core::DomNodeSnapshot>,
    eval_results: std::collections::VecDeque<serde_json::Value>,
}

pub struct FakeDriver {
    start: Instant,
    inner: Mutex<Inner>,
}

impl Default for FakeDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeDriver {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            inner: Mutex::new(Inner {
                elements: Vec::new(),
                url: "about:blank".into(),
                title: String::new(),
                caps: Capabilities {
                    console_capture: true,
                    network_capture: true,
                    recording: true,
                },
                timeline: Vec::new(),
                fails: Vec::new(),
                hangs: Vec::new(),
                calls: Vec::new(),
                strict_deadline: false,
                recorder_tx: None,
                storage_state: StorageState::default(),
                imported_storage: None,
                download: None,
                rate_limit_hits: 0,
                screenshot_b64: None,
                dom_snapshot: Vec::new(),
                eval_results: std::collections::VecDeque::new(),
            }),
        }
    }

    pub fn with_storage_state(self, state: StorageState) -> Self {
        self.st().storage_state = state;
        self
    }

    pub fn imported_storage_state(&self) -> Option<StorageState> {
        self.st().imported_storage.clone()
    }

    pub fn push_eval_result(&self, val: serde_json::Value) {
        self.st().eval_results.push_back(val);
    }

    pub fn with_download(self, file: DownloadedFile) -> Self {
        self.st().download = Some(file);
        self
    }

    pub fn with_rate_limit_hits(self, hits: u32) -> Self {
        self.st().rate_limit_hits = hits;
        self
    }

    pub fn set_screenshot_base64(&self, b64: String) {
        self.st().screenshot_b64 = Some(b64);
    }

    pub fn set_dom_snapshot(&self, nodes: Vec<noj_core::DomNodeSnapshot>) {
        self.st().dom_snapshot = nodes;
    }

    fn st(&self) -> MutexGuard<'_, Inner> {
        // Poisoning only follows a panic in another test thread; the data is still usable.
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    pub fn with_element(self, e: FakeElement) -> Self {
        self.st().elements.push(e);
        self
    }
    pub fn with_url(self, url: &str) -> Self {
        self.st().url = url.into();
        self
    }
    pub fn with_title(self, title: &str) -> Self {
        self.st().title = title.into();
        self
    }
    pub fn with_capabilities(self, caps: Capabilities) -> Self {
        self.st().caps = caps;
        self
    }
    pub fn push_raw_event(&self, ev: crate::recorder::RawEvent) {
        if let Some(tx) = self.st().recorder_tx.as_ref() {
            let _ = tx.send(ev);
        }
    }
    pub fn console_error_at(self, at: Duration, text: &str) -> Self {
        self.push_event(
            at,
            Event::Console(ConsoleEntry {
                level: "error".into(),
                text: text.into(),
            }),
        )
    }
    pub fn network_failure_at(self, at: Duration, f: NetworkFailure) -> Self {
        self.push_event(at, Event::Network(f))
    }
    fn push_event(self, at: Duration, ev: Event) -> Self {
        {
            let mut s = self.st();
            s.timeline.push((at, ev));
            s.timeline.sort_by_key(|(t, _)| *t); // stable: ties keep insertion order
        }
        self
    }
    /// The next `times` calls of method `op` return `err`.
    pub fn fail(self, op: &'static str, err: DriverError, times: u32) -> Self {
        self.st().fails.push((op, err, times));
        self
    }
    /// Method `op` never completes and ignores deadline and cancel.
    pub fn hang(self, op: &'static str) -> Self {
        self.st().hangs.push(op);
        self
    }
    /// Like the CDP adapter: a call with a zero deadline returns `Timeout`.
    pub fn strict_deadline(self) -> Self {
        self.st().strict_deadline = true;
        self
    }

    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }

    /// Log, then hang / scripted failure / cancel check.
    async fn begin(&self, cx: &CallCtx, op: &'static str, detail: &str) -> Result<(), DriverError> {
        let hang = {
            let mut s = self.st();
            s.calls.push(if detail.is_empty() {
                op.into()
            } else {
                format!("{op} {detail}")
            });
            s.hangs.contains(&op)
        };
        if hang {
            std::future::pending::<()>().await;
        }
        {
            let mut s = self.st();
            if let Some(i) = s.fails.iter().position(|(o, _, n)| *o == op && *n > 0) {
                s.fails[i].2 -= 1;
                return Err(s.fails[i].1.clone());
            }
        }
        if cx.cancel.is_cancelled() {
            return Err(DriverError::Cancelled);
        }
        if cx.deadline.is_zero() && self.st().strict_deadline {
            return Err(DriverError::Timeout);
        }
        Ok(())
    }

    /// Sleep `delay`, but give up at the deadline (`Timeout`) or on cancel.
    async fn work(&self, cx: &CallCtx, delay: Duration) -> Result<(), DriverError> {
        let (d, late) = if delay > cx.deadline {
            (cx.deadline, true)
        } else {
            (delay, false)
        };
        tokio::select! {
            () = sleep(d) => if late { Err(DriverError::Timeout) } else { Ok(()) },
            () = cx.cancel.cancelled() => Err(DriverError::Cancelled),
        }
    }

    fn element(&self, el: &ElementRef) -> Result<FakeElement, DriverError> {
        let now = self.elapsed();
        let s = self.st();
        let e = s
            .elements
            .iter()
            .find(|e| e.id == el.0)
            .ok_or(DriverError::NotFound)?;
        if e.detach_at.is_some_and(|d| d <= now) {
            return Err(DriverError::Detached);
        }
        Ok(e.clone())
    }

    fn mutate(&self, id: &str, f: impl FnOnce(&mut FakeElement)) {
        if let Some(e) = self.st().elements.iter_mut().find(|e| e.id == id) {
            f(e);
        }
    }

    /// Common path for ops on an element with no timing of their own.
    async fn on_element(
        &self,
        cx: &CallCtx,
        op: &'static str,
        el: &ElementRef,
    ) -> Result<FakeElement, DriverError> {
        self.begin(cx, op, &el.0).await?;
        self.element(el)
    }
}

#[async_trait]
impl BrowserDriver for FakeDriver {
    fn capabilities(&self) -> Capabilities {
        self.st().caps
    }

    fn diagnostics_mark(&self) -> u64 {
        let now = self.elapsed();
        self.st().timeline.iter().filter(|(t, _)| *t <= now).count() as u64
    }

    async fn diagnostics_since(&self, cx: &CallCtx, mark: u64) -> Result<Diagnostics, DriverError> {
        self.begin(cx, "diagnostics_since", "").await?;
        let now = self.elapsed();
        let s = self.st();
        let mut d = Diagnostics::default();
        let visible = s.timeline.iter().filter(|(t, _)| *t <= now);
        for (_, ev) in visible.skip(usize::try_from(mark).unwrap_or(usize::MAX)) {
            match ev {
                Event::Console(c) => d.console_errors.push(c.clone()),
                Event::Network(n) => d.network_failures.push(n.clone()),
            }
        }
        Ok(d)
    }

    async fn navigate(&self, cx: &CallCtx, url: &str) -> Result<(), DriverError> {
        self.begin(cx, "navigate", url).await?;
        self.st().url = url.into();
        Ok(())
    }

    async fn current_url(&self, cx: &CallCtx) -> Result<String, DriverError> {
        self.begin(cx, "current_url", "").await?;
        Ok(self.st().url.clone())
    }

    async fn title(&self, cx: &CallCtx) -> Result<String, DriverError> {
        self.begin(cx, "title", "").await?;
        Ok(self.st().title.clone())
    }

    async fn query(&self, cx: &CallCtx, locator: &Locator) -> Result<Match, DriverError> {
        self.begin(cx, "query", &locator.kind).await?;
        let now = self.elapsed();
        let s = self.st();
        let mut hits = s.elements.iter().filter(|e| {
            e.appears_at <= now
                && e.detach_at.is_none_or(|d| d > now)
                && e.matches.iter().any(|m| m == locator)
        });
        let first = hits.next().map(|e| ElementRef(e.id.clone()));
        let count = usize::from(first.is_some()) + hits.count();
        Ok(Match {
            count,
            element: first,
        })
    }

    async fn wait_actionable(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        need: Actionability,
    ) -> Result<(), DriverError> {
        let e = self.on_element(cx, "wait_actionable", el).await?;
        let ready = [
            Some(e.appears_at),
            need.visible.then_some(e.visible_at),
            need.enabled.then_some(e.enabled_at),
            Some(e.stable_at),
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or_default();
        let now = self.elapsed();
        if ready <= now {
            return Ok(());
        }
        if ready - now <= cx.deadline {
            return self.work(cx, ready - now).await;
        }
        sleep_or_cancel(cx).await?;
        let t = now + cx.deadline;
        Err(DriverError::NotActionable(
            if e.appears_at > t || (need.visible && e.visible_at > t) {
                "not visible"
            } else if need.enabled && e.enabled_at > t {
                "not enabled"
            } else {
                "moving"
            }
            .into(),
        ))
    }

    async fn click(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        kind: ClickKind,
    ) -> Result<(), DriverError> {
        self.begin(cx, "click", &el.0).await?;
        let e = self.element(el)?;
        let _ = kind;
        if e.obscured_until > self.elapsed() {
            return Err(DriverError::Obscured);
        }
        for fx in e.on_click {
            match fx {
                FakeEffect::SetUrl(u) => self.st().url = u,
                FakeEffect::SetText(id, t) => self.mutate(&id, |x| x.text = t),
                FakeEffect::Remove(id) => self.mutate(&id, |x| x.detach_at = Some(Duration::ZERO)),
            }
        }
        Ok(())
    }

    async fn hover(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.on_element(cx, "hover", el).await.map(drop)
    }

    async fn type_text(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        text: &str,
    ) -> Result<(), DriverError> {
        self.begin(cx, "type_text", &format!("{} {text}", el.0))
            .await?;
        self.element(el)?;
        self.mutate(&el.0, |e| {
            e.value.get_or_insert_with(String::new).push_str(text)
        });
        Ok(())
    }

    async fn clear(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.on_element(cx, "clear", el).await?;
        self.mutate(&el.0, |e| e.value = Some(String::new()));
        Ok(())
    }

    async fn press_key(&self, cx: &CallCtx, key: &KeyPress) -> Result<(), DriverError> {
        self.begin(cx, "press_key", &key.key).await
    }

    async fn select_option(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        value_or_label: &str,
    ) -> Result<(), DriverError> {
        self.begin(cx, "select_option", &format!("{} {value_or_label}", el.0))
            .await?;
        self.element(el)?;
        self.mutate(&el.0, |e| e.value = Some(value_or_label.into()));
        Ok(())
    }

    async fn set_checked(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        checked: bool,
    ) -> Result<(), DriverError> {
        self.begin(cx, "set_checked", &format!("{} {checked}", el.0))
            .await?;
        if self.element(el)?.checked.is_none() {
            return Err(DriverError::Unsupported("not checkable".into()));
        }
        self.mutate(&el.0, |e| e.checked = Some(checked));
        Ok(())
    }

    async fn upload(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        paths: &[String],
    ) -> Result<(), DriverError> {
        self.begin(cx, "upload", &format!("{} {}", el.0, paths.join("|")))
            .await?;
        self.element(el).map(drop)
    }

    async fn scroll_into_view(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.on_element(cx, "scroll_into_view", el).await.map(drop)
    }

    async fn describe(&self, cx: &CallCtx, el: &ElementRef) -> Result<ElementInfo, DriverError> {
        let e = self.on_element(cx, "describe", el).await?;
        let now = self.elapsed();
        Ok(ElementInfo {
            visible: e.visible_at <= now,
            enabled: e.enabled_at <= now,
            checked: e.checked,
            text: e.text,
            value: e.value,
        })
    }

    async fn attribute(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        name: &str,
    ) -> Result<Option<String>, DriverError> {
        self.begin(cx, "attribute", &format!("{} {name}", el.0))
            .await?;
        Ok(self.element(el)?.attrs.get(name).cloned())
    }

    async fn dom_snippet(&self, cx: &CallCtx, el: &ElementRef) -> Result<String, DriverError> {
        let e = self.on_element(cx, "dom_snippet", el).await?;
        Ok(format!("<div id=\"{}\">{}</div>", e.id, e.text)
            .chars()
            .take(2000)
            .collect())
    }

    async fn switch_frame(&self, cx: &CallCtx, to: FrameTarget) -> Result<(), DriverError> {
        self.begin(cx, "switch_frame", &format!("{to:?}")).await
    }

    async fn switch_tab(&self, cx: &CallCtx, to: TabTarget) -> Result<(), DriverError> {
        self.begin(cx, "switch_tab", &format!("{to:?}")).await
    }

    async fn arm_dialog(
        &self,
        cx: &CallCtx,
        accept: bool,
        prompt_text: Option<String>,
    ) -> Result<(), DriverError> {
        self.begin(cx, "arm_dialog", &format!("{accept} {prompt_text:?}"))
            .await
    }

    async fn wait_network_idle(&self, cx: &CallCtx, quiet: Duration) -> Result<(), DriverError> {
        self.begin(cx, "wait_network_idle", "").await?;
        self.work(cx, quiet).await
    }

    async fn screenshot_png_base64(&self, cx: &CallCtx) -> Result<String, DriverError> {
        self.begin(cx, "screenshot", "").await?;
        Ok(self
            .st()
            .screenshot_b64
            .clone()
            .unwrap_or_else(|| "ZmFrZQ==".into()))
    }

    async fn close(&self, cx: &CallCtx) -> Result<(), DriverError> {
        self.begin(cx, "close", "").await
    }

    async fn candidates(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
    ) -> Result<Vec<noj_core::CandidateLocator>, DriverError> {
        self.begin(cx, "candidates", &el.0).await?;
        let s = self.st();
        let found = s
            .elements
            .iter()
            .find(|e| e.id == el.0)
            .ok_or(DriverError::Detached)?;
        let out = found
            .matches
            .iter()
            .map(|loc| {
                let count = s
                    .elements
                    .iter()
                    .filter(|e| e.matches.contains(loc))
                    .count() as u32;
                noj_core::CandidateLocator {
                    locator: loc.clone(),
                    match_count: count,
                    fragile_reasons: noj_core::fragile_reasons(loc),
                }
            })
            .collect();
        Ok(out)
    }

    async fn highlight_locator(
        &self,
        cx: &CallCtx,
        locator: &Locator,
    ) -> Result<crate::port::LocatorTestResult, DriverError> {
        self.begin(cx, "highlight_locator", &locator.kind).await?;
        let s = self.st();
        let hits: Vec<_> = s
            .elements
            .iter()
            .filter(|e| e.matches.contains(locator))
            .collect();
        Ok(crate::port::LocatorTestResult {
            count: hits.len(),
            samples: hits.iter().take(5).map(|e| e.text.clone()).collect(),
        })
    }

    async fn highlight_element(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.begin(cx, "highlight_element", &el.0).await
    }

    async fn start_picker(&self, cx: &CallCtx) -> Result<(), DriverError> {
        self.begin(cx, "start_picker", "").await
    }

    async fn stop_picker(&self, cx: &CallCtx) -> Result<(), DriverError> {
        self.begin(cx, "stop_picker", "").await
    }

    async fn set_video_guard(&self, cx: &CallCtx, values: &[String]) -> Result<(), DriverError> {
        self.begin(cx, "set_video_guard", &values.join(",")).await
    }

    async fn set_value_mask(&self, cx: &CallCtx, values: &[String]) -> Result<(), DriverError> {
        self.begin(cx, "set_value_mask", &values.join(",")).await
    }

    async fn set_download_dir(
        &self,
        cx: &CallCtx,
        dir: &std::path::Path,
    ) -> Result<(), DriverError> {
        self.begin(cx, "set_download_dir", &dir.display().to_string())
            .await
    }

    async fn start_recording(
        &self,
        cx: &CallCtx,
    ) -> Result<tokio::sync::mpsc::UnboundedReceiver<crate::recorder::RawEvent>, DriverError> {
        self.begin(cx, "start_recording", "").await?;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.st().recorder_tx = Some(tx);
        Ok(rx)
    }

    async fn stop_recording(&self, cx: &CallCtx) -> Result<(), DriverError> {
        self.begin(cx, "stop_recording", "").await?;
        self.st().recorder_tx = None;
        Ok(())
    }

    async fn widget_op(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        adapter_id: &str,
        op: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, DriverError> {
        self.begin(cx, "widget_op", &format!("{adapter_id}:{op}"))
            .await?;
        let s = self.st();
        let found = s
            .elements
            .iter()
            .find(|e| e.id == el.0)
            .ok_or(DriverError::Detached)?;
        Ok(serde_json::json!({
            "ok": true,
            "adapter": adapter_id,
            "op": op,
            "value": args.get("date").and_then(|v| v.as_str()).unwrap_or(&found.text),
        }))
    }

    async fn wait_settled(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.begin(cx, "wait_settled", &el.0).await?;
        let until = {
            let s = self.st();
            s.elements
                .iter()
                .find(|e| e.id == el.0)
                .ok_or(DriverError::Detached)?
                .animating_until
        };
        let now = self.elapsed();
        if until > now {
            let need = until - now;
            if need > cx.deadline {
                sleep_or_cancel(cx).await?;
                return Err(DriverError::NotActionable("animating".into()));
            }
            sleep(need).await;
        }
        Ok(())
    }

    async fn wait_download(
        &self,
        cx: &CallCtx,
        _timeout: Duration,
    ) -> Result<DownloadedFile, DriverError> {
        self.begin(cx, "wait_download", "").await?;
        self.st().download.clone().ok_or(DriverError::Timeout)
    }

    async fn export_storage_state(&self, cx: &CallCtx) -> Result<StorageState, DriverError> {
        self.begin(cx, "export_storage_state", "").await?;
        Ok(self.st().storage_state.clone())
    }

    async fn import_storage_state(
        &self,
        cx: &CallCtx,
        state: &StorageState,
    ) -> Result<(), DriverError> {
        self.begin(cx, "import_storage_state", "").await?;
        self.st().imported_storage = Some(state.clone());
        Ok(())
    }

    fn rate_limit_hits(&self) -> u32 {
        self.st().rate_limit_hits
    }

    async fn dom_snapshot(
        &self,
        cx: &CallCtx,
    ) -> Result<Vec<noj_core::DomNodeSnapshot>, DriverError> {
        self.begin(cx, "dom_snapshot", "").await?;
        Ok(self.st().dom_snapshot.clone())
    }

    async fn evaluate_js(
        &self,
        cx: &CallCtx,
        expr: &str,
        arg: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, DriverError> {
        self.begin(cx, "evaluate_js", expr).await?;
        if let Some(v) = self.st().eval_results.pop_front() {
            return Ok(v);
        }
        Ok(arg.unwrap_or_else(|| serde_json::Value::String(expr.to_owned())))
    }
}

async fn sleep_or_cancel(cx: &CallCtx) -> Result<(), DriverError> {
    tokio::select! {
        () = sleep(cx.deadline) => Ok(()),
        () = cx.cancel.cancelled() => Err(DriverError::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    const NEED: Actionability = Actionability {
        visible: true,
        enabled: true,
    };

    fn cx(ms: u64) -> CallCtx {
        CallCtx {
            deadline: Duration::from_millis(ms),
            cancel: CancellationToken::new(),
        }
    }
    fn loc(k: &str) -> Locator {
        Locator {
            kind: k.into(),
            extra: Default::default(),
        }
    }
    fn el(id: &str, k: &str) -> FakeElement {
        FakeElement {
            id: id.into(),
            matches: vec![loc(k)],
            ..Default::default()
        }
    }
    fn r(id: &str) -> ElementRef {
        ElementRef(id.into())
    }

    #[tokio::test(start_paused = true)]
    async fn actionability_waits_for_slowest_condition() {
        let d = FakeDriver::new().with_element(FakeElement {
            appears_at: Duration::from_millis(100),
            visible_at: Duration::from_millis(300),
            enabled_at: Duration::from_millis(500),
            stable_at: Duration::from_millis(200),
            ..el("a", "css")
        });
        let t = Instant::now();
        d.wait_actionable(&cx(1000), &r("a"), NEED).await.unwrap();
        assert_eq!(t.elapsed(), Duration::from_millis(500));
        // enabled not needed: already past everything.
        d.wait_actionable(
            &cx(1000),
            &r("a"),
            Actionability {
                visible: true,
                enabled: false,
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn actionability_times_out_with_reason() {
        let d = FakeDriver::new().with_element(FakeElement {
            enabled_at: Duration::from_secs(9),
            ..el("a", "css")
        });
        let t = Instant::now();
        let e = d
            .wait_actionable(&cx(1000), &r("a"), NEED)
            .await
            .unwrap_err();
        assert_eq!(e, DriverError::NotActionable("not enabled".into()));
        assert_eq!(t.elapsed(), Duration::from_millis(1000));
    }

    #[tokio::test(start_paused = true)]
    async fn fail_consumes_times() {
        let d = FakeDriver::new().fail("title", DriverError::BrowserGone, 2);
        assert_eq!(d.title(&cx(10)).await, Err(DriverError::BrowserGone));
        assert_eq!(d.title(&cx(10)).await, Err(DriverError::BrowserGone));
        assert_eq!(d.title(&cx(10)).await, Ok(String::new()));
    }

    #[tokio::test(start_paused = true)]
    async fn hang_outlives_deadline_and_ignores_cancel() {
        let d = FakeDriver::new().hang("current_url");
        let c = cx(10_000);
        c.cancel.cancel();
        let r = tokio::time::timeout(Duration::from_secs(60), d.current_url(&c)).await;
        assert!(r.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn call_log_keeps_order() {
        let d = FakeDriver::new().with_element(el("el1", "css"));
        d.navigate(&cx(10), "http://x/").await.unwrap();
        d.click(&cx(10), &r("el1"), ClickKind::Single)
            .await
            .unwrap();
        assert_eq!(d.calls(), vec!["navigate http://x/", "click el1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn query_counts_zero_one_two() {
        let d = FakeDriver::new()
            .with_element(el("a", "one"))
            .with_element(el("b", "two"))
            .with_element(el("c", "two"));
        let m0 = d.query(&cx(10), &loc("none")).await.unwrap();
        assert_eq!((m0.count, m0.element), (0, None));
        let m1 = d.query(&cx(10), &loc("one")).await.unwrap();
        assert_eq!((m1.count, m1.element), (1, Some(r("a"))));
        let m2 = d.query(&cx(10), &loc("two")).await.unwrap();
        assert_eq!((m2.count, m2.element), (2, Some(r("b"))));
    }

    #[tokio::test(start_paused = true)]
    async fn late_element_appears_and_detach() {
        let d = FakeDriver::new().with_element(FakeElement {
            appears_at: Duration::from_millis(50),
            detach_at: Some(Duration::from_millis(200)),
            ..el("a", "css")
        });
        assert_eq!(d.query(&cx(10), &loc("css")).await.unwrap().count, 0);
        sleep(Duration::from_millis(60)).await;
        assert_eq!(d.query(&cx(10), &loc("css")).await.unwrap().count, 1);
        sleep(Duration::from_millis(200)).await;
        assert_eq!(d.query(&cx(10), &loc("css")).await.unwrap().count, 0);
        let e = d
            .click(&cx(10), &r("a"), ClickKind::Single)
            .await
            .unwrap_err();
        assert_eq!(e, DriverError::Detached);
    }

    #[tokio::test(start_paused = true)]
    async fn obscured_then_clickable() {
        let d = FakeDriver::new().with_element(FakeElement {
            obscured_until: Duration::from_millis(100),
            ..el("a", "css")
        });
        let e = d
            .click(&cx(10), &r("a"), ClickKind::Single)
            .await
            .unwrap_err();
        assert_eq!(e, DriverError::Obscured);
        sleep(Duration::from_millis(100)).await;
        d.click(&cx(10), &r("a"), ClickKind::Single).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn click_effects_apply() {
        let d = FakeDriver::new()
            .with_element(FakeElement {
                on_click: vec![
                    FakeEffect::SetUrl("http://next/".into()),
                    FakeEffect::SetText("b".into(), "done".into()),
                    FakeEffect::Remove("c".into()),
                ],
                ..el("a", "a")
            })
            .with_element(el("b", "b"))
            .with_element(el("c", "c"));
        d.click(&cx(10), &r("a"), ClickKind::Single).await.unwrap();
        assert_eq!(d.current_url(&cx(10)).await.unwrap(), "http://next/");
        assert_eq!(d.describe(&cx(10), &r("b")).await.unwrap().text, "done");
        assert_eq!(d.query(&cx(10), &loc("c")).await.unwrap().count, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn diagnostics_since_mark_and_cancel() {
        let d = FakeDriver::new()
            .console_error_at(Duration::from_millis(10), "early")
            .console_error_at(Duration::from_millis(100), "boom");
        sleep(Duration::from_millis(50)).await;
        let mark = d.diagnostics_mark();
        sleep(Duration::from_millis(100)).await;
        let got = d.diagnostics_since(&cx(10), mark).await.unwrap();
        assert_eq!(got.console_errors.len(), 1);
        assert_eq!(got.console_errors[0].text, "boom");
        let c = cx(10);
        c.cancel.cancel();
        assert_eq!(d.title(&c).await, Err(DriverError::Cancelled));
    }

    #[tokio::test(start_paused = true)]
    async fn set_checked_requires_checkable() {
        let d = FakeDriver::new()
            .with_element(el("a", "a"))
            .with_element(FakeElement {
                checked: Some(false),
                ..el("b", "b")
            });
        assert_eq!(
            d.set_checked(&cx(10), &r("a"), true).await,
            Err(DriverError::Unsupported("not checkable".into()))
        );
        d.set_checked(&cx(10), &r("b"), true).await.unwrap();
        assert_eq!(
            d.describe(&cx(10), &r("b")).await.unwrap().checked,
            Some(true)
        );
    }
}
