//! The primary application window and its lifecycle.
//!
//! Closing the window hides the app instead of destroying the window, so
//! running agents keep their state. Clicking the Dock icon brings it back.
//! Other windows, such as the settings, close normally.

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::*;
use koi_core::AppPaths;
use koi_core::layout::MIN_WINDOW;
use rust_i18n::t;

use crate::app_menu::CloseWindow;
use crate::workspace::{self, WorkspaceView};
use crate::{APP_NAME, settings};

/// Key context of windows other than the main one, where cmd-w closes the window.
pub const SECONDARY_CONTEXT: &str = "SecondaryWindow";

struct MainWindow {
    handle: AnyWindowHandle,
    view: Entity<WorkspaceView>,
}

impl Global for MainWindow {}

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "cmd-w",
        CloseWindow,
        Some(SECONDARY_CONTEXT),
    )]);
}

/// Opens the main window where it was last placed, or centered on the
/// primary display at its saved size.
/// `problems` found during startup are shown in it.
pub fn open(paths: AppPaths, mut problems: Vec<String>, cx: &mut App) {
    let state = workspace::load(&paths.state_file(), &mut problems);
    let (bounds, display_id) =
        workspace::initial_bounds(state.window_size, state.window_place.as_ref(), cx);
    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id,
        window_min_size: Some(size(
            px(f32::from(MIN_WINDOW.0)),
            px(f32::from(MIN_WINDOW.1)),
        )),
        titlebar: Some(TitlebarOptions {
            title: Some(APP_NAME.into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let (handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
        window.on_window_should_close(cx, |_, cx| {
            cx.hide();
            false
        });
        settings::follow_system_appearance(window);
        cx.new(|cx| WorkspaceView::new(paths, state, problems, window, cx))
    })
    .expect("failed to open the main window");
    cx.set_global(MainWindow { handle, view });
}

/// Quits after confirming any unsaved editor changes.
pub fn quit(cx: &mut App) {
    let (handle, view) = {
        let main = cx.global::<MainWindow>();
        (main.handle, main.view.clone())
    };
    if !view.read(cx).has_unsaved_files(cx) {
        cx.quit();
        return;
    }
    handle
        .update(cx, |_, window, cx| {
            window.activate_window();
            window.open_alert_dialog(cx, |alert, _, _| {
                alert
                    .confirm()
                    .title(t!("files.quit_title"))
                    .description(t!("files.unsaved_quit"))
                    .ok_text(t!("action.quit", app = APP_NAME))
                    .ok_variant(ButtonVariant::Danger)
                    .on_ok(|_, _, cx| {
                        cx.quit();
                        true
                    })
            });
        })
        .ok();
}

/// Closes the active window; for the main window, hides the app instead.
pub fn close(cx: &mut App) {
    let main = cx.try_global::<MainWindow>().map(|window| window.handle);
    match cx.active_window() {
        Some(window) if Some(window) != main => {
            window
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        }
        _ => cx.hide(),
    }
}

/// Runs `update` on the workspace in the main window, if it is open.
pub fn update_workspace(
    cx: &mut App,
    update: impl FnOnce(&mut WorkspaceView, &mut Window, &mut Context<WorkspaceView>),
) {
    let Some((handle, view)) = cx
        .try_global::<MainWindow>()
        .map(|main| (main.handle, main.view.clone()))
    else {
        return;
    };
    handle
        .update(cx, |_, window, cx| {
            view.update(cx, |workspace, cx| update(workspace, window, cx))
        })
        .ok();
}

/// The workspace in the main window, if it is open.
pub fn workspace(cx: &App) -> Option<Entity<WorkspaceView>> {
    cx.try_global::<MainWindow>().map(|main| main.view.clone())
}

/// Brings the app and its window back to the front.
pub fn reopen(cx: &mut App) {
    cx.activate(true);
    for handle in cx.windows() {
        handle
            .update(cx, |_, window, _| window.activate_window())
            .expect("window listed by the app is open");
    }
}
