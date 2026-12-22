//! `BrowserDriver` over CDP: attaches to a running browser, drives its own tab.
//!
//! Layout: one browser-level WebSocket; the driver creates its own page target, attaches with a
//! flattened session and injects the page agent (`crate::agent`) into the isolated world
//! `noj-agent`. A background task consumes protocol events (diagnostics, execution contexts,
//! dialogs, targets, auto-attached frames) and stops when the driver is dropped or closed.

use super::{input, CdpClient, CdpError, CdpEvent, Emulation};
use crate::launch::BrowserProcess;
use crate::port::{
    Actionability, BrowserDriver, CallCtx, Capabilities, ClickKind, Diagnostics, DriverError,
    ElementInfo, ElementRef, FrameTarget, KeyPress, Match, TabTarget,
};
use crate::recorder::RawEvent;
use async_trait::async_trait;
use noj_core::run::{ConsoleEntry, NetworkFailure, NetworkRequestEntry};
use noj_core::testcase::Locator;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant as StdInstant};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const WORLD: &str = "noj-agent";
const CONNECT_BUDGET: Duration = Duration::from_secs(30);
const EVENT_CALL: Duration = Duration::from_secs(5);
const WORLD_POLL: Duration = Duration::from_millis(10);
const IDLE_POLL: Duration = Duration::from_millis(25);
const ARM_RECORDING: &str = "globalThis.__tl.startRecording()";
/// Unique-enough CSS selector of an `<iframe>` element, for recorded `frame_path`.
const FRAME_SELECTOR: &str = r#"function(){
  if (this.id) return '#' + CSS.escape(this.id);
  for (const n of ['data-testid', 'name', 'title', 'src']) {
    const v = this.getAttribute(n);
    const s = v && this.localName + '[' + n + '=' + JSON.stringify(v) + ']';
    if (s && this.getRootNode().querySelectorAll(s).length === 1) return s;
  }
  const path = [];
  for (let e = this; e && e.nodeType === 1; e = e.parentElement) {
    let i = 1;
    for (let p = e.previousElementSibling; p; p = p.previousElementSibling) if (p.localName === e.localName) i++;
    path.unshift(e.localName + ':nth-of-type(' + i + ')');
  }
  return path.join(' > ');
}"#;

/// Connection settings of the CDP driver.
#[derive(Debug, Clone)]
pub struct CdpConfig {
    /// `ws://` URL or `http://host:port` of a loopback browser.
    pub endpoint: String,
    /// Attribute read by the `testid` locator (`data-testid` by default in the workspace).
    pub test_id_attribute: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Remaining time of one driver call.
struct Budget {
    end: Instant,
    cancel: CancellationToken,
}

impl Budget {
    fn of(cx: &CallCtx) -> Self {
        Self {
            end: Instant::now() + cx.deadline,
            cancel: cx.cancel.clone(),
        }
    }
    fn detached(d: Duration) -> Self {
        Self {
            end: Instant::now() + d,
            cancel: CancellationToken::new(),
        }
    }
    fn left(&self) -> Duration {
        self.end.saturating_duration_since(Instant::now())
    }
}

struct Tab {
    target_id: String,
    session: Option<String>,
    url: String,
}

/// One entered frame below the tab's top frame.
#[derive(Clone)]
struct FrameCtx {
    session: String,
    frame_id: String,
    /// Session and remote object of the `<iframe>` element in the parent frame.
    owner_session: String,
    owner_object: String,
}

struct State {
    tabs: Vec<Tab>,
    current: String,
    frames: Vec<FrameCtx>,
}

/// Active recording: events tagged with their frame id (empty: already placed).
struct Recording {
    tx: tokio::sync::mpsc::UnboundedSender<(String, RawEvent)>,
    /// session -> identifier of its arm-on-new-document script.
    scripts: HashMap<String, String>,
}

const DIAG_TEXT_MAX: usize = 2000;
const DIAG_MAX: usize = 500;

/// Caps `s` to `max` chars, appending one `\u{2026}` when cut.
fn cap_text(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}\u{2026}", &s[..i]),
        None => s.to_owned(),
    }
}

/// First `DIAG_MAX` entries; later ones only advance the logical index so marks stay valid.
// ponytail: later diagnostics are dropped and counted, keep a ring buffer if the newest matter more
#[derive(Default)]
struct DiagLog {
    items: Vec<Diag>,
    dropped: u64,
    requests: VecDeque<(u64, NetworkRequestEntry)>,
}

impl DiagLog {
    fn push(&mut self, d: Diag) {
        if self.items.len() < DIAG_MAX {
            self.items.push(d);
        } else {
            self.dropped += 1;
        }
    }

    fn push_request(&mut self, req: NetworkRequestEntry) {
        if self.requests.len() >= DIAG_MAX {
            self.requests.pop_front();
        }
        self.requests.push_back((self.mark(), req));
    }

    fn mark(&self) -> u64 {
        self.items.len() as u64 + self.dropped
    }

    fn since(&self, mark: u64) -> &[Diag] {
        let from = usize::try_from(mark)
            .unwrap_or(usize::MAX)
            .min(self.items.len());
        &self.items[from..]
    }

    fn requests_since(&self, mark: u64) -> Vec<NetworkRequestEntry> {
        self.requests
            .iter()
            .filter(|(seq, _)| *seq >= mark)
            .map(|(_, req)| req.clone())
            .collect()
    }
}

enum Diag {
    Console(ConsoleEntry),
    Net(NetworkFailure),
}

struct InflightReq {
    request_headers: Option<Value>,
    response_headers: Option<Value>,
    url: String,
    method: String,
    resource_type: Option<String>,
    started_at: StdInstant,
    responded: bool,
}

struct NetState {
    meta: HashMap<String, InflightReq>,
    inflight: HashSet<String>,
    last: StdInstant,
}

#[derive(Default)]
struct DownloadState {
    dir: Option<std::path::PathBuf>,
    pending: HashMap<String, String>,
    completed: std::collections::VecDeque<crate::port::DownloadedFile>,
}

struct Inner {
    client: CdpClient,
    source: String,
    state: Mutex<State>,
    diag: Mutex<DiagLog>,
    /// Last bootstrap failure of an auto-attached target; surfaced by the next `navigate`/`switch_frame`.
    bootstrap_error: Mutex<Option<String>>,
    net: Mutex<NetState>,
    /// `(session, frameId)` -> execution context of the agent world.
    worlds: Mutex<HashMap<(String, String), i64>>,
    /// target id of an auto-attached target -> its session.
    children: Mutex<HashMap<String, String>>,
    dialog: Mutex<Option<(bool, Option<String>)>>,
    recording: Mutex<Option<Recording>>,
    /// frame id -> parent frame id.
    parents: Mutex<HashMap<String, String>>,
    /// Serializes manual tab attaches so one tab never gets two sessions.
    attach: tokio::sync::Mutex<()>,
    /// Session the screencast currently runs on.
    screencast: Mutex<Option<String>>,
    video_frames: Mutex<crate::video::VideoFrameBuffer>,
    /// Secrets hidden on every page while the screencast runs.
    video_guard: Mutex<Vec<String>>,
    downloads: Mutex<DownloadState>,
    rate_limit_hits: std::sync::atomic::AtomicU32,
    task: Mutex<Option<JoinHandle<()>>>,
    emulation: Emulation,
    /// Launched mode only: dropping it kills the browser tree.
    process: Mutex<Option<BrowserProcess>>,
}

/// Removes the debugging endpoint (a secret, SEC-9) from an error text.
fn redact(e: CdpError, endpoint: &str) -> CdpError {
    let r = |m: String| m.replace(endpoint, "<endpoint>");
    match e {
        CdpError::Remote { code, message } => CdpError::Remote {
            code,
            message: r(message),
        },
        CdpError::NotLoopback(m) => CdpError::NotLoopback(r(m)),
        CdpError::Io(m) => CdpError::Io(r(m)),
        CdpError::Protocol(m) => CdpError::Protocol(r(m)),
        other => other,
    }
}

pub struct CdpDriver {
    inner: Arc<Inner>,
}

impl Drop for CdpDriver {
    fn drop(&mut self) {
        if let Some(h) = lock(&self.inner.task).take() {
            h.abort();
        }
    }
}

// ---------- pure helpers ----------

pub(crate) fn map_cdp(e: CdpError) -> DriverError {
    match e {
        CdpError::Timeout => DriverError::Timeout,
        CdpError::Cancelled => DriverError::Cancelled,
        CdpError::Closed => DriverError::BrowserGone,
        CdpError::Remote { message, .. } => {
            const GONE: [&str; 6] = [
                "Inspected target navigated or closed",
                "Execution context was destroyed",
                "No node",
                "Cannot find context",
                "Could not find node",
                "Cannot find object",
            ];
            if GONE.iter().any(|g| message.contains(g)) {
                DriverError::Detached
            } else {
                DriverError::Protocol(message)
            }
        }
        other => DriverError::Protocol(other.to_string()),
    }
}

/// Agent source with the test id attribute baked in (the agent reuses a pre-set `config`).
fn agent_source(test_id_attribute: &str) -> String {
    let attr =
        serde_json::to_string(test_id_attribute).unwrap_or_else(|_| "\"data-testid\"".into());
    format!(
        "globalThis.__tl=globalThis.__tl||{{config:{{testIdAttribute:{attr}}}}};\n{}",
        crate::agent::SOURCE
    )
}

fn remote_text(arg: &Value) -> String {
    match arg.get("value") {
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => arg
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    }
}

fn console(level: &str, text: String) -> ConsoleEntry {
    ConsoleEntry {
        level: level.to_owned(),
        text: cap_text(&text, DIAG_TEXT_MAX),
    }
}

/// Console errors from `Runtime.exceptionThrown`, `Log.entryAdded` and `Runtime.consoleAPICalled`.
fn console_entry(method: &str, p: &Value) -> Option<ConsoleEntry> {
    match method {
        "Runtime.exceptionThrown" => {
            let d = p.get("exceptionDetails")?;
            let text = d
                .pointer("/exception/description")
                .and_then(Value::as_str)
                .or_else(|| d.get("text").and_then(Value::as_str))
                .unwrap_or("uncaught exception");
            Some(console("exception", text.to_owned()))
        }
        "Log.entryAdded" => {
            let e = p.get("entry")?;
            if e.get("level")?.as_str()? != "error" {
                return None;
            }
            Some(console(
                "error",
                e.get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ))
        }
        "Runtime.consoleAPICalled" => {
            if p.get("type")?.as_str()? != "error" {
                return None;
            }
            let args = p.get("args").and_then(Value::as_array)?;
            Some(console(
                "error",
                args.iter().map(remote_text).collect::<Vec<_>>().join(" "),
            ))
        }
        _ => None,
    }
}

const REDACTED_HEADERS: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
];

/// CDP header object to a map with credential values removed; `None` when absent or empty.
fn safe_headers(headers: Option<&Value>) -> Option<BTreeMap<String, String>> {
    let out: BTreeMap<String, String> = headers?
        .as_object()?
        .iter()
        .map(|(name, value)| {
            let value = if REDACTED_HEADERS
                .iter()
                .any(|h| name.eq_ignore_ascii_case(h))
            {
                "[REDACTED]".to_owned()
            } else {
                cap_text(value.as_str().unwrap_or(""), DIAG_TEXT_MAX)
            };
            (name.clone(), value)
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Updates request tracking; returns a network failure and/or completed request entry.
fn on_network(
    method: &str,
    p: &Value,
    n: &mut NetState,
) -> (Option<NetworkFailure>, Option<NetworkRequestEntry>) {
    let Some(rid) = p.get("requestId").and_then(Value::as_str) else {
        return (None, None);
    };
    let rid = rid.to_owned();
    match method {
        "Network.requestWillBeSent" => {
            let url = p
                .pointer("/request/url")
                .and_then(Value::as_str)
                .unwrap_or("");
            let rtype = p.get("type").and_then(Value::as_str).unwrap_or("");
            if !url.starts_with("data:") && !url.starts_with("blob:") {
                let req_method = p
                    .pointer("/request/method")
                    .and_then(Value::as_str)
                    .unwrap_or("GET")
                    .to_owned();
                n.meta.insert(
                    rid.clone(),
                    InflightReq {
                        url: cap_text(url, DIAG_TEXT_MAX),
                        method: req_method,
                        resource_type: if rtype.is_empty() {
                            None
                        } else {
                            Some(rtype.to_owned())
                        },
                        started_at: StdInstant::now(),
                        responded: false,
                        request_headers: p.pointer("/request/headers").cloned(),
                        response_headers: None,
                    },
                );
            }
            if !matches!(rtype, "WebSocket" | "EventSource") {
                n.inflight.insert(rid);
                n.last = StdInstant::now();
            }
            (None, None)
        }
        "Network.responseReceived" => {
            let Some(status) = p.pointer("/response/status").and_then(Value::as_f64) else {
                return (None, None);
            };
            let status = status as u32;
            let raw_url = p
                .pointer("/response/url")
                .and_then(Value::as_str)
                .unwrap_or("");
            let (req_method, resource_type, duration_ms, fallback_url) = match n.meta.get_mut(&rid)
            {
                Some(m) => {
                    m.responded = true;
                    (
                        m.method.clone(),
                        m.resource_type.clone(),
                        Some(u32::try_from(m.started_at.elapsed().as_millis()).unwrap_or(u32::MAX)),
                        Some(m.url.clone()),
                    )
                }
                None => (
                    "GET".to_owned(),
                    p.get("type")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    None,
                    None,
                ),
            };
            let effective_url = if !raw_url.is_empty() {
                cap_text(raw_url, DIAG_TEXT_MAX)
            } else {
                fallback_url.unwrap_or_default()
            };
            let is_inline_scheme =
                effective_url.starts_with("data:") || effective_url.starts_with("blob:");
            let (failure, error_text) = if status >= 400 {
                let text = p
                    .pointer("/response/statusText")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let reason = if status == 429 {
                    let retry_after = p
                        .pointer("/response/headers/retry-after")
                        .or_else(|| p.pointer("/response/headers/Retry-After"))
                        .and_then(Value::as_str);
                    match retry_after {
                        Some(ra) if !ra.is_empty() => {
                            format!("HTTP 429 rate limited (Retry-After: {ra})")
                        }
                        _ => "HTTP 429 rate limited".to_owned(),
                    }
                } else if text.is_empty() {
                    format!("HTTP {status}")
                } else {
                    cap_text(text, DIAG_TEXT_MAX)
                };
                (
                    Some(NetworkFailure {
                        url: effective_url.clone(),
                        status: Some(status),
                        reason: reason.clone(),
                        request_headers: safe_headers(
                            p.pointer("/response/requestHeaders").or_else(|| {
                                n.meta.get(&rid).and_then(|m| m.request_headers.as_ref())
                            }),
                        ),
                        response_headers: safe_headers(p.pointer("/response/headers")),
                    }),
                    Some(reason),
                )
            } else {
                // Kept in case the body fails later (`loadingFailed`).
                if let Some(m) = n.meta.get_mut(&rid) {
                    m.response_headers = p.pointer("/response/headers").cloned();
                }
                (None, None)
            };
            let entry = if is_inline_scheme {
                None
            } else {
                Some(NetworkRequestEntry {
                    method: req_method,
                    url: effective_url,
                    resource_type,
                    status: Some(status),
                    duration_ms,
                    error: error_text,
                    failed: status >= 400,
                })
            };
            (failure, entry)
        }
        "Network.loadingFinished" => {
            n.meta.remove(&rid);
            n.inflight.remove(&rid);
            n.last = StdInstant::now();
            (None, None)
        }
        "Network.loadingFailed" => {
            let meta = n.meta.remove(&rid);
            n.inflight.remove(&rid);
            n.last = StdInstant::now();
            if p.get("canceled").and_then(Value::as_bool).unwrap_or(false) {
                return (None, None);
            }
            let url = meta.as_ref().map(|m| m.url.clone()).unwrap_or_default();
            let reason = p
                .get("errorText")
                .and_then(Value::as_str)
                .unwrap_or("failed")
                .to_owned();
            let failure = NetworkFailure {
                url: url.clone(),
                status: None,
                reason: reason.clone(),
                request_headers: safe_headers(
                    meta.as_ref().and_then(|m| m.request_headers.as_ref()),
                ),
                response_headers: safe_headers(
                    meta.as_ref().and_then(|m| m.response_headers.as_ref()),
                ),
            };
            let entry = if url.starts_with("data:") || url.starts_with("blob:") {
                None
            } else {
                Some(NetworkRequestEntry {
                    method: meta
                        .as_ref()
                        .map(|m| m.method.clone())
                        .unwrap_or_else(|| "GET".to_owned()),
                    url,
                    resource_type: meta.as_ref().and_then(|m| m.resource_type.clone()),
                    status: None,
                    duration_ms: meta.map(|m| {
                        u32::try_from(m.started_at.elapsed().as_millis()).unwrap_or(u32::MAX)
                    }),
                    error: Some(reason),
                    failed: true,
                })
            };
            (Some(failure), entry)
        }
        _ => (None, None),
    }
}

/// Adds a popup opened by a tracked tab, or refreshes the URL of a tracked one.
fn track_target(tabs: &mut Vec<Tab>, info: &Value) {
    if info.get("type").and_then(Value::as_str) != Some("page") {
        return;
    }
    let Some(id) = info.get("targetId").and_then(Value::as_str) else {
        return;
    };
    let url = info
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if let Some(t) = tabs.iter_mut().find(|t| t.target_id == id) {
        t.url = url;
        return;
    }
    let opened_by_us = info
        .get("openerId")
        .and_then(Value::as_str)
        .is_some_and(|o| tabs.iter().any(|t| t.target_id == o));
    if opened_by_us {
        tabs.push(Tab {
            target_id: id.to_owned(),
            session: None,
            url,
        });
    }
}

fn screencast_params() -> Value {
    json!({"format": "jpeg", "quality": 65, "everyNthFrame": 1})
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn num(v: &Value, key: &str) -> Result<f64, DriverError> {
    v.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| DriverError::Protocol(format!("missing {key}")))
}

fn exception_text(r: &Value) -> String {
    r.pointer("/exceptionDetails/exception/description")
        .and_then(Value::as_str)
        .or_else(|| r.pointer("/exceptionDetails/text").and_then(Value::as_str))
        .unwrap_or("script error")
        .to_owned()
}

/// Writes the frame chain and tab of a recorded event.
fn place(ev: &mut RawEvent, tab: usize, path: Vec<Locator>) {
    match ev {
        RawEvent::Click {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::DoubleClick {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::Input {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::PasswordInput {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::Select {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::Check {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::Key {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::UploadFile {
            frame_path,
            tab_index,
            ..
        }
        | RawEvent::InsertAssertion {
            frame_path,
            tab_index,
            ..
        } => {
            *frame_path = path;
            *tab_index = tab;
        }
        RawEvent::Dialog { .. } | RawEvent::TabOpened { .. } => {}
    }
}

// ---------- Inner ----------

impl Inner {
    async fn raw(
        &self,
        b: &Budget,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, CdpError> {
        self.client
            .call(session, method, params, b.left(), &b.cancel)
            .await
    }

    async fn send(
        &self,
        b: &Budget,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, DriverError> {
        self.raw(b, session, method, params).await.map_err(map_cdp)
    }

    /// Sends the calls in order; the first failure aborts.
    async fn raw_all(
        &self,
        b: &Budget,
        session: Option<&str>,
        calls: Vec<(&'static str, Value)>,
    ) -> Result<(), CdpError> {
        for (method, params) in calls {
            self.raw(b, session, method, params).await?;
        }
        Ok(())
    }

    /// Profile emulation of one page session (never an iframe).
    async fn apply_page(&self, b: &Budget, session: &str) -> Result<(), CdpError> {
        self.raw_all(b, Some(session), self.emulation.page_calls())
            .await
    }

    /// Fallback when the load event may have been dropped: poll `document.readyState` in the main world.
    async fn poll_ready_state(&self, b: &Budget, tab: &str) -> Result<(), DriverError> {
        loop {
            let r = self
                .send(
                    b,
                    Some(tab),
                    "Runtime.evaluate",
                    json!({"expression": "document.readyState", "returnByValue": true}),
                )
                .await?;
            if r.pointer("/result/value").and_then(Value::as_str) == Some("complete") {
                return Ok(());
            }
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(50).min(b.left())) => {}
                () = b.cancel.cancelled() => return Err(DriverError::Cancelled),
            }
            if b.left().is_zero() {
                return Err(DriverError::Timeout);
            }
        }
    }

    fn tab_session(&self) -> Result<String, DriverError> {
        let st = lock(&self.state);
        st.tabs
            .iter()
            .find(|t| t.target_id == st.current)
            .and_then(|t| t.session.clone())
            .ok_or_else(|| DriverError::Protocol("no attached tab".into()))
    }

    /// Session and frame id agent calls currently go to.
    fn current_frame(&self) -> Result<(String, String), DriverError> {
        let st = lock(&self.state);
        if let Some(f) = st.frames.last() {
            return Ok((f.session.clone(), f.frame_id.clone()));
        }
        let t = st.tabs.iter().find(|t| t.target_id == st.current);
        let session = t.and_then(|t| t.session.clone());
        session
            .map(|s| (s, st.current.clone()))
            .ok_or_else(|| DriverError::Protocol("no attached tab".into()))
    }

    async fn world(&self, b: &Budget, session: &str, frame: &str) -> Result<i64, DriverError> {
        loop {
            if let Some(id) = lock(&self.worlds).get(&(session.to_owned(), frame.to_owned())) {
                return Ok(*id);
            }
            if b.cancel.is_cancelled() {
                return Err(DriverError::Cancelled);
            }
            let left = b.left();
            if left.is_zero() {
                return Err(DriverError::Timeout);
            }
            tokio::time::sleep(left.min(WORLD_POLL)).await;
        }
    }

    /// Creates the agent world of a frame that has none yet and injects the agent.
    async fn ensure_world(&self, b: &Budget, session: &str, frame: &str) -> Result<(), CdpError> {
        let key = (session.to_owned(), frame.to_owned());
        if lock(&self.worlds).contains_key(&key) {
            return Ok(());
        }
        // The frame may commit its first real document between createIsolatedWorld and the inject
        // (an auto-attached iframe is resumed straight into a navigation): the world then dies with
        // "Cannot find context", so create it again on the new document.
        let mut last = CdpError::Timeout;
        for _ in 0..3 {
            let r = self
                .raw(
                    b,
                    Some(session),
                    "Page.createIsolatedWorld",
                    json!({"frameId": frame, "worldName": WORLD}),
                )
                .await?;
            let id = r
                .get("executionContextId")
                .and_then(Value::as_i64)
                .ok_or_else(|| CdpError::Protocol("no executionContextId".into()))?;
            match self
                .raw(
                    b,
                    Some(session),
                    "Runtime.evaluate",
                    json!({"expression": self.source, "contextId": id, "returnByValue": true}),
                )
                .await
            {
                Ok(_) => {
                    lock(&self.worlds).insert(key, id);
                    return Ok(());
                }
                Err(CdpError::Remote { message, code })
                    if message.contains("Cannot find context") =>
                {
                    last = CdpError::Remote { message, code };
                }
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    /// Enables the domains, installs the agent and (for auto-attached targets) resumes.
    async fn bootstrap(
        &self,
        b: &Budget,
        session: &str,
        frame: &str,
        resume: bool,
    ) -> Result<(), CdpError> {
        let s = Some(session);
        for m in [
            "Page.enable",
            "Runtime.enable",
            "Network.enable",
            "Log.enable",
        ] {
            self.raw(b, s, m, json!({})).await?;
        }
        let _ = self
            .raw(
                b,
                s,
                "Runtime.addBinding",
                json!({
                    "name": crate::recorder::BRIDGE_BINDING_NAME,
                    "executionContextName": WORLD
                }),
            )
            .await;
        self.raw(
            b,
            s,
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": self.source, "worldName": WORLD}),
        )
        .await?;
        // Before the resume below, so a recorded document is armed from its start.
        self.arm_new_documents(b, session).await?;
        self.guard_session(b, session).await?;
        self.raw(
            b,
            s,
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true}),
        )
        .await?;
        // A target paused by waitForDebuggerOnStart never answers createIsolatedWorld: resume first.
        if resume {
            self.raw(b, s, "Runtime.runIfWaitingForDebugger", json!({}))
                .await?;
        }
        self.ensure_world(b, session, frame).await?;
        self.guard_session(b, session).await?;
        if lock(&self.recording).is_some() {
            self.arm_session(b, session).await?;
        }
        Ok(())
    }

    /// Hides the video-guard secrets in the current and all later documents of `session`.
    // ponytail: the new-document scripts live until the browser closes, one per secret change.
    async fn guard_session(&self, b: &Budget, session: &str) -> Result<(), CdpError> {
        let values = lock(&self.video_guard).clone();
        if values.is_empty() {
            return Ok(());
        }
        let source = format!("globalThis.__tl.guardValues({})", json!(values));
        self.raw(
            b,
            Some(session),
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": source, "worldName": WORLD}),
        )
        .await?;
        let contexts: Vec<i64> = lock(&self.worlds)
            .iter()
            .filter(|(k, _)| k.0 == session)
            .map(|(_, v)| *v)
            .collect();
        for ctx in contexts {
            let r = self
                .raw(
                    b,
                    Some(session),
                    "Runtime.evaluate",
                    json!({"expression": source, "contextId": ctx}),
                )
                .await;
            match r {
                Ok(r) if r.get("exceptionDetails").is_some() => {
                    return Err(CdpError::Protocol(exception_text(&r)));
                }
                // The document was replaced meanwhile; its successor runs the script above.
                Err(CdpError::Remote { message, .. })
                    if message.contains("Cannot find context") => {}
                r => {
                    r?;
                }
            }
        }
        Ok(())
    }

    /// While recording, arms every later document of `session`.
    async fn arm_new_documents(&self, b: &Budget, session: &str) -> Result<(), CdpError> {
        let needed = lock(&self.recording)
            .as_ref()
            .is_some_and(|r| !r.scripts.contains_key(session));
        if !needed {
            return Ok(());
        }
        let r = self
            .raw(
                b,
                Some(session),
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": ARM_RECORDING, "worldName": WORLD}),
            )
            .await?;
        let id = str_of(&r, "identifier").unwrap_or("").to_owned();
        if let Some(rec) = lock(&self.recording).as_mut() {
            rec.scripts.insert(session.to_owned(), id);
        }
        Ok(())
    }

    /// Arms the current and all later documents of every frame of `session`.
    async fn arm_session(&self, b: &Budget, session: &str) -> Result<(), CdpError> {
        self.arm_new_documents(b, session).await?;
        let tree = self
            .raw(b, Some(session), "Page.getFrameTree", json!({}))
            .await?;
        let mut stack = vec![&tree["frameTree"]];
        let mut root = true;
        while let Some(node) = stack.pop() {
            stack.extend(node["childFrames"].as_array().into_iter().flatten());
            let Some(id) = str_of(&node["frame"], "id") else {
                continue;
            };
            if let Some(parent) = str_of(&node["frame"], "parentId") {
                lock(&self.parents).insert(id.to_owned(), parent.to_owned());
            }
            let armed = self.arm_frame(b, session, id).await;
            // A child frame may vanish or navigate meanwhile; only the root must succeed.
            if std::mem::take(&mut root) {
                armed?;
            }
        }
        Ok(())
    }

    async fn arm_frame(&self, b: &Budget, session: &str, frame: &str) -> Result<(), CdpError> {
        self.ensure_world(b, session, frame).await?;
        let key = (session.to_owned(), frame.to_owned());
        let ctx = lock(&self.worlds).get(&key).copied();
        if let Some(ctx) = ctx {
            self.raw(
                b,
                Some(session),
                "Runtime.evaluate",
                json!({"expression": ARM_RECORDING, "contextId": ctx}),
            )
            .await?;
        }
        Ok(())
    }

    /// Session of a tracked tab, attaching and bootstrapping it on first use.
    async fn attach_tab(&self, b: &Budget, target: &str) -> Result<String, DriverError> {
        let _one = self.attach.lock().await;
        let known = lock(&self.state)
            .tabs
            .iter()
            .find(|t| t.target_id == target)
            .and_then(|t| t.session.clone());
        let session = match known.or_else(|| lock(&self.children).get(target).cloned()) {
            Some(s) => s,
            None => {
                let r = self
                    .send(
                        b,
                        None,
                        "Target.attachToTarget",
                        json!({"targetId": target, "flatten": true}),
                    )
                    .await?;
                let s = str_of(&r, "sessionId")
                    .ok_or_else(|| DriverError::Protocol("no sessionId".into()))?
                    .to_owned();
                self.bootstrap(b, &s, target, false)
                    .await
                    .map_err(map_cdp)?;
                self.apply_page(b, &s).await.map_err(map_cdp)?;
                s
            }
        };
        if let Some(t) = lock(&self.state)
            .tabs
            .iter_mut()
            .find(|t| t.target_id == target)
        {
            t.session = Some(session.clone());
        }
        Ok(session)
    }

    /// Tab index and iframe locators (outermost first) of a frame.
    async fn locate(&self, b: &Budget, frame: &str) -> (usize, Vec<Locator>) {
        let mut chain = vec![frame.to_owned()];
        {
            let parents = lock(&self.parents);
            while let Some(p) = chain.last().and_then(|f| parents.get(f)) {
                chain.push(p.clone());
            }
        }
        let tab = {
            let st = lock(&self.state);
            let root = chain.last().map_or("", String::as_str);
            st.tabs
                .iter()
                .position(|t| t.target_id == root)
                .unwrap_or(0)
        };
        let mut path = Vec::new();
        for pair in chain.windows(2).rev() {
            match self.frame_locator(b, &pair[0], &pair[1]).await {
                Some(l) => path.push(l),
                None => break,
            }
        }
        (tab, path)
    }

    async fn frame_locator(&self, b: &Budget, child: &str, parent: &str) -> Option<Locator> {
        let (session, ctx) = lock(&self.worlds)
            .iter()
            .find(|(k, _)| k.1 == parent)
            .map(|(k, v)| (k.0.clone(), *v))?;
        let s = Some(session.as_str());
        let owner = self
            .raw(b, s, "DOM.getFrameOwner", json!({"frameId": child}))
            .await
            .ok()?;
        let node = self
            .raw(
                b,
                s,
                "DOM.resolveNode",
                json!({"backendNodeId": owner["backendNodeId"], "executionContextId": ctx}),
            )
            .await
            .ok()?;
        let r = self
            .raw(
                b,
                s,
                "Runtime.callFunctionOn",
                json!({
                    "functionDeclaration": FRAME_SELECTOR,
                    "objectId": node["object"]["objectId"],
                    "returnByValue": true,
                }),
            )
            .await
            .ok()?;
        let css = r.pointer("/result/value")?.as_str()?;
        serde_json::from_value(json!({"kind": "css", "value": css})).ok()
    }

    /// Calls `globalThis.__tl.<func>(...args)` in the agent world of the current frame.
    async fn agent(&self, b: &Budget, func: &str, args: Vec<Value>) -> Result<Value, DriverError> {
        let (session, frame) = self.current_frame()?;
        let arguments: Vec<Value> = args.into_iter().map(|v| json!({"value": v})).collect();
        let mut stale_retry = true;
        let mut inject_retry = true;
        let r = loop {
            let ctx = self.world(b, &session, &frame).await?;
            let r = self
                .raw(
                    b,
                    Some(&session),
                    "Runtime.callFunctionOn",
                    json!({
                        "functionDeclaration": format!("function(...a){{return globalThis.__tl.{func}(...a);}}"),
                        "executionContextId": ctx,
                        "arguments": arguments,
                        "awaitPromise": true,
                        "returnByValue": true,
                    }),
                )
                .await;
            // The world is cached from its "created" event, which can arrive before the agent
            // was injected into it (a tab that has just opened): inject, then call once more.
            if inject_retry
                && r.as_ref().is_ok_and(|r| {
                    r.get("exceptionDetails").is_some()
                        && exception_text(r).contains(&format!("reading '{func}'"))
                })
            {
                inject_retry = false;
                self.raw(
                    b,
                    Some(&session),
                    "Runtime.evaluate",
                    json!({"expression": self.source, "contextId": ctx}),
                )
                .await
                .map_err(map_cdp)?;
                continue;
            }
            match r {
                // A navigation replaced the document but the destroyed-context event has not been
                // processed yet: drop the cached world and wait for the new one (once).
                Err(CdpError::Remote { ref message, .. })
                    if stale_retry && message.contains("Cannot find context") =>
                {
                    stale_retry = false;
                    lock(&self.worlds).retain(|k, v| k.0 != session || *v != ctx);
                }
                other => break other.map_err(map_cdp)?,
            }
        };
        if r.get("exceptionDetails").is_some() {
            return Err(DriverError::Protocol(exception_text(&r)));
        }
        let v = r.pointer("/result/value").cloned().unwrap_or(Value::Null);
        if str_of(&v, "error") == Some("detached") {
            return Err(DriverError::Detached);
        }
        Ok(v)
    }

    /// Agent call whose `{error}` replies are protocol failures.
    async fn agent_ok(
        &self,
        b: &Budget,
        func: &str,
        args: Vec<Value>,
    ) -> Result<Value, DriverError> {
        let v = self.agent(b, func, args).await?;
        match str_of(&v, "error") {
            Some(e) => Err(DriverError::Protocol(e.to_owned())),
            None => Ok(v),
        }
    }

    /// Remote object of an element id: the agent's `focus` is run with `focus` intercepted
    /// (works for hidden inputs and iframes, which the agent cannot hand out otherwise).
    async fn element_object(&self, b: &Budget, id: &str) -> Result<String, DriverError> {
        let (session, frame) = self.current_frame()?;
        let ctx = self.world(b, &session, &frame).await?;
        let id_json =
            serde_json::to_string(id).map_err(|e| DriverError::Protocol(e.to_string()))?;
        let expr = format!(
            "(()=>{{let r;const o=HTMLElement.prototype.focus;HTMLElement.prototype.focus=function(){{r=this}};\
             try{{globalThis.__tl.focus({id_json})}}finally{{HTMLElement.prototype.focus=o}}return r}})()"
        );
        let r = self
            .send(
                b,
                Some(&session),
                "Runtime.evaluate",
                json!({"expression": expr, "contextId": ctx, "returnByValue": false}),
            )
            .await?;
        str_of(r.get("result").unwrap_or(&Value::Null), "objectId")
            .map(str::to_owned)
            .ok_or(DriverError::Detached)
    }

    /// Offset of the current frame's viewport inside the tab's top viewport.
    async fn frame_offset(&self, b: &Budget) -> Result<(f64, f64), DriverError> {
        let frames = lock(&self.state).frames.clone();
        let (mut ox, mut oy) = (0.0, 0.0);
        for (n, f) in frames.iter().enumerate() {
            // A box model is relative to its session's viewport already: only the deepest
            // owner of each session counts.
            if frames
                .get(n + 1)
                .is_some_and(|next| next.owner_session == f.owner_session)
            {
                continue;
            }
            let r = self
                .send(
                    b,
                    Some(&f.owner_session),
                    "DOM.getBoxModel",
                    json!({"objectId": f.owner_object}),
                )
                .await?;
            let q = r.pointer("/model/content").and_then(Value::as_array);
            let at = |i: usize| q.and_then(|q| q.get(i)).and_then(Value::as_f64);
            let (Some(x), Some(y)) = (at(0), at(1)) else {
                return Err(DriverError::Protocol("no box model for frame owner".into()));
            };
            ox += x;
            oy += y;
        }
        Ok((ox, oy))
    }

    // ---------- events ----------

    fn on_event(self: &Arc<Self>, ev: CdpEvent) {
        let session = ev.session_id.clone().unwrap_or_default();
        let p = &ev.params;
        match ev.method.as_str() {
            "Runtime.executionContextCreated" => {
                let c = &p["context"];
                if str_of(c, "name") == Some(WORLD) {
                    if let (Some(id), Some(f)) =
                        (c["id"].as_i64(), str_of(&c["auxData"], "frameId"))
                    {
                        lock(&self.worlds).insert((session, f.to_owned()), id);
                    }
                }
            }
            "Runtime.executionContextDestroyed" => {
                if let Some(id) = p["executionContextId"].as_i64() {
                    lock(&self.worlds).retain(|k, v| k.0 != session || *v != id);
                }
            }
            "Runtime.executionContextsCleared" => lock(&self.worlds).retain(|k, _| k.0 != session),
            "Runtime.bindingCalled" => {
                let binding = str_of(p, "name").unwrap_or("");
                let payload = str_of(p, "payload").unwrap_or("");
                let ctx_id = p["executionContextId"].as_i64();
                let frame = ctx_id.and_then(|id| {
                    lock(&self.worlds)
                        .iter()
                        .find(|(k, v)| k.0 == session && **v == id)
                        .map(|(k, _)| k.1.clone())
                });
                if let Some(frame) = frame {
                    if let Some(crate::recorder::BridgeMessage::Record { event }) =
                        crate::recorder::parse_bridge_payload(binding, payload)
                    {
                        if let Some(r) = lock(&self.recording).as_ref() {
                            let _ = r.tx.send((frame, event));
                        }
                    }
                }
            }
            "Page.frameAttached" => {
                if let (Some(f), Some(parent)) = (str_of(p, "frameId"), str_of(p, "parentFrameId"))
                {
                    lock(&self.parents).insert(f.to_owned(), parent.to_owned());
                }
            }
            "Page.frameDetached" => {
                if str_of(p, "reason") == Some("remove") {
                    if let Some(f) = str_of(p, "frameId") {
                        lock(&self.parents).remove(f);
                    }
                }
            }
            "Page.javascriptDialogOpening" => {
                if let Some(r) = lock(&self.recording).as_ref() {
                    let tab_index = lock(&self.state)
                        .tabs
                        .iter()
                        .position(|t| t.session.as_deref() == Some(session.as_str()))
                        .unwrap_or(0);
                    let _ = r.tx.send((
                        String::new(),
                        RawEvent::Dialog {
                            accept: true,
                            prompt_text: None,
                            tab_index,
                        },
                    ));
                }
                let this = Arc::clone(self);
                tokio::spawn(async move { this.answer_dialog(&session).await });
            }
            "Target.targetCreated" | "Target.targetInfoChanged" => {
                let opened = {
                    let mut st = lock(&self.state);
                    let before = st.tabs.len();
                    track_target(&mut st.tabs, &p["targetInfo"]);
                    (st.tabs.len() > before)
                        .then(|| st.tabs.last().map(|t| t.target_id.clone()))
                        .flatten()
                };
                // A popup opened while recording must be attached to be recorded.
                if let Some(target) = opened.filter(|_| lock(&self.recording).is_some()) {
                    let this = Arc::clone(self);
                    tokio::spawn(async move {
                        let b = Budget::detached(EVENT_CALL);
                        if let Err(e) = this.attach_tab(&b, &target).await {
                            *lock(&this.bootstrap_error) =
                                Some(format!("tab bootstrap failed: {e:?}"));
                        }
                    });
                }
            }
            "Target.targetDestroyed" => {
                if let Some(id) = str_of(p, "targetId") {
                    let mut st = lock(&self.state);
                    st.tabs.retain(|t| t.target_id != id);
                    if st.current == id {
                        if let Some(last) = st.tabs.last().map(|t| t.target_id.clone()) {
                            st.current = last;
                        }
                        st.frames.clear();
                    }
                    lock(&self.children).remove(id);
                }
            }
            "Target.detachedFromTarget" => {
                if let Some(s) = str_of(p, "sessionId") {
                    lock(&self.children).retain(|_, v| v != s);
                    lock(&self.worlds).retain(|k, _| k.0 != s);
                }
            }
            "Target.attachedToTarget" => self.on_attached(p),
            "Browser.downloadWillBegin" => {
                if let (Some(guid), Some(name)) =
                    (str_of(p, "guid"), str_of(p, "suggestedFilename"))
                {
                    lock(&self.downloads)
                        .pending
                        .insert(guid.to_owned(), name.to_owned());
                }
            }
            "Browser.downloadProgress" => {
                if str_of(p, "state") == Some("completed") {
                    if let Some(guid) = str_of(p, "guid") {
                        let mut dl = lock(&self.downloads);
                        let suggested = dl.pending.remove(guid).unwrap_or_else(|| guid.to_owned());
                        let path = dl
                            .dir
                            .as_ref()
                            .map(|d| d.join(guid))
                            .unwrap_or_else(|| std::path::PathBuf::from(guid));
                        let byte_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                        dl.completed.push_back(crate::port::DownloadedFile {
                            path,
                            suggested_name: suggested,
                            byte_size,
                        });
                    }
                }
            }
            "Page.screencastFrame" => {
                let current = lock(&self.screencast).as_deref() == Some(session.as_str());
                if let Some(data) = str_of(p, "data").filter(|_| current) {
                    use base64::Engine as _;
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) {
                        lock(&self.video_frames).push(bytes);
                    }
                }
                if let Some(sid) = p["sessionId"].as_i64() {
                    let this = Arc::clone(self);
                    tokio::spawn(async move {
                        let b = Budget::detached(Duration::from_secs(2));
                        let _ = this
                            .raw(
                                &b,
                                Some(&session),
                                "Page.screencastFrameAck",
                                json!({ "sessionId": sid }),
                            )
                            .await;
                    });
                }
            }
            m => {
                if let Some(c) = console_entry(m, p) {
                    lock(&self.diag).push(Diag::Console(c));
                } else if m.starts_with("Network.") {
                    let (f, req) = on_network(m, p, &mut lock(&self.net));
                    if f.is_some() || req.is_some() {
                        let mut d = lock(&self.diag);
                        if let Some(f) = f {
                            if f.status == Some(429) {
                                self.rate_limit_hits
                                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            }
                            d.push(Diag::Net(f));
                        }
                        if let Some(req) = req {
                            d.push_request(req);
                        }
                    }
                }
            }
        }
    }

    fn on_attached(self: &Arc<Self>, p: &Value) {
        let (Some(session), Some(target)) =
            (str_of(p, "sessionId"), str_of(&p["targetInfo"], "targetId"))
        else {
            return;
        };
        let (session, target) = (session.to_owned(), target.to_owned());
        let kind = str_of(&p["targetInfo"], "type").unwrap_or("").to_owned();
        let waiting = p["waitingForDebugger"].as_bool().unwrap_or(false);
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let b = Budget::detached(EVENT_CALL);
            if kind == "iframe" || kind == "page" {
                lock(&this.children).insert(target.clone(), session.clone());
                let booted = match this.bootstrap(&b, &session, &target, waiting).await {
                    Ok(()) if kind == "page" => this.apply_page(&b, &session).await,
                    r => r,
                };
                if let Err(e) = booted {
                    // Never leave the page paused; the error surfaces on the next navigate/switch_frame.
                    if waiting {
                        let _ = this
                            .raw(
                                &b,
                                Some(&session),
                                "Runtime.runIfWaitingForDebugger",
                                json!({}),
                            )
                            .await;
                    }
                    *lock(&this.bootstrap_error) = Some(format!("frame bootstrap failed: {e:?}"));
                }
            } else if waiting {
                let _ = this
                    .raw(
                        &b,
                        Some(&session),
                        "Runtime.runIfWaitingForDebugger",
                        json!({}),
                    )
                    .await;
            }
        });
    }

    /// Answers with the armed policy; an unarmed dialog is dismissed so the page never hangs,
    /// except while recording, where it is accepted to match the recorded step.
    // ponytail: unarmed dialogs are dismissed; add an event-driven reactive handler if a flow needs it
    async fn answer_dialog(&self, session: &str) {
        let recording = lock(&self.recording).is_some();
        let (accept, text) = lock(&self.dialog).take().unwrap_or((recording, None));
        let mut params = json!({"accept": accept});
        if let (Some(t), Some(o)) = (text, params.as_object_mut()) {
            o.insert("promptText".into(), Value::String(t));
        }
        let b = Budget::detached(EVENT_CALL);
        // Best effort: the dialog may have been closed by navigation meanwhile.
        let _ = self
            .raw(&b, Some(session), "Page.handleJavaScriptDialog", params)
            .await;
    }
}

fn spawn_events(
    inner: &Arc<Inner>,
    mut rx: tokio::sync::broadcast::Receiver<CdpEvent>,
) -> JoinHandle<()> {
    let weak = Arc::downgrade(inner);
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => match weak.upgrade() {
                    Some(i) => i.on_event(ev),
                    None => break,
                },
                // ponytail: network idle may not settle after lag; reconnect-free resync arrives with E07
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            }
        }
    })
}

// ---------- CdpDriver ----------

impl CdpDriver {
    /// Resolves the endpoint, connects, creates and bootstraps the driver's own tab.
    pub async fn connect(cfg: CdpConfig) -> Result<Self, CdpError> {
        Self::connect_inner(
            &cfg.endpoint,
            &cfg.test_id_attribute,
            Emulation::none(),
            None,
        )
        .await
    }

    /// Launched mode: takes ownership of the browser process. `close()` (and Drop) kill the whole tree.
    pub async fn connect_launched(
        process: BrowserProcess,
        test_id_attribute: String,
        emulation: Emulation,
    ) -> Result<Self, CdpError> {
        let endpoint = process.endpoint().to_owned();
        // On error `process` is dropped inside, which kills the tree.
        Self::connect_inner(&endpoint, &test_id_attribute, emulation, Some(process))
            .await
            .map_err(|e| redact(e, &endpoint))
    }

    async fn connect_inner(
        endpoint: &str,
        test_id_attribute: &str,
        emulation: Emulation,
        process: Option<BrowserProcess>,
    ) -> Result<Self, CdpError> {
        let ws = super::endpoint::resolve(endpoint).await?;
        let client = CdpClient::connect(&ws).await?;
        let rx = client.subscribe();
        let inner = Arc::new(Inner {
            client,
            source: agent_source(test_id_attribute),
            state: Mutex::new(State {
                tabs: Vec::new(),
                current: String::new(),
                frames: Vec::new(),
            }),
            diag: Mutex::new(DiagLog::default()),
            bootstrap_error: Mutex::new(None),
            net: Mutex::new(NetState {
                meta: HashMap::new(),
                inflight: HashSet::new(),
                last: StdInstant::now(),
            }),
            worlds: Mutex::new(HashMap::new()),
            children: Mutex::new(HashMap::new()),
            dialog: Mutex::new(None),
            recording: Mutex::new(None),
            parents: Mutex::new(HashMap::new()),
            attach: tokio::sync::Mutex::new(()),
            screencast: Mutex::new(None),
            video_guard: Mutex::new(Vec::new()),
            video_frames: Mutex::new(crate::video::VideoFrameBuffer::with_capacity(
                crate::video::MAX_VIDEO_FRAMES,
            )),
            downloads: Mutex::new(DownloadState::default()),
            rate_limit_hits: std::sync::atomic::AtomicU32::new(0),
            task: Mutex::new(None),
            emulation,
            process: Mutex::new(process),
        });
        *lock(&inner.task) = Some(spawn_events(&inner, rx));
        let driver = Self { inner };
        let b = Budget::detached(CONNECT_BUDGET);
        driver
            .inner
            .raw_all(&b, None, driver.inner.emulation.browser_calls())
            .await?;
        driver.open_own_tab().await?;
        Ok(driver)
    }

    async fn open_own_tab(&self) -> Result<(), CdpError> {
        let i = &self.inner;
        let b = Budget::detached(CONNECT_BUDGET);
        i.raw(
            &b,
            None,
            "Target.setDiscoverTargets",
            json!({"discover": true}),
        )
        .await?;
        let r = i
            .raw(
                &b,
                None,
                "Target.createTarget",
                json!({"url": "about:blank"}),
            )
            .await?;
        let target = str_of(&r, "targetId")
            .ok_or_else(|| CdpError::Protocol("no targetId".into()))?
            .to_owned();
        let boot = async {
            let r = i
                .raw(
                    &b,
                    None,
                    "Target.attachToTarget",
                    json!({"targetId": target, "flatten": true}),
                )
                .await?;
            let session = str_of(&r, "sessionId")
                .ok_or_else(|| CdpError::Protocol("no sessionId".into()))?
                .to_owned();
            i.bootstrap(&b, &session, &target, false).await?;
            i.apply_page(&b, &session).await?;
            Ok::<_, CdpError>(session)
        };
        match boot.await {
            Ok(session) => {
                let mut st = lock(&i.state);
                st.tabs.push(Tab {
                    target_id: target.clone(),
                    session: Some(session),
                    url: "about:blank".into(),
                });
                st.current = target;
                Ok(())
            }
            Err(e) => {
                // Do not leave an orphan tab behind a failed connect.
                let _ = i
                    .raw(
                        &Budget::detached(EVENT_CALL),
                        None,
                        "Target.closeTarget",
                        json!({"targetId": target}),
                    )
                    .await;
                Err(e)
            }
        }
    }
}

#[async_trait]
impl BrowserDriver for CdpDriver {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            console_capture: true,
            network_capture: true,
            recording: true,
        }
    }

    fn diagnostics_mark(&self) -> u64 {
        lock(&self.inner.diag).mark()
    }

    async fn diagnostics_since(
        &self,
        _cx: &CallCtx,
        mark: u64,
    ) -> Result<Diagnostics, DriverError> {
        let mut out = Diagnostics::default();
        {
            let d = lock(&self.inner.diag);
            for e in d.since(mark) {
                match e {
                    Diag::Console(c) => out.console_errors.push(c.clone()),
                    Diag::Net(n) => out.network_failures.push(n.clone()),
                }
            }
            out.recent_requests = d.requests_since(mark);
        }
        {
            let n = lock(&self.inner.net);
            for rid in &n.inflight {
                if let Some(meta) = n.meta.get(rid) {
                    if !meta.responded {
                        out.recent_requests.push(NetworkRequestEntry {
                            method: meta.method.clone(),
                            url: meta.url.clone(),
                            resource_type: meta.resource_type.clone(),
                            status: None,
                            duration_ms: Some(
                                u32::try_from(meta.started_at.elapsed().as_millis())
                                    .unwrap_or(u32::MAX),
                            ),
                            error: Some("in-flight at failure".into()),
                            failed: false,
                        });
                    }
                }
            }
        }
        const RECENT_REQUESTS_CAP: usize = 50;
        if out.recent_requests.len() > RECENT_REQUESTS_CAP {
            let drain = out.recent_requests.len() - RECENT_REQUESTS_CAP;
            out.recent_requests.drain(..drain);
        }
        Ok(out)
    }

    async fn navigate(&self, cx: &CallCtx, url: &str) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let tab = i.tab_session()?;
        if let Some(e) = lock(&i.bootstrap_error).take() {
            return Err(DriverError::Protocol(e));
        }
        let mut rx = i.client.subscribe();
        let r = i
            .send(&b, Some(&tab), "Page.navigate", json!({"url": url}))
            .await?;
        if let Some(e) = str_of(&r, "errorText") {
            return Err(DriverError::Protocol(format!("navigation failed: {e}")));
        }
        lock(&i.state).frames.clear();
        if r.get("loaderId").is_none() {
            return Ok(()); // same-document navigation or download: no load event follows
        }
        loop {
            tokio::select! {
                ev = rx.recv() => match ev {
                    Ok(e) if e.method == "Page.loadEventFired" && e.session_id.as_deref() == Some(&tab) => return Ok(()),
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => return i.poll_ready_state(&b, &tab).await,
                    Err(RecvError::Closed) => return Err(DriverError::BrowserGone),
                },
                () = tokio::time::sleep(b.left()) => return Err(DriverError::Timeout),
                () = b.cancel.cancelled() => return Err(DriverError::Cancelled),
            }
        }
    }

    async fn current_url(&self, cx: &CallCtx) -> Result<String, DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let tab = i.tab_session()?;
        let r = i
            .send(&b, Some(&tab), "Page.getNavigationHistory", json!({}))
            .await?;
        let idx = r["currentIndex"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        r.pointer(&format!("/entries/{idx}/url"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| DriverError::Protocol("no navigation entry".into()))
    }

    async fn title(&self, cx: &CallCtx) -> Result<String, DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let tab = i.tab_session()?;
        let r = i
            .send(
                &b,
                Some(&tab),
                "Runtime.evaluate",
                json!({"expression": "document.title", "returnByValue": true}),
            )
            .await?;
        Ok(r.pointer("/result/value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned())
    }

    async fn query(&self, cx: &CallCtx, locator: &Locator) -> Result<Match, DriverError> {
        let b = Budget::of(cx);
        let loc =
            serde_json::to_value(locator).map_err(|e| DriverError::Protocol(e.to_string()))?;
        let v = self.inner.agent(&b, "query", vec![loc]).await?;
        if let Some(e) = str_of(&v, "error") {
            return Err(DriverError::Unsupported(format!("bad locator: {e}")));
        }
        let count = v["count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        Ok(Match {
            count,
            element: str_of(&v, "id").map(|s| ElementRef(s.to_owned())),
        })
    }

    async fn wait_actionable(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        need: Actionability,
    ) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        // The agent answers just before the CDP deadline so the reason can be reported.
        let ms = b
            .left()
            .saturating_sub(Duration::from_millis(250))
            .as_millis() as u64;
        let v = self
            .inner
            .agent_ok(
                &b,
                "waitActionable",
                vec![
                    json!(el.0),
                    json!({"visible": need.visible, "enabled": need.enabled}),
                    json!(ms),
                ],
            )
            .await?;
        if v["ok"].as_bool() == Some(true) {
            Ok(())
        } else {
            Err(DriverError::NotActionable(
                str_of(&v, "reason").unwrap_or("not actionable").to_owned(),
            ))
        }
    }

    async fn click(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        kind: ClickKind,
    ) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let c = i.agent_ok(&b, "center", vec![json!(el.0)]).await?;
        let (x, y) = (num(&c, "x")?, num(&c, "y")?);
        let h = i
            .agent_ok(&b, "hitTest", vec![json!(el.0), json!(x), json!(y)])
            .await?;
        if h["hit"].as_bool() != Some(true) {
            return Err(DriverError::Obscured);
        }
        let (ox, oy) = i.frame_offset(&b).await?;
        let tab = i.tab_session()?;
        for ev in input::click_events(x + ox, y + oy, kind) {
            i.send(&b, Some(&tab), "Input.dispatchMouseEvent", ev)
                .await?;
        }
        Ok(())
    }

    async fn hover(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let c = i.agent_ok(&b, "center", vec![json!(el.0)]).await?;
        let (ox, oy) = i.frame_offset(&b).await?;
        let tab = i.tab_session()?;
        i.send(
            &b,
            Some(&tab),
            "Input.dispatchMouseEvent",
            input::move_event(num(&c, "x")? + ox, num(&c, "y")? + oy),
        )
        .await?;
        Ok(())
    }

    async fn type_text(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        text: &str,
    ) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let v = i
            .agent_ok(&b, "focusForType", vec![json!(el.0), json!(text)])
            .await?;
        if v.get("filled").and_then(Value::as_bool) == Some(true) {
            return Ok(());
        }
        let tab = i.tab_session()?;
        i.send(&b, Some(&tab), "Input.insertText", json!({"text": text}))
            .await?;
        Ok(())
    }

    async fn clear(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.inner
            .agent_ok(&Budget::of(cx), "clear", vec![json!(el.0)])
            .await
            .map(|_| ())
    }

    async fn press_key(&self, cx: &CallCtx, key: &KeyPress) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let tab = i.tab_session()?;
        for ev in input::key_events(key)? {
            i.send(&b, Some(&tab), "Input.dispatchKeyEvent", ev).await?;
        }
        Ok(())
    }

    async fn select_option(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        value_or_label: &str,
    ) -> Result<(), DriverError> {
        let v = self
            .inner
            .agent(
                &Budget::of(cx),
                "selectOption",
                vec![json!(el.0), json!(value_or_label)],
            )
            .await?;
        match str_of(&v, "error") {
            None => Ok(()),
            Some("option not found") => Err(DriverError::NotFound),
            Some(e) => Err(DriverError::Unsupported(e.to_owned())),
        }
    }

    async fn set_checked(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        checked: bool,
    ) -> Result<(), DriverError> {
        let v = self
            .inner
            .agent(
                &Budget::of(cx),
                "setChecked",
                vec![json!(el.0), json!(checked)],
            )
            .await?;
        match str_of(&v, "error") {
            None => Ok(()),
            Some(e) => Err(DriverError::Unsupported(e.to_owned())),
        }
    }

    async fn upload(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        paths: &[String],
    ) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let obj = i.element_object(&b, &el.0).await?;
        let (session, _) = i.current_frame()?;
        i.send(
            &b,
            Some(&session),
            "DOM.setFileInputFiles",
            json!({"files": paths, "objectId": obj}),
        )
        .await?;
        Ok(())
    }

    async fn scroll_into_view(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        self.inner
            .agent_ok(&Budget::of(cx), "center", vec![json!(el.0)])
            .await
            .map(|_| ())
    }

    async fn scroll_step(&self, cx: &CallCtx) -> Result<(), DriverError> {
        self.inner
            .agent_ok(&Budget::of(cx), "scrollStep", Vec::new())
            .await
            .map(|_| ())
    }

    async fn describe(&self, cx: &CallCtx, el: &ElementRef) -> Result<ElementInfo, DriverError> {
        let v = self
            .inner
            .agent_ok(&Budget::of(cx), "describe", vec![json!(el.0)])
            .await?;
        Ok(ElementInfo {
            visible: v["visible"].as_bool().unwrap_or(false),
            enabled: v["enabled"].as_bool().unwrap_or(false),
            checked: v["checked"].as_bool(),
            text: str_of(&v, "text").unwrap_or("").to_owned(),
            value: str_of(&v, "value").map(str::to_owned),
        })
    }

    async fn attribute(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        name: &str,
    ) -> Result<Option<String>, DriverError> {
        let v = self
            .inner
            .agent_ok(&Budget::of(cx), "attribute", vec![json!(el.0), json!(name)])
            .await?;
        Ok(str_of(&v, "value").map(str::to_owned))
    }

    async fn dom_snippet(&self, cx: &CallCtx, el: &ElementRef) -> Result<String, DriverError> {
        let v = self
            .inner
            .agent_ok(&Budget::of(cx), "domSnippet", vec![json!(el.0)])
            .await?;
        Ok(str_of(&v, "html").unwrap_or("").to_owned())
    }

    async fn switch_frame(&self, cx: &CallCtx, to: FrameTarget) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        match to {
            FrameTarget::Top => lock(&i.state).frames.clear(),
            FrameTarget::Parent => {
                lock(&i.state).frames.pop();
            }
            FrameTarget::Element(el) => {
                let obj = i.element_object(&b, &el.0).await?;
                let (session, _) = i.current_frame()?;
                let r = i
                    .send(
                        &b,
                        Some(&session),
                        "DOM.describeNode",
                        json!({"objectId": obj}),
                    )
                    .await?;
                let node = &r["node"];
                let name = str_of(node, "nodeName").unwrap_or("");
                if !name.eq_ignore_ascii_case("iframe") && !name.eq_ignore_ascii_case("frame") {
                    return Err(DriverError::Unsupported("not a frame".into()));
                }
                let frame_id = str_of(node, "frameId")
                    .ok_or_else(|| DriverError::Protocol("frame owner without frameId".into()))?
                    .to_owned();
                // ponytail: cross-origin frames rely on Target.setAutoAttach; if it proves unreliable
                // return Unsupported("cross-origin frame") here instead of waiting for the child session.
                let child = lock(&i.children).get(&frame_id).cloned();
                if child.is_some() {
                    if let Some(e) = lock(&i.bootstrap_error).take() {
                        return Err(DriverError::Protocol(e));
                    }
                }
                let frame_session = match child {
                    Some(s) => s,
                    None => {
                        i.ensure_world(&b, &session, &frame_id)
                            .await
                            .map_err(map_cdp)?;
                        session.clone()
                    }
                };
                lock(&i.state).frames.push(FrameCtx {
                    session: frame_session,
                    frame_id,
                    owner_session: session,
                    owner_object: obj,
                });
            }
        }
        Ok(())
    }

    async fn switch_tab(&self, cx: &CallCtx, to: TabTarget) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let target = {
            let st = lock(&i.state);
            let t = match &to {
                TabTarget::Latest => st.tabs.last(),
                TabTarget::Index(n) => st.tabs.get(*n),
                TabTarget::UrlContains(s) => st.tabs.iter().find(|t| t.url.contains(s.as_str())),
            };
            t.map(|t| t.target_id.clone())
                .ok_or(DriverError::NotFound)?
        };
        let session = i.attach_tab(&b, &target).await?;
        i.send(
            &b,
            None,
            "Target.activateTarget",
            json!({"targetId": target}),
        )
        .await?;
        {
            let mut st = lock(&i.state);
            st.current = target;
            st.frames.clear();
        }
        // The video follows the active tab. Best effort: it must not fail the step.
        let old = lock(&i.screencast).clone();
        if let Some(old) = old.filter(|o| *o != session) {
            *lock(&i.screencast) = Some(session.clone());
            let _ = i
                .raw(&b, Some(&old), "Page.stopScreencast", json!({}))
                .await;
            let _ = i
                .raw(
                    &b,
                    Some(&session),
                    "Page.startScreencast",
                    screencast_params(),
                )
                .await;
        }
        Ok(())
    }

    async fn arm_dialog(
        &self,
        _cx: &CallCtx,
        accept: bool,
        prompt_text: Option<String>,
    ) -> Result<(), DriverError> {
        *lock(&self.inner.dialog) = Some((accept, prompt_text));
        Ok(())
    }

    async fn wait_network_idle(&self, cx: &CallCtx, quiet: Duration) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        loop {
            let idle = {
                let n = lock(&self.inner.net);
                n.inflight.is_empty() && n.last.elapsed() >= quiet
            };
            if idle {
                return Ok(());
            }
            if b.cancel.is_cancelled() {
                return Err(DriverError::Cancelled);
            }
            let left = b.left();
            if left.is_zero() {
                return Err(DriverError::Timeout);
            }
            tokio::time::sleep(left.min(IDLE_POLL)).await;
        }
    }

    async fn screenshot_png_base64(&self, cx: &CallCtx) -> Result<String, DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let tab = i.tab_session()?;
        let r = i
            .send(
                &b,
                Some(&tab),
                "Page.captureScreenshot",
                json!({"format": "png"}),
            )
            .await?;
        str_of(&r, "data")
            .map(str::to_owned)
            .ok_or_else(|| DriverError::Protocol("screenshot without data".into()))
    }

    async fn close(&self, cx: &CallCtx) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let process = lock(&i.process).take();
        if let Some(p) = process {
            // Launched: killing the tree closes every tab.
            p.shutdown().await;
            if let Some(h) = lock(&i.task).take() {
                h.abort();
            }
            return Ok(());
        }
        let ids: Vec<String> = lock(&i.state)
            .tabs
            .iter()
            .map(|t| t.target_id.clone())
            .collect();
        for id in ids {
            match i
                .raw(&b, None, "Target.closeTarget", json!({"targetId": id}))
                .await
            {
                Ok(_) => {}
                Err(CdpError::Closed) => break, // browser already gone: nothing left to close
                Err(CdpError::Cancelled) => return Err(DriverError::Cancelled),
                Err(CdpError::Timeout) => return Err(DriverError::Timeout),
                Err(_) => {} // tab already closed by the page
            }
        }
        // Never Browser.close: attach mode leaves the user's browser running.
        if let Some(h) = lock(&i.task).take() {
            h.abort();
        }
        Ok(())
    }

    async fn candidates(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
    ) -> Result<Vec<noj_core::CandidateLocator>, DriverError> {
        let b = Budget::of(cx);
        let v = self
            .inner
            .agent_ok(&b, "candidates", vec![json!(el.0)])
            .await?;
        let arr = v["candidates"]
            .as_array()
            .ok_or_else(|| DriverError::Protocol("candidates without array".into()))?;
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            if let Ok(locator) = serde_json::from_value::<Locator>(item["locator"].clone()) {
                let match_count = item["matchCount"].as_u64().unwrap_or(0) as u32;
                let fragile_reasons = noj_core::fragile_reasons(&locator);
                out.push(noj_core::CandidateLocator {
                    locator,
                    match_count,
                    fragile_reasons,
                });
            }
        }
        Ok(out)
    }

    async fn highlight_locator(
        &self,
        cx: &CallCtx,
        locator: &Locator,
    ) -> Result<crate::port::LocatorTestResult, DriverError> {
        let b = Budget::of(cx);
        let loc =
            serde_json::to_value(locator).map_err(|e| DriverError::Protocol(e.to_string()))?;
        let v = self.inner.agent(&b, "highlight", vec![loc]).await?;
        if let Some(e) = str_of(&v, "error") {
            return Err(DriverError::Unsupported(format!("bad locator: {e}")));
        }
        let count = v["count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let samples = v["samples"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Ok(crate::port::LocatorTestResult { count, samples })
    }

    async fn highlight_element(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        let _ = self
            .inner
            .agent_ok(&b, "highlightElement", vec![json!(el.0)])
            .await?;
        Ok(())
    }

    async fn start_picker(&self, cx: &CallCtx) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        let _ = self.inner.agent_ok(&b, "startPicker", vec![]).await?;
        Ok(())
    }

    async fn stop_picker(&self, cx: &CallCtx) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        let _ = self.inner.agent_ok(&b, "stopPicker", vec![]).await?;
        Ok(())
    }

    async fn start_recording(
        &self,
        cx: &CallCtx,
    ) -> Result<tokio::sync::mpsc::UnboundedReceiver<crate::recorder::RawEvent>, DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (raw_tx, mut raw_rx) = tokio::sync::mpsc::unbounded_channel::<(String, RawEvent)>();
        *lock(&i.recording) = Some(Recording {
            tx: raw_tx,
            scripts: HashMap::new(),
        });
        // One task, so events keep their order while frames are resolved.
        let weak = Arc::downgrade(i);
        tokio::spawn(async move {
            while let Some((frame, mut ev)) = raw_rx.recv().await {
                if !frame.is_empty() {
                    let Some(i) = weak.upgrade() else { break };
                    let (tab, path) = i.locate(&Budget::detached(EVENT_CALL), &frame).await;
                    place(&mut ev, tab, path);
                }
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
        let current = i.tab_session()?;
        if let Err(e) = i.arm_session(&b, &current).await {
            *lock(&i.recording) = None;
            return Err(map_cdp(e));
        }
        // Other tabs and frames are best effort: any of them may be closing.
        let targets: Vec<String> = lock(&i.state)
            .tabs
            .iter()
            .map(|t| t.target_id.clone())
            .collect();
        for target in targets {
            if let Ok(s) = i.attach_tab(&b, &target).await {
                let _ = i.arm_session(&b, &s).await;
            }
        }
        let children: Vec<String> = lock(&i.children).values().cloned().collect();
        for s in children {
            let _ = i.arm_session(&b, &s).await;
        }
        Ok(rx)
    }

    async fn stop_recording(&self, cx: &CallCtx) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        let Some(rec) = lock(&i.recording).take() else {
            return Ok(());
        };
        for (session, id) in &rec.scripts {
            let _ = i
                .raw(
                    &b,
                    Some(session),
                    "Page.removeScriptToEvaluateOnNewDocument",
                    json!({"identifier": id}),
                )
                .await;
        }
        let worlds: Vec<(String, i64)> = lock(&i.worlds)
            .iter()
            .map(|(k, v)| (k.0.clone(), *v))
            .collect();
        for (session, ctx) in worlds {
            let _ = i
                .raw(
                    &b,
                    Some(&session),
                    "Runtime.evaluate",
                    json!({"expression": "globalThis.__tl.stopRecording()", "contextId": ctx}),
                )
                .await;
        }
        Ok(())
    }

    async fn set_value_mask(&self, cx: &CallCtx, values: &[String]) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        // Every frame has its own agent world; a screenshot shows them all.
        let worlds: Vec<(String, i64)> = lock(&i.worlds)
            .iter()
            .map(|(k, v)| (k.0.clone(), *v))
            .collect();
        for (session, ctx) in worlds {
            let r = i
                .send(
                    &b,
                    Some(&session),
                    "Runtime.callFunctionOn",
                    json!({
                        "functionDeclaration": "function(v){return globalThis.__tl.maskValues(v);}",
                        "executionContextId": ctx,
                        "arguments": [{"value": values}],
                        "returnByValue": true,
                    }),
                )
                .await;
            match r {
                Ok(r) if r.get("exceptionDetails").is_some() => {
                    return Err(DriverError::Protocol(exception_text(&r)));
                }
                Ok(_) | Err(DriverError::Detached) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    async fn detect_widget(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
    ) -> Result<Option<crate::recorder::WidgetHint>, DriverError> {
        let b = Budget::of(cx);
        let v = self
            .inner
            .agent_ok(&b, "detectWidget", vec![json!(el.0)])
            .await?;
        if v["hint"].is_null() {
            return Ok(None);
        }
        Ok(serde_json::from_value(v["hint"].clone()).ok())
    }

    async fn widget_op(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        adapter_id: &str,
        op: &str,
        args: Value,
    ) -> Result<Value, DriverError> {
        let b = Budget::of(cx);
        self.inner
            .agent_ok(
                &b,
                "widgetOp",
                vec![json!(el.0), json!(adapter_id), json!(op), args],
            )
            .await
    }

    async fn wait_settled(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        loop {
            let v = self
                .inner
                .agent_ok(&b, "animationsFinished", vec![json!(el.0)])
                .await?;
            if v["settled"].as_bool().unwrap_or(true) {
                return Ok(());
            }
            let left = b.left();
            if left.is_zero() {
                let names: Vec<&str> = v["animations"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
                    .unwrap_or_default();
                let label = if names.is_empty() {
                    "animating".to_owned()
                } else {
                    format!("animating ({})", names.join(", "))
                };
                return Err(DriverError::NotActionable(label));
            }
            tokio::time::sleep(left.min(Duration::from_millis(50))).await;
        }
    }

    async fn set_video_guard(&self, cx: &CallCtx, values: &[String]) -> Result<(), DriverError> {
        let (i, b) = (&self.inner, Budget::of(cx));
        *lock(&i.video_guard) = values.to_vec();
        let mut sessions: Vec<String> = lock(&i.worlds).keys().map(|k| k.0.clone()).collect();
        sessions.sort_unstable();
        sessions.dedup();
        for session in sessions {
            i.guard_session(&b, &session).await.map_err(map_cdp)?;
        }
        Ok(())
    }

    async fn start_screencast(&self, cx: &CallCtx) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        lock(&self.inner.video_frames).clear();
        let sess = self.inner.tab_session()?;
        *lock(&self.inner.screencast) = Some(sess.clone());
        self.inner
            .send(&b, Some(&sess), "Page.startScreencast", screencast_params())
            .await?;
        Ok(())
    }

    async fn stop_screencast(&self, cx: &CallCtx) -> Result<Vec<Vec<u8>>, DriverError> {
        let b = Budget::of(cx);
        lock(&self.inner.video_guard).clear();
        let Some(sess) = lock(&self.inner.screencast).take() else {
            return Ok(Vec::new());
        };
        // Frames are sent only on change: a short run over a still page may have none.
        if lock(&self.inner.video_frames).is_empty() {
            if let Ok(r) = self
                .inner
                .raw(
                    &b,
                    Some(&sess),
                    "Page.captureScreenshot",
                    json!({"format": "jpeg", "quality": 65}),
                )
                .await
            {
                use base64::Engine as _;
                if let Some(Ok(bytes)) =
                    str_of(&r, "data").map(|d| base64::engine::general_purpose::STANDARD.decode(d))
                {
                    lock(&self.inner.video_frames).push(bytes);
                }
            }
        }
        let _ = self
            .inner
            .raw(&b, Some(&sess), "Page.stopScreencast", json!({}))
            .await;
        Ok(lock(&self.inner.video_frames).drain())
    }

    async fn set_download_dir(
        &self,
        cx: &CallCtx,
        dir: &std::path::Path,
    ) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        // Chrome rejects relative download paths.
        let dir = std::path::absolute(dir).map_err(|e| DriverError::Protocol(e.to_string()))?;
        self.inner
            .send(
                &b,
                None,
                "Browser.setDownloadBehavior",
                json!({
                    "behavior": "allowAndName",
                    "downloadPath": dir.to_string_lossy(),
                    "eventsEnabled": true,
                }),
            )
            .await?;
        lock(&self.inner.downloads).dir = Some(dir);
        Ok(())
    }

    async fn wait_download(
        &self,
        cx: &CallCtx,
        timeout: Duration,
    ) -> Result<crate::port::DownloadedFile, DriverError> {
        let deadline = tokio::time::Instant::now() + timeout.min(cx.deadline);
        loop {
            if let Some(f) = lock(&self.inner.downloads).completed.pop_front() {
                return Ok(f);
            }
            if cx.cancel.is_cancelled() {
                return Err(DriverError::Cancelled);
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(DriverError::Timeout);
            }
            tokio::select! {
                () = cx.cancel.cancelled() => return Err(DriverError::Cancelled),
                () = tokio::time::sleep((deadline - now).min(Duration::from_millis(50))) => {}
            }
        }
    }

    async fn export_storage_state(
        &self,
        cx: &CallCtx,
    ) -> Result<crate::port::StorageState, DriverError> {
        let b = Budget::of(cx);
        let sess = self.inner.tab_session()?;
        let cookies_val = self
            .inner
            .raw(&b, Some(&sess), "Network.getAllCookies", json!({}))
            .await
            .map_err(|e| DriverError::Protocol(e.to_string()))?;
        let cookies = cookies_val
            .get("cookies")
            .cloned()
            .unwrap_or_else(|| json!([]));

        let mut origins = std::collections::BTreeMap::new();
        if let Ok(eval) = self
            .inner
            .raw(
                &b,
                Some(&sess),
                "Runtime.evaluate",
                json!({
                    "expression": "JSON.stringify({origin: location.origin, items: Object.assign({}, localStorage)})",
                    "returnByValue": true
                }),
            )
            .await
        {
            if let Some(raw) = eval.pointer("/result/value").and_then(Value::as_str) {
                if let Ok(parsed) = serde_json::from_str::<Value>(raw) {
                    if let (Some(origin), Some(items)) = (
                        parsed["origin"].as_str(),
                        parsed["items"].as_object(),
                    ) {
                        if !origin.is_empty() && origin != "null" && !items.is_empty() {
                            let map = items
                                .iter()
                                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                                .collect();
                            origins.insert(origin.to_owned(), map);
                        }
                    }
                }
            }
        }
        Ok(crate::port::StorageState { cookies, origins })
    }

    async fn import_storage_state(
        &self,
        cx: &CallCtx,
        state: &crate::port::StorageState,
    ) -> Result<(), DriverError> {
        let b = Budget::of(cx);
        let sess = self.inner.tab_session()?;
        if let Some(arr) = state.cookies.as_array() {
            if !arr.is_empty() {
                let _ = self
                    .inner
                    .raw(
                        &b,
                        Some(&sess),
                        "Network.setCookies",
                        json!({ "cookies": arr }),
                    )
                    .await;
            }
        }
        for (origin, items) in &state.origins {
            if items.is_empty() {
                continue;
            }
            if let Ok(payload) = serde_json::to_string(items) {
                let script = format!(
                    "if (location.origin === {}) {{ const m = {}; for (const [k,v] of Object.entries(m)) localStorage.setItem(k, v); }}",
                    serde_json::to_string(origin).unwrap_or_else(|_| "\"\"".into()),
                    payload
                );
                let _ = self
                    .inner
                    .raw(
                        &b,
                        Some(&sess),
                        "Page.addScriptToEvaluateOnNewDocument",
                        json!({ "source": script }),
                    )
                    .await;
            }
        }
        Ok(())
    }

    fn rate_limit_hits(&self) -> u32 {
        self.inner
            .rate_limit_hits
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    async fn dom_snapshot(
        &self,
        cx: &CallCtx,
    ) -> Result<Vec<noj_core::DomNodeSnapshot>, DriverError> {
        const PROBE: &str = r#"(() => {
            const els = Array.from(document.querySelectorAll('button,a,input,select,textarea,[role],[data-testid]')).slice(0, 250);
            const clean = (s) => (s || '').replace(/\s+/g, ' ').trim().slice(0, 120) || null;
            const cssOf = (el) => {
                if (el.id) return '#' + CSS.escape(el.id);
                const tag = el.tagName.toLowerCase();
                const dt = el.getAttribute('data-testid');
                if (dt) return `[data-testid="${dt.replace(/"/g, '\\"')}"]`;
                const cls = Array.from(el.classList || []).slice(0, 2).map(c => '.' + CSS.escape(c)).join('');
                return tag + cls;
            };
            const xpathOf = (el) => {
                if (el.id) return `//*[@id="${el.id.replace(/"/g, '')}"]`;
                return '//' + el.tagName.toLowerCase();
            };
            return els.map((el) => {
                const tag = el.tagName.toLowerCase();
                const implicitRole = tag === 'button' ? 'button' : tag === 'a' ? 'link' : tag === 'textarea' ? 'textbox' : tag === 'select' ? 'combobox' : (tag === 'input' ? (el.type === 'checkbox' ? 'checkbox' : el.type === 'radio' ? 'radio' : 'textbox') : null);
                const role = clean(el.getAttribute('role')) || implicitRole;
                const ariaLabel = clean(el.getAttribute('aria-label'));
                const labelEl = el.id ? document.querySelector(`label[for="${CSS.escape(el.id)}"]`) : el.closest('label');
                const label = ariaLabel || clean(labelEl ? labelEl.textContent : null);
                const text = clean(el.textContent);
                const name = ariaLabel || label || text || clean(el.getAttribute('placeholder')) || clean(el.getAttribute('title'));
                const nearby = el.closest('[data-testid]');
                return {
                    tag,
                    role,
                    name,
                    text,
                    label,
                    placeholder: clean(el.getAttribute('placeholder')),
                    testId: clean(el.getAttribute('data-testid')),
                    nearbyTestId: nearby && nearby !== el ? clean(nearby.getAttribute('data-testid')) : null,
                    css: cssOf(el),
                    xpath: xpathOf(el),
                };
            });
        })()"#;
        let b = Budget::of(cx);
        let sess = self.inner.tab_session()?;
        let resp = self
            .inner
            .raw(
                &b,
                Some(&sess),
                "Runtime.evaluate",
                json!({ "expression": PROBE, "returnByValue": true }),
            )
            .await
            .map_err(map_cdp)?;
        let val = resp
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Array(Vec::new()));
        Ok(serde_json::from_value(val).unwrap_or_default())
    }

    async fn evaluate_js(
        &self,
        cx: &CallCtx,
        expr: &str,
        arg: Option<Value>,
    ) -> Result<Value, DriverError> {
        const MAX_EVAL_BYTES: usize = 64 * 1024;
        let b = Budget::of(cx);
        let sess = self.inner.tab_session()?;
        let arg_json = serde_json::to_string(&arg.unwrap_or(Value::Null))
            .map_err(|e| DriverError::Protocol(format!("serialize page.evaluate arg: {e}")))?;
        let expr_json = serde_json::to_string(expr)
            .map_err(|e| DriverError::Protocol(format!("serialize page.evaluate expr: {e}")))?;
        let wrapped = format!(
            "(async () => {{\
                const __arg = {arg_json};\
                const __src = {expr_json};\
                const __fn = (0, eval)('(' + __src + ')');\
                const __res = typeof __fn === 'function' ? await __fn(__arg) : await __fn;\
                return __res === undefined ? null : __res;\
            }})()"
        );
        let resp = self
            .inner
            .raw(
                &b,
                Some(&sess),
                "Runtime.evaluate",
                json!({
                    "expression": wrapped,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
            )
            .await
            .map_err(map_cdp)?;
        if let Some(desc) = resp
            .pointer("/exceptionDetails/exception/description")
            .or_else(|| resp.pointer("/exceptionDetails/text"))
            .and_then(Value::as_str)
        {
            return Err(DriverError::Protocol(format!(
                "page.evaluate threw: {desc}"
            )));
        }
        let val = resp
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null);
        let bytes = serde_json::to_vec(&val).map(|v| v.len()).unwrap_or(0);
        if bytes > MAX_EVAL_BYTES {
            return Err(DriverError::Protocol(format!(
                "page.evaluate return value exceeded {} byte cap (SEC-52)",
                MAX_EVAL_BYTES
            )));
        }
        Ok(val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_hides_the_endpoint() {
        let e = redact(
            CdpError::Io("connect ws://127.0.0.1:1/x failed".into()),
            "ws://127.0.0.1:1/x",
        );
        assert_eq!(e, CdpError::Io("connect <endpoint> failed".into()));
        assert_eq!(redact(CdpError::Timeout, "x"), CdpError::Timeout);
    }

    fn remote(m: &str) -> CdpError {
        CdpError::Remote {
            code: -32000,
            message: m.into(),
        }
    }

    #[test]
    fn cap_text_truncates_with_ellipsis() {
        assert_eq!(cap_text("abc", 3), "abc");
        assert_eq!(cap_text("abcd", 3), "abc\u{2026}");
        assert_eq!(cap_text("\u{e9}\u{e9}\u{e9}", 2), "\u{e9}\u{e9}\u{2026}");
    }

    #[test]
    fn diag_log_caps_and_keeps_marks_logical() {
        let mut l = DiagLog::default();
        let e = || Diag::Console(console("error", "x".into()));
        for _ in 0..DIAG_MAX {
            l.push(e());
        }
        let mark = l.mark();
        assert_eq!(mark, DIAG_MAX as u64);
        l.push(e());
        l.push(e());
        assert_eq!(l.items.len(), DIAG_MAX);
        assert_eq!(l.mark(), mark + 2);
        assert!(l.since(mark).is_empty());
        assert_eq!(l.since(10).len(), DIAG_MAX - 10);
        assert!(l.since(u64::MAX).is_empty());
    }

    #[test]
    fn cdp_errors_map_to_driver_errors() {
        assert_eq!(map_cdp(CdpError::Timeout), DriverError::Timeout);
        assert_eq!(map_cdp(CdpError::Cancelled), DriverError::Cancelled);
        assert_eq!(map_cdp(CdpError::Closed), DriverError::BrowserGone);
        assert_eq!(
            map_cdp(remote("Cannot find context with specified id")),
            DriverError::Detached
        );
        assert_eq!(
            map_cdp(remote("No node with given id found")),
            DriverError::Detached
        );
        assert_eq!(
            map_cdp(remote("boom")),
            DriverError::Protocol("boom".into())
        );
        assert!(matches!(
            map_cdp(CdpError::Io("x".into())),
            DriverError::Protocol(_)
        ));
    }

    #[test]
    fn navigation_errors_are_detached() {
        for m in [
            "Inspected target navigated or closed",
            "Execution context was destroyed.",
        ] {
            assert_eq!(map_cdp(remote(m)), DriverError::Detached);
        }
    }

    #[test]
    fn recorded_events_get_their_frame_and_tab() {
        let mut ev = RawEvent::Click {
            candidates: Vec::new(),
            frame_path: Vec::new(),
            tab_index: 0,
            widget: None,
        };
        let loc: Locator = serde_json::from_value(json!({"kind": "css", "value": "#f"})).unwrap();
        place(&mut ev, 2, vec![loc.clone()]);
        assert!(matches!(
            ev,
            RawEvent::Click { tab_index: 2, ref frame_path, .. } if frame_path == &[loc]
        ));
    }

    #[test]
    fn agent_source_carries_the_test_id_attribute() {
        let s = agent_source("data-qa\"x");
        assert!(s.starts_with(
            "globalThis.__tl=globalThis.__tl||{config:{testIdAttribute:\"data-qa\\\"x\"}};"
        ));
        assert!(s.contains("testIdAttribute"));
    }

    #[test]
    fn console_events_become_entries() {
        let ex = json!({"exceptionDetails": {"text": "Uncaught", "exception": {"description": "Error: boom"}}});
        assert_eq!(
            console_entry("Runtime.exceptionThrown", &ex).map(|c| c.text),
            Some("Error: boom".into())
        );
        let log = json!({"entry": {"level": "error", "text": "Failed to load"}});
        assert_eq!(
            console_entry("Log.entryAdded", &log).map(|c| c.level),
            Some("error".into())
        );
        let warn = json!({"entry": {"level": "warning", "text": "w"}});
        assert!(console_entry("Log.entryAdded", &warn).is_none());
        let api = json!({"type": "error", "args": [{"type": "string", "value": "boom"}, {"type": "number", "value": 7}]});
        assert_eq!(
            console_entry("Runtime.consoleAPICalled", &api).map(|c| c.text),
            Some("boom 7".into())
        );
        let info = json!({"type": "log", "args": []});
        assert!(console_entry("Runtime.consoleAPICalled", &info).is_none());
    }

    fn net() -> NetState {
        NetState {
            meta: HashMap::new(),
            inflight: HashSet::new(),
            last: StdInstant::now(),
        }
    }

    #[test]
    fn network_events_track_inflight_and_failures() {
        let mut n = net();
        let sent = json!({"requestId": "1", "request": {"url": "http://x/a", "method": "POST"}, "type": "XHR"});
        assert!(on_network("Network.requestWillBeSent", &sent, &mut n)
            .0
            .is_none());
        assert_eq!(n.inflight.len(), 1);
        let resp = json!({"requestId": "1", "response": {"url": "http://x/a", "status": 404, "statusText": ""}});
        let (f, req) = on_network("Network.responseReceived", &resp, &mut n);
        assert_eq!(
            f,
            Some(NetworkFailure {
                url: "http://x/a".into(),
                status: Some(404),
                reason: "HTTP 404".into(),
                request_headers: None,
                response_headers: None,
            })
        );
        let req = req.unwrap();
        assert_eq!(req.method, "POST");
        assert_eq!(req.resource_type.as_deref(), Some("XHR"));
        assert_eq!(req.status, Some(404));
        assert!(req.failed);
        let ok = json!({"requestId": "1", "response": {"url": "u", "status": 200}});
        let (f, req) = on_network("Network.responseReceived", &ok, &mut n);
        assert!(f.is_none());
        assert!(req.is_some_and(|r| !r.failed && r.status == Some(200)));
        on_network(
            "Network.loadingFinished",
            &json!({"requestId": "1"}),
            &mut n,
        );
        assert!(n.inflight.is_empty());

        on_network(
            "Network.requestWillBeSent",
            &json!({"requestId": "2", "request": {"url": "http://x/b"}}),
            &mut n,
        );
        let failed = json!({"requestId": "2", "errorText": "net::ERR_FAILED"});
        let (f, req) = on_network("Network.loadingFailed", &failed, &mut n);
        assert_eq!(
            f.map(|f| (f.url, f.reason)),
            Some(("http://x/b".into(), "net::ERR_FAILED".into()))
        );
        assert!(req.is_some_and(|r| r.failed && r.error.as_deref() == Some("net::ERR_FAILED")));
        on_network(
            "Network.requestWillBeSent",
            &json!({"requestId": "3", "request": {"url": "u"}}),
            &mut n,
        );
        let aborted = json!({"requestId": "3", "errorText": "net::ERR_ABORTED", "canceled": true});
        assert!(on_network("Network.loadingFailed", &aborted, &mut n)
            .0
            .is_none());
        assert!(n.inflight.is_empty());
    }

    #[test]
    fn failed_requests_keep_redacted_headers() {
        let mut n = net();
        let sent = json!({"requestId": "1", "request": {"url": "http://x/a",
            "headers": {"authorization": "Bearer t", "Cookie": "s=1", "Accept": "*/*"}}});
        let resp = json!({"requestId": "1", "response": {"url": "http://x/a", "status": 200,
            "headers": {"Set-Cookie": "s=2", "Server": "n"}}});
        let failed = json!({"requestId": "1", "errorText": "net::ERR_FAILED"});
        on_network("Network.requestWillBeSent", &sent, &mut n);
        assert!(on_network("Network.responseReceived", &resp, &mut n)
            .0
            .is_none());
        let f = on_network("Network.loadingFailed", &failed, &mut n)
            .0
            .unwrap();
        let req = f.request_headers.unwrap();
        assert_eq!(req["authorization"], "[REDACTED]");
        assert_eq!(req["Cookie"], "[REDACTED]");
        assert_eq!(req["Accept"], "*/*");
        let res = f.response_headers.unwrap();
        assert_eq!(res["Set-Cookie"], "[REDACTED]");
        assert_eq!(res["Server"], "n");
    }

    #[test]
    fn tabs_are_tracked_only_when_opened_by_a_known_tab() {
        let mut tabs = vec![Tab {
            target_id: "own".into(),
            session: None,
            url: "about:blank".into(),
        }];
        let page = |id: &str, opener: Option<&str>| json!({"type": "page", "targetId": id, "url": "http://x/", "openerId": opener});
        track_target(&mut tabs, &page("user-tab", None));
        track_target(&mut tabs, &page("stranger", Some("elsewhere")));
        assert_eq!(tabs.len(), 1);
        track_target(&mut tabs, &page("popup", Some("own")));
        track_target(&mut tabs, &page("popup2", Some("popup")));
        assert_eq!(
            tabs.iter()
                .map(|t| t.target_id.as_str())
                .collect::<Vec<_>>(),
            ["own", "popup", "popup2"]
        );
        track_target(
            &mut tabs,
            &json!({"type": "page", "targetId": "popup", "url": "http://x/new"}),
        );
        assert_eq!(tabs[1].url, "http://x/new");
        track_target(
            &mut tabs,
            &json!({"type": "iframe", "targetId": "f", "openerId": "own"}),
        );
        assert_eq!(tabs.len(), 3);
    }
}
