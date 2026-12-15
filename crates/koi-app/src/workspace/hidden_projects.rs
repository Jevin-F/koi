//! Hiding projects from the sidebar, the tab bar, the overview and the
//! running count. Their sessions keep running and stay in quick open; the
//! sidebar's menu shows them again.

use std::path::Path;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{IconName, Sizable};
use gpui_kit::*;
use rust_i18n::t;

use super::WorkspaceView;

impl WorkspaceView {
    pub(super) fn set_project_hidden(
        &mut self,
        root: &Path,
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.set_project_hidden(root, hidden) {
            self.persist(window, cx);
            cx.notify();
        }
    }

    pub(super) fn show_all_projects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.show_all_projects() {
            self.persist(window, cx);
            cx.notify();
        }
    }

    /// The sidebar's "more" button. It opens a searchable list of all
    /// projects, in alphabetical order, to pick which ones are shown.
    pub(super) fn render_sidebar_menu(&self, cx: &App) -> AnyElement {
        let filter = self.project_filter.clone();
        let input_focus = filter.read(cx).input_focus(cx);
        Popover::new("sidebar-menu")
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("sidebar-menu-button")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Ellipsis)
                    .tooltip(t!("action.show_projects"))
                    .cursor_pointer(),
            )
            .on_open_change({
                let filter = filter.clone();
                move |open, window, cx| {
                    if *open {
                        filter.update(cx, |filter, cx| filter.reset(window, cx));
                    }
                }
            })
            .track_focus(&input_focus)
            .p_1()
            .content(move |_, _, _| filter.clone())
            .into_any_element()
    }
}
