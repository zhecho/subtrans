//! Manual check: `cargo run -p subtrans --example overlay_demo`. Shows a fixed line and cycles
//! every status every 7 s; each shows next to the menu-bar "Sub" icon for 5 s. The icon opens the
//! settings menu. Optional arguments: a font size and a text, to check how large sizes fit:
//! `cargo run -p subtrans --example overlay_demo -- 72 "A long subtitle"`.
//! The line shows over every app; with `--only-over-chrome` it hides while another app is active
//! (the menu item for that does nothing here).
use std::sync::{Arc, Mutex};
use std::time::Instant;
use subtrans::overlay::{Frame, Line, Link, Status, run_overlay};
use subtrans::settings::Settings;
use subtrans::tray::build_tray;

fn main() -> Result<(), String> {
    env_logger::init();
    let mut settings = Settings::load();
    let (flags, args): (Vec<_>, Vec<_>) = std::env::args().skip(1).partition(|a| a == "--only-over-chrome");
    // Not put into `settings`: a click in the menu saves those to the user's file.
    let only_over_chrome = !flags.is_empty();
    let mut args = args.into_iter();
    if let Some(size) = args.next() {
        settings.font_size = size.parse().map_err(|e| format!("font size {size:?}: {e}"))?;
    }
    let text = args.next().unwrap_or_else(|| "- Ти си груб, Том.\n- Знам.".into());
    let settings = Arc::new(Mutex::new(settings));
    let statuses = [
        Status::HelperNotConnected,
        Status::Translating,
        Status::ModelMissing,
        Status::Downloading { pct: 42 },
        Status::NetflixSubtitles,
        Status::NoSubtitles,
        Status::Error("example".into()),
        Status::Ok,
    ];
    let start = Instant::now();
    let view_settings = settings.clone();
    run_overlay(
        move |now| {
            let s = view_settings.lock().unwrap();
            let i = (now.duration_since(start).as_secs() / 7) as usize % statuses.len();
            Frame {
                line: Some(Line::Translated {
                    text: text.clone(),
                    original: s.show_original.then(|| "- You're a jerk, Thom.\n- I know.".into()),
                }),
                status: Some(statuses[i].clone()),
                model: "Model: TranslateGemma 4B ready".into(),
                player: "Player: ▶ playing 0:23 · title 81 · last tick 0 s ago".into(),
                link: Link::Connected { version: Some(subtrans::LINK_VERSION.into()) },
                font_size: s.font_size,
                enabled: s.enabled,
                only_over_chrome,
            }
        },
        move || build_tray(settings).map_err(|e| eprintln!("tray: {e}")).ok(),
        || eprintln!("settings changed"),
    )
}
