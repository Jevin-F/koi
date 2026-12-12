//! Remembering the size the user gives the main window.

use std::time::Duration;

use gpui_kit::*;
use koi_core::layout::WindowSize;

use super::WorkspaceView;

/// How long resizing must pause before the new size is saved.
const SETTLE: Duration = Duration::from_millis(500);

impl WorkspaceView {
    /// Saves the window size whenever the user resizes the window, skipping
    /// full screen, whose size is not chosen by the user.
    pub(super) fn track_window_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, |this, window, cx| {
            if window.is_fullscreen() || window.is_maximized() {
                return;
            }
            let bounds = window.bounds().size;
            let size = WindowSize::new(f32::from(bounds.width), f32::from(bounds.height));
            if size == this.workspace.window_size {
                return;
            }
            this.workspace.window_size = size;
            this.window_size_save = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                this.update_in(cx, |this, window, cx| this.persist(window, cx))
                    .ok();
            }));
        })
        .detach();
    }
}
