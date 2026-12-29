//! What was shown of the group chat stays while something else is shown, so
//! coming back starts with it instead of an empty place.
use super::*;
pub(super) use alera_gpui_desktop::management_room_reading::{ask_page, ask_rooms};
use alera_gpui_desktop::{
    management_room_updates::{RoomCopies, RoomSaying},
    management_rooms::RoomPage,
};
use std::sync::{Arc, Mutex};

const MAX_KEPT: usize = 4;

/// The project and the worktree.
type Place = (String, Option<String>);

struct Kept {
    page: RoomPage,
    rows: gpui::ListState,
    shown: Vec<ManagementHistoryRow>,
    markdown: HashMap<String, Vec<MarkdownBlock>>,
    seen: i64,
    /// It was read up to its end, so whatever is new starts below it.
    ended: bool,
}

/// Goes on from what is on screen instead of reading all of it again.
#[derive(Default)]
pub(super) struct RoomSource {
    pub copies: Arc<Mutex<RoomCopies>>,
    pub saying: RoomSaying,
    /// The version of the page on screen.
    pub version: Option<String>,
    kept: Vec<(Place, Kept)>,
}

impl NativeManagementPanel {
    fn room_place(&self) -> Option<Place> {
        Some((self.rooms.open.clone()?, self.rooms.worktree.clone()))
    }

    /// Call before something else is shown.
    pub(super) fn keep_room(&mut self) {
        let Some(place) = self.room_place() else {
            return;
        };
        if !self.rooms.loaded || self.room_place_is_open() {
            return;
        }
        let rooms = &mut self.rooms;
        let ended = rooms.reading.arriving || rooms.rows.is_following_tail();
        rooms.reader.rest(&rooms.rows);
        let kept = Kept {
            page: std::mem::take(&mut rooms.page),
            rows: std::mem::replace(&mut rooms.rows, rooms::new_rows(&rooms.reader, &rooms.stays)),
            shown: std::mem::take(&mut rooms.shown),
            markdown: std::mem::take(&mut rooms.markdown),
            seen: rooms.seen.get(),
            ended,
        };
        let all = &mut rooms.source.kept;
        all.retain(|(known, _)| *known != place);
        all.push((place, kept));
        if all.len() > MAX_KEPT {
            all.remove(0);
        }
    }

    /// Shows what was kept until the Host has answered.
    pub(super) fn bring_back_room(&mut self) {
        let Some(place) = self.room_place() else {
            return;
        };
        let rooms = &mut self.rooms;
        let all = &mut rooms.source.kept;
        let Some(at) = all.iter().position(|(known, _)| *known == place) else {
            return;
        };
        let kept = all.remove(at).1;
        rooms.page = kept.page;
        rooms.rows = kept.rows;
        rooms.shown = kept.shown;
        rooms.accepted = rooms.page.accepted_on_cards();
        rooms.markdown = kept.markdown;
        rooms.seen.set(kept.seen);
        rooms.loaded = true;
        rooms.reader.placed();
        rooms.reading.go_on(kept.ended);
        if !kept.ended {
            self.rooms.reading.unread_from = self.unread_line_at();
        }
    }
}
