//! End-to-end: the real helper extension in Chrome for Testing, a mock Netflix player page, and the
//! real bridge. Needs Chrome for Testing (`SUBTRANS_CHROME`, else Playwright's newest download) and
//! ffmpeg. Run: `cargo test -p subtrans --test helper_e2e -- --ignored --test-threads=1`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::Duration;
use subtrans::bridge::{BridgeEvent, HELPER_PORT, HelperMsg, config_msg, helper_origins, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

const BG_VTT: &str = "WEBVTT\n\n00:00:00.500 --> 00:00:02.000\nЗдравей, свят.\n";
const EN_DFXP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttp="http://www.w3.org/ns/ttml#parameter" ttp:tickRate="10000000">
<body><div><p begin="5000000t" end="20000000t">Hello, world.</p></div></body></tt>"#;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn chrome_path() -> PathBuf {
    if let Some(p) = std::env::var_os("SUBTRANS_CHROME") {
        return p.into();
    }
    let root = dirs::home_dir().unwrap().join("Library/Caches/ms-playwright");
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .expect("no Playwright cache; set SUBTRANS_CHROME")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("chromium-"))
        .collect();
    dirs.sort();
    let dir = dirs.pop().expect("no Playwright chromium; set SUBTRANS_CHROME");
    dir.join("chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing")
}

fn silence_webm(dir: &Path) -> Vec<u8> {
    let out = dir.join("silence.webm");
    let status = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono", "-t", "5", "-c:a", "libopus"])
        .arg(&out)
        .status()
        .expect("ffmpeg");
    assert!(status.success());
    std::fs::read(out).unwrap()
}

/// A minimal HTTPS (HTTP/1.1) server for the mock player, its subtitles and media. HTTPS because
/// netflix.com is HSTS-preloaded: Chrome never sends it plain HTTP. Self-signed for www.netflix.com.
async fn start_http(media: Vec<u8>) -> u16 {
    use tokio_rustls::rustls::{self, pki_types::PrivatePkcs8KeyDer};
    let ck = rcgen::generate_simple_self_signed(vec!["www.netflix.com".to_string()]).unwrap();
    let key = PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der());
    // Test-only certificate; the ring provider's lack of post-quantum key exchange is irrelevant.
    #[allow(deprecated)]
    let tls = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![ck.cert.der().clone()], key.into())
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let page = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mock_player.html")).unwrap();
    let media = Arc::new(media);
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (page, media, acceptor) = (page.clone(), media.clone(), acceptor.clone());
            tokio::spawn(async move {
                let Ok(mut sock) = acceptor.accept(tcp).await else { return };
                let mut buf = vec![0u8; 8192];
                let mut n = 0;
                while !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut buf[n..]).await {
                        Ok(0) | Err(_) => return,
                        Ok(k) => n += k,
                    }
                    if n == buf.len() {
                        return;
                    }
                }
                let head = String::from_utf8_lossy(&buf[..n]);
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, ctype, body): (&str, &str, Vec<u8>) = match path.as_str() {
                    p if p.starts_with("/watch/") => ("200 OK", "text/html; charset=utf-8", page),
                    "/subs/bg.vtt" => ("200 OK", "text/vtt; charset=utf-8", BG_VTT.as_bytes().to_vec()),
                    "/subs/en.dfxp" => ("200 OK", "application/ttml+xml; charset=utf-8", EN_DFXP.as_bytes().to_vec()),
                    "/media/silence.webm" => ("200 OK", "video/webm", media.to_vec()),
                    _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(header.as_bytes()).await;
                let _ = sock.write_all(&body).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    port
}

struct Bridge {
    task: JoinHandle<std::io::Result<()>>,
    rx: mpsc::UnboundedReceiver<BridgeEvent>,
    _out: watch::Sender<String>,
}

async fn start_bridge(target: &str) -> Bridge {
    let listener = TcpListener::bind(("127.0.0.1", HELPER_PORT)).await.expect("port 47321 busy (is the app running?)");
    let (tx, rx) = mpsc::unbounded_channel();
    let (out, out_rx) = watch::channel(config_msg(target));
    Bridge { task: tokio::spawn(serve(listener, helper_origins(), tx, out_rx)), rx, _out: out }
}

struct Browser(Child, #[allow(dead_code)] tempfile::TempDir);
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn launch(http_port: u16, url: &str) -> Browser {
    let helper = std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../helper")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(chrome_path());
    cmd.arg(format!("--user-data-dir={}", profile.path().display()))
        .arg(format!("--load-extension={}", helper.display()))
        .arg(format!("--disable-extensions-except={}", helper.display()))
        .arg(format!("--host-resolver-rules=MAP www.netflix.com 127.0.0.1:{http_port}"))
        .args(["--ignore-certificate-errors", "--autoplay-policy=no-user-gesture-required", "--no-first-run", "--no-default-browser-check", "--mute-audio"]);
    if std::env::var_os("SUBTRANS_E2E_HEADED").is_none() {
        cmd.arg("--headless=new");
    }
    cmd.stderr(std::process::Stdio::null());
    let child = cmd.arg(url).spawn().expect("launch Chrome for Testing");
    Browser(child, profile)
}

/// The next message matching `want`, skipping others; panics after `secs`.
async fn wait_for<T>(rx: &mut mpsc::UnboundedReceiver<BridgeEvent>, secs: u64, mut want: impl FnMut(HelperMsg) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            if let Some(BridgeEvent::Msg(m)) = rx.recv().await {
                if let Some(t) = want(m) {
                    return t;
                }
            }
        }
    })
    .await
    .expect("timed out waiting for helper message")
}

fn subtitles(m: HelperMsg) -> Option<(String, String, String, String)> {
    match m {
        HelperMsg::Subtitles { movie_id, lang, format, body } => Some((movie_id, lang, format, body)),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chrome for Testing and ffmpeg"]
async fn native_track_clock_and_resend_after_reconnect() {
    let _serial = SERIAL.lock().await;
    let media_dir = tempfile::tempdir().unwrap();
    let http = start_http(silence_webm(media_dir.path())).await;
    let mut bridge = start_bridge("bg").await;
    let _browser = launch(http, "https://www.netflix.com/watch/81");

    let (movie, lang, format, body) = wait_for(&mut bridge.rx, 30, subtitles).await;
    assert_eq!((movie.as_str(), lang.as_str(), format.as_str()), ("81", "bg", "webvtt-lssdh-ios8"));
    assert!(body.contains("Здравей, свят."));

    // The clock advances while the clip plays.
    let clock = |m: HelperMsg| match m {
        HelperMsg::Clock(t) if t.movie_id == "81" && t.playing => Some(t.current_time_s),
        _ => None,
    };
    let first = wait_for(&mut bridge.rx, 10, clock).await;
    let later = wait_for(&mut bridge.rx, 10, |m| clock(m).filter(|t| *t > first + 0.3)).await;
    assert!(later > first);

    // The app restarts: the helper reconnects and sends the subtitles again.
    bridge.task.abort();
    let _ = (&mut bridge.task).await;
    drop(bridge);
    let mut bridge = start_bridge("bg").await;
    let (movie, lang, _, _) = wait_for(&mut bridge.rx, 5, subtitles).await;
    assert_eq!((movie.as_str(), lang.as_str()), ("81", "bg"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chrome for Testing and ffmpeg"]
async fn paused_clock_resent_after_reconnect() {
    // The app restarts while the video is paused: a paused video fires no media events, so the
    // helper must send the clock itself, or the app would not know where the viewer is.
    let _serial = SERIAL.lock().await;
    let media_dir = tempfile::tempdir().unwrap();
    let http = start_http(silence_webm(media_dir.path())).await;
    let mut bridge = start_bridge("bg").await;
    let _browser = launch(http, "https://www.netflix.com/watch/81#pause");

    let paused = |m: HelperMsg| match m {
        HelperMsg::Clock(t) if t.movie_id == "81" && !t.playing => Some(t.current_time_s),
        _ => None,
    };
    // On connect the helper reports the clock at once (still 0 before autoplay); wait for the pause.
    let at = wait_for(&mut bridge.rx, 30, |m| paused(m).filter(|t| *t > 0.4)).await;

    bridge.task.abort();
    let _ = (&mut bridge.task).await;
    drop(bridge);
    let mut bridge = start_bridge("bg").await;
    wait_for(&mut bridge.rx, 5, subtitles).await;
    let again = wait_for(&mut bridge.rx, 5, paused).await;
    assert!((again - at).abs() < 0.01, "paused clock after reconnect: {again} vs {at}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Chrome for Testing and ffmpeg"]
async fn english_when_target_language_missing() {
    let _serial = SERIAL.lock().await;
    let media_dir = tempfile::tempdir().unwrap();
    let http = start_http(silence_webm(media_dir.path())).await;
    let mut bridge = start_bridge("de").await;
    let _browser = launch(http, "https://www.netflix.com/watch/81");

    let (movie, lang, format, body) = wait_for(&mut bridge.rx, 30, subtitles).await;
    assert_eq!((movie.as_str(), lang.as_str(), format.as_str()), ("81", "en", "dfxp-ls-sdh"));
    assert!(body.contains("Hello, world."));
}
