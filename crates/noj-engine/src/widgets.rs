//! Widget adapter registry (`ag-grid`, date pickers, overlay portals; E16-S01..S04).
use serde_json::Value;
use noj_core::run::RunErrorCode;
use noj_core::testcase::Step;
use noj_driver::port::ElementRef;

use crate::ctx::{failed, StepCx, StepError};
use crate::steps::{RunState, StepOutcome};

/// Known built-in widget adapter IDs.
pub const KNOWN_ADAPTERS: &[&str] = &[
    "ag-grid",
    "mat-datepicker",
    "primeng-calendar",
    "multi-date-picker",
    "overlay",
];

/// Executes an `ActionKind::Widget` step through the matched widget adapter.
pub(crate) async fn execute_widget(
    cx: &StepCx<'_>,
    step: &Step,
    target: &ElementRef,
    resolved: noj_core::run::ResolvedLocator,
    state: &mut RunState,
) -> Result<StepOutcome, StepError> {
    let adapter_id = step
        .option_str("adapter")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            failed(
                RunErrorCode::InvalidStep,
                "Widget step requires options.adapter",
            )
        })?;
    if !KNOWN_ADAPTERS.contains(&adapter_id) {
        return Err(failed(
            RunErrorCode::UnsupportedAction,
            format!("Unsupported widget adapter \"{adapter_id}\""),
        ));
    }
    let op = step
        .option_str("op")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| failed(RunErrorCode::InvalidStep, "Widget step requires options.op"))?;

    let mut args = step.options.as_ref().cloned().unwrap_or_default();
    if let Some(v) = &step.value {
        if adapter_id.contains("date") || adapter_id.contains("calendar") {
            args.entry("date".to_owned())
                .or_insert_with(|| Value::String(v.clone()));
        } else if adapter_id == "overlay" {
            args.entry("text".to_owned())
                .or_insert_with(|| Value::String(v.clone()));
        } else if adapter_id == "ag-grid" {
            args.entry("rowText".to_owned())
                .or_insert_with(|| Value::String(v.clone()));
        }
    }

    let c = cx.call_ctx();
    let res = cx
        .guard(
            &c,
            cx.driver
                .widget_op(&c, target, adapter_id, op, Value::Object(args)),
        )
        .await?;

    if let Some(store_var) = step.option_str("storeAs") {
        if let Some(val) = res.get("value").and_then(Value::as_str) {
            state.vars.insert(store_var.to_owned(), val.to_owned());
        }
    }

    Ok(StepOutcome {
        locator: Some(resolved),
        evidence: None,
    })
}
