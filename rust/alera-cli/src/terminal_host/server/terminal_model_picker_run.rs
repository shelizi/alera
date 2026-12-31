//! Drives the model menu of an Agent, one key per look at the screen, and never
//! leaves it open. A key is only sent after the screen showed the last one, and
//! Enter only after the same screen was seen twice.
use super::agent_key_screen::{encode_keys, render_terminal_screen, RenderedScreen};
use super::terminal_model_menu::{MenuStage, PendingMenuSwitch, TAIL_BYTES};
use super::terminal_model_menu_plan::{screen_block_reason, UserSwitchStep};
use super::terminal_model_picker::{menu_is_open, open_picker, OpenPicker};
use super::terminal_model_picker_steps::{
    next_action, PickerAction, PickerProgress, KEY_REFUSED, NOT_OPENED, NOT_READ, OTHER_QUESTION,
    STAYED_OPEN,
};
use super::ServerActor;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::PtyWriteCompletion;
use std::time::{Duration, Instant};

const ANSWER_TIMEOUT: Duration = Duration::from_secs(6);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(4);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
const KEY_PAUSE: Duration = Duration::from_millis(250);
/// The command that opens the menu may still be on its way.
const LATE_MENU: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PickerRun {
    progress: PickerProgress,
    deadline: Instant,
    next_action_at: Instant,
    /// The screen the last key was sent to.
    sent_screen: String,
    seen_screen: String,
}

impl PickerRun {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            progress: PickerProgress::default(),
            deadline: now + ANSWER_TIMEOUT,
            next_action_at: now + KEY_PAUSE,
            sent_screen: String::new(),
            seen_screen: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LeavingMenu {
    status: &'static str,
    reason: Option<&'static str>,
    /// Nothing was confirmed, so the Agent still uses what it used before.
    unchanged: bool,
    /// The menu was never recognized, so one Esc is sent without seeing it.
    unseen: bool,
    settles_after: Instant,
    deadline: Instant,
    next_action_at: Instant,
    escaped_screen: String,
}

impl LeavingMenu {
    fn new(status: &'static str, reason: Option<&'static str>) -> Self {
        let now = Instant::now();
        Self {
            status,
            reason,
            unchanged: true,
            unseen: false,
            settles_after: now,
            deadline: now + CLOSE_TIMEOUT,
            next_action_at: now,
            escaped_screen: String::new(),
        }
    }

    pub fn cancelled() -> Self {
        Self {
            settles_after: Instant::now() + LATE_MENU,
            ..Self::new("cancelled", None)
        }
    }
}

struct Look {
    screen: RenderedScreen,
    picker: Option<OpenPicker>,
    open: bool,
    blocked: Option<&'static str>,
}

impl ServerActor {
    fn look_at_menu(&self, entry: &PendingMenuSwitch) -> Option<Look> {
        let live = self.sessions.get(&entry.session_id)?;
        let raw = live.exact_tail_bytes(TAIL_BYTES);
        let dims = live.current_dims;
        let screen = render_terminal_screen(entry.session_instance, &raw, dims).ok()?;
        let picker = open_picker(&screen.raw_lines);
        Some(Look {
            open: menu_is_open(&entry.agent_type, &screen.raw_lines),
            blocked: screen_block_reason(&raw, dims),
            picker,
            screen,
        })
    }

    fn send_menu_bytes(&mut self, entry: &PendingMenuSwitch, bytes: &[u8]) -> bool {
        let Some(session) = self
            .sessions
            .get_mut(&entry.session_id)
            .filter(|session| session.running() && session.instance_id() == entry.session_instance)
        else {
            return false;
        };
        let completion = PtyWriteCompletion::LeadKeyInput {
            session_instance_id: entry.session_instance,
        };
        session.queue_write(completion, bytes).is_ok()
    }

    fn send_menu_key(
        &mut self,
        entry: &PendingMenuSwitch,
        key: &str,
        screen: &RenderedScreen,
    ) -> bool {
        encode_keys(&[key.to_owned()], screen.application_cursor)
            .is_ok_and(|bytes| self.send_menu_bytes(entry, &bytes))
    }

    /// Whether the switch goes on, like the other steps of the menu.
    pub(super) fn step_model_picker(
        &mut self,
        entry: &mut PendingMenuSwitch,
        mut run: PickerRun,
    ) -> bool {
        let now = Instant::now();
        if now < run.next_action_at {
            return true;
        }
        let target = match entry.steps.get(entry.next_index) {
            Some(UserSwitchStep::Picker { target, .. }) => target.clone(),
            _ => return false,
        };
        let Some(look) = self.look_at_menu(entry) else {
            return true;
        };
        let id = look.screen.screen_id.clone();
        if now >= run.deadline {
            let (reason, unseen) = match (&look.picker, look.blocked) {
                (Some(_), _) => (NOT_READ, false),
                (None, Some("quotaMenu")) => (OTHER_QUESTION, true),
                (None, Some(_)) => (OTHER_QUESTION, false),
                (None, None) => (NOT_OPENED, !look.open),
            };
            entry.stage = MenuStage::Leaving(LeavingMenu {
                unseen,
                ..LeavingMenu::new("failed", Some(reason))
            });
            return true;
        }
        let steady = run.seen_screen == id;
        run.seen_screen = id.clone();
        let Some(picker) = &look.picker else {
            // Codex asks for no level when the model has only one.
            entry.stage = if run.progress.chosen.is_some() && steady && !look.open {
                closing(now)
            } else {
                MenuStage::InPicker(run)
            };
            return true;
        };
        if run.sent_screen == id {
            entry.stage = MenuStage::InPicker(run);
            return true;
        }
        let (action, progress) = next_action(picker, &target, &run.progress);
        let decisive = matches!(action, PickerAction::Enter { .. } | PickerAction::Fail(_));
        if decisive && !steady {
            entry.stage = MenuStage::InPicker(run);
            return true;
        }
        let sent = match &action {
            PickerAction::Wait => {
                run.progress = progress;
                entry.stage = MenuStage::InPicker(run);
                return true;
            }
            PickerAction::Fail(reason) => {
                entry.stage = MenuStage::Leaving(LeavingMenu::new("failed", Some(*reason)));
                return true;
            }
            PickerAction::Key(key) => self.send_menu_key(entry, key, &look.screen),
            PickerAction::Type(text) => self.send_menu_bytes(entry, text.as_bytes()),
            PickerAction::Enter { .. } => self.send_menu_key(entry, "Enter", &look.screen),
        };
        entry.stage = if !sent {
            MenuStage::Leaving(LeavingMenu::new("failed", Some(KEY_REFUSED)))
        } else if action == (PickerAction::Enter { last: true }) {
            closing(now)
        } else {
            MenuStage::InPicker(PickerRun {
                progress,
                deadline: now + ANSWER_TIMEOUT,
                next_action_at: now + KEY_PAUSE,
                sent_screen: id,
                seen_screen: String::new(),
            })
        };
        true
    }

    /// The choice was confirmed. Codex may still ask where it applies.
    pub(super) fn step_closing_picker(
        &mut self,
        entry: &mut PendingMenuSwitch,
        deadline: Instant,
        next_action_at: Instant,
    ) -> bool {
        let now = Instant::now();
        if now < next_action_at {
            return true;
        }
        let Some(look) = self.look_at_menu(entry) else {
            return true;
        };
        if !look.open {
            entry.stage = MenuStage::Confirming {
                deadline: now + CONFIRM_TIMEOUT,
            };
            self.notify_terminal_model_changed(
                &entry.workspace_id,
                &entry.tab_id,
                &entry.session_id,
            );
        } else if now >= deadline {
            entry.stage = MenuStage::Leaving(LeavingMenu {
                unchanged: false,
                ..LeavingMenu::new("failed", Some(STAYED_OPEN))
            });
        }
        true
    }

    pub(super) fn step_leaving_menu(
        &mut self,
        entry: &mut PendingMenuSwitch,
        mut leaving: LeavingMenu,
    ) -> bool {
        let now = Instant::now();
        if now < leaving.next_action_at {
            return true;
        }
        let Some(look) = self.look_at_menu(entry) else {
            return true;
        };
        // An Esc in the middle of a turn would stop the Agent.
        let rests = self
            .agent_presence
            .get(&entry.session_id)
            .is_none_or(|presence| presence.state == AgentPresenceState::Done);
        let first = leaving.escaped_screen.is_empty();
        let escape = rests
            && (look.open && leaving.escaped_screen != look.screen.screen_id
                || leaving.unseen && first && !look.open);
        if now >= leaving.deadline || !look.open && !escape && now >= leaving.settles_after {
            let reason = if look.open {
                Some(STAYED_OPEN)
            } else {
                leaving.reason
            };
            let status = if look.open { "failed" } else { leaving.status };
            self.settle_menu_result(
                entry.clone(),
                status,
                reason.map(str::to_owned),
                leaving.unchanged,
            );
            return false;
        }
        if escape && self.send_menu_key(entry, "Esc", &look.screen) {
            leaving.escaped_screen = look.screen.screen_id;
            leaving.next_action_at = now + KEY_PAUSE;
        }
        entry.stage = MenuStage::Leaving(leaving);
        true
    }
}

fn closing(now: Instant) -> MenuStage {
    MenuStage::ClosingPicker {
        deadline: now + CLOSE_TIMEOUT,
        next_action_at: now + KEY_PAUSE,
    }
}
