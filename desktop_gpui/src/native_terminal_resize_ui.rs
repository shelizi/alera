use super::*;

impl Workbench {
    /// Native terminal content routes keys and committed IME text directly to
    /// the Host PTY; no always-visible proxy command input is needed.
    fn resize_terminal(&mut self, cols: u16, rows: u16, cx: &mut Context<Self>) {
        if self
            .terminals
            .active_tab
            .is_some_and(|index| self.detached_index() == Some(index))
        {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Host CLI unavailable for Resize".into();
            cx.notify();
            return;
        };
        let Some(tab) = self.terminals.active() else {
            self.terminals.status = "Choose a running Host terminal before Resize".into();
            cx.notify();
            return;
        };
        if !tab.running {
            self.terminals.status = "Cannot resize a stopped Host terminal".into();
            cx.notify();
            return;
        }
        let handle = tab.handle.clone();
        let tab_id = tab.tab_id.clone();
        let generation = self.workspace_generation;
        if let Some(target) = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index))
        {
            self.terminal_auto_resize.observe(
                self.terminal_viewport_observations.borrow().clone(),
                Instant::now(),
            );
            self.terminal_auto_resize.suspend_until_changed(&target);
        }
        self.main_terminal_resize_inflight.push(handle.clone());
        self.terminals.status = format!("Requesting Host viewport {cols}×{rows}…");
        cx.notify();
        cx.spawn(async move |view, cx| {
            let request_handle = handle.clone();
            let result = cx.background_spawn(async move {
                bridge.resize_terminal(&request_handle, cols, rows)
            }).await;
            view.update(cx, |view, cx| {
                view.finish_main_terminal_resize(&handle);
                if view.workspace_generation != generation || !view.terminals.active().is_some_and(|tab| {
                    tab.handle == handle && tab.tab_id == tab_id
                }) {
                    return;
                }
                view.terminals.status = match result {
                    Ok(outcome) => {
                        if outcome.may_update_preview() {
                            if let Some(target) = view
                                .terminals
                                .active_tab
                                .and_then(|index| view.terminals.context_target_at(index))
                            {
                                view.terminals.apply_host_accepted_viewport(&target, cols, rows);
                            }
                        }
                        match outcome {
                            TerminalResizeOutcome::Applied => {
                                format!("Host viewport applied: {cols}×{rows}")
                            }
                            TerminalResizeOutcome::Deferred => {
                                format!("Host viewport {cols}×{rows} deferred: mobile client controls PTY")
                            }
                            TerminalResizeOutcome::LegacyUnconfirmed => {
                                format!("Requested {cols}×{rows}; legacy Host did not confirm PTY resize")
                            }
                        }
                    }
                    Err(error) => format!("Host Resize refused: {error}"),
                };
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Run from the existing Workbench lifecycle poll, never from render.
    /// Each pending viewport is bound to one exact still-live Host tab and
    /// is dispatched through the allowlisted, non-starting CLI resize verb.
    fn finish_main_terminal_resize(&mut self, handle: &str) {
        if let Some(index) = self
            .main_terminal_resize_inflight
            .iter()
            .position(|value| value == handle)
        {
            self.main_terminal_resize_inflight.swap_remove(index);
        }
        self.terminal_resize_signal.raise();
    }

    pub(super) fn flush_auto_terminal_resizes(&mut self, cx: &mut Context<Self>) {
        self.flush_detached_viewport(cx);
        self.observe_auto_terminal_viewports();
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let now = Instant::now();
        for change in self
            .terminal_auto_resize
            .take_ready_excluding(now, &self.main_terminal_resize_inflight)
        {
            if self.host_tab_is_detached(&change.target)
                || !self.terminals.context_target_is_live(&change.target)
                || !self
                    .terminals
                    .tabs
                    .iter()
                    .any(|tab| tab.handle == change.target.handle && tab.running)
            {
                continue;
            }
            let handle = change.target.handle.clone();
            let target = change.target.clone();
            let requested = change.clone();
            let generation = self.workspace_generation;
            let (cols, rows) = (change.cols, change.rows);
            let bridge = bridge.clone();
            self.main_terminal_resize_inflight.push(handle.clone());
            cx.spawn(async move |view, cx| {
                let result = cx.background_spawn(async move {
                    bridge.resize_terminal(&handle, cols, rows)
                }).await;
                view.update(cx, |view, cx| {
                    view.finish_main_terminal_resize(&target.handle);
                    view.terminal_auto_resize.observe(view.terminal_viewport_observations.borrow().clone(), Instant::now());
                    if view.workspace_generation != generation
                        || view.host_tab_is_detached(&target)
                        || !view.terminals.context_target_is_live(&target)
                        || !view.terminal_auto_resize.can_apply_response(&requested)
                    {
                        return;
                    }
                    match result {
                        Ok(outcome) if outcome.may_update_preview() => {
                            // Resize was applied (or legacy Host did not
                            // report disposition). Keep local preview in sync.
                            if view.terminals.apply_host_accepted_viewport(&target, cols, rows) {
                                cx.notify();
                            }
                        }
                        Ok(TerminalResizeOutcome::Deferred) => {
                            // The phone owns the PTY: keep its actual grid,
                            // which follows ConPTY resize notifications.
                            view.terminals.status = format!(
                                "Host deferred {cols}×{rows}: mobile client controls this Terminal"
                            );
                            cx.notify();
                        }
                        Ok(_) => {}
                        Err(error) => {
                            view.terminals.status = format!(
                                "Auto Resize {cols}×{rows} refused (no repeated retries until size changes): {error}"
                            );
                            cx.notify();
                        }
                    }
                }).ok();
            }).detach();
        }
    }

    pub(super) fn observe_auto_terminal_viewports(&mut self) {
        self.terminal_auto_resize.observe(
            self.terminal_viewport_observations.borrow().clone(),
            Instant::now(),
        );
    }
}
