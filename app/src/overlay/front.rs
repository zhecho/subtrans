//! When the subtitle bar shows: only while Chrome is the active app, unless that rule is off.
//! Pure; window.rs asks macOS which app is active.

/// The app that is active (receives the keyboard), as far as the subtitle bar cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontApp {
    Chrome,
    Subtrans,
    Other,
    /// macOS did not name an active app.
    Unknown,
}

const CHROME_IDS: &[&str] = &["com.google.Chrome", "org.chromium.Chromium"];

/// `id` is `base`, or `base` followed by `.` and more (Beta, Canary, installed web apps).
fn is_variant(id: &str, base: &str) -> bool {
    let (id, base) = (id.to_ascii_lowercase(), base.to_ascii_lowercase());
    id.strip_prefix(&base).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Classify the active app that macOS named; `is_self` when it is this process.
pub fn classify(bundle_id: Option<&str>, is_self: bool) -> FrontApp {
    if is_self {
        FrontApp::Subtrans
    } else if bundle_id.is_some_and(|id| CHROME_IDS.iter().any(|base| is_variant(id, base))) {
        FrontApp::Chrome
    } else {
        FrontApp::Other
    }
}

/// Whether Chrome is the active app. Keeps the last answer while Subtrans itself is active (its
/// menu is open over the movie) or macOS names no app.
#[derive(Debug)]
pub struct ChromeActive(bool);

impl Default for ChromeActive {
    fn default() -> Self {
        Self(true)
    }
}

impl ChromeActive {
    pub fn update(&mut self, front: FrontApp) -> bool {
        match front {
            FrontApp::Chrome => self.0 = true,
            FrontApp::Other => self.0 = false,
            FrontApp::Subtrans | FrontApp::Unknown => {}
        }
        self.0
    }
}

/// Whether the subtitle bar is on screen.
pub fn bar_visible(enabled: bool, only_over_chrome: bool, chrome_active: bool) -> bool {
    enabled && (chrome_active || !only_over_chrome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_bundle_ids() {
        for id in [
            "com.google.Chrome",
            "com.google.Chrome.beta",
            "com.google.Chrome.canary",
            "com.google.Chrome.app.abcdef", // Netflix installed as an app
            "com.google.chrome.for.testing",
            "org.chromium.Chromium",
        ] {
            assert_eq!(classify(Some(id), false), FrontApp::Chrome, "{id}");
        }
        for id in [Some("com.apple.Safari"), Some("com.google.ChromeRemoteDesktop"), Some(""), None] {
            assert_eq!(classify(id, false), FrontApp::Other, "{id:?}");
        }
        assert_eq!(classify(Some("local.subtrans"), true), FrontApp::Subtrans);
        assert_eq!(classify(None, true), FrontApp::Subtrans, "run without a bundle");
    }

    #[test]
    fn subtrans_or_unknown_keeps_the_last_state() {
        let mut c = ChromeActive::default();
        assert!(c.update(FrontApp::Unknown), "starts as shown");
        assert!(!c.update(FrontApp::Other));
        assert!(!c.update(FrontApp::Subtrans));
        assert!(!c.update(FrontApp::Unknown));
        assert!(c.update(FrontApp::Chrome));
        assert!(c.update(FrontApp::Subtrans));
    }

    #[test]
    fn rule_off_ignores_the_active_app() {
        assert!(bar_visible(true, true, true));
        assert!(!bar_visible(true, true, false));
        assert!(bar_visible(true, false, false));
        assert!(!bar_visible(false, true, true));
        assert!(!bar_visible(false, false, true));
    }
}
