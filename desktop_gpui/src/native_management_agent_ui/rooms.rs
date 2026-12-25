//! What the dock knows about the group chats, and what it asks the Host.
use super::{center_tabs::BotChatEvent, chat_completion::*, *};
use alera_gpui_desktop::{
    management_bot_tabs::room_tab,
    management_rooms::{changed_rows, read_rooms, Room, RoomDraft, RoomPage, RoomTarget},
};

const SHOWN_INTERVAL: Duration = Duration::from_millis(1200);
const LIST_INTERVAL: Duration = Duration::from_secs(4);
/// An older Host has no groups. It may be replaced while the dock is open.
const UNSUPPORTED_RETRY: Duration = Duration::from_secs(60);
const NOT_LOADED: &str = "The group could not be loaded. Try again.";
pub(super) const NOT_SENT: &str = "The message could not be sent. The recipient may be gone.";

pub(super) struct NativeRooms {
    pub list: Vec<Room>,
    /// The project of the room on screen, empty for all rooms, or none while a
    /// chat is shown.
    pub open: Option<String>,
    pub worktree: Option<String>,
    pub page: RoomPage,
    pub loaded: bool,
    pub drafts: HashMap<String, Entity<QuickOpenInput>>,
    pub target: Option<RoomTarget>,
    /// The answered message and how it begins.
    pub reply: Option<(String, String)>,
    pub error: Option<&'static str>,
    pub busy: bool,
    pub rows: gpui::ListState,
    pub(super) markdown: HashMap<String, Vec<MarkdownBlock>>,
    layout: Vec<u64>,
    pub choice: CompletionChoice,
    /// Writing starts as soon as the room is drawn.
    pub focus: bool,
    unsent: Option<RoomDraft>,
    /// Grows with every change, so an answer that started before is dropped.
    epoch: u64,
    polling: bool,
    looked: Option<Instant>,
    unsupported: Option<Instant>,
}

impl Default for NativeRooms {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            open: None,
            worktree: None,
            page: RoomPage::default(),
            loaded: false,
            drafts: HashMap::new(),
            target: None,
            reply: None,
            error: None,
            busy: false,
            rows: new_rows(),
            markdown: HashMap::new(),
            layout: Vec::new(),
            choice: CompletionChoice::default(),
            focus: false,
            unsent: None,
            epoch: 0,
            polling: false,
            looked: None,
            unsupported: None,
        }
    }
}

fn new_rows() -> gpui::ListState {
    let rows = gpui::ListState::new(0, gpui::ListAlignment::Bottom, px(96.));
    rows.set_follow_mode(gpui::FollowMode::Tail);
    rows
}

struct RoomLook {
    rooms: Vec<Room>,
    page: Option<std::io::Result<RoomPage>>,
}

fn read_page(
    relay: &ManagementRelay,
    room: &str,
    worktree: Option<&str>,
    before: Option<i64>,
) -> std::io::Result<RoomPage> {
    let mut payload = json!({});
    if !room.is_empty() {
        payload["projectId"] = json!(room);
    }
    if let Some(worktree) = worktree {
        payload["workspaceId"] = json!(worktree);
    }
    if let Some(before) = before {
        payload["beforeSequence"] = json!(before);
    }
    RoomPage::read(&relay.request("roomMessages", payload)?)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not a room page"))
}

impl NativeManagementPanel {
    pub(super) fn in_room(&self) -> bool {
        self.rooms.open.is_some()
    }

    pub(super) fn is_lobby(&self) -> bool {
        self.rooms.open.as_deref() == Some("")
    }

    pub(super) fn room(&self) -> Option<&Room> {
        let open = self.rooms.open.as_deref()?;
        self.rooms.list.iter().find(|room| room.project_id == open)
    }

    pub(super) fn room_draft(&self) -> Option<&Entity<QuickOpenInput>> {
        self.rooms.drafts.get(self.rooms.open.as_ref()?)
    }

    /// None goes back to the chat.
    pub(super) fn open_room(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.mode = Mode::Chat;
        cx.notify();
        if self.rooms.open == id {
            return;
        }
        if let Some(id) = id.as_ref().filter(|id| !id.is_empty()) {
            if !self.rooms.drafts.contains_key(id) {
                let hint = self.t("Write a message, @ to choose who gets it");
                let draft = cx.new(QuickOpenInput::management_composer);
                draft.update(cx, |input, cx| input.set_placeholder(hint, cx));
                cx.observe(&draft, |_, _, cx| cx.notify()).detach();
                self.rooms.drafts.insert(id.clone(), draft);
            }
        }
        self.rooms.open = id;
        self.rooms.worktree = None;
        self.rooms.target = None;
        self.rooms.reply = None;
        self.rooms.error = None;
        self.restart_room(cx);
    }

    /// A page that shows only this room goes with it.
    pub(super) fn leave_room(&mut self, cx: &mut Context<Self>) {
        match self.rooms.open.as_deref().filter(|_| self.center) {
            Some(room) => cx.emit(BotChatEvent::Closed(vec![room_tab(room)])),
            None => self.open_room(None, cx),
        }
    }

    pub(super) fn room_name(&self, project: &str) -> Option<String> {
        let room = self
            .rooms
            .list
            .iter()
            .find(|room| room.project_id == project)?;
        Some(room.name.clone())
    }

    /// Hands the room over to the main work area.
    pub(super) fn show_room_as_page(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.rooms.open.as_deref().map(room_tab) else {
            return;
        };
        self.open_room(None, cx);
        self.open = false;
        cx.emit(BotChatEvent::Open { chat, focus: true });
    }

    pub(super) fn focus_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.rooms.focus) {
            return;
        }
        if let Some(draft) = self.room_draft() {
            let focus = draft.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    pub(super) fn filter_room(&mut self, worktree: Option<String>, cx: &mut Context<Self>) {
        if self.rooms.worktree != worktree {
            self.rooms.worktree = worktree;
            self.restart_room(cx);
        }
    }

    fn restart_room(&mut self, cx: &mut Context<Self>) {
        let rooms = &mut self.rooms;
        rooms.epoch = rooms.epoch.wrapping_add(1);
        rooms.page = RoomPage::default();
        rooms.loaded = false;
        rooms.rows = new_rows();
        rooms.layout.clear();
        rooms.markdown.clear();
        rooms.looked = None;
        cx.notify();
        self.refresh_rooms(cx);
    }

    /// Runs with the tick of the dock and asks only for what is on screen.
    pub(super) fn refresh_rooms(&mut self, cx: &mut Context<Self>) {
        let listed = self.expanded || self.mode == Mode::Sessions;
        let shown = self.in_room() && self.mode == Mode::Chat;
        let interval = if shown { SHOWN_INTERVAL } else { LIST_INTERVAL };
        let recent = |at: Option<Instant>, time| at.is_some_and(|at| at.elapsed() < time);
        if self.center && !shown
            || !self.open
            || self.mode == Mode::Bots
            || !(listed || shown)
            || self.rooms.polling
            || recent(self.rooms.looked, interval)
            || recent(self.rooms.unsupported, UNSUPPORTED_RETRY)
        {
            return;
        }
        self.rooms.polling = true;
        self.rooms.looked = Some(Instant::now());
        let relay = self.relay.clone();
        let epoch = self.rooms.epoch;
        let open = shown.then(|| self.rooms.open.clone()).flatten();
        let worktree = self.rooms.worktree.clone();
        cx.spawn(async move |owner, cx| {
            let look = cx
                .background_spawn(async move {
                    let rooms =
                        read_rooms(&relay.request("rooms", json!({}))?).ok_or_else(|| {
                            std::io::Error::new(std::io::ErrorKind::InvalidData, "not rooms")
                        })?;
                    let page = open.map(|room| read_page(&relay, &room, worktree.as_deref(), None));
                    Ok::<_, std::io::Error>(RoomLook { rooms, page })
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.polling = false;
                if panel.rooms.epoch == epoch {
                    panel.take_rooms(look, cx);
                } else {
                    panel.rooms.looked = None;
                }
            });
        })
        .detach();
    }

    fn take_rooms(&mut self, look: std::io::Result<RoomLook>, cx: &mut Context<Self>) {
        let look = match look {
            Ok(look) => look,
            Err(error) => {
                if error.to_string().contains("Unknown management") {
                    self.rooms.unsupported = Some(Instant::now());
                    self.rooms.list.clear();
                    self.rooms.open = None;
                    cx.notify();
                } else if !self.rooms.loaded && self.in_room() {
                    self.rooms.error = Some(NOT_LOADED);
                    cx.notify();
                }
                return;
            }
        };
        self.rooms.unsupported = None;
        let mut changed = self.rooms.list != look.rooms;
        self.rooms.list = look.rooms;
        match look.page {
            Some(Ok(page)) => {
                let mut next = self.rooms.page.clone();
                next.renew(page);
                changed |= !self.rooms.loaded || next != self.rooms.page;
                self.rooms.loaded = true;
                if self.rooms.error == Some(NOT_LOADED) {
                    self.rooms.error = None;
                }
                self.show_page(next);
            }
            Some(Err(_)) if !self.rooms.loaded => {
                self.rooms.error = Some(NOT_LOADED);
                changed = true;
            }
            _ => {}
        }
        // The project of the room may be gone.
        if self.in_room() && !self.is_lobby() && self.room().is_none() {
            return self.leave_room(cx);
        }
        self.mark_room_read(cx);
        self.load_older(cx);
        if changed {
            cx.notify();
        }
    }

    pub(super) fn show_page(&mut self, page: RoomPage) {
        let layout = page
            .messages
            .iter()
            .map(|message| {
                let worker = message.assignment_id.as_ref();
                history_hash(&(
                    message,
                    worker.and_then(|id| page.workers.get(id)),
                    worker.is_some_and(|id| page.reachable.contains(id)),
                    page.is_newest_of_worker(message),
                ))
            })
            .collect::<Vec<_>>();
        let (gone, new) = changed_rows(&self.rooms.layout, &layout);
        if !gone.is_empty() || new > 0 {
            self.rooms.rows.splice(gone, new);
        }
        let known = &mut self.rooms.markdown;
        known.retain(|id, _| page.message(id).is_some());
        for message in &page.messages {
            // Stored text never changes.
            if message.target.is_none() && !known.contains_key(&message.id) {
                known.insert(
                    message.id.clone(),
                    management_markdown::parse(&message.text),
                );
            }
        }
        self.rooms.layout = layout;
        self.rooms.page = page;
    }

    fn load_older(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.rooms.page.messages.first().map(|m| m.sequence) else {
            return;
        };
        let near_top = self.rooms.rows.logical_scroll_top().item_ix < 5
            && !self.rooms.rows.is_following_tail();
        if !self.rooms.page.has_more || !near_top || self.rooms.polling {
            return;
        }
        self.rooms.polling = true;
        let relay = self.relay.clone();
        let epoch = self.rooms.epoch;
        let room = self.rooms.open.clone().unwrap_or_default();
        let worktree = self.rooms.worktree.clone();
        cx.spawn(async move |owner, cx| {
            let page = cx
                .background_spawn(async move {
                    read_page(&relay, &room, worktree.as_deref(), Some(first))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.polling = false;
                if let (Ok(page), true) = (page, panel.rooms.epoch == epoch) {
                    let mut next = panel.rooms.page.clone();
                    next.add_older(page);
                    panel.show_page(next);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Only a person at the newest message has seen everything.
    fn mark_room_read(&mut self, cx: &mut Context<Self>) {
        let last = self.rooms.page.messages.last().map(|m| m.sequence);
        let open = self.rooms.open.as_deref();
        let room = self
            .rooms
            .list
            .iter_mut()
            .find(|room| Some(room.project_id.as_str()) == open);
        let (Some(last), Some(room)) = (last, room) else {
            return;
        };
        if room.unread == 0
            || last <= room.read_sequence
            || self.rooms.worktree.is_some()
            || !self.rooms.rows.is_following_tail()
        {
            return;
        }
        room.unread = 0;
        room.read_sequence = last;
        let payload = json!({"projectId":room.project_id,"sequence":last});
        let relay = self.relay.clone();
        cx.background_spawn(async move {
            // Asked again with the next look when it fails.
            let _ = relay.request("markRoomRead", payload);
        })
        .detach();
    }

    pub(super) fn change_room(
        &mut self,
        method: &'static str,
        payload: Value,
        failure: &'static str,
        complete: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.rooms.busy {
            return;
        }
        self.rooms.busy = true;
        self.rooms.error = None;
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let done = cx
                .background_spawn(async move { relay.request(method, payload).is_ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.busy = false;
                panel.rooms.error = (!done).then_some(failure);
                panel.rooms.epoch = panel.rooms.epoch.wrapping_add(1);
                panel.rooms.looked = None;
                complete(panel, done, cx);
                cx.notify();
                panel.refresh_rooms(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn send_room_message(&mut self, cx: &mut Context<Self>) {
        let (Some(room), Some(draft)) = (self.rooms.open.clone(), self.room_draft().cloned())
        else {
            return;
        };
        let text = draft.read(cx).query().trim().to_owned();
        if text.is_empty() || self.rooms.busy || draft.read(cx).composing() {
            return;
        }
        let message = RoomDraft {
            id: uuid::Uuid::new_v4().to_string(),
            project_id: room.clone(),
            workspace_id: self.rooms.worktree.clone(),
            text,
            reply_to: self.rooms.reply.as_ref().map(|(id, _)| id.clone()),
            target: self.rooms.target.clone(),
        }
        .repeats(self.rooms.unsent.as_ref());
        let request = message.request();
        self.rooms.unsent = Some(message.clone());
        self.change_room(
            "postRoomMessage",
            request,
            NOT_SENT,
            move |panel, sent, cx| {
                if !sent {
                    return;
                }
                panel.rooms.unsent = None;
                // What was written while it was sent stays.
                if draft.read(cx).query().trim() == message.text {
                    draft.update(cx, |input, cx| input.set_query("", cx));
                }
                if panel.rooms.open.as_ref() == Some(&room) {
                    panel.rooms.target = None;
                    panel.rooms.reply = None;
                    panel.rooms.rows.set_follow_mode(gpui::FollowMode::Tail);
                }
            },
            cx,
        );
    }

    /// ID and name of the Bots, which the dock follows anyway.
    pub(super) fn room_bots(&self) -> impl Iterator<Item = (&str, &str)> {
        let active = self.bots.profiles.iter().filter(|bot| !bot.archived);
        active.map(|bot| (bot.id.as_str(), bot.name.as_str()))
    }

    /// Everyone who can be written to in this room, with what tells them apart.
    fn room_targets(&self) -> Vec<(RoomTarget, String)> {
        let page = &self.rooms.page;
        let bots = self.room_bots().map(|(id, name)| {
            let target = RoomTarget {
                bot: true,
                id: id.to_owned(),
                name: name.to_owned(),
            };
            (target, "Bot".to_owned())
        });
        let workers = page.reachable.iter().filter_map(|id| {
            let worker = page.workers.get(id)?;
            let target = RoomTarget {
                bot: false,
                id: id.clone(),
                name: worker.profile_name.clone(),
            };
            let detail = format!("{} · {}", worker.title, worker.workspace_name);
            Some((target, detail))
        });
        bots.chain(workers).collect()
    }

    /// What fits after the `@` before the caret.
    pub(super) fn room_completion(
        &self,
        cx: &gpui::App,
    ) -> Option<(String, Vec<(RoomTarget, String)>, usize)> {
        let input = self.room_draft()?.read(cx);
        let Trigger::File(name) = trigger(input.query(), input.caret(cx)?)? else {
            return None;
        };
        let wanted = name.to_lowercase();
        let items = self
            .room_targets()
            .into_iter()
            .filter(|(target, detail)| {
                target.name.to_lowercase().contains(&wanted)
                    || detail.to_lowercase().contains(&wanted)
            })
            .collect::<Vec<_>>();
        let query = format!("@{name}");
        let choice = &self.rooms.choice;
        let same = choice.query == query;
        if items.is_empty() || same && choice.dismissed {
            return None;
        }
        let selected = if same { choice.index } else { 0 };
        let last = items.len() - 1;
        Some((query, items, selected.min(last)))
    }

    /// Whether the key belonged to the list.
    pub(super) fn step_room_completion(
        &mut self,
        step: Option<bool>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((query, items, selected)) = self.room_completion(cx) else {
            return false;
        };
        let count = items.len();
        self.rooms.choice = CompletionChoice {
            query,
            index: match step {
                Some(true) => (selected + 1) % count,
                Some(false) => (selected + count - 1) % count,
                None => 0,
            },
            dismissed: step.is_none(),
        };
        cx.notify();
        true
    }

    pub(super) fn accept_room_completion(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((query, items, selected)) = self.room_completion(cx) else {
            return false;
        };
        if let (Some((target, _)), Some(draft)) = (
            items.into_iter().nth(index.unwrap_or(selected)),
            self.room_draft().cloned(),
        ) {
            // The recipient is shown beside the text, not inside it.
            draft.update(cx, |input, cx| {
                input.replace_before_caret(query.len(), "", window, cx)
            });
            self.rooms.target = Some(target);
            self.rooms.reply = None;
        }
        cx.notify();
        true
    }
}
