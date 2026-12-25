//! Mouse input: text selection, scrollback, links and reporting to
//! applications.
//!
//! When the application enables mouse reporting, events go to it; holding
//! shift selects text instead. Command-click opens links outside the terminal.

use gpui_kit::*;
use koi_core::file_preview::{Preview, preview_for};
use koi_term::state::grid::{Dimensions, Scroll};
use koi_term::state::index::{Column, Line, Point as GridPoint, Side};
use koi_term::state::selection::{Selection, SelectionType};
use koi_term::state::term::TermMode;
use koi_term::{
    CursorIcon, Link, MouseButton as TermButton, MouseEvent as TermMouse, Terminal, encode_key,
    encode_mouse, link_at, pointer_at,
};

use super::{TerminalView, term_modifiers};

/// A viewport cell under the pointer, and which half of it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct CellHit {
    line: usize,
    column: usize,
    side: Side,
}

impl CellHit {
    fn grid_point(self, term: &Terminal) -> GridPoint {
        let offset = term.grid().display_offset() as i32;
        GridPoint::new(Line(self.line as i32 - offset), Column(self.column))
    }
}

fn term_button(button: MouseButton) -> Option<TermButton> {
    match button {
        MouseButton::Left => Some(TermButton::Left),
        MouseButton::Middle => Some(TermButton::Middle),
        MouseButton::Right => Some(TermButton::Right),
        MouseButton::Navigate(_) => None,
    }
}

impl TerminalView {
    pub(super) fn hit(&self, position: Point<Pixels>) -> Option<CellHit> {
        let geometry = self.geometry?;
        let term = self.session.term();
        let offset = position - geometry.origin;
        let x = (offset.x / geometry.cell.width).max(0.);
        let y = (offset.y / geometry.cell.height).max(0.);
        Some(CellHit {
            line: (y as usize).min(term.screen_lines() - 1),
            column: (x as usize).min(term.columns() - 1),
            side: if x.fract() < 0.5 {
                Side::Left
            } else {
                Side::Right
            },
        })
    }

    fn reports_mouse(&self, modifiers: &Modifiers) -> bool {
        !modifiers.shift && self.mode().intersects(TermMode::MOUSE_MODE)
    }

    pub(super) fn pointer_style(&self, hit: CellHit) -> CursorStyle {
        if self.selecting {
            return CursorStyle::IBeam;
        }
        let term = self.session.term();
        match pointer_at(&term, hit.grid_point(&term), self.requested_pointer) {
            CursorIcon::Pointer => CursorStyle::PointingHand,
            CursorIcon::Text => CursorStyle::IBeam,
            CursorIcon::ColResize | CursorIcon::EwResize => CursorStyle::ResizeLeftRight,
            CursorIcon::RowResize | CursorIcon::NsResize => CursorStyle::ResizeUpDown,
            CursorIcon::Grab => CursorStyle::OpenHand,
            CursorIcon::Grabbing => CursorStyle::ClosedHand,
            CursorIcon::Crosshair => CursorStyle::Crosshair,
            CursorIcon::NotAllowed => CursorStyle::OperationNotAllowed,
            _ => CursorStyle::Arrow,
        }
    }

    fn report(&self, event: TermMouse, modifiers: &Modifiers, hit: CellHit) {
        let bytes = encode_mouse(
            event,
            term_modifiers(modifiers),
            hit.column,
            hit.line,
            self.mode(),
        );
        if let Some(bytes) = bytes {
            self.session.write(&bytes);
        }
    }

    pub(super) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let (Some(hit), Some(button)) = (self.hit(event.position), term_button(event.button))
        else {
            return;
        };
        let reporting = self.reports_mouse(&event.modifiers);
        if button == TermButton::Left {
            self.consumed_press = false;
            if event.modifiers == Modifiers::none() && self.open_picture(event.position, window, cx)
            {
                // The terminal's default focus-on-press would steal focus back
                // from the dialog and send Escape to the running application.
                window.prevent_default();
                cx.stop_propagation();
                self.consumed_press = true;
                return;
            }
        }
        if button == TermButton::Left
            && (event.modifiers.platform || (reporting && event.modifiers == Modifiers::none()))
        {
            let link = {
                let term = self.session.term();
                link_at(&term, hit.grid_point(&term))
            };
            // Ordinary clicks on files go to Codex for its own preview.
            if event.modifiers.platform || matches!(link, Some(Link::Web(_))) {
                self.consumed_press = true;
                match link {
                    Some(Link::Web(url)) => cx.open_url(&url),
                    Some(Link::File { path, url }) => {
                        // Never launch arbitrary programs named by terminal output.
                        let image = path.canonicalize().ok().is_some_and(|target| {
                            target.is_file()
                                && preview_for(&target.to_string_lossy()) == Some(Preview::Image)
                        });
                        if image {
                            cx.open_url(&url);
                        } else {
                            cx.reveal_path(&path);
                        }
                    }
                    None => {}
                }
                return;
            }
        }
        if reporting {
            // A new application selection supersedes an earlier Shift-drag.
            if button == TermButton::Left && self.session.term().selection.take().is_some() {
                cx.notify();
            }
            self.last_reported = Some(hit);
            self.report(TermMouse::Press(button), &event.modifiers, hit);
            return;
        }
        if button != TermButton::Left {
            return;
        }
        let kind = match event.click_count {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        let mut term = self.session.term();
        term.selection = Some(Selection::new(kind, hit.grid_point(&term), hit.side));
        drop(term);
        self.selecting = true;
        cx.notify();
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(hit) = self.hit(event.position) else {
            return;
        };
        if self.selecting {
            let mut term = self.session.term();
            let point = hit.grid_point(&term);
            if let Some(selection) = &mut term.selection {
                selection.update(point, hit.side);
            }
            drop(term);
            cx.notify();
            return;
        }
        // Report movement once per cell, not once per pixel.
        let moved = self
            .last_reported
            .is_none_or(|last| (last.line, last.column) != (hit.line, hit.column));
        if moved && self.pointer_style(hit) != self.pointer {
            cx.notify();
        }
        if !self.reports_mouse(&event.modifiers)
            || (self.consumed_press && event.pressed_button == Some(MouseButton::Left))
        {
            self.last_reported = None;
            return;
        }
        if moved {
            self.last_reported = Some(hit);
            let motion = match event.pressed_button.and_then(term_button) {
                Some(button) => TermMouse::Drag(button),
                None => TermMouse::Move,
            };
            self.report(motion, &event.modifiers, hit);
        }
    }

    pub(super) fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Left && std::mem::take(&mut self.consumed_press) {
            return;
        }
        if self.selecting {
            self.selecting = false;
            let mut term = self.session.term();
            if term.selection.as_ref().is_some_and(Selection::is_empty) {
                term.selection = None;
            }
            cx.notify();
            return;
        }
        if self.reports_mouse(&event.modifiers)
            && let (Some(hit), Some(button)) = (self.hit(event.position), term_button(event.button))
        {
            self.report(TermMouse::Release(button), &event.modifiers, hit);
        }
    }

    pub(super) fn on_scroll_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(geometry) = self.geometry else {
            return;
        };
        let delta = event.delta.pixel_delta(geometry.cell.height).y;
        self.scroll_remainder += delta / geometry.cell.height;
        let lines = self.scroll_remainder.trunc();
        self.scroll_remainder -= lines;
        if lines == 0. {
            return;
        }
        let (count, up) = (lines.abs() as usize, lines > 0.);
        let mode = self.mode();

        if self.reports_mouse(&event.modifiers) {
            let Some(hit) = self.hit(event.position) else {
                return;
            };
            let wheel = if up {
                TermButton::WheelUp
            } else {
                TermButton::WheelDown
            };
            for _ in 0..count {
                self.report(TermMouse::Press(wheel), &event.modifiers, hit);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            // Full-screen apps without mouse support scroll with the arrow keys.
            let key = if up { "up" } else { "down" };
            if let Some(bytes) = encode_key(key, koi_term::Modifiers::default(), mode) {
                self.session.write(&bytes.repeat(count));
            }
        } else {
            self.session
                .term()
                .scroll_display(Scroll::Delta(lines as i32));
            cx.notify();
        }
    }
}
