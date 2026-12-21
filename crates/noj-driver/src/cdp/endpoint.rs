//! Resolves a user-supplied endpoint to a browser WebSocket URL (loopback only).

use super::CdpError;
use serde_json::Value;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const MAX_RESPONSE: u64 = 1024 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);

/// `ws://` URLs pass through; `http://host:port` asks `/json/version`.
pub async fn resolve(endpoint: &str) -> Result<String, CdpError> {
    if let Some(rest) = endpoint.strip_prefix("ws://") {
        authority(rest)?;
        return Ok(endpoint.to_owned());
    }
    let rest = endpoint
        .strip_prefix("http://")
        .ok_or_else(|| CdpError::Protocol(format!("unsupported endpoint scheme: {endpoint}")))?;
    let (host, port) = authority(rest)?;
    let body = tokio::time::timeout(HTTP_TIMEOUT, get_version(&host, port))
        .await
        .map_err(|_| CdpError::Timeout)??;
    let v: Value = serde_json::from_str(&body).map_err(|e| CdpError::Protocol(e.to_string()))?;
    let ws = v
        .get("webSocketDebuggerUrl")
        .and_then(Value::as_str)
        .ok_or_else(|| CdpError::Protocol("no webSocketDebuggerUrl".into()))?;
    let ws_rest = ws
        .strip_prefix("ws://")
        .ok_or_else(|| CdpError::Protocol("unexpected websocket url scheme".to_owned()))?;
    authority(ws_rest)?;
    Ok(ws.to_owned())
}

/// Splits `host[:port][/path]`, enforcing loopback. Returns (host, port).
fn authority(rest: &str) -> Result<(String, u16), CdpError> {
    let auth = rest.split('/').next().unwrap_or_default();
    let (host, port) = match auth.strip_prefix('[') {
        Some(r) => {
            let (h, p) = r
                .split_once(']')
                .ok_or_else(|| CdpError::Protocol("bad host".into()))?;
            (format!("[{h}]"), p.strip_prefix(':'))
        }
        None => match auth.split_once(':') {
            Some((h, p)) => (h.to_owned(), Some(p)),
            None => (auth.to_owned(), None),
        },
    };
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
        return Err(CdpError::NotLoopback(host));
    }
    let port = match port {
        Some(p) => p
            .parse()
            .map_err(|_| CdpError::Protocol(format!("bad port: {p}")))?,
        None => 80,
    };
    Ok((host, port))
}

async fn get_version(host: &str, port: u16) -> Result<String, CdpError> {
    let io = |e: std::io::Error| CdpError::Io(e.to_string());
    let connect_host = host.trim_matches(['[', ']']);
    let mut s = TcpStream::connect((connect_host, port)).await.map_err(io)?;
    // Chrome answers HTTP/1.0 with an empty reply and keeps an HTTP/1.1 socket open after the
    // body, so read the headers and then exactly Content-Length bytes (EOF when absent).
    let req =
        format!("GET /json/version HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.map_err(io)?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let (head_end, content_length) = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase();
            let cl = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok());
            break (i + 4, cl);
        }
        if buf.len() as u64 > MAX_RESPONSE {
            return Err(CdpError::Protocol("response too large".into()));
        }
        let n = s.read(&mut chunk).await.map_err(io)?;
        if n == 0 {
            return Err(CdpError::Protocol("malformed http response".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    if content_length.is_some_and(|cl| cl as u64 > MAX_RESPONSE) {
        return Err(CdpError::Protocol("response too large".into()));
    }
    while content_length.is_none_or(|cl| buf.len() - head_end < cl) {
        if buf.len() as u64 > MAX_RESPONSE {
            return Err(CdpError::Protocol("response too large".into()));
        }
        let n = s.read(&mut chunk).await.map_err(io)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8(buf).map_err(|e| CdpError::Protocol(e.to_string()))?;
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| CdpError::Protocol("malformed http response".into()))?;
    let status = head.lines().next().unwrap_or_default();
    if status.split(' ').nth(1) != Some("200") {
        return Err(CdpError::Protocol(format!("unexpected status: {status}")));
    }
    Ok(body.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use tokio::net::TcpListener;

    async fn serve(reply: Vec<u8>) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut b = [0u8; 1024];
            let n = s.read(&mut b).await.unwrap();
            assert!(String::from_utf8_lossy(&b[..n]).starts_with("GET /json/version "));
            let _ = s.write_all(&reply).await;
        });
        port
    }

    fn ok(body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    #[tokio::test]
    async fn ws_passes_through_and_http_resolves() {
        assert_eq!(
            resolve("ws://127.0.0.1:1/devtools/browser/x")
                .await
                .unwrap(),
            "ws://127.0.0.1:1/devtools/browser/x"
        );
        let p = serve(ok(
            r#"{"webSocketDebuggerUrl":"ws://127.0.0.1:9/devtools/browser/abc"}"#,
        ))
        .await;
        assert_eq!(
            resolve(&format!("http://localhost:{p}")).await.unwrap(),
            "ws://127.0.0.1:9/devtools/browser/abc"
        );
    }

    #[tokio::test]
    async fn non_loopback_is_rejected() {
        for e in [
            "http://example.com:9222",
            "ws://10.0.0.5:9222/x",
            "http://127.0.0.1.evil.com:1",
        ] {
            assert!(
                matches!(resolve(e).await, Err(CdpError::NotLoopback(_))),
                "{e}"
            );
        }
        let p = serve(ok(r#"{"webSocketDebuggerUrl":"ws://evil.example:9/x"}"#)).await;
        assert!(matches!(
            resolve(&format!("http://127.0.0.1:{p}")).await,
            Err(CdpError::NotLoopback(_))
        ));
        assert_eq!(
            authority("[::1]:9222/x").unwrap(),
            ("[::1]".to_owned(), 9222)
        );
    }

    #[tokio::test]
    async fn bad_replies_are_errors() {
        let p = serve(b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec()).await;
        assert!(matches!(
            resolve(&format!("http://127.0.0.1:{p}")).await,
            Err(CdpError::Protocol(_))
        ));
        let p = serve(ok("{}")).await;
        assert!(matches!(
            resolve(&format!("http://127.0.0.1:{p}")).await,
            Err(CdpError::Protocol(_))
        ));
        let mut big = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
        big.resize(2 * 1024 * 1024, b'x');
        let p = serve(big).await;
        assert!(matches!(
            resolve(&format!("http://127.0.0.1:{p}")).await,
            Err(CdpError::Protocol(_))
        ));
        assert!(matches!(
            resolve("ftp://127.0.0.1").await,
            Err(CdpError::Protocol(_))
        ));
    }
}
