//! WebSocket bridge to the helper extension.
//!
//! Listens on 127.0.0.1 only and accepts a single client whose `Origin` is exactly the helper's
//! extension origin. A newer connection replaces the older one.

use crate::clock::ClockTick;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;

pub const HELPER_PORT: u16 = 47321;

/// The helper's fixed extension ID (derived from the `key` in `helper/manifest.json`; set in Task 9).
pub const HELPER_EXTENSION_ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

pub fn helper_origin() -> String {
    format!("chrome-extension://{HELPER_EXTENSION_ID}")
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperMsg {
    Hello { protocol: u32 },
    Subtitles { movie_id: String, lang: String, format: String, body: String },
    NoSubtitles { movie_id: String, reason: String },
    Clock(ClockTick),
}

#[derive(Debug, Clone, PartialEq)]
pub enum BridgeEvent {
    Connected,
    Disconnected,
    Msg(HelperMsg),
}

/// App → helper: which subtitle language to prefer.
pub fn config_msg(target_lang: &str) -> String {
    let lang = serde_json::to_string(target_lang).expect("string serializes");
    format!(r#"{{"type":"config","target_lang":{lang}}}"#)
}

/// A client must finish the WebSocket handshake within this time.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn serve(
    listener: TcpListener,
    allowed_origin: String,
    tx: mpsc::UnboundedSender<BridgeEvent>,
    outbound: watch::Receiver<String>,
) -> std::io::Result<()> {
    // Handshakes run in their own tasks so a stalled client cannot block the helper; only a
    // client that passed the origin check replaces the current session.
    let (ready_tx, mut ready_rx) = mpsc::unbounded_channel();
    let mut current: Option<JoinHandle<()>> = None;
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let (ready_tx, origin) = (ready_tx.clone(), allowed_origin.clone());
                tokio::spawn(async move {
                    if let Ok(Some(ws)) = tokio::time::timeout(HANDSHAKE_TIMEOUT, handshake(stream, &origin)).await {
                        let _ = ready_tx.send(ws);
                    }
                });
            }
            Some(ws) = ready_rx.recv() => {
                if let Some(old) = current.take() {
                    old.abort();
                }
                current = Some(tokio::spawn(handle(ws, tx.clone(), outbound.clone())));
            }
        }
    }
}

async fn handshake(
    stream: TcpStream,
    allowed_origin: &str,
) -> Option<tokio_tungstenite::WebSocketStream<TcpStream>> {
    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if origin == Some(allowed_origin) {
            Ok(resp)
        } else {
            log::warn!("bridge: rejected connection from origin {origin:?}");
            let mut forbidden = ErrorResponse::new(Some("forbidden".into()));
            *forbidden.status_mut() = StatusCode::FORBIDDEN;
            Err(forbidden)
        }
    };
    tokio_tungstenite::accept_hdr_async(stream, check).await.ok()
}

async fn handle(
    ws: tokio_tungstenite::WebSocketStream<TcpStream>,
    tx: mpsc::UnboundedSender<BridgeEvent>,
    mut outbound: watch::Receiver<String>,
) {
    let (mut sink, mut stream) = ws.split();
    let _ = tx.send(BridgeEvent::Connected);
    let first = outbound.borrow_and_update().clone();
    if !first.is_empty() && sink.send(Message::text(first)).await.is_err() {
        let _ = tx.send(BridgeEvent::Disconnected);
        return;
    }
    loop {
        tokio::select! {
            msg = stream.next() => match msg {
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<HelperMsg>(&text) {
                    Ok(m) => { let _ = tx.send(BridgeEvent::Msg(m)); }
                    Err(e) => log::warn!("bridge: skipping malformed message: {e}"),
                },
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            },
            changed = outbound.changed() => {
                if changed.is_err() { continue; }
                let next = outbound.borrow_and_update().clone();
                if sink.send(Message::text(next)).await.is_err() { break; }
            }
        }
    }
    let _ = tx.send(BridgeEvent::Disconnected);
}
