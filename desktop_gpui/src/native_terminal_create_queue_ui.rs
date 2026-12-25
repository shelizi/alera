//! New Terminal / New Agent requests made while an earlier create is pending.
//!
//! The Host confirms one create at a time per window. A request made in the
//! meantime waits here instead of being refused, and starts once the earlier
//! one is confirmed or a fresh Host session list has settled its outcome.
use super::*;

const MAX_QUEUED_CREATES: usize = 8;

pub(super) struct QueuedTerminalCreate {
    pane: PaneSlot,
    agent_id: Option<String>,
}

impl Workbench {
    /// Returns false when the request cannot wait: a split is bound to the
    /// exact layout it was made in, and an unreadable recovery record or one
    /// owned by a Dashboard launch never settles from this pane.
    pub(super) fn queue_terminal_create(
        &mut self,
        target: &PaneAttachGuard,
        agent_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let dashboard_owns_record = self
            .global_agent_create_journal
            .as_ref()
            .is_some_and(|(root, _)| root == self.model.root());
        if target.is_new_split() || self.terminal_create_journal.is_none() || dashboard_owns_record {
            return false;
        }
        let locale = self.settings_menu_locale;
        if self.queued_terminal_creates.len() >= MAX_QUEUED_CREATES {
            self.model.set_info_status(tr(locale, "Too many terminals are waiting to open"));
            cx.notify();
            return true;
        }
        self.queued_terminal_creates.push_back(QueuedTerminalCreate {
            pane: target.pane(),
            agent_id: agent_id.map(str::to_owned),
        });
        self.model.set_info_status(tr(locale, "Opening as soon as the previous terminal is ready"));
        self.refresh_terminals(cx);
        cx.notify();
        true
    }

    /// `host_offline` means no Runtime Host is running, so an earlier create
    /// cannot have left a live terminal behind.
    pub(super) fn drain_queued_terminal_creates(&mut self, host_offline: bool, cx: &mut Context<Self>) {
        if self.queued_terminal_creates.is_empty()
            || self.agent_launch_busy
            || self.terminal_create_flow.is_creating()
            || self.terminal_create_flow.is_waiting()
        {
            return;
        }
        if self.terminal_create_flow.is_active() {
            if self.terminal_create_journal.is_some() {
                self.terminal_create_inventory_verified |= host_offline;
                if !self.terminal_create_inventory_verified {
                    self.refresh_terminals(cx);
                    return;
                }
                // The user asked for another terminal and every live session
                // is listed, so the uncertain one no longer blocks it.
                self.cancel_host_terminal_confirmation(cx);
            }
            if self.terminal_create_flow.is_active() {
                self.queued_terminal_creates.clear();
                self.model.set_status(self.terminals.status.clone());
                cx.notify();
                return;
            }
        }
        let Some(next) = self.queued_terminal_creates.pop_front() else { return };
        let generation = self.workspace_generation;
        let target = PaneAttachGuard::capture(generation, next.pane, &self.mixed_panes)
            .or_else(|| PaneAttachGuard::capture(generation, PaneSlot::Primary, &self.mixed_panes));
        if let Some(target) = target {
            self.create_host_terminal_targeted(target, next.agent_id, None, cx);
        }
    }

    /// The Host already answered with the created tab, so its outcome is known
    /// even though the session list has not shown it yet. Leaving the record
    /// would report an interrupted create when this workspace is reopened.
    pub(super) fn settle_terminal_creates_before_switch(&mut self) {
        self.queued_terminal_creates.clear();
        if self.terminal_create_flow.is_waiting() || self.terminal_create_flow.is_timed_out() {
            self.retire_host_create_journal();
        }
    }
}
