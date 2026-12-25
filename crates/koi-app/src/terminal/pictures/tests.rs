use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::WindowExt;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    ClipboardItem, DevicePixels, Entity, Image, ImageCacheError, ImageFormat, ImageSource,
    Modifiers, TestAppContext, VisualTestContext, point, px, size,
};
use koi_term::{CommandBuilder, codex_prompt};

use crate::terminal::tests::{root, terminal};
use crate::terminal::{Paste, TerminalEvent, TerminalView};

// A 3:4 PNG exposes the intrinsic-height overflow in a landscape window.
const PORTRAIT: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAMAAAAECAAAAABuRtrbAAAAC0lEQVR4nGNgQAUAABAAATm9j2UAAAAASUVORK5CYII=";

fn inline_image(cx: &mut TestAppContext) -> (Entity<TerminalView>, &mut VisualTestContext) {
    let file = root()
        .join("docs/screenshots/agents.png")
        .canonicalize()
        .unwrap();
    let url = format!("file://{}", file.display());
    let output = format!(
        "\x1b[?1000h\x1b[?1006h\x1b]8;;{url}\x07原图\x1b]8;;\x07 \
         \x1b]8;;https://example.com/\x07site\x1b]8;;\x07\
         \x1b[?2026h\x1b7\x1b[6;21H\x1b_Ga=T,t=d,f=100,c=10,r=4,q=2,i=8,m=0,C=1;{PORTRAIT}\x1b\\\
         \x1b8\x1b[?2026l"
    );
    let mut command = CommandBuilder::new("/bin/sh");
    command.args(["-c", "printf '%s' \"$1\"", "sh", &output]);
    terminal(cx, command)
}

fn assert_zoom_fits(cx: &mut VisualTestContext, selector: &'static str) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
    });
    let popup = cx.debug_bounds("dialog-0").unwrap();
    let image = cx.debug_bounds(selector).unwrap();
    assert!(
        popup.contains(&image.origin) && popup.contains(&image.bottom_right()),
        "{image:?} outside {popup:?}"
    );
    assert!(image.size.width > popup.size.width * 0.8);
    assert!(image.size.height > popup.size.height * 0.8);
    assert!((image.center().x - popup.center().x).abs() <= px(1.));
    assert!((image.center().y - popup.center().y).abs() <= px(1.));
}

#[gpui_kit::test]
async fn portrait_fits_after_resize_and_when_the_original_is_unavailable(cx: &mut TestAppContext) {
    let (view, cx) = inline_image(cx);
    view.condition::<TerminalEvent>(cx, |term, _| term.exit_code().is_some())
        .await;
    let wide = size(px(2200.), px(1280.));
    cx.simulate_resize(wide);
    cx.run_until_parked();
    let position = cx.update(|window, cx| {
        window.render_frame(cx);
        let term = view.read(cx);
        term.pictures[0]
            .drawable(term.geometry.unwrap())
            .unwrap()
            .0
            .center()
    });
    cx.simulate_click(position, Modifiers::none());
    assert_zoom_fits(cx, "terminal-zoom");
    cx.simulate_resize(size(px(520.), px(900.)));
    assert_zoom_fits(cx, "terminal-zoom");
    cx.simulate_resize(wide);
    assert_zoom_fits(cx, "terminal-zoom");
    cx.update(|window, cx| window.press("escape", cx));
    view.update(cx, |term, _| {
        term.pictures[0].original = Some(ImageSource::Custom(Arc::new(|_, _| {
            Some(Err(ImageCacheError::Asset("missing original".into())))
        })));
    });
    cx.simulate_click(position, Modifiers::none());
    assert_zoom_fits(cx, "terminal-zoom-placeholder");
}

#[gpui_kit::test]
async fn preview_and_links_survive_a_terminal_redraw(cx: &mut TestAppContext) {
    let (view, cx) = inline_image(cx);
    view.condition::<TerminalEvent>(cx, |term, _| term.exit_code().is_some())
        .await;
    cx.run_until_parked();
    let (file_pos, web_pos, image_pos) = cx.update(|window, cx| {
        window.render_frame(cx);
        let term = view.read(cx);
        let geometry = term.geometry.unwrap();
        let (area, picture) = term.pictures[0].drawable(geometry).unwrap();
        assert_eq!(area.origin, geometry.cells(5, 20, 10).origin);
        assert_eq!(
            area.size,
            size(geometry.cell.width * 10., geometry.cell.height * 4.)
        );
        assert_eq!(picture.size(0), size(DevicePixels(3), DevicePixels(4)));
        (
            geometry.cells(0, 1, 1).center(),
            geometry.cells(0, 6, 1).center(),
            area.center(),
        )
    });
    cx.simulate_click(file_pos, Modifiers::none());
    assert!(cx.opened_url().is_none());
    cx.simulate_click(
        file_pos,
        Modifiers {
            platform: true,
            ..Modifiers::none()
        },
    );
    let original = cx.opened_url().unwrap();
    assert!(original.starts_with("file:///") && original.ends_with("/docs/screenshots/agents.png"));
    cx.simulate_click(web_pos, Modifiers::none());
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com/"));

    cx.simulate_click(image_pos, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(!view.read(cx).focus_handle().is_focused(window));
    });
    let popup = cx.debug_bounds("dialog-0").unwrap();
    cx.update(|window, cx| {
        assert!(popup.size.width > window.viewport_size().width * 0.7);
        assert!(popup.size.height > window.viewport_size().height * 0.7);
        window.press("escape", cx);
        assert!(!window.has_active_dialog(cx));
        assert!(view.read(cx).focus_handle().is_focused(window));
    });
}

#[gpui_kit::test]
async fn resize_keeps_the_decoded_image_until_repaint_or_removal(cx: &mut TestAppContext) {
    let (view, cx) = inline_image(cx);
    view.condition::<TerminalEvent>(cx, |term, _| term.exit_code().is_some())
        .await;
    cx.run_until_parked();
    view.update(cx, |term, cx| {
        let image = term.pictures[0].image.clone().unwrap();
        let mut pic = term.pictures[0].picture.clone();
        term.begin_picture_resize(cx);
        term.set_pictures(vec![], cx);
        assert!(Arc::ptr_eq(
            term.pictures[0].image.as_ref().unwrap(),
            &image
        ));
        pic.line += 1;
        pic.png = Arc::new(pic.png.as_ref().clone());
        term.set_pictures(vec![pic], cx);
        assert_eq!(term.pictures[0].picture.line, 6);
        assert!(Arc::ptr_eq(
            term.pictures[0].image.as_ref().unwrap(),
            &image
        ));
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    view.update(cx, |term, cx| {
        assert_eq!(term.pictures.len(), 1);
        term.begin_picture_resize(cx);
        term.set_pictures(vec![], cx);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).pictures.is_empty()));
}

#[gpui_kit::test]
async fn paste_uses_the_native_image_shortcut_and_keeps_the_original_for_zoom(
    cx: &mut TestAppContext,
) {
    let mut command = CommandBuilder::new("/bin/sh");
    let prompt = "\x1b[?1049h\x1b[?2004h\x1b[?1000h\x1b[14;1H› ";
    let response = format!(
        "\x1b[?2026h\x1b7\x1b[10;3H\x1b_Ga=T,t=d,f=100,c=6,r=3,i=7,C=1;{PORTRAIT}\x1b\\\
         \x1b8[Image #1]\x1b[?2026l"
    );
    let second = format!(
        "\x1b[?2026h\x1b[14;1H\x1b[K\x1b[13;1H› [Image #1] [Image #2]\r\n  continued\
         \x1b7\x1b[9;3H\x1b_Ga=d,d=i,i=7;\x1b\\\x1b_Ga=p,i=7,c=6,r=3;\x1b\\\
         \x1b[9;10H\x1b_Ga=T,t=d,f=100,c=6,r=3,i=8,C=1;{PORTRAIT}\x1b\\\x1b8\x1b[?2026l"
    );
    let receiver = r#"
        stty raw -echo
        printf '%s' "$1"
        for frame in "$2" "$3"; do
            test "$(dd bs=1 count=1 2>/dev/null)" = "$(printf '\026')" || exit 7
            printf '%s' "$frame"
        done
    "#;
    command.args(["-c", receiver, "sh", prompt, &response, &second]);
    let (view, cx) = terminal(cx, command);
    view.condition::<TerminalEvent>(cx, |term, _| codex_prompt(&term.session.term()).is_some())
        .await;
    let original = Image::from_bytes(
        ImageFormat::Png,
        std::fs::read(root().join("docs/screenshots/agents.png")).unwrap(),
    );
    cx.write_to_clipboard(ClipboardItem::new_image(&original));
    cx.dispatch_action(Paste);
    view.condition::<TerminalEvent>(cx, |term, _| {
        !term.pictures.is_empty() || term.exit_code().is_some()
    })
    .await;
    let next = Image::from_bytes(
        ImageFormat::Png,
        std::fs::read(root().join("docs/screenshots/overview.png")).unwrap(),
    );
    cx.write_to_clipboard(ClipboardItem::new_image(&next));
    cx.simulate_keystrokes("ctrl-v");
    view.condition::<TerminalEvent>(cx, |term, _| term.exit_code().is_some())
        .await;
    cx.run_until_parked();
    let pos = cx.update(|window, cx| {
        window.render_frame(cx);
        let term = view.read(cx);
        assert_eq!(term.exit_code(), Some(Some(0)));
        assert_eq!(term.pictures.len(), 2);
        for (thumb, source) in term.pictures.iter().zip([&original, &next]) {
            assert_eq!(thumb.picture.line, 8);
            assert!(matches!(thumb.original.as_ref(), Some(ImageSource::Image(img)) if img.id == source.id));
        }
        term.pictures[1].drawable(term.geometry.unwrap()).unwrap().0.center()
    });
    cx.simulate_click(pos, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        let thumbs = &view.read(cx).pictures;
        assert!(!thumbs[0].original.as_ref().unwrap().is_asset_cached(cx));
        assert!(thumbs[1].original.as_ref().unwrap().is_asset_cached(cx));
    });
    cx.simulate_resize(size(px(520.), px(900.)));
    assert_zoom_fits(cx, "terminal-zoom");
    let popup = cx.debug_bounds("dialog-0").unwrap();
    cx.simulate_click(point(px(5.), popup.center().y), Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| assert!(!window.has_active_dialog(cx)));
}
