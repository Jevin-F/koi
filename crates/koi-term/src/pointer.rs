//! Mouse shapes for the visible terminal. Codex sends OSC 22 on links,
//! but paints its preview tabs as ordinary cells with a background.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor};

use crate::{CursorIcon, codex_prompt, link_at};

/// Resolve the application's pointer request and controls Koi knows about.
pub fn pointer_at<T: EventListener>(
    term: &Term<T>,
    point: Point,
    requested: CursorIcon,
) -> CursorIcon {
    let reporting = term.mode().intersects(TermMode::MOUSE_MODE);
    if requested == CursorIcon::Pointer
        || (reporting && preview_control(term, point))
        || link_at(term, point).is_some()
    {
        return CursorIcon::Pointer;
    }
    if requested != CursorIcon::Default {
        return requested;
    }
    if !reporting
        || codex_prompt(term).is_some_and(|row| {
            (row as i32..=term.grid().cursor.point.line.0).contains(&point.line.0)
        })
    {
        CursorIcon::Text
    } else {
        CursorIcon::Default
    }
}

fn preview_control<T: EventListener>(term: &Term<T>, point: Point) -> bool {
    if point.line != Line(0)
        || term.screen_lines() < 2
        || !term.mode().contains(TermMode::ALT_SCREEN)
    {
        return false;
    }
    let row = &term.grid()[Line(0)];
    let x = point.column.0;
    let Some(divider) = (0..x)
        .rev()
        .find(|&i| row[Column(i)].c == '│' && term.grid()[Line(1)][Column(i)].c == '│')
    else {
        return false;
    };
    // Hovering can change only the label's or only the close button's color.
    // The colored run still spans both, up to the unpainted gap between tabs.
    let painted = |i| row[Column(i)].bg != Color::Named(NamedColor::Background);
    let mut start = divider + 1;
    let mut has_tab = false;
    for i in divider + 1..term.columns() {
        if !painted(i) {
            start = i + 1;
        } else if row[Column(i)].c == '×' && i > start {
            let end = (i..term.columns())
                .find(|&col| !painted(col))
                .unwrap_or(term.columns());
            if (start..end).contains(&x) {
                return true;
            }
            has_tab = true;
        }
    }
    has_tab && matches!(row[point.column].c, '+' | '‹' | '›')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GridSize;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    fn terminal(output: &str) -> Term<VoidListener> {
        let size = GridSize {
            columns: 80,
            lines: 12,
            cell_width: 8,
            cell_height: 16,
        };
        let mut term = Term::new(Config::default(), &size, VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, output.as_bytes());
        term
    }

    #[test]
    fn preview_tab_labels_close_buttons_and_navigation_are_clickable() {
        let term = terminal(
            "\x1b[?1049h\x1b[?1003h\x1b[1;21H│\x1b[47m a.png \x1b[46m × \x1b[0m \
             \x1b[44m b.png  × \x1b[0m  +  ›\x1b[2;21H│ PNG · 574 × 460",
        );
        let at = |x| pointer_at(&term, Point::new(Line(0), Column(x)), CursorIcon::Default);
        for x in (21..31).chain(32..42).chain([44, 47]) {
            assert_eq!(at(x), CursorIcon::Pointer, "column {x}");
        }
        for x in [20, 31, 42, 50] {
            assert_eq!(at(x), CursorIcon::Default);
        }
        assert_eq!(
            pointer_at(&term, Point::new(Line(1), Column(32)), CursorIcon::Default),
            CursorIcon::Default
        );
    }

    #[test]
    fn plain_text_shells_links_and_the_composer_have_distinct_pointers() {
        let term = terminal("\x1b[?1049h\x1b[?2004h\x1b[?1003h× https://example.com\r\n› hello");
        let at = |y, x| pointer_at(&term, Point::new(Line(y), Column(x)), CursorIcon::Default);
        assert_eq!(at(0, 0), CursorIcon::Default);
        assert_eq!(at(0, 5), CursorIcon::Pointer);
        assert_eq!(at(1, 6), CursorIcon::Text);
        let shell = terminal("plain");
        assert_eq!(
            pointer_at(&shell, Point::default(), CursorIcon::Default),
            CursorIcon::Text
        );
        assert_eq!(
            pointer_at(&shell, Point::default(), CursorIcon::Pointer),
            CursorIcon::Pointer
        );
    }
}
