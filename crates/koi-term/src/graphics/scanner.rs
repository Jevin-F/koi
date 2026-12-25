//! Observe graphics commands without taking any bytes away from the VT parser.

use crate::CursorIcon;

/// Kitty data chunks are at most 4096 bytes, plus a short control header.
const MAX_PACKET: usize = 8192;
const ESC: u8 = 0x1b;

#[derive(Default)]
enum State {
    #[default]
    Text,
    Escape,
    Apc,
    Graphics,
    End,
    Csi,
    Osc,
    OscEnd,
}

pub(super) enum Control<'a> {
    Packet(&'a [u8]),
    Cursor(CursorIcon),
    Sync(bool),
    Clear,
}

/// Keeps partial escape sequences across reads of the pseudo-terminal.
#[derive(Default)]
pub(super) struct Scanner {
    state: State,
    body: Vec<u8>,
}

impl Scanner {
    /// Reports each command and the byte offset just after it in this read.
    pub(super) fn feed(&mut self, bytes: &[u8], mut found: impl FnMut(usize, Control<'_>)) {
        use State::*;
        for (index, &byte) in bytes.iter().enumerate() {
            self.state = match (&self.state, byte) {
                (Graphics, ESC) => End,
                (Osc, ESC) => OscEnd,
                (_, ESC) => Escape,
                (Escape, b']') => {
                    self.body.clear();
                    Osc
                }
                (Osc, 0x07) | (OscEnd, b'\\') => {
                    if let Some(icon) = self
                        .body
                        .strip_prefix(b"22;")
                        .and_then(|name| std::str::from_utf8(name).ok())
                        .and_then(|name| name.parse().ok())
                    {
                        found(index + 1, Control::Cursor(icon));
                    }
                    Text
                }
                (Osc, 0x20..=0x7e) if self.body.len() < 32 => {
                    self.body.push(byte);
                    Osc
                }
                (Escape, b'_') => Apc,
                (Apc, b'G') => {
                    self.body.clear();
                    Graphics
                }
                (Graphics, 0x20..=0x7e) if self.body.len() < MAX_PACKET => {
                    self.body.push(byte);
                    Graphics
                }
                (End, b'\\') => {
                    found(index + 1, Control::Packet(&self.body));
                    Text
                }
                (Escape, b'[') => {
                    self.body.clear();
                    Csi
                }
                (Csi, b'0'..=b'9' | b'?') if self.body.len() < 6 => {
                    self.body.push(byte);
                    Csi
                }
                (Csi, b'J') if self.body == b"2" => {
                    found(index + 1, Control::Clear);
                    Text
                }
                (Csi, b'h' | b'l') if self.body == b"?2026" => {
                    found(index + 1, Control::Sync(byte == b'h'));
                    Text
                }
                (Csi, b'h' | b'l')
                    if matches!(self.body.as_slice(), b"?1049" | b"?1047" | b"?47") =>
                {
                    found(index + 1, Control::Cursor(CursorIcon::Default));
                    found(index + 1, Control::Clear);
                    Text
                }
                (Escape, b'c') => {
                    found(index + 1, Control::Cursor(CursorIcon::Default));
                    found(index + 1, Control::Clear);
                    Text
                }
                _ => Text,
            };
        }
    }
}
