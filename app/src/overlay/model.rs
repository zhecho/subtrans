//! What the overlay shows at a given playback position, and the status texts.

use crate::scheduler::EngineState;
use crate::subs::Cue;
use std::mem::{Discriminant, discriminant};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Translated { text: String, original: Option<String> },
    /// Translation not ready (or failed): the original, drawn dimmed.
    Pending { original: String },
    /// Netflix's own track already in the target language.
    Native { text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    HelperNotConnected,
    Translating,
    ModelMissing,
    Downloading { pct: u8 },
    NetflixSubtitles,
    NoSubtitles,
    Ok,
    Error(String),
}

pub fn status_text(status: &Status) -> Option<&'static str> {
    Some(match status {
        Status::HelperNotConnected => "Subtrans Link not connected",
        Status::Translating => "Translating…",
        Status::ModelMissing => "Model missing",
        Status::Downloading { .. } => "Downloading model…",
        Status::NetflixSubtitles => "Netflix subtitles",
        Status::NoSubtitles => "No subtitles for this title",
        Status::Error(_) => "Error",
        Status::Ok => return None,
    })
}

/// The message shown briefly next to the menu-bar icon. None while the helper is not connected
/// (the normal state when not watching Netflix), while a line is translating (that comes and
/// goes with every slow line, and the dimmed original already shows it) and while the model
/// downloads (the menu's Model line shows that, with the percentage).
pub fn notice_text(status: &Status) -> Option<String> {
    match status {
        Status::HelperNotConnected | Status::Translating | Status::Downloading { .. } => None,
        Status::Error(e) => Some(format!("Error: {e}")),
        other => status_text(other).map(str::to_string),
    }
}

/// How long a status message stays next to the menu-bar icon.
pub const NOTICE_FOR: Duration = Duration::from_secs(5);

/// Shows a message for `NOTICE_FOR` after its key changes. A change of detail that keeps the key
/// (the download percentage) updates the text without starting the time again.
#[derive(Debug)]
pub struct Notice<K = Discriminant<Status>> {
    last: Option<K>,
    since: Option<Instant>,
}

impl<K> Default for Notice<K> {
    fn default() -> Self {
        Self { last: None, since: None }
    }
}

impl<K: PartialEq> Notice<K> {
    /// `text` while `key` changed less than `NOTICE_FOR` before `now`.
    pub fn show(&mut self, key: Option<K>, text: Option<String>, now: Instant) -> Option<String> {
        if key != self.last {
            self.last = key;
            self.since = Some(now);
        }
        (now.duration_since(self.since?) < NOTICE_FOR).then_some(text?)
    }
}

impl Notice {
    /// The text to show next to the icon at `now`, given the current status.
    pub fn update(&mut self, status: Option<&Status>, now: Instant) -> Option<String> {
        self.show(status.map(discriminant), status.and_then(notice_text), now)
    }
}

/// The Subtrans Link extension in Chrome, as the app sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Link {
    #[default]
    NotConnected,
    /// Connected, its hello not yet read.
    Connecting,
    /// `version` is None for a helper older than 0.2.0, which did not send it.
    Connected { version: Option<String> },
}

/// The Chrome line of the menu-bar menu; `expected` is the version in the repository's
/// `helper/manifest.json` when the app was built.
pub fn menu_link(link: &Link, expected: &str) -> String {
    match link {
        Link::NotConnected => "Chrome: Subtrans Link not connected".into(),
        Link::Connecting => "Chrome: Subtrans Link connecting…".into(),
        Link::Connected { version: Some(v) } if v == expected => format!("Chrome: Subtrans Link {v} ✓"),
        Link::Connected { version: Some(v) } => format!("Chrome: Subtrans Link {v}, expected {expected}"),
        Link::Connected { version: None } => format!("Chrome: old helper, expected Subtrans Link {expected}"),
    }
}

/// Shown next to the menu-bar icon when the link changes: that Chrome is set up, or what is wrong.
pub fn link_notice_text(link: &Link, expected: &str) -> Option<String> {
    match link {
        Link::NotConnected | Link::Connecting => None,
        _ => Some(menu_link(link, expected).trim_start_matches("Chrome: ").to_string()),
    }
}

/// The status line at the top of the menu-bar menu.
pub fn menu_status(status: Option<&Status>) -> String {
    let text = match status {
        Some(Status::Downloading { pct }) => format!("Downloading model… {pct}%"),
        Some(Status::Error(e)) => format!("Error: {e}"),
        Some(s) => status_text(s).unwrap_or("Ready").to_string(),
        None => "Ready".to_string(),
    };
    format!("Status: {text}")
}

/// Longest error text the menu's Model line shows; the full text is in the log.
const MODEL_ERROR_CHARS: usize = 60;

/// The line under Status in the menu-bar menu: what the translation model is doing, from the
/// app's start (the download runs before any title plays).
pub fn menu_model(name: &str, engine: &EngineState) -> String {
    match engine {
        EngineState::Loading => format!("Model: loading {name}…"),
        EngineState::Downloading(pct) => format!("Model: downloading {name}… {pct}%"),
        EngineState::Ready => format!("Model: {name} ready"),
        EngineState::Failed(e) => {
            let short: String = e.chars().take(MODEL_ERROR_CHARS).collect();
            let more = if e.chars().count() > MODEL_ERROR_CHARS { "…" } else { "" };
            format!("Model: {name} failed: {short}{more}")
        }
    }
}

/// Every cue with `start_ms <= pos < end_ms` (cues sorted by start), joined top to bottom and
/// rendered for the overlay. SDH tracks overlap cues, so the active ones can be several.
/// `hide_brackets` drops sound descriptions such as `[door slams]` (see `strip_brackets`).
pub fn line_at(
    cues: &[Cue],
    tr: impl Fn(usize) -> Option<String>,
    native: bool,
    show_original: bool,
    hide_brackets: bool,
    pos_ms: u64,
) -> Option<Line> {
    let shown = |text: &str| if hide_brackets { strip_brackets(text) } else { text.to_string() };
    let started = cues.partition_point(|c| c.start_ms <= pos_ms);
    let active: Vec<usize> =
        (0..started).filter(|&i| pos_ms < cues[i].end_ms && !shown(&cues[i].text).is_empty()).collect();
    if active.is_empty() {
        return None;
    }
    let original = join_cues(active.iter().map(|&i| shown(&cues[i].text)).collect());
    if native {
        return Some(Line::Native { text: original });
    }
    let translated: Option<Vec<String>> = active.iter().map(|&i| tr(i).map(|t| shown(&t))).collect();
    Some(match translated {
        Some(t) => Line::Translated { text: join_cues(t), original: show_original.then_some(original) },
        None => Line::Pending { original },
    })
}

/// The text without its `[…]` parts (sound descriptions and speaker labels in SDH subtitles).
/// Lines left with nothing but a speaker dash are dropped; an unclosed `[` is kept as it is.
pub fn strip_brackets(text: &str) -> String {
    let strip_line = |line: &str| {
        let mut out = String::new();
        let mut rest = line;
        while let Some(open) = rest.find('[') {
            let Some(close) = rest[open..].find(']') else { break };
            out.push_str(&rest[..open]);
            out.push(' ');
            rest = &rest[open + close + 1..];
        }
        out.push_str(rest);
        let words = out.split_whitespace().collect::<Vec<_>>().join(" ");
        // Spaces left before punctuation: "Wait, [whispers] here." keeps no gap before a comma.
        words.replace(" ,", ",").replace(" .", ".").replace(" !", "!").replace(" ?", "?")
    };
    text.lines()
        .map(strip_line)
        .filter(|l| l.chars().any(char::is_alphanumeric))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One cue per line top to bottom; if that needs more than the overlay's two lines, each cue is
/// folded onto a single line so none of them is cut off.
fn join_cues(texts: Vec<String>) -> String {
    let lines: usize = texts.iter().map(|t| t.lines().count()).sum();
    if texts.len() > 1 && lines > 2 {
        texts.iter().map(|t| t.lines().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
    } else {
        texts.join("\n")
    }
}

/// Everything the window needs for one repaint.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub line: Option<Line>,
    pub status: Option<Status>,
    /// The menu's Model line (`menu_model`).
    pub model: String,
    /// The menu's Player line (`PlaybackClock::menu_line`).
    pub player: String,
    /// The Subtrans Link extension, for the menu's Chrome line.
    pub link: Link,
    pub font_size: f32,
    pub enabled: bool,
    /// Hide the bar while an app other than Chrome is active.
    pub only_over_chrome: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subs::Cue;

    fn cues() -> Vec<Cue> {
        vec![
            Cue { start_ms: 1000, end_ms: 2000, text: "Hi.".into() },
            Cue { start_ms: 3000, end_ms: 4000, text: "Bye.".into() },
        ]
    }
    fn none(_: usize) -> Option<String> {
        None
    }

    #[test]
    fn overlapping_cues_are_all_shown() {
        // SDH files overlap a long cue with a short one, or put two speakers at the same time.
        let c = vec![
            Cue { start_ms: 1000, end_ms: 5000, text: "Long.".into() },
            Cue { start_ms: 2000, end_ms: 3000, text: "Short.".into() },
        ];
        assert_eq!(line_at(&c, |_| None, true, false, false, 2500), Some(Line::Native { text: "Long.\nShort.".into() }));
        assert_eq!(line_at(&c, |_| None, true, false, false, 3500), Some(Line::Native { text: "Long.".into() }), "long cue outlives the short one");
        let tr = |i: usize| Some(["Дълго.", "Кратко."][i].to_string());
        assert_eq!(
            line_at(&c, tr, false, true, false, 2500),
            Some(Line::Translated { text: "Дълго.\nКратко.".into(), original: Some("Long.\nShort.".into()) })
        );
        // One of them still translating: both stay as originals until both are ready.
        let half = |i: usize| (i == 0).then(|| "Дълго.".to_string());
        assert_eq!(line_at(&c, half, false, false, false, 2500), Some(Line::Pending { original: "Long.\nShort.".into() }));
        // The overlay has room for two lines: past that, each cue folds onto one line.
        let two = vec![
            Cue { start_ms: 1000, end_ms: 5000, text: "- Hi.\n- Hello.".into() },
            Cue { start_ms: 2000, end_ms: 3000, text: "[door slams]".into() },
        ];
        assert_eq!(line_at(&two, |_| None, true, false, false, 2500), Some(Line::Native { text: "- Hi. - Hello.\n[door slams]".into() }));
        assert_eq!(line_at(&two, |_| None, true, false, false, 3500), Some(Line::Native { text: "- Hi.\n- Hello.".into() }));
    }

    #[test]
    fn line_at_inside_gap_and_edges() {
        let c = cues();
        assert!(line_at(&c, none, false, false, false, 1500).is_some());
        assert!(line_at(&c, none, false, false, false, 2500).is_none());
        assert!(line_at(&c, none, false, false, false, 2000).is_none(), "end is exclusive");
        assert!(line_at(&c, none, false, false, false, 3000).is_some());
        assert!(line_at(&c, none, false, false, false, 999).is_none());
        assert!(line_at(&[], none, false, false, false, 1500).is_none());
    }

    #[test]
    fn pending_until_translated_then_translated() {
        let c = cues();
        assert_eq!(line_at(&c, none, false, false, false, 1500), Some(Line::Pending { original: "Hi.".into() }));
        let tr = |i: usize| (i == 0).then(|| "Здрасти.".to_string());
        assert_eq!(
            line_at(&c, tr, false, false, false, 1500),
            Some(Line::Translated { text: "Здрасти.".into(), original: None })
        );
    }

    #[test]
    fn native_track_never_pending() {
        assert_eq!(line_at(&cues(), none, true, false, false, 3500), Some(Line::Native { text: "Bye.".into() }));
    }

    #[test]
    fn strip_brackets_removes_sound_descriptions() {
        assert_eq!(strip_brackets("[door slams]"), "");
        assert_eq!(strip_brackets("[sighs] I know."), "I know.");
        assert_eq!(strip_brackets("I know. [laughs]"), "I know.");
        assert_eq!(strip_brackets("- [sighs] Hi.\n- [laughs]"), "- Hi.");
        assert_eq!(strip_brackets("[MAN] Wait, [whispers] here."), "Wait, here.");
        assert_eq!(strip_brackets("No brackets."), "No brackets.");
        assert_eq!(strip_brackets("Unclosed [bracket"), "Unclosed [bracket");
    }

    #[test]
    fn hidden_brackets_drop_sound_only_cues() {
        let c = vec![
            Cue { start_ms: 1000, end_ms: 5000, text: "- Hi.\n- Hello.".into() },
            Cue { start_ms: 2000, end_ms: 3000, text: "[door slams]".into() },
            Cue { start_ms: 6000, end_ms: 7000, text: "[music playing]".into() },
            Cue { start_ms: 8000, end_ms: 9000, text: "[sighs] Bye.".into() },
        ];
        // The sound-only cue goes, and the speakers keep their two lines.
        assert_eq!(line_at(&c, |_| None, true, false, true, 2500), Some(Line::Native { text: "- Hi.\n- Hello.".into() }));
        assert_eq!(line_at(&c, |_| None, true, false, true, 6500), None, "nothing left to show");
        assert_eq!(line_at(&c, |_| None, true, false, false, 6500), Some(Line::Native { text: "[music playing]".into() }));
        let tr = |_: usize| Some("[въздиша] Чао.".to_string());
        assert_eq!(
            line_at(&c, tr, false, true, true, 8500),
            Some(Line::Translated { text: "Чао.".into(), original: Some("Bye.".into()) })
        );
        assert_eq!(line_at(&c, |_| None, false, false, true, 8500), Some(Line::Pending { original: "Bye.".into() }));
    }

    #[test]
    fn show_original_included() {
        let tr = |_: usize| Some("Чао.".to_string());
        assert_eq!(
            line_at(&cues(), tr, false, true, false, 3500),
            Some(Line::Translated { text: "Чао.".into(), original: Some("Bye.".into()) })
        );
    }

    #[test]
    fn notice_text_skips_normal_and_passing_states() {
        // Not watching Netflix is the normal state, and "Translating…" flickers with every slow line.
        assert_eq!(notice_text(&Status::HelperNotConnected), None);
        assert_eq!(notice_text(&Status::Ok), None);
        assert_eq!(notice_text(&Status::Translating), None);
        assert_eq!(notice_text(&Status::NetflixSubtitles).as_deref(), Some("Netflix subtitles"));
        assert_eq!(notice_text(&Status::Downloading { pct: 42 }), None, "the menu's Model line shows the download");
        assert_eq!(notice_text(&Status::Error("boom".into())).as_deref(), Some("Error: boom"));
    }

    #[test]
    fn notice_shows_for_five_seconds_after_a_change() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut n = Notice::default();
        assert_eq!(n.update(None, t0), None);
        assert_eq!(n.update(Some(&Status::NetflixSubtitles), at(1)).as_deref(), Some("Netflix subtitles"));
        assert_eq!(n.update(Some(&Status::NetflixSubtitles), at(5)).as_deref(), Some("Netflix subtitles"));
        assert_eq!(n.update(Some(&Status::NetflixSubtitles), at(6)), None, "gone after 5 s");
        assert_eq!(n.update(Some(&Status::NetflixSubtitles), at(60)), None, "the same status does not come back");
        // A new status shows again; ending it hides the message at once.
        assert_eq!(n.update(Some(&Status::NoSubtitles), at(61)).as_deref(), Some("No subtitles for this title"));
        assert_eq!(n.update(None, at(62)), None);
        assert_eq!(n.update(Some(&Status::NoSubtitles), at(63)).as_deref(), Some("No subtitles for this title"));
    }

    #[test]
    fn notice_never_shows_the_download_or_translating() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut n = Notice::default();
        assert_eq!(n.update(Some(&Status::Downloading { pct: 1 }), t0), None);
        assert_eq!(n.update(Some(&Status::Downloading { pct: 9 }), at(1)), None);
        assert_eq!(n.update(Some(&Status::Translating), at(2)), None);
    }

    #[test]
    fn menu_model_follows_the_engine() {
        let name = "TranslateGemma 4B";
        assert_eq!(menu_model(name, &EngineState::Loading), "Model: loading TranslateGemma 4B…");
        assert_eq!(menu_model(name, &EngineState::Downloading(42)), "Model: downloading TranslateGemma 4B… 42%");
        assert_eq!(menu_model(name, &EngineState::Ready), "Model: TranslateGemma 4B ready");
        assert_eq!(menu_model(name, &EngineState::Failed("timed out".into())), "Model: TranslateGemma 4B failed: timed out");
    }

    #[test]
    fn menu_model_shortens_a_long_error() {
        let text = menu_model("TranslateGemma 4B", &EngineState::Failed("x".repeat(500)));
        assert!(text.chars().count() <= 100 && text.ends_with('…'), "{text}");
    }

    #[test]
    fn link_line_says_whether_chrome_runs_the_expected_version() {
        let v = |s: &str| Link::Connected { version: Some(s.into()) };
        assert_eq!(menu_link(&Link::NotConnected, "0.2.0"), "Chrome: Subtrans Link not connected");
        assert_eq!(menu_link(&Link::Connecting, "0.2.0"), "Chrome: Subtrans Link connecting…");
        assert_eq!(menu_link(&v("0.2.0"), "0.2.0"), "Chrome: Subtrans Link 0.2.0 ✓");
        assert_eq!(menu_link(&v("0.2.0"), "0.3.0"), "Chrome: Subtrans Link 0.2.0, expected 0.3.0");
        assert_eq!(menu_link(&Link::Connected { version: None }, "0.2.0"), "Chrome: old helper, expected Subtrans Link 0.2.0");
        assert_eq!(link_notice_text(&v("0.2.0"), "0.2.0").as_deref(), Some("Subtrans Link 0.2.0 ✓"));
        assert_eq!(link_notice_text(&Link::NotConnected, "0.2.0"), None);
        assert_eq!(link_notice_text(&Link::Connecting, "0.2.0"), None);
    }

    #[test]
    fn link_notice_shows_on_each_change() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let ok = Link::Connected { version: Some("0.2.0".into()) };
        let show = |n: &mut Notice<Link>, l: &Link, t| n.show(Some(l.clone()), link_notice_text(l, "0.2.0"), t);
        let mut n = Notice::<Link>::default();
        assert_eq!(show(&mut n, &Link::Connecting, t0), None);
        assert_eq!(show(&mut n, &ok, at(1)).as_deref(), Some("Subtrans Link 0.2.0 ✓"));
        assert_eq!(show(&mut n, &ok, at(7)), None);
        // Netflix closed and opened again: Chrome is confirmed again.
        assert_eq!(show(&mut n, &Link::NotConnected, at(8)), None);
        assert_eq!(show(&mut n, &ok, at(9)).as_deref(), Some("Subtrans Link 0.2.0 ✓"));
    }

    #[test]
    fn menu_status_always_says_something() {
        assert_eq!(menu_status(None), "Status: Ready");
        assert_eq!(menu_status(Some(&Status::Ok)), "Status: Ready");
        assert_eq!(menu_status(Some(&Status::HelperNotConnected)), "Status: Subtrans Link not connected");
        assert_eq!(menu_status(Some(&Status::NoSubtitles)), "Status: No subtitles for this title");
    }

    #[test]
    fn status_copy() {
        assert_eq!(status_text(&Status::HelperNotConnected), Some("Subtrans Link not connected"));
        assert_eq!(status_text(&Status::Translating), Some("Translating…"));
        assert_eq!(status_text(&Status::NoSubtitles), Some("No subtitles for this title"));
        assert_eq!(status_text(&Status::Ok), None);
    }
}
