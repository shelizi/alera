//! Who is in charge of work between two computers, and what the user can change
//! about it. The Host that does the work decides; this only asks first.
use super::{rooms_view::NOT_STOPPED, *};
use alera_gpui_desktop::{
    management_bot_work::Assignment,
    management_remote_work::PeerOwner,
    management_rooms::{RoomMessage, RoomTarget},
};
use gpui_kit::component::{button::Button, WindowExt as _};
use std::rc::Rc;

const NOT_TAKEN_BACK: &str = "The work could not be taken back. Try again.";
const NOT_TAKEN_OVER: &str = "The work could not be taken over. Try again.";
const NOT_HANDED_BACK: &str = "The work could not be handed back. Try again.";
const NOT_ASKED: &str = "The lead could not be asked. Try again.";

type Then = Rc<dyn Fn(&mut NativeManagementPanel, &mut Context<NativeManagementPanel>)>;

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
    ) {
        let owner = cx.entity().downgrade();
        let (ok, cancel) = (self.t(ok), self.t("Cancel"));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, then) = (owner.clone(), then.clone());
            dialog
                .title(title.clone())
                .width(px(420.))
                .confirm()
                .ok_text(ok.clone())
                .cancel_text(cancel.clone())
                .description(div().text_sm().child(text.clone()))
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |panel, cx| then(panel, cx));
                    true
                })
        });
    }

    /// The question before an order to work someone over there is in charge of.
    fn ask_taken_over(
        &self,
        computer: &str,
        consequence: &str,
        ok: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: Then,
    ) {
        let values = [("computer", computer)];
        let text = format!(
            "{} {}",
            self.tf("This work was taken over on {computer}. Go on anyway?", &values),
            self.tf(consequence, &values),
        );
        let title = self.t("Taken Over On Another Computer");
        self.ask_peer(title, text, ok, window, cx, then);
    }

    /// The computer a further message to `target` has to be confirmed for.
    fn taken_over_by(&self, message_id: &str, target: Option<&RoomTarget>) -> Option<String> {
        let target = target.filter(|target| !target.bot)?;
        let item = self.rooms.page_with(message_id).workers.get(&target.id)?;
        let remote = item.remote.as_ref().filter(|remote| remote.taken_over)?;
        Some(remote.host_name.clone())
    }

    pub(super) fn send_from(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.rooms.target.clone();
        let Some(computer) = self.taken_over_by("", target.as_ref()) else {
            return self.send_room_message(cx);
        };
        let then: Then = Rc::new(|panel, cx| {
            panel.rooms.outgoing.confirm_next();
            panel.send_room_message(cx);
        });
        let consequence = "Its Agent gets your message. {computer} stays in charge.";
        self.ask_taken_over(&computer, consequence, "Send Anyway", window, cx, then);
    }

    /// Sends a message again that the Host does not have yet.
    pub(super) fn retry_from(
        &mut self,
        message: &RoomMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = message.id.clone();
        let Some(computer) = self.taken_over_by(&message.id, message.target.as_ref()) else {
            return self.retry_outgoing(&id, cx);
        };
        let then: Then = Rc::new(move |panel, cx| {
            panel.rooms.outgoing.confirm(&id);
            panel.retry_outgoing(&id, cx);
        });
        let consequence = "Its Agent gets your message. {computer} stays in charge.";
        self.ask_taken_over(&computer, consequence, "Send Anyway", window, cx, then);
    }

    pub(super) fn accept_from(
        &mut self,
        item: &Assignment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let taken = item.remote.as_ref().filter(|remote| remote.taken_over);
        let Some(computer) = taken.map(|remote| remote.host_name.clone()) else {
            return self.accept_in_room(item, cx);
        };
        let item = item.clone();
        let then: Then = Rc::new(move |panel, cx| panel.accept_in_room(&item, cx));
        let consequence = "The work is accepted and ends there.";
        self.ask_taken_over(&computer, consequence, "Accept Anyway", window, cx, then);
    }

    /// Work on another computer is asked about before it is stopped.
    pub(super) fn stop_work(
        &mut self,
        item: &Assignment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remote = item.remote.as_ref();
        let remote = remote.map(|remote| (remote.host_name.clone(), remote.taken_over));
        let mut payload = json!({"assignmentId":item.id});
        let Some((computer, taken)) = remote else {
            return self.change_room("stopAssignment", payload, NOT_STOPPED, |_, _, _| {}, cx);
        };
        if taken {
            payload["confirmed"] = json!(true);
        }
        let then: Then = Rc::new(move |panel, cx| {
            let payload = payload.clone();
            panel.change_room("stopAssignment", payload, NOT_STOPPED, |_, _, _| {}, cx);
        });
        let consequence = "The Agent working on it there is stopped.";
        if taken {
            return self.ask_taken_over(&computer, consequence, "Stop Anyway", window, cx, then);
        }
        let title = self.tf("Stop Work on {name}?", &[("name", &computer)]);
        let text = self.t(consequence);
        self.ask_peer(title, text, "Stop", window, cx, then);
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
            buttons.push(button("Take Back").on_click(cx.listener(
                move |panel, _, window, cx| {
                    let values = [("name", computer.as_str())];
                    let title = panel.tf("Take Back From {name}?", &values);
                    let text = panel.tf(
                        "{name} is no longer in charge. Whoever gave the work out is in charge again.",
                        &values,
                    );
                    let then = panel.order_work("takeBackRemoteWork", &id, NOT_TAKEN_BACK);
                    panel.ask_peer(title, text, "Take Back", window, cx, then);
                },
            )));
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
                    panel.ask_peer(title, text, "Take Over", window, cx, then);
                },
            )));
        }
        if control.can_hand_back {
            let then = self.order_work("handBackPeerWork", &id, NOT_HANDED_BACK);
            buttons.push(
                button("Hand Back")
                    .on_click(cx.listener(move |panel, _, _, cx| then(panel, cx))),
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
                    panel.ask_peer(title, text, "Ask to Join", window, cx, then);
                },
            )));
        }
        buttons
    }

    fn order_work(&self, method: &'static str, id: &str, failure: &'static str) -> Then {
        let payload = json!({"assignmentId":id});
        Rc::new(move |panel, cx| {
            panel.change_room(method, payload.clone(), failure, |_, _, _| {}, cx);
        })
    }
}
