//! The panel of textual references in the right sidebar.
use super::*;

impl Workbench {
    pub(super) fn render_references_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = crate::native_ui_language::ui_locale(cx);
        let search_generation = self.workspace_generation;
        let reference_count = self.references_matches.len();
        let reference_symbol = self.references_symbol.clone();
        let reference_truncated = self.references_truncated;
        let references_loading = self.references_loading;
        let references_error = self.references_error.clone();
        let reference_status = if references_loading {
            "Scanning saved workspace files for whole-word text matches…".to_owned()
        } else if let Some(error) = references_error {
            error
        } else if reference_symbol.is_none() {
            "Select a symbol in an Editor and choose Find References (Shift+F12).".to_owned()
        } else if reference_count == 0 {
            "No textual occurrences found in saved workspace files.".to_owned()
        } else {
            format!(
                "{reference_count} text match(es){}",
                if reference_truncated {
                    " · partial results"
                } else {
                    ""
                },
            )
        };
        let reference_rows = Arc::clone(&self.references_matches);
        div()
            .id("right-references-panel")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .h(px(SECTION_HEADER_HEIGHT))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(match &reference_symbol {
                                Some(symbol) => tr_message(locale, &format!("TEXT REFERENCES · {symbol}")),
                                None => tr(locale, "TEXT REFERENCES").into(),
                            }),
                    )
                    .child(
                        icon_button(
                            "references-run",
                            UiIcon::Search,
                            tr(locale, "Find References at Editor cursor (Shift+F12)"),
                            references_loading,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run_language_navigation(
                                alera_gpui_desktop::native_language_server::NavigationKind::References,
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        icon_button("references-clear", UiIcon::Close, tr(locale, "Clear References"), false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.clear_text_references(cx);
                            }),
                        ),
                    ),
            )
            .child(div().px_3().py_2().text_xs().text_color(rgb(MUTED)).child(tr(
                locale,
                "Textual word matches, not language-server references. Saved files only.",
            )))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &reference_status)),
            )
            .child({
                use alera_gpui_desktop::worktree_content_search::{
                    reference_starts_file, REFERENCE_HEADER_HEIGHT, REFERENCE_RESULT_ROW_HEIGHT,
                };
                let sizes = std::rc::Rc::new(
                    (0..reference_rows.len())
                        .map(|i| {
                            gpui::size(
                                px(0.),
                                px(REFERENCE_RESULT_ROW_HEIGHT
                                    + if reference_starts_file(&reference_rows, i) {
                                        REFERENCE_HEADER_HEIGHT
                                    } else {
                                        0.
                                    }),
                            )
                        })
                        .collect::<Vec<_>>(),
                );
                gpui_kit::base::v_virtual_list(
                    cx.entity(),
                    "reference-results-scroll",
                    sizes,
                    move |_, range, _, cx| {
                        range
                            .map(|i| {
                                let hit = reference_rows[i].clone();
                                let file_header = reference_starts_file(&reference_rows, i);
                                let snapshot = Arc::clone(&reference_rows);
                                let path = hit.hit.path.clone();
                                let file_name = path
                                    .file_name()
                                    .map(|value| value.to_string_lossy().to_string())
                                    .unwrap_or_else(|| path.display().to_string());
                                let path_hint = path.display().to_string();
                                let snippet = hit.hit.snippet.clone();
                                let position = format!("{}:{}", hit.hit.line, hit.hit.column);
                                div()
                                    .id(("reference-row", i))
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .h(px(REFERENCE_RESULT_ROW_HEIGHT
                                        + if file_header { REFERENCE_HEADER_HEIGHT } else { 0. }))
                                    .when(file_header, |row| {
                                        row.child(
                                            div()
                                                .id(("reference-file-header", i))
                                                .h(px(REFERENCE_HEADER_HEIGHT))
                                                .px_2()
                                                .py_0()
                                                .bg(rgb(PANEL))
                                                .border_b_1()
                                                .border_color(rgb(BORDER))
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(explorer_file_icon_element(
                                                    &file_name, false, false, 15.0, MUTED,
                                                ))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .flex_1()
                                                        .truncate()
                                                        .text_sm()
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .child(file_name),
                                                )
                                                .tooltip(move |window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(path_hint.clone())
                                                        .build(window, cx)
                                                }),
                                        )
                                    })
                                    .child({
                                        let row_item = gpui_kit::component::list::ListItem::new(("reference-match", i))
                                            .w_full()
                                            .min_w_0()
                                            .h(px(REFERENCE_RESULT_ROW_HEIGHT))
                                            .px_3()
                                            .py_1()
                                            .accessibility_label(format!("{} · {}", path.display(), position))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_1()
                                                    .child(div().text_xs().text_color(rgb(MUTED)).child(position))
                                                    .child(div().min_w_0().truncate().text_xs().child(snippet)),
                                            )
                                            .on_click(cx.listener({
                                                let hit = hit.clone();
                                                let snapshot = Arc::clone(&snapshot);
                                                move |this, event: &gpui::ClickEvent, window, cx| {
                                                    if this.workspace_generation == search_generation
                                                        && Arc::ptr_eq(&this.references_matches, &snapshot)
                                                    {
                                                        this.open_reference_hit_with_mode(
                                                            &hit,
                                                            Self::is_open_beside_modifier(&event.modifiers()),
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                }
                                            }));
                                        let menu_owner = cx.entity().downgrade();
                                        let menu_snapshot = Arc::clone(&snapshot);
                                        div()
                                            .id(("reference-match-menu", i))
                                            .w_full()
                                            .child(row_item)
                                            .context_menu(move |menu, _, cx| {
                                                Workbench::mark_native_context_menu_open(&menu_owner, cx);
                                                let locale = menu_owner
                                                    .upgrade()
                                                    .map(|entity| entity.read(cx).settings_menu_locale)
                                                    .unwrap_or_else(|| UiLocale::from_preference("system"));
                                                let owner = menu_owner.clone();
                                                let hit = hit.clone();
                                                let snapshot = Arc::clone(&menu_snapshot);
                                                menu.item(
                                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                        locale,
                                                        "Open in Other Pane",
                                                    ))
                                                    .on_click(
                                                        move |_, window, cx| {
                                                            let _ = owner.update(cx, |this, cx| {
                                                                if this.workspace_generation == search_generation
                                                                    && Arc::ptr_eq(&this.references_matches, &snapshot)
                                                                {
                                                                    this.open_reference_hit_with_mode(
                                                                        &hit, true, window, cx,
                                                                    );
                                                                }
                                                            });
                                                        },
                                                    ),
                                                )
                                            })
                                    })
                            })
                            .collect::<Vec<_>>()
                    },
                )
                .track_scroll(&self.references_results_scroll)
                .flex_1()
                .min_h_0()
                .w_full()
            })
            .into_any_element()
    }
}
