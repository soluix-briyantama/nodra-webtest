#![cfg(feature = "webdriver")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use noj_core::profile::BrowserKind;
use noj_core::testcase::Locator;
use noj_core::workspace::Profile;
use noj_driver::port::{BrowserDriver, CallCtx, ClickKind};
use noj_driver::webdriver::{detect_webdriver_binary, WebDriverDriver};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct MockState {
    url: String,
    typed: String,
    clicked: bool,
    closed: bool,
    script_body: Value,
    script_result: Value,
}

async fn start_mock_webdriver() -> (u16, Arc<Mutex<MockState>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(MockState::default()));
    let st = state.clone();

    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let st = st.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let len = String::from_utf8_lossy(&buf[..end])
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if buf.len() >= end + 4 + len {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&buf);
                let first = req.lines().next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("");
                let body: Value = serde_json::from_str(body_str).unwrap_or(Value::Null);

                let resp_val = match (method, path) {
                    ("POST", "/session") => json!({ "value": { "sessionId": "sess-1" } }),
                    ("POST", "/session/sess-1/url") => {
                        st.lock().unwrap().url = body["url"].as_str().unwrap_or("").to_owned();
                        json!({ "value": null })
                    }
                    ("GET", "/session/sess-1/url") => {
                        let u = st.lock().unwrap().url.clone();
                        json!({ "value": u })
                    }
                    ("GET", "/session/sess-1/title") => json!({ "value": "Mock Firefox Page" }),
                    ("POST", "/session/sess-1/elements") => json!({
                        "value": [{ "element-6066-11e4-a52e-4f735466cecf": "el-42" }]
                    }),
                    ("POST", "/session/sess-1/element/el-42/click") => {
                        st.lock().unwrap().clicked = true;
                        json!({ "value": null })
                    }
                    ("POST", "/session/sess-1/element/el-42/value") => {
                        st.lock().unwrap().typed = body["text"].as_str().unwrap_or("").to_owned();
                        json!({ "value": null })
                    }
                    ("GET", "/session/sess-1/screenshot") => json!({ "value": "iVBORw0KGgo=" }),
                    ("POST", "/session/sess-1/execute/sync") => {
                        let mut s = st.lock().unwrap();
                        s.script_body = body;
                        json!({ "value": s.script_result })
                    }
                    ("DELETE", "/session/sess-1") => {
                        st.lock().unwrap().closed = true;
                        json!({ "value": null })
                    }
                    _ => json!({ "value": null }),
                };

                let body_bytes = serde_json::to_vec(&resp_val).unwrap();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body_bytes.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(&body_bytes).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    (port, state)
}

fn cx() -> CallCtx {
    CallCtx {
        deadline: Duration::from_secs(2),
        cancel: CancellationToken::new(),
    }
}

#[tokio::test]
async fn webdriver_loopback_protocol_round_trip() {
    let (port, state) = start_mock_webdriver().await;
    let driver = WebDriverDriver::connect_loopback(
        port,
        BrowserKind::Firefox,
        &Profile::default(),
        "data-testid".into(),
    )
    .await
    .unwrap();

    let caps = driver.capabilities();
    assert!(!caps.console_capture);
    assert!(!caps.network_capture);
    assert!(!caps.recording);

    driver
        .navigate(&cx(), "https://example.local/login")
        .await
        .unwrap();
    assert_eq!(
        driver.current_url(&cx()).await.unwrap(),
        "https://example.local/login"
    );
    assert_eq!(driver.title(&cx()).await.unwrap(), "Mock Firefox Page");

    let loc: Locator = serde_json::from_value(json!({"kind": "css", "selector": "#btn"})).unwrap();
    let m = driver.query(&cx(), &loc).await.unwrap();
    assert_eq!(m.count, 1);
    let el = m.element.unwrap();
    assert_eq!(el.0, "el-42");

    driver.click(&cx(), &el, ClickKind::Single).await.unwrap();
    driver.type_text(&cx(), &el, "hello").await.unwrap();
    let shot = driver.screenshot_png_base64(&cx()).await.unwrap();
    assert_eq!(shot, "iVBORw0KGgo=");
    driver.close(&cx()).await.unwrap();

    let st = state.lock().unwrap();
    assert!(st.clicked);
    assert_eq!(st.typed, "hello");
    assert!(st.closed);
}

#[tokio::test]
async fn value_mask_runs_agent_and_fails_closed() {
    let (port, state) = start_mock_webdriver().await;
    let driver = WebDriverDriver::connect_loopback(
        port,
        BrowserKind::Firefox,
        &Profile::default(),
        "data-testid".into(),
    )
    .await
    .unwrap();
    let secrets = ["S3cr3t".to_owned()];

    state.lock().unwrap().script_result = json!(true);
    driver.set_value_mask(&cx(), &secrets).await.unwrap();
    let args = state.lock().unwrap().script_body["args"].clone();
    assert!(args[0].as_str().unwrap().contains("maskValues"));
    assert_eq!(args[1], json!(["S3cr3t"]));

    state.lock().unwrap().script_result = json!(false);
    assert!(driver.set_value_mask(&cx(), &secrets).await.is_err());
    driver.set_value_mask(&cx(), &[]).await.unwrap();
}

#[test]
fn safari_on_non_macos_returns_actionable_error() {
    if !cfg!(target_os = "macos") {
        let err = detect_webdriver_binary(BrowserKind::Safari).unwrap_err();
        assert!(err.to_string().contains("macOS"));
    }
}
