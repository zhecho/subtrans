//! The transparent, click-through subtitle panel, drawn with plain AppKit views on the main thread.
//!
//! A non-activating `NSPanel` is used because an ordinary app window (what egui/winit create) is
//! not shown over another app's fullscreen Space, even with `FullScreenAuxiliary` set.

use super::front::{ChromeActive, FrontApp, bar_visible, classify};
use super::model::{Frame, Line, Link, Notice, link_notice_text, menu_link, menu_status};
use super::screen::{Rect, WindowInfo, chrome_window, screen_for};
use crate::tray::{Tray, TrayAction};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBox, NSBoxType, NSColor, NSEvent,
    NSEventModifierFlags, NSEventType, NSFont, NSPanel, NSScreen, NSTextAlignment, NSTextField, NSTitlePosition,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption, kCGNullWindowID};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, ns_string};
use std::cell::{Cell, RefCell};
use std::time::Instant;

/// Distance between the bar and the bottom of the screen, in points.
const BOTTOM_MARGIN: f64 = 70.0;
/// How often the overlay re-reads the playback position.
const TICK_S: f64 = 0.1;
/// NSStatusWindowLevel: above normal and floating windows.
const LEVEL_STATUS: isize = 25;
/// Text that needs more than two lines is drawn smaller, but not below this size.
const MIN_FONT: f64 = 22.0;
const PAD_X: f64 = 14.0;
const PAD_Y: f64 = 6.0;
/// Look for Chrome's display every this many ticks (once a second).
const FOLLOW_EVERY: u32 = 10;

struct Views {
    panel: Retained<NSPanel>,
    bg: Retained<NSBox>,
    main: Retained<NSTextField>,
    original: Retained<NSTextField>,
    screen: Cell<NSRect>,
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
    let screen = v.screen.get();
    let size = panel_size(screen, font);
    let origin = NSPoint::new(screen.origin.x + (screen.size.width - size.width) / 2.0, screen.origin.y + BOTTOM_MARGIN);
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
    let bg = rounded_box(mtm, 0.67, 8.0);
    let (main, original) = (label(mtm, 1.0), label(mtm, 0.8));
    for v in [&*bg as &NSView, &main, &original] {
        content.addSubview(v);
    }
    panel.setContentView(Some(&content));
    let views = Views {
        panel,
        bg,
        main,
        original,
        screen: Cell::new(screen),
        font: Cell::new(0.0),
        shown: Cell::new(false),
    };
    place_panel(&views, 28.0);
    views
}

/// At most two lines on screen.
fn two_lines(text: &str) -> String {
    text.lines().take(2).collect::<Vec<_>>().join("\n")
}

fn set_text(l: &NSTextField, text: &str) {
    l.setStringValue(&NSString::from_str(text));
}

/// Put `text` in the label at `font` points, or smaller when it would wrap to more than two lines
/// and lose words (a large font on a small display). Returns the size of the label.
fn fit_text(l: &NSTextField, text: &str, font: f64, min: f64, max_width: f64, make: impl Fn(f64) -> Retained<NSFont>) -> NSSize {
    l.setPreferredMaxLayoutWidth(max_width);
    set_text(l, &two_lines(text));
    let mut font = font;
    loop {
        l.setFont(Some(&make(font)));
        l.setMaximumNumberOfLines(0);
        let whole = l.fittingSize();
        l.setMaximumNumberOfLines(2);
        let shown = l.fittingSize();
        if whole.height <= shown.height + 0.5 || font <= min {
            return shown;
        }
        font = (font * 0.92).max(min);
    }
}

/// The active app, as macOS reports it (needs no permission).
fn front_app() -> FrontApp {
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else { return FrontApp::Unknown };
    let is_self = u32::try_from(app.processIdentifier()).is_ok_and(|pid| pid == std::process::id());
    classify(app.bundleIdentifier().map(|id| id.to_string()).as_deref(), is_self)
}

fn render(v: &Views, frame: &Frame, chrome_active: bool) {
    if !bar_visible(frame.enabled, frame.only_over_chrome, chrome_active) {
        if v.shown.replace(false) {
            log::debug!("overlay: hidden");
            v.panel.orderOut(None);
        }
        return;
    }
    let font = frame.font_size as f64;
    if (v.font.get() - font).abs() > 0.1 {
        place_panel(v, font);
    }
    let size = panel_size(v.screen.get(), font);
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
            let main_size = fit_text(&v.main, text, font, MIN_FONT, max_text, NSFont::boldSystemFontOfSize);
            v.main.setAlphaValue(alpha);
            let orig_size = match original {
                Some(o) => {
                    v.original.setHidden(false);
                    fit_text(&v.original, o, font * 0.6, MIN_FONT * 0.6, max_text, NSFont::systemFontOfSize)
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
    // Last, so that the bar never comes back with the line from when it was hidden.
    if !v.shown.replace(true) {
        log::debug!("overlay: shown");
        v.panel.orderFrontRegardless();
    }
}

fn to_rect(r: NSRect) -> Rect {
    Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height }
}

/// The on-screen windows, front to back. Owner names and bounds need no Screen Recording permission.
fn window_list() -> Vec<WindowInfo> {
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) else { return Vec::new() };
    // A CFArray of CFDictionary is toll-free bridged to NSArray of NSDictionary.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> = unsafe { &*(&*list as *const _ as *const _) };
    let number = |d: &NSDictionary<NSString, AnyObject>, k: &NSString| {
        d.objectForKey(k).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.doubleValue())
    };
    list.iter()
        .filter_map(|d| {
            let owner = d.objectForKey(ns_string!("kCGWindowOwnerName"))?.downcast::<NSString>().ok()?.to_string();
            let layer = number(&d, ns_string!("kCGWindowLayer"))? as i64;
            let bounds = d.objectForKey(ns_string!("kCGWindowBounds"))?.downcast::<NSDictionary>().ok()?;
            // Its keys are strings (X, Y, Width, Height).
            let b: &NSDictionary<NSString, AnyObject> = unsafe { &*(&*bounds as *const NSDictionary).cast() };
            let (x, y) = (number(b, ns_string!("X"))?, number(b, ns_string!("Y"))?);
            let (w, h) = (number(b, ns_string!("Width"))?, number(b, ns_string!("Height"))?);
            Some(WindowInfo { owner, layer, bounds: Rect { x, y, w, h } })
        })
        .collect()
}

/// Move the panel to the display that shows Chrome's front window, if that changed. Also picks
/// up resolution and arrangement changes of the current display.
fn follow_chrome(v: &Views, mtm: MainThreadMarker) {
    let screens: Vec<NSRect> = NSScreen::screens(mtm).iter().map(|s| s.frame()).collect();
    let Some(primary) = screens.first() else { return };
    let rects: Vec<Rect> = screens.iter().copied().map(to_rect).collect();
    let current = rects.iter().position(|r| *r == to_rect(v.screen.get()));
    let chrome = chrome_window(&window_list(), primary.size.height);
    let target = screens[screen_for(&rects, chrome, current.unwrap_or(0))];
    log::debug!("overlay: chrome window {chrome:?}, displays {rects:?}, using {:?}", to_rect(target));
    if to_rect(target) != to_rect(v.screen.get()) {
        v.screen.set(target);
        place_panel(v, v.font.get());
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
    let ticks = Cell::new(0u32);
    let chrome_active = RefCell::new(ChromeActive::default());
    let notice = RefCell::new(Notice::default());
    let link_notice = RefCell::new(Notice::<Link>::default());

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
        ticks.set(ticks.get().wrapping_add(1));
        if ticks.get() % FOLLOW_EVERY == 1 {
            if let Some(mtm) = MainThreadMarker::new() {
                follow_chrome(&views, mtm);
            }
        }
        let now = Instant::now();
        let frame = view(now);
        let link_text = link_notice_text(&frame.link, crate::LINK_VERSION);
        let link_message = link_notice.borrow_mut().show(Some(frame.link.clone()), link_text, now);
        let status_message = notice.borrow_mut().update(frame.status.as_ref(), now);
        let message = link_message.or(status_message);
        if let Some(t) = tray.borrow().as_ref() {
            t.set_link(&menu_link(&frame.link, crate::LINK_VERSION));
            t.set_status(&menu_status(frame.status.as_ref()));
            t.set_model(&frame.model);
            t.set_player(&frame.player);
            t.set_notice(message.as_deref());
        }
        // Also while the rule is off, so that turning it on takes effect at once.
        let chrome_active = chrome_active.borrow_mut().update(front_app());
        render(&views, &frame, chrome_active);
    });
    let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(TICK_S, true, &tick) };
    // Also while a menu is open: the run loop then runs in event-tracking mode, and a timer in the
    // default mode alone stops, which freezes the subtitles on the last line.
    unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
    app.run();
    timer.invalidate();
    Ok(())
}
