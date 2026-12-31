//! What the user sent in the group chat and the Host has not confirmed yet. It
//! shows at once, so nothing has to wait for the Host.
use super::{
    rooms::NOT_SENT,
    rooms_peer::{self, PeerOrder, Then},
    *,
};
use alera_gpui_desktop::{
    management_room_agents::{read_room_agents, RoomAgent},
    management_rooms::{RoomDraft, RoomMessage, RoomPage},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
};

const NOT_IN_CHARGE: &str = "Not sent. Someone on the other computer is in charge of this work.";
const NOT_JOINED: &str = "The Agent could not be added. It may be closed.";
const NOT_STARTED: &str = "The Agent could not start. The worktree may be in use.";
const NOT_STARTED_SO: &str = "The Agent could not start. The worktree may be in use, or the Agent does not take this model or thinking level.";
/// More are not waiting at the same time.
const MAX_HELD: usize = 20;

/// The ID that messages to the Agent need.
fn joined(relay: &ManagementRelay, agent: &RoomAgent) -> Option<String> {
    let answer = relay
        .request("followRoomAgent", agent.follow_request())
        .ok()?;
    let agents = read_room_agents(&answer)?.into_iter();
    let mut agents = agents.filter(|one| one.tab_id == agent.tab_id);
    agents.next()?.assignment_id
}

struct Outgoing {
    draft: RoomDraft,
    sent_at: String,
    problem: Option<String>,
}

#[derive(Default)]
struct Line {
    waiting: VecDeque<RoomDraft>,
    moving: bool,
    /// Its first message waits for the user to answer a question.
    paused: bool,
}

impl Line {
    /// The message the line waits for goes first again and lets it move on.
    fn add(&mut self, draft: RoomDraft, again: bool) {
        if again && self.paused {
            self.paused = false;
            self.waiting.push_front(draft);
        } else {
            self.waiting.push_back(draft);
        }
    }

    fn next(&mut self) -> Option<RoomDraft> {
        if self.paused {
            None
        } else {
            self.waiting.pop_front()
        }
    }
}

#[derive(Default)]
pub(super) struct RoomOutgoing {
    messages: Vec<Outgoing>,
    /// What those were made of that wait at the Host and can be undone.
    held: VecDeque<RoomDraft>,
    /// The last tasks sent to another computer, which it may still refuse.
    elsewhere: VecDeque<RoomDraft>,
    /// Never to be shown again.
    undone: HashSet<String>,
    /// Not part of the panel, so what waits is still sent when that closes.
    line: Rc<RefCell<Line>>,
    /// Further messages of work on another computer, in a line of each work.
    works: HashMap<String, Rc<RefCell<Line>>>,
    /// Messages the user sends although the other computer took the work over.
    confirmed: Rc<RefCell<HashSet<String>>>,
}

impl RoomOutgoing {
    /// Puts them below what the Host has stored.
    pub fn show_in(&mut self, page: &mut RoomPage, project: &str, worktree: Option<&str>) {
        page.messages
            .retain(|message| message.confirmed() && !self.undone.contains(&message.id));
        self.messages
            .retain(|sent| page.message(&sent.draft.id).is_none());
        let shown = self.messages.iter().filter(|sent| {
            let place = sent
                .draft
                .remote
                .as_ref()
                .map(|remote| remote.workspace_id.as_str())
                .or(sent.draft.workspace_id.as_deref())
                .or(sent.draft.start_in.as_deref());
            (project.is_empty() || sent.draft.project_id == project)
                && (worktree.is_none() || place == worktree)
        });
        let shown = shown.map(|sent| sent.draft.message(&sent.sent_at, sent.problem.as_deref()));
        page.messages.extend(shown);
    }
}

impl RoomOutgoing {
    pub fn confirm(&mut self, id: &str) {
        self.confirmed.borrow_mut().insert(id.to_owned());
    }

    /// What the message was made of, when it asked another computer for a new
    /// Agent and was written here.
    pub fn remote_task(&self, id: &str) -> Option<&RoomDraft> {
        let unsent = self.messages.iter().map(|sent| &sent.draft);
        let mut all = unsent.chain(&self.elsewhere);
        all.find(|draft| draft.id == id && draft.remote.is_some())
    }

    /// Hides it, and gives back what it was made of if it was written here.
    pub fn undone(&mut self, id: &str) -> Option<RoomDraft> {
        self.undone.insert(id.to_owned());
        let at = self.held.iter().position(|draft| draft.id == id)?;
        self.held.remove(at)
    }
}

impl NativeManagementPanel {
    pub(super) fn send_outgoing(&mut self, draft: RoomDraft, cx: &mut Context<Self>) {
        self.rooms.outgoing.messages.push(Outgoing {
            draft: draft.clone(),
            sent_at: chrono::Utc::now().to_rfc3339(),
            problem: None,
        });
        self.deliver_outgoing(draft, false, cx);
    }

    /// The same message again, so the Host stores it once.
    pub(super) fn retry_outgoing(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut sent = self.rooms.outgoing.messages.iter_mut();
        let Some(sent) = sent.find(|sent| sent.draft.id == id && sent.problem.is_some()) else {
            return;
        };
        let draft = sent.draft.clone();
        if let Some(problem) = self.left_out_of_draft(&draft) {
            let sent = self.rooms.outgoing.messages.iter_mut();
            for sent in sent.filter(|sent| sent.draft.id == id) {
                sent.problem = Some(problem.to_owned());
            }
            return self.show_outgoing(cx);
        }
        let sent = self.rooms.outgoing.messages.iter_mut();
        for sent in sent.filter(|sent| sent.draft.id == id) {
            sent.problem = None;
        }
        self.deliver_outgoing(draft, true, cx);
    }

    pub(super) fn discard_outgoing(&mut self, id: &str, cx: &mut Context<Self>) {
        self.rooms
            .outgoing
            .messages
            .retain(|sent| sent.draft.id != id);
        self.show_outgoing(cx);
    }

    fn show_outgoing(&mut self, cx: &mut Context<Self>) {
        let page = self.rooms.page.clone();
        self.show_page(page);
        cx.notify();
    }

    /// One after the other, so the Host stores them in this order. A start
    /// takes long and holds up nothing.
    fn deliver_outgoing(&mut self, draft: RoomDraft, again: bool, cx: &mut Context<Self>) {
        self.rooms.error = None;
        self.show_outgoing(cx);
        let work = draft.target.as_ref().filter(|target| !target.bot);
        let work = work.filter(|_| draft.project_id.starts_with("peer:"));
        let line = if draft.start_in.is_some() || draft.remote.is_some() {
            Rc::default()
        } else if let Some(work) = work {
            let works = &mut self.rooms.outgoing.works;
            works.entry(work.id.clone()).or_default().clone()
        } else {
            self.rooms.outgoing.line.clone()
        };
        line.borrow_mut().add(draft, again);
        self.run_line(line, cx);
    }

    fn run_line(&mut self, line: Rc<RefCell<Line>>, cx: &mut Context<Self>) {
        {
            let mut line = line.borrow_mut();
            if line.paused || std::mem::replace(&mut line.moving, true) {
                return;
            }
        }
        let relay = self.relay.clone();
        let confirmed = self.rooms.outgoing.confirmed.clone();
        cx.spawn(async move |owner, cx| loop {
            let next = line.borrow_mut().next();
            let Some(draft) = next else {
                line.borrow_mut().moving = false;
                return;
            };
            let (relay, mut telling) = (relay.clone(), draft.clone());
            // Only after the user agreed. An older Host refuses the field.
            let confirmed = confirmed.borrow().contains(&draft.id);
            let answer = cx
                .background_spawn(async move {
                    // Adding it again changes nothing, so a retry may do both.
                    if let Some(agent) = telling.join.take() {
                        let id = joined(&relay, &agent).ok_or((NOT_JOINED.to_owned(), None))?;
                        if let Some(target) = &mut telling.target {
                            target.id = id;
                        }
                    }
                    let failed = match telling.start_in {
                        None => NOT_SENT,
                        Some(_) if telling.choice == Default::default() => NOT_STARTED,
                        Some(_) => NOT_STARTED_SO,
                    };
                    let remote =
                        telling.remote.is_some() || telling.project_id.starts_with("peer:");
                    let mut request = telling.request();
                    if confirmed {
                        request["confirmed"] = json!(true);
                    }
                    let sent = relay.request(telling.method(), request);
                    sent.map_err(|error| {
                        if let Some(computer) = rooms_peer::taken_over(&error) {
                            return (NOT_IN_CHARGE.to_owned(), Some(computer));
                        }
                        let problem = if remote {
                            alera_gpui_desktop::management_runtime_bridge::host_reason(&error)
                                .map(str::to_owned)
                                .unwrap_or_else(|| failed.to_owned())
                        } else {
                            failed.to_owned()
                        };
                        (problem, None)
                    })
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.outgoing_answered(&draft, answer, &line, cx)
            });
        })
        .detach();
    }

    fn resume_line(&mut self, line: &Rc<RefCell<Line>>, cx: &mut Context<Self>) {
        line.borrow_mut().paused = false;
        self.run_line(line.clone(), cx);
    }

    fn outgoing_answered(
        &mut self,
        draft: &RoomDraft,
        answer: Result<Value, (String, Option<String>)>,
        line: &Rc<RefCell<Line>>,
        cx: &mut Context<Self>,
    ) {
        let rooms = &mut self.rooms;
        let answer = match answer {
            Ok(answer) => answer,
            Err((problem, taken)) => {
                let sent = rooms.outgoing.messages.iter_mut();
                for sent in sent.filter(|sent| sent.draft.id == draft.id) {
                    sent.problem = Some(problem.clone());
                }
                // Not asked twice, should the confirmation not have helped.
                let asked = rooms.outgoing.confirmed.borrow().contains(&draft.id);
                if let Some(computer) = taken.filter(|_| !asked) {
                    // Later messages of this work wait, so they keep their order.
                    line.borrow_mut().paused = true;
                    let (id, held) = (draft.id.clone(), line.clone());
                    let then: Then = Rc::new(move |panel, cx| {
                        panel.rooms.outgoing.confirm(&id);
                        panel.retry_outgoing(&id, cx);
                        panel.resume_line(&held, cx);
                    });
                    let held = line.clone();
                    let otherwise: Then = Rc::new(move |panel, cx| panel.resume_line(&held, cx));
                    self.ask_again(computer, PeerOrder::Send, then, Some(otherwise), cx);
                }
                return self.show_outgoing(cx);
            }
        };
        let stored = RoomMessage::read(&answer["message"]);
        let mut page = rooms.page.clone();
        if let Some(stored) = stored {
            rooms
                .outgoing
                .messages
                .retain(|sent| sent.draft.id != draft.id);
            if stored.held {
                rooms.outgoing.held.truncate(MAX_HELD - 1);
                rooms.outgoing.held.push_front(draft.clone());
            }
            if draft.remote.is_some() {
                rooms.outgoing.elsewhere.truncate(MAX_HELD - 1);
                rooms.outgoing.elsewhere.push_front(draft.clone());
            }
            let open = rooms.open.as_deref().unwrap_or_default();
            let place = answer["message"]["workspaceId"].as_str();
            if rooms.loaded
                && (rooms.worktree.is_none() || rooms.worktree.as_deref() == place)
                && (open.is_empty() || stored.project_id == open)
            {
                page.add_stored(stored);
            }
        }
        self.show_page(page);
        self.look_again(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_asks_holds_the_later_messages_in_order() {
        let draft = |id: &str| RoomDraft {
            id: id.into(),
            project_id: "peer:studio:app".into(),
            workspace_id: None,
            text: id.into(),
            reply_to: None,
            target: None,
            also_to: Vec::new(),
            start_in: None,
            remote: None,
            choice: Default::default(),
            join: None,
            attachments: Vec::new(),
            undo: false,
        };
        let id = |line: &mut Line| line.next().map(|draft| draft.id);
        let mut line = Line::default();
        line.add(draft("first"), false);
        assert_eq!(id(&mut line).as_deref(), Some("first"));
        line.paused = true;
        line.add(draft("second"), false);
        assert_eq!(id(&mut line), None);
        line.add(draft("first"), true);
        assert_eq!(id(&mut line).as_deref(), Some("first"));
        assert_eq!(id(&mut line).as_deref(), Some("second"));
    }
}
