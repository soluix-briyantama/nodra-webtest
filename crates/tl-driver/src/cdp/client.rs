//! Multiplexed CDP client over one WebSocket.

use super::CdpError;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::{broadcast, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tokio_util::sync::CancellationToken;

type Sink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, Message>;
type Reply = Result<Value, CdpError>;
const EVENT_CAPACITY: usize = 16384;
const MAX_MESSAGE: usize = 128 * 1024 * 1024;

/// A protocol event (a message without `id`).
#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub session_id: Option<String>,
    pub method: String,
    pub params: Value,
}

struct Shared {
    /// `None` once the connection is closed.
    pending: Mutex<Option<HashMap<u64, oneshot::Sender<Reply>>>>,
    events: broadcast::Sender<CdpEvent>,
}

impl Shared {
    fn close(&self) {
        let drained = self.pending.lock().ok().and_then(|mut p| p.take());
        for (_, tx) in drained.into_iter().flatten() {
            let _ = tx.send(Err(CdpError::Closed));
        }
    }
    fn forget(&self, id: u64) {
        if let Ok(mut p) = self.pending.lock() {
            if let Some(m) = p.as_mut() {
                m.remove(&id);
            }
        }
    }
}

pub struct CdpClient {
    shared: Arc<Shared>,
    sink: tokio::sync::Mutex<Sink>,
    next_id: AtomicU64,
    reader: JoinHandle<()>,
}

impl Drop for CdpClient {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl CdpClient {
    pub async fn connect(ws_url: &str) -> Result<Self, CdpError> {
        let (ws, _) = tokio_tungstenite::connect_async_with_config(
            ws_url,
            Some(
                tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
                    .max_message_size(Some(MAX_MESSAGE)),
            ),
            false,
        )
        .await
        .map_err(|e| CdpError::Io(e.to_string()))?;
        let (sink, mut stream) = ws.split();
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let shared = Arc::new(Shared {
            pending: Mutex::new(Some(HashMap::new())),
            events,
        });
        let s = Arc::clone(&shared);
        let reader = tokio::spawn(async move {
            while let Some(Ok(msg)) = stream.next().await {
                match msg {
                    Message::Text(t) => dispatch(&s, t.as_str()),
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            s.close();
        });
        Ok(Self {
            shared,
            sink: tokio::sync::Mutex::new(sink),
            next_id: AtomicU64::new(1),
            reader,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CdpEvent> {
        self.shared.events.subscribe()
    }

    /// Sends one command and awaits its reply, the deadline or cancellation.
    pub async fn call(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        deadline: Duration,
        cancel: &CancellationToken,
    ) -> Result<Value, CdpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut p = self.shared.pending.lock().map_err(|_| CdpError::Closed)?;
            p.as_mut().ok_or(CdpError::Closed)?.insert(id, tx);
        }
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let (Some(s), Some(o)) = (session, msg.as_object_mut()) {
            o.insert("sessionId".into(), Value::String(s.into()));
        }
        let text = msg.to_string();
        let work = async {
            self.sink
                .lock()
                .await
                .send(Message::text(text))
                .await
                .map_err(|_| CdpError::Closed)?;
            rx.await.map_err(|_| CdpError::Closed)?
        };
        let out = tokio::select! {
            r = work => r,
            () = tokio::time::sleep(deadline) => Err(CdpError::Timeout),
            () = cancel.cancelled() => Err(CdpError::Cancelled),
        };
        if out.is_err() {
            self.shared.forget(id);
        }
        out
    }
}

fn dispatch(s: &Shared, text: &str) {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return;
    };
    if let Some(id) = v.get("id").and_then(Value::as_u64) {
        let reply = match v.get("error") {
            Some(e) => Err(CdpError::Remote {
                code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            }),
            None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
        };
        let tx = s
            .pending
            .lock()
            .ok()
            .and_then(|mut p| p.as_mut()?.remove(&id));
        if let Some(tx) = tx {
            let _ = tx.send(reply);
        }
    } else if let Some(method) = v.get("method").and_then(Value::as_str) {
        // A send error only means nobody subscribes.
        let _ = s.events.send(CdpEvent {
            session_id: v
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            method: method.to_owned(),
            params: v.get("params").cloned().unwrap_or(Value::Null),
        });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use tokio::net::TcpListener;

    /// Stub server: `script` gets each inbound text and the outbound sender.
    async fn stub<F>(script: F) -> String
    where
        F: Fn(Value, &tokio::sync::mpsc::UnboundedSender<String>) + Send + 'static,
    {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(s).await.unwrap();
            let (mut w, mut r) = ws.split();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            tokio::spawn(async move {
                while let Some(m) = rx.recv().await {
                    if m == "__close" {
                        let _ = w.close().await;
                        break;
                    }
                    if w.send(Message::text(m)).await.is_err() {
                        break;
                    }
                }
            });
            while let Some(Ok(Message::Text(t))) = r.next().await {
                script(serde_json::from_str(t.as_str()).unwrap(), &tx);
            }
        });
        url
    }

    const D: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn out_of_order_replies_reach_their_callers() {
        let held = Mutex::new(None::<Value>);
        let url = stub(move |m, tx| {
            let mut h = held.lock().unwrap();
            if m["method"] == "slow" {
                *h = Some(m);
            } else {
                tx.send(json!({"id": m["id"], "result": {"m": "fast"}}).to_string())
                    .unwrap();
                if let Some(s) = h.take() {
                    tx.send(json!({"id": s["id"], "result": {"m": "slow"}}).to_string())
                        .unwrap();
                }
            }
        })
        .await;
        let c = CdpClient::connect(&url).await.unwrap();
        let cancel = CancellationToken::new();
        let (a, b) = tokio::join!(c.call(None, "slow", json!({}), D, &cancel), async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            c.call(Some("s1"), "fast", json!({}), D, &cancel).await
        });
        assert_eq!(a.unwrap()["m"], "slow");
        assert_eq!(b.unwrap()["m"], "fast");
    }

    #[tokio::test]
    async fn events_are_delivered_with_session_id() {
        let url = stub(|m, tx| {
            tx.send(json!({"method": "Page.x", "params": {"a": 1}, "sessionId": "S"}).to_string())
                .unwrap();
            tx.send(json!({"id": m["id"], "result": {}}).to_string())
                .unwrap();
        })
        .await;
        let c = CdpClient::connect(&url).await.unwrap();
        let mut rx = c.subscribe();
        c.call(None, "go", json!({}), D, &CancellationToken::new())
            .await
            .unwrap();
        let e = rx.recv().await.unwrap();
        assert_eq!(
            (e.method.as_str(), e.session_id.as_deref(), &e.params["a"]),
            ("Page.x", Some("S"), &json!(1))
        );
    }

    #[tokio::test]
    async fn remote_error_is_mapped() {
        let url = stub(|m, tx| {
            tx.send(
                json!({"id": m["id"], "error": {"code": -32000, "message": "nope"}}).to_string(),
            )
            .unwrap();
        })
        .await;
        let c = CdpClient::connect(&url).await.unwrap();
        let r = c
            .call(None, "x", json!({}), D, &CancellationToken::new())
            .await;
        assert_eq!(
            r,
            Err(CdpError::Remote {
                code: -32000,
                message: "nope".into()
            })
        );
    }

    #[tokio::test]
    async fn timeout_and_cancel() {
        let url = stub(|_, _| {}).await;
        let c = CdpClient::connect(&url).await.unwrap();
        let cancel = CancellationToken::new();
        let r = c
            .call(None, "x", json!({}), Duration::from_millis(50), &cancel)
            .await;
        assert_eq!(r, Err(CdpError::Timeout));
        cancel.cancel();
        let r = c.call(None, "x", json!({}), D, &cancel).await;
        assert_eq!(r, Err(CdpError::Cancelled));
        assert_eq!(c.shared.pending.lock().unwrap().as_ref().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn closed_connection_fails_pending_and_later_calls() {
        let url = stub(|_, tx| tx.send("__close".into()).unwrap()).await;
        let c = CdpClient::connect(&url).await.unwrap();
        let cancel = CancellationToken::new();
        assert_eq!(
            c.call(None, "x", json!({}), D, &cancel).await,
            Err(CdpError::Closed)
        );
        assert_eq!(
            c.call(None, "y", json!({}), D, &cancel).await,
            Err(CdpError::Closed)
        );
    }

    #[tokio::test]
    async fn drop_stops_the_reader() {
        let url = stub(|_, _| {}).await;
        let c = CdpClient::connect(&url).await.unwrap();
        let shared = Arc::clone(&c.shared);
        drop(c);
        // Reader task held the other Arc; once aborted only ours remains.
        tokio::time::timeout(D, async {
            while Arc::strong_count(&shared) > 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
}
