//! Engine-level secret masking choke point (E08-S01, SEC-34..SEC-36).
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use noj_core::run::{Evidence, NetworkFailure, RunError, RunEvent};
use noj_core::{RunObserver, Secret, SECRET_MASK};
use serde_json::Value;

/// Holds all active secret forms (raw, URL-encoded, JSON-escaped, Base64) and scrubs outputs.
#[derive(Debug, Default)]
pub struct Masker {
    patterns: Mutex<Vec<String>>,
    raw: Mutex<Vec<String>>,
}

impl Masker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a secret and its common encodings. Longer forms are matched first.
    pub fn register(&self, secret: &Secret) {
        let raw = secret.expose();
        if raw.is_empty() {
            return;
        }
        {
            let mut all = self.raw.lock().unwrap_or_else(|p| p.into_inner());
            if !all.iter().any(|v| v == raw) {
                all.push(raw.to_owned());
            }
        }
        let mut forms = Vec::with_capacity(8);
        forms.push(raw.to_owned());

        let url_upper = percent_encode(raw, URL_SAFE, false, true);
        if url_upper != raw {
            forms.push(url_upper);
            forms.push(percent_encode(raw, URL_SAFE, false, false));
        }
        // JavaScript `encodeURIComponent` and HTML form (`x-www-form-urlencoded`) spellings.
        forms.push(percent_encode(raw, URI_COMPONENT_SAFE, false, true));
        forms.push(percent_encode(raw, FORM_SAFE, true, true));

        if let Ok(json_quoted) = serde_json::to_string(raw) {
            let inner = &json_quoted[1..json_quoted.len() - 1];
            if inner != raw {
                forms.push(inner.to_owned());
            }
        }

        let b64 = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());
        if b64 != raw {
            forms.push(b64);
        }
        let b64_url = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw.as_bytes());
        if b64_url != raw {
            forms.push(b64_url);
        }

        let mut guard = self.patterns.lock().unwrap_or_else(|p| p.into_inner());
        for f in forms {
            if !f.is_empty() && !guard.contains(&f) {
                guard.push(f);
            }
        }
        guard.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    }

    /// Raw registered secrets, for hiding them on the page before a screenshot.
    pub fn secret_values(&self) -> Vec<String> {
        self.raw.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn mask_str(&self, s: &str) -> String {
        let guard = self.patterns.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_empty() || s.is_empty() {
            return s.to_owned();
        }
        let mut out = s.to_owned();
        for pat in guard.iter() {
            if out.contains(pat.as_str()) {
                out = out.replace(pat.as_str(), SECRET_MASK);
            }
        }
        out
    }

    pub fn mask_opt(&self, s: &mut Option<String>) {
        if let Some(v) = s.as_mut() {
            *v = self.mask_str(v);
        }
    }

    pub fn mask_json(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.mask_str(s),
            Value::Array(arr) => {
                for item in arr {
                    self.mask_json(item);
                }
            }
            Value::Object(map) => {
                for (_, item) in map.iter_mut() {
                    self.mask_json(item);
                }
            }
            _ => {}
        }
    }

    pub fn mask_error(&self, err: &mut RunError) {
        err.message = self.mask_str(&err.message);
        self.mask_opt(&mut err.expected);
        self.mask_opt(&mut err.actual);
    }

    pub fn mask_evidence(&self, ev: &mut Evidence) {
        self.mask_opt(&mut ev.url);
        self.mask_opt(&mut ev.page_title);
        self.mask_opt(&mut ev.dom_snippet);
        for c in &mut ev.console_errors {
            c.text = self.mask_str(&c.text);
        }
        for n in &mut ev.network_failures {
            self.mask_network_failure(n);
        }
        for r in &mut ev.recent_requests {
            r.url = self.mask_str(&r.url);
            self.mask_opt(&mut r.error);
        }
    }

    fn mask_network_failure(&self, n: &mut NetworkFailure) {
        n.url = self.mask_str(&n.url);
        n.reason = self.mask_str(&n.reason);
        for headers in [&mut n.request_headers, &mut n.response_headers] {
            for value in headers.iter_mut().flat_map(|h| h.values_mut()) {
                *value = self.mask_str(value);
            }
        }
    }

    pub fn mask_event(&self, event: &mut RunEvent) {
        match event {
            RunEvent::StepFinished { result } => {
                if let Some(err) = result.error.as_mut() {
                    self.mask_error(err);
                }
                if let Some(ev) = result.evidence.as_mut() {
                    self.mask_evidence(ev);
                }
                if let Some(loc) = result.locator.as_mut() {
                    for (_, v) in loc.locator.extra.iter_mut() {
                        self.mask_json(v);
                    }
                }
                for c in &mut result.heal_candidates {
                    for (_, v) in c.locator.extra.iter_mut() {
                        self.mask_json(v);
                    }
                    for r in &mut c.reasons {
                        *r = self.mask_str(r);
                    }
                }
            }
            RunEvent::TryStepFinished { result } => {
                if let Some(err) = result.error.as_mut() {
                    self.mask_error(err);
                }
                if let Some(ev) = result.evidence.as_mut() {
                    self.mask_evidence(ev);
                }
                if let Some(loc) = result.locator.as_mut() {
                    for (_, v) in loc.locator.extra.iter_mut() {
                        self.mask_json(v);
                    }
                }
            }
            RunEvent::DiagnosticsUpdated {
                url,
                console_errors,
                network_failures,
            } => {
                self.mask_opt(url);
                for c in console_errors {
                    c.text = self.mask_str(&c.text);
                }
                for n in network_failures {
                    self.mask_network_failure(n);
                }
            }
            RunEvent::Finished { error, .. } => {
                if let Some(err) = error.as_mut() {
                    self.mask_error(err);
                }
            }
            RunEvent::Paused { prompt, .. } => {
                if let Some(p) = prompt.as_mut() {
                    *p = self.mask_str(p);
                }
            }
            RunEvent::Started { .. }
            | RunEvent::AttemptStarted { .. }
            | RunEvent::StepStarted { .. }
            | RunEvent::Resumed
            | RunEvent::ArtifactRecorded { .. } => {}
        }
    }
}

/// Wraps any `RunObserver` so every `RunEvent` leaving `noj-engine` is masked first (SEC-34).
pub struct MaskingObserver {
    inner: Arc<dyn RunObserver>,
    masker: Arc<Masker>,
}

impl MaskingObserver {
    pub fn new(inner: Arc<dyn RunObserver>, masker: Arc<Masker>) -> Self {
        Self { inner, masker }
    }
}

impl RunObserver for MaskingObserver {
    fn on_event(&self, mut event: RunEvent) {
        self.masker.mask_event(&mut event);
        self.inner.on_event(event);
    }
}

const URL_SAFE: &[u8] = b"-_.~";
const URI_COMPONENT_SAFE: &[u8] = b"-_.~!*'()";
const FORM_SAFE: &[u8] = b"*-._";

fn percent_encode(s: &str, safe: &[u8], space_plus: bool, upper: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || safe.contains(b) {
            out.push(*b as char);
        } else if space_plus && *b == b' ' {
            out.push('+');
        } else if upper {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push_str(&format!("%{b:02x}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use noj_core::run::{ConsoleEntry, NetworkFailure, RunErrorCode};

    #[test]
    fn masks_raw_url_json_and_base64_forms() {
        let masker = Masker::new();
        let sec = Secret::new("S3cr3t!Pass\"x".into()).unwrap();
        masker.register(&sec);

        let raw = sec.expose();
        let url_enc = percent_encode(raw, URL_SAFE, false, true);
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());
        let json_esc = serde_json::to_string(raw).unwrap();
        let json_inner = &json_esc[1..json_esc.len() - 1];

        let mut ev = Evidence {
            screenshot_png_base64: None,
            url: Some(format!("https://example.test/?p={url_enc}")),
            page_title: Some(format!("Dashboard for {raw}")),
            dom_snippet: Some(format!("<div>{raw} {json_inner}</div>")),
            console_errors: vec![ConsoleEntry {
                level: "error".into(),
                text: format!("auth={b64}"),
            }],
            network_failures: vec![NetworkFailure {
                url: format!("https://api.test/{url_enc}"),
                status: Some(401),
                reason: format!("bad {raw}"),
                request_headers: Some([("x-token".to_owned(), raw.to_owned())].into()),
                response_headers: None,
            }],
            recent_requests: vec![noj_core::run::NetworkRequestEntry {
                method: "POST".into(),
                url: format!("https://api.test/login?tok={url_enc}"),
                resource_type: Some("Fetch".into()),
                status: Some(401),
                duration_ms: Some(12),
                error: Some(format!("denied {raw}")),
                failed: true,
            }],
            omitted: vec![],
            visual_diff: None,
        };
        masker.mask_evidence(&mut ev);

        assert_eq!(ev.url.as_deref(), Some("https://example.test/?p=******"));
        assert_eq!(ev.page_title.as_deref(), Some("Dashboard for ******"));
        assert_eq!(ev.dom_snippet.as_deref(), Some("<div>****** ******</div>"));
        assert_eq!(ev.console_errors[0].text, "auth=******");
        assert_eq!(ev.network_failures[0].url, "https://api.test/******");
        assert_eq!(ev.network_failures[0].reason, "bad ******");
        assert_eq!(
            ev.network_failures[0].request_headers.as_ref().unwrap()["x-token"],
            "******"
        );
        assert_eq!(
            ev.recent_requests[0].url,
            "https://api.test/login?tok=******"
        );
        assert_eq!(
            ev.recent_requests[0].error.as_deref(),
            Some("denied ******")
        );

        let mut err = RunError {
            code: RunErrorCode::AssertionFailed,
            message: format!("got {raw}"),
            expected: Some(raw.into()),
            actual: Some(b64),
        };
        masker.mask_error(&mut err);
        assert_eq!(err.message, "got ******");
        assert_eq!(err.expected.as_deref(), Some(SECRET_MASK));
        assert_eq!(err.actual.as_deref(), Some(SECRET_MASK));
    }

    #[test]
    fn masks_browser_url_encodings_and_heal_candidates() {
        let masker = Masker::new();
        masker.register(&Secret::new("P@ss w0rd!".into()).unwrap());

        // encodeURIComponent, then form GET.
        assert_eq!(masker.mask_str("?a=P%40ss%20w0rd!"), "?a=******");
        assert_eq!(masker.mask_str("?a=P%40ss+w0rd%21"), "?a=******");
        assert_eq!(masker.secret_values(), ["P@ss w0rd!"]);

        let mut extra = serde_json::Map::new();
        extra.insert("name".into(), "P@ss w0rd!".into());
        let mut event = RunEvent::StepFinished {
            result: noj_core::run::StepResult {
                seq: 1,
                parent_seq: None,
                test_path: "t".into(),
                step_id: "s1".into(),
                action: noj_core::testcase::ActionKind::Click,
                status: noj_core::run::StepStatus::Failed,
                soft: false,
                locator: None,
                error: None,
                evidence: None,
                started_at: String::new(),
                duration_ms: 0,
                attempt: 1,
                primary_locator: None,
                element_key: None,
                heal_candidates: vec![noj_core::HealCandidate {
                    locator: noj_core::testcase::Locator {
                        kind: "role".into(),
                        extra,
                    },
                    confidence: 50,
                    reasons: vec!["text P@ss w0rd!".into()],
                }],
            },
        };
        masker.mask_event(&mut event);
        let RunEvent::StepFinished { result } = event else {
            unreachable!()
        };
        let c = &result.heal_candidates[0];
        assert_eq!(c.locator.extra["name"], SECRET_MASK);
        assert_eq!(c.reasons, ["text ******"]);
    }
}
