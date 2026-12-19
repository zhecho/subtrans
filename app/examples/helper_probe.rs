//! Live check of the helper against real Netflix: `cargo run -p subtrans --example helper_probe -- bg`.
//! Acts as the app's side of the bridge, prints what the helper sends and parses the subtitles.
use std::time::Instant;
use subtrans::bridge::{BridgeEvent, HELPER_PORT, HelperMsg, config_msg, helper_origins, serve};
use subtrans::subs::{format_from_netflix, parse};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

#[tokio::main]
async fn main() {
    let target = std::env::args().nth(1).unwrap_or_else(|| "bg".into());
    let listener = TcpListener::bind(("127.0.0.1", HELPER_PORT)).await.expect("port busy");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (_out, out_rx) = watch::channel(config_msg(&target));
    tokio::spawn(serve(listener, helper_origins(), tx, out_rx));
    println!("waiting for the helper on {HELPER_PORT} (target {target})…");
    let mut last_clock = Instant::now() - std::time::Duration::from_secs(10);
    while let Some(ev) = rx.recv().await {
        match ev {
            BridgeEvent::Msg(HelperMsg::Subtitles { movie_id, lang, format, body }) => {
                println!("SUBTITLES movie={movie_id} lang={lang} format={format} bytes={}", body.len());
                match format_from_netflix(&format).map(|f| parse(f, &body)) {
                    Some(Ok(cues)) => {
                        println!("  parsed {} cues", cues.len());
                        for c in cues.iter().take(5) {
                            println!("  {:>8} ms  {}", c.start_ms, c.text.replace('\n', " / "));
                        }
                    }
                    Some(Err(e)) => println!("  PARSE ERROR: {e}"),
                    None => println!("  UNKNOWN FORMAT"),
                }
            }
            BridgeEvent::Msg(HelperMsg::Clock(t)) => {
                if last_clock.elapsed().as_secs() >= 5 {
                    last_clock = Instant::now();
                    println!("clock movie={} t={:.1}s playing={} rate={}", t.movie_id, t.current_time_s, t.playing, t.rate);
                }
            }
            other => println!("{other:?}"),
        }
    }
}
