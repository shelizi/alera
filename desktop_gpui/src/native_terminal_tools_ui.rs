//! Classic terminal search and prompt composition for the docked mixed panes.
//! The auxiliary input is separate from the raw terminal IME capture. No
//! text reaches a PTY until an explicit, exact-owner Composer submission.
use super::native_terminal_toolbar_ui::{TOOLBAR_INSET, TOOLBAR_WIDTH};
use super::*;
use alera_gpui_desktop::terminal_composer_attachments::{composer_submission, ComposerAttachment};
use alera_gpui_desktop::vt_screen::{TerminalSearchResults, TERMINAL_SEARCH_CHUNK_ROWS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TerminalToolKind {
    Search,
    Composer,
}

pub(super) struct NativeTerminalTool {
    ticket: u64,
    pane: PaneSlot,
    pub(super) target: TerminalTabContextTarget,
    kind: TerminalToolKind,
    pub(super) input: Entity<QuickOpenInput>,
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
    pub(super) target: TerminalTabContextTarget,
    input: Entity<QuickOpenInput>,
    pub(super) attachments: Vec<ComposerAttachment>,
    pub(super) pending: Option<ComposerPending>,
    uncertain: bool,
    message: Option<&'static str>,
}

pub(super) struct ComposerPending {
    request_id: u64,
    stream_epoch: String,
    text: String,
    attachments: Vec<u64>,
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

    /// Search and Composer are open independently of each other.
    fn terminal_tools(&self) -> impl Iterator<Item = &NativeTerminalTool> {
        self.terminal_tool.iter().chain(&self.terminal_composer_tool)
    }

    fn terminal_tool_slot(&mut self, kind: TerminalToolKind) -> &mut Option<NativeTerminalTool> {
        match kind {
            TerminalToolKind::Search => &mut self.terminal_tool,
            TerminalToolKind::Composer => &mut self.terminal_composer_tool,
        }
    }

    pub(super) fn current_terminal_tool(&self, ticket: u64) -> Option<&NativeTerminalTool> {
        self.terminal_tools().find(|tool| {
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
            || self.terminal_tools().any(|tool| tool.input.read(cx).composing())
        {
            return;
        }
        let open = self
            .terminal_tools()
            .find(|tool| tool.target == target && tool.pane == pane && tool.kind == kind)
            .map(|tool| (tool.ticket, tool.input.clone()));
        if let Some((ticket, input)) = open {
            if kind == TerminalToolKind::Composer {
                self.close_terminal_tool(ticket, window, cx);
            } else {
                input.update(cx, |input, cx| input.focus_native_form(window, cx));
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
            || self.terminal_tools().any(|tool| tool.input.read(cx).composing())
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
                            tr(self.settings_menu_locale, "Write a prompt for this terminal"),
                            cx,
                        )
                    });
                    self.composer_drafts.push(NativeComposerDraft {
                        target: target.clone(),
                        input: input.clone(),
                        attachments: Vec::new(),
                        pending: None,
                        uncertain: false,
                        message: None,
                    });
                    input
                }
            }
        };
        if kind == TerminalToolKind::Composer { self.cancel_local_dictation(cx); }
        self.terminal_tool_ticket = self.terminal_tool_ticket.wrapping_add(1);
        let ticket = self.terminal_tool_ticket;
        *self.terminal_tool_slot(kind) = Some(NativeTerminalTool {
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
        if let Some(tool) = self.terminal_tool_slot(kind) {
            tool.observation = Some(observation);
        }
        cx.notify();
        Some(input)
    }

    fn close_terminal_tool(&mut self, ticket: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tool) = self.terminal_tools().find(|tool| tool.ticket == ticket) else {
            return;
        };
        if !tool.input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            return;
        }
        let (pane, kind) = (tool.pane, tool.kind);
        let restore_focus = self.terminal_tool_target(pane).as_ref() == Some(&tool.target);
        if kind == TerminalToolKind::Composer { self.cancel_local_dictation(cx); }
        *self.terminal_tool_slot(kind) = None;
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


    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    fn terminal_search_highlight_row(&self, pane: PaneSlot, cx: &App) -> Option<usize> {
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

    /// Every visible match by row; the flag marks the selected one.
    pub(super) fn terminal_search_highlights(
        &self, pane: PaneSlot, cx: &App,
    ) -> std::collections::HashMap<usize, Vec<(std::ops::Range<usize>, bool)>> {
        let mut rows = std::collections::HashMap::<_, Vec<_>>::new();
        let Some(tool) = self.terminal_tool.as_ref()
            .filter(|tool| tool.kind == TerminalToolKind::Search && tool.pane == pane)
            .and_then(|tool| self.current_terminal_tool(tool.ticket)) else { return rows; };
        let input = tool.input.read(cx);
        if input.composing() || input.query() != tool.query { return rows; }
        let Some(index) = self.terminals.index_for_context(&tool.target) else { return rows; };
        let screen = &self.terminals.tabs[index].screen;
        // Hits are ordered by line, so only the visible part is looked at.
        let first = -(screen.scrollback_offset() as i32);
        let start = tool.search.hits.partition_point(|hit| hit.line < first);
        for (index, hit) in tool.search.hits.iter().enumerate().skip(start) {
            let Some(row) = screen.visible_search_row(tool.search.revision, hit) else { break; };
            rows.entry(row).or_default().push((hit.range.clone(), index == tool.selected));
        }
        rows
    }

    pub(super) fn terminal_composer_open(&self, pane: PaneSlot) -> bool {
        self.terminal_composer_tool.as_ref().is_some_and(|tool| {
            tool.pane == pane
                && self.current_terminal_tool(tool.ticket).is_some()
        })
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
        let attachments = draft.attachments.iter().map(|attachment| attachment.id).collect();
        let submission = composer_submission(&text, &draft.attachments, self.model.root());
        let payload = alera_gpui_desktop::terminal::terminal_composer_payload(
            &submission,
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
            attachments,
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
            draft.attachments.retain(|attachment| !pending.attachments.contains(&attachment.id));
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
                && (draft.pending.is_some() || !draft.attachments.is_empty() || !draft.input.read(cx).query().is_empty())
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

    /// Search floats over the terminal; the Composer is docked below it, so
    /// the terminal keeps every row it still shows.
    pub(super) fn render_terminal_tool(
        &self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        [&self.terminal_tool, &self.terminal_composer_tool].into_iter().flatten()
            .filter(|tool| tool.pane == pane)
            .filter_map(|tool| self.render_terminal_tool_panel(tool.ticket, cx))
            .collect()
    }

    fn render_terminal_tool_panel(&self, ticket: u64, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let tool = self.current_terminal_tool(ticket)?;
        let ticket = tool.ticket;
        let panel = match tool.kind {
            TerminalToolKind::Search => self.render_terminal_search(tool, cx)?,
            TerminalToolKind::Composer => self.render_terminal_composer(tool, cx)?,
        };
        Some(
            panel
                .id(("native-terminal-tool", ticket))
                .key_context("AleraGpuiTerminalTool")
                .on_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    view.terminal_tool_key(ticket, event, window, cx)
                }))
                .into_any_element(),
        )
    }

    fn render_terminal_search(&self, tool: &NativeTerminalTool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (ticket, locale) = (tool.ticket, self.settings_menu_locale);
        let screen = &self.terminals.tabs[self.terminals.index_for_context(&tool.target)?].screen;
        let input = tool.input.read(cx);
        let has_query = !input.query().is_empty();
        let ready = !input.composing();
        let current = ready && tool.query == input.query();
        // New output moves the matches. Navigation then searches again.
        let fresh = current && tool.search.revision == screen.search_revision();
        let navigable = current && has_query && (!fresh || !tool.search.hits.is_empty());
        let scanning = tool.search.scanned_rows < tool.search.total_rows;
        let count = if !has_query {
            String::new()
        } else if !current || (fresh && tool.search.hits.is_empty() && scanning) {
            tr(locale, "Searching...")
        } else if tool.query.len() > 512 {
            tr(locale, "Search query is too long")
        } else if tool.search.hits.is_empty() {
            tr(locale, "No results")
        } else {
            format!("{}/{}", tool.selected + 1, tool.search.hits.len())
        };
        let step = |id: &'static str, icon, label, delta: i32, cx: &mut Context<Self>| {
            icon_button((id, ticket), icon, tr(locale, label), false)
                .disabled(!navigable)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.terminal_search_action(ticket, delta, window, cx)
                }))
        };
        let previous = step("terminal-search-previous", UiIcon::ChevronUp, "Previous Match", -1, cx);
        let next = step("terminal-search-next", UiIcon::ChevronDown, "Next Match", 1, cx);
        let corner = self.terminal_toolbar_corner();
        let beside = TOOLBAR_INSET * 2.0 + TOOLBAR_WIDTH;
        let (left, right) = match (corner.bottom, corner.left) {
            (true, _) => (TOOLBAR_INSET, TOOLBAR_INSET),
            (false, true) => (beside, TOOLBAR_INSET),
            (false, false) => (TOOLBAR_INSET, beside),
        };
        let bar = crate::native_git_compare_viewport::compare_toolbar_row(
            &format!("terminal-search-actions-{ticket}"), &["input", "count", "previous", "next", "close"],
        )
            .flex().items_center().gap_1().p_1().w_full().max_w(px(560.0)).occlude()
            .bg(rgb(ELEVATED)).border_1().border_color(rgb(BORDER)).rounded_md().shadow_md()
            .child(div().min_w_0().flex_1().child(tool.input.clone()))
            .child(div().px_1().text_xs().font_family("JetBrains Mono").whitespace_nowrap().child(count))
            .child(previous)
            .child(next)
            .child(
                icon_button(("terminal-tool-close", ticket), UiIcon::Close, tr(locale, "Close Search"), false)
                    .disabled(!ready)
                    .on_click(cx.listener(move |view, _, window, cx| view.close_terminal_tool(ticket, window, cx))),
            );
        Some(div().absolute().top(px(TOOLBAR_INSET)).left(px(left)).right(px(right)).flex()
            .when(!(corner.left && !corner.bottom), |row| row.justify_end())
            .child(bar))
    }

    fn render_terminal_composer(&self, tool: &NativeTerminalTool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        use gpui_kit::component::button::ButtonVariants as _;
        let (ticket, locale) = (tool.ticket, self.settings_menu_locale);
        let draft = self.composer_draft(&tool.target)?;
        let ready = !self.local_dictation.busy_for(ticket) && draft.pending.is_none()
            && !draft.uncertain
            && !draft.input.read(cx).composing()
            && !(draft.attachments.is_empty() && draft.input.read(cx).query().trim().is_empty());
        let send = gpui_kit::component::button::Button::new(("terminal-composer-send", ticket))
            .tooltip(tr(locale, "Send Prompt"))
            .compact().ghost().w(px(32.0)).h(px(32.0)).p_0().rounded_full()
            .bg(rgb(if ready { alera_gpui_desktop::visual_tokens::ACCENT } else { TOOLBAR }))
            .child(crate::native_ui_icons::icon(UiIcon::ArrowUp, 16.0,
                if ready { BG } else { alera_gpui_desktop::visual_tokens::FAINT }))
            .disabled(!ready)
            .on_click(cx.listener(move |view, _, window, cx| view.submit_terminal_composer(ticket, window, cx)));
        let mut card = div().w_full().min_w_0().flex().flex_col()
            .bg(rgb(PANEL)).border_1().border_color(rgb(BORDER_ACTIVE)).rounded(px(12.0))
            // Captured, because the input itself would only paste text.
            .capture_action(cx.listener(move |view, _: &gpui_kit::component::input::Paste, _, cx| {
                if view.paste_into_composer(ticket, cx) { cx.stop_propagation(); }
            }))
            .drag_over::<SidebarPathDrag>(|style, _, _, _| style.bg(rgb(TOOLBAR)))
            .drag_over::<ExplorerDragBatch>(|style, _, _, _| style.bg(rgb(TOOLBAR)))
            .drag_over::<gpui::ExternalPaths>(|style, _, _, _| style.bg(rgb(TOOLBAR)))
            .on_drop(cx.listener(move |view, drag: &SidebarPathDrag, window, cx| {
                if drag.generation == view.workspace_generation {
                    view.drop_on_composer(ticket, std::slice::from_ref(&drag.path), window, cx);
                }
            }))
            .on_drop(cx.listener(move |view, drag: &ExplorerDragBatch, window, cx| {
                let paths = drag.paths(view.workspace_generation).to_vec();
                if !paths.is_empty() { view.drop_on_composer(ticket, &paths, window, cx); }
            }))
            .on_drop(cx.listener(move |view, paths: &gpui::ExternalPaths, window, cx| {
                view.drop_on_composer(ticket, paths.paths(), window, cx);
            }))
            .children(self.render_composer_attachments(&tool.target, cx))
            .child(div().px_3().pt_3().pb_1().child(tool.input.clone()));
        if let Some(message) = draft.message {
            card = card.child(div().px_3().text_xs().text_color(rgb(MUTED)).child(tr(locale, message)));
        }
        if draft.uncertain && draft.pending.is_none() {
            card = card.child(div().px_2().flex().child(
                native_components::action_button(
                    ("terminal-composer-review", ticket),
                    tr(locale, "I checked the terminal; allow another send"), false, false,
                ).on_click(cx.listener(move |view, _, _, cx| view.confirm_composer_delivery(ticket, cx))),
            ));
        }
        let dictation = self.render_local_dictation(native_local_dictation_ui::DictationOwner::Composer(ticket), cx);
        card = card.child(div().px_2().pb_2().flex().items_end().gap_2()
            .child(div().flex_1().min_w_0().children(dictation))
            .child(send));
        Some(div().flex_shrink_0().w_full().p_3().bg(rgb(BG)).child(card))
    }

    fn confirm_composer_delivery(&mut self, ticket: u64, cx: &mut Context<Self>) {
        let Some(target) = self.current_terminal_tool(ticket).map(|tool| tool.target.clone()) else { return; };
        if let Some(draft) = self.composer_drafts.iter_mut()
            .find(|draft| draft.target == target && draft.pending.is_none())
        {
            draft.uncertain = false;
            draft.message = None;
            cx.notify();
        }
    }
}
