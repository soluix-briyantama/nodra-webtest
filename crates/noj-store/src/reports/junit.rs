//! JUnit XML report generator (E07-S05).
use crate::history::RunDetail;
use std::fmt::Write as _;

fn xml_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

pub fn render(detail: &RunDetail) -> String {
    let total = detail.tests.len();
    let failures = detail
        .tests
        .iter()
        .filter(|t| t.row.status == "failed")
        .count();
    let errors = detail
        .tests
        .iter()
        .filter(|t| t.row.status == "errored" || t.row.status == "cancelled")
        .count();
    let total_secs = detail.run.duration_ms.unwrap_or(0) as f64 / 1000.0;

    let mut out = String::with_capacity(2048);
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        out,
        "<testsuites>\n  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" errors=\"{}\" time=\"{:.3}\">",
        xml_esc(&detail.run.target),
        total,
        failures,
        errors,
        total_secs
    );

    for t in &detail.tests {
        let secs = t.row.duration_ms.unwrap_or(0) as f64 / 1000.0;
        let case_name = if t.row.data_row > 0 {
            match &t.row.data_label {
                Some(l) => format!("{} [row {}: {}]", t.row.test_name, t.row.data_row, l),
                None => format!("{} [row {}]", t.row.test_name, t.row.data_row),
            }
        } else {
            t.row.test_name.clone()
        };
        let _ = write!(
            out,
            "    <testcase classname=\"{}\" name=\"{}\" time=\"{:.3}\"",
            xml_esc(&t.row.test_path),
            xml_esc(&case_name),
            secs
        );

        let failed_step = t.steps.iter().find(|s| s.error.is_some());
        if t.row.status != "passed" || failed_step.is_some() {
            out.push_str(">\n");
            let mut body = String::new();
            let (err_type, msg) = if let Some((step, err)) =
                failed_step.and_then(|s| s.error.as_ref().map(|e| (s, e)))
            {
                let code = serde_json::to_value(err.code)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_else(|| "FAILED".into());
                if let Some(ev) = &step.evidence {
                    if let Some(u) = &ev.url {
                        let _ = writeln!(body, "URL: {u}");
                    }
                    for c in &ev.console_errors {
                        let _ = writeln!(body, "Console [{}]: {}", c.level, c.text);
                    }
                    for n in &ev.network_failures {
                        let _ = writeln!(
                            body,
                            "Network [{}]: {} ({})",
                            n.status
                                .map(|v| v.to_string())
                                .unwrap_or_else(|| "err".into()),
                            n.url,
                            n.reason
                        );
                    }
                }
                (code, err.message.clone())
            } else {
                (
                    t.row.status.to_uppercase(),
                    t.row
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("test {}", t.row.status)),
                )
            };
            let _ = writeln!(
                out,
                "      <failure type=\"{}\" message=\"{}\">{}</failure>",
                xml_esc(&err_type),
                xml_esc(&msg),
                xml_esc(body.trim())
            );
            out.push_str("    </testcase>\n");
        } else {
            out.push_str(" />\n");
        }
    }

    out.push_str("  </testsuite>\n</testsuites>\n");
    out
}
