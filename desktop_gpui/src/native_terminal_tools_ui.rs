//! Classic terminal search and prompt composition for the docked mixed panes.
//! The auxiliary input is separate from the raw terminal IME capture. No
//! text reaches a PTY until an explicit, exact-owner Composer submission.
use super::*;
use alera_gpui_desktop::vt_screen::{TerminalSearchResults, TERMINAL_SEARCH_CHUNK_ROWS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TerminalToolKind {
    Search,
    Composer,
}

pub(super) struct NativeTerminalTool {
    ticket: u64,
    pane: PaneSlot,
    target: TerminalTabContextTarget,
    kind: TerminalToolKind,
    input: Entity<QuickOpenInput>,
    query: String,
    search: TerminalSearchResults,
    selected: usize,
    query_ticket: u64,
    scan_ticket: u64,
    observation: Option<gpui::Subscription>,
}

/// Read-only view of the real overlay for the opt-in Workbench UI fixture.
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) struct TerminalSearchSmokeState {
    pub ticket: u64,
    pub input: Entity<QuickOpenInput>,
    pub scanned_query: String,
    pub hits: usize,
    pub selected: usize,
    pub fresh: bool,
    pub highlight: Option<usize>,
}

pub(super) struct NativeComposerDraft {
    target: TerminalTabContextTarget,
    input: Entity<QuickOpenInput>,
    pending: Option<ComposerPending>,
    uncertain: bool,
    message: Option<&'static str>,
}

struct ComposerPending {
    request_id: u64,
    stream_epoch: String,
    text: String,
}

impl Workbench {
    /// The mixed projection, active Host preview and active pane must all
    /// agree. Never infer a terminal from the last selected global index when
    /// an Editor/Git/Explorer/Dashboard surface is actually visible.
    pub(super) fn terminal_tool_target(&self, pane: PaneSlot) -> Option<TerminalTabContextTarget> {
        if self.global_agent_maximized
            || self.center_view != CenterView::Terminal
            || self.terminal_panes.secondary.is_some()
            || self.mixed_panes.focused_pane() != pane
            || (pane == PaneSlot::Primary
                && (self.center_git_conflict_visible()
                    || self.git_original_active
                    || self.explorer_preview_active))
        {
            return None;
        }
        let WorkbenchTabIdentity::Host(target) = self.mixed_panes.active_in(pane)? else {
            return None;
        };
        let index = self.terminals.index_for_context(target)?;
        if self.terminals.active_tab != Some(index)
            || self.terminal_index_in_pane(pane) != Some(index)
            || self.host_tab_is_detached(target)
            || !self.terminals.context_target_is_live(target)
        {
            return None;
        }
        Some(target.clone())
    }

    pub(super) fn terminal_tool_available(&self, pane: PaneSlot, kind: TerminalToolKind) -> bool {
        self.terminal_tool_target(pane).is_some()
            && (kind != TerminalToolKind::Search
                || self.terminals.view_mode == TerminalViewMode::Screen)
    }

    fn current_terminal_tool(&self, ticket: u64) -> Option<&NativeTerminalTool> {
        self.terminal_tool.as_ref().filter(|tool| {
            tool.ticket == ticket
                && self.terminal_tool_target(tool.pane).as_ref() == Some(&tool.target)
                && self.terminal_tool_available(tool.pane, tool.kind)
        })
    }

    pub(super) fn find_terminal_shortcut(
        &mut self,
        _: &FindInTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_terminal_tool(TerminalToolKind::Search, window, cx);
    }

    pub(super) fn composer_terminal_shortcut(
        &mut self,
        _: &ToggleTerminalComposer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_terminal_tool(TerminalToolKind::Composer, window, cx);
    }

    pub(super) fn open_terminal_tool(
        &mut self,
        kind: TerminalToolKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        let pane = self.mixed_panes.focused_pane();
        let Some(target) = self.terminal_tool_target(pane) else {
            return;
        };
        if !self.terminal_tool_available(pane, kind) {
            return;
        }
        if self.terminal_input.read(cx).composing()
            || self.secondary_terminal_input.read(cx).composing()
            || self
                .terminal_tool
                .as_ref()
                .is_some_and(|tool| tool.input.read(cx).composing())
        {
            return;
        }
        if let Some(tool) = self
            .terminal_tool
            .as_ref()
            .filter(|tool| tool.target == target && tool.pane == pane && tool.kind == kind)
        {
            if kind == TerminalToolKind::Composer {
                self.close_terminal_tool(tool.ticket, window, cx);
            } else {
                tool.input.update(cx, |input, cx| input.focus_native_form(window, cx));
            }
            return;
        }
        if let Some(input) = self.install_terminal_tool(pane, target, kind, cx) {
            input.update(cx, |input, cx| input.focus_native_form(window, cx));
        }
    }

    /// Only call after the Host has confirmed creation and the exact new
    /// tab has been placed in its originating pane. Never reopen an
    /// already-closed Composer on a settings refresh or tab switch.
    pub(super) fn open_default_composer_for_created_terminal(
        &mut self, identity: &WorkbenchTabIdentity, cx: &mut Context<Self>,
    ) {
        if self.settings_shared_error.is_some()
            || self.settings_extra_values.get("terminal.showComposerByDefault").and_then(serde_json::Value::as_bool) != Some(true)
            || self.settings_section.is_some() || self.quick_open.is_some()
            || self.explorer_action.is_some() || self.sidebar_options_modal_open
            || self.global_agent_inspector.is_some() || !self.split_input_handoff_ready(cx)
            || self.terminal_tool.as_ref().is_some_and(|tool| tool.input.read(cx).composing())
        { return; }
        let WorkbenchTabIdentity::Host(target) = identity else { return; };
        let pane = self.mixed_panes.focused_pane();
        if self.terminal_tool_target(pane).as_ref() != Some(target)
            || self.composer_drafts.iter().any(|draft| draft.target == *target)
        { return; }
        // Installing the overlay does not write to the PTY or seize focus
        // from another window. Explicit toolbar/shortcut still focuses it.
        let _ = self.install_terminal_tool(pane, target.clone(), TerminalToolKind::Composer, cx);
    }

    fn install_terminal_tool(
        &mut self, pane: PaneSlot, target: TerminalTabContextTarget, kind: TerminalToolKind, cx: &mut Context<Self>,
    ) -> Option<Entity<QuickOpenInput>> {
        let input = match kind {
            TerminalToolKind::Search => cx.new(|cx| {
                QuickOpenInput::with_placeholder(
                    tr(self.settings_menu_locale, "Search Terminal"),
                    cx,
                )
            }),
            TerminalToolKind::Composer => {
                // Retain hidden drafts for the same exact Host tab. Closing
                // or recycling a tab never transfers its draft to another.
                self.composer_drafts
                    .retain(|draft| self.terminals.index_for_context(&draft.target).is_some());
                if let Some(draft) = self
                    .composer_drafts
                    .iter()
                    .find(|draft| draft.target == target)
                {
                    draft.input.clone()
                } else {
                    if self.composer_drafts.len() >= alera_gpui_desktop::terminal::MAX_OPEN_TABS {
                        return None;
                    }
                    let input = cx.new(|cx| {
                        QuickOpenInput::terminal_composer(
                            tr(self.settings_menu_locale, "Type a prompt"),
                            cx,
                        )
                    });
                    self.composer_drafts.push(NativeComposerDraft {
                        target: target.clone(),
                        input: input.clone(),
                        pending: None,
                        uncertain: false,
                        message: None,
                    });
                    input
                }
            }
        };
        self.cancel_local_dictation(cx);
        self.terminal_tool_ticket = self.terminal_tool_ticket.wrapping_add(1);
        let ticket = self.terminal_tool_ticket;
        self.terminal_tool = Some(NativeTerminalTool {
            ticket,
            pane,
            target,
            kind,
            input: input.clone(),
            query: String::new(),
            search: TerminalSearchResults::default(),
            selected: 0,
            query_ticket: 0,
            scan_ticket: 0,
            observation: None,
        });
        self.terminal_line_selection = None;
        // Only the current overlay observes the input. Hidden Composer drafts
        // are retained as entities, with no raw PTY commit observer.
        let observation = cx.observe(&input, move |view: &mut Workbench, input, cx| {
            let Some(tool) = view.current_terminal_tool(ticket) else {
                return;
            };
            if tool.kind == TerminalToolKind::Composer {
                cx.notify();
                return;
            }
            let text = input.read(cx).query().to_owned();
            if input.read(cx).composing() || text == tool.query {
                cx.notify();
                return;
            }
            let tool = view.terminal_tool.as_mut().unwrap();
            tool.query_ticket = tool.query_ticket.wrapping_add(1);
            let query_ticket = tool.query_ticket;
            // Debounce the grid scan; rapid typing never scans every prefix.
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(180))
                    .await;
                view.update(cx, |view, cx| {
                    if view.current_terminal_tool(ticket).is_some_and(|tool| {
                        tool.query_ticket == query_ticket
                            && !tool.input.read(cx).composing()
                            && tool.input.read(cx).query() == text
                    }) {
                        view.refresh_terminal_search(ticket, 0, cx);
                    }
                })
                .ok();
            })
            .detach();
            cx.notify();
        });
        if let Some(tool) = self.terminal_tool.as_mut() {
            tool.observation = Some(observation);
        }
        cx.notify();
        Some(input)
    }

    fn close_terminal_tool(&mut self, ticket: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tool) = self
            .terminal_tool
            .as_ref()
            .filter(|tool| tool.ticket == ticket)
        else {
            return;
        };
        if !tool.input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            return;
        }
        let pane = tool.pane;
        let restore_focus = self.terminal_tool_target(pane).as_ref() == Some(&tool.target);
        self.cancel_local_dictation(cx);
        self.terminal_tool = None;
        if restore_focus {
            let input = match pane {
                PaneSlot::Primary => &self.terminal_input,
                PaneSlot::Secondary => &self.secondary_terminal_input,
            };
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Explicit navigation/refresh must observe the real native form rather
    /// than the cached IME flag. A late candidate commit invalidates the
    /// pending action; the normal query observer then rebuilds the results.
    fn terminal_search_action(
        &mut self, ticket: u64, delta: i32, window: &mut Window, cx: &mut Context<Self>,
    ) {
        let Some(input) = self.current_terminal_tool(ticket)
            .filter(|tool| tool.kind == TerminalToolKind::Search)
            .map(|tool| tool.input.clone()) else { return; };
        if input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            self.refresh_terminal_search(ticket, delta, cx);
        }
    }

    fn refresh_terminal_search(&mut self, ticket: u64, delta: i32, cx: &mut Context<Self>) {
        let Some(tool) = self
            .current_terminal_tool(ticket)
            .filter(|tool| tool.kind == TerminalToolKind::Search)
        else { return; };
        let input = tool.input.read(cx);
        if input.composing() { return; }
        let query = input.query().to_owned();
        let Some(index) = self.terminals.index_for_context(&tool.target) else { return; };
        let screen = &mut self.terminals.tabs[index].screen;
        let tool = self.terminal_tool.as_mut().unwrap();
        let changed = tool.query != query || tool.search.revision != screen.search_revision();
        let mut continuation = None;
        if changed {
            tool.search = screen.begin_literal_search();
            tool.query = query;
            tool.scan_ticket = tool.scan_ticket.wrapping_add(1);
            if screen.scan_literal_search_chunk(&tool.query, &mut tool.search, TERMINAL_SEARCH_CHUNK_ROWS)
                && tool.search.scanned_rows < tool.search.total_rows
            {
                continuation = Some(tool.scan_ticket);
            }
            // Select the newest match. Older chunks preserve this selection.
            tool.selected = tool.search.hits.len().saturating_sub(1);
        } else if !tool.search.hits.is_empty() && delta != 0 {
            tool.selected = (tool.selected as i64 + i64::from(delta))
                .rem_euclid(tool.search.hits.len() as i64) as usize;
        }
        if let Some(hit) = tool.search.hits.get(tool.selected) {
            screen.reveal_search_hit(tool.search.revision, hit);
            self.terminal_line_selection = None;
        }
        if let Some(scan_ticket) = continuation {
            cx.spawn(async move |view, cx| {
                loop {
                    // Yield between chunks so large retained histories never
                    // monopolize a GPUI event dispatch. No background task
                    // holds a mutable terminal or a copy of its entire grid.
                    cx.background_executor().timer(Duration::from_millis(8)).await;
                    let more = view.update(cx, |view, cx| {
                        view.advance_terminal_search(ticket, scan_ticket, cx)
                    }).unwrap_or(false);
                    if !more { break; }
                }
            }).detach();
        }
        cx.notify();
    }

    fn advance_terminal_search(&mut self, ticket: u64, scan_ticket: u64, cx: &mut Context<Self>) -> bool {
        let Some(tool) = self.current_terminal_tool(ticket).filter(|tool|
            tool.kind == TerminalToolKind::Search && tool.scan_ticket == scan_ticket
        ) else { return false; };
        let Some(index) = self.terminals.index_for_context(&tool.target) else { return false; };
        let reveal = !tool.input.read(cx).composing() && tool.input.read(cx).query() == tool.query;
        let screen = &mut self.terminals.tabs[index].screen;
        let tool = self.terminal_tool.as_mut().unwrap();
        let previous_count = tool.search.hits.len();
        if !screen.scan_literal_search_chunk(&tool.query, &mut tool.search, TERMINAL_SEARCH_CHUNK_ROWS) {
            return false;
        }
        // Newly discovered older hits are prepended. Keep the same logical
        // match selected rather than jumping while the scan is progressing.
        if previous_count != 0 {
            tool.selected += tool.search.hits.len() - previous_count;
        } else if !tool.search.hits.is_empty() {
            tool.selected = tool.search.hits.len() - 1;
            if reveal {
                if let Some(hit) = tool.search.hits.get(tool.selected) {
                    screen.reveal_search_hit(tool.search.revision, hit);
                    self.terminal_line_selection = None;
                }
            }
        }
        let more = tool.search.scanned_rows < tool.search.total_rows;
        cx.notify();
        more
    }


    pub(super) fn terminal_search_highlight_row(&self, pane: PaneSlot, cx: &App) -> Option<usize> {
        let tool = self
            .terminal_tool
            .as_ref()
            .filter(|tool| tool.kind == TerminalToolKind::Search && tool.pane == pane)?;
        let tool = self.current_terminal_tool(tool.ticket)?;
        // During the debounce window, the previous search may still hold
        // valid screen offsets but no longer represents the user's query.
        let input = tool.input.read(cx);
        if input.composing() || input.query() != tool.query {
            return None;
        }
        let index = self.terminals.index_for_context(&tool.target)?;
        self.terminals.tabs[index]
            .screen
            .visible_search_row(tool.search.revision, tool.search.hits.get(tool.selected)?)
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn terminal_search_smoke_state(&self, cx: &App) -> Option<TerminalSearchSmokeState> {
        let tool = self.current_terminal_tool(self.terminal_tool.as_ref()?.ticket)?;
        if tool.kind != TerminalToolKind::Search { return None; }
        let screen = &self.terminals.tabs[self.terminals.index_for_context(&tool.target)?].screen;
        Some(TerminalSearchSmokeState {
            ticket: tool.ticket,
            input: tool.input.clone(),
            scanned_query: tool.query.clone(),
            hits: tool.search.hits.len(),
            selected: tool.selected,
            fresh: tool.search.revision == screen.search_revision()
                && tool.input.read(cx).query() == tool.query
                && !tool.input.read(cx).composing(),
            highlight: self.terminal_search_highlight_row(tool.pane, cx),
        })
    }

    fn composer_draft(&self, target: &TerminalTabContextTarget) -> Option<&NativeComposerDraft> {
        self.composer_drafts
            .iter()
            .find(|draft| &draft.target == target)
    }

    pub(super) fn dictation_composer_input(&self,ticket:u64,cx:&App)->Option<Entity<QuickOpenInput>>{
        let tool=self.current_terminal_tool(ticket).filter(|tool|tool.kind==TerminalToolKind::Composer)?;
        let draft=self.composer_draft(&tool.target)?;
        if draft.pending.is_some()||draft.uncertain{return None;}
        let _=cx;
        Some(draft.input.clone())
    }

    fn submit_terminal_composer(
        &mut self,
        ticket: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        let Some(tool) = self
            .current_terminal_tool(ticket)
            .filter(|tool| tool.kind == TerminalToolKind::Composer)
        else {
            return;
        };
        let target = tool.target.clone();
        let Some(draft) = self.composer_draft(&target) else {
            return;
        };
        if self.local_dictation.busy_for(ticket) || draft.pending.is_some() || draft.uncertain || draft.input.read(cx).composing() {
            return;
        }
        if self.terminal_is_mobile_driven(&target) {
            if let Some(draft) = self.composer_drafts.iter_mut().find(|draft| draft.target == target) {
                draft.message = Some("Desktop keyboard is paused");
                cx.notify();
            }
            return;
        }
        let text = draft.input.read(cx).query().to_owned();
        let Some(index) = self.terminals.index_for_context(&target) else {
            return;
        };
        let payload = alera_gpui_desktop::terminal::terminal_composer_payload(
            &text,
            self.terminals.tabs[index].screen.bracketed_paste(),
        );
        let result = payload.and_then(|payload| {
            if !self.terminal_key_queue.is_empty()
                || self.terminal_key_sending
                || !self.terminals.observed_screen_ready(&target)
            {
                return None;
            }
            let stream = self.terminal_stream.as_mut()?;
            let epoch = stream.stream_epoch().to_owned();
            let id = stream.submit_observed(
                &target.handle,
                target.workspace_id(),
                target.tab_id(),
                payload.as_bytes(),
            )?;
            Some((id, epoch))
        });
        let Some(draft) = self
            .composer_drafts
            .iter_mut()
            .find(|draft| draft.target == target)
        else {
            return;
        };
        let Some((request_id, stream_epoch)) = result else {
            draft.message = Some("Prompt not sent: check connection, input queue and 4 KiB limit");
            cx.notify();
            return;
        };
        draft.pending = Some(ComposerPending {
            request_id,
            stream_epoch: stream_epoch.clone(),
            text,
        });
        draft.message = Some("Sending prompt to Host");
        self.terminal_poll_cadence.record_activity(Instant::now());
        // No retries on ambiguous delivery. A late authenticated receipt
        // still resolves this exact pending draft, never a different tab.
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            view.update(cx, |view, cx| {
                if let Some(draft) = view
                    .composer_drafts
                    .iter_mut()
                    .find(|draft| draft.target == target)
                {
                    if draft.pending.as_ref().is_some_and(|pending| {
                        pending.request_id == request_id && pending.stream_epoch == stream_epoch
                    }) {
                        draft.uncertain = true;
                        draft.message =
                            Some("Prompt delivery unconfirmed; check terminal before retrying");
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn apply_composer_receipt(
        &mut self,
        request_id: u64,
        identity: &alera_gpui_desktop::terminal_stream_bridge::StreamSessionIdentity,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(epoch) = self
            .terminal_stream
            .as_ref()
            .map(|stream| stream.stream_epoch())
        else {
            return;
        };
        let Some(draft) = self.composer_drafts.iter_mut().find(|draft| {
            draft.target.handle == identity.session_id
                && draft.target.workspace_id() == identity.workspace_id
                && draft.target.tab_id() == identity.tab_id
                && draft.pending.as_ref().is_some_and(|pending| {
                    pending.request_id == request_id && pending.stream_epoch == epoch
                })
        }) else {
            return;
        };
        let pending = draft.pending.take().unwrap();
        if accepted {
            draft.uncertain = false;
            draft.message = Some("Prompt delivered to terminal");
            if !draft.input.read(cx).composing() && draft.input.read(cx).query() == pending.text {
                draft.input.update(cx, |input, cx| input.clear(cx));
            }
        } else {
            draft.uncertain = true;
            draft.message = Some("Prompt delivery unconfirmed; check terminal before retrying");
        }
        cx.notify();
    }

    pub(super) fn composer_stream_lost(&mut self, cx: &mut Context<Self>) {
        for draft in &mut self.composer_drafts {
            if draft.pending.take().is_some() {
                draft.uncertain = true;
                draft.message = Some("Prompt delivery unconfirmed; check terminal before retrying");
            }
        }
        cx.notify();
    }

    pub(super) fn has_live_composer_drafts(&self, cx: &App) -> bool {
        self.composer_drafts.iter().any(|draft| {
            self.terminals.context_target_is_live(&draft.target)
                && (draft.pending.is_some() || !draft.input.read(cx).query().is_empty())
        })
    }

    fn terminal_tool_key(
        &mut self,
        ticket: u64,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tool) = self.current_terminal_tool(ticket) else {
            return;
        };
        let input = tool.input.read(cx);
        if !input.focus_handle(cx).is_focused(window) || input.composing() {
            return;
        }
        let key = &event.keystroke;
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.platform
            || key.modifiers.function
        {
            return;
        }
        if key.key == "escape" && !key.modifiers.shift {
            self.close_terminal_tool(ticket, window, cx);
            cx.stop_propagation();
        } else if key.key == "enter" || key.key == "return" {
            match tool.kind {
                TerminalToolKind::Search => {
                    self.terminal_search_action(
                        ticket,
                        if key.modifiers.shift { -1 } else { 1 },
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }
                TerminalToolKind::Composer if !key.modifiers.shift => {
                    self.submit_terminal_composer(ticket, window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        }
    }

    /// The overlay is a sibling of the VT surface, not a raw-key descendant.
    /// It never alters PTY dimensions or forwards text during editing.
    pub(super) fn render_terminal_tool(
        &self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let tool = self
            .terminal_tool
            .as_ref()
            .filter(|tool| tool.pane == pane)?;
        let tool = self.current_terminal_tool(tool.ticket)?;
        let ticket = tool.ticket;
        let locale = self.settings_menu_locale;
        let mut panel = div()
            .id(("native-terminal-tool", ticket))
            .key_context("AleraGpuiTerminalTool")
            .absolute()
            .left(px(8.0))
            .right(px(8.0))
            .when(tool.kind == TerminalToolKind::Search, |panel| {
                panel.top(px(8.0))
            })
            .when(tool.kind == TerminalToolKind::Composer, |panel| {
                panel.bottom(px(8.0))
            })
            .max_h(gpui::relative(0.85))
            .overflow_y_scroll()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .rounded_md()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    view.terminal_tool_key(ticket, event, window, cx)
                }),
            );
        if tool.kind == TerminalToolKind::Composer {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(tr(locale, "Terminal Composer")),
                    )
                    .child(
                        icon_button(
                            ("terminal-tool-close", ticket),
                            UiIcon::Close,
                            tr(locale, "Close"),
                            false,
                        )
                        .on_click(cx.listener(
                            move |view, _, window, cx| view.close_terminal_tool(ticket, window, cx),
                        )),
                    ),
            )
            .child(tool.input.clone());
        }
        match tool.kind {
            TerminalToolKind::Search => {
                let screen =
                    &self.terminals.tabs[self.terminals.index_for_context(&tool.target)?].screen;
                let input = tool.input.read(cx);
                let has_query = !input.query().is_empty();
                let ready = !input.composing();
                let fresh = tool.search.revision == screen.search_revision()
                    && tool.query == input.query();
                let navigable = ready && fresh && !tool.search.hits.is_empty();
                let count = if !has_query {
                    String::new()
                } else if tool.query != input.query() || input.composing() {
                    tr(locale, "Searching...")
                } else if !fresh {
                    tr(locale, "Terminal output changed; refresh search")
                } else if tool.query.len() > 512 {
                    tr(locale, "Search query is too long")
                } else if tool.search.hits.is_empty() && tool.search.scanned_rows < tool.search.total_rows {
                    format!("{}: {}/{}", tr(locale, "Rows searched"), tool.search.scanned_rows, tool.search.total_rows)
                } else if tool.search.hits.is_empty() {
                    tr(locale, "No results")
                } else {
                    format!("{}/{}", tool.selected + 1, tool.search.hits.len())
                };
                panel = panel.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(
                            crate::native_git_compare_viewport::compare_toolbar_row(
                                &format!("terminal-search-input-{ticket}"), &["icon", "input", "clear"],
                            ).flex().items_center().gap_1().min_w(px(124.0)).flex_1()
                                .child(crate::native_ui_icons::icon(UiIcon::Search, 14.0, MUTED))
                                .child(div().min_w_0().flex_1().child(tool.input.clone()))
                                .child(
                                    icon_button(
                                        ("terminal-search-clear", ticket),
                                        UiIcon::Close,
                                        tr(locale, "Clear Search"),
                                        false,
                                    )
                                    .disabled(!has_query || !ready)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let Some(input) = view.current_terminal_tool(ticket)
                                            .map(|tool| tool.input.clone()) else { return; };
                                        let cleared = input.update(cx, |input, cx| {
                                            if !input.form_action_ready(window, cx) { return false; }
                                            input.clear(cx);
                                            input.focus_native_form(window, cx);
                                            true
                                        });
                                        if cleared {
                                            view.refresh_terminal_search(ticket, 0, cx);
                                            // Kit's painted button can acquire focus at the
                                            // end of pointer dispatch. Restore the search
                                            // caret after that dispatch, not just inside it.
                                            // Never transfer focus to a replaced overlay or
                                            // erase a newly started native composition.
                                            cx.defer_in(window, move |view, window, cx| {
                                                let Some(input) = view.current_terminal_tool(ticket)
                                                    .filter(|tool| tool.kind == TerminalToolKind::Search)
                                                    .map(|tool| tool.input.clone()) else { return; };
                                                if input.read(cx).query().is_empty()
                                                    && !input.read(cx).composing()
                                                {
                                                    input.update(cx, |input, cx|
                                                        input.focus_native_form(window, cx));
                                                }
                                            });
                                        }
                                    })),
                                ),
                        )
                        .child(crate::native_git_compare_viewport::compare_toolbar_row(
                            &format!("terminal-search-actions-{ticket}"), &["count", "refresh", "previous", "next", "close"],
                        ).flex().items_center().gap_1().flex_shrink_0()
                        .child(
                            div().text_xs().text_color(rgb(MUTED)).whitespace_nowrap()
                                .child(if navigable { count.clone() } else { String::new() }),
                        )
                        .child(
                            icon_button(
                                ("terminal-search-refresh", ticket),
                                UiIcon::Refresh,
                                tr(locale, "Refresh Search"),
                                false,
                            )
                            .disabled(!has_query || !ready)
                            .on_click(cx.listener(
                                move |view, _, window, cx| view.terminal_search_action(ticket, 0, window, cx),
                            )),
                        )
                        .child(
                            icon_button(
                                ("terminal-search-previous", ticket),
                                UiIcon::ChevronUp,
                                tr(locale, "Previous Match"),
                                false,
                            )
                            .disabled(!navigable)
                            .on_click(cx.listener(
                                move |view, _, window, cx| view.terminal_search_action(ticket, -1, window, cx),
                            )),
                        )
                        .child(
                            icon_button(
                                ("terminal-search-next", ticket),
                                UiIcon::ChevronDown,
                                tr(locale, "Next Match"),
                                false,
                            )
                            .disabled(!navigable)
                            .on_click(cx.listener(
                                move |view, _, window, cx| view.terminal_search_action(ticket, 1, window, cx),
                            )),
                        )
                        .child(
                            icon_button(
                                ("terminal-tool-close", ticket),
                                UiIcon::Close,
                                tr(locale, "Close"),
                                false,
                            )
                            .disabled(!ready)
                            .on_click(cx.listener(move |view, _, window, cx|
                                view.close_terminal_tool(ticket, window, cx))),
                        )),
                );
                if !navigable && !count.is_empty() {
                    panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(count));
                }
                if fresh
                    && !tool.query.is_empty()
                    && (tool.search.scanned_rows < tool.search.total_rows
                        || tool.search.total_matches > tool.search.hits.len())
                {
                    panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{}: {}/{} · {}: {}/{}",
                        tr(locale, "Rows searched"),
                        tool.search.scanned_rows,
                        tool.search.total_rows,
                        tr(locale, "Matches shown"),
                        tool.search.hits.len(),
                        tool.search.total_matches
                    )));
                }
                if fresh && ready {
                    if let Some(hit) = tool.search.hits.get(tool.selected) {
                        if let Some(text) = screen.search_row_text(hit.line) {
                            panel = panel.child(
                                div()
                                    .text_xs()
                                    .font_family("JetBrains Mono")
                                    .id(("terminal-search-preview", ticket))
                                    .overflow_x_scroll()
                                    .child(
                                        gpui::StyledText::new(text).with_highlights([(
                                            hit.range.clone(),
                                            gpui::HighlightStyle {
                                                background_color: Some(
                                                    rgb(alera_gpui_desktop::visual_tokens::ACCENT)
                                                        .into(),
                                                ),
                                                color: Some(rgb(BG).into()),
                                                ..Default::default()
                                            },
                                        )]),
                                    ),
                            );
                        }
                    }
                }
            }
            TerminalToolKind::Composer => {
                let draft = self.composer_draft(&tool.target)?;
                let ready = !self.local_dictation.busy_for(ticket) && draft.pending.is_none()
                    && !draft.uncertain
                    && !draft.input.read(cx).composing()
                    && !draft.input.read(cx).query().trim().is_empty();
                panel = panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().flex_1().text_xs().text_color(rgb(MUTED)).child(tr(
                                locale,
                                draft
                                    .message
                                    .unwrap_or("Enter to send; Shift+Enter for newline"),
                            )),
                        )
                        .child(
                            native_components::action_button(
                                ("terminal-composer-send", ticket),
                                tr(locale, "Send"),
                                true,
                                false,
                            )
                            .disabled(!ready)
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.submit_terminal_composer(ticket, window, cx)
                                },
                            )),
                        ),
                );
                if let Some(dictation)=self.render_local_dictation(native_local_dictation_ui::DictationOwner::Composer(ticket),cx){
                    panel=panel.child(dictation);
                }
                if draft.uncertain && draft.pending.is_none() {
                    panel = panel.child(
                        native_components::action_button(
                            ("terminal-composer-review", ticket),
                            tr(locale, "I checked the terminal; allow another send"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let Some(target) = view
                                .current_terminal_tool(ticket)
                                .map(|tool| tool.target.clone())
                            else {
                                return;
                            };
                            if let Some(draft) = view
                                .composer_drafts
                                .iter_mut()
                                .find(|draft| draft.target == target && draft.pending.is_none())
                            {
                                draft.uncertain = false;
                                draft.message = None;
                                cx.notify();
                            }
                        })),
                    );
                }
                if draft.pending.is_none() {
                    panel = panel.child(
                        native_components::action_button(
                            ("terminal-composer-clear", ticket),
                            tr(locale, "Clear Draft"),
                            false,
                            false,
                        )
                        .disabled(
                            draft.input.read(cx).composing()
                                || draft.input.read(cx).query().is_empty(),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let Some(target) = view
                                .current_terminal_tool(ticket)
                                .map(|tool| tool.target.clone())
                            else {
                                return;
                            };
                            if let Some(draft) = view
                                .composer_drafts
                                .iter_mut()
                                .find(|draft| draft.target == target && draft.pending.is_none())
                            {
                                if !draft.input.read(cx).composing() {
                                    draft.input.update(cx, |input, cx| input.clear(cx));
                                    draft.uncertain = false;
                                    draft.message = None;
                                    cx.notify();
                                }
                            }
                        })),
                    );
                }
            }
        }
        Some(panel.into_any_element())
    }

    /// Classic toolbarCorner controls actual viewport positioning rather than
    /// a separate fixed tab-strip setting. Do not cover an open Search/Composer.
    pub(super) fn render_terminal_corner_tools(
        &self, pane: PaneSlot, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let WorkbenchTabIdentity::Host(target) = self.mixed_panes.active_in(pane)? else { return None; };
        if self.terminal_panes.secondary.is_some()
            || !self.terminals.context_target_is_live(target) || self.host_tab_is_detached(target)
            || self.terminal_tool.as_ref().is_some_and(|tool|tool.pane==pane && self.current_terminal_tool(tool.ticket).is_some())
        { return None; }
        let corner = self.settings_extra_values.get("terminal.toolbarCorner").and_then(serde_json::Value::as_str);
        let left = matches!(corner,Some("topLeft"|"bottomLeft"));
        let bottom = matches!(corner,Some("bottomLeft"|"bottomRight"));
        Some(div().absolute()
            .when(left,|panel|panel.left(px(8.0))).when(!left,|panel|panel.right(px(8.0)))
            .when(bottom,|panel|panel.bottom(px(8.0))).when(!bottom,|panel|panel.top(px(8.0)))
            .bg(rgb(PANEL)).border_1().border_color(rgb(BORDER)).rounded_md()
            .child(self.render_terminal_tool_buttons(pane,cx)).into_any_element())
    }

    fn render_terminal_tool_buttons(
        &self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let target = self.mixed_panes.active_in(pane).and_then(|id| match id {
            WorkbenchTabIdentity::Host(target)
                if self.terminals.context_target_is_live(target)
                    && !self.host_tab_is_detached(target) =>
            {
                Some(target.clone())
            }
            _ => None,
        });
        let generation = self.workspace_generation;
        let locale = self.settings_menu_locale;
        let mut row = div().flex().items_center();
        if let Some(target) = target.filter(|_| self.terminal_panes.secondary.is_none()) {
            for (kind, icon, label) in [
                (TerminalToolKind::Search, UiIcon::Search, "Search Terminal"),
                (
                    TerminalToolKind::Composer,
                    UiIcon::Keyboard,
                    "Terminal Composer",
                ),
            ] {
                let target = target.clone();
                let id = format!("terminal-tool-{pane:?}-{kind:?}");
                row = row.child(icon_button(id, icon, tr(locale, label), false).on_click(
                    cx.listener(move |view, _, window, cx| {
                        if view.workspace_generation != generation
                            || !view.workbench_shortcut_ready(window, cx)
                            || view.mixed_panes.active_in(pane)
                                != Some(&WorkbenchTabIdentity::Host(target.clone()))
                            || !view.terminals.context_target_is_live(&target)
                        {
                            return;
                        }
                        if view.terminal_tool_target(pane).as_ref() != Some(&target) {
                            view.focus_mixed_tab(
                                &WorkbenchTabIdentity::Host(target.clone()),
                                window,
                                cx,
                            );
                        }
                        if view.terminal_tool_target(pane).as_ref() == Some(&target) {
                            view.open_terminal_tool(kind, window, cx);
                        }
                    }),
                ));
            }
        }
        row.into_any_element()
    }
}
