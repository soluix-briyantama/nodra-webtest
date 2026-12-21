//! Validated `__nojBridge` recorder transport and `RawEvent` types (E05-S01..S05).
use serde::{Deserialize, Serialize};
use noj_core::locator::CandidateLocator;
use noj_core::testcase::Locator;

/// Only CDP binding name accepted from the `noj-agent` isolated world (E05-S01).
pub const BRIDGE_BINDING_NAME: &str = "__nojBridge";

/// Maximum accepted JSON payload size from `__nojBridge` (64 KiB, SEC-25/E05-S01).
pub const BRIDGE_MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetHint {
    pub adapter_id: String,
    #[serde(default)]
    pub meta: serde_json::Value,
}

/// Raw browser events emitted by the injected recorder agent or CDP dialog/target listeners.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RawEvent {
    Click {
        candidates: Vec<CandidateLocator>,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
        #[serde(default)]
        widget: Option<WidgetHint>,
    },
    DoubleClick {
        candidates: Vec<CandidateLocator>,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    Input {
        candidates: Vec<CandidateLocator>,
        value: String,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    /// SEC-37: password field edited; carries ONLY a suggested variable name, never the typed value.
    PasswordInput {
        candidates: Vec<CandidateLocator>,
        suggested_name: String,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    Select {
        candidates: Vec<CandidateLocator>,
        value: String,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    Check {
        candidates: Vec<CandidateLocator>,
        checked: bool,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    Key {
        key: String,
        #[serde(default)]
        control: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        meta: bool,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    UploadFile {
        candidates: Vec<CandidateLocator>,
        files: Vec<String>,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
    Dialog {
        accept: bool,
        #[serde(default)]
        prompt_text: Option<String>,
        #[serde(default)]
        tab_index: usize,
    },
    TabOpened {
        tab_index: usize,
        url: String,
        #[serde(default)]
        title: String,
    },
    InsertAssertion {
        check: String,
        #[serde(default)]
        candidates: Vec<CandidateLocator>,
        #[serde(default)]
        expected: Option<String>,
        #[serde(default)]
        frame_path: Vec<Locator>,
        #[serde(default)]
        tab_index: usize,
    },
}

/// Strictly typed messages accepted over `Runtime.bindingCalled` (`__nojBridge`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BridgeMessage {
    Record {
        event: RawEvent,
    },
    Pick {
        tag_name: String,
        is_password: bool,
        candidates: Vec<CandidateLocator>,
    },
    PickCancelled,
}

/// Validates binding name, payload byte cap (<= 64 KiB), and JSON schema before accepting.
pub fn parse_bridge_payload(binding_name: &str, payload: &str) -> Option<BridgeMessage> {
    if binding_name != BRIDGE_BINDING_NAME {
        return None;
    }
    if payload.len() > BRIDGE_MAX_BYTES {
        return None;
    }
    serde_json::from_str::<BridgeMessage>(payload).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_binding_and_oversized_payload() {
        let valid = r#"{"kind":"pickCancelled"}"#;
        assert!(parse_bridge_payload("otherBinding", valid).is_none());
        assert_eq!(
            parse_bridge_payload(BRIDGE_BINDING_NAME, valid),
            Some(BridgeMessage::PickCancelled)
        );

        let huge = "a".repeat(BRIDGE_MAX_BYTES + 1);
        assert!(parse_bridge_payload(BRIDGE_BINDING_NAME, &huge).is_none());
        assert!(parse_bridge_payload(BRIDGE_BINDING_NAME, "{not-json").is_none());
    }

    #[test]
    fn parses_record_event() {
        let raw = r#"{"kind":"record","event":{"type":"passwordInput","candidates":[],"suggestedName":"admin_password"}}"#;
        let msg = parse_bridge_payload(BRIDGE_BINDING_NAME, raw).unwrap();
        assert!(matches!(
            msg,
            BridgeMessage::Record {
                event: RawEvent::PasswordInput { suggested_name, .. }
            } if suggested_name == "admin_password"
        ));
    }
}
