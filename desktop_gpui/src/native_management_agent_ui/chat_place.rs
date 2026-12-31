//! A Bot chat goes on at the message that was seen last. What is written while
//! nobody looks is below it, under a line of its own.
use super::{chat_reader::ChatReader, *};
use alera_gpui_desktop::management_chat_places::{load_places, save_places, ChatPlace};
use std::path::PathBuf;

const MAX_PAGES: u8 = 10;
const SAVE_AFTER: Duration = Duration::from_secs(2);

/// How far a chat was when nobody looked any more.
struct Rest {
    /// The newest message and its length.
    last: String,
    length: usize,
    /// The end was followed until then.
    ended: bool,
}

/// Of one chat.
#[derive(Default)]
pub(super) struct ChatSeen {
    pub reader: ChatReader,
    rest: Option<Rest>,
    /// The first message that came since.
    pub unread_from: Option<String>,
    /// The newest message when the end was left.
    left_at: Option<String>,
    /// Older messages read to find the place of an earlier start.
    pages: u8,
    found: bool,
    restore: Option<ChatPlace>,
}

/// Of all chats, also after a restart.
#[derive(Default)]
pub(super) struct ChatPlaces {
    directory: Option<PathBuf>,
    earlier: HashMap<String, ChatPlace>,
    changed: HashMap<String, ChatPlace>,
    saved: Option<Instant>,
    in_sight: bool,
}

impl ChatPlaces {
    pub fn load(directory: PathBuf) -> Self {
        Self {
            earlier: load_places(&directory),
            directory: Some(directory),
            ..Default::default()
        }
    }
}

fn newest(messages: &[ManagementMessage]) -> Option<(String, usize)> {
    let last = messages.last()?;
    Some((last.key.clone(), last.text.len()))
}

impl NativeManagementPanel {
    /// The messages are read again from the end, so the place is looked for.
    pub(super) fn forget_chat_rows(&mut self, id: &str) {
        if let Some(local) = self.local.get_mut(id) {
            let seen = &mut local.chat.seen;
            (seen.rest, seen.pages, seen.found) = (None, 0, false);
        }
    }

    fn chat_in_sight(&self) -> bool {
        self.open
            && self.mode == Mode::Chat
            && !self.in_room()
            && self.selected.is_some()
            && self.room_window_visible()
    }

    /// Notices when the chat comes into view or goes out of it.
    pub(super) fn watch_chat(&mut self, cx: &mut Context<Self>) {
        let sight = self.chat_in_sight();
        if sight != self.chat_places.in_sight {
            self.chat_places.in_sight = sight;
            if sight {
                self.history_due = true;
            } else {
                self.rest_chat();
            }
        }
        if sight {
            self.keep_chat_place();
        }
        self.save_chat_places(cx);
    }

    /// Call before another chat is shown or this one is covered.
    pub(super) fn rest_chat(&mut self) {
        if self.follow {
            return;
        }
        self.keep_chat_place();
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        local.chat.seen.unread_from = None;
        let Some((last, length)) = newest(&self.messages) else {
            return;
        };
        let ended = local.chat.seen.reader.rest(&local.history_list);
        local.chat.seen.rest.get_or_insert(Rest { last, length, ended });
    }

    /// Once everything new was read: follows the end again when there is
    /// nothing, and stays at what was seen last otherwise.
    pub(super) fn settle_chat(&mut self) {
        if !self.chat_in_sight() {
            return;
        }
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        let Some(Rest { last, length, ended }) = local.chat.seen.rest.take() else {
            return;
        };
        let at = self.messages.iter().position(|message| message.key == last);
        let next = at.and_then(|at| self.messages.get(at + 1));
        let grown = at.is_some_and(|at| self.messages[at].text.len() > length);
        let seen = &mut local.chat.seen;
        let ended = ended && seen.reader.is_rested();
        // The person asked from the editor and comes here for the answer.
        let from_editor = self.messages.iter().rev().find(|message| message.kind == "You")
            .is_some_and(|message| message.text.contains("alera-edit:"));
        if (next.is_none() && !grown) || (ended && from_editor) {
            if ended {
                seen.reader.follow(&local.history_list);
            }
            return;
        }
        seen.unread_from = next.map(|message| message.key.clone());
        if ended {
            seen.left_at = Some(last);
            seen.reader.placed();
            // So the line above what is new shows as well.
            chat_list::show_below(&local.history_list, rooms_reading::NEWS_IN_VIEW);
        }
        local.remeasure_history(0..local.history_rows.len());
    }

    /// Whether something was written since the end was left.
    pub(super) fn chat_news(&self, id: &str) -> bool {
        let left = self.local.get(id).and_then(|local| local.chat.seen.left_at.as_ref());
        left.is_some_and(|left| self.messages.last().is_some_and(|last| last.key != *left))
    }

    /// Call with every frame, after the rows are known.
    pub(super) fn tend_chat(&mut self) -> bool {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return false;
        };
        let list = &local.history_list;
        let seen = &mut local.chat.seen;
        if let Some(place) = seen.restore.take() {
            let row = local.history_rows.iter().position(|row| row.key == place.row);
            if let Some(item_ix) = row {
                self.follow = false;
                list.set_follow_mode(gpui::FollowMode::Normal);
                list.scroll_to(gpui::ListOffset {
                    item_ix,
                    offset_in_item: px(place.offset),
                });
                let (last, length, ended) = (place.last, place.length, place.ended);
                if ended {
                    seen.reader.restored();
                } else {
                    seen.left_at = Some(last.clone());
                    seen.reader.placed();
                }
                seen.rest = Some(Rest { last, length, ended });
                self.settle_chat();
                return true;
            }
        }
        let more = seen.reader.tend(list);
        if list.is_following_tail() {
            seen.left_at = None;
        } else if seen.left_at.is_none() {
            seen.left_at = self.messages.last().map(|message| message.key.clone());
        }
        more
    }

    /// Looks for the place of an earlier start. True while older messages are
    /// needed for it.
    pub(super) fn find_chat_place(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(local) = self.local.get_mut(&id) else {
            return;
        };
        let seen = &mut local.chat.seen;
        if seen.found || self.messages.is_empty() {
            return;
        }
        let Some(place) = self.chat_places.earlier.get(&id) else {
            seen.found = true;
            return;
        };
        let known = |key: &str| {
            matches!(key, "header" | "footer")
                || self.messages.iter().any(|message| key.ends_with(&message.key))
        };
        if known(&place.row) {
            seen.restore = Some(place.clone());
            seen.found = true;
            return;
        }
        let older = self.caches.get(&id).is_some_and(|cache| cache.has_older);
        if !older || seen.pages == MAX_PAGES {
            seen.found = true;
            self.follow = true;
            return;
        }
        seen.pages += 1;
        self.older(cx);
    }

    fn keep_chat_place(&mut self) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(local) = self.local.get(&id) else {
            return;
        };
        let seen = &local.chat.seen;
        let Some((last, length)) = newest(&self.messages) else {
            return;
        };
        if self.follow || seen.rest.is_some() || seen.restore.is_some() || !seen.found {
            return;
        }
        let list = &local.history_list;
        let ended = list.is_following_tail();
        let Some((item_ix, offset)) = chat_list::first_row(list) else {
            return;
        };
        let Some(row) = local.history_rows.get(item_ix) else {
            return;
        };
        let place = ChatPlace {
            row: row.key.clone(),
            offset: f32::from(offset),
            last,
            length,
            ended,
        };
        if self.chat_places.earlier.get(&id) != Some(&place) {
            self.chat_places.earlier.insert(id.clone(), place.clone());
            self.chat_places.changed.insert(id, place);
        }
    }

    fn save_chat_places(&mut self, cx: &mut Context<Self>) {
        let places = &mut self.chat_places;
        let recent = places.saved.is_some_and(|saved| saved.elapsed() < SAVE_AFTER);
        let Some(directory) = places.directory.clone() else {
            return;
        };
        if recent || places.changed.is_empty() {
            return;
        }
        places.saved = Some(Instant::now());
        let changed = std::mem::take(&mut places.changed);
        // Without it the chat only starts at its end again.
        cx.background_spawn(async move {
            let _ = save_places(&directory, changed);
        })
        .detach();
    }
}
