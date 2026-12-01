//! Shared read-only comparison find controls, used by dialogs, pinned tabs and native tests.
use crate::native_git_compare_viewport::{
    CompareFindNext, CompareFindPrevious, CompareHideFind, CompareShowFind, CompareViewport,
};
use crate::quick_open_ui::QuickOpenInput;
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use alera_gpui_desktop::visual_tokens::{BORDER, MUTED, TOOLBAR};
use gpui::Focusable;
use gpui::{div, prelude::*, px, rgb, App, Context, Entity, Window};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    Disableable as _, Sizable as _,
};
use std::{cell::Cell, rc::Rc};

fn find_button(id: String, label: String, enabled: bool) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .label(label)
        .disabled(!enabled)
}

#[derive(Clone)]
pub(super) struct CompareFindUi {
    pub(super) input: Entity<QuickOpenInput>,
    visible: Rc<Cell<bool>>,
    focus_requested: Rc<Cell<bool>>,
    case_sensitive: Rc<Cell<bool>>,
}

impl CompareFindUi {
    pub(super) fn new<T: 'static>(locale: UiLocale, cx: &mut Context<T>) -> Self {
        let input = cx.new(QuickOpenInput::new);
        input.update(cx, |input, cx| {
            input.set_placeholder(tr(locale, "Find in comparison"), cx);
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self {
            input,
            visible: Rc::new(Cell::new(false)),
            focus_requested: Rc::new(Cell::new(false)),
            case_sensitive: Rc::new(Cell::new(false)),
        }
    }

    pub(super) fn is_visible(&self) -> bool {
        self.visible.get()
    }

    fn ready(&self, window: &mut Window, cx: &mut App) -> bool {
        self.input
            .update(cx, |input, cx| input.form_action_ready(window, cx))
    }

    pub(super) fn show(&self, window: &mut Window, cx: &mut App) {
        self.visible.set(true);
        self.focus_requested.set(true);
        window.focus(&self.input.focus_handle(cx), cx);
    }

    fn hide(&self, viewport: &CompareViewport, window: &mut Window, cx: &mut App) {
        if self.visible.get() && self.ready(window, cx) {
            self.visible.set(false);
            self.focus_requested.set(false);
            window.focus(&viewport.focus, cx);
        }
    }

    fn navigate(
        &self,
        viewport: &CompareViewport,
        previous: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.visible.get() && self.ready(window, cx) {
            viewport.step_search(previous, window);
        }
    }

    pub(super) fn refresh(&self, viewport: &CompareViewport, window: &mut Window, cx: &App) {
        let query = if self.visible.get() {
            self.input.read(cx).query()
        } else {
            ""
        };
        viewport.refresh_search(query, self.case_sensitive.get(), window);
    }
}

pub(super) fn render_compare_find_toolbar<T: 'static>(
    find: &CompareFindUi,
    viewport: &CompareViewport,
    scope: &str,
    locale: UiLocale,
    window: &mut Window,
    cx: &mut Context<T>,
) -> gpui::AnyElement {
    if !find.is_visible() {
        return div().h(px(0.)).into_any_element();
    }

    // The native Input owns a different focus handle once first mounted.
    // Hand off after the toolbar's render cycle rather than relying on its
    // not-yet-mounted proxy handle.
    if find.focus_requested.replace(false) {
        let find = find.clone();
        cx.defer_in(window, move |_, window, cx| {
            if find.is_visible() {
                window.focus(&find.input.focus_handle(cx), cx);
            }
        });
    }
    let (current, count) = viewport.search_count();
    let previous = (find.clone(), viewport.clone());
    let next = (find.clone(), viewport.clone());
    let close = (find.clone(), viewport.clone());
    let case = find.clone();
    let case_sensitive = case.case_sensitive.get();
    div()
        .id(format!("compare-find-{scope}"))
        .key_context("AleraGpuiCompareFind")
        .flex()
        .flex_wrap()
        .items_center()
        .flex_shrink_0()
        .gap_1()
        .px_2()
        .py_1()
        .bg(rgb(TOOLBAR))
        .border_b_1()
        .border_color(rgb(BORDER))
        .child(div().flex_1().min_w(px(100.)).child(find.input.clone()))
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!("{current}/{count}")),
        )
        .child(
            find_button(
                format!("compare-find-prev-{scope}"),
                tr(locale, "Previous match"),
                count > 0,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                previous.0.navigate(&previous.1, true, window, cx);
                cx.notify();
            })),
        )
        .child(
            find_button(
                format!("compare-find-next-{scope}"),
                tr(locale, "Next match"),
                count > 0,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                next.0.navigate(&next.1, false, window, cx);
                cx.notify();
            })),
        )
        .child(
            find_button(
                format!("compare-find-case-{scope}"),
                tr(
                    locale,
                    if case_sensitive {
                        "Match case on"
                    } else {
                        "Match case off"
                    },
                ),
                true,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                if case.ready(window, cx) {
                    case.case_sensitive.set(!case.case_sensitive.get());
                    cx.notify();
                }
            })),
        )
        .child(
            find_button(
                format!("compare-find-close-{scope}"),
                tr(locale, "Close find"),
                true,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                close.0.hide(&close.1, window, cx);
                cx.notify();
            })),
        )
        .into_any_element()
}

pub(super) fn bind_compare_find_actions<T: 'static>(
    root: gpui::Stateful<gpui::Div>,
    find: &CompareFindUi,
    viewport: &CompareViewport,
    cx: &mut Context<T>,
) -> gpui::Stateful<gpui::Div> {
    let show = find.clone();
    let close = (find.clone(), viewport.clone());
    let previous = (find.clone(), viewport.clone());
    let next = (find.clone(), viewport.clone());
    root.key_context("AleraGpuiFileCompare")
        .on_action(cx.listener(move |_, _: &CompareShowFind, window, cx| {
            show.show(window, cx);
            cx.notify();
        }))
        .on_action(cx.listener(move |_, _: &CompareHideFind, window, cx| {
            close.0.hide(&close.1, window, cx);
            cx.notify();
        }))
        .on_action(cx.listener(move |_, _: &CompareFindPrevious, window, cx| {
            previous.0.navigate(&previous.1, true, window, cx);
            cx.notify();
        }))
        .on_action(cx.listener(move |_, _: &CompareFindNext, window, cx| {
            next.0.navigate(&next.1, false, window, cx);
            cx.notify();
        }))
}
