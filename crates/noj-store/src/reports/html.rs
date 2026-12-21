//! Self-contained offline HTML5 report generator (zero external assets).
use crate::history::RunDetail;
use std::fmt::Write as _;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

pub fn render(detail: &RunDetail) -> String {
    let r = &detail.run;
    let mut out = String::with_capacity(4096);
    let _ = write!(
        out,
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>noj-test Report — {}</title>\n<style>\
        body{{font-family:system-ui,-apple-system,sans-serif;margin:24px;color:#1b1f23;background:#fff;line-height:1.5}}\
        header{{border-bottom:1px solid #d0d7de;padding-bottom:12px;margin-bottom:20px}}\
        .meta{{display:flex;flex-wrap:wrap;gap:12px;font-size:13px;color:#57606a}}\
        .badge{{display:inline-block;padding:2px 8px;border-radius:12px;font-weight:600;font-size:12px;text-transform:uppercase}}\
        .passed{{background:#dafbe1;color:#116329}}.failed,.errored{{background:#ffebe9;color:#cf222e}}.healed{{background:#fff8c5;color:#9a6700}}.script-tag{{background:#ddf4ff;color:#0969da;margin-left:6px}}.cancelled,.running,.skipped{{background:#eaeef2;color:#57606a}}\
        table{{border-collapse:collapse;width:100%;margin:12px 0;font-size:13px}}\
        th,td{{border:1px solid #d0d7de;padding:6px 8px;text-align:left;vertical-align:top}}\
        th{{background:#f6f8fa}}img.shot{{max-width:100%;border:1px solid #d0d7de;margin-top:8px}}\
        pre{{background:#f6f8fa;padding:8px;overflow:auto;font-size:12px}}\
        details{{margin-top:6px}}\
        </style>\n</head>\n<body>\n<header>\n<h1>{} <span class=\"badge {}\">{}</span></h1>\n<div class=\"meta\">\
        <span>Run ID: <code>{}</code></span>\
        <span>Target: <code>{}</code></span>\
        <span>Environment: <code>{}</code></span>\
        <span>Browser: <code>{} {}</code></span>\
        <span>App: <code>{}</code></span>\
        <span>Started: <code>{}</code></span>\
        <span>Duration: <code>{} ms</code></span>\
        </div>\n</header>\n",
        esc(&r.target),
        esc(r.title.as_deref().unwrap_or(&r.target)),
        esc(&r.status),
        esc(&r.status),
        esc(&r.id),
        esc(&r.target),
        esc(r.environment.as_deref().unwrap_or("default")),
        esc(&r.browser_name),
        esc(&r.browser_version),
        esc(&r.app_version),
        esc(&r.started_at),
        r.duration_ms.unwrap_or(0),
    );

    if let Some(err) = &r.error {
        let _ = writeln!(out, "<pre class=\"failed\">{}</pre>", esc(err));
    }

    if let Some(video) = &detail.video_rel_path {
        let _ = writeln!(
            out,
            "<section><h2>Failure Video</h2><video controls src=\"{}\"></video><p><small>{}</small></p></section>",
            esc(video),
            esc(video),
        );
    }

    for t in &detail.tests {
        let row_suffix = if t.row.data_row > 0 {
            match &t.row.data_label {
                Some(l) => format!(" — Row {} ({})", t.row.data_row, l),
                None => format!(" — Row {}", t.row.data_row),
            }
        } else {
            String::new()
        };
        let _ = write!(
            out,
            "<section>\n<h2>{}{} <span class=\"badge {}\">{}</span> <small>attempt {} · {} ms</small></h2>\n\
            <table><thead><tr><th>#</th><th>Step</th><th>Action</th><th>Status</th><th>Duration</th><th>Details</th></tr></thead><tbody>\n",
            esc(&t.row.test_name),
            esc(&row_suffix),
            esc(&t.row.status),
            esc(&t.row.status),
            t.row.attempt,
            t.row.duration_ms.unwrap_or(0),
        );
        for s in &t.steps {
            let st_str = serde_json::to_value(s.status)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| "unknown".into());
            let act_str = serde_json::to_value(s.action)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| "step".into());
            let script_badge = if act_str == "script" {
                "<span class=\"badge script-tag\">&lt;/&gt; script</span>"
            } else {
                ""
            };
            let _ = write!(
                out,
                "<tr><td>{}</td><td><code>{}</code></td><td>{}{}</td><td><span class=\"badge {}\">{}</span></td><td>{} ms</td><td>",
                s.seq,
                esc(&s.step_id),
                esc(&act_str),
                script_badge,
                esc(&st_str),
                esc(&st_str),
                s.duration_ms,
            );
            if let Some(err) = &s.error {
                let _ = write!(out, "<div><strong>{}</strong></div>", esc(&err.message));
            }
            if let Some(ev) = &s.evidence {
                if let Some(url) = &ev.url {
                    let _ = write!(out, "<div>URL: <code>{}</code></div>", esc(url));
                }
                if let Some(title) = &ev.page_title {
                    let _ = write!(out, "<div>Title: <span>{}</span></div>", esc(title));
                }
                if let Some(b64) = &ev.screenshot_png_base64 {
                    let _ = write!(
                        out,
                        "<img class=\"shot\" alt=\"Failure screenshot\" src=\"data:image/png;base64,{}\">",
                        esc(b64)
                    );
                }
                if !ev.console_errors.is_empty() {
                    let _ = write!(
                        out,
                        "<details><summary>Console errors ({})</summary><table><thead><tr><th>Level</th><th>Text</th></tr></thead><tbody>",
                        ev.console_errors.len()
                    );
                    for c in &ev.console_errors {
                        let _ = write!(
                            out,
                            "<tr><td>{}</td><td><code>{}</code></td></tr>",
                            esc(&c.level),
                            esc(&c.text)
                        );
                    }
                    out.push_str("</tbody></table></details>");
                }
                if !ev.recent_requests.is_empty() {
                    let _ = write!(
                        out,
                        "<details><summary>Network requests ({})</summary><table><thead><tr><th>Method</th><th>Status</th><th>Type</th><th>Duration</th><th>URL</th><th>Error</th></tr></thead><tbody>",
                        ev.recent_requests.len()
                    );
                    for req in &ev.recent_requests {
                        let row_cls = if req.failed { " class=\"failed\"" } else { "" };
                        let _ = write!(
                            out,
                            "<tr{}><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td><td><code>{}</code></td><td>{}</td></tr>",
                            row_cls,
                            esc(&req.method),
                            req.status.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                            esc(req.resource_type.as_deref().unwrap_or("—")),
                            req.duration_ms.map(|d| format!("{d} ms")).unwrap_or_else(|| "—".into()),
                            esc(&req.url),
                            esc(req.error.as_deref().unwrap_or("")),
                        );
                    }
                    out.push_str("</tbody></table></details>");
                }
                if !ev.network_failures.is_empty() {
                    let _ = write!(
                        out,
                        "<details><summary>Network failures ({})</summary><table><thead><tr><th>URL</th><th>Status</th><th>Reason</th></tr></thead><tbody>",
                        ev.network_failures.len()
                    );
                    for n in &ev.network_failures {
                        let _ = write!(
                            out,
                            "<tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
                            esc(&n.url),
                            n.status.map(|v| v.to_string()).unwrap_or_default(),
                            esc(&n.reason),
                        );
                    }
                    out.push_str("</tbody></table></details>");
                }
            }
            out.push_str("</td></tr>\n");
        }
        out.push_str("</tbody></table>\n</section>\n");
    }

    out.push_str("</body>\n</html>\n");
    out
}
