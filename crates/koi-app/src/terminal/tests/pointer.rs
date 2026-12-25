use gpui_kit::test::TestWindowExt;
use gpui_kit::{CursorStyle, Modifiers, TestAppContext};
use koi_term::CommandBuilder;

use super::terminal;
use crate::terminal::TerminalEvent;

#[gpui_kit::test]
async fn pointer_follows_the_mouse_across_preview_and_chat(cx: &mut TestAppContext) {
    let mut command = CommandBuilder::new("/bin/sh");
    let output = "\x1b[?1049h\x1b[?2004h\x1b[?1003h\x1b[1;21H│\x1b[47m a.png \x1b[46m × \x1b[0m \
                  \x1b[44m b.png  × \x1b[0m  +  ›\x1b[2;21H│ PNG · 574 × 460\x1b[4;1H\x1b]8;;https://example.com/\x07高清图\x1b]8;;\x07\x1b[10;1H› ";
    command.args(["-c", "printf '%s' \"$1\"", "sh", output]);
    let (view, cx) = terminal(cx, command);
    view.condition::<TerminalEvent>(cx, |term, _| term.exit_code().is_some())
        .await;
    let geometry = cx.update(|window, cx| {
        window.render_frame(cx);
        view.read(cx).geometry.unwrap()
    });
    use CursorStyle::{Arrow, IBeam, PointingHand};
    for (row, column, expected) in [
        (0, 29, PointingHand),
        (0, 31, Arrow),
        (0, 40, PointingHand),
        (1, 32, Arrow),
        (3, 1, PointingHand),
        (9, 2, IBeam),
        (4, 6, Arrow),
    ] {
        let position = geometry.cells(row, column, 1).center();
        cx.simulate_mouse_move(position, None, Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(view.read(cx).pointer, expected, "cell ({row}, {column})");
        });
    }
}
