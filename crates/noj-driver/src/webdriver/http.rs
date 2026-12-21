//! Loopback-only (`127.0.0.1`) HTTP/1.1 JSON client for W3C WebDriver (SEC-23 compliant).
use std::time::Duration;

use serde_json::Value;
use noj_core::run::DriverError;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::port::CallCtx;

/// Minimal HTTP/1.1 client bound strictly to `127.0.0.1:<port>`.
#[derive(Debug, Clone)]
pub struct WebDriverHttp {
    port: u16,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Value,
}

impl WebDriverHttp {
    pub fn new(port: u16) -> Self {
        Self { port }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub async fn request(
        &self,
        cx: &CallCtx,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<HttpResponse, DriverError> {
        let fut = self.request_raw(method, path, body);
        let timeout = cx.deadline.max(Duration::from_millis(50));
        tokio::select! {
            () = cx.cancel.cancelled() => Err(DriverError::Cancelled),
            res = tokio::time::timeout(timeout, fut) => match res {
                Ok(inner) => inner,
                Err(_) => Err(DriverError::Timeout),
            }
        }
    }

    pub async fn request_with_timeout(
        &self,
        timeout: Duration,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<HttpResponse, DriverError> {
        match tokio::time::timeout(timeout, self.request_raw(method, path, body)).await {
            Ok(inner) => inner,
            Err(_) => Err(DriverError::Timeout),
        }
    }

    async fn request_raw(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<HttpResponse, DriverError> {
        let addr = format!("127.0.0.1:{}", self.port);
        let mut stream = TcpStream::connect(&addr).await.map_err(|e| {
            DriverError::Protocol(format!("WebDriver connect failed ({addr}): {e}"))
        })?;

        let payload = match body {
            Some(v) => serde_json::to_vec(v)
                .map_err(|e| DriverError::Protocol(format!("JSON encode failed: {e}")))?,
            None => Vec::new(),
        };
        let req = if body.is_some() {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                self.port,
                payload.len()
            )
        } else {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
                self.port
            )
        };

        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| DriverError::Protocol(format!("WebDriver write failed: {e}")))?;
        if !payload.is_empty() {
            stream
                .write_all(&payload)
                .await
                .map_err(|e| DriverError::Protocol(format!("WebDriver write body failed: {e}")))?;
        }
        stream
            .flush()
            .await
            .map_err(|e| DriverError::Protocol(format!("WebDriver flush failed: {e}")))?;

        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .map_err(|e| DriverError::Protocol(format!("WebDriver read failed: {e}")))?;

        parse_http_response(&raw)
    }
}

fn parse_http_response(raw: &[u8]) -> Result<HttpResponse, DriverError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| DriverError::Protocol("malformed HTTP response from WebDriver".into()))?;
    let head = std::str::from_utf8(&raw[..split])
        .map_err(|e| DriverError::Protocol(format!("non-UTF8 WebDriver headers: {e}")))?;
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| DriverError::Protocol("empty WebDriver status line".into()))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| DriverError::Protocol(format!("invalid HTTP status: {status_line}")))?;

    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }

    let body_raw = &raw[split + 4..];
    let body_bytes = if chunked {
        decode_chunked(body_raw)?
    } else {
        body_raw.to_vec()
    };

    let body = if body_bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body_bytes)
            .map_err(|e| DriverError::Protocol(format!("invalid JSON from WebDriver: {e}")))?
    };

    Ok(HttpResponse { status, body })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, DriverError> {
    let mut out = Vec::new();
    while let Some(pos) = data.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&data[..pos])
            .map_err(|e| DriverError::Protocol(format!("invalid chunk header: {e}")))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|e| DriverError::Protocol(format!("invalid chunk size '{size_str}': {e}")))?;
        data = &data[pos + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return Err(DriverError::Protocol("truncated chunked body".into()));
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

/// Maps a W3C WebDriver error payload (`{ "value": { "error": "...", "message": "..." } }`)
/// to `DriverError`.
pub fn map_wd_error(resp: &HttpResponse) -> DriverError {
    let err = resp
        .body
        .pointer("/value/error")
        .and_then(Value::as_str)
        .unwrap_or("unknown error");
    let msg = resp
        .body
        .pointer("/value/message")
        .and_then(Value::as_str)
        .unwrap_or("WebDriver command failed");
    match err {
        "no such element" => DriverError::NotFound,
        "stale element reference" => DriverError::Detached,
        "element click intercepted" => DriverError::Obscured,
        "element not interactable" => DriverError::NotActionable(msg.to_owned()),
        "timeout" | "script timeout" => DriverError::Timeout,
        "invalid session id" => DriverError::BrowserGone,
        "session not created" => {
            if msg.to_ascii_lowercase().contains("allow remote automation")
                || msg.to_ascii_lowercase().contains("safaridriver")
            {
                DriverError::Protocol(
                    "Run 'safaridriver --enable' once in Terminal to allow Safari WebDriver."
                        .into(),
                )
            } else {
                DriverError::Protocol(format!("WebDriver session not created: {msg}"))
            }
        }
        _ => DriverError::Protocol(format!("WebDriver {err} (HTTP {}): {msg}", resp.status)),
    }
}
