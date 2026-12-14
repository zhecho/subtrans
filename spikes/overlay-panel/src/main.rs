// THROWAWAY SPIKE: does a non-activating NSPanel show over another app's fullscreen Space?
// Also creates a "Sub" status item and prints where AppKit placed it.
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::*;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let screen = NSScreen::mainScreen(mtm).unwrap().frame();
    let (w, h) = (screen.size.width * 0.8, 110.0);
    let rect = NSRect::new(NSPoint::new((screen.size.width - w) / 2.0, 70.0), NSSize::new(w, h));
    let panel: Retained<NSPanel> = unsafe {
        NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setFloatingPanel(true);
    panel.setLevel(25); // after setFloatingPanel, which resets the level
    panel.setIgnoresMouseEvents(true);
    panel.setOpaque(false);
    panel.setHasShadow(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));

    let label = NSTextField::labelWithString(&NSString::from_str("- Ти си груб, Том.\n- Знам.  (NSPanel test)"), mtm);
    label.setTextColor(Some(&NSColor::whiteColor()));
    label.setFont(Some(&NSFont::systemFontOfSize(28.0)));
    label.setAlignment(NSTextAlignment::Center);
    label.setDrawsBackground(true);
    label.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.0, 0.65)));
    label.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h)));
    panel.setContentView(Some(&label));
    panel.orderFrontRegardless();

    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = item.button(mtm) {
        button.setTitle(&NSString::from_str("Sub"));
        if let Some(win) = button.window() {
            eprintln!("status item window frame: {:?}  screen width {}", win.frame(), screen.size.width);
        }
    }
    eprintln!("panel visible={} level={} behavior={:?}", panel.isVisible(), panel.level(), panel.collectionBehavior());
    app.run();
}
