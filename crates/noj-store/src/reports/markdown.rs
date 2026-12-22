//! Markdown Failure Analysis & Run Report generator.
use crate::history::{RunDetail, RunTestDetail};
use noj_core::run::{Evidence, RunErrorCode, StepResult, StepStatus};
use std::fmt::Write as _;

fn md_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '|' => out.push_str("\\|"),
            '\r' => {}
            '\n' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn enum_label<T: serde::Serialize>(val: T, fallback: &str) -> String {
    serde_json::to_value(val)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| fallback.to_owned())
}

fn is_failed_step(s: &StepResult) -> bool {
    matches!(s.status, StepStatus::Failed | StepStatus::Errored)
}

fn is_failed_test(t: &RunTestDetail) -> bool {
    matches!(t.row.status.as_str(), "failed" | "errored") || t.steps.iter().any(is_failed_step)
}

fn diagnose_probable_cause(step: &StepResult) -> String {
    if let Some(ev) = &step.evidence {
        if let Some(req) = ev
            .recent_requests
            .iter()
            .rev()
            .find(|r| r.status.is_some_and(|s| s >= 500))
        {
            let status = req.status.unwrap_or(500);
            return format!("HTTP {status} server error on `{} {}`", req.method, req.url);
        }
        if let Some(nf) = ev
            .network_failures
            .iter()
            .rev()
            .find(|n| n.status.is_some_and(|s| s >= 500))
        {
            let status = nf.status.unwrap_or(500);
            return format!("HTTP {status} server error on `{}` ({})", nf.url, nf.reason);
        }

        if let Some(req) = ev
            .recent_requests
            .iter()
            .rev()
            .find(|r| matches!(r.status, Some(401 | 403)))
        {
            let status = req.status.unwrap_or(401);
            return format!(
                "HTTP {status} authentication/authorization error on `{} {}`",
                req.method, req.url
            );
        }
        if let Some(nf) = ev
            .network_failures
            .iter()
            .rev()
            .find(|n| matches!(n.status, Some(401 | 403)))
        {
            let status = nf.status.unwrap_or(401);
            return format!(
                "HTTP {status} authentication/authorization error on `{}` ({})",
                nf.url, nf.reason
            );
        }

        if let Some(req) = ev
            .recent_requests
            .iter()
            .rev()
            .find(|r| r.status.is_some_and(|s| (400..500).contains(&s)))
        {
            let status = req.status.unwrap_or(400);
            return format!("HTTP {status} API error on `{} {}`", req.method, req.url);
        }
        if let Some(nf) = ev
            .network_failures
            .iter()
            .rev()
            .find(|n| n.status.is_some_and(|s| (400..500).contains(&s)))
        {
            let status = nf.status.unwrap_or(400);
            return format!("HTTP {status} API error on `{}` ({})", nf.url, nf.reason);
        }

        if let Some(req) = ev
            .recent_requests
            .iter()
            .rev()
            .find(|r| r.failed && r.status.is_none())
        {
            let detail = req.error.as_deref().unwrap_or("stalled or aborted");
            return format!(
                "Network transport/stalled request failure on `{} {}`: {detail}",
                req.method, req.url
            );
        }
        if let Some(nf) = ev
            .network_failures
            .iter()
            .rev()
            .find(|n| n.status.is_none())
        {
            return format!("Network transport failure on `{}`: {}", nf.url, nf.reason);
        }

        if let Some(c) = ev.console_errors.first() {
            return format!("JS runtime/console error ({}): {}", c.level, c.text);
        }
    }

    if let Some(err) = &step.error {
        let code = enum_label(err.code, "ERROR");
        match err.code {
            RunErrorCode::ElementNotFound => {
                let url_ctx = step
                    .evidence
                    .as_ref()
                    .and_then(|e| e.url.as_deref())
                    .map(|u| format!(" on `{u}`"))
                    .unwrap_or_default();
                return format!("`ELEMENT_NOT_FOUND`{url_ctx}: {}", err.message);
            }
            RunErrorCode::AssertionFailed => {
                if let (Some(exp), Some(act)) = (&err.expected, &err.actual) {
                    return format!(
                        "`ASSERTION_FAILED`: expected `{exp}`, actual `{act}` ({})",
                        err.message
                    );
                }
                return format!("`ASSERTION_FAILED`: {}", err.message);
            }
            RunErrorCode::Timeout | RunErrorCode::BrowserTimeout => {
                return format!("`{code}`: {}", err.message);
            }
            _ => return format!("`{code}`: {}", err.message),
        }
    }

    "Unknown failure (no step error or diagnostic evidence recorded)".to_owned()
}

fn write_endpoints_section(out: &mut String, ev: &Evidence) {
    out.push_str("### Endpoints Hit Around Error\n\n");
    if !ev.recent_requests.is_empty() {
        out.push_str("| Method | Status | Type | Duration | Endpoint | Error |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for req in &ev.recent_requests {
            let status = req.status.map(|s| s.to_string()).unwrap_or_else(|| {
                if req.failed {
                    "failed".into()
                } else {
                    "pending".into()
                }
            });
            let rtype = req.resource_type.as_deref().unwrap_or("—");
            let dur = req
                .duration_ms
                .map(|d| format!("{d} ms"))
                .unwrap_or_else(|| "—".into());
            let err = req.error.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | `{}` | {} |",
                md_cell(&req.method),
                md_cell(&status),
                md_cell(rtype),
                md_cell(&dur),
                md_cell(&req.url),
                md_cell(err),
            );
        }
        out.push('\n');
    } else if !ev.network_failures.is_empty() {
        out.push_str("| Method | Status | Type | Duration | Endpoint | Error |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for nf in &ev.network_failures {
            let status = nf
                .status
                .map(|s| s.to_string())
                .unwrap_or_else(|| "—".into());
            let _ = writeln!(
                out,
                "| — | {} | — | — | `{}` | {} |",
                md_cell(&status),
                md_cell(&nf.url),
                md_cell(&nf.reason),
            );
        }
        out.push('\n');
    } else {
        out.push_str("_No network requests recorded around this error._\n\n");
    }
}

fn write_failure_analysis(out: &mut String, t: &RunTestDetail) {
    let row_suffix = if t.row.data_row > 0 {
        match &t.row.data_label {
            Some(l) => format!(" — Row {} ({l})", t.row.data_row),
            None => format!(" — Row {}", t.row.data_row),
        }
    } else {
        String::new()
    };
    let _ = writeln!(
        out,
        "## Failure Analysis: {}{} (attempt {})\n",
        t.row.test_name, row_suffix, t.row.attempt
    );

    let Some(fail_idx) = t.steps.iter().position(is_failed_step) else {
        let msg = t
            .row
            .error
            .as_deref()
            .unwrap_or("Test failed without a failing step result.");
        let _ = writeln!(out, "**Probable Cause:** {msg}\n");
        return;
    };

    let step = &t.steps[fail_idx];
    let cause = diagnose_probable_cause(step);
    let _ = writeln!(out, "### Probable Cause\n\n- {cause}\n");

    out.push_str("### Last State Before Error\n\n");
    if let Some(ev) = &step.evidence {
        if let Some(url) = &ev.url {
            let _ = writeln!(out, "- **Page URL:** `{url}`");
        }
        if let Some(title) = &ev.page_title {
            let _ = writeln!(out, "- **Page Title:** {title}");
        }
    }
    let act_str = enum_label(step.action, "step");
    let _ = writeln!(
        out,
        "- **Failing Step:** #{} (`{}`) — `{}` ({} ms)",
        step.seq, step.step_id, act_str, step.duration_ms
    );
    if let Some(loc) = &step.locator {
        let loc_json = serde_json::to_string(&loc.locator).unwrap_or_default();
        let _ = writeln!(out, "- **Locator (rank {}):** `{loc_json}`", loc.rank);
    }
    if let Some(err) = &step.error {
        let code = enum_label(err.code, "ERROR");
        let _ = writeln!(out, "- **Error:** `{code}` — {}", err.message);
        if let Some(exp) = &err.expected {
            let _ = writeln!(out, "- **Expected:** `{exp}`");
        }
        if let Some(act) = &err.actual {
            let _ = writeln!(out, "- **Actual:** `{act}`");
        }
    }
    out.push('\n');

    if !step.heal_candidates.is_empty() {
        out.push_str("### Locator Candidates\n\n");
        for c in &step.heal_candidates {
            let loc_json = serde_json::to_string(&c.locator).unwrap_or_default();
            let _ = write!(out, "- **{}%** `{loc_json}`", c.confidence);
            if !c.reasons.is_empty() {
                let _ = write!(out, " — {}", c.reasons.join(", "));
            }
            out.push('\n');
        }
        out.push('\n');
    }

    let start_idx = fail_idx.saturating_sub(5);
    let preceding = &t.steps[start_idx..fail_idx];
    if !preceding.is_empty() {
        out.push_str("#### Preceding Steps\n\n");
        out.push_str("| # | Action | Status | Duration |\n");
        out.push_str("| --- | --- | --- | --- |\n");
        for prev in preceding {
            let _ = writeln!(
                out,
                "| {} | `{}` | {} | {} ms |",
                prev.seq,
                md_cell(&enum_label(prev.action, "step")),
                md_cell(&enum_label(prev.status, "unknown")),
                prev.duration_ms,
            );
        }
        out.push('\n');
    }

    if let Some(ev) = &step.evidence {
        write_endpoints_section(out, ev);

        if !ev.console_errors.is_empty() {
            out.push_str("### Console Errors & Exceptions\n\n");
            for c in &ev.console_errors {
                let _ = writeln!(out, "- **[{}]** `{}`", c.level, c.text.replace('\n', " "));
            }
            out.push('\n');
        }

        if let Some(dom) = &ev.dom_snippet {
            if !dom.trim().is_empty() {
                let fence = if dom.contains("```") { "````" } else { "```" };
                let _ = writeln!(out, "### DOM Snippet\n\n{fence}html\n{dom}\n{fence}\n");
            }
        }
    }
}

pub fn render(detail: &RunDetail) -> String {
    let r = &detail.run;
    let mut out = String::with_capacity(4096);

    out.push_str("# Nodra - NOJ Test — Run Report\n\n");
    let _ = writeln!(out, "- **Run ID:** `{}`", r.id);
    let _ = writeln!(
        out,
        "- **Target:** `{}`{}",
        r.target,
        r.title
            .as_deref()
            .filter(|t| *t != r.target)
            .map(|t| format!(" ({t})"))
            .unwrap_or_default()
    );
    let _ = writeln!(out, "- **Status:** `{}`", r.status);
    let _ = writeln!(
        out,
        "- **Environment:** `{}`",
        r.environment.as_deref().unwrap_or("default")
    );
    let _ = writeln!(
        out,
        "- **Browser:** {} {}",
        r.browser_name, r.browser_version
    );
    let _ = writeln!(out, "- **Started:** `{}`", r.started_at);
    let _ = writeln!(
        out,
        "- **Finished:** `{}`",
        r.finished_at.as_deref().unwrap_or("—")
    );
    if let Some(dur) = r.duration_ms {
        let _ = writeln!(out, "- **Duration:** {dur} ms");
    }
    if let Some(video) = &detail.video_rel_path {
        let _ = writeln!(out, "- **Video:** `{video}`");
    }
    if let Some(err) = &r.error {
        let _ = writeln!(out, "- **Run Error:** {err}");
    }
    out.push('\n');

    let failed_tests: Vec<&RunTestDetail> =
        detail.tests.iter().filter(|t| is_failed_test(t)).collect();
    if failed_tests.is_empty() {
        let total_steps: usize = detail.tests.iter().map(|t| t.steps.len()).sum();
        let _ = writeln!(
            out,
            "## Summary\n\nAll {} test attempt(s) ({total_steps} step(s)) completed with status `{}`.\n",
            detail.tests.len(),
            r.status
        );
    } else {
        for t in failed_tests {
            write_failure_analysis(&mut out, t);
        }
    }

    out.push_str("## Step Summary\n\n");
    for t in &detail.tests {
        let row_suffix = if t.row.data_row > 0 {
            match &t.row.data_label {
                Some(l) => format!(" — Row {} ({l})", t.row.data_row),
                None => format!(" — Row {}", t.row.data_row),
            }
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "### {}{} (`{}`, attempt {}, {} ms)\n",
            t.row.test_name,
            row_suffix,
            t.row.status,
            t.row.attempt,
            t.row.duration_ms.unwrap_or(0)
        );
        out.push_str("| # | Step | Action | Status | Duration | Error |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for s in &t.steps {
            let err_msg = s.error.as_ref().map(|e| e.message.as_str()).unwrap_or("");
            let _ = writeln!(
                out,
                "| {} | `{}` | `{}` | {} | {} ms | {} |",
                s.seq,
                md_cell(&s.step_id),
                md_cell(&enum_label(s.action, "step")),
                md_cell(&enum_label(s.status, "unknown")),
                s.duration_ms,
                md_cell(err_msg),
            );
        }
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{RunRow, RunTestRow};
    use noj_core::run::{ConsoleEntry, NetworkFailure, NetworkRequestEntry, RunError};
    use noj_core::testcase::ActionKind;

    fn sample_detail(steps: Vec<StepResult>) -> RunDetail {
        RunDetail {
            run: RunRow {
                id: "01TESTRUN00000000000000001".into(),
                kind: "test".into(),
                target: "login".into(),
                title: Some("Login flow".into()),
                launched_from: "gui".into(),
                environment: Some("staging".into()),
                profile: None,
                status: "failed".into(),
                error: Some("step failed".into()),
                app_version: "0.1.0".into(),
                browser_name: "Chrome".into(),
                browser_version: "130".into(),
                started_at: "2026-12-20T10:00:00.000Z".into(),
                finished_at: Some("2026-12-20T10:00:05.000Z".into()),
                duration_ms: Some(5000),
            },
            tests: vec![RunTestDetail {
                row: RunTestRow {
                    id: "rt1".into(),
                    test_path: "login".into(),
                    test_id: "t1".into(),
                    test_name: "Login flow".into(),
                    data_row: 0,
                    data_label: None,
                    attempt: 1,
                    status: "failed".into(),
                    error: Some("step failed".into()),
                    started_at: "2026-12-20T10:00:00.000Z".into(),
                    finished_at: Some("2026-12-20T10:00:05.000Z".into()),
                    duration_ms: Some(5000),
                },
                steps,
            }],
            video_rel_path: Some(".noj-test/artifacts/01TESTRUN00000000000000001-video.mp4".into()),
        }
    }

    fn make_step(seq: u32, status: StepStatus) -> StepResult {
        StepResult {
            seq,
            parent_seq: None,
            test_path: "login".into(),
            step_id: format!("s{seq}"),
            action: ActionKind::Click,
            status,
            soft: false,
            locator: None,
            error: None,
            evidence: None,
            started_at: "2026-12-20T10:00:01.000Z".into(),
            duration_ms: 120,
            attempt: 1,
            primary_locator: None,
            element_key: None,
            heal_candidates: vec![],
        }
    }

    #[test]
    fn renders_http_5xx_probable_cause_and_endpoints_table() {
        let mut fail = make_step(2, StepStatus::Failed);
        fail.error = Some(RunError {
            code: RunErrorCode::ElementNotFound,
            message: "Dashboard banner not found".into(),
            expected: None,
            actual: None,
        });
        fail.evidence = Some(Evidence {
            url: Some("https://staging.local/login".into()),
            page_title: Some("Sign In".into()),
            dom_snippet: Some("<form><button>Submit</button></form>".into()),
            console_errors: vec![ConsoleEntry {
                level: "error".into(),
                text: "Unhandled rejection".into(),
            }],
            recent_requests: vec![NetworkRequestEntry {
                method: "POST".into(),
                url: "https://staging.local/api/auth".into(),
                resource_type: Some("Fetch".into()),
                status: Some(502),
                duration_ms: Some(430),
                error: Some("Bad Gateway".into()),
                failed: true,
            }],
            ..Evidence::default()
        });

        let md = render(&sample_detail(vec![make_step(1, StepStatus::Passed), fail]));
        assert!(md.contains("# Nodra - NOJ Test — Run Report"));
        assert!(md.contains("HTTP 502 server error on `POST https://staging.local/api/auth`"));
        assert!(md.contains("- **Page Title:** Sign In"));
        assert!(md.contains(
            "| `POST` | 502 | Fetch | 430 ms | `https://staging.local/api/auth` | Bad Gateway |"
        ));
        assert!(md.contains("```html\n<form><button>Submit</button></form>\n```"));
    }

    #[test]
    fn falls_back_to_network_failures_and_assertion_cause() {
        let mut fail = make_step(1, StepStatus::Failed);
        fail.action = ActionKind::Assert;
        fail.error = Some(RunError {
            code: RunErrorCode::AssertionFailed,
            message: "text mismatch".into(),
            expected: Some("Welcome".into()),
            actual: Some("Error".into()),
        });
        fail.evidence = Some(Evidence {
            url: Some("https://staging.local/home".into()),
            network_failures: vec![NetworkFailure {
                url: "https://staging.local/api/me".into(),
                status: Some(401),
                reason: "Unauthorized".into(),
                request_headers: None,
                response_headers: None,
            }],
            ..Evidence::default()
        });

        let md = render(&sample_detail(vec![fail]));
        assert!(md.contains(
            "HTTP 401 authentication/authorization error on `https://staging.local/api/me`"
        ));
        assert!(md.contains("| — | 401 | — | — | `https://staging.local/api/me` | Unauthorized |"));
        assert!(md.contains("- **Expected:** `Welcome`"));
        assert!(md.contains("- **Actual:** `Error`"));
    }
}
