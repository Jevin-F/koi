//! The sidebar menu's project list: a search box over every project, each
//! row toggling whether it is shown, and a button showing them all.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use koi_core::fuzzy_match;
use rust_i18n::t;

use super::WorkspaceView;

const WIDTH: Pixels = px(280.);
const ROW_HEIGHT: Pixels = px(28.);
/// Rows shown before the list scrolls.
const VISIBLE_ROWS: f32 = 12.;

/// Lists projects for the sidebar menu, filtered by the search box.
pub struct ProjectFilter {
    input: Entity<InputState>,
    view: WeakEntity<WorkspaceView>,
    scroll: ScrollHandle,
    _input_events: Subscription,
}

impl ProjectFilter {
    pub fn new(
        view: WeakEntity<WorkspaceView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("workspace.filter_projects")));
        let input_events = cx.subscribe(&input, |this, _, event, cx| {
            if let InputEvent::Change = event {
                this.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        Self {
            input,
            view,
            scroll: ScrollHandle::new(),
            _input_events: input_events,
        }
    }

    /// Focus handle of the search box, focused when the menu opens.
    pub fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// Empties the search box, so the menu opens on the full list.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn update_view(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut WorkspaceView, &mut Context<WorkspaceView>),
    ) {
        self.view.update(cx, f).ok();
    }
}

impl Render for ProjectFilter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.view.upgrade() else {
            return div().into_any_element();
        };
        let query = self.input.read(cx).value();
        let workspace = &view.read(cx).workspace;
        let any_hidden = workspace.projects_by_name().iter().any(|p| p.hidden);
        let projects: Vec<_> = workspace
            .projects_by_name()
            .into_iter()
            .filter_map(|project| {
                let name = project.name();
                let found = fuzzy_match(&query, &name)?;
                Some((project.root.clone(), name, project.hidden, found.positions))
            })
            .collect();
        let theme = cx.theme();
        let (hover, muted, border) = (theme.list_hover, theme.muted_foreground, theme.border);
        let highlight = HighlightStyle {
            color: Some(theme.primary),
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let row = |id: ElementId| {
            h_flex()
                .id(id)
                .h(ROW_HEIGHT)
                .px_2()
                .gap_2()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
        };
        let rows: Vec<AnyElement> = projects
            .into_iter()
            .enumerate()
            .map(|(ix, (root, name, hidden, positions))| {
                let highlights = positions.into_iter().map(|at| {
                    let len = name[at..].chars().next().map_or(1, char::len_utf8);
                    (at..at + len, highlight)
                });
                let text = StyledText::new(name.clone()).with_highlights(highlights);
                row(("project-filter-item", ix).into())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.update_view(cx, |view, cx| {
                            view.set_project_hidden(&root, !hidden, window, cx)
                        });
                    }))
                    .child(div().w_4().flex_none().when(!hidden, |cell| {
                        cell.child(Icon::new(IconName::Check).xsmall())
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();
        v_flex()
            .w(WIDTH)
            .gap_1()
            .child(Input::new(&self.input).small().cleanable(true))
            .child(
                row("project-filter-show-all".into())
                    .when(!any_hidden, |row| {
                        row.cursor_default()
                            .text_color(muted)
                            .hover(|row| row.bg(transparent_black()))
                    })
                    .when(any_hidden, |row| {
                        row.on_click(cx.listener(|this, _, window, cx| {
                            this.update_view(cx, |view, cx| view.show_all_projects(window, cx));
                        }))
                    })
                    .child(div().w_4().flex_none())
                    .child(t!("action.show_all_projects")),
            )
            .child(div().h_px().bg(border))
            .child(
                v_flex()
                    .id("project-filter-list")
                    .max_h(ROW_HEIGHT * VISIBLE_ROWS)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .when(empty, |list| {
                list.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_sm()
                        .text_color(muted)
                        .child(t!("picker.no_match")),
                )
            })
            .into_any_element()
    }
}
