//! Window and sidebar sizing remembered between launches.

use serde::{Deserialize, Serialize};

const MIN_SIDEBAR: u16 = 280;
const MAX_SIDEBAR: u16 = 600;
const MIN_CONTENT: u16 = 300;

/// The user's preferred sidebar width, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SidebarWidth(u16);

impl Default for SidebarWidth {
    fn default() -> Self {
        Self(360)
    }
}

impl SidebarWidth {
    /// Records a manual resize within the supported width range.
    pub fn resize(&mut self, width: u16) {
        self.0 = width.clamp(MIN_SIDEBAR, MAX_SIDEBAR);
    }

    /// Fits the sidebar without changing the preference when the window shrinks.
    pub fn in_window(self, width: u16) -> u16 {
        self.0
            .clamp(MIN_SIDEBAR, MAX_SIDEBAR)
            .min(width.saturating_sub(MIN_CONTENT))
    }
}

/// The smallest window size, in logical pixels.
pub const MIN_WINDOW: (u16, u16) = (640, 400);

/// The size of the main window when it was last resized, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: u16,
    pub height: u16,
}

impl Default for WindowSize {
    fn default() -> Self {
        Self {
            width: 1540,
            height: 1120,
        }
    }
}

impl WindowSize {
    /// A window size no smaller than the minimum.
    pub fn new(width: f32, height: f32) -> Self {
        let fit =
            |value: f32, min: u16| (value.round().clamp(0., f32::from(u16::MAX)) as u16).max(min);
        Self {
            width: fit(width, MIN_WINDOW.0),
            height: fit(height, MIN_WINDOW.1),
        }
    }
}

/// Where the main window was last placed: the display it was on and its
/// top-left corner relative to that display, in logical pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlace {
    /// Identifier of the display, stable across launches.
    pub display: String,
    pub x: i32,
    pub y: i32,
}

impl WindowPlace {
    /// A place on `display` with the corner rounded to whole pixels.
    pub fn new(display: String, x: f32, y: f32) -> Self {
        let whole = |value: f32| value.round().clamp(i32::MIN as f32, i32::MAX as f32) as i32;
        Self {
            display,
            x: whole(x),
            y: whole(y),
        }
    }

    /// The corner at which a window of `window` size stays on a display of
    /// `display` size, moved as little as possible.
    pub fn fit(&self, window: (f32, f32), display: (f32, f32)) -> (f32, f32) {
        let fit = |value: i32, window: f32, display: f32| {
            (value as f32).clamp(0., (display - window).max(0.))
        };
        (
            fit(self.x, window.0, display.0),
            fit(self.y, window.1, display.1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_places_round_to_whole_pixels() {
        let place = WindowPlace::new("screen".into(), 120.6, -30.2);
        assert_eq!((place.x, place.y), (121, -30));
    }

    #[test]
    fn window_places_keep_the_window_on_its_display() {
        let place = WindowPlace::new("screen".into(), 200., 100.);
        assert_eq!(place.fit((800., 600.), (1920., 1080.)), (200., 100.));
        assert_eq!(place.fit((800., 600.), (900., 650.)), (100., 50.));
        assert_eq!(place.fit((2000., 1200.), (1920., 1080.)), (0., 0.));
        let off = WindowPlace::new("screen".into(), -50., -10.);
        assert_eq!(off.fit((800., 600.), (1920., 1080.)), (0., 0.));
    }

    #[test]
    fn window_sizes_respect_the_minimum() {
        assert_eq!(
            WindowSize::new(1203.6, 801.2),
            WindowSize {
                width: 1204,
                height: 801
            }
        );
        assert_eq!(
            WindowSize::new(10., -5.),
            WindowSize {
                width: MIN_WINDOW.0,
                height: MIN_WINDOW.1
            }
        );
        assert_eq!(WindowSize::new(1e9, f32::NAN).width, u16::MAX);
    }

    #[test]
    fn window_resizes_preserve_the_chosen_width() {
        let mut sidebar = SidebarWidth::default();
        sidebar.resize(420);
        assert_eq!(sidebar.in_window(1200), 420);
        assert_eq!(sidebar.in_window(1600), 420);
        assert_eq!(sidebar.in_window(640), 340);
        assert_eq!(sidebar.in_window(1200), 420);
    }

    #[test]
    fn bounds_and_saved_preferences_are_respected() {
        let mut sidebar = SidebarWidth::default();
        sidebar.resize(0);
        assert_eq!(sidebar.in_window(1200), MIN_SIDEBAR);
        sidebar.resize(u16::MAX);
        assert_eq!(sidebar.in_window(1200), MAX_SIDEBAR);
        assert_eq!(sidebar.in_window(200), 0);
        let loaded: SidebarWidth = serde_json::from_str("65535").unwrap();
        assert_eq!(loaded.in_window(1200), MAX_SIDEBAR);
        assert_eq!(
            serde_json::from_str::<SidebarWidth>(&serde_json::to_string(&sidebar).unwrap())
                .unwrap(),
            sidebar
        );
    }
}
