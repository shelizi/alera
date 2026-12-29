//! Where reading goes on in the group chat. While nobody can see it, nothing
//! scrolls and nothing counts as read.
use super::{chat_list::{at_end, show_below}, rooms_board::RoomPanel, *};
use alera_gpui_desktop::management_rooms::{RoomAuthor, RoomMessage};

const MAX_PAGES: u8 = 10;
/// How much of what is new shows below the last message that was seen: the
/// line that tells about it.
pub(super) const NEWS_IN_VIEW: f32 = 36.;

pub(super) struct RoomReading {
    /// The place to read on from is not on screen yet.
    pub arriving: bool,
    /// Nothing is shown before that, as after opening.
    blank: bool,
    /// The messages were not read since it came back into view.
    pub stale: bool,
    in_sight: bool,
    pages: u8,
    /// Only the messages up to the last seen one are listed, until they were
    /// drawn at the lower edge. Counts the frames until then.
    drawing: Option<u8>,
    /// Where someone read further up, by what was shown.
    pub(super) places: HashMap<(String, Option<String>), (String, gpui::Pixels)>,
    /// The first message nobody had seen when it was opened.
    pub unread_from: Option<String>,
    /// What was shown up to here, by project, until the Host confirms it.
    seen: HashMap<String, i64>,
}

impl Default for RoomReading {
    fn default() -> Self {
        Self {
            arriving: true,
            blank: true,
            stale: true,
            in_sight: false,
            pages: 0,
            drawing: None,
            places: HashMap::new(),
            unread_from: None,
            seen: HashMap::new(),
        }
    }
}

impl RoomReading {
    /// Other messages are about to be shown.
    pub fn restart(&mut self) {
        self.arriving = true;
        self.blank = true;
        self.stale = true;
        self.pages = 0;
        self.drawing = None;
        self.unread_from = None;
    }

    /// What was shown before is on screen again, and not yet up to date.
    pub fn go_on(&mut self, ended: bool) {
        self.restart();
        self.arriving = ended;
        self.blank = false;
    }

    /// Whether older messages are needed to find the place.
    pub fn reaches(&self) -> bool {
        self.arriving && self.pages > 0
    }

    pub fn arrive(&mut self) {
        self.arriving = false;
        self.blank = false;
        self.pages = 0;
        self.drawing = None;
    }

    pub fn seen(&self, project: &str) -> i64 {
        self.seen.get(project).copied().unwrap_or_default()
    }
}

impl NativeManagementPanel {
    /// A window of its own is closed instead of hidden.
    pub(super) fn room_window_visible(&self) -> bool {
        self.floating || crate::native_tray::main_window_visible()
    }

    fn room_in_sight(&self) -> bool {
        self.open
            && self.mode == Mode::Chat
            && self.in_room()
            && self.room_window_visible()
            && !self.room_covered()
    }

    /// The settings of the lead or a conversation cover the messages.
    fn room_covered(&self) -> bool {
        self.rooms.lead_form.is_some()
            || self.rooms.checks.is_some()
            || self.rooms.relations.is_some()
            || self.beside.is_some()
            || self.room_panel() != RoomPanel::Messages
    }

    /// Notices when the messages come into view or go out of it.
    pub(super) fn watch_room(&mut self) {
        let sight = self.room_in_sight();
        if sight == self.rooms.reading.in_sight {
            return;
        }
        self.rooms.reading.in_sight = sight;
        if sight {
            if !self.rooms.reading.arriving {
                self.rooms.reading.unread_from = self.unread_line_at();
                self.redraw_room_rows();
            }
            if self.rooms.reading.stale {
                self.rooms.looked = None;
            }
            return;
        }
        // Whoever read further up stays there by themselves.
        if self.rooms.rows.is_following_tail() {
            self.rooms.reading.arriving = true;
            self.rooms.reader.rest(&self.rooms.rows);
        }
        self.rooms.reading.stale |= !self.open || !self.room_window_visible();
    }

    pub(super) fn remember_room_place(&mut self) {
        let Some(open) = self.rooms.open.clone() else {
            return;
        };
        if self.rooms.reading.arriving {
            return;
        }
        let key = (open, self.rooms.worktree.clone());
        let top = self.rooms.rows.logical_scroll_top();
        // A hidden one has no height, so the next one is at the same place.
        let mut rows = self.rooms.page.messages.iter().skip(top.item_ix);
        let row = rows.find(|message| !self.rooms.accepted.contains_key(&message.id));
        let place = row.filter(|message| message.confirmed() && !at_end(&self.rooms.rows));
        match place.map(|message| (message.id.clone(), top.offset_in_item)) {
            Some(place) => self.rooms.reading.places.insert(key, place),
            None => self.rooms.reading.places.remove(&key),
        };
    }

    /// What was read in one project alone is not new in the whole either.
    fn room_read_of(&self, project: &str) -> i64 {
        let state = self.rooms.state.as_ref().map_or(0, |state| state.read_sequence);
        let mut list = self.rooms.list.iter();
        let room = list.find(|room| room.project_id == project);
        let room = room.map_or(0, |room| room.read_sequence);
        let reading = &self.rooms.reading;
        state.max(room).max(reading.seen("")).max(reading.seen(project))
    }

    fn is_unread(&self, message: &RoomMessage) -> bool {
        message.confirmed()
            && message.author != RoomAuthor::User
            && message.sequence > self.room_read_of(&message.project_id)
    }

    fn unread_shown(&self) -> u64 {
        match self.room() {
            Some(room) => room.unread,
            None if self.shows_all_projects() => self.room_unread(),
            None => 0,
        }
    }

    /// The oldest loaded message that nobody has seen, and its row.
    pub(super) fn first_unread(&self) -> Option<(usize, String)> {
        if self.unread_shown() == 0 {
            return None;
        }
        let mut messages = self.rooms.page.messages.iter().enumerate();
        let (at, message) = messages.find(|(_, message)| self.is_unread(message))?;
        Some((at, message.id.clone()))
    }

    /// The message below the line about what is new. A hidden one has no place
    /// for it.
    pub(super) fn unread_line_at(&self) -> Option<String> {
        let (at, id) = self.first_unread()?;
        if !self.rooms.accepted.contains_key(&id) {
            return Some(id);
        }
        self.rooms.page.messages.get(at + 1).map(|message| message.id.clone())
    }

    /// Goes on where reading stopped: further up, or at the last message that
    /// was seen, with the new ones below it.
    /// True when what is shown changed.
    pub(super) fn find_room_place(&mut self, cx: &mut Context<Self>) -> bool {
        let reading = &self.rooms.reading;
        if !reading.arriving || reading.stale || !self.rooms.loaded || !self.room_in_sight() {
            return false;
        }
        if let Some(frames) = self.rooms.reading.drawing {
            return self.finish_drawing(frames, cx);
        }
        // Whoever looks for a message goes there instead.
        if self.rooms.seek.is_some() {
            self.rooms.reading.arrive();
            return true;
        }
        let open = self.rooms.open.clone().unwrap_or_default();
        let key = (open, self.rooms.worktree.clone());
        let messages = &self.rooms.page.messages;
        // The rows know the place when only something else was shown.
        let saved = reading.places.get(&key).filter(|_| reading.blank).cloned();
        let found = saved.as_ref().map(|(id, offset)| {
            let at = messages.iter().position(|message| message.id == *id);
            at.map(|at| (at, *offset))
        });
        let unread = self.first_unread();
        let first_is_new = unread.as_ref().is_some_and(|(at, _)| *at == 0);
        if (found == Some(None) || first_is_new)
            && self.rooms.page.has_more
            && reading.pages < MAX_PAGES
        {
            // Another look may be on its way. The next one goes on from here.
            if !self.rooms.polling() || self.rooms.reading.pages == 0 {
                self.rooms.reading.pages += 1;
            }
            self.load_older(cx);
            return true;
        }
        // An acceptance that is hidden now shows on its card instead.
        let found = found.flatten().map(|(at, offset)| {
            let card = self.rooms.accepted.get(&messages[at].id);
            let card = card.and_then(|id| messages.iter().position(|message| message.id == *id));
            card.map_or((at, offset), |card| (card, px(0.)))
        });
        // How far up the lower edge is depends on heights nobody knows yet, so
        // the list ends there until it was drawn. That is also true for a card
        // that got a line because the message below it is hidden.
        let hidden = |id: &String| self.rooms.accepted.contains_key(id);
        if let Some((at, _)) = unread.as_ref().filter(|(at, id)| {
            (reading.blank || hidden(id)) && found.is_none() && *at > 0
        }) {
            let at = *at;
            let line = self.unread_line_at();
            self.rooms.shown.truncate(at);
            let rows = &self.rooms.rows;
            rows.splice(at..rows.item_count(), 0);
            self.rooms.reader.follow(rows);
            self.redraw_room_rows();
            let reading = &mut self.rooms.reading;
            reading.unread_from = line;
            reading.blank = false;
            reading.drawing = Some(1);
            cx.notify();
            return true;
        }
        let rows = &self.rooms.rows;
        let reader = &self.rooms.reader;
        // The line changes the height of a row that may be measured already.
        self.redraw_room_rows();
        let start = unread.as_ref().filter(|_| reading.blank);
        match found.or(start.map(|(at, _)| (*at, px(0.)))) {
            Some((item_ix, offset_in_item)) => {
                rows.set_follow_mode(gpui::FollowMode::Normal);
                rows.scroll_to(gpui::ListOffset {
                    item_ix,
                    offset_in_item,
                });
                reader.placed();
            }
            // What was on screen still is.
            None if unread.is_some() => {
                show_below(rows, NEWS_IN_VIEW);
                reader.placed();
            }
            None => reader.follow(rows),
        }
        if unread.is_none() {
            let last = messages.iter().rev().find(|message| message.confirmed());
            let last = last.map_or(0, |message| message.sequence);
            self.rooms.seen.set(last);
        }
        self.rooms.reading.unread_from = self.unread_line_at();
        self.rooms.reading.arrive();
        cx.notify();
        true
    }

    /// The last seen message is at the lower edge. What is new goes below it.
    fn finish_drawing(&mut self, frames: u8, cx: &mut Context<Self>) -> bool {
        if frames > 0 {
            self.rooms.reading.drawing = Some(frames - 1);
            cx.notify();
            return true;
        }
        self.rooms.reading.arrive();
        self.rooms.reader.rest(&self.rooms.rows);
        let page = self.rooms.page.clone();
        self.show_page(page);
        show_below(&self.rooms.rows, NEWS_IN_VIEW);
        self.rooms.reader.placed();
        cx.notify();
        true
    }

    /// The rows are still only those that were seen before.
    pub(super) fn is_drawing_place(&self) -> bool {
        self.rooms.reading.drawing.is_some()
    }

    /// Whether the place to read on from is still looked for.
    pub(super) fn room_place_is_open(&self) -> bool {
        self.rooms.reading.arriving && self.rooms.reading.blank
    }

    /// Whatever was on screen counts as read.
    pub(super) fn mark_room_read(&mut self, cx: &mut Context<Self>) {
        if self.rooms.reading.arriving || self.rooms.worktree.is_some() || !self.room_in_sight() {
            return;
        }
        let Some(open) = self.rooms.open.clone() else {
            return;
        };
        let rows = &self.rooms.rows;
        let end = at_end(rows);
        let bottom = rows.viewport_bounds().bottom() + px(1.);
        let messages = self.rooms.page.messages.iter().enumerate().rev();
        let mut stored = messages.filter(|(_, message)| message.confirmed());
        let last = stored.find(|(at, _)| {
            end || rows.bounds_for_item(*at).is_some_and(|row| row.bottom() <= bottom)
        });
        let Some(last) = last.map(|(_, message)| message.sequence) else {
            return;
        };
        let read = match self.room() {
            Some(room) => room.read_sequence,
            None => self.rooms.state.as_ref().map_or(0, |state| state.read_sequence),
        };
        if self.unread_shown() == 0 || last <= read.max(self.rooms.reading.seen(&open)) {
            return;
        }
        self.rooms.reading.seen.insert(open.clone(), last);
        let payload = json!({"projectId":open.clone(),"sequence":last});
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let done = cx
                .background_spawn(async move { relay.request("markRoomRead", payload) })
                .await;
            if done.is_err() {
                // Asked again with the next look.
                let _ = owner.update(cx, |panel, _| {
                    let seen = &mut panel.rooms.reading.seen;
                    if seen.get(&open) == Some(&last) {
                        seen.remove(&open);
                    }
                });
            }
        })
        .detach();
    }

    fn redraw_room_rows(&self) {
        let rows = &self.rooms.rows;
        rows.remeasure_items(0..rows.item_count());
    }

    pub(super) fn room_row(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let entry = self.room_entry(index, cx);
        let message = self.rooms.page.messages.get(index);
        let from = self.rooms.reading.unread_from.as_ref();
        if from.is_none() || message.map(|message| &message.id) != from {
            return entry;
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(transcript_view::column(self.unread_line()))
            .child(div().w_full().child(entry))
            .into_any_element()
    }

    /// Above the first message nobody had seen.
    pub(super) fn unread_line(&self) -> gpui::Div {
        let line = || div().flex_1().h(px(1.)).bg(gpui::rgba((rooms_view::LINK << 8) | 0x66));
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .pt_1()
            .pb_3()
            .child(line())
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(rooms_view::LINK))
                    .child(self.t("Unread Messages")),
            )
            .child(line())
    }
}
