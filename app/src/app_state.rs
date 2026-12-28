//! The app's state machine: helper events in, worker commands out, and the overlay frame.
//! Pure functions over plain data, so the whole flow is testable without a window or a model.

use crate::bridge::{BridgeEvent, HelperMsg};
use crate::cache::CacheKey;
use crate::clock::{ClockEvent, PlaybackClock};
use crate::models::ModelChoice;
use crate::mt::LangPair;
use crate::mt::prompt::{normalize_lang, prompt_version};
use crate::overlay::{Link, Frame, Line, Status, line_at, menu_model};
use crate::scheduler::{EngineState, SubtitleState, WorkerCmd};
use crate::settings::Settings;
use crate::subs::{Cue, format_from_netflix, parse};
use sha2::{Digest, Sha256};
use std::sync::mpsc::Sender;
use std::time::Instant;

#[derive(Debug)]
pub struct UiState {
    /// Helper and title status; the overlay's chip also reflects the model and pending lines.
    pub status: Status,
    pub cues: Vec<Cue>,
    /// The track is already in the target language: shown as-is, never translated.
    pub native: bool,
    pub clock: PlaybackClock,
    /// Title the cues belong to.
    pub movie_id: Option<String>,
    pub file_sha256: Option<String>,
    /// Language of the loaded track.
    pub track_lang: Option<String>,
    /// The job the worker was last given (a resend of the same job is a no-op).
    pub loaded: Option<CacheKey>,
    /// The Subtrans Link extension and the version it reported.
    pub link: Link,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            status: Status::HelperNotConnected,
            cues: Vec::new(),
            native: false,
            clock: PlaybackClock::new(),
            movie_id: None,
            file_sha256: None,
            track_lang: None,
            loaded: None,
            link: Link::NotConnected,
        }
    }
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn model_id(choice: ModelChoice) -> &'static str {
    choice.spec().id
}

/// The worker job for the current track under `settings`, if one is needed.
pub fn load_cmd(ui: &UiState, settings: &Settings) -> Option<WorkerCmd> {
    if ui.native || ui.cues.is_empty() {
        return None;
    }
    let (movie_id, sha, lang) = (ui.movie_id.clone()?, ui.file_sha256.clone()?, ui.track_lang.clone()?);
    let key = CacheKey {
        movie_id,
        track_lang: lang.clone(),
        file_sha256: sha,
        model_id: model_id(settings.model).to_string(),
        target_lang: settings.target_lang.clone(),
        prompt_version: prompt_version(&settings.target_lang),
    };
    let pair = LangPair { source: normalize_lang(&lang), target: settings.target_lang.clone() };
    Some(WorkerCmd::Load { cues: ui.cues.clone(), key, pair })
}

/// Send the current job unless the worker already has it. A new job starts at the current
/// playback position (a paused video sends no clock ticks to move it there later).
pub fn sync_worker(ui: &mut UiState, settings: &Settings, worker: &Sender<WorkerCmd>, now: Instant) {
    match load_cmd(ui, settings) {
        Some(WorkerCmd::Load { cues, key, pair }) => {
            if ui.loaded.as_ref() != Some(&key) {
                ui.loaded = Some(key.clone());
                let _ = worker.send(WorkerCmd::Load { cues, key, pair });
                if ui.clock.movie_id() == ui.movie_id.as_deref() {
                    if let Some(pos) = ui.clock.position_ms(now) {
                        let _ = worker.send(WorkerCmd::Playhead { ms: pos, playing: ui.clock.playing() });
                    }
                }
            }
        }
        _ => {
            if ui.loaded.take().is_some() {
                let _ = worker.send(WorkerCmd::Clear);
            }
        }
    }
}

fn clear_title(ui: &mut UiState, worker: &Sender<WorkerCmd>) {
    ui.cues.clear();
    ui.native = false;
    ui.movie_id = None;
    ui.file_sha256 = None;
    ui.track_lang = None;
    if ui.loaded.take().is_some() {
        let _ = worker.send(WorkerCmd::Clear);
    }
}

pub fn handle_event(ev: BridgeEvent, ui: &mut UiState, settings: &Settings, worker: &Sender<WorkerCmd>, now: Instant) {
    match ev {
        BridgeEvent::Connected => {
            log::info!("helper connected");
            ui.status = Status::Ok;
            ui.link = Link::Connecting;
        }
        // Cues and translations stay: the helper resends the same file after reconnecting.
        BridgeEvent::Disconnected => {
            log::info!("helper disconnected");
            ui.status = Status::HelperNotConnected;
            ui.link = Link::NotConnected;
        }
        BridgeEvent::Msg(HelperMsg::Hello { protocol, version }) => {
            log::info!("helper says hello: Subtrans Link {}, protocol {protocol}", version.as_deref().unwrap_or("older than 0.2.0"));
            ui.link = Link::Connected { version };
        }
        BridgeEvent::Msg(HelperMsg::Ping) => {}
        BridgeEvent::Msg(HelperMsg::NoSubtitles { movie_id, reason }) => {
            log::info!("no subtitles for {movie_id}: {reason}");
            clear_title(ui, worker);
            ui.movie_id = Some(movie_id);
            ui.status = Status::NoSubtitles;
        }
        BridgeEvent::Msg(HelperMsg::Subtitles { movie_id, lang, format, body }) => {
            let cues = match format_from_netflix(&format).map(|f| parse(f, &body)) {
                Some(Ok(cues)) => cues,
                other => {
                    log::warn!("subtitles for {movie_id} ({format}) unusable: {:?}", other.map(|r| r.err()));
                    ui.status = Status::Error("Unsupported subtitle format".into());
                    return;
                }
            };
            log::info!("subtitles for {movie_id}: {lang} {format}, {} lines", cues.len());
            let sha = sha256_hex(&body);
            let same_file = ui.movie_id.as_deref() == Some(movie_id.as_str()) && ui.file_sha256.as_deref() == Some(sha.as_str());
            if !same_file {
                ui.cues = cues;
                ui.movie_id = Some(movie_id);
                ui.file_sha256 = Some(sha);
                ui.track_lang = Some(lang.clone());
            }
            ui.native = normalize_lang(&lang) == settings.target_lang;
            ui.status = if ui.native { Status::NetflixSubtitles } else { Status::Ok };
            sync_worker(ui, settings, worker, now);
        }
        BridgeEvent::Msg(HelperMsg::Clock(tick)) => {
            let was_playing = ui.clock.playing();
            let event = ui.clock.update(&tick, now);
            if event != ClockEvent::Continuous || was_playing != tick.playing {
                let state = if tick.playing { "playing" } else { "paused" };
                log::info!("clock: {} {state} at {:.1} s ({event:?})", tick.movie_id, tick.current_time_s);
            }
            // A different title is playing than the one the cues belong to (next episode).
            if event == ClockEvent::NewMovie && ui.movie_id.as_deref().is_some_and(|m| m != tick.movie_id) {
                clear_title(ui, worker);
                if matches!(ui.status, Status::NoSubtitles | Status::NetflixSubtitles | Status::Error(_)) {
                    ui.status = Status::Ok;
                }
            }
            if let Some(pos) = ui.clock.position_ms(now) {
                let _ = worker.send(WorkerCmd::Playhead { ms: pos, playing: ui.clock.playing() });
            }
        }
    }
}

/// What the overlay shows at `now` (the `view` passed to `run_overlay`).
pub fn frame(ui: &UiState, subs: &SubtitleState, settings: &Settings, now: Instant) -> Frame {
    let connected = ui.status != Status::HelperNotConnected;
    let same_title = ui.movie_id.is_some() && ui.clock.movie_id() == ui.movie_id.as_deref();
    let line = match ui.clock.position_ms(now) {
        Some(pos) if connected && same_title => {
            // A translation counts only if the worker's scheduler holds the same source line
            // (it may still be on the previous job for a moment).
            let tr = |i: usize| {
                let s = subs.scheduler.as_ref()?;
                (s.cues().get(i)?.text == ui.cues[i].text).then(|| s.translation(i).map(str::to_string))?
            };
            line_at(&ui.cues, tr, ui.native, settings.show_original, !settings.show_brackets, pos)
        }
        _ => None,
    };
    let status = match &ui.status {
        Status::Ok => {
            let needs_model = !ui.native && !ui.cues.is_empty();
            match &subs.engine {
                EngineState::Downloading(pct) if needs_model => Status::Downloading { pct: *pct },
                EngineState::Failed(_) if needs_model => Status::ModelMissing,
                _ if matches!(line, Some(Line::Pending { .. })) => Status::Translating,
                _ => Status::Ok,
            }
        }
        other => other.clone(),
    };
    Frame {
        line,
        status: (status != Status::Ok).then_some(status),
        model: menu_model(settings.model.name(), &subs.engine),
        player: ui.clock.menu_line(now),
        link: ui.link.clone(),
        font_size: settings.font_size,
        enabled: settings.enabled,
        only_over_chrome: settings.only_over_chrome,
    }
}
