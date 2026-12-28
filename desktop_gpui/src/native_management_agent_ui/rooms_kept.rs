//! What was shown of the group chat stays while something else is shown, so
//! coming back starts with it instead of an empty place.
use super::*;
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
    /// It was read up to its end, so whatever is new comes first.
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

/// The answer to `method`, whole even when only its changes were sent.
fn ask(
    relay: &ManagementRelay,
    copies: &Mutex<RoomCopies>,
    method: &'static str,
    key: &str,
    payload: Value,
) -> std::io::Result<Arc<Value>> {
    // A program that starts again knows nothing of it, so it is asked twice.
    for _ in 0..2 {
        let asked = copies.lock().unwrap().ask(key, payload.clone());
        let answer = relay.request(method, asked);
        let mut copies = copies.lock().unwrap();
        // Another Host may have taken over that does not know the field.
        let answer = answer.inspect_err(|_| copies.forget())?;
        if let Some(whole) = copies.take(key, answer) {
            return Ok(whole);
        }
    }
    Err(std::io::ErrorKind::InvalidData.into())
}

pub(super) fn ask_rooms(
    relay: &ManagementRelay,
    copies: &Mutex<RoomCopies>,
) -> std::io::Result<Arc<Value>> {
    let answer = ask(relay, copies, "rooms", "rooms", json!({}))?;
    let mut features = answer["room"]["features"].as_array().into_iter().flatten();
    let tells = features.any(|name| name == "updates");
    copies.lock().unwrap().allow(tells);
    Ok(answer)
}

/// The newest page and its version, without the page when `shown` is that one.
pub(super) fn ask_page(
    relay: &ManagementRelay,
    copies: &Mutex<RoomCopies>,
    payload: Value,
    shown: Option<&str>,
) -> std::io::Result<(Option<RoomPage>, Option<String>)> {
    let key = format!("page {payload}");
    let answer = ask(relay, copies, "roomMessages", &key, payload)?;
    let version = copies.lock().unwrap().version(&key).map(str::to_owned);
    if version.is_some() && version.as_deref() == shown {
        return Ok((None, version));
    }
    let page = RoomPage::read(&answer);
    let page = page.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    Ok((Some(page), version))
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
        if ended {
            rooms.rows.pause_following_tail();
        }
        let kept = Kept {
            page: std::mem::take(&mut rooms.page),
            rows: std::mem::replace(&mut rooms.rows, rooms::new_rows()),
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
        rooms.markdown = kept.markdown;
        rooms.seen.set(kept.seen);
        rooms.loaded = true;
        rooms.reading.go_on(kept.ended);
        if !kept.ended {
            self.rooms.reading.unread_from = self.first_unread().map(|(_, id)| id);
        }
    }
}
