//! The open terminal tabs of the window and the Host sessions behind them.
use super::*;

#[derive(Debug)]
pub struct TerminalDock {
    pub sessions: Vec<TerminalSession>,
    pub tabs: Vec<TerminalTab>,
    pub active_tab: Option<usize>,
    pub status: String,
    pub view_mode: TerminalViewMode,
    session_list_stale: bool,
    /// Set by the first inventory; until then an empty list proves nothing.
    session_list_loaded: bool,
    next_generation: u64,
    workspace_generation: u64,
    scrollback_lines: usize,
    #[cfg(feature = "ghostty-vt-experiment")]
    ghostty_stream_experiment: bool,
    #[cfg(feature = "ghostty-vt-experiment")]
    ghostty_visible_experiment: bool,
}

impl Default for TerminalDock {
    fn default() -> Self {
        #[cfg(feature = "ghostty-vt-experiment")]
        let backend = crate::ghostty_backend_policy::GhosttyBackendPolicy::from_environment();
        Self {
            sessions: Vec::new(),
            tabs: Vec::new(),
            active_tab: None,
            status: String::new(),
            view_mode: TerminalViewMode::default(),
            session_list_stale: false,
            session_list_loaded: false,
            next_generation: 0,
            workspace_generation: 0,
            scrollback_lines: DEFAULT_SCROLLBACK_LINES,
            #[cfg(feature = "ghostty-vt-experiment")]
            ghostty_stream_experiment: backend.stream_enabled(),
            #[cfg(feature = "ghostty-vt-experiment")]
            ghostty_visible_experiment: backend.visible_enabled(),
        }
    }
}

impl TerminalDock {
    /// Preserve the immutable process-start choice across workspace changes.
    /// Saving a preference never changes a live parser or a Host PTY.
    pub fn for_workspace_with_backend(
        generation: u64, backend: crate::ghostty_backend_policy::GhosttyBackendPolicy,
    ) -> Self {
        let mut dock = Self::for_workspace(generation);
        #[cfg(feature = "ghostty-vt-experiment")]
        {
            dock.ghostty_stream_experiment = backend.stream_enabled();
            dock.ghostty_visible_experiment = backend.visible_enabled();
        }
        #[cfg(not(feature = "ghostty-vt-experiment"))]
        let _ = backend;
        dock
    }

    pub fn for_workspace(generation: u64) -> Self {
        Self {
            workspace_generation: generation,
            ..Self::default()
        }
    }

    /// Native-only visible VT scrollback cap; Host byte retention is separate.
    /// Apply a new selection to all live screen emulators without destroying
    /// output or changing Host session/PTY identity.
    pub fn set_scrollback_lines(&mut self, lines: usize) {
        let lines = lines.clamp(
            crate::vt_screen::MIN_SCROLLBACK_LINES,
            crate::vt_screen::MAX_SCROLLBACK_LINES,
        );
        self.scrollback_lines = lines;
        for tab in &mut self.tabs {
            tab.screen.set_scrollback_lines(lines);
            tab.transcript.set_lines(&mut tab.output, lines);
            if let Some(staged) = tab.staged_snapshot.as_mut() {
                staged.screen.set_scrollback_lines(lines);
                staged.transcript.set_lines(&mut staged.output, lines);
            }
        }
    }

    /// Mark all actually protected panes before creating new observe leases.
    /// A suspended view must request a complete snapshot, not resume a delta.
    pub fn prepare_visible_buffers(&mut self,protected:&[String],now:Instant)->bool{
        let mut restoring=false;
        for tab in &mut self.tabs{
            if protected.iter().any(|handle|handle==&tab.handle){
                tab.last_buffer_visible_at=Some(now);
                if tab.buffer_evicted{
                    tab.buffer_evicted=false;
                    restoring=true;
                }
            }
        }
        if restoring{self.status="Restoring terminal from retained Host output…".into();}
        restoring
    }

    /// Soft ceiling over the dock's resident emulator/transcript buffers.
    /// Keep active, split, detached, stopped, stale and incomplete views.
    /// Caller must retire the old stream after eviction before observing again.
    pub fn enforce_buffer_budget(&mut self,budget_bytes:usize,protected:&[String])->usize{
        if budget_bytes==0 || self.session_list_stale{return 0;}
        let mut total=self.tabs.iter().fold(0usize,|sum,tab|sum.saturating_add(tab.estimated_buffer_bytes()));
        if total<=budget_bytes{return 0;}
        let mut candidates=self.tabs.iter().enumerate().filter(|(_,tab)|{
            !tab.buffer_evicted && !tab.buffer_restoring && tab.running
                && tab.next_cursor.is_some() && tab.staged_snapshot.is_none()
                && !tab.stream_fallback_pending
                && !protected.iter().any(|handle|handle==&tab.handle)
                && self.sessions.iter().any(|session|session.running && session.handle==tab.handle
                    && session.workspace_id==tab.workspace_id && session.tab_id==tab.tab_id)
        }).map(|(index,tab)|(tab.last_buffer_visible_at,index)).collect::<Vec<_>>();
        candidates.sort_unstable();
        let mut evicted=0;
        for (_,index) in candidates{
            if total<=budget_bytes{break;}
            let tab=&mut self.tabs[index];
            let before=tab.estimated_buffer_bytes();
            // A blank screen has little releasable memory. Do not churn a
            // stream to release negligible allocations.
            if tab.screen.scrollback_available()==0 && tab.output.capacity()<=64*1024{continue;}
            tab.evict_buffer(self.scrollback_lines);
            total=total.saturating_sub(before).saturating_add(tab.estimated_buffer_bytes());
            evicted+=1;
        }
        evicted
    }

    pub fn invalidate_osc52_except(&mut self, allowed_index: Option<usize>) {
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if Some(index) != allowed_index {
                tab.screen.invalidate_pending_osc52();
            }
        }
    }

    pub fn scrollback_lines(&self) -> usize {
        self.scrollback_lines
    }

    /// Explicit shadow-mode control. New mirrors are created only from
    /// authoritative Host snapshots, never from the old text transcript.
    #[cfg(feature = "ghostty-vt-experiment")]
    pub fn set_ghostty_stream_experiment(&mut self, enabled: bool) {
        self.ghostty_stream_experiment = enabled;
        if !enabled {
            self.ghostty_visible_experiment = false;
            for tab in &mut self.tabs {
                tab.screen.disable_ghostty();
                if let Some(staged) = tab.staged_snapshot.as_mut() { staged.screen.disable_ghostty(); }
            }
        }
    }

    /// A new visible backend is only selected at the next complete Host
    /// snapshot. Disabling it immediately falls back to the preserved grid.
    #[cfg(feature = "ghostty-vt-experiment")]
    pub fn set_ghostty_visible_experiment(&mut self, enabled: bool) {
        if enabled {
            self.ghostty_stream_experiment = true;
            self.ghostty_visible_experiment = true;
        } else {
            self.set_ghostty_stream_experiment(false);
        }
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub fn ghostty_stream_frame(&mut self, target: &TerminalTabContextTarget) -> Result<Option<crate::ghostty_vt::GhosttyFrame>, crate::ghostty_vt::GhosttyError> {
        if !self.observed_screen_ready(target) { return Ok(None); }
        let Some(index) = self.index_for_context(target) else { return Ok(None); };
        let tab = &mut self.tabs[index];
        let Some(mirror) = tab.screen.ghostty.get_mut().as_mut() else { return Ok(None); };
        mirror.frame().map(Some)
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    pub fn capture_ghostty_checkpoint(&self, target: &TerminalTabContextTarget) -> Result<Option<crate::ghostty_stream_mirror::GhosttyStreamCheckpoint>, crate::ghostty_vt::GhosttyError> {
        if !self.observed_screen_ready(target) { return Ok(None); }
        let Some(index) = self.index_for_context(target) else { return Ok(None); };
        let tab = &self.tabs[index];
        let slot = tab.screen.ghostty.borrow();
        let (Some(mirror), Some(cursor)) = (slot.as_ref(), tab.next_cursor) else { return Ok(None); };
        if mirror.dimensions() != tab.screen.dimensions() { return Ok(None); }
        mirror.checkpoint(target.clone(), cursor).map(Some)
    }

    /// No stale checkpoint can replace a mirror after a new snapshot, output,
    /// resize, history-limit change, or recycled Host/tab generation.
    #[cfg(feature = "ghostty-vt-experiment")]
    pub fn install_ghostty_checkpoint(&mut self, restored: crate::ghostty_stream_mirror::RestoredGhosttyCheckpoint) -> bool {
        if !self.observed_screen_ready(restored.target()) { return false; }
        let Some(index) = self.index_for_context(restored.target()) else { return false; };
        let tab = &mut self.tabs[index];
        if tab.next_cursor != Some(restored.cursor()) || tab.screen.dimensions() != restored.dimensions()
            || tab.screen.ghostty.borrow().as_ref().is_none_or(|mirror| mirror.revision() != restored.source_revision()) {
            return false;
        }
        tab.screen.replace_ghostty(restored.into_mirror());
        true
    }

    pub fn workspace_generation(&self) -> u64 {
        self.workspace_generation
    }

    /// A failed CLI inventory is not authoritative evidence of a terminated
    /// Host session. Keep the current preview and running state for display,
    /// but reject new identity-sensitive actions until the Host confirms it.
    pub fn note_session_list_failure(&mut self) {
        self.session_list_stale = true;
    }

    pub fn session_list_is_loaded(&self) -> bool {
        self.session_list_loaded
    }

    pub fn session_list_is_stale(&self) -> bool {
        self.session_list_stale
    }

    /// Preserve the old screen until a safe CLI read arrives, but force that
    /// read to restore Host scrollback from scratch after stream loss.
    pub fn invalidate_stream_observers(&mut self) {
        for tab in &mut self.tabs {
            tab.staged_snapshot = None;
            tab.stream_resume_cursor = None;
            tab.stream_resume_deadline = None;
            if tab.stream_attached {
                tab.next_cursor = None;
                tab.stream_fallback_pending = true;
            }
        }
    }

    /// Planned stream replacement (e.g. another tab closed) and a clean
    /// transport disconnect may retain the last completed emulator state.
    /// Never resume a partially replayed snapshot or a polled text state.
    pub fn prepare_stream_reconnect(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(3);
        for tab in &mut self.tabs {
            let cursor = if tab.stream_attached && !tab.stream_fallback_pending
                && tab.staged_snapshot.is_none() { tab.next_cursor } else { None };
            tab.staged_snapshot = None;
            tab.screen.invalidate_pending_osc52();
            tab.stream_resume_cursor = cursor;
            tab.stream_resume_deadline = cursor.map(|_| deadline);
            if tab.stream_attached {
                tab.next_cursor = None;
                tab.stream_fallback_pending = true;
            }
        }
    }

    /// Accept a delta only against the still-intact exact emulator and
    /// original PTY geometry. A late CLI fallback or recycled identity
    /// cannot authorize appending raw bytes to a different screen.
    pub fn resume_stream_delta(
        &mut self, session_id: &str, workspace_id: &str, tab_id: &str,
        from_cursor: u64, rows: u16, cols: u16,
    ) -> bool {
        let Some(tab) = self.live_stream_tab_mut(session_id, workspace_id, tab_id) else { return false; };
        if tab.retained_stream_resume_cursor() != Some(from_cursor)
            || tab.screen.dimensions() != (rows, cols) || !tab.stream_attached
        { return false; }
        #[cfg(feature = "ghostty-vt-experiment")]
        if tab.screen.ghostty.borrow().as_ref().is_some_and(|mirror| mirror.dimensions() != (rows, cols)) {
            tab.screen.disable_ghostty();
        }
        tab.next_cursor = Some(from_cursor);
        tab.stream_fallback_pending = false;
        tab.stream_resume_cursor = None;
        tab.stream_resume_deadline = None;
        true
    }

    fn live_stream_tab_mut(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
    ) -> Option<&mut TerminalTab> {
        if !self.sessions.iter().any(|session| {
            session.running
                && session.handle == session_id
                && session.workspace_id == workspace_id
                && session.tab_id == tab_id
        }) {
            return None;
        }
        self.tabs.iter_mut().find(|tab| {
            !tab.buffer_evicted && tab.handle == session_id && tab.workspace_id == workspace_id && tab.tab_id == tab_id
        })
    }

    /// Buffer a Host snapshot into a private VT emulator. A large snapshot
    /// is delivered in multiple budgeted frames; none should replay history
    /// visibly while the user switches back to this Agent tab.
    pub fn stage_stream_snapshot(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        output_cursor: u64,
        rows: u16,
        cols: u16,
        bytes: &[u8],
    ) -> bool {
        #[cfg(feature = "ghostty-vt-experiment")]
        let enable_ghostty = (self.ghostty_stream_experiment, self.ghostty_visible_experiment);
        let Some(tab) = self.live_stream_tab_mut(session_id, workspace_id, tab_id) else {
            return false;
        };
        let mut staged = StagedTerminalSnapshot::new(
            rows,
            cols,
            tab.screen.scrollback_lines(),
            output_cursor.saturating_sub(bytes.len() as u64),
        );
        #[cfg(feature = "ghostty-vt-experiment")]
        if enable_ghostty.0 {
            staged.screen.start_ghostty(enable_ghostty.1);
        }
        staged.feed(bytes);
        tab.stream_resume_cursor = None;
        tab.stream_resume_deadline = None;
        tab.staged_snapshot = Some(staged);
        true
    }

    /// Atomically expose the restored screen only after every snapshot byte
    /// was parsed. Output frames arriving after the snapshot marker are
    /// appended normally; the PTY and its Host identity are unchanged.
    pub fn finish_stream_snapshot(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
    ) -> bool {
        let Some(tab) = self.live_stream_tab_mut(session_id, workspace_id, tab_id) else {
            return false;
        };
        let Some(staged) = tab.staged_snapshot.take() else {
            return false;
        };
        tab.screen = staged.screen;
        tab.output = staged.output;
        tab.transcript = staged.transcript;
        tab.decoder = staged.decoder;
        tab.stream_utf8_pending = staged.utf8_pending;
        tab.parse_budget = staged.parse_budget;
        tab.next_cursor = Some(staged.cursor);
        tab.buffer_restoring=false;
        tab.running = true;
        tab.stream_attached = true;
        tab.stream_fallback_pending = false;
        tab.stream_resume_cursor = None;
        tab.stream_resume_deadline = None;
        true
    }

    /// One-piece snapshot convenience for tests and callers that have the
    /// complete restored state. Live UI uses staged + finish separately.
    pub fn apply_stream_snapshot(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        output_cursor: u64,
        rows: u16,
        cols: u16,
        bytes: &[u8],
    ) -> bool {
        self.stage_stream_snapshot(
            session_id, workspace_id, tab_id, output_cursor, rows, cols, bytes,
        ) && self.finish_stream_snapshot(session_id, workspace_id, tab_id)
    }

    /// Append exactly one ordered Host output frame, retaining UTF-8 split
    /// bytes and using its *byte* count to advance the absolute Host cursor.
    pub fn apply_stream_output(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        bytes: &[u8],
    ) -> bool {
        self.apply_stream_output_with_clipboard(session_id, workspace_id, tab_id, bytes, false).0
    }

    pub fn apply_stream_output_with_clipboard(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        bytes: &[u8],
        allow_clipboard: bool,
    ) -> (bool, Option<String>) {
        if bytes.is_empty() {
            return (false, None);
        }
        let Some(tab) = self.live_stream_tab_mut(session_id, workspace_id, tab_id) else {
            return (false, None);
        };
        if let Some(staged) = tab.staged_snapshot.as_mut() {
            // These bytes may be the *rest* of a large Host snapshot.
            // Keep decoding offscreen until SnapshotComplete arrives.
            staged.feed(bytes);
            return (true, None);
        }
        if !tab.stream_attached || tab.stream_fallback_pending { return (false, None); }
        let started = Instant::now();
        #[cfg(feature = "ghostty-vt-experiment")]
        tab.screen.feed_ghostty_raw(bytes);
        let text = decode_terminal_stream_text(&mut tab.stream_utf8_pending, bytes);
        let clipboard = tab.screen.feed_with_osc52(&text, allow_clipboard);
        tab.decoder.append(&mut tab.output, &text);
        tab.transcript.trim(&mut tab.output);
        tab.parse_budget
            .observe(Instant::now(), bytes.len(), started.elapsed());
        tab.next_cursor = tab
            .next_cursor
            .map(|cursor| cursor.saturating_add(bytes.len() as u64));
        tab.stream_attached = true;
        (true, clipboard)
    }

    /// A resize acknowledgement must not update a private incomplete VT
    /// replay. The detached window waits for the original stream snapshot.
    pub fn observed_screen_ready(&self, target: &TerminalTabContextTarget) -> bool {
        self.context_target_is_live(target)
            && self.index_for_context(target).is_some_and(|index| {
                let tab = &self.tabs[index];
                tab.stream_attached && !tab.stream_fallback_pending && tab.staged_snapshot.is_none()
            })
    }

    /// Keep the local visible VT grid in sync after the Host accepts a
    /// normal viewport resize. Never change an unrelated or recycled tab.
    /// This does not create or resize a Host PTY; the Host request ran first.
    pub fn apply_host_accepted_viewport(
        &mut self,
        target: &TerminalTabContextTarget,
        cols: u16,
        rows: u16,
    ) -> bool {
        if !self.context_target_is_live(target) {
            return false;
        }
        let Some(index) = self.index_for_context(target) else {
            return false;
        };
        let Some(tab) = self.tabs.get_mut(index) else {
            return false;
        };
        if !tab.running {
            return false;
        }
        tab.screen.set_preview_size(rows, cols);
        #[cfg(feature = "ghostty-vt-experiment")]
        tab.screen.resize_ghostty_to_preview();
        true
    }

    pub fn context_target_at(&self, index: usize) -> Option<TerminalTabContextTarget> {
        let tab = self.tabs.get(index)?;
        Some(TerminalTabContextTarget {
            handle: tab.handle.clone(),
            workspace_id: tab.workspace_id.clone(),
            tab_id: tab.tab_id.clone(),
            generation: tab.generation,
            workspace_generation: self.workspace_generation,
        })
    }

    pub fn index_for_context(&self, target: &TerminalTabContextTarget) -> Option<usize> {
        if target.workspace_generation != self.workspace_generation {
            return None;
        }
        self.tabs.iter().position(|tab| {
            tab.handle == target.handle
                && tab.workspace_id == target.workspace_id
                && tab.tab_id == target.tab_id
                && tab.generation == target.generation
        })
    }

    /// Host-owned split pane assignment requires the same still-running
    /// session in the last authenticated Host list.
    pub fn context_target_is_live(&self, target: &TerminalTabContextTarget) -> bool {
        !self.session_list_stale
            && self.index_for_context(target).is_some()
            && self.sessions.iter().any(|session| {
                session.running
                    && session.handle == target.handle
                    && session.workspace_id == target.workspace_id
                    && session.tab_id == target.tab_id
            })
    }

    /// Drop a list reply captured for a workspace this dock no longer shows.
    pub fn apply_session_list(&mut self, generation: u64, sessions: Vec<TerminalSession>) -> bool {
        if generation != self.workspace_generation {
            return false;
        }
        self.update_sessions(sessions);
        true
    }

    /// Drop a read reply from an older workspace generation or a replaced session.
    pub fn apply_workspace_read(
        &mut self,
        generation: u64,
        ticket: &TerminalReadTicket,
        chunk: TerminalChunk,
    ) -> bool {
        if generation != self.workspace_generation {
            return false;
        }
        self.apply_ticket_chunk(ticket, chunk)
    }

    pub fn toggle_view_mode(&mut self) {
        self.view_mode = match self.view_mode {
            TerminalViewMode::Screen => TerminalViewMode::Transcript,
            TerminalViewMode::Transcript => TerminalViewMode::Screen,
        };
    }

    pub fn update_sessions(&mut self, sessions: Vec<TerminalSession>) {
        let mut sessions = sessions;
        // A snapshot RPC can complete after a newer Host delta. Preserve
        // that newer exact-identity status, but do not leak it to a recycled
        // handle, changed Agent type or a stopped session. A removed Hook
        // leaves a revision tombstone (state=None, updated_at=Some) so an
        // older inventory cannot resurrect a falsely "working" Agent.
        for current in &mut sessions {
            if !current.running {
                continue;
            }
            let Some(old) = self.sessions.iter().find(|old| {
                old.running
                    && old.handle == current.handle
                    && old.workspace_id == current.workspace_id
                    && old.tab_id == current.tab_id
                    && old.agent_type == current.agent_type
            }) else {
                continue;
            };
            let old_time = old
                .agent_updated_at
                .as_deref()
                .and_then(agent_host_utc_time_key);
            let current_time = current
                .agent_updated_at
                .as_deref()
                .and_then(agent_host_utc_time_key);
            if old.agent_state.is_none() {
                // A newer removal outranks a stale/unversioned snapshot.
                // Carry it across a no-status inventory until a verifiably
                // newer Hook state arrives. Equal times fail closed.
                if old_time.as_ref().is_some_and(|previous| {
                    current_time
                        .as_ref()
                        .is_none_or(|incoming| previous >= incoming)
                }) {
                    current.agent_state = None;
                    current.interrupted = false;
                    current.agent_state_started_at = None;
                    current.agent_updated_at = old.agent_updated_at.clone();
                }
            } else if current.agent_state.is_some()
                && old_time
                    .as_ref()
                    .zip(current_time.as_ref())
                    .is_some_and(|(previous, incoming)| previous > incoming)
            {
                // Never restore old activity when the Host explicitly lists
                // no state; only carry a more recent positive Hook state.
                current.agent_state = old.agent_state;
                current.interrupted = old.interrupted;
                current.agent_state_started_at = old.agent_state_started_at.clone();
                current.agent_updated_at = old.agent_updated_at.clone();
            }
        }
        self.session_list_stale = false;
        self.session_list_loaded = true;
        for tab in &mut self.tabs {
            if let Some(session) = sessions.iter().find(|item| {
                item.handle == tab.handle
                    && item.tab_id == tab.tab_id
                    && item.workspace_id == tab.workspace_id
            }) {
                tab.running = session.running;
            } else {
                tab.running = false;
            }
        }
        self.sessions = sessions;
        self.status = format!(
            "{} existing terminal(s) · all workspaces",
            self.sessions.len()
        );
    }

    /// Apply redacted authenticated Host deltas to the *existing* exact
    /// identity only. Cannot open/attach a tab, start PTYs or select panes.
    /// Older updates never replace newer state, regardless of event order.
    pub fn apply_agent_presence_changes(&mut self, changes: &[AgentPresenceChange]) -> bool {
        let mut changed = false;
        for change in changes.iter().take(MAX_TERMINALS) {
            let Some(session) = self.sessions.iter_mut().find(|session| {
                session.running
                    && session.handle == change.session_id
                    && session.workspace_id == change.workspace_id
                    && session.tab_id == change.tab_id
            }) else {
                continue;
            };
            // The Host may list a running PTY before its first Agent Hook.
            // A redacted, authenticated delta with the same session/workspace/
            // tab identity may identify it without creating or moving a PTY.
            // Never allow a different Agent adapter to clear or overwrite it,
            // unless no Hook has said yet which Agent it is.
            let reported = session.agent_state.is_some() || session.agent_updated_at.is_some();
            if reported
                && session
                    .agent_type
                    .as_ref()
                    .zip(change.agent_type.as_ref())
                    .is_some_and(|(known, incoming)| known != incoming)
            {
                continue;
            }
            // All updates, including removal, must be ordered against the
            // latest confirmed revision. An older "removed" event must not
            // erase a newer Working/Waiting/Blocked/Done event.
            let Some(incoming_time) = agent_host_utc_time_key(&change.updated_at) else {
                continue;
            };
            if session
                .agent_updated_at
                .as_deref()
                .and_then(agent_host_utc_time_key)
                .is_some_and(|previous_time| incoming_time < previous_time)
            {
                continue;
            }
            if change.removed {
                if session.agent_state.is_some()
                    || session.interrupted
                    || session.agent_updated_at.as_deref() != Some(change.updated_at.as_str())
                {
                    session.agent_state = None;
                    session.agent_updated_at = Some(change.updated_at.clone());
                    session.agent_state_started_at = None;
                    session.interrupted = false;
                    changed = true;
                }
                continue;
            }
            if change.state.is_none() || change.agent_type.is_none() {
                continue;
            }
            let next_interrupted =
                change.state == Some(AgentActivityState::Done) && change.interrupted;
            if session.agent_type.is_none()
                || session.agent_state != change.state
                || session.interrupted != next_interrupted
                || session.agent_updated_at.as_deref() != Some(change.updated_at.as_str())
            {
                session.agent_type = change.agent_type.clone();
                session.agent_state = change.state;
                session.interrupted = next_interrupted;
                session.agent_state_started_at = Some(change.state_started_at.clone());
                session.agent_updated_at = Some(change.updated_at.clone());
                changed = true;
            }
        }
        changed
    }

    /// Recreate only preview tabs whose three Host identities still match.
    /// Keep their saved order and selected tab without touching Host PTYs.
    /// Once the user has opened a tab explicitly, saved state cannot replace it.
    pub fn restore_previews_from_host_layout(&mut self, layout: &TerminalLayout) -> usize {
        if !self.tabs.is_empty() || self.sessions.is_empty() {
            return 0;
        }
        self.view_mode = if layout.transcript_view {
            TerminalViewMode::Transcript
        } else {
            TerminalViewMode::Screen
        };
        let mut recovered = Vec::new();
        for saved in layout.tabs.iter().take(MAX_OPEN_TABS) {
            let exact_identity_is_live = self.sessions.iter().any(|live| {
                live.handle == saved.handle
                    && live.tab_id == saved.tab_id
                    && live.workspace_id == saved.workspace_id
            });
            if exact_identity_is_live
                && !recovered
                    .iter()
                    .any(|handle: &String| handle == &saved.handle)
                && self.open(&saved.handle)
            {
                recovered.push(saved.handle.clone());
            }
        }
        if let Some(active) = &layout.active_handle {
            if recovered.iter().any(|handle| handle == active) {
                self.open(active);
            }
        }
        recovered.len()
    }

    pub fn open(&mut self, handle: &str) -> bool {
        let Some(session) = self
            .sessions
            .iter()
            .find(|session| session.handle == handle)
        else {
            return false;
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.handle == handle) {
            if self.tabs[index].tab_id != session.tab_id
                || self.tabs[index].workspace_id != session.workspace_id
            {
                // Explicitly selecting a new session with a reused handle
                // must not silently attach an old transcript.
                self.next_generation = self.next_generation.wrapping_add(1);
                self.tabs[index] =
                    TerminalTab::new(session, self.next_generation, self.scrollback_lines);
            }
            self.active_tab = Some(index);
            return true;
        }
        if self.tabs.len() >= MAX_OPEN_TABS {
            self.status = format!("Terminal preview limit reached ({MAX_OPEN_TABS})");
            return false;
        }
        self.next_generation = self.next_generation.wrapping_add(1);
        self.tabs.push(TerminalTab::new(
            session,
            self.next_generation,
            self.scrollback_lines,
        ));
        self.active_tab = Some(self.tabs.len() - 1);
        true
    }

    /// Reflect the authoritative current Workspace inventory without creating
    /// PTYs, replaying existing views, or stealing the selected tab.
    pub fn reconcile_workspace_sessions(&mut self, workspace_id: &str) -> bool {
        if self.session_list_stale {
            return false;
        }
        let before = self.tabs.len();
        let old_active = self.active().map(|tab| {
            (
                tab.handle.clone(),
                tab.workspace_id.clone(),
                tab.tab_id.clone(),
            )
        });
        let missing = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| {
                (!self.sessions.iter().any(|session| {
                    session.handle == tab.handle
                        && session.workspace_id == tab.workspace_id
                        && session.tab_id == tab.tab_id
                }))
                .then_some(i)
            })
            .collect::<Vec<_>>();
        let removed = !missing.is_empty();
        for i in missing.into_iter().rev() {
            self.close(i);
        }
        let wanted = self
            .sessions
            .iter()
            .filter(|session| {
                session.running
                    && session.workspace_id == workspace_id
                    && !self.tabs.iter().any(|tab| {
                        tab.handle == session.handle
                            && tab.workspace_id == session.workspace_id
                            && tab.tab_id == session.tab_id
                    })
            })
            .map(|session| session.handle.clone())
            .collect::<Vec<_>>();
        let mut added = false;
        let old_index = self.active_tab;
        for handle in wanted {
            added |= self.open(&handle);
        }
        self.active_tab = old_active
            .and_then(|(handle, workspace, tab_id)| {
                self.tabs.iter().position(|tab| {
                    tab.handle == handle && tab.workspace_id == workspace && tab.tab_id == tab_id
                })
            })
            .or(old_index.filter(|i| *i < self.tabs.len()))
            .or_else(|| (!self.tabs.is_empty()).then_some(0));
        removed || added || before != self.tabs.len()
    }

    /// Only a confirmed explicit close may remove a matching Host identity.
    pub fn confirm_workspace_session_closed(&mut self, target: &TerminalTabContextTarget) {
        self.sessions.retain(|session| {
            !(session.handle == target.handle
                && session.workspace_id == target.workspace_id
                && session.tab_id == target.tab_id)
        });
        if let Some(index) = self.index_for_context(target) {
            self.close(index);
        }
    }

    pub fn active(&self) -> Option<&TerminalTab> {
        self.active_tab.and_then(|index| self.tabs.get(index))
    }

    pub fn activate(&mut self, index: usize) -> bool {
        if index >= self.tabs.len() {
            return false;
        }
        self.active_tab = Some(index);
        true
    }

    pub fn read_request(&self) -> Option<(String, Option<u64>)> {
        self.active().filter(|tab|!tab.buffer_evicted)
            .map(|tab| (tab.handle.clone(), tab.next_cursor))
    }

    pub fn active_ticket(&self) -> Option<TerminalReadTicket> {
        self.ticket_at(self.active_tab?)
    }

    /// A second split viewport can poll a different tab without changing
    /// focus, while retaining the exact stale-response identity checks.
    pub fn ticket_at(&self, index: usize) -> Option<TerminalReadTicket> {
        let tab = self.tabs.get(index)?;
        if tab.buffer_evicted{return None;}
        if !self.sessions.iter().any(|session| {
            session.handle == tab.handle
                && session.tab_id == tab.tab_id
                && session.workspace_id == tab.workspace_id
        }) {
            return None;
        }
        Some(TerminalReadTicket {
            handle: tab.handle.clone(),
            cursor: tab.next_cursor,
            max_bytes: tab.parse_budget.max_read_bytes(),
            generation: tab.generation,
            buffer_read_epoch:tab.buffer_read_epoch,
        })
    }

    pub fn apply_ticket_chunk(
        &mut self,
        ticket: &TerminalReadTicket,
        chunk: TerminalChunk,
    ) -> bool {
        if ticket.handle != chunk.handle {
            return false;
        }
        if !self.sessions.iter().any(|session| {
            session.handle == ticket.handle
                && self.tabs.iter().any(|tab| {
                    tab.handle == ticket.handle
                        && tab.tab_id == session.tab_id
                        && tab.workspace_id == session.workspace_id
                })
        }) {
            // Session was lost on Host disconnect; reject queued output.
            return false;
        }
        let Some(tab) = self.tabs.iter().find(|tab| tab.handle == ticket.handle) else {
            return false;
        };
        // An authenticated Host stream now owns this preview's VT state.
        // A CLI read started before that stream attached can have the *same*
        // cursor, so cursor/generation equality alone cannot prevent it
        // overwriting fresh stream output. Only a confirmed stream loss
        // unlocks the full retained-Host-read fallback.
        if tab.staged_snapshot.is_some() || tab.defer_stream_fallback()
            || (tab.stream_attached && !tab.stream_fallback_pending)
        {
            return false;
        }
        if tab.buffer_evicted || ticket.buffer_read_epoch!=tab.buffer_read_epoch || ticket.generation != tab.generation || ticket.cursor != tab.next_cursor {
            return false;
        }
        self.apply_chunk(chunk)
    }

    pub fn apply_chunk(&mut self, chunk: TerminalChunk) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.handle == chunk.handle) else {
            // Async response for a closed tab is stale.
            return false;
        };
        let applied = tab.apply(chunk);
        if applied {
            self.status = "Read-only terminal output updated".into();
        }
        applied
    }

    pub fn close(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        self.active_tab = match self.active_tab {
            None => None,
            Some(_) if self.tabs.is_empty() => None,
            Some(active) if active == index => Some(index.min(self.tabs.len() - 1)),
            Some(active) if active > index => Some(active - 1),
            Some(active) => Some(active),
        };
    }

    /// Reorder a local preview tab. The tab keeps its transcript, cursor and
    /// VT screen state, and the active selection follows the same terminal
    /// tab rather than the numeric slot. Returns false for out-of-range
    /// indexes. This never touches Host PTYs.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return false;
        }
        if from == to {
            return true;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        if let Some(active) = self.active_tab {
            let shifted = if active == from {
                to
            } else if from < active && active <= to {
                active - 1
            } else if to <= active && active < from {
                active + 1
            } else {
                active
            };
            self.active_tab = Some(shifted);
        }
        true
    }

    /// Activate the next local preview tab, wrapping around. Returns false
    /// when no tabs are open.
    pub fn activate_next(&mut self) -> bool {
        let len = self.tabs.len();
        if len == 0 {
            return false;
        }
        let next = self.active_tab.map_or(0, |active| (active + 1) % len);
        self.active_tab = Some(next);
        true
    }

    /// Activate the previous local preview tab, wrapping around. Returns
    /// false when no tabs are open.
    pub fn activate_previous(&mut self) -> bool {
        let len = self.tabs.len();
        if len == 0 {
            return false;
        }
        let previous = self
            .active_tab
            .map_or(len - 1, |active| (active + len - 1) % len);
        self.active_tab = Some(previous);
        true
    }

    /// Close every local preview tab except `keep`. Returns the number of
    /// tabs closed. Host sessions and PTYs are never terminated.
    pub fn close_others(&mut self, keep: usize) -> usize {
        if keep >= self.tabs.len() {
            return 0;
        }
        let closed = self.tabs.len() - 1;
        let kept = self.tabs.remove(keep);
        self.tabs.clear();
        self.tabs.push(kept);
        self.active_tab = Some(0);
        closed
    }

    /// Close local preview tabs to the right of `keep` (higher indexes).
    /// Returns the number of tabs closed. Host sessions and PTYs are never
    /// terminated.
    pub fn close_to_right(&mut self, keep: usize) -> usize {
        if keep >= self.tabs.len() {
            return 0;
        }
        let closed = self.tabs.len() - keep - 1;
        self.tabs.truncate(keep + 1);
        if let Some(active) = self.active_tab {
            if active > keep {
                self.active_tab = Some(keep);
            }
        }
        closed
    }
}

#[cfg(test)]
#[path = "terminal_dock_tests.rs"]
mod tests;
