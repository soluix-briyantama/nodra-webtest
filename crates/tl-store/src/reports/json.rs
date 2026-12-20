//! JSON report generator (all values already masked by `MaskingObserver` before DB write).
use crate::history::RunDetail;

pub fn render(detail: &RunDetail) -> String {
    serde_json::to_string_pretty(detail).unwrap_or_else(|_| "{}".to_owned())
}
