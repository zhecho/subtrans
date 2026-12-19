use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use subtrans::bridge::{BridgeEvent, HelperMsg, config_msg, serve};
use subtrans::clock::ClockTick;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest, http::HeaderValue};

const ORIGIN: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
/// A second allowed extension (the app accepts the Web Store copy and the unpacked one).
const OTHER: &str = "chrome-extension://ponmlkjihgfedcbaponmlkjihgfedcba";

struct Harness {
    port: u16,
    rx: mpsc::UnboundedReceiver<BridgeEvent>,
    out: watch::Sender<String>,
}

async fn start() -> Harness {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::unbounded_channel();
    let (out, out_rx) = watch::channel(config_msg("bg"));
    tokio::spawn(serve(listener, vec![OTHER.to_string(), ORIGIN.to_string()], tx, out_rx));
    Harness { port, rx, out }
}

async fn connect(
    port: u16,
    origin: &str,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    tokio_tungstenite::tungstenite::Error,
> {
    let mut req = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    req.headers_mut().insert("Origin", HeaderValue::from_str(origin).unwrap());
    tokio_tungstenite::connect_async(req).await.map(|(ws, _)| ws)
}

async fn next_event(rx: &mut mpsc::UnboundedReceiver<BridgeEvent>) -> BridgeEvent {
    tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.expect("event timeout").expect("channel closed")
}

async fn next_text<S>(ws: &mut S) -> String
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let m = tokio::time::timeout(Duration::from_secs(3), ws.next()).await.expect("ws timeout").unwrap().unwrap();
        if let Message::Text(t) = m {
            return t.to_string();
        }
    }
}

#[tokio::test]
async fn accepts_helper_origin_and_forwards_messages() {
    let mut h = start().await;
    let mut ws = connect(h.port, ORIGIN).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Connected));
    ws.send(Message::text(r#"{"type":"hello","protocol":1}"#)).await.unwrap();
    ws.send(Message::text(
        r#"{"type":"clock","movie_id":"81","current_time_s":12.5,"playing":true,"rate":1.0}"#,
    ))
    .await
    .unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Msg(HelperMsg::Hello { protocol: 1, version: None })));
    match next_event(&mut h.rx).await {
        BridgeEvent::Msg(HelperMsg::Clock(c)) => assert_eq!(
            c,
            ClockTick { movie_id: "81".into(), current_time_s: 12.5, playing: true, rate: 1.0 }
        ),
        _ => panic!("expected clock"),
    }
}

#[tokio::test]
async fn accepts_every_allowed_extension() {
    let mut h = start().await;
    let _ws = connect(h.port, OTHER).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Connected));
}

#[tokio::test]
async fn rejects_foreign_origin() {
    let h = start().await;
    match connect(h.port, "https://evil.example").await {
        Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => assert_eq!(resp.status(), 403),
        Err(e) => panic!("unexpected error {e}"),
        Ok(_) => panic!("foreign origin accepted"),
    }
}

#[tokio::test]
async fn bad_json_is_skipped() {
    let mut h = start().await;
    let mut ws = connect(h.port, ORIGIN).await.unwrap();
    next_event(&mut h.rx).await;
    ws.send(Message::text("nonsense")).await.unwrap();
    ws.send(Message::text(r#"{"type":"hello","protocol":1}"#)).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Msg(HelperMsg::Hello { .. })));
}

#[tokio::test]
async fn disconnect_emits_event() {
    let mut h = start().await;
    let mut ws = connect(h.port, ORIGIN).await.unwrap();
    next_event(&mut h.rx).await;
    ws.close(None).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Disconnected));
}

#[tokio::test]
async fn reconnect_after_disconnect() {
    let mut h = start().await;
    let mut ws = connect(h.port, ORIGIN).await.unwrap();
    next_event(&mut h.rx).await;
    ws.close(None).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Disconnected));
    let mut ws2 = connect(h.port, ORIGIN).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Connected));
    ws2.send(Message::text(
        r#"{"type":"subtitles","movie_id":"81","lang":"en","format":"dfxp-ls-sdh","body":"<tt/>"}"#,
    ))
    .await
    .unwrap();
    match next_event(&mut h.rx).await {
        BridgeEvent::Msg(HelperMsg::Subtitles { movie_id, lang, .. }) => assert_eq!((movie_id.as_str(), lang.as_str()), ("81", "en")),
        _ => panic!("expected subtitles"),
    }
}

#[tokio::test]
async fn config_sent_on_connect_and_on_change() {
    let mut h = start().await;
    let mut ws = connect(h.port, ORIGIN).await.unwrap();
    next_event(&mut h.rx).await;
    assert_eq!(next_text(&mut ws).await, config_msg("bg"));
    h.out.send(config_msg("de")).unwrap();
    assert_eq!(next_text(&mut ws).await, config_msg("de"));
    assert_eq!(config_msg("de"), format!(r#"{{"type":"config","target_lang":"de","link_version":"{}"}}"#, subtrans::LINK_VERSION));
}

#[tokio::test]
async fn stalled_handshake_does_not_block_helper() {
    let mut h = start().await;
    // A client that opens TCP and never sends the WebSocket handshake.
    let _stalled = tokio::net::TcpStream::connect(("127.0.0.1", h.port)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ws = tokio::time::timeout(Duration::from_secs(2), connect(h.port, ORIGIN))
        .await
        .expect("helper blocked behind stalled client")
        .unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Connected));
}

#[tokio::test]
async fn stopping_serve_closes_the_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (_out, out_rx) = watch::channel(config_msg("bg"));
    let server = tokio::spawn(serve(listener, vec![ORIGIN.to_string()], tx, out_rx));
    let mut ws = connect(port, ORIGIN).await.unwrap();
    assert!(matches!(next_event(&mut rx).await, BridgeEvent::Connected));
    let _config = next_text(&mut ws).await;
    server.abort();
    // The helper must see the socket close, so it reconnects to the next app instance.
    let closed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "session outlived the server");
}

#[tokio::test]
async fn keepalive_ping_is_not_forwarded() {
    let mut h = start().await;
    let mut ws = connect(h.port, ORIGIN).await.unwrap();
    next_event(&mut h.rx).await;
    ws.send(Message::text(r#"{"type":"ping"}"#)).await.unwrap();
    ws.send(Message::text(r#"{"type":"hello","protocol":1}"#)).await.unwrap();
    assert!(matches!(next_event(&mut h.rx).await, BridgeEvent::Msg(HelperMsg::Hello { .. })));
}
