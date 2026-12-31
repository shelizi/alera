//! Whether the window can leave the workspace it shows, and how it leaves one
//! whose folder or registration was removed.
use super::*;

const TRY_AGAIN: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaving {
    /// The window shows something else.
    Left,
    /// Something was opened during the removal that has to end first.
    Waiting,
    /// The other workspace did not open. The status says why.
    Failed,
}

/// The first of these that is true keeps the window where it is. `leaves` is
/// false for the workspace that is already shown.
#[derive(Default)]
struct LeaveBlockers {
    replacing: bool,
    composer_drafts: bool,
    detached_editor: bool,
    detached_terminal: bool,
    busy: bool,
}

impl LeaveBlockers {
    fn reason(&self, leaves: bool) -> Option<&'static str> {
        if self.replacing {
            Some("Finish or stop replacements before switching workspaces")
        } else if leaves && self.composer_drafts {
            Some("Send or clear terminal composer drafts before switching workspaces")
        } else if leaves && self.detached_editor {
            Some("Return the detached editor before switching workspaces")
        } else if leaves && self.detached_terminal {
            Some("Return the detached terminal before switching workspaces")
        } else if self.busy {
            Some("Finish current Git, Worktree or Host terminal create before switching projects")
        } else {
            None
        }
    }
}

impl Workbench {
    pub(super) fn workspace_leave_refusal(&self, leaves: bool, cx: &App) -> Option<String> {
        LeaveBlockers {
            replacing: self.workspace_replace_applying(),
            composer_drafts: self.has_live_composer_drafts(cx),
            // Detached Editors retain their workspace's live draft owner.
            detached_editor: self.detached_editor_window.is_some(),
            // A single shared TerminalDock belongs to this workspace. Return
            // its detached window before replacing the workspace generation.
            detached_terminal: self.detached_host_window.is_some(),
            busy: self.worktree_busy
                || self.mcp_workspace_create_busy
                || self.terminal_create_flow.is_creating()
                || self.git_action_busy
                || self.agent_launch_busy
                || self.mcp_compare_busy,
        }
        .reason(leaves)
        .map(|reason| tr(self.settings_menu_locale, reason))
    }

    /// Why the shown workspace may not be removed now. It is asked before
    /// anything is closed or deleted, because the window has to leave it after.
    pub(super) fn removal_leave_refusal(&self, cx: &App) -> Option<String> {
        self.workspace_leave_refusal(true, cx).or_else(|| {
            self.keep_unsaved_editors(cx)
                .err()
                .map(|error| tr_message(self.settings_menu_locale, &error))
        })
    }

    /// One try to go from the removed workspace to `next`.
    fn leave_removed_workspace(
        &mut self,
        removed: &Path,
        next: &Path,
        told: &mut bool,
        cx: &mut Context<Self>,
    ) -> Leaving {
        if self.model.root() != removed {
            return Leaving::Left;
        }
        if let Some(reason) = self.removal_leave_refusal(cx) {
            if !std::mem::replace(told, true) {
                self.model.set_info_status(reason);
                cx.notify();
            }
            return Leaving::Waiting;
        }
        self.switch_workspace(next.to_path_buf(), cx);
        if self.model.root() == removed { Leaving::Failed } else { Leaving::Left }
    }

    /// Goes on trying while something opened during the removal is in the way.
    pub(super) async fn leave_after_removal(
        view: &gpui::WeakEntity<Self>,
        removed: &Path,
        next: &Path,
        cx: &mut gpui::AsyncApp,
    ) -> Leaving {
        let mut told = false;
        loop {
            match view.update(cx, |view, cx| view.leave_removed_workspace(removed, next, &mut told, cx)) {
                Ok(Leaving::Waiting) => cx.background_executor().timer(TRY_AGAIN).await,
                Ok(done) => return done,
                Err(_) => return Leaving::Failed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_blocks_leaving_is_named_in_every_language() {
        assert_eq!(LeaveBlockers::default().reason(true), None);
        for blockers in [
            LeaveBlockers { replacing: true, ..Default::default() },
            LeaveBlockers { composer_drafts: true, ..Default::default() },
            LeaveBlockers { detached_editor: true, ..Default::default() },
            LeaveBlockers { detached_terminal: true, ..Default::default() },
            LeaveBlockers { busy: true, ..Default::default() },
        ] {
            let reason = blockers.reason(true).unwrap();
            for locale in UiLocale::ALL.into_iter().filter(|locale| *locale != UiLocale::English) {
                assert_ne!(tr(locale, reason), reason);
            }
        }
    }

    #[test]
    fn a_detached_window_does_not_keep_the_shown_workspace_from_being_selected() {
        let blockers = LeaveBlockers { detached_editor: true, detached_terminal: true, composer_drafts: true, ..Default::default() };
        assert_eq!(blockers.reason(false), None);
        assert!(blockers.reason(true).is_some());
    }
}
