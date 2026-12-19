//! WebSocket bridge to the helper extension.
//!
//! Listens on 127.0.0.1 only and accepts a single client whose `Origin` is exactly one of the
//! helper's extension origins. A newer connection replaces the older one.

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

/// The ID of Subtrans Link loaded unpacked (derived from the `key` in `helper/manifest.json`).
pub const HELPER_EXTENSION_ID: &str = "iieikaiajnclkfifliffhodopbjipcbb";

/// The ID of Subtrans Link installed from the Chrome Web Store (the store assigns its own).
pub const STORE_EXTENSION_ID: &str = "mpfkljfjciobecokeiaafiodfnlmmkkg";

/// The origins the bridge accepts: Subtrans Link from the Web Store, or loaded unpacked.
pub fn helper_origins() -> Vec<String> {
    [STORE_EXTENSION_ID, HELPER_EXTENSION_ID].iter().map(|id| format!("chrome-extension://{id}")).collect()
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperMsg {
    /// `version`: the extension's manifest version (Subtrans Link 0.2.0 and later).
    Hello {
        protocol: u32,
        #[serde(default)]
        version: Option<String>,
    },
    Subtitles { movie_id: String, lang: String, format: String, body: String },
    NoSubtitles { movie_id: String, reason: String },
    Clock(ClockTick),
    /// Keepalive from the helper's service worker; consumed by the bridge, never forwarded.
    Ping,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BridgeEvent {
    Connected,
    Disconnected,
    Msg(HelperMsg),
}

/// App → helper: which subtitle language to prefer, and the Subtrans Link version this app was
/// built with (an unpacked helper of another version reloads itself from its folder).
pub fn config_msg(target_lang: &str) -> String {
    let lang = serde_json::to_string(target_lang).expect("string serializes");
    let link = serde_json::to_string(crate::LINK_VERSION).expect("string serializes");
    format!(r#"{{"type":"config","target_lang":{lang},"link_version":{link}}}"#)
}

/// A client must finish the WebSocket handshake within this time.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn serve(
    listener: TcpListener,
    allowed_origins: Vec<String>,
    tx: mpsc::UnboundedSender<BridgeEvent>,
    outbound: watch::Receiver<String>,
) -> std::io::Result<()> {
    // Handshakes run in their own tasks so a stalled client cannot block the helper; only a
    // client that passed the origin check replaces the current session.
    let (ready_tx, mut ready_rx) = mpsc::unbounded_channel();
    // Aborts the live session when `serve` returns or is cancelled, so the helper sees the close.
    let mut current = Session(None);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let (ready_tx, origins) = (ready_tx.clone(), allowed_origins.clone());
                tokio::spawn(async move {
                    if let Ok(Some(ws)) = tokio::time::timeout(HANDSHAKE_TIMEOUT, handshake(stream, &origins)).await {
                        let _ = ready_tx.send(ws);
                    }
                });
            }
            Some(ws) = ready_rx.recv() => {
                current.replace(tokio::spawn(handle(ws, tx.clone(), outbound.clone())));
            }
        }
    }
}

struct Session(Option<JoinHandle<()>>);

impl Session {
    /// The newest accepted client wins; the previous session is closed.
    fn replace(&mut self, task: JoinHandle<()>) {
        if let Some(old) = self.0.replace(task) {
            old.abort();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}

async fn handshake(
    stream: TcpStream,
    allowed_origins: &[String],
) -> Option<tokio_tungstenite::WebSocketStream<TcpStream>> {
    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if origin.is_some_and(|o| allowed_origins.iter().any(|a| a == o)) {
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
                    Ok(HelperMsg::Ping) => {}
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

#[cfg(test)]
mod tests {
    use base64::Engine;
    use sha2::{Digest, Sha256};

    /// Chrome's extension ID: the first 32 hex digits of sha256(public key DER), 0-f mapped to a-p.
    fn id_from_key(key_b64: &str) -> String {
        let der = base64::engine::general_purpose::STANDARD.decode(key_b64).unwrap();
        Sha256::digest(der)[..16]
            .iter()
            .flat_map(|b| [b >> 4, b & 0xf])
            .map(|n| (b'a' + n) as char)
            .collect()
    }

    #[test]
    fn keepalive_ping_is_a_known_message() {
        // The helper pings every 20 s so Chrome keeps its service worker (and the socket) alive
        // during a long pause; it must not be logged as malformed.
        let m: super::HelperMsg = serde_json::from_str(r#"{"type":"ping"}"#).expect("ping parses");
        assert_eq!(m, super::HelperMsg::Ping);
    }

    #[test]
    fn store_and_unpacked_extensions_are_allowed() {
        let origins = super::helper_origins();
        assert!(origins.contains(&"chrome-extension://mpfkljfjciobecokeiaafiodfnlmmkkg".to_string()));
        assert!(origins.contains(&format!("chrome-extension://{}", super::HELPER_EXTENSION_ID)));
    }

    #[test]
    fn extension_id_matches_helper_manifest_key() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../helper/manifest.json");
        let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(id_from_key(manifest["key"].as_str().unwrap()), super::HELPER_EXTENSION_ID);
    }
}
