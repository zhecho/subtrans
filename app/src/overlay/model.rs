//! What the overlay shows at a given playback position, and the status chip text.

use crate::subs::Cue;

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
        Status::HelperNotConnected => "Helper not connected",
        Status::Translating => "Translating…",
        Status::ModelMissing => "Model missing",
        Status::Downloading { .. } => "Downloading model…",
        Status::NetflixSubtitles => "Netflix subtitles",
        Status::NoSubtitles => "No subtitles for this title",
        Status::Error(_) => "Error",
        Status::Ok => return None,
    })
}

/// Text of the small label on the overlay. Nothing while the helper is not connected: that is the
/// normal state when not watching Netflix, and the menu shows it instead.
pub fn overlay_chip(status: &Status) -> Option<String> {
    match status {
        Status::HelperNotConnected => None,
        Status::Downloading { pct } => Some(format!("Downloading model… {pct}%")),
        Status::Error(e) => Some(format!("Error: {e}")),
        other => status_text(other).map(str::to_string),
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

/// Every cue with `start_ms <= pos < end_ms` (cues sorted by start), joined top to bottom and
/// rendered for the overlay. SDH tracks overlap cues, so the active ones can be several.
pub fn line_at(
    cues: &[Cue],
    tr: impl Fn(usize) -> Option<String>,
    native: bool,
    show_original: bool,
    pos_ms: u64,
) -> Option<Line> {
    let started = cues.partition_point(|c| c.start_ms <= pos_ms);
    let active: Vec<usize> = (0..started).filter(|&i| pos_ms < cues[i].end_ms).collect();
    if active.is_empty() {
        return None;
    }
    let original = join_cues(active.iter().map(|&i| cues[i].text.clone()).collect());
    if native {
        return Some(Line::Native { text: original });
    }
    let translated: Option<Vec<String>> = active.iter().map(|&i| tr(i)).collect();
    Some(match translated {
        Some(t) => Line::Translated { text: join_cues(t), original: show_original.then_some(original) },
        None => Line::Pending { original },
    })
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
    pub font_size: f32,
    pub enabled: bool,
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
        assert_eq!(line_at(&c, |_| None, true, false, 2500), Some(Line::Native { text: "Long.\nShort.".into() }));
        assert_eq!(line_at(&c, |_| None, true, false, 3500), Some(Line::Native { text: "Long.".into() }), "long cue outlives the short one");
        let tr = |i: usize| Some(["Дълго.", "Кратко."][i].to_string());
        assert_eq!(
            line_at(&c, tr, false, true, 2500),
            Some(Line::Translated { text: "Дълго.\nКратко.".into(), original: Some("Long.\nShort.".into()) })
        );
        // One of them still translating: both stay as originals until both are ready.
        let half = |i: usize| (i == 0).then(|| "Дълго.".to_string());
        assert_eq!(line_at(&c, half, false, false, 2500), Some(Line::Pending { original: "Long.\nShort.".into() }));
        // The overlay has room for two lines: past that, each cue folds onto one line.
        let two = vec![
            Cue { start_ms: 1000, end_ms: 5000, text: "- Hi.\n- Hello.".into() },
            Cue { start_ms: 2000, end_ms: 3000, text: "[door slams]".into() },
        ];
        assert_eq!(line_at(&two, |_| None, true, false, 2500), Some(Line::Native { text: "- Hi. - Hello.\n[door slams]".into() }));
        assert_eq!(line_at(&two, |_| None, true, false, 3500), Some(Line::Native { text: "- Hi.\n- Hello.".into() }));
    }

    #[test]
    fn line_at_inside_gap_and_edges() {
        let c = cues();
        assert!(line_at(&c, none, false, false, 1500).is_some());
        assert!(line_at(&c, none, false, false, 2500).is_none());
        assert!(line_at(&c, none, false, false, 2000).is_none(), "end is exclusive");
        assert!(line_at(&c, none, false, false, 3000).is_some());
        assert!(line_at(&c, none, false, false, 999).is_none());
        assert!(line_at(&[], none, false, false, 1500).is_none());
    }

    #[test]
    fn pending_until_translated_then_translated() {
        let c = cues();
        assert_eq!(line_at(&c, none, false, false, 1500), Some(Line::Pending { original: "Hi.".into() }));
        let tr = |i: usize| (i == 0).then(|| "Здрасти.".to_string());
        assert_eq!(
            line_at(&c, tr, false, false, 1500),
            Some(Line::Translated { text: "Здрасти.".into(), original: None })
        );
    }

    #[test]
    fn native_track_never_pending() {
        assert_eq!(line_at(&cues(), none, true, false, 3500), Some(Line::Native { text: "Bye.".into() }));
    }

    #[test]
    fn show_original_included() {
        let tr = |_: usize| Some("Чао.".to_string());
        assert_eq!(
            line_at(&cues(), tr, false, true, 3500),
            Some(Line::Translated { text: "Чао.".into(), original: Some("Bye.".into()) })
        );
    }

    #[test]
    fn overlay_chip_hidden_when_helper_not_connected() {
        // Not watching Netflix is the normal state: nothing on screen, the menu says it.
        assert_eq!(overlay_chip(&Status::HelperNotConnected), None);
        assert_eq!(overlay_chip(&Status::Ok), None);
        assert_eq!(overlay_chip(&Status::Translating).as_deref(), Some("Translating…"));
        assert_eq!(overlay_chip(&Status::Downloading { pct: 42 }).as_deref(), Some("Downloading model… 42%"));
        assert_eq!(overlay_chip(&Status::Error("boom".into())).as_deref(), Some("Error: boom"));
    }

    #[test]
    fn menu_status_always_says_something() {
        assert_eq!(menu_status(None), "Status: Ready");
        assert_eq!(menu_status(Some(&Status::Ok)), "Status: Ready");
        assert_eq!(menu_status(Some(&Status::HelperNotConnected)), "Status: Helper not connected");
        assert_eq!(menu_status(Some(&Status::NoSubtitles)), "Status: No subtitles for this title");
    }

    #[test]
    fn status_copy() {
        assert_eq!(status_text(&Status::HelperNotConnected), Some("Helper not connected"));
        assert_eq!(status_text(&Status::Translating), Some("Translating…"));
        assert_eq!(status_text(&Status::NoSubtitles), Some("No subtitles for this title"));
        assert_eq!(status_text(&Status::Ok), None);
    }
}
