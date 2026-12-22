//! W3C WebDriver implementation of `BrowserDriver` (E04-S06).
use std::time::Duration;

use async_trait::async_trait;
use noj_core::import::locator_value;
use noj_core::profile::BrowserKind;
use noj_core::run::DriverError;
use noj_core::testcase::Locator;
use noj_core::workspace::Profile;
use serde_json::{json, Value};

use crate::agent;
use crate::port::{
    Actionability, BrowserDriver, CallCtx, Capabilities, ClickKind, Diagnostics, ElementInfo,
    ElementRef, FrameTarget, KeyPress, Match, TabTarget,
};

use super::http::{map_wd_error, WebDriverHttp};
use super::launch::{create_session, WebDriverProcess};

const ELEMENT_KEY: &str = "element-6066-11e4-a52e-4f735466cecf";

/// Runs the page agent's `maskValues` in the top document and every same-origin child frame, and
/// hides cross-origin frames whole. Returns `false`, leaving nothing masked, when one cannot be
/// hidden.
// ponytail: `window.frames` skips iframes inside shadow roots; walk frames with `/frame` once the
// driver tracks the current frame to restore it.
const MASK_SCRIPT: &str = r#"
const src = arguments[0], values = arguments[1];
const hide = (w, child, v) => {
    const el = Array.from(w.document.querySelectorAll('iframe,frame'))
        .find((e) => e.contentWindow === child);
    if (!el) return false;
    if (v.length) {
        if (el.__tlVisibility === undefined) el.__tlVisibility = el.style.visibility;
        el.style.visibility = 'hidden';
    } else if (el.__tlVisibility !== undefined) {
        el.style.visibility = el.__tlVisibility;
        delete el.__tlVisibility;
    }
    return true;
};
const walk = (w, v) => {
    w.eval(src);
    w.__tl.maskValues(v);
    let all = true;
    for (let i = 0; i < w.frames.length; i++) {
        try { w.frames[i].document; } catch (e) { all = hide(w, w.frames[i], v) && all; continue; }
        all = walk(w.frames[i], v) && all;
    }
    return all;
};
let all = false;
try {
    all = walk(window.top, values);
} finally {
    if (!all && values.length) { try { walk(window.top, []); } catch (e) {} }
}
return all;
"#;

pub struct WebDriverDriver {
    http: WebDriverHttp,
    session_id: String,
    test_id_attribute: String,
    _process: Option<WebDriverProcess>,
}

impl WebDriverDriver {
    /// Spawns `geckodriver` (Firefox) or `safaridriver` (Safari) and opens a W3C WebDriver session.
    pub async fn launch(
        kind: BrowserKind,
        profile: &Profile,
        test_id_attribute: String,
    ) -> Result<Self, DriverError> {
        let (proc, session_id) = WebDriverProcess::spawn_and_create_session(kind, profile).await?;
        let http = WebDriverHttp::new(proc.port());
        Ok(Self {
            http,
            session_id,
            test_id_attribute,
            _process: Some(proc),
        })
    }

    /// Connects to an already-running loopback W3C WebDriver server on `127.0.0.1:<port>`.
    /// Used by protocol tests against an in-process mock server.
    pub async fn connect_loopback(
        port: u16,
        kind: BrowserKind,
        profile: &Profile,
        test_id_attribute: String,
    ) -> Result<Self, DriverError> {
        let http = WebDriverHttp::new(port);
        let session_id = create_session(&http, kind, profile).await?;
        Ok(Self {
            http,
            session_id,
            test_id_attribute,
            _process: None,
        })
    }

    fn path(&self, suffix: &str) -> String {
        format!("/session/{}{}", self.session_id, suffix)
    }

    async fn get(&self, cx: &CallCtx, suffix: &str) -> Result<Value, DriverError> {
        let resp = self
            .http
            .request(cx, "GET", &self.path(suffix), None)
            .await?;
        if resp.status >= 400 {
            return Err(map_wd_error(&resp));
        }
        Ok(resp.body.get("value").cloned().unwrap_or(Value::Null))
    }

    async fn post(&self, cx: &CallCtx, suffix: &str, body: Value) -> Result<Value, DriverError> {
        let resp = self
            .http
            .request(cx, "POST", &self.path(suffix), Some(&body))
            .await?;
        if resp.status >= 400 {
            return Err(map_wd_error(&resp));
        }
        Ok(resp.body.get("value").cloned().unwrap_or(Value::Null))
    }

    async fn delete(&self, cx: &CallCtx, suffix: &str) -> Result<Value, DriverError> {
        let resp = self
            .http
            .request(cx, "DELETE", &self.path(suffix), None)
            .await?;
        if resp.status >= 400 {
            return Err(map_wd_error(&resp));
        }
        Ok(resp.body.get("value").cloned().unwrap_or(Value::Null))
    }

    fn elem_arg(el: &ElementRef) -> Value {
        json!({ ELEMENT_KEY: el.0 })
    }

    fn extract_element_ids(val: &Value) -> Vec<String> {
        val.as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        item.get(ELEMENT_KEY)
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn wd_key(key: &str) -> String {
    match key {
        "Enter" => "\u{E007}".into(),
        "Tab" => "\u{E004}".into(),
        "Escape" => "\u{E00C}".into(),
        "Backspace" => "\u{E003}".into(),
        "Delete" => "\u{E017}".into(),
        "Space" | " " => "\u{E00D}".into(),
        "ArrowUp" => "\u{E013}".into(),
        "ArrowDown" => "\u{E015}".into(),
        "ArrowLeft" => "\u{E012}".into(),
        "ArrowRight" => "\u{E014}".into(),
        "Home" => "\u{E011}".into(),
        "End" => "\u{E010}".into(),
        "PageUp" => "\u{E00E}".into(),
        "PageDown" => "\u{E00F}".into(),
        other => other.to_owned(),
    }
}

fn modifier_keys(k: &KeyPress) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if k.control {
        keys.push("\u{E009}");
    }
    if k.alt {
        keys.push("\u{E00A}");
    }
    if k.shift {
        keys.push("\u{E008}");
    }
    if k.meta {
        keys.push("\u{E03D}");
    }
    keys
}

#[async_trait]
impl BrowserDriver for WebDriverDriver {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            console_capture: false,
            network_capture: false,
            recording: false,
        }
    }

    fn diagnostics_mark(&self) -> u64 {
        0
    }

    async fn diagnostics_since(
        &self,
        _cx: &CallCtx,
        _mark: u64,
    ) -> Result<Diagnostics, DriverError> {
        Ok(Diagnostics::default())
    }

    async fn navigate(&self, cx: &CallCtx, url: &str) -> Result<(), DriverError> {
        let _ = self.post(cx, "/url", json!({ "url": url })).await?;
        Ok(())
    }

    async fn current_url(&self, cx: &CallCtx) -> Result<String, DriverError> {
        let v = self.get(cx, "/url").await?;
        Ok(v.as_str().unwrap_or_default().to_owned())
    }

    async fn title(&self, cx: &CallCtx) -> Result<String, DriverError> {
        let v = self.get(cx, "/title").await?;
        Ok(v.as_str().unwrap_or_default().to_owned())
    }

    async fn query(&self, cx: &CallCtx, locator: &Locator) -> Result<Match, DriverError> {
        let ids = match locator.kind.as_str() {
            "css" => {
                let sel = locator_value(locator).unwrap_or_default();
                let v = self
                    .post(
                        cx,
                        "/elements",
                        json!({ "using": "css selector", "value": sel }),
                    )
                    .await?;
                Self::extract_element_ids(&v)
            }
            "xpath" => {
                let expr = locator_value(locator).unwrap_or_default();
                let v = self
                    .post(cx, "/elements", json!({ "using": "xpath", "value": expr }))
                    .await?;
                Self::extract_element_ids(&v)
            }
            "testid" => {
                let val = locator
                    .extra
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let escaped = val.replace('\\', "\\\\").replace('"', "\\\"");
                let sel = format!("[{}=\"{}\"]", self.test_id_attribute, escaped);
                let v = self
                    .post(
                        cx,
                        "/elements",
                        json!({ "using": "css selector", "value": sel }),
                    )
                    .await?;
                Self::extract_element_ids(&v)
            }
            "role" | "label" | "placeholder" | "text" | "near" => {
                const SCRIPT: &str = r#"
                const loc = arguments[0];
                const clean = (s) => (s || '').replace(/\s+/g, ' ').trim();
                const all = Array.from(document.querySelectorAll('*'));
                const matchText = (actual, want, exact) => exact ? actual === want : actual.toLowerCase().includes(want.toLowerCase());
                if (loc.kind === 'placeholder') {
                    const want = loc.text || loc.value || '';
                    return all.filter(el => el.getAttribute && matchText(clean(el.getAttribute('placeholder')), want, !!loc.exact));
                }
                if (loc.kind === 'label') {
                    const want = loc.text || loc.value || '';
                    return all.filter(el => {
                        const aria = clean(el.getAttribute && el.getAttribute('aria-label'));
                        if (aria && matchText(aria, want, !!loc.exact)) return true;
                        if (el.id) {
                            const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
                            if (lbl && matchText(clean(lbl.textContent), want, !!loc.exact)) return true;
                        }
                        return false;
                    });
                }
                if (loc.kind === 'text') {
                    const want = loc.text || loc.value || '';
                    return all.filter(el => el.children.length === 0 && matchText(clean(el.textContent), want, !!loc.exact));
                }
                if (loc.kind === 'role') {
                    const wantRole = (loc.role || '').toLowerCase();
                    const wantName = loc.name || '';
                    return all.filter(el => {
                        const tag = el.tagName.toLowerCase();
                        const implicit = tag === 'button' ? 'button' : tag === 'a' ? 'link' : tag === 'textarea' ? 'textbox' : tag === 'select' ? 'combobox' : (tag === 'input' ? (el.type === 'checkbox' ? 'checkbox' : el.type === 'radio' ? 'radio' : 'textbox') : '');
                        const role = (el.getAttribute('role') || implicit).toLowerCase();
                        if (role !== wantRole) return false;
                        if (!wantName) return true;
                        const name = clean(el.getAttribute('aria-label') || el.textContent);
                        return matchText(name, wantName, !!loc.exact);
                    });
                }
                return [];
                "#;
                let loc_val = serde_json::to_value(locator)
                    .map_err(|e| DriverError::Protocol(e.to_string()))?;
                let v = self
                    .post(
                        cx,
                        "/execute/sync",
                        json!({ "script": SCRIPT, "args": [loc_val] }),
                    )
                    .await?;
                Self::extract_element_ids(&v)
            }
            other => {
                return Err(DriverError::Unsupported(format!(
                    "unsupported locator kind '{other}'"
                )));
            }
        };
        Ok(Match {
            count: ids.len(),
            element: ids.into_iter().next().map(ElementRef),
        })
    }

    async fn wait_actionable(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        need: Actionability,
    ) -> Result<(), DriverError> {
        if need.visible {
            let disp = self
                .get(cx, &format!("/element/{}/displayed", el.0))
                .await?
                .as_bool()
                .unwrap_or(true);
            if !disp {
                return Err(DriverError::NotActionable("hidden".into()));
            }
        }
        if need.enabled {
            let en = self
                .get(cx, &format!("/element/{}/enabled", el.0))
                .await?
                .as_bool()
                .unwrap_or(true);
            if !en {
                return Err(DriverError::NotActionable("disabled".into()));
            }
        }
        Ok(())
    }

    async fn click(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        kind: ClickKind,
    ) -> Result<(), DriverError> {
        match kind {
            ClickKind::Single => {
                let _ = self
                    .post(cx, &format!("/element/{}/click", el.0), json!({}))
                    .await?;
            }
            ClickKind::Double => {
                let actions = json!({
                    "actions": [{
                        "type": "pointer",
                        "id": "mouse",
                        "parameters": { "pointerType": "mouse" },
                        "actions": [
                            { "type": "pointerMove", "origin": Self::elem_arg(el), "x": 0, "y": 0 },
                            { "type": "pointerDown", "button": 0 },
                            { "type": "pointerUp", "button": 0 },
                            { "type": "pointerDown", "button": 0 },
                            { "type": "pointerUp", "button": 0 }
                        ]
                    }]
                });
                let _ = self.post(cx, "/actions", actions).await?;
            }
            ClickKind::Right => {
                let actions = json!({
                    "actions": [{
                        "type": "pointer",
                        "id": "mouse",
                        "parameters": { "pointerType": "mouse" },
                        "actions": [
                            { "type": "pointerMove", "origin": Self::elem_arg(el), "x": 0, "y": 0 },
                            { "type": "pointerDown", "button": 2 },
                            { "type": "pointerUp", "button": 2 }
                        ]
                    }]
                });
                let _ = self.post(cx, "/actions", actions).await?;
            }
        }
        Ok(())
    }

    async fn hover(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        let actions = json!({
            "actions": [{
                "type": "pointer",
                "id": "mouse",
                "parameters": { "pointerType": "mouse" },
                "actions": [
                    { "type": "pointerMove", "origin": Self::elem_arg(el), "x": 0, "y": 0 }
                ]
            }]
        });
        let _ = self.post(cx, "/actions", actions).await?;
        Ok(())
    }

    async fn type_text(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        text: &str,
    ) -> Result<(), DriverError> {
        let _ = self
            .post(
                cx,
                &format!("/element/{}/value", el.0),
                json!({ "text": text }),
            )
            .await?;
        Ok(())
    }

    async fn clear(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        let _ = self
            .post(cx, &format!("/element/{}/clear", el.0), json!({}))
            .await?;
        Ok(())
    }

    async fn press_key(&self, cx: &CallCtx, key: &KeyPress) -> Result<(), DriverError> {
        let mods = modifier_keys(key);
        let k = wd_key(&key.key);
        let mut seq = Vec::new();
        for m in &mods {
            seq.push(json!({ "type": "keyDown", "value": m }));
        }
        seq.push(json!({ "type": "keyDown", "value": k }));
        seq.push(json!({ "type": "keyUp", "value": k }));
        for m in mods.iter().rev() {
            seq.push(json!({ "type": "keyUp", "value": m }));
        }
        let _ = self
            .post(
                cx,
                "/actions",
                json!({ "actions": [{ "type": "key", "id": "keyboard", "actions": seq }] }),
            )
            .await?;
        Ok(())
    }

    async fn select_option(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        value_or_label: &str,
    ) -> Result<(), DriverError> {
        const SCRIPT: &str = r#"
        const sel = arguments[0], want = arguments[1];
        if (!sel || sel.tagName !== 'SELECT') return false;
        for (const opt of Array.from(sel.options)) {
            if (opt.value === want || (opt.textContent || '').trim() === want) {
                sel.value = opt.value;
                sel.dispatchEvent(new Event('input', { bubbles: true }));
                sel.dispatchEvent(new Event('change', { bubbles: true }));
                return true;
            }
        }
        return false;
        "#;
        let ok = self
            .post(
                cx,
                "/execute/sync",
                json!({ "script": SCRIPT, "args": [Self::elem_arg(el), value_or_label] }),
            )
            .await?
            .as_bool()
            .unwrap_or(false);
        if !ok {
            return Err(DriverError::NotFound);
        }
        Ok(())
    }

    async fn set_checked(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        checked: bool,
    ) -> Result<(), DriverError> {
        const SCRIPT: &str = r#"
        const el = arguments[0], want = arguments[1];
        if (!el || el.tagName !== 'INPUT' || (el.type !== 'checkbox' && el.type !== 'radio')) {
            return 'not_checkable';
        }
        if (el.checked !== want) el.click();
        return 'ok';
        "#;
        let res = self
            .post(
                cx,
                "/execute/sync",
                json!({ "script": SCRIPT, "args": [Self::elem_arg(el), checked] }),
            )
            .await?;
        if res.as_str() == Some("not_checkable") {
            return Err(DriverError::Unsupported("not checkable".into()));
        }
        Ok(())
    }

    async fn upload(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        paths: &[String],
    ) -> Result<(), DriverError> {
        let joined = paths.join("\n");
        let _ = self
            .post(
                cx,
                &format!("/element/{}/value", el.0),
                json!({ "text": joined }),
            )
            .await?;
        Ok(())
    }

    async fn scroll_into_view(&self, cx: &CallCtx, el: &ElementRef) -> Result<(), DriverError> {
        let _ = self
            .post(
                cx,
                "/execute/sync",
                json!({ "script": "arguments[0].scrollIntoView({block:'center',inline:'center'});", "args": [Self::elem_arg(el)] }),
            )
            .await?;
        Ok(())
    }

    async fn describe(&self, cx: &CallCtx, el: &ElementRef) -> Result<ElementInfo, DriverError> {
        const SCRIPT: &str = r#"
        const el = arguments[0];
        const st = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        const visible = st.visibility !== 'hidden' && st.display !== 'none' && (r.width > 0 || r.height > 0);
        return {
            visible,
            enabled: !el.disabled,
            text: (el.innerText || el.textContent || '').trim(),
            value: ('value' in el && el.value !== undefined) ? String(el.value) : null,
            checked: (el.tagName === 'INPUT' && (el.type === 'checkbox' || el.type === 'radio')) ? !!el.checked : null
        };
        "#;
        let v = self
            .post(
                cx,
                "/execute/sync",
                json!({ "script": SCRIPT, "args": [Self::elem_arg(el)] }),
            )
            .await?;
        Ok(ElementInfo {
            visible: v.get("visible").and_then(Value::as_bool).unwrap_or(false),
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            text: v
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            value: v.get("value").and_then(Value::as_str).map(str::to_owned),
            checked: v.get("checked").and_then(Value::as_bool),
        })
    }

    async fn attribute(
        &self,
        cx: &CallCtx,
        el: &ElementRef,
        name: &str,
    ) -> Result<Option<String>, DriverError> {
        let v = self
            .get(cx, &format!("/element/{}/attribute/{name}", el.0))
            .await?;
        Ok(v.as_str().map(str::to_owned))
    }

    async fn dom_snippet(&self, cx: &CallCtx, el: &ElementRef) -> Result<String, DriverError> {
        let v = self
            .post(
                cx,
                "/execute/sync",
                json!({ "script": "return (arguments[0].outerHTML || '').slice(0, 2000);", "args": [Self::elem_arg(el)] }),
            )
            .await?;
        Ok(v.as_str().unwrap_or_default().to_owned())
    }

    async fn switch_frame(&self, cx: &CallCtx, to: FrameTarget) -> Result<(), DriverError> {
        match to {
            FrameTarget::Top => {
                let _ = self.post(cx, "/frame", json!({ "id": null })).await?;
            }
            FrameTarget::Parent => {
                let _ = self.post(cx, "/frame/parent", json!({})).await?;
            }
            FrameTarget::Element(el) => {
                let _ = self
                    .post(cx, "/frame", json!({ "id": Self::elem_arg(&el) }))
                    .await?;
            }
        }
        Ok(())
    }

    async fn switch_tab(&self, cx: &CallCtx, to: TabTarget) -> Result<(), DriverError> {
        let handles: Vec<String> = self
            .get(cx, "/window/handles")
            .await?
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let target = match to {
            TabTarget::Index(i) => handles.get(i).cloned(),
            TabTarget::Latest => handles.last().cloned(),
            TabTarget::UrlContains(needle) => {
                let mut found = None;
                for h in handles {
                    let _ = self.post(cx, "/window", json!({ "handle": h })).await?;
                    if self.current_url(cx).await?.contains(&needle) {
                        found = Some(h);
                        break;
                    }
                }
                found
            }
        };
        let Some(handle) = target else {
            return Err(DriverError::NotFound);
        };
        let _ = self
            .post(cx, "/window", json!({ "handle": handle }))
            .await?;
        Ok(())
    }

    async fn arm_dialog(
        &self,
        cx: &CallCtx,
        accept: bool,
        prompt_text: Option<String>,
    ) -> Result<(), DriverError> {
        if let Some(text) = prompt_text {
            let _ = self.post(cx, "/alert/text", json!({ "text": text })).await;
        }
        let endpoint = if accept {
            "/alert/accept"
        } else {
            "/alert/dismiss"
        };
        let _ = self.post(cx, endpoint, json!({})).await;
        Ok(())
    }

    async fn wait_network_idle(&self, cx: &CallCtx, quiet: Duration) -> Result<(), DriverError> {
        // ponytail: W3C WebDriver lacks CDP Network event streams; wait `quiet` capped by `cx.deadline`.
        let wait = quiet.min(cx.deadline);
        tokio::select! {
            () = cx.cancel.cancelled() => Err(DriverError::Cancelled),
            () = tokio::time::sleep(wait) => Ok(()),
        }
    }

    async fn set_value_mask(&self, cx: &CallCtx, values: &[String]) -> Result<(), DriverError> {
        let all = self
            .post(
                cx,
                "/execute/sync",
                json!({ "script": MASK_SCRIPT, "args": [agent::SOURCE, values] }),
            )
            .await?;
        // An error makes the engine drop the screenshot rather than leak a secret.
        if !values.is_empty() && all.as_bool() != Some(true) {
            return Err(DriverError::Unsupported(
                "cannot mask secrets in every frame".into(),
            ));
        }
        Ok(())
    }

    async fn screenshot_png_base64(&self, cx: &CallCtx) -> Result<String, DriverError> {
        let v = self.get(cx, "/screenshot").await?;
        Ok(v.as_str().unwrap_or_default().to_owned())
    }

    async fn close(&self, cx: &CallCtx) -> Result<(), DriverError> {
        let _ = self.delete(cx, "").await;
        Ok(())
    }

    async fn evaluate_js(
        &self,
        cx: &CallCtx,
        expr: &str,
        arg: Option<Value>,
    ) -> Result<Value, DriverError> {
        const MAX_EVAL_BYTES: usize = 64 * 1024;
        let script = "const __src = arguments[0]; const __arg = arguments[1]; const __fn = (0, eval)('(' + __src + ')'); const __res = typeof __fn === 'function' ? __fn(__arg) : __fn; return __res === undefined ? null : __res;";
        let val = self
            .post(
                cx,
                "/execute/sync",
                json!({
                    "script": script,
                    "args": [expr, arg.unwrap_or(Value::Null)],
                }),
            )
            .await?;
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
