use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use subtrans::app_state::{UiState, frame, handle_event};
use subtrans::bridge::{BridgeEvent, HelperMsg};
use subtrans::cache::{CacheKey, TranslationCache};
use subtrans::clock::ClockTick;
use subtrans::overlay::{Line, Link, Status};
use subtrans::scheduler::{EngineState, Scheduler, SubtitleState, WorkerCmd};
use subtrans::settings::Settings;

const VTT_EN: &str = "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nHello there.\n\n00:00:04.000 --> 00:00:06.000\nGeneral Kenobi.\n";
const VTT_BG: &str = "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nЗдравей.\n";

fn subs(movie: &str, lang: &str, body: &str) -> BridgeEvent {
    BridgeEvent::Msg(HelperMsg::Subtitles {
        movie_id: movie.into(),
        lang: lang.into(),
        format: "webvtt-lssdh-ios8".into(),
        body: body.into(),
    })
}
fn tick(movie: &str, t: f64) -> BridgeEvent {
    BridgeEvent::Msg(HelperMsg::Clock(ClockTick { movie_id: movie.into(), current_time_s: t, playing: true, rate: 1.0 }))
}
fn drain(rx: &Receiver<WorkerCmd>) -> Vec<WorkerCmd> {
    rx.try_iter().collect()
}
fn loads(cmds: &[WorkerCmd]) -> Vec<&CacheKey> {
    cmds.iter().filter_map(|c| if let WorkerCmd::Load { key, .. } = c { Some(key) } else { None }).collect()
}
fn connected() -> UiState {
    let (tx, _rx) = channel();
    let mut ui = UiState::default();
    handle_event(BridgeEvent::Connected, &mut ui, &Settings::default(), &tx, Instant::now());
    ui
}
fn ready() -> SubtitleState {
    SubtitleState { engine: EngineState::Ready, ..Default::default() }
}

#[test]
fn frame_hides_line_when_disconnected() {
    let (tx, _rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    handle_event(subs("1", "en", VTT_EN), &mut ui, &s, &tx, now);
    handle_event(tick("1", 1.5), &mut ui, &s, &tx, now);
    assert!(frame(&ui, &ready(), &s, now).line.is_some());
    handle_event(BridgeEvent::Disconnected, &mut ui, &s, &tx, now);
    let f = frame(&ui, &ready(), &s, now);
    assert_eq!(f.line, None);
    assert_eq!(f.status, Some(Status::HelperNotConnected));
}

#[test]
fn frame_reports_the_subtrans_link_version() {
    let (tx, _rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = UiState::default();
    assert_eq!(frame(&ui, &ready(), &s, now).link, Link::NotConnected);
    handle_event(BridgeEvent::Connected, &mut ui, &s, &tx, now);
    assert_eq!(frame(&ui, &ready(), &s, now).link, Link::Connecting);
    let hello = HelperMsg::Hello { protocol: 1, version: Some("0.2.0".into()) };
    handle_event(BridgeEvent::Msg(hello), &mut ui, &s, &tx, now);
    assert_eq!(frame(&ui, &ready(), &s, now).link, Link::Connected { version: Some("0.2.0".into()) });
    handle_event(BridgeEvent::Disconnected, &mut ui, &s, &tx, now);
    assert_eq!(frame(&ui, &ready(), &s, now).link, Link::NotConnected);
}

#[test]
fn frame_shows_pending_then_translated() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    handle_event(subs("1", "en", VTT_EN), &mut ui, &s, &tx, now);
    handle_event(tick("1", 1.5), &mut ui, &s, &tx, now);
    let f = frame(&ui, &ready(), &s, now);
    assert_eq!(f.line, Some(Line::Pending { original: "Hello there.".into() }));
    assert_eq!(f.status, Some(Status::Translating));

    // The worker loaded the title and translated the first cue.
    let cmds = drain(&rx);
    let key = loads(&cmds)[0].clone();
    let dir = tempfile::tempdir().unwrap();
    let mut sched = Scheduler::new(ui.cues.clone(), TranslationCache::open(dir.path(), &key).unwrap());
    sched.apply(0..1, vec![Some("Здравей.".into())]);
    let st = SubtitleState { scheduler: Some(sched), ..ready() };
    let f = frame(&ui, &st, &s, now);
    assert_eq!(f.line, Some(Line::Translated { text: "Здравей.".into(), original: None }));
    assert_eq!(f.status, None);
    // Playback moves on (the helper ticks every 250 ms): at 4.5 s the second cue is due, still pending.
    let at = now + Duration::from_secs(3);
    handle_event(tick("1", 4.5), &mut ui, &s, &tx, at);
    let later = frame(&ui, &st, &s, at + Duration::from_millis(200));
    assert_eq!(later.line, Some(Line::Pending { original: "General Kenobi.".into() }));
}

#[test]
fn native_bg_track_shows_without_worker() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    handle_event(subs("1", "bg", VTT_BG), &mut ui, &s, &tx, now);
    assert!(ui.native);
    assert!(drain(&rx).is_empty());
    handle_event(tick("1", 1.5), &mut ui, &s, &tx, now);
    let f = frame(&ui, &SubtitleState::default(), &s, now);
    assert_eq!(f.line, Some(Line::Native { text: "Здравей.".into() }));
    assert_eq!(f.status, Some(Status::NetflixSubtitles));
}

#[test]
fn english_track_loads_worker_with_key() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let mut ui = connected();
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, Instant::now());
    let cmds = drain(&rx);
    let keys = loads(&cmds);
    assert_eq!(keys.len(), 1);
    let k = keys[0];
    assert_eq!((k.movie_id.as_str(), k.track_lang.as_str(), k.target_lang.as_str()), ("81", "en", "bg"));
    assert_eq!((k.model_id.as_str(), k.prompt_version), ("tg4b-q4km", subtrans::mt::prompt::prompt_version(&k.target_lang)));
    assert_eq!(k.file_sha256.len(), 64);
    let WorkerCmd::Load { pair, cues, .. } = &cmds[0] else { panic!("expected Load first") };
    assert_eq!((pair.source.as_str(), pair.target.as_str(), cues.len()), ("en", "bg", 2));
}

#[test]
fn resend_same_file_is_noop() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let mut ui = connected();
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, Instant::now());
    drain(&rx);
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, Instant::now());
    assert!(drain(&rx).is_empty());
    // A new target language is a new job for the same file.
    let de = Settings { target_lang: "de".into(), ..Settings::default() };
    handle_event(subs("81", "en", VTT_EN), &mut ui, &de, &tx, Instant::now());
    assert_eq!(loads(&drain(&rx))[0].target_lang, "de");
}

#[test]
fn new_movie_clock_clears() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    // Subtitles usually arrive before the first clock tick of the same title: that must not clear.
    handle_event(subs("A", "en", VTT_EN), &mut ui, &s, &tx, now);
    handle_event(tick("A", 1.0), &mut ui, &s, &tx, now);
    assert_eq!(ui.cues.len(), 2);
    drain(&rx);
    // Next episode starts before its subtitles arrive.
    handle_event(tick("B", 0.0), &mut ui, &s, &tx, now);
    assert!(ui.cues.is_empty());
    assert!(drain(&rx).iter().any(|c| matches!(c, WorkerCmd::Clear)));
    assert_eq!(frame(&ui, &ready(), &s, now).line, None);
}

#[test]
fn disconnect_keeps_cues_and_sets_status() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let mut ui = connected();
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, Instant::now());
    drain(&rx);
    handle_event(BridgeEvent::Disconnected, &mut ui, &s, &tx, Instant::now());
    assert_eq!(ui.status, Status::HelperNotConnected);
    assert_eq!(ui.cues.len(), 2);
    // The helper reconnects and resends the same file: nothing is retranslated.
    handle_event(BridgeEvent::Connected, &mut ui, &s, &tx, Instant::now());
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, Instant::now());
    assert!(drain(&rx).is_empty());
    assert_eq!(ui.status, Status::Ok);
}

#[test]
fn unknown_format_sets_error_status() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let mut ui = connected();
    let ev = BridgeEvent::Msg(HelperMsg::Subtitles {
        movie_id: "1".into(),
        lang: "en".into(),
        format: "nflx-cmisc".into(),
        body: "x".into(),
    });
    handle_event(ev, &mut ui, &s, &tx, Instant::now());
    assert_eq!(ui.status, Status::Error("Unsupported subtitle format".into()));
    assert!(drain(&rx).is_empty());
}

#[test]
fn no_subtitles_and_engine_states_show_in_status() {
    let (tx, _rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    let ev = BridgeEvent::Msg(HelperMsg::NoSubtitles { movie_id: "1".into(), reason: "none".into() });
    handle_event(ev, &mut ui, &s, &tx, now);
    assert_eq!(frame(&ui, &ready(), &s, now).status, Some(Status::NoSubtitles));

    let mut ui = connected();
    handle_event(subs("1", "en", VTT_EN), &mut ui, &s, &tx, now);
    let downloading = SubtitleState { engine: EngineState::Downloading(42), ..Default::default() };
    assert_eq!(frame(&ui, &downloading, &s, now).status, Some(Status::Downloading { pct: 42 }));
    let failed = SubtitleState { engine: EngineState::Failed("no model".into()), ..Default::default() };
    assert_eq!(frame(&ui, &failed, &s, now).status, Some(Status::ModelMissing));
}

#[test]
fn player_line_follows_the_clock() {
    let (tx, _rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    assert_eq!(frame(&ui, &ready(), &s, now).player, "Player: no clock from the helper yet");
    let paused = ClockTick { movie_id: "81".into(), current_time_s: 60.0, playing: false, rate: 1.0 };
    handle_event(BridgeEvent::Msg(HelperMsg::Clock(paused)), &mut ui, &s, &tx, now);
    assert_eq!(frame(&ui, &ready(), &s, now).player, "Player: ⏸ paused 1:00 · title 81 · last tick 0 s ago");
}

#[test]
fn model_line_shows_the_download_before_any_title() {
    // Not watching anything yet: the status is about the helper, the model line about the download.
    let s = Settings::default();
    let downloading = SubtitleState { engine: EngineState::Downloading(7), ..Default::default() };
    let f = frame(&UiState::default(), &downloading, &s, Instant::now());
    assert_eq!(f.status, Some(Status::HelperNotConnected));
    assert_eq!(f.model, "Model: downloading TranslateGemma 4B… 7%");
}

#[test]
fn load_starts_at_current_playhead() {
    // The clock is already at 5:00 when the subtitles arrive (paused, so no further ticks):
    // the worker must start translating there, not at the first line.
    let (tx, rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    handle_event(tick("81", 300.0), &mut ui, &s, &tx, now);
    drain(&rx);
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, now);
    let cmds = drain(&rx);
    assert!(matches!(cmds.first(), Some(WorkerCmd::Load { .. })));
    assert!(
        matches!(cmds.get(1), Some(WorkerCmd::Playhead { ms: 300_000, playing: true })),
        "Load must be followed by the playhead"
    );
}

#[test]
fn pause_reaches_the_worker() {
    let (tx, rx) = channel();
    let s = Settings::default();
    let now = Instant::now();
    let mut ui = connected();
    handle_event(subs("81", "en", VTT_EN), &mut ui, &s, &tx, now);
    let paused = ClockTick { movie_id: "81".into(), current_time_s: 60.0, playing: false, rate: 1.0 };
    handle_event(BridgeEvent::Msg(HelperMsg::Clock(paused)), &mut ui, &s, &tx, now);
    let cmds = drain(&rx);
    assert!(matches!(cmds.last(), Some(WorkerCmd::Playhead { ms: 60_000, playing: false })));
}

#[test]
fn frame_carries_only_over_chrome() {
    let ui = UiState::default();
    let now = Instant::now();
    let on = Settings::default();
    let off = Settings { only_over_chrome: false, ..Settings::default() };
    assert!(frame(&ui, &SubtitleState::default(), &on, now).only_over_chrome);
    assert!(!frame(&ui, &SubtitleState::default(), &off, now).only_over_chrome);
}
