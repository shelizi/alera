//! Classic's toast rules without any UI: at most three visible per placement,
//! the rest queued, four seconds each, and one tone per message.

use std::collections::VecDeque;
use std::time::Duration;

pub const MAX_VISIBLE_TOASTS: usize = 3;
pub const TOAST_DURATION: Duration = Duration::from_secs(4);
/// Classic's `AleraTokens.durationMid`.
pub const TOAST_EXIT_DURATION: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Success,
    Error,
    Info,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastPlacement {
    #[default]
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub tone: ToastTone,
    pub placement: ToastPlacement,
    pub exiting: bool,
}

#[derive(Debug, Default)]
pub struct ToastQueue {
    visible: Vec<Toast>,
    pending: VecDeque<(ToastTone, String, ToastPlacement)>,
    next_id: u64,
}

impl ToastQueue {
    pub fn visible(&self) -> &[Toast] {
        &self.visible
    }

    /// Returns the id to time out when the toast is shown right away. The same
    /// message already on screen or waiting is not repeated, because several
    /// workbench owners report one result.
    pub fn push(&mut self, tone: ToastTone, message: &str) -> Option<u64> {
        self.push_at(tone, message, ToastPlacement::BottomRight)
    }

    pub fn push_at(
        &mut self,
        tone: ToastTone,
        message: &str,
        placement: ToastPlacement,
    ) -> Option<u64> {
        let message = message.trim();
        if message.is_empty()
            || self.visible.iter().any(|toast| !toast.exiting && toast.message == message)
            || self.pending.iter().any(|(_, waiting, _)| waiting == message)
        {
            return None;
        }
        if self
            .visible
            .iter()
            .filter(|toast| toast.placement == placement)
            .count()
            >= MAX_VISIBLE_TOASTS
        {
            self.pending
                .push_back((tone, message.to_owned(), placement));
            return None;
        }
        Some(self.show(tone, message.to_owned(), placement))
    }

    pub fn begin_exit(&mut self, id: u64) -> bool {
        match self.visible.iter_mut().find(|toast| toast.id == id && !toast.exiting) {
            Some(toast) => {
                toast.exiting = true;
                true
            }
            None => false,
        }
    }

    /// Remove a finished toast and return the queued one that took its place.
    pub fn remove(&mut self, id: u64) -> Option<u64> {
        let before = self.visible.len();
        self.visible.retain(|toast| toast.id != id);
        if self.visible.len() == before {
            return None;
        }
        let index = self.pending.iter().position(|(_, _, placement)| {
            self.visible
                .iter()
                .filter(|toast| toast.placement == *placement)
                .count()
                < MAX_VISIBLE_TOASTS
        })?;
        let (tone, message, placement) = self.pending.remove(index)?;
        Some(self.show(tone, message, placement))
    }

    fn show(&mut self, tone: ToastTone, message: String, placement: ToastPlacement) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        self.visible.push(Toast { id: self.next_id, message, tone, placement, exiting: false });
        self.next_id
    }
}

const NAVIGATION: &[&str] = &["Opened ", "Previewing ", "Viewing ", "Closed ", "Reloaded "];
const ROUTINE: &[&str] = &[
    "Ready", "Selected ", "Focused ", "Folder opened", "Explorer refreshed", "Native Settings",
    "Native text editor opened", "Native editor closed", "Native document preview", "Editor closed",
    "Switched to the editor", "The selected file is already", "Compared ", "Comparing ", "Revealed ",
    "Workspace already open", "MCP: opened", "File saved;",
];
const FAILURES: &[&str] = &[
    "Cannot ", "Could not", "Unable to", " refused", " failed", "unavailable", "not saved",
    "not synchronized", "not confirmed", "not applied", "not closed", " blocked", "Blocked ",
    "no longer", "unsupported", "interrupted", "unverified", "outcome unknown", "missing",
    "stopped:", "Host offline", "not found", "saved state retained",
    "rejected", "aborted", "partially updated", "but not selected", "could not", "workspace list:",
];
const GUIDANCE: &[&str] = &[
    "Save ", "Finish ", "Select ", "Close ", "Wait ", "Choose ", "Enter ", "Click ", "Return ",
    "Drop ", "Refresh ", "Reorder ", "Focus ", "Split ", "Open ",
    "Deleting ", "This ", "Language server setting", "Host created the Workspace, but",
];
const SUCCESS_STARTS: &[&str] = &[
    "Added ", "Applied ", "Committed ", "Copied", "Created ", "Cut ", "Deleted ",
    "Checked out ", "Cherry-picked ", "Discarded ", "Dropped ", "Fast-forwarded ", "Fetched ", "Imported ", "Merged ", "Moved ", "Permanently deleted ", "Pinned ",
    "Published ", "Pulled ", "Pushed ", "Rebased ", "Renamed ", "Reset to ", "Reverted ", "Restored ", "Staged ", "Stashed ",
    "Switched to ", "Synced ", "Unstaged ",
];
const SUCCESS_PARTS: &[&str] = &[
    " saved", " removed", " created", " updated", " succeeded", " completed", " copied", " slept",
    " assigned", " reloaded", " closed", " ready", " added to ",
];

/// Tone of an untranslated workbench status, or `None` when Classic shows no
/// toast for it: progress text, and results the interface already shows, such
/// as a tab that opened.
pub fn status_tone(message: &str) -> Option<ToastTone> {
    let message = message.trim();
    let starts = |list: &[&str]| list.iter().any(|part| message.starts_with(part));
    let contains = |list: &[&str]| list.iter().any(|part| message.contains(part));
    if message.is_empty() || message.ends_with('…') || message.ends_with("...") || starts(NAVIGATION) {
        return None;
    }
    if contains(FAILURES) {
        return Some(ToastTone::Error);
    }
    if starts(ROUTINE)
        || (message.starts_with("Restored ") && (message.contains("tab(s)") || message.contains("workspace")))
    {
        return None;
    }
    if starts(GUIDANCE) {
        return Some(ToastTone::Info);
    }
    if starts(SUCCESS_STARTS) || contains(SUCCESS_PARTS) {
        return Some(ToastTone::Success);
    }
    Some(ToastTone::Info)
}

/// Second-click confirmations are answered beside the button that armed them.
pub fn is_inline_confirmation(message: &str) -> bool {
    message.contains(" again") && (message.contains("onfirm") || message.contains("Click "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_three_and_promotes_the_oldest_waiting_toast() {
        let mut queue = ToastQueue::default();
        let first = queue.push(ToastTone::Info, "one").unwrap();
        queue.push(ToastTone::Info, "two").unwrap();
        queue.push(ToastTone::Info, "three").unwrap();
        assert_eq!(queue.push(ToastTone::Error, "four"), None);
        assert_eq!(queue.push(ToastTone::Error, "five"), None);
        assert_eq!(queue.visible().len(), MAX_VISIBLE_TOASTS);
        assert!(queue.begin_exit(first));
        assert!(!queue.begin_exit(first));
        assert!(queue.remove(first).is_some());
        assert_eq!(queue.visible().last().unwrap().message, "four");
        assert_eq!(queue.remove(first), None);
        assert_eq!(queue.visible().len(), MAX_VISIBLE_TOASTS);
    }

    #[test]
    fn repeats_a_message_only_after_it_starts_leaving() {
        let mut queue = ToastQueue::default();
        let id = queue.push(ToastTone::Error, " Same ").unwrap();
        assert_eq!(queue.push(ToastTone::Error, "Same"), None);
        assert_eq!(queue.push(ToastTone::Info, "  "), None);
        queue.begin_exit(id);
        assert!(queue.push(ToastTone::Error, "Same").is_some());
    }

    #[test]
    fn shows_a_safe_toast_even_when_the_other_stack_is_full() {
        let mut queue = ToastQueue::default();
        queue.push(ToastTone::Info, "one").unwrap();
        queue.push(ToastTone::Info, "two").unwrap();
        queue.push(ToastTone::Info, "three").unwrap();
        let conflict_id = queue
            .push_at(ToastTone::Error, "conflict", ToastPlacement::BottomLeft)
            .unwrap();
        let conflict = queue
            .visible()
            .iter()
            .find(|toast| toast.message == "conflict")
            .unwrap();
        assert_eq!(conflict.placement, ToastPlacement::BottomLeft);
        assert_eq!(conflict.id, conflict_id);
    }

    #[test]
    fn tones_follow_the_result_and_routine_messages_stay_quiet() {
        for quiet in [
            "", "Ready · open a file or Terminal tab", "Opened failed.rs (read-only)", "Previewing a.rs (read-only)",
            "Selected 3 Explorer item(s)", "Loading selected Git file history…", "Removing selected Worktree...",
            "Restored 2 read-only preview tab(s)", "Restored workspace Source Control root",
            "File saved; reopen preview to see latest bytes",
        ] {
            assert_eq!(status_tone(quiet), None, "{quiet}");
        }
        for error in [
            "Cannot open folder: denied", "Git operation refused: dirty", "Merge refused: x", "Tree refresh failed: x",
            "File saved; draft cleanup failed: x", "Selected Explorer row is no longer visible",
            "Restored workspace root for this session only; saved state retained: x",
            "New Terminal unavailable: Alera CLI not found",
        ] {
            assert_eq!(status_tone(error), Some(ToastTone::Error), "{error}");
        }
        for success in [
            "Pushed topic to origin", "Switched to branch topic", "Project added to saved projects", "Worktree folder removed; its branch is kept",
            "Restored 2 tracked file(s) from index; staged changes preserved", "Workspace created and opened in external editor",
        ] {
            assert_eq!(status_tone(success), Some(ToastTone::Success), "{success}");
        }
        for info in ["Finish current Git operation first", "Select a Git original read-only tab first", "Save editor buffers and reopen the conflict review first"] {
            assert_eq!(status_tone(info), Some(ToastTone::Info), "{info}");
        }
    }

    #[test]
    fn inline_confirmations_are_recognised() {
        assert!(is_inline_confirmation("Move 2 file(s) to the OS Recycle Bin? Confirm Trash again. Original"));
        assert!(!is_inline_confirmation("Pushed topic"));
    }
}
