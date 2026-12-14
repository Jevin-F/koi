//! Remembering the size and position the user gives the main window.

use std::time::Duration;

use gpui_kit::*;
use koi_core::layout::{WindowPlace, WindowSize};

use super::WorkspaceView;

/// How long moving or resizing must pause before the new bounds are saved.
const SETTLE: Duration = Duration::from_millis(500);

impl WorkspaceView {
    /// Saves the window size and position whenever the user moves or
    /// resizes the window, skipping full screen and maximized windows, whose
    /// bounds are not chosen by the user.
    pub(super) fn track_window_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, |this, window, cx| {
            if window.is_fullscreen() || window.is_maximized() {
                return;
            }
            let bounds = window.bounds();
            let size = WindowSize::new(f32::from(bounds.size.width), f32::from(bounds.size.height));
            let place = window
                .display(cx)
                .and_then(|display| display.uuid().ok())
                .map(|display| {
                    WindowPlace::new(
                        display.to_string(),
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                    )
                });
            if size == this.workspace.window_size && place == this.workspace.window_place {
                return;
            }
            this.workspace.window_size = size;
            this.workspace.window_place = place;
            this.window_bounds_save = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                this.update_in(cx, |this, window, cx| this.persist(window, cx))
                    .ok();
            }));
        })
        .detach();
    }
}

/// Bounds and display for the main window from the saved `size` and
/// `place`: at the saved position if its display is still connected, else
/// centered on the primary display.
pub fn initial_bounds(
    size: WindowSize,
    place: Option<&WindowPlace>,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    let wanted = gpui_kit::size(px(f32::from(size.width)), px(f32::from(size.height)));
    let display = place.and_then(|place| {
        cx.displays()
            .into_iter()
            .find(|display| {
                display
                    .uuid()
                    .is_ok_and(|id| id.to_string() == place.display)
            })
            .map(|display| (place, display))
    });
    let Some((place, display)) = display else {
        return (WindowBounds::centered(wanted, cx), None);
    };
    let area = display.bounds().size;
    let fitted = wanted.min(&area);
    let (x, y) = place.fit(
        (f32::from(fitted.width), f32::from(fitted.height)),
        (f32::from(area.width), f32::from(area.height)),
    );
    (
        WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), fitted)),
        Some(display.id()),
    )
}
