//! The transparent, click-through subtitle panel, drawn with plain AppKit views on the main thread.
//!
//! A non-activating `NSPanel` is used because an ordinary app window (what egui/winit create) is
//! not shown over another app's fullscreen Space, even with `FullScreenAuxiliary` set.

use super::model::{Frame, Line, Status, status_text};
use crate::tray::{Tray, TrayAction};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBox, NSBoxType, NSColor, NSEvent,
    NSEventModifierFlags, NSEventType, NSFont, NSPanel, NSScreen, NSTextAlignment, NSTextField, NSTitlePosition,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSTimer};
use std::cell::{Cell, RefCell};
use std::time::Instant;

/// Distance between the bar and the bottom of the screen, in points.
const BOTTOM_MARGIN: f64 = 70.0;
/// How often the overlay re-reads the playback position.
const TICK_S: f64 = 0.1;
/// NSStatusWindowLevel: above normal and floating windows.
const LEVEL_STATUS: isize = 25;
const PAD_X: f64 = 14.0;
const PAD_Y: f64 = 6.0;
const CHIP_FONT: f64 = 13.0;

struct Views {
    panel: Retained<NSPanel>,
    bg: Retained<NSBox>,
    main: Retained<NSTextField>,
    original: Retained<NSTextField>,
    chip_bg: Retained<NSBox>,
    chip: Retained<NSTextField>,
    screen: NSRect,
    font: Cell<f64>,
    shown: Cell<bool>,
}

fn rounded_box(mtm: MainThreadMarker, alpha: f64, radius: f64) -> Retained<NSBox> {
    let b = NSBox::initWithFrame(NSBox::alloc(mtm), NSRect::ZERO);
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setBorderWidth(0.0);
    b.setBorderColor(&NSColor::clearColor());
    b.setCornerRadius(radius);
    b.setFillColor(&NSColor::colorWithWhite_alpha(0.0, alpha));
    b
}

fn label(mtm: MainThreadMarker, gray: f64) -> Retained<NSTextField> {
    let l = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
    l.setTextColor(Some(&NSColor::colorWithWhite_alpha(gray, 1.0)));
    l.setAlignment(NSTextAlignment::Center);
    l.setSelectable(false);
    l.setDrawsBackground(false);
    l.setMaximumNumberOfLines(2);
    l
}

fn panel_size(screen: NSRect, font: f64) -> NSSize {
    // Two main lines plus two smaller "original" lines, with padding.
    NSSize::new(screen.size.width * 0.8, font * 4.0 + 50.0)
}

fn place_panel(v: &Views, font: f64) {
    let size = panel_size(v.screen, font);
    let origin = NSPoint::new(v.screen.origin.x + (v.screen.size.width - size.width) / 2.0, v.screen.origin.y + BOTTOM_MARGIN);
    v.panel.setFrame_display(NSRect::new(origin, size), true);
    v.font.set(font);
}

fn build_views(mtm: MainThreadMarker) -> Views {
    let screen = NSScreen::mainScreen(mtm).map(|s| s.frame()).unwrap_or(NSRect::new(NSPoint::ZERO, NSSize::new(1512.0, 982.0)));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::ZERO,
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setFloatingPanel(true);
    panel.setLevel(LEVEL_STATUS); // after setFloatingPanel, which resets the level
    panel.setIgnoresMouseEvents(true);
    panel.setOpaque(false);
    panel.setHasShadow(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    unsafe { panel.setReleasedWhenClosed(false) };

    let content = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    let (bg, chip_bg) = (rounded_box(mtm, 0.67, 8.0), rounded_box(mtm, 0.6, 6.0));
    let (main, original, chip) = (label(mtm, 1.0), label(mtm, 0.8), label(mtm, 0.9));
    chip.setMaximumNumberOfLines(1);
    chip.setFont(Some(&NSFont::systemFontOfSize(CHIP_FONT)));
    for v in [&*bg as &NSView, &main, &original, &chip_bg, &chip] {
        content.addSubview(v);
    }
    panel.setContentView(Some(&content));
    let views = Views { panel, bg, main, original, chip_bg, chip, screen, font: Cell::new(0.0), shown: Cell::new(false) };
    place_panel(&views, 28.0);
    views
}

fn chip_text(status: &Status) -> Option<String> {
    match status {
        Status::Downloading { pct } => Some(format!("Downloading model… {pct}%")),
        Status::Error(e) => Some(format!("Error: {e}")),
        other => status_text(other).map(str::to_string),
    }
}

/// At most two lines on screen.
fn two_lines(text: &str) -> String {
    text.lines().take(2).collect::<Vec<_>>().join("\n")
}

fn set_text(l: &NSTextField, text: &str) {
    l.setStringValue(&NSString::from_str(text));
}

fn render(v: &Views, frame: &Frame) {
    if !frame.enabled {
        if v.shown.replace(false) {
            v.panel.orderOut(None);
        }
        return;
    }
    if !v.shown.replace(true) {
        v.panel.orderFrontRegardless();
    }
    let font = frame.font_size as f64;
    if (v.font.get() - font).abs() > 0.1 {
        place_panel(v, font);
    }
    let size = panel_size(v.screen, font);
    let max_text = size.width - 2.0 * PAD_X - 20.0;

    let parts = frame.line.as_ref().map(|line| match line {
        Line::Translated { text, original } => (text.as_str(), 1.0, original.as_deref()),
        Line::Native { text } => (text.as_str(), 1.0, None),
        Line::Pending { original } => (original.as_str(), 0.55, None),
    });
    match parts {
        None => {
            for view in [&*v.bg as &NSView, &v.main, &v.original] {
                view.setHidden(true);
            }
        }
        Some((text, alpha, original)) => {
            v.main.setFont(Some(&NSFont::boldSystemFontOfSize(font)));
            v.main.setPreferredMaxLayoutWidth(max_text);
            set_text(&v.main, &two_lines(text));
            v.main.setAlphaValue(alpha);
            let main_size = v.main.fittingSize();
            let orig_size = match original {
                Some(o) => {
                    v.original.setFont(Some(&NSFont::systemFontOfSize(font * 0.6)));
                    v.original.setPreferredMaxLayoutWidth(max_text);
                    set_text(&v.original, &two_lines(o));
                    v.original.setHidden(false);
                    v.original.fittingSize()
                }
                None => {
                    v.original.setHidden(true);
                    NSSize::new(0.0, 0.0)
                }
            };
            let text_w = main_size.width.max(orig_size.width).min(max_text);
            let (bw, bh) = (text_w + 2.0 * PAD_X, main_size.height + orig_size.height + 2.0 * PAD_Y);
            let x = (size.width - bw) / 2.0;
            v.bg.setFrame(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(bw, bh)));
            v.original.setFrame(NSRect::new(NSPoint::new(x + PAD_X, PAD_Y), NSSize::new(text_w, orig_size.height)));
            v.main.setFrame(NSRect::new(
                NSPoint::new(x + PAD_X, PAD_Y + orig_size.height),
                NSSize::new(text_w, main_size.height),
            ));
            v.bg.setHidden(false);
            v.main.setHidden(false);
        }
    }

    match frame.status.as_ref().and_then(chip_text) {
        None => {
            v.chip.setHidden(true);
            v.chip_bg.setHidden(true);
        }
        Some(text) => {
            set_text(&v.chip, &text);
            let s = v.chip.fittingSize();
            let (cw, ch) = (s.width + 16.0, s.height + 6.0);
            let y = size.height - ch - 4.0;
            v.chip_bg.setFrame(NSRect::new(NSPoint::new(8.0, y), NSSize::new(cw, ch)));
            v.chip.setFrame(NSRect::new(NSPoint::new(16.0, y + 3.0), s));
            v.chip.setHidden(false);
            v.chip_bg.setHidden(false);
        }
    }
}

/// Make `NSApplication::run` return (after `stop`, the run loop needs one more event to notice).
fn stop_app(app: &NSApplication) {
    app.stop(None);
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        app.postEvent_atStart(&event, true);
    }
}

/// Runs the overlay on the main thread until Quit is chosen in the menu, then returns, so the
/// caller can shut down its workers before the process exits. `view` is polled every 100 ms;
/// `on_ready` runs once the event loop is live (build the menu-bar icon there);
/// `on_tray_change` runs on the main thread after a menu change was saved.
pub fn run_overlay(
    view: impl Fn(Instant) -> Frame + 'static,
    on_ready: impl FnOnce() -> Option<Tray> + 'static,
    on_tray_change: impl Fn() + 'static,
) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("run_overlay must be called on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let views = build_views(mtm);
    let on_ready = RefCell::new(Some(on_ready));
    let tray: RefCell<Option<Tray>> = RefCell::new(None);

    let tick = RcBlock::new(move |_timer| {
        if let Some(f) = on_ready.borrow_mut().take() {
            *tray.borrow_mut() = f();
        }
        if let Some(t) = tray.borrow().as_ref() {
            match t.poll() {
                TrayAction::Quit => {
                    if let Some(mtm) = MainThreadMarker::new() {
                        stop_app(&NSApplication::sharedApplication(mtm));
                    }
                    return;
                }
                TrayAction::Changed => on_tray_change(),
                TrayAction::None => {}
            }
        }
        render(&views, &view(Instant::now()));
    });
    let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(TICK_S, true, &tick) };
    app.run();
    timer.invalidate();
    Ok(())
}
