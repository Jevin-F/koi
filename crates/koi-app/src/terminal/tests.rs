//! Window tests backed by a real pseudo-terminal and an isolated clipboard.

mod copy;
mod pointer;

use std::path::PathBuf;

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext};
use koi_term::{CommandBuilder, GridSize, Palette, Session};

use super::TerminalView;

pub(super) fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(super) fn terminal(
    cx: &mut TestAppContext,
    command: CommandBuilder,
) -> (Entity<TerminalView>, &mut VisualTestContext) {
    cx.executor().allow_parking();
    let session = Session::spawn(
        command,
        GridSize {
            columns: 80,
            lines: 24,
            cell_width: 8,
            cell_height: 16,
        },
        Palette::default(),
    )
    .unwrap();
    let view = cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
        crate::terminal::init(cx);
        crate::settings::init(&koi_core::AppPaths::in_home(&root()), cx);
        cx.new(|cx| TerminalView::new(session, Palette::default(), cx))
    });
    let (_, cx) = cx.add_window_view(|window, cx| Root::new(view.clone(), window, cx));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let focus = view.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
    });
    (view, cx)
}
