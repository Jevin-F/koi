use gpui_kit::test::TestWindowExt;
use gpui_kit::{ClipboardItem, Modifiers, MouseButton, TestAppContext, point, px};
use koi_term::{CommandBuilder, codex_prompt};

use super::terminal;
use crate::terminal::TerminalEvent;

#[gpui_kit::test]
async fn command_c_copies_the_local_selection_then_the_agent_selection(cx: &mut TestAppContext) {
    // The agent receives only the regular drag and Command-C. It paints the
    // highlight itself and sends the selected text back via OSC 52.
    let receiver = r#"
        stty raw -echo min 0 time 20
        expect_input() {
            test "$(dd bs=1 count="${#1}" 2>/dev/null)" = "$1" || exit 7
        }
        printf '%s' "$1"
        expect_input "$2"
        printf '%s' "$3"
        expect_input "$4"
        printf '%s' "$5"
    "#;
    let mut command = CommandBuilder::new("/bin/sh");
    command.args([
        "-c", receiver, "sh",
        "\x1b[?1049h\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[>7u\x1b[2;1H选择中文文字\x1b[3;1Hlocal\x1b[14;1H› ",
        "\x1b[<0;1;2M\x1b[<32;13;2M\x1b[<0;13;2m",
        "\x1b7\x1b[2;1H\x1b[7m选择中文文字\x1b[0m\x1b8",
        "\x1b[99;9u",
        "\x1b]52;c;6YCJ5oup5Lit5paH5paH5a2X\x1b\\",
    ]);
    let (view, cx) = terminal(cx, command);
    view.condition::<TerminalEvent>(cx, |term, _| codex_prompt(&term.session.term()).is_some())
        .await;
    let geometry = cx.update(|window, cx| {
        window.render_frame(cx);
        view.read(cx).geometry.unwrap()
    });
    let cell = |line, column| geometry.cells(line, column, 1).origin + point(px(1.), px(1.));
    cx.write_to_clipboard(ClipboardItem::new_string("old".into()));
    let shift = Modifiers {
        shift: true,
        ..Modifiers::none()
    };
    cx.simulate_mouse_down(cell(2, 0), MouseButton::Left, shift);
    cx.simulate_mouse_move(cell(2, 5), MouseButton::Left, shift);
    cx.simulate_mouse_up(cell(2, 5), MouseButton::Left, shift);
    cx.update(|window, cx| window.press("cmd-c", cx));
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().as_deref(),
        Some("local")
    );

    cx.simulate_mouse_down(cell(1, 0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(cell(1, 12), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(cell(1, 12), MouseButton::Left, Modifiers::none());
    cx.update(|window, cx| window.press("cmd-c", cx));
    view.condition::<TerminalEvent>(cx, |term, _| term.exit_code().is_some())
        .await;
    assert_eq!(cx.update(|_, cx| view.read(cx).exit_code()), Some(Some(0)));
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().as_deref(),
        Some("选择中文文字")
    );
}
