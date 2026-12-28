//! Native editor's optional local tab strip and tab actions.
use super::*;
use alera_gpui_desktop::native_i18n::tr;

pub(super) struct EditorLocalTabSnapshot {
    tab_labels: Vec<EditorTabLabel>,
    drag_identities: Vec<Option<EditorTabDragIdentity>>,
    active_tab: Option<usize>,
    tab_count: usize,
    tab_guards: Vec<Option<EditorSaveGuard>>,
    locale: alera_gpui_desktop::native_i18n::UiLocale,
}

impl NativeEditor {
    pub(super) fn editor_local_tab_snapshot(&self) -> EditorLocalTabSnapshot {
        let tab_labels = self.tabs.tab_labels();
        let drag_identities: Vec<_> = (0..tab_labels.len())
            .map(|index| self.tabs.drag_identity_at(index))
            .collect();
        let active_tab = self.tabs.active_index();
        let tab_count = tab_labels.len();
        let tab_guards: Vec<_> = (0..tab_count).map(|index| self.tabs.tab_guard_at(index)).collect();
        EditorLocalTabSnapshot { tab_labels, drag_identities, active_tab, tab_count, tab_guards, locale: self.locale }
    }

    pub(super) fn render_editor_local_tabs(
        show_local_tab_strip: bool,
        snapshot: EditorLocalTabSnapshot,
        cx: &mut Context<Self>,
    ) -> [gpui::AnyElement; 2] {
        let EditorLocalTabSnapshot { tab_labels, drag_identities, active_tab, tab_count, tab_guards, locale } = snapshot;
        [
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                // GPUI .flex() sets display:flex; apply .hidden() *after*
                // display-changing methods or the local tab row reappears.
                .when(!show_local_tab_strip, |row| row.hidden())
                .child(
                    div()
                        .id("editor-tab-scroll")
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .overflow_x_scroll()
                        .children(tab_labels.into_iter().zip(drag_identities).enumerate().map(
                            |(index, (label, drag_identity))| {
                                let active = active_tab == Some(index);
                                let drag_title = label.title.clone();
                                div()
                                    .id(("editor-file-tab", index))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(("editor-file-tab-select", index))
                                            .cursor_pointer()
                                            .text_sm()
                                            .text_color(rgb(if active {
                                                EDITOR_TEXT
                                            } else {
                                                MUTED_TEXT
                                            }))
                                            .child(format!(
                                                "{}{}",
                                                label.title,
                                                if label.dirty { " ●" } else { "" }
                                            ))
                                            .on_mouse_up(
                                                MouseButton::Middle,
                                                cx.listener(move |this, _, window, cx| {
                                                    this.request_close_at(index, window, cx);
                                                }),
                                            )
                                            .on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.activate_tab(index, cx);
                                                    window.focus(&this.focus, cx);
                                                },
                                            ))
                                            .on_drag(
                                                EditorTabDrag {
                                                    identity: drag_identity,
                                                },
                                                move |_, _, _, cx| {
                                                    cx.new(|_| EditorTabDragPreview {
                                                        title: drag_title.clone(),
                                                    })
                                                },
                                            )
                                            .on_drop(cx.listener(
                                                move |this, payload: &EditorTabDrag, _, cx| {
                                                    if let Some(identity) = &payload.identity {
                                                        if this
                                                            .tabs
                                                            .move_tab_identity(identity, index)
                                                        {
                                                            this.status =
                                                                "Editor tab reordered".into();
                                                            this.on_tab_navigation(cx);
                                                        }
                                                    }
                                                },
                                            ))
                                            .context_menu(Self::tab_context_menu(cx.entity().downgrade(), tab_guards[index].clone())),
                                    )
                                    .child(
                                        native_components::action_button(
                                            ("editor-file-tab-close", index),
                                            tr(locale, "Close"),
                                            false, false,
                                        ).tab_stop(false)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.request_close_at(index, window, cx);
                                            })),
                                    )
                            },
                        ))
                        .child(
                            div()
                                .id("editor-tab-empty-area")
                                .flex_1()
                                .min_w(px(40.0))
                                .h(px(28.0))
                                .on_click(cx.listener(
                                    |this, event: &gpui::ClickEvent, window, cx| {
                                        if event.click_count() == 2 {
                                            this.new_untitled_tab(window, cx);
                                        }
                                    },
                                )),
                        ),
                )
                .child(
                    native_components::compact_action("editor-tab-new-file", tr(locale, "+ New File"), true)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.new_untitled_tab(window, cx);
                        })),
                ).into_any_element(),
            div()
                .flex()
                .gap_3()
                .px_3()
                .py_1()
                .text_sm()
                .text_color(rgb(MUTED_TEXT))
                .when(!show_local_tab_strip, |row| row.hidden())
                .child(
                    native_components::compact_action("editor-tab-previous", tr(locale, "◀ Tab"), tab_count > 1).tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.kit_has_pending_input(cx) && this.tabs.activate_previous() {
                                this.on_tab_navigation(cx);
                            }
                        })),
                )
                .child(
                    native_components::compact_action("editor-tab-next", tr(locale, "Tab ▶"), tab_count > 1).tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.kit_has_pending_input(cx) && this.tabs.activate_next() {
                                this.on_tab_navigation(cx);
                            }
                        })),
                )
                .child(
                    native_components::compact_action("editor-tab-move-left", tr(locale, "Move ←"), active_tab.is_some_and(|index| index > 0)).tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(index) = this.tabs.active_index() {
                                if index > 0 && this.tabs.move_tab(index, index - 1) {
                                    this.status = "Editor tab moved left".into();
                                    this.on_tab_navigation(cx);
                                }
                            }
                        })),
                )
                .child(
                    native_components::compact_action("editor-tab-move-right", tr(locale, "Move →"), active_tab.is_some_and(|index| index + 1 < tab_count)).tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(index) = this.tabs.active_index() {
                                if this.tabs.move_tab(index, index + 1) {
                                    this.status = "Editor tab moved right".into();
                                    this.on_tab_navigation(cx);
                                }
                            }
                        })),
                )
                .child(
                    native_components::compact_action("editor-tab-close-others", tr(locale, "Close others"), tab_count > 1).tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_other_clean_tabs(cx);
                        })),
                )
                .child(
                    native_components::compact_action("editor-tab-close-right", tr(locale, "Close right"), active_tab.is_some_and(|index| index + 1 < tab_count)).tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_clean_tabs_to_right(cx);
                        })),
                ).into_any_element(),
        ]
    }
}
