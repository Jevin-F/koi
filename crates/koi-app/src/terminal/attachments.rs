//! Only user-initiated pastes and drops can supply a full-size image. Codex
//! transmits a small thumbnail without the original path in its graphics data.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use koi_core::file_preview::{Preview, preview_for};
use koi_term::state::term::TermMode;
use koi_term::{Picture, codex_prompt, encode_key, encode_paste};

use super::{Paste, TerminalView};

#[derive(Default)]
pub(super) struct Attachments {
    waiting: VecDeque<(Instant, ImageSource)>,
}

impl Attachments {
    fn remember(&mut self, source: ImageSource) {
        if self.waiting.len() == 16 {
            self.waiting.pop_front();
        }
        self.waiting.push_back((Instant::now(), source));
    }

    pub(super) fn take(&mut self, picture: &Picture, prompt: Option<usize>) -> Option<ImageSource> {
        // The composer's thumbnails sit one blank row above the prompt.
        // Transcript images arriving during a paste must not consume its source.
        if prompt != Some(picture.line + picture.rows + 1) {
            return None;
        }
        while let Some((start, source)) = self.waiting.pop_front() {
            if start.elapsed() < Duration::from_secs(5) {
                return Some(source);
            }
        }
        None
    }

    pub(super) fn clear(&mut self) {
        self.waiting.clear();
    }
}

fn image_path(path: &Path) -> bool {
    path.is_absolute()
        && path.to_str().is_some_and(|text| {
            !text.chars().any(char::is_control) && preview_for(text) == Some(Preview::Image)
        })
}

impl TerminalView {
    pub(super) fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let composer = codex_prompt(&self.session.term()).is_some();
        if composer {
            if let [ClipboardEntry::Image(_)] = item.entries() {
                self.paste_image(item, cx);
                return;
            }
            if let Some(ClipboardEntry::ExternalPaths(files)) = item.entries().first()
                && files.paths().iter().all(|p| image_path(p))
            {
                self.paste_paths(files, cx);
                return;
            }
        }
        if let Some(text) = item.text() {
            let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
            if composer && image_path(Path::new(&text)) {
                self.attachments.remember(Path::new(&text).into());
            }
            self.send_input(&encode_paste(&text, bracketed), cx);
        }
    }

    pub(super) fn paste_image(&mut self, item: ClipboardItem, cx: &mut Context<Self>) {
        let Some(ClipboardEntry::Image(image)) = item.into_entries().next() else {
            return;
        };
        // Let Codex read the native clipboard. No temporary file or encoded
        // image data needs to be written to the user's command line.
        let modifiers = koi_term::Modifiers {
            control: true,
            ..Default::default()
        };
        if let Some(key) = encode_key("v", modifiers, self.mode()) {
            self.attachments.remember(Arc::new(image).into());
            self.send_input(&key, cx);
        }
    }

    pub(super) fn drop_images(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if codex_prompt(&self.session.term()).is_some() {
            window.focus(&self.focus, cx);
            self.paste_paths(files, cx);
        }
    }

    fn paste_paths(&mut self, files: &ExternalPaths, cx: &mut Context<Self>) {
        for path in files.paths().iter().filter(|p| image_path(p)) {
            self.attachments.remember(path.clone().into());
            self.send_input(&encode_paste(&path.to_string_lossy(), true), cx);
        }
    }
}
