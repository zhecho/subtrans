//! Which display the overlay belongs on: the one showing Chrome's front window (spec §7.5).
//! Pure geometry; window.rs feeds it the window list and the screens.

/// A rectangle in AppKit coordinates (origin bottom-left of the primary display, y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One entry of the on-screen window list, front to back. `bounds` are in Core Graphics
/// coordinates (origin top-left of the primary display, y down).
#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub owner: String,
    pub layer: i64,
    pub bounds: Rect,
}

/// The front-most normal Chrome window, converted to AppKit coordinates.
pub fn chrome_window(windows: &[WindowInfo], primary_height: f64) -> Option<Rect> {
    let w = windows.iter().find(|w| {
        let chrome = w.owner.starts_with("Google Chrome") || w.owner == "Chromium";
        chrome && w.layer == 0 && w.bounds.w >= MIN_SIDE && w.bounds.h >= MIN_SIDE
    })?;
    let b = w.bounds;
    Some(Rect { x: b.x, y: primary_height - b.y - b.h, w: b.w, h: b.h })
}

/// Smaller Chrome windows are popups and bubbles, not the player.
const MIN_SIDE: f64 = 200.0;

fn overlap(a: Rect, b: Rect) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// The screen that shows most of `window`; `fallback` when there is no window or no overlap.
pub fn screen_for(screens: &[Rect], window: Option<Rect>, fallback: usize) -> usize {
    let Some(win) = window else { return fallback };
    screens
        .iter()
        .enumerate()
        .map(|(i, s)| (i, overlap(*s, win)))
        .filter(|(_, a)| *a > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(fallback, |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    fn win(owner: &str, layer: i64, b: Rect) -> WindowInfo {
        WindowInfo { owner: owner.into(), layer, bounds: b }
    }

    #[test]
    fn front_most_normal_chrome_window_in_appkit_coordinates() {
        let list = [
            win("iTerm2", 0, r(0.0, 0.0, 800.0, 600.0)),
            win("Google Chrome", 25, r(10.0, 0.0, 300.0, 24.0)),  // not a normal window
            win("Google Chrome", 0, r(900.0, 40.0, 60.0, 30.0)),  // tiny popup
            win("Google Chrome", 0, r(100.0, 50.0, 1200.0, 800.0)),
            win("Google Chrome", 0, r(0.0, 0.0, 500.0, 500.0)),   // behind the one above
        ];
        assert_eq!(chrome_window(&list, 1000.0), Some(r(100.0, 150.0, 1200.0, 800.0)));
        assert_eq!(chrome_window(&list[..1], 1000.0), None);
    }

    #[test]
    fn screen_with_most_of_the_window_wins() {
        let screens = [r(0.0, 0.0, 1512.0, 982.0), r(1512.0, 0.0, 2560.0, 1440.0)];
        assert_eq!(screen_for(&screens, Some(r(2000.0, 100.0, 1200.0, 800.0)), 0), 1);
        assert_eq!(screen_for(&screens, Some(r(1000.0, 100.0, 800.0, 600.0)), 1), 0, "mostly on the primary");
        assert_eq!(screen_for(&screens, None, 1), 1);
        assert_eq!(screen_for(&screens, Some(r(-5000.0, 0.0, 10.0, 10.0)), 1), 1, "off every screen");
    }
}
