//! Who is in charge of work between two computers, and what the user can change
//! about it. The Host that does the work decides; this only asks first.
use super::{rooms_view::NOT_STOPPED, *};
use alera_gpui_desktop::{
    management_bot_work::Assignment, management_remote_work::PeerOwner,
    management_rooms::RoomMessage, management_runtime_bridge::host_code,
};
use gpui_kit::component::{button::Button, WindowExt as _};
use std::rc::Rc;

const NOT_TAKEN_BACK: &str = "The work could not be taken back. Try again.";
const NOT_TAKEN_OVER: &str = "The work could not be taken over. Try again.";
const NOT_HANDED_BACK: &str = "The work could not be handed back. Try again.";
const NOT_ASKED: &str = "The lead could not be asked. Try again.";

/// A lead's message stays the lead's on the other computer, so a confirmation
/// would not help.
pub(super) const LEAD_WROTE_IT: &str = "The lead wrote this message, and someone on the other computer is in charge now. Write it again yourself.";

pub(super) type Then = Rc<dyn Fn(&mut NativeManagementPanel, &mut Context<NativeManagementPanel>)>;

/// The order the Host refused because someone over there is in charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PeerOrder {
    Send,
    Retry,
    Accept,
    Stop,
}

impl PeerOrder {
    /// What going on does, and what the button that agrees says.
    fn words(self) -> (&'static str, &'static str) {
        const GETS_IT: &str = "Its Agent gets your message. {computer} stays in charge.";
        match self {
            Self::Send => (GETS_IT, "Send Anyway"),
            Self::Retry => (GETS_IT, "Retry Anyway"),
            Self::Accept => ("The work is accepted and ends there.", "Accept Anyway"),
            Self::Stop => ("The Agent working on it there is stopped.", "Stop Anyway"),
        }
    }
}

/// Waits for the next frame, which has a window to ask in.
pub(super) struct PeerQuestion {
    computer: String,
    order: PeerOrder,
    /// Sends the order again, with the confirmation.
    then: Then,
    /// What goes on when the user does not agree.
    otherwise: Option<Then>,
}

/// The computer that has taken the work over, when that is why the Host
/// refused. Empty when its sentence does not name it.
pub(super) fn taken_over(error: &std::io::Error) -> Option<String> {
    if host_code(error) != Some("taken_over") {
        return None;
    }
    let named = host_reason(error).and_then(|said| {
        said.strip_prefix("This work was taken over on ")?
            .strip_suffix(". Confirm to go on anyway.")
    });
    Some(named.unwrap_or_default().to_owned())
}

/// A further message of work on another computer, not the one that asked for
/// the work, which has the ID of the work.
pub(super) fn is_further_remote(message: &RoomMessage) -> bool {
    message.project_id.starts_with("peer:")
        && message
            .target
            .as_ref()
            .is_some_and(|target| !target.bot && target.id != message.id)
}

fn ended(state: AssignmentState) -> bool {
    matches!(
        state,
        AssignmentState::Accepted
            | AssignmentState::Stopped
            | AssignmentState::Failed
            | AssignmentState::Lost
    )
}

/// The sentence and the computer it names. None for the work of one computer
/// and from an older Host.
fn owner_words(item: &Assignment) -> Option<(&'static str, &str)> {
    let accepted = item.state == AssignmentState::Accepted;
    if let Some(remote) = &item.remote {
        let words = if accepted {
            match remote.accepted_by? {
                PeerOwner::HostUser => "Accepted on {name}.",
                PeerOwner::HostLead => "Accepted by the lead on {name}.",
                PeerOwner::RemoteLead => "Accepted by the lead on this computer.",
                PeerOwner::RemoteUser => "Accepted from this computer.",
            }
        } else if ended(item.state) {
            return None;
        } else {
            match remote.owner? {
                PeerOwner::HostUser => "Taken over on {name} by its user.",
                PeerOwner::HostLead => "Taken over on {name} by its lead.",
                PeerOwner::RemoteLead => "The lead on this computer is in charge.",
                PeerOwner::RemoteUser => "You are in charge from this computer.",
            }
        };
        return Some((words, &remote.host_name));
    }
    let control = item.peer_control.as_ref()?;
    let words = if accepted {
        match control.accepted_by? {
            PeerOwner::HostUser => "Accepted on this computer.",
            PeerOwner::HostLead => "Accepted by the lead on this computer.",
            PeerOwner::RemoteUser => "Accepted on {name}.",
            PeerOwner::RemoteLead => "Accepted by the lead on {name}.",
        }
    } else if ended(item.state) {
        return None;
    } else {
        match control.owner {
            PeerOwner::HostUser => "You are in charge of this work.",
            PeerOwner::HostLead => "The lead on this computer is in charge.",
            PeerOwner::RemoteUser => "{name} is in charge.",
            PeerOwner::RemoteLead => "The lead on {name} is in charge.",
        }
    };
    Some((words, item.from.as_deref().unwrap_or_default()))
}

impl NativeManagementPanel {
    pub(super) fn peer_owner_note(&self, item: &Assignment) -> Option<String> {
        let (words, name) = owner_words(item)?;
        Some(self.tf(words, &[("name", name)]))
    }

    /// Calls `then` only when the user agrees.
    fn ask_peer(
        &self,
        title: String,
        text: String,
        ok: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: Then,
        otherwise: Option<Then>,
    ) {
        let owner = cx.entity().downgrade();
        let (ok, cancel) = (self.t(ok), self.t("Cancel"));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, then) = (owner.clone(), then.clone());
            let (cancelled, otherwise) = (owner.clone(), otherwise.clone());
            let confirm: std::rc::Rc<dyn Fn(&mut Window, &mut gpui::App)> =
                std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |panel, cx| then(panel, cx));
                });
            let refuse: std::rc::Rc<dyn Fn(&mut Window, &mut gpui::App)> =
                std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    if let Some(otherwise) = &otherwise {
                        let _ = cancelled.update(cx, |panel, cx| otherwise(panel, cx));
                    }
                });
            let escape = refuse.clone();
            dialog
                .title(title.clone())
                .width(px(420.))
                .description(div().text_sm().child(text.clone()))
                .footer(crate::native_delete_question::guarded_footer(
                    cancel.clone(),
                    ok.clone(),
                    false,
                    confirm,
                    Some(refuse),
                ))
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    escape(window, cx);
                    true
                })
        });
    }

    pub(super) fn ask_again(
        &mut self,
        computer: String,
        order: PeerOrder,
        then: Then,
        otherwise: Option<Then>,
        cx: &mut Context<Self>,
    ) {
        self.rooms.peer_questions.push_back(PeerQuestion {
            computer,
            order,
            then,
            otherwise,
        });
        cx.notify();
    }

    /// Dialogs stack, so the first refusal is opened last and answered first.
    pub(super) fn show_peer_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for question in self.rooms.peer_questions.drain(..).rev() {
            let owner = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                let _ = owner.update(cx, |panel, cx| {
                    let computer = match question.computer.is_empty() {
                        true => panel.t("the other computer"),
                        false => question.computer,
                    };
                    let values = [("computer", computer.as_str())];
                    let (consequence, ok) = question.order.words();
                    let text = format!(
                        "{} {}",
                        panel.tf(
                            "This work was taken over on {computer}. Go on anyway?",
                            &values
                        ),
                        panel.tf(consequence, &values),
                    );
                    let title = panel.t("Taken Over On Another Computer");
                    let (then, otherwise) = (question.then, question.otherwise);
                    panel.ask_peer(title, text, ok, window, cx, then, otherwise);
                });
            });
        }
    }

    /// Work on another computer is asked about before it is stopped.
    pub(super) fn stop_work(
        &mut self,
        item: &Assignment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let payload = json!({"assignmentId":item.id});
        let then: Then = Rc::new(move |panel, cx| {
            let payload = payload.clone();
            panel.change_room_in_turn("stopAssignment", payload, NOT_STOPPED, cx);
        });
        let Some(remote) = &item.remote else {
            return then(self, cx);
        };
        let title = self.tf("Stop Work on {name}?", &[("name", &remote.host_name)]);
        let text = self.t("The Agent working on it there is stopped.");
        self.ask_peer(title, text, "Stop", window, cx, then, None);
    }

    /// The buttons of the newest card of work between two computers. A Host
    /// that is older offers none of them.
    pub(super) fn peer_buttons(&self, item: &Assignment, cx: &mut Context<Self>) -> Vec<Button> {
        let enabled = !self.rooms.busy;
        let button = |label: &'static str| {
            let id = gpui::SharedString::from(format!("room-peer-{label}-{}", item.id));
            localized_action(self.locale, id, label, enabled).xsmall()
        };
        let mut buttons = Vec::new();
        let id = item.id.clone();
        if let Some(remote) = item.remote.as_ref().filter(|remote| remote.can_take_back) {
            let (id, computer) = (id.clone(), remote.host_name.clone());
            let taking = self.rooms.taking_back.contains(&item.id);
            let label = if taking {
                "Taking Back…"
            } else {
                "Take Back"
            };
            let free = enabled && !taking && !remote.checking;
            let id_of_button = gpui::SharedString::from(format!("room-peer-back-{}", item.id));
            let back = localized_action(self.locale, id_of_button, label, free).xsmall();
            buttons.push(back.on_click(cx.listener(move |panel, _, window, cx| {
                let values = [("name", computer.as_str())];
                let title = panel.tf("Take Back From {name}?", &values);
                let text = panel.tf(
                    "{name} is no longer in charge. Whoever gave the work out is in charge again.",
                    &values,
                );
                let then = panel.order_work("takeBackRemoteWork", &id, NOT_TAKEN_BACK);
                panel.ask_peer(title, text, "Take Back", window, cx, then, None);
            })));
        }
        let Some(control) = &item.peer_control else {
            return buttons;
        };
        let from = item.from.clone().unwrap_or_default();
        if control.can_take_over {
            let (id, from) = (id.clone(), from.clone());
            buttons.push(button("Take Over").on_click(cx.listener(
                move |panel, _, window, cx| {
                    let title = panel.t("Take Over This Work?");
                    let text = panel.tf(
                        "You take charge here. The lead on {name} can no longer give it orders until you hand it back.",
                        &[("name", &from)],
                    );
                    let then = panel.order_work("takeOverPeerWork", &id, NOT_TAKEN_OVER);
                    panel.ask_peer(title, text, "Take Over", window, cx, then, None);
                },
            )));
        }
        if control.can_hand_back {
            let then = self.order_work("handBackPeerWork", &id, NOT_HANDED_BACK);
            buttons.push(
                button("Hand Back").on_click(cx.listener(move |panel, _, _, cx| then(panel, cx))),
            );
        }
        let open = control.can_take_over || control.can_hand_back;
        if open && control.owner != PeerOwner::HostLead {
            buttons.push(button("Ask the Lead to Join").on_click(cx.listener(
                move |panel, _, window, cx| {
                    let title = panel.t("Ask the Lead to Join?");
                    let text = panel.tf(
                        "The lead on this computer checks this work until you accept it or hand it back. The lead on {name} only sees how it goes.",
                        &[("name", &from)],
                    );
                    let then = panel.order_work("askLeadForPeerWork", &id, NOT_ASKED);
                    panel.ask_peer(title, text, "Ask to Join", window, cx, then, None);
                },
            )));
        }
        buttons
    }

    fn order_work(&self, method: &'static str, id: &str, failure: &'static str) -> Then {
        let payload = json!({"assignmentId":id});
        Rc::new(move |panel, cx| {
            panel.change_room_in_turn(method, payload.clone(), failure, cx);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::{
        management_bot_work::AssignmentState, management_remote_work::RemoteWork,
        management_runtime_bridge::HostReason,
    };
    use serde_json::json;

    #[test]
    fn a_takeover_is_known_by_its_code_and_not_by_its_sentence() {
        let refused = |sentence: &str, code: Option<&str>| {
            std::io::Error::other(HostReason(sentence.to_owned(), code.map(str::to_owned)))
        };
        let named = "This work was taken over on Studio. Confirm to go on anyway.";
        let error = refused(named, Some("taken_over"));
        assert_eq!(taken_over(&error).as_deref(), Some("Studio"));
        let other = refused("Alera refused the request.", Some("taken_over"));
        assert_eq!(taken_over(&other).as_deref(), Some(""));
        assert_eq!(taken_over(&refused(named, None)), None);
        assert_eq!(taken_over(&std::io::Error::other("lost")), None);
    }

    #[test]
    fn an_older_host_says_nothing_of_who_is_in_charge() {
        let item = |remote: Value| Assignment {
            id: "job".into(),
            state: AssignmentState::Running,
            remote: RemoteWork::read(&remote),
            ..Default::default()
        };
        let older = item(json!({"runtimeId":"r","hostName":"Studio"}));
        assert!(owner_words(&older).is_none());
        let taken = item(json!({"runtimeId":"r","hostName":"Studio","owner":"hostUser"}));
        assert_eq!(
            owner_words(&taken),
            Some(("Taken over on {name} by its user.", "Studio"))
        );
    }
}
