//! Native Workbench previews share the existing Host terminal identity and input handlers.
use alera_gpui_desktop::terminal::TerminalViewportProposal;
use super::*;

pub(super) type LegacyTerminalPreview = (
    String,
    TerminalTabContextTarget,
    (u16, u16),
    Vec<(bool, Option<std::ops::Range<u16>>)>,
    Option<Vec<alera_gpui_desktop::vt_screen::StyledRow>>,
);

pub(super) struct LegacyTerminalPreviewStyle<'a> {
    pub(super) terminal_split_horizontal: bool,
    pub(super) terminal_font_family: &'a String,
    pub(super) terminal_font_size: f32,
    pub(super) terminal_line_height: f32,
    pub(super) terminal_cell_width_px: f32,
    pub(super) terminal_row_height_px: f32,
    pub(super) terminal_appearance: alera_gpui_desktop::terminal::TerminalGridAppearance,
    pub(super) terminal_theme_bg: u32,
    pub(super) terminal_theme_fg: u32,
    pub(super) terminal_theme_selection: u32,
}

impl Workbench {
    pub(super) fn render_legacy_terminal_preview(
        &self,
        terminal_secondary_output: Option<LegacyTerminalPreview>,
        inner_fit_target: Option<TerminalTabContextTarget>,
        viewport_observations: native_terminal_grid_ui::ViewportObservations,
        previous_viewport_observations: Vec<TerminalViewportProposal>,
        viewport_wake: Arc<workbench_idle_timers::IdleWakeSignal>,
        style: LegacyTerminalPreviewStyle<'_>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let LegacyTerminalPreviewStyle {
            terminal_split_horizontal,
            terminal_font_family,
            terminal_font_size,
            terminal_line_height,
            terminal_cell_width_px,
            terminal_row_height_px,
            terminal_appearance,
            terminal_theme_bg,
            terminal_theme_fg,
            terminal_theme_selection,
        } = style;
        if let Some((title, transcript_target, preview_dimensions, preview_selected_rows, styled_rows)) = terminal_secondary_output {
        let focus_target=transcript_target.clone();
        let copy_target=transcript_target.clone();
        let drop_target=transcript_target.clone();
        let release_target=transcript_target.clone();
        let padding_release_target=transcript_target.clone();
        let padding_move_target=transcript_target.clone();
        div()
            .id("terminal-secondary-preview")
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(rgb(terminal_theme_bg))
            .when(terminal_split_horizontal, |pane| pane.border_l_1())
            .when(!terminal_split_horizontal, |pane| pane.border_t_1())
            .border_color(rgb(BORDER))
            .child(native_git_compare_viewport::compare_toolbar_row("legacy-preview", &["focus","copy"])
                .id("terminal-secondary-focus")
                .h(px(TERMINAL_INNER_SPLIT_HEADER_HEIGHT))
                // PTY rows reserve this exact 28px: prevent
                // Flex shrinking the focus header in short panes.
                .flex_shrink_0()
                .min_w_0()
                .flex()
                .items_center()
                .px_2()
                .bg(rgb(PANEL))
                .text_sm()
                .child(div().id("terminal-secondary-focus-label").flex_1().min_w_0().truncate().cursor_pointer().child(format!(
                    "{}: {title} · {}",
                    tr(self.settings_menu_locale, "Second pane"),
                    tr(self.settings_menu_locale, "Click to focus"),
                )).on_click(cx.listener(move|this,_,window,cx|{
                    if this.legacy_preview_target_is_current(&focus_target)&&this.switch_terminal_split_focus(cx){
                        window.focus(&this.terminal_input.read(cx).focus_handle(cx),cx);
                    }
                })))
                .when(styled_rows.is_some(),|header|header.child(
                    div().id("terminal-secondary-copy").flex_shrink_0().px_1().cursor_pointer()
                        .text_color(rgb(MUTED)).child(tr(self.settings_menu_locale,"Copy selected rows"))
                        .on_click(cx.listener(move|this,_,_,cx|{
                            if this.legacy_preview_target_is_current(&copy_target){
                                this.copy_terminal_text_for_pane(PaneSlot::Secondary,true,cx);
                            }
                            cx.stop_propagation();
                        }))
                ))
                .on_drop(cx.listener(move|this, drag: &TerminalTabDrag, _, cx| {
                    if !this.legacy_preview_target_is_current(&drop_target)
                        ||this.terminal_pointer_capture.is_some()
                        ||this.terminal_key_sending||!this.terminal_key_queue.is_empty()
                        ||this.terminal_input.read(cx).composing()||this.secondary_terminal_input.read(cx).composing()
                        ||drag.workspace_generation != this.workspace_generation {
                        return;
                    }
                    if !drag.target.as_ref().is_some_and(|target| {
                        target.handle == drag.handle &&
                        this.terminals.context_target_is_live(target)
                    }) {
                        return;
                    }
                    if this.terminal_panes.drop_tab_on_secondary(&mut this.terminals, &drag.handle) {
                        this.terminal_drag_edge_pane=None;
                        this.terminal_line_selection=None;
                        this.terminal_key_release_gate.clear();
                        this.terminal_focus_lease=None;
                        this.clear_terminal_text_inputs(cx);
                        this.terminal_key_queue.clear();
                        this.terminal_key_queue_target = None;
                        this.save_terminal_layout();
                        this.refresh_terminal_output(cx);
                        this.refresh_terminal_split_output(cx);
                        cx.notify();
                    }
                })))
            .child(div()
                .id("terminal-secondary-scroll")
                // The mouse may be released in padding rather
                // than on a text row. Complete only this gesture.
                .on_mouse_up(gpui::MouseButton::Left,cx.listener(move|this,_,_,cx|{
                    this.finish_legacy_preview_gesture(&padding_release_target,cx);
                }))
                .on_mouse_move(cx.listener(move|this,_,_,_cx|{
                    if this.legacy_preview_target_is_current(&padding_move_target)
                        &&this.terminal_drag_edge_pane==Some(PaneSlot::Secondary){
                        this.terminal_drag_edge_pane=None;
                        if let Some(selection)=this.terminal_line_selection.as_mut(){selection.clear_drag_edge();}
                    }
                }))
                .on_mouse_up_out(gpui::MouseButton::Left,cx.listener(move|this,_,_,cx|{
                    this.finish_legacy_preview_gesture(&release_target,cx);
                }))
                .on_drop(cx.listener(|this, drag: &SidebarPathDrag, window, cx| {
                    this.drop_sidebar_path(drag, PaneSlot::Primary, true, window, cx);
                }))
                .on_drop(cx.listener(|this, drag: &ExplorerDragBatch, window, cx| {
                    this.drop_file_paths(drag, PaneSlot::Primary, true, window, cx);
                }))
                .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.drop_external_paths(paths.paths(), PaneSlot::Primary, true, window, cx);
                }))
                .relative()
                .child(native_terminal_grid_ui::probe(inner_fit_target.clone(), viewport_observations.clone(), previous_viewport_observations.clone(), viewport_wake.clone(), terminal_cell_width_px, terminal_row_height_px, terminal_appearance))
                .flex_1()
                .min_h_0()
                .min_w_0()
                .bg(rgb(terminal_theme_bg))
                .text_color(rgb(terminal_theme_fg))
                .when(styled_rows.is_some(), |pane| pane.overflow_x_scroll().overflow_y_scroll().whitespace_nowrap())
                .when(styled_rows.is_none(), |pane| pane.flex().flex_col().overflow_hidden())
                .px(px(terminal_appearance.padding_x))
                .py(px(terminal_appearance.padding_y))
                .font_family(terminal_font_family.clone())
                .font_weight(gpui::FontWeight(terminal_appearance.font_weight as f32))
                .text_size(px(terminal_font_size))
                .child(if let Some(rows) = styled_rows {
                    div()
                        .id("terminal-secondary-colored-grid")
                        .flex()
                        .flex_col()
                        .whitespace_nowrap()
                        .children(rows.into_iter().enumerate().map(|(row_index, row)| {
                            let (line_selected,word)=preview_selected_rows.get(row_index).cloned().unwrap_or_default();
                            let selected=line_selected;
                            let hit=native_terminal_grid_ui::RowHit::localized(self.settings_menu_locale);
                            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                            native_git_graph_workbench_smoke::record_legacy_preview_row(row_index,hit.clone(),terminal_cell_width_px,terminal_row_height_px);
                            let down_hit=hit.clone();
                            let move_hit=hit.clone();
                            let up_hit=hit.clone();
                            let wheel_hit=hit.clone();
                            let down_target=transcript_target.clone();
                            let move_target=transcript_target.clone();
                            let up_target=transcript_target.clone();
                            let wheel_target=transcript_target.clone();
                            let columns=row.columns;
                            div()
                                .id(("terminal-secondary-colored-row", row_index))
                                .whitespace_nowrap()
                                .flex_shrink_0()
                                .h(px(terminal_font_size * terminal_line_height))
                                .line_height(px(terminal_font_size * terminal_line_height))
                                .bg(rgb(if selected{terminal_theme_selection}else{terminal_theme_bg}))
                                .on_mouse_down(gpui::MouseButton::Left,cx.listener(move|this,event:&gpui::MouseDownEvent,window,cx|{
                                    if window.is_window_active()&&this.legacy_preview_frame_is_current(&down_target,preview_dimensions){
                                        if let Some(sample)=down_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                            this.terminal_pointer_down(PaneSlot::Secondary,sample,event.click_count,event.modifiers,cx);
                                            cx.stop_propagation();
                                        }
                                    }
                                }))
                                .on_mouse_move(cx.listener(move|this,event:&gpui::MouseMoveEvent,window,cx|{
                                    if window.is_window_active()&&event.pressed_button==Some(gpui::MouseButton::Left)
                                        &&this.legacy_preview_frame_is_current(&move_target,preview_dimensions){
                                        if let Some(sample)=move_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                            this.terminal_pointer_move(PaneSlot::Secondary,sample,Some(TerminalPointerButton::Left),event.modifiers,cx);
                                            cx.stop_propagation();
                                        }
                                    }
                                }))
                                .on_mouse_up(gpui::MouseButton::Left,cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx|{
                                    if this.legacy_preview_target_is_current(&up_target){
                                        if this.legacy_preview_frame_is_current(&up_target,preview_dimensions){
                                            let sample=up_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                            this.terminal_pointer_up(PaneSlot::Secondary,sample,cx);
                                        }else{this.finish_legacy_preview_gesture(&up_target,cx);}
                                        cx.stop_propagation();
                                    }
                                }))
                                .on_scroll_wheel(cx.listener(move|this,event:&gpui::ScrollWheelEvent,window,cx|{
                                    if this.legacy_preview_frame_is_current(&wheel_target,preview_dimensions){
                                        if let Some(sample)=wheel_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                            let lines=native_terminal_grid_ui::wheel_lines(event,terminal_row_height_px);
                                            if this.terminal_pointer_wheel(PaneSlot::Secondary,sample,lines,event.modifiers,cx){cx.stop_propagation();}
                                        }
                                    }
                                }))
                                .child(
                                    native_terminal_grid_ui::row_with_hit(
                                        row, terminal_cell_width_px, terminal_row_height_px,
                                        terminal_font_size, terminal_theme_bg, selected, terminal_appearance,Some(hit),word.map(|range|(range,terminal_theme_selection)).into_iter().collect(),
                                    ),
                                )
                        }))
                        .into_any_element()
                } else {
                    self.render_terminal_transcript(Some(transcript_target), "inner-split-transcript", cx)
                }))
            .children(self.render_mobile_driver_overlay(PaneSlot::Secondary, TERMINAL_INNER_SPLIT_HEADER_HEIGHT + 12.0, cx))
            .children(self.render_lost_agent_notice(PaneSlot::Secondary, TERMINAL_INNER_SPLIT_HEADER_HEIGHT + 12.0, cx))
            .into_any_element()
        } else {
            div().h(px(0.0)).into_any_element()
        }
    }

    /// Render one bounded page, scoped to the exact retained Host tab.
    /// Paging is local-only and never authorizes Terminal input.
    pub(super) fn render_terminal_transcript(
        &self, target: Option<TerminalTabContextTarget>, surface: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use alera_gpui_desktop::terminal::TranscriptPageMove;
        let Some((target, page)) = target.and_then(|target| {
            let index = self.terminals.index_for_context(&target)?;
            Some((target, self.terminals.tabs.get(index)?.transcript_page()))
        }) else {
            return div().into_any_element();
        };
        let locale = self.settings_menu_locale;
        let nav = |id: &'static str, label: String, movement: TranscriptPageMove, enabled: bool| {
            let target = target.clone();
            Button::new(id).ghost().compact().label(label).disabled(!enabled)
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.terminals.view_mode != TerminalViewMode::Transcript { return; }
                    let Some(index) = view.terminals.index_for_context(&target) else { return; };
                    if view.terminals.tabs[index].navigate_transcript(movement) { cx.notify(); }
                }))
        };
        let details = format!("{:.0}–{:.0} / {:.0} KiB",
            page.start as f64 / 1024., page.end as f64 / 1024., page.retained_bytes as f64 / 1024.);
        let dropped = page.discarded_bytes;
        let (left, right) = match surface {
            "primary-transcript" => self.terminal_top_row_insets(PaneSlot::Primary),
            "mixed-secondary-transcript" => self.terminal_top_row_insets(PaneSlot::Secondary),
            _ => (0.0, 0.0),
        };
        div().id(surface).flex_1().min_h_0().min_w_0().flex().flex_col()
            .child(native_git_compare_viewport::compare_toolbar_row(surface, &["older", "newer", "latest"])
                .flex().flex_wrap().flex_shrink_0().items_center().gap_1()
                .pl(px(left)).pr(px(right))
                .text_xs().text_color(rgb(MUTED))
                .child(nav("transcript-older", tr(locale, "Previous page"), TranscriptPageMove::Older, page.start > 0))
                .child(nav("transcript-newer", tr(locale, "Next page"), TranscriptPageMove::Newer, page.end < page.retained_bytes))
                .child(nav("transcript-latest", tr(locale, "Latest output"), TranscriptPageMove::Latest, !page.following_latest))
                .child(div().min_w_0().child(details))
                .when(dropped > 0, |row| row.child(div().min_w_0().child(tr_message(locale, &format!("{}: {:.0} KiB", tr(locale, "Earlier output discarded"), dropped as f64 / 1024.))))))
            .child(div().id(("transcript-page-scroll", if page.following_latest { u64::MAX } else { page.discarded_bytes + page.start as u64 }))
                .flex_1().min_h_0().min_w_0().overflow_x_scroll().overflow_y_scroll()
                .child(if page.text.is_empty() {
                    tr(locale, "No terminal content yet. Auto updates are enabled by default.")
                } else { page.text }))
            .into_any_element()
    }
}
