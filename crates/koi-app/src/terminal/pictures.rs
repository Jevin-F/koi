//! Decode visible terminal images in the background and release their
//! textures when the application replaces or deletes a placement.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::WindowExt;
use gpui_kit::*;
use koi_term::{Picture, codex_prompt};

use super::TerminalView;
use super::paint::Geometry;

pub(super) struct Resize {
    deferred: Option<Vec<Picture>>,
    _settle: Task<()>,
}

pub(super) struct Placement {
    picture: Picture,
    image: Option<Arc<RenderImage>>,
    original: Option<ImageSource>,
    _loading: Task<()>,
}

impl Placement {
    pub(super) fn release(self, cx: &mut App) {
        if let Some(image) = self.image {
            cx.drop_image(image, None);
        }
    }

    fn load(
        picture: Picture,
        original: Option<ImageSource>,
        cx: &mut Context<TerminalView>,
    ) -> Self {
        let source = picture.png.clone();
        let renderer = cx.svg_renderer();
        let loading = cx.spawn(async move |this, cx| {
            let bytes = source.clone();
            let image = cx
                .background_executor()
                .spawn(async move {
                    Image::from_bytes(ImageFormat::Png, bytes.as_ref().clone())
                        .to_image_data(renderer)
                })
                .await;
            this.update(cx, |view, cx| {
                if let Some(placement) = view
                    .pictures
                    .iter_mut()
                    .find(|p| Arc::ptr_eq(&p.picture.png, &source))
                {
                    if let Some(old) = placement.image.take() {
                        cx.drop_image(old, None);
                    }
                    placement.image = image.ok();
                    cx.notify();
                }
            })
            .ok();
        });
        Self {
            picture,
            image: None,
            original,
            _loading: loading,
        }
    }

    fn open(&self, preview: Arc<RenderImage>, window: &mut Window, cx: &mut App) {
        let source = self
            .original
            .clone()
            .unwrap_or_else(|| preview.clone().into());
        let cache = RetainAllImageCache::new(cx);
        window.open_dialog(cx, move |dialog, window, _| {
            let viewport = window.viewport_size();
            let thumbnail = preview.clone();
            let placeholder = move || {
                fitted_image(thumbnail.clone())
                    .debug_selector(|| "terminal-zoom-placeholder".into())
                    .into_any_element()
            };
            let original = source.clone();
            dialog
                .w(viewport.width * 0.88)
                .margin_top(viewport.height * 0.06)
                .p_3()
                .on_close(move |_, _, cx| original.remove_asset(cx))
                .child(
                    image_cache(cache.clone())
                        .flex()
                        .w_full()
                        .h(viewport.height * 0.82)
                        .child(
                            fitted_image(source.clone())
                                .id("terminal-zoom")
                                .debug_selector(|| "terminal-zoom".into())
                                .with_loading(placeholder.clone())
                                .with_fallback(placeholder),
                        ),
                )
        });
    }

    pub(super) fn drawable(
        &self,
        geometry: Geometry,
    ) -> Option<(Bounds<Pixels>, Arc<RenderImage>)> {
        let image = self.image.clone()?;
        let picture = &self.picture;
        let mut bounds = geometry.cells(picture.line, picture.column, picture.columns);
        bounds.size.height *= picture.rows as f32;
        Some((bounds, image))
    }
}

fn fitted_image(source: impl Into<ImageSource>) -> Img {
    // Keep the image's intrinsic aspect ratio from expanding its layout
    // outside the dialog before object-fit can scale the pixels.
    img(source)
        .flex()
        .size_full()
        .min_w_0()
        .min_h_0()
        .object_fit(ObjectFit::Contain)
}

impl TerminalView {
    pub(super) fn open_picture(
        &self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some(geometry) = self.geometry else {
            return false;
        };
        if self.session.term().grid().display_offset() != 0 {
            return false;
        }
        for placement in self.pictures.iter().rev() {
            if let Some((area, image)) = placement.drawable(geometry)
                && area.contains(&position)
            {
                placement.open(image, window, cx);
                return true;
            }
        }
        false
    }

    /// On resize Codex can delete an image one frame before retransmitting
    /// it. Keep the last frame briefly, but honor a real removal on settle.
    pub(super) fn begin_picture_resize(&mut self, cx: &mut Context<Self>) {
        let deferred = self
            .picture_resize
            .take()
            .and_then(|pending| pending.deferred);
        let settle = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            this.update(cx, |view, cx| {
                if let Some(pictures) = view
                    .picture_resize
                    .take()
                    .and_then(|pending| pending.deferred)
                {
                    view.set_pictures(pictures, cx);
                    cx.notify();
                }
            })
            .ok();
        });
        self.picture_resize = Some(Resize {
            deferred,
            _settle: settle,
        });
    }

    pub(super) fn set_pictures(&mut self, pictures: Vec<Picture>, cx: &mut Context<Self>) {
        if let Some(resize) = &mut self.picture_resize {
            if pictures.len() < self.pictures.len() {
                resize.deferred = Some(pictures);
                return;
            }
            resize.deferred = None;
        }
        let prompt = codex_prompt(&self.session.term());
        let mut old = std::mem::take(&mut self.pictures);
        for mut picture in pictures {
            // Scrolling shares the PNG. On resize Codex may retransmit the
            // same bytes. Both cases keep the current texture or pending task.
            let previous = old
                .iter()
                .position(|p| p.picture.id == picture.id)
                .map(|index| old.swap_remove(index));
            let placement = match previous {
                Some(mut existing) if existing.picture.png == picture.png => {
                    picture.png = existing.picture.png;
                    existing.picture = picture;
                    existing
                }
                Some(existing) if self.picture_resize.is_some() => {
                    let mut next = Placement::load(picture, existing.original, cx);
                    next.image = existing.image;
                    next
                }
                previous => {
                    if let Some(existing) = previous {
                        existing.release(cx);
                    }
                    let original = self.attachments.take(&picture, prompt);
                    Placement::load(picture, original, cx)
                }
            };
            self.pictures.push(placement);
        }
        for placement in old {
            placement.release(cx);
        }
    }
}

#[cfg(test)]
mod tests;
