//! Direct PNG placements used by Codex's transcript, composer and preview. The PTY reader
//! tracks cursor positions and assembles chunks. Pixel decoding belongs off
//! the reader thread, so neither a redraw nor a large image stalls input.

mod scanner;

use std::sync::Arc;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi::Processor;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::CursorIcon;
use scanner::{Control, Scanner};

const MAX_PNG_BYTES: usize = 16 * 1024 * 1024;
const MAX_PICTURES: usize = 16;
const MAX_MEMORY: usize = 96 * 1024 * 1024;

/// One PNG and the rectangle it occupies, in zero-based terminal cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Image number assigned by the terminal application.
    pub id: u32,
    visible: bool,
    pub column: usize,
    pub line: usize,
    pub columns: usize,
    pub rows: usize,
    pub png: Arc<Vec<u8>>,
}

impl Picture {
    /// Bound the decoded size as well as the bytes received over the PTY.
    fn memory(&self) -> Option<usize> {
        let header = self.png.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
        let width = u32::from_be_bytes(header.get(..4)?.try_into().ok()?);
        let height = u32::from_be_bytes(header.get(4..8)?.try_into().ok()?);
        if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
            return None;
        }
        Some(self.png.len() + width as usize * height as usize * 4)
    }
}

#[derive(Default)]
struct Pictures {
    // A placement can be removed while its pixels remain available by id.
    // Hidden images share the same count and memory limits as visible ones.
    stored: Vec<Picture>,
    pending: Option<Picture>,
}

impl Pictures {
    fn clear(&mut self) -> bool {
        self.pending = None;
        !std::mem::take(&mut self.stored).is_empty()
    }

    fn delete(&mut self, id: Option<u32>, free: bool) -> bool {
        let mut changed = false;
        self.stored.retain_mut(|picture| {
            if id.is_some_and(|id| id != picture.id) {
                return true;
            }
            changed |= picture.visible;
            picture.visible = false;
            !free
        });
        changed
    }

    /// Only direct transfers are accepted. In particular, terminal output
    /// cannot ask Koi to read a local file or open a shared memory object.
    fn packet<T: EventListener>(&mut self, body: &[u8], term: &Term<T>) -> Option<bool> {
        let body = std::str::from_utf8(body).ok()?;
        let (header, data) = body.split_once(';').unwrap_or((body, ""));
        let field = |name: &str| {
            header.split(',').find_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                (key == name).then_some(value)
            })
        };
        let id = || field("i").unwrap_or("0").parse::<u32>().ok();
        let position = |picture: &mut Picture| {
            let cursor = term.grid().cursor.point;
            let dimension = |key, default| match field(key) {
                Some(value) => value.parse::<u16>().ok().map(usize::from),
                None => Some(default),
            };
            let columns = dimension("c", picture.columns)?;
            let rows = dimension("r", picture.rows)?;
            if columns == 0 || rows == 0 {
                return None;
            }
            picture.column = cursor.column.0;
            picture.line = cursor.line.0 as usize;
            picture.columns = columns;
            picture.rows = rows;
            picture.visible = true;
            Some(())
        };
        let mut picture = match field("a") {
            Some("d") => {
                self.pending = None;
                let what = field("d").unwrap_or("a");
                let target = match what {
                    "a" | "A" => None,
                    "i" | "I" => Some(id()?),
                    _ => return None,
                };
                return Some(self.delete(target, matches!(what, "A" | "I")));
            }
            Some("p") => {
                // Codex scrolls by sending d=i followed by a=p at the new cursor.
                let id = id()?;
                let stored = self.stored.iter_mut().find(|p| p.id == id)?;
                position(stored)?;
                return Some(true);
            }
            Some("T") if field("t").unwrap_or("d") == "d" && field("f") == Some("100") => {
                let mut picture = Picture {
                    id: id()?,
                    visible: false,
                    column: 0,
                    line: 0,
                    columns: 0,
                    rows: 0,
                    png: Arc::default(),
                };
                position(&mut picture)?;
                picture
            }
            None if header
                .split(',')
                .all(|s| s.starts_with("m=") || s.starts_with("q=")) =>
            {
                self.pending.take()?
            }
            _ => return None,
        };
        if picture.png.len() + data.len() / 4 * 3 > MAX_PNG_BYTES {
            return None;
        }
        STANDARD
            .decode_vec(data, Arc::make_mut(&mut picture.png))
            .ok()?;
        match field("m").unwrap_or("0") {
            "1" => {
                self.pending = Some(picture);
                return Some(false);
            }
            "0" => self.pending = None,
            _ => return None,
        }
        let needed = picture.memory()?;
        if needed > MAX_MEMORY {
            return None;
        }
        self.stored.retain(|old| old.id != picture.id);
        while self.stored.len() >= MAX_PICTURES
            || self
                .stored
                .iter()
                .filter_map(|old| old.memory())
                .sum::<usize>()
                + needed
                > MAX_MEMORY
        {
            self.stored.remove(0);
        }
        self.stored.push(picture);
        Some(true)
    }
}

/// The terminal parser with a parallel observer for image placements.
#[derive(Default)]
pub(crate) struct Output {
    parser: Processor,
    scanner: Scanner,
    pictures: Pictures,
    synchronized: bool,
    changed: bool,
    /// Last OSC 22 mouse shape requested in this read, separate from the text caret.
    pub(crate) cursor: Option<CursorIcon>,
}

impl Output {
    /// Returns a new snapshot only when a picture appeared or disappeared.
    pub(crate) fn advance<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        bytes: &[u8],
    ) -> Option<Vec<Picture>> {
        let mut start = 0;
        self.scanner.feed(bytes, |end, control| match control {
            Control::Cursor(icon) => self.cursor = Some(icon),
            Control::Sync(active) => self.synchronized = active,
            Control::Clear => self.changed |= self.pictures.clear(),
            Control::Packet(body) => {
                self.parser.advance(term, &bytes[start..end]);
                start = end;
                // In a synchronized redraw the cursor move preceding the
                // image may still be queued inside the VT parser.
                if self.parser.sync_bytes_count() != 0 {
                    self.parser.stop_sync(term);
                }
                if let Some(update) = self.pictures.packet(body, term) {
                    self.changed |= update;
                } else {
                    self.pictures.pending = None;
                }
            }
        });
        self.parser.advance(term, &bytes[start..]);
        // A read may end between removing a placement and putting it back.
        // Publish only the completed frame, even when the VT parser had to
        // flush early to tell us the cursor position.
        if self.synchronized || !std::mem::take(&mut self.changed) {
            return None;
        }
        Some(
            self.pictures
                .stored
                .iter()
                .filter(|p| p.visible)
                .cloned()
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GridSize;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::Config;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    fn terminal() -> Term<VoidListener> {
        Term::new(
            Config::default(),
            &GridSize {
                columns: 100,
                lines: 40,
                cell_width: 8,
                cell_height: 16,
            },
            VoidListener,
        )
    }

    fn place(id: u32, data: &str) -> String {
        format!("\x1b_Ga=T,t=d,f=100,i={id},c=16,r=8,C=1,q=2;{data}\x1b\\")
    }

    #[test]
    fn mouse_shapes_survive_split_output_and_reset_at_the_shell() {
        let mut output = Output::default();
        let mut term = terminal();
        for (message, expected) in [
            ("\x1b]22;pointer\x1b\\", Some(CursorIcon::Pointer)),
            ("\x1b]22;default\x07", Some(CursorIcon::Default)),
            ("\x1b]22;text\x07", Some(CursorIcon::Text)),
            ("\x1b]22;unknown\x07", None),
            ("\x1b]0;pointer\x1b\\", None),
            ("\x1b[?1049l", Some(CursorIcon::Default)),
        ] {
            for byte in message.as_bytes().chunks(1) {
                assert!(output.advance(&mut term, byte).is_none());
            }
            assert_eq!(output.cursor.take(), expected);
        }
    }

    #[test]
    fn synchronized_placement_survives_arbitrary_read_boundaries() {
        let (first, last) = PNG.split_at(32);
        let data = format!(
            "ab\x1b[?2026h\x1b7\x1b[8;54H\x1b_Ga=T,t=d,f=100,c=16,r=8,q=2,i=31,m=1,C=1;{first}\x1b\\\
             \x1b_Gm=0,q=2;{last}\x1b\\\x1b8\x1b[?2026lcd"
        );
        for step in [1, 2, 3, 17, 64, data.len()] {
            let mut output = Output::default();
            let mut term = terminal();
            let updates: Vec<_> = data
                .as_bytes()
                .chunks(step)
                .filter_map(|part| output.advance(&mut term, part))
                .collect();
            assert_eq!(updates.len(), 1);
            let picture = &updates[0][0];
            assert_eq!((picture.line, picture.column), (7, 53));
            assert_eq!((picture.columns, picture.rows), (16, 8));
            assert_eq!(STANDARD.encode(picture.png.as_slice()), PNG);
            assert_eq!(term.grid()[Line(0)][Column(2)].c, 'c');
            assert_eq!(term.grid().cursor.point.column, Column(4));
        }
    }

    #[test]
    fn scrolling_moves_the_same_pixels_without_publishing_an_empty_frame() {
        let mut output = Output::default();
        let mut term = terminal();
        let initial = output
            .advance(&mut term, place(49408, PNG).as_bytes())
            .unwrap();
        for row in (2..=20).chain((1..=19).rev()) {
            let redraw = format!(
                "\x1b[?2026h\x1b7\x1b[{row};3H\x1b_Ga=d,d=i,i=49408,q=2;\x1b\\\
                 \x1b_Ga=p,i=49408,c=30,r=8,C=1,q=2;\x1b\\\x1b8\x1b[?2026l"
            );
            let frames: Vec<_> = redraw
                .as_bytes()
                .chunks(1)
                .filter_map(|chunk| output.advance(&mut term, chunk))
                .collect();
            assert_eq!(frames.len(), 1);
            let [picture] = frames[0].as_slice() else {
                panic!("missing image")
            };
            assert!(Arc::ptr_eq(&initial[0].png, &picture.png));
            assert_eq!((picture.line, picture.column), (row - 1, 2));
            assert_eq!((picture.columns, picture.rows), (30, 8));
        }
    }

    #[test]
    fn hiding_an_image_preserves_it_until_freed_or_reset() {
        for (hide, free) in [("i", "I"), ("a", "A")] {
            let mut output = Output::default();
            let mut term = terminal();
            output.advance(&mut term, place(1, PNG).as_bytes());
            let hidden = format!("\x1b_Ga=d,d={hide},i=1;\x1b\\");
            let remove = format!("\x1b_Ga=d,d={free},i=1;\x1b\\");
            let show = b"\x1b[11;7H\x1b_Ga=p,i=1;\x1b\\";
            assert!(
                output
                    .advance(&mut term, hidden.as_bytes())
                    .unwrap()
                    .is_empty()
            );
            let shown = output.advance(&mut term, show).unwrap();
            assert_eq!((shown[0].line, shown[0].columns), (10, 16));
            output.advance(&mut term, hidden.as_bytes());
            output.advance(&mut term, remove.as_bytes());
            assert!(output.advance(&mut term, show).is_none());
            assert!(output.pictures.stored.is_empty());
        }
    }

    #[test]
    fn replace_delete_and_clear_leave_no_stale_placements() {
        for clear in ["\x1b[2J", "\x1b[?1049l", "\x1bc", "\x1b_Ga=d,d=A;\x1b\\"] {
            let mut output = Output::default();
            let mut term = terminal();
            let draw = format!(
                "{}{}\x1b[5;1H{}",
                place(1, PNG),
                place(2, PNG),
                place(1, PNG)
            );
            let all = output.advance(&mut term, draw.as_bytes()).unwrap();
            assert_eq!(all.len(), 2);
            assert_eq!(all[1].line, 4);
            let left = output
                .advance(&mut term, b"\x1b_Ga=d,d=I,i=2,q=2;\x1b\\")
                .unwrap();
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].id, 1);
            assert!(
                output
                    .advance(&mut term, clear.as_bytes())
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn rejects_file_transfers_invalid_data_and_oversized_dimensions() {
        let mut output = Output::default();
        let mut term = terminal();
        let mut huge = STANDARD.decode(PNG).unwrap();
        huge[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        for bad in [
            place(1, PNG).replace("t=d", "t=f"),
            place(1, PNG).replace("f=100", "f=32"),
            place(1, "!"),
            place(1, "AAAA"),
            place(1, &STANDARD.encode(huge)),
            place(1, PNG).replace("c=16", "c=0"),
            place(1, &"a".repeat(9000)),
            format!("\x1b_Gm=0,q=2;{PNG}\x1b\\"),
        ] {
            assert!(output.advance(&mut term, bad.as_bytes()).is_none());
        }
        assert!(
            output
                .advance(&mut term, place(1, PNG).as_bytes())
                .is_some()
        );
    }

    #[test]
    fn bounds_the_number_of_live_pictures() {
        let mut output = Output::default();
        let mut term = terminal();
        for id in 1..=MAX_PICTURES + 1 {
            output.advance(&mut term, place(id as u32, PNG).as_bytes());
        }
        assert_eq!(output.pictures.stored.len(), MAX_PICTURES);
        assert_eq!(output.pictures.stored[0].id, 2);
    }
}
