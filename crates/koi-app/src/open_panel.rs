//! Finds the folder picker again after it went behind other windows.

use objc2::{ClassType, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSOpenPanel};
use objc2_foundation::NSObjectProtocol;

/// Brings the open folder pickers of Koi to the front. Does nothing off the
/// main thread, where AppKit is unavailable, as in tests.
pub fn raise() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(mtm).windows() {
        if window.isKindOfClass(NSOpenPanel::class()) && window.isVisible() {
            window.makeKeyAndOrderFront(None);
        }
    }
}
