//! Subtrans: menu-bar app that shows translated Netflix subtitles over the video.
//!
//! Threads: main = AppKit overlay + menu; `bridge` = tokio runtime with the helper WebSocket;
//! `dispatch` = applies helper events to the UI state; `mt-worker` = model + translation.

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;
use subtrans::app_state::{UiState, frame, handle_event, sync_worker};
use subtrans::bridge::{BridgeEvent, HELPER_PORT, HelperMsg, config_msg, helper_origins, serve};
use subtrans::cache::default_cache_dir;
use subtrans::models::{ModelChoice, ensure_model};
use subtrans::mt::llama::LlamaTranslator;
use subtrans::mt::{MtError, Translator};
use subtrans::overlay::{Status, run_overlay};
use subtrans::scheduler::{EngineState, SubtitleState, WorkerCmd, run_worker};
use subtrans::settings::Settings;
use subtrans::tray::build_tray;
use subtrans::worker_slot::WorkerSlot;
use tokio::sync::{mpsc, watch};

/// Log lines go to stderr and to `~/Library/Logs/Subtrans/subtrans.log`: an app started from
/// Finder has no terminal. The previous run's log is kept as `subtrans.prev.log`.
struct Tee(Option<std::fs::File>);

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        if let Some(f) = self.0.as_mut() {
            let _ = f.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(f) = self.0.as_mut() {
            f.flush()?;
        }
        io::stderr().flush()
    }
}

fn log_file() -> Option<std::fs::File> {
    let dir = dirs::home_dir()?.join("Library/Logs/Subtrans");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("subtrans.log");
    let _ = std::fs::rename(&path, dir.join("subtrans.prev.log"));
    std::fs::File::create(path).ok()
}

/// `~/Library/Caches/subtrans/subtitles`: the last subtitle file of each title and language, as
/// Netflix sent it, to look up lines named in the log. Only with `SUBTRANS_SAVE_SUBTITLES=1`:
/// Netflix's terms do not allow keeping copies of its content, so this is for debugging only.
fn subtitles_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(|| PathBuf::from(".")).join("subtrans").join("subtitles")
}

fn save_subtitles(movie_id: &str, lang: &str, format: &str, body: &str) {
    let safe = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect::<String>();
    let dir = subtitles_dir();
    let path = dir.join(format!("{}-{}.{}", safe(movie_id), safe(lang), safe(format)));
    match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, body)) {
        Ok(()) => log::info!("subtitles for {movie_id} ({lang}, {format}) saved to {}", path.display()),
        Err(e) => log::warn!("could not save subtitles to {}: {e}", path.display()),
    }
}

struct Worker {
    tx: Sender<WorkerCmd>,
    thread: JoinHandle<()>,
}

/// Start the translation worker for `model`. The model file is fetched (or verified) and loaded
/// on the worker thread; llama.cpp objects never leave it.
fn spawn_worker(model: ModelChoice, shared: Arc<Mutex<SubtitleState>>) -> Worker {
    let (tx, rx) = channel();
    let thread = std::thread::Builder::new()
        .name("mt-worker".into())
        .spawn(move || {
            {
                let mut st = shared.lock().unwrap();
                st.engine = EngineState::Loading;
                st.scheduler = None;
                st.generation += 1;
            }
            let progress_state = shared.clone();
            let load = move || -> Result<Box<dyn Translator>, MtError> {
                let mut last = u8::MAX;
                let path = ensure_model(model, |done, total| {
                    let pct = if total > 0 { (done * 100 / total) as u8 } else { 0 };
                    if pct != last {
                        last = pct;
                        progress_state.lock().unwrap().engine = EngineState::Downloading(pct);
                    }
                })
                .map_err(|e| MtError::Load(e.to_string()))?;
                Ok(Box::new(LlamaTranslator::load(&path, model.spec().id)?))
            };
            run_worker(rx, shared, &default_cache_dir(), load, || {});
        })
        .expect("spawn worker");
    Worker { tx, thread }
}

/// Stop a worker and wait for it, so its model (and Metal resources) are released.
fn stop_worker(w: Worker) {
    drop(w.tx);
    let _ = w.thread.join();
}

fn start_bridge(events: mpsc::UnboundedSender<BridgeEvent>, outbound: watch::Receiver<String>, ui: Arc<Mutex<UiState>>) {
    std::thread::Builder::new()
        .name("bridge".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            rt.block_on(async move {
                let listener = match tokio::net::TcpListener::bind(("127.0.0.1", HELPER_PORT)).await {
                    Ok(l) => l,
                    Err(e) => {
                        log::error!("cannot listen on {HELPER_PORT}: {e}");
                        ui.lock().unwrap().status = Status::Error(format!("Port {HELPER_PORT} in use"));
                        return;
                    }
                };
                if let Err(e) = serve(listener, helper_origins(), events, outbound).await {
                    log::error!("bridge stopped: {e}");
                }
            });
        })
        .expect("spawn bridge");
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .target(env_logger::Target::Pipe(Box::new(Tee(log_file()))))
        .init();
    log::info!("Subtrans {}", subtrans::VERSION);
    let save_subs = std::env::var("SUBTRANS_SAVE_SUBTITLES").is_ok_and(|v| v == "1");
    if save_subs {
        log::info!("SUBTRANS_SAVE_SUBTITLES=1: subtitle files are saved to {}", subtitles_dir().display());
    }
    let settings = Arc::new(Mutex::new(Settings::load()));
    let ui = Arc::new(Mutex::new(UiState::default()));
    let shared = Arc::new(Mutex::new(SubtitleState::default()));
    let initial = settings.lock().unwrap().clone();

    let worker = Arc::new(WorkerSlot::new(initial.model, spawn_worker(initial.model, shared.clone())));
    let (config_tx, config_rx) = watch::channel(config_msg(&initial.target_lang));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    start_bridge(event_tx, config_rx, ui.clone());

    // Helper events → UI state and worker commands.
    {
        let (ui, settings, worker) = (ui.clone(), settings.clone(), worker.clone());
        std::thread::Builder::new()
            .name("dispatch".into())
            .spawn(move || {
                // While the worker is being replaced, commands go nowhere; the new worker is
                // given the current job when it starts.
                let (nowhere, _) = channel();
                while let Some(ev) = event_rx.blocking_recv() {
                    if let (true, BridgeEvent::Msg(HelperMsg::Subtitles { movie_id, lang, format, body })) = (save_subs, &ev) {
                        save_subtitles(movie_id, lang, format, body);
                    }
                    let s = settings.lock().unwrap().clone();
                    // UI state first, then the worker: the same order as a model switch, which
                    // installs the new worker before it takes the UI state to resend the job.
                    let mut ui = ui.lock().unwrap();
                    let tx = worker.with(|w| w.map(|w| w.tx.clone())).unwrap_or_else(|| nowhere.clone());
                    handle_event(ev, &mut ui, &s, &tx, Instant::now());
                }
            })
            .expect("spawn dispatch");
    }

    let view = {
        let (ui, shared, settings) = (ui.clone(), shared.clone(), settings.clone());
        move |now: Instant| {
            let s = settings.lock().unwrap().clone();
            let ui = ui.lock().unwrap();
            let subs = shared.lock().unwrap();
            frame(&ui, &subs, &s, now)
        }
    };
    let on_ready = {
        let settings = settings.clone();
        move || build_tray(settings).map_err(|e| log::error!("menu-bar icon: {e}")).ok()
    };
    let on_change = {
        let (ui, shared, settings, worker) = (ui.clone(), shared.clone(), settings.clone(), worker.clone());
        let applied = Mutex::new(initial);
        move || {
            let now = settings.lock().unwrap().clone();
            let mut prev = applied.lock().unwrap();
            if now.target_lang != prev.target_lang {
                // The helper re-picks the track for the new language and resends it.
                let _ = config_tx.send(config_msg(&now.target_lang));
            }
            if now.model != prev.model {
                // Replace the worker off the main thread. Switches run one at a time and read the
                // model from the settings when they start, so quick menu changes end on the last
                // choice with never two models in memory. Then the current job is resent.
                let (ui, shared, worker, settings) = (ui.clone(), shared.clone(), worker.clone(), settings.clone());
                std::thread::spawn(move || {
                    let wanted = || settings.lock().unwrap().model;
                    if worker.switch(wanted, stop_worker, |m| spawn_worker(m, shared)) {
                        let s = settings.lock().unwrap().clone();
                        let mut ui = ui.lock().unwrap();
                        ui.loaded = None;
                        worker.with(|w| w.map(|w| sync_worker(&mut ui, &s, &w.tx, Instant::now())));
                    }
                });
            }
            *prev = now;
        }
    };

    if let Err(e) = run_overlay(view, on_ready, on_change) {
        log::error!("overlay: {e}");
    }
    // Quit: release the model before the process exits (Metal asserts on live resources). While
    // the model file is still downloading nothing is on the GPU yet, so don't wait for it.
    worker.shutdown(|w| {
        if !matches!(shared.lock().unwrap().engine, EngineState::Downloading(_)) {
            stop_worker(w);
        }
    });
}
