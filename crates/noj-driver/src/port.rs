//! The `BrowserDriver` port (CA-§3.1). One action per call, no polling, every call returns at
//! `cx.deadline` or on `cx.cancel`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use noj_core::locator::CandidateLocator;
use noj_core::run::{ConsoleEntry, NetworkFailure, NetworkRequestEntry};
use noj_core::testcase::Locator;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::recorder::{RawEvent, WidgetHint};

pub use noj_core::run::DriverError;

/// Deadline and cancellation of one driver call.
#[derive(Debug, Clone)]
pub struct CallCtx {
    pub deadline: Duration,
    pub cancel: CancellationToken,
}

impl CallCtx {
    pub fn timeout(deadline: Duration) -> Self {
        Self {
            deadline,
            cancel: CancellationToken::new(),
        }
    }
}

/// Opaque id kept by the page agent; invalid after navigation (`Detached`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ElementRef(pub String);

/// Result of a locator query; `element` is the first match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub count: usize,
    pub element: Option<ElementRef>,
}

/// Attached and stable are always required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actionability {
    pub visible: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickKind {
    Single,
    Double,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementInfo {
    pub visible: bool,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub text: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameTarget {
    Top,
    Parent,
    Element(ElementRef),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabTarget {
    Latest,
    Index(usize),
    UrlContains(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyPress {
    pub key: String,
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub console_capture: bool,
    pub network_capture: bool,
    pub recording: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diagnostics {
    pub console_errors: Vec<ConsoleEntry>,
    pub network_failures: Vec<NetworkFailure>,
    pub recent_requests: Vec<NetworkRequestEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocatorTestResult {
    pub count: usize,
    pub samples: Vec<String>,
}

/// Completed browser file download metadata (E15-S03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedFile {
    pub path: PathBuf,
    pub suggested_name: String,
    pub byte_size: u64,
}

/// In-memory browser auth state (cookies + origin localStorage) for login-once suite setup (E15-S04).
/// `Debug` redacts cookie and storage values so auth tokens never leak into logs.
#[derive(Clone, Default, PartialEq)]
pub struct StorageState {
    pub cookies: serde_json::Value,
    pub origins: BTreeMap<String, BTreeMap<String, String>>,
}

impl fmt::Debug for StorageState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StorageState")
            .field("cookies", &"<redacted>")
            .field("origins_count", &self.origins.len())
            .finish()
    }
}

#[async_trait]
pub trait BrowserDriver: Send + Sync {
    fn capabilities(&self) -> Capabilities;
    /// Sync, cheap: current length of the adapter's event buffer.
    fn diagnostics_mark(&self) -> u64;
    async fn diagnostics_since(&self, cx: &CallCtx, mark: u64) -> Result<Diagnostics, DriverError>;
    /// Returns after the load event.
    async fn navigate(&self, cx: &CallCtx, url: &str) -> Result<(), DriverError>;
    async fn current_url(&self, cx: &CallCtx) -> Result<String, DriverError>;
    async fn title(&self, cx: &CallCtx) -> Result<String, DriverError>;
    async fn query(&self, cx: &CallCtx, locator: &Locator) -> Result<Match, DriverError>;
    /// One in-page awaited call; `Err(NotActionable(reason))` at `cx.deadline`.
    async fn wait_actionable(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        need: Actionability,
    ) -> Result<(), DriverError>;
    /// Scroll into view, content-quad centre, hit-test (`Err(Obscured)`), dispatch.
    async fn click(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        kind: ClickKind,
    ) -> Result<(), DriverError>;
    async fn hover(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError>;
    /// Focus, insert text; never clears.
    async fn type_text(&self, cx: &CallCtx, el: &ElementRef, text: &str)
        -> Result<(), DriverError>;
    async fn clear(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError>;
    /// To the focused element.
    async fn press_key(&self, cx: &CallCtx, key: &KeyPress) -> Result<(), DriverError>;
    async fn select_option(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        value_or_label: &str,
    ) -> Result<(), DriverError>;
    /// `Err(Unsupported("not checkable"))` for other elements.
    async fn set_checked(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        checked: bool,
    ) -> Result<(), DriverError>;
    async fn upload(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        paths: &[String],
    ) -> Result<(), DriverError>;
    async fn scroll_into_view(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError>;
    async fn describe(&self, cx: &CallCtx, el: &ElementRef) -> Result<ElementInfo, DriverError>;
    async fn attribute(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        name: &str,
    ) -> Result<Option<String>, DriverError>;
    /// outerHTML, at most 2000 chars.
    async fn dom_snippet(&self, cx: &CallCtx, el: &ElementRef) -> Result<String, DriverError>;
    async fn switch_frame(&self, cx: &CallCtx, to: FrameTarget) -> Result<(), DriverError>;
    async fn switch_tab(&self, cx: &CallCtx, to: TabTarget) -> Result<(), DriverError>;
    /// Handles the next dialog that opens.
    async fn arm_dialog(
        &self,
        cx: &CallCtx,
        accept: bool,
        prompt_text: Option<String>,
    ) -> Result<(), DriverError>;
    async fn wait_network_idle(&self, cx: &CallCtx, quiet: Duration) -> Result<(), DriverError>;
    async fn screenshot_png_base64(&self, cx: &CallCtx) -> Result<String, DriverError>;
    /// Closes what this driver created; attach mode never closes the browser.
    async fn close(&self, cx: &CallCtx) -> Result<(), DriverError>;

    /// Returns candidate locators with match counts for `el` (E06-S01).
    async fn candidates(
        &self,
        _cx: &CallCtx,
        _el: &ElementRef,
    ) -> Result<Vec<CandidateLocator>, DriverError> {
        Err(DriverError::Unsupported("candidates not supported".into()))
    }

    /// Highlights all matches for `locator` in the page and returns count + safe samples (E06-S05).
    async fn highlight_locator(
        &self,
        _cx: &CallCtx,
        _locator: &Locator,
    ) -> Result<LocatorTestResult, DriverError> {
        Err(DriverError::Unsupported(
            "highlight_locator not supported".into(),
        ))
    }

    /// Highlights a resolved element reference (E06-S06).
    async fn highlight_element(&self, _cx: &CallCtx, _el: &ElementRef) -> Result<(), DriverError> {
        Ok(())
    }

    /// Starts the in-page element picker overlay (E06-S03).
    async fn start_picker(&self, _cx: &CallCtx) -> Result<(), DriverError> {
        Err(DriverError::Unsupported("picker not supported".into()))
    }

    /// Stops the in-page element picker overlay (E06-S03).
    async fn stop_picker(&self, _cx: &CallCtx) -> Result<(), DriverError> {
        Ok(())
    }

    /// Starts injection-based recording and returns a stream of `RawEvent`s (E05-S01).
    async fn start_recording(
        &self,
        _cx: &CallCtx,
    ) -> Result<mpsc::UnboundedReceiver<RawEvent>, DriverError> {
        Err(DriverError::Unsupported("recording not supported".into()))
    }

    /// Stops injection-based recording (E05-S01).
    async fn stop_recording(&self, _cx: &CallCtx) -> Result<(), DriverError> {
        Ok(())
    }

    /// Scrolls every scroll container one step so lazy or virtual lists render more content.
    async fn scroll_step(&self, _cx: &CallCtx) -> Result<(), DriverError> {
        Ok(())
    }

    /// Detects a known widget adapter for `el` (E16-S01).
    async fn detect_widget(
        &self,
        _cx: &CallCtx,
        _el: &ElementRef,
    ) -> Result<Option<WidgetHint>, DriverError> {
        Ok(None)
    }

    /// Executes a widget adapter operation in the page agent (E16-S01..S04).
    async fn widget_op(
        &self,
        _cx: &CallCtx,
        _el: &ElementRef,
        _adapter_id: &str,
        _op: &str,
        _args: serde_json::Value,
    ) -> Result<serde_json::Value, DriverError> {
        Err(DriverError::Unsupported("widget_op not supported".into()))
    }

    /// Waits for finite CSS/Web animations on `el` to settle before acting (E16-S05).
    async fn wait_settled(&self, _cx: &CallCtx, _el: &ElementRef) -> Result<(), DriverError> {
        Ok(())
    }

    /// Keeps `values` (secrets) invisible on every page until the screencast stops.
    async fn set_video_guard(&self, _cx: &CallCtx, _values: &[String]) -> Result<(), DriverError> {
        Ok(())
    }

    /// Hides every element and input showing any of `values` (secrets) before a screenshot;
    /// an empty slice restores them.
    async fn set_value_mask(&self, _cx: &CallCtx, _values: &[String]) -> Result<(), DriverError> {
        Ok(())
    }

    /// Starts capturing screencast JPEG frames in memory (OP-5 = B1).
    async fn start_screencast(&self, _cx: &CallCtx) -> Result<(), DriverError> {
        Ok(())
    }

    /// Stops screencast capture and returns JPEG frames sampled at [`crate::video::VIDEO_FPS`].
    async fn stop_screencast(&self, _cx: &CallCtx) -> Result<Vec<Vec<u8>>, DriverError> {
        Ok(Vec::new())
    }

    /// Configures the browser download directory (E15-S03).
    async fn set_download_dir(&self, _cx: &CallCtx, _dir: &Path) -> Result<(), DriverError> {
        Ok(())
    }

    /// Waits for a download to complete within `timeout` (E15-S03).
    async fn wait_download(
        &self,
        _cx: &CallCtx,
        _timeout: Duration,
    ) -> Result<DownloadedFile, DriverError> {
        Err(DriverError::Unsupported(
            "wait_download not supported".into(),
        ))
    }

    /// Exports cookies and `localStorage` in memory after a login-once setup test (E15-S04).
    async fn export_storage_state(&self, _cx: &CallCtx) -> Result<StorageState, DriverError> {
        Ok(StorageState::default())
    }

    /// Imports cookies and `localStorage` into a worker browser before running suite tests (E15-S04).
    async fn import_storage_state(
        &self,
        _cx: &CallCtx,
        _state: &StorageState,
    ) -> Result<(), DriverError> {
        Ok(())
    }

    /// Count of HTTP 429 rate-limit responses observed during this browser session (E15-S04).
    fn rate_limit_hits(&self) -> u32 {
        0
    }

    /// Captures a bounded snapshot of interactive DOM nodes for local self-healing suggestions (E12).
    async fn dom_snapshot(
        &self,
        _cx: &CallCtx,
    ) -> Result<Vec<noj_core::DomNodeSnapshot>, DriverError> {
        Ok(Vec::new())
    }

    /// Evaluates a JavaScript expression in the active page context for `page.evaluate` (R14.2, SEC-52).
    /// Arguments are serialized JSON data; return value is JSON data capped at 64 KiB.
    async fn evaluate_js(
        &self,
        _cx: &CallCtx,
        _expr: &str,
        _arg: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, DriverError> {
        Err(DriverError::Unsupported(
            "page.evaluate not supported by this browser adapter".into(),
        ))
    }
}
