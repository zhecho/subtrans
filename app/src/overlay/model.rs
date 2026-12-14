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

/// The cue with `start_ms <= pos < end_ms` (cues sorted by start), rendered for the overlay.
pub fn line_at(
    cues: &[Cue],
    tr: impl Fn(usize) -> Option<String>,
    native: bool,
    show_original: bool,
    pos_ms: u64,
) -> Option<Line> {
    let idx = cues.partition_point(|c| c.start_ms <= pos_ms).checked_sub(1)?;
    let cue = &cues[idx];
    if pos_ms >= cue.end_ms {
        return None;
    }
    if native {
        return Some(Line::Native { text: cue.text.clone() });
    }
    Some(match tr(idx) {
        Some(text) => Line::Translated { text, original: show_original.then(|| cue.text.clone()) },
        None => Line::Pending { original: cue.text.clone() },
    })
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
