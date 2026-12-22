//! Run model: results, events, selection and control. Pure data shared with the UI.
use crate::heal::HealCandidate;
use crate::testcase::{ActionKind, Locator};
use serde::{Deserialize, Serialize};

macro_rules! lc_enum {
    ($(#[$m:meta])* $t:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub enum $t { $($v),+ }
    };
}

lc_enum!(StepStatus {
    Passed,
    Failed,
    Errored,
    Skipped,
    Healed
});
lc_enum!(RunStatus {
    Passed,
    Failed,
    Errored,
    Cancelled
});
lc_enum!(PauseReason {
    Requested,
    StepOver,
    Failure,
    ManualStep
});
lc_enum!(RunControl {
    Pause,
    Resume,
    StepOver,
    Stop
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum VideoMode {
    #[default]
    Off,
    OnFailure,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ScreenshotMode {
    #[default]
    OnFailure,
    OnFinish,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RunErrorCode {
    ElementNotFound,
    ElementAmbiguous,
    NotActionable,
    ElementObscured,
    Timeout,
    AssertionFailed,
    UnresolvedVariable,
    InvalidStep,
    UnsupportedAction,
    UnsupportedLocator,
    NavigationFailed,
    FileNotFound,
    TestNotFound,
    CircularCall,
    CallDepthExceeded,
    NotCheckable,
    BrowserTimeout,
    BrowserGone,
    ProtocolError,
    ScriptError,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RunError {
    pub code: RunErrorCode,
    pub message: String,
    pub expected: Option<String>,
    pub actual: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResolvedLocator {
    /// 1-based position in the target's locator list.
    pub rank: u32,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub locator: Locator,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ConsoleEntry {
    pub level: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NetworkFailure {
    pub url: String,
    pub status: Option<u32>,
    pub reason: String,
    /// Credential headers are redacted by the driver before they get here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub request_headers: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub response_headers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NetworkRequestEntry {
    pub method: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub resource_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub status: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub duration_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
    #[serde(default)]
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct VisualDiffSummary {
    pub baseline_name: String,
    pub diff_percent: f64,
    pub threshold_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_png_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_png_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Evidence {
    pub screenshot_png_base64: Option<String>,
    pub url: Option<String>,
    pub dom_snippet: Option<String>,
    pub console_errors: Vec<ConsoleEntry>,
    pub network_failures: Vec<NetworkFailure>,
    /// Evidence the adapter could not provide.
    pub omitted: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_diff: Option<VisualDiffSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub page_title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_requests: Vec<NetworkRequestEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StepResult {
    /// 1-based execution order across the run, called tests included.
    pub seq: u32,
    pub parent_seq: Option<u32>,
    pub test_path: String,
    pub step_id: String,
    pub action: ActionKind,
    pub status: StepStatus,
    pub soft: bool,
    pub locator: Option<ResolvedLocator>,
    pub error: Option<RunError>,
    pub evidence: Option<Evidence>,
    /// ISO-8601 UTC, millisecond precision.
    pub started_at: String,
    pub duration_ms: u32,
    pub attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "unknown"))]
    pub primary_locator: Option<Locator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element_key: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heal_candidates: Vec<HealCandidate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[allow(clippy::large_enum_variant)] // events are built once and moved to the observer; boxing would only add an allocation per step
pub enum RunEvent {
    Started {
        run_id: String,
        test_path: String,
        test_name: String,
        started_at: String,
        total_steps: u32,
    },
    AttemptStarted {
        attempt: u32,
        of: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_row: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data_label: Option<String>,
    },
    StepStarted {
        seq: u32,
        parent_seq: Option<u32>,
        test_path: String,
        step_id: String,
        action: ActionKind,
    },
    StepFinished {
        result: StepResult,
    },
    Paused {
        next_seq: u32,
        reason: PauseReason,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    Resumed,
    TryStepFinished {
        result: StepResult,
    },
    DiagnosticsUpdated {
        url: Option<String>,
        console_errors: Vec<ConsoleEntry>,
        network_failures: Vec<NetworkFailure>,
    },
    ArtifactRecorded {
        artifact_kind: String,
        rel_path: String,
        mime: String,
        byte_size: u64,
    },
    Finished {
        status: RunStatus,
        error: Option<RunError>,
        attempts: u32,
        duration_ms: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RunSelection {
    All,
    From { step_id: String },
    Steps { step_ids: Vec<String> },
}

/// Failure of one browser-driver call, in core terms (not exported to TS).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DriverError {
    #[error("call exceeded its deadline")]
    Timeout,
    #[error("call cancelled")]
    Cancelled,
    #[error("element not found")]
    NotFound,
    #[error("element is no longer attached")]
    Detached,
    #[error("another element covers the target")]
    Obscured,
    #[error("element is {0}")]
    NotActionable(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("the browser closed")]
    BrowserGone,
    #[error("protocol error: {0}")]
    Protocol(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_finished_shape() {
        let e = RunEvent::StepFinished {
            result: StepResult {
                seq: 1,
                parent_seq: None,
                test_path: "a".into(),
                step_id: "s1".into(),
                action: ActionKind::Click,
                status: StepStatus::Failed,
                soft: false,
                locator: None,
                error: Some(RunError {
                    code: RunErrorCode::ElementNotFound,
                    message: "m".into(),
                    expected: None,
                    actual: None,
                }),
                evidence: None,
                started_at: "t".into(),
                duration_ms: 5,
                attempt: 1,
                primary_locator: None,
                element_key: None,
                heal_candidates: Vec::new(),
            },
        };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "stepFinished");
        assert_eq!(v["result"]["stepId"], "s1");
        assert_eq!(v["result"]["durationMs"], 5);
        assert_eq!(v["result"]["status"], "failed");
        assert_eq!(v["result"]["error"]["code"], "ELEMENT_NOT_FOUND");
        assert_eq!(serde_json::from_value::<RunEvent>(v).unwrap(), e);
    }

    #[test]
    fn other_event_selection_control_shapes() {
        let v = serde_json::to_value(RunEvent::Paused {
            next_seq: 3,
            reason: PauseReason::StepOver,
            prompt: None,
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"kind":"paused","nextSeq":3,"reason":"stepOver"})
        );
        assert_eq!(
            serde_json::to_value(RunEvent::Resumed).unwrap(),
            serde_json::json!({"kind":"resumed"})
        );
        let s = RunSelection::From {
            step_id: "s2".into(),
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            serde_json::json!({"kind":"from","stepId":"s2"})
        );
        let s =
            serde_json::from_str::<RunSelection>(r#"{"kind":"steps","stepIds":["a"]}"#).unwrap();
        assert_eq!(
            s,
            RunSelection::Steps {
                step_ids: vec!["a".into()]
            }
        );
        assert_eq!(
            serde_json::to_value(RunSelection::All).unwrap(),
            serde_json::json!({"kind":"all"})
        );
        assert_eq!(
            serde_json::to_value(RunControl::StepOver).unwrap(),
            "stepOver"
        );
    }
}
