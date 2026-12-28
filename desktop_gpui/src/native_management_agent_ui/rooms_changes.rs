//! What the work behind a report changed, below the report.
use super::{
    tool_details::ToolDetail,
    turn_changes::{change_id, ChangedFile, ChangesCard},
    *,
};
use alera_gpui_desktop::management_rooms::RoomMessage;
use std::collections::HashSet;

const MAX_KEPT: usize = 64;

/// What is open, and what was read of it.
#[derive(Default)]
pub(super) struct RoomDiffs {
    all: HashSet<String>,
    open: HashSet<String>,
    known: HashMap<String, Result<ToolDetail, ()>>,
}

impl NativeManagementPanel {
    pub(super) fn room_changes(
        &self,
        message: &RoomMessage,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let changes = message.changes.as_ref()?;
        let diffs = &self.rooms.diffs;
        let row = message.id.as_str();
        let files = changes.files.iter().map(|file| ChangedFile {
            path: file.path.clone(),
            added: file.added,
            removed: file.removed,
            calls: Vec::new(),
        });
        let card = ChangesCard {
            row,
            files: files.collect(),
            all: diffs.all.contains(row),
            open: &|path| diffs.open.contains(&change_id(row, path)),
            body: &|file| {
                let id = change_id(row, &file.path);
                self.read_diff(&format!("room-diff-{id}"), diffs.known.get(&id))
            },
            show_all: |panel, row, _| {
                panel.rooms.diffs.all.insert(row.to_owned());
                panel.resize_entry(row);
            },
            toggle: |panel, row, path, _, cx| panel.toggle_room_change(row, path, cx),
        }
        .draw(self.locale, cx);
        let note = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let more = changes.more.to_string();
        let more = (changes.more > 0)
            .then(|| self.tf("{count} more files are not listed.", &[("count", &more)]));
        let shared = changes.shared.then(|| {
            self.t("Another Agent worked in the same worktree, so some changes may not be from this one.")
        });
        let notes = more.into_iter().chain(shared).map(note);
        Some(div().min_w_0().pt_1().flex().flex_col().gap_1().child(card).children(notes))
    }

    /// Its height changes, and what the user looks at has to stay.
    pub(super) fn resize_entry(&mut self, id: &str) {
        let messages = &self.rooms.page.messages;
        if let Some(at) = messages.iter().position(|message| message.id == id) {
            self.rooms.rows.pause_following_tail();
            self.rooms.rows.remeasure_items(at..at + 1);
        }
    }

    pub(super) fn toggle_room_change(&mut self, row: &str, path: &str, cx: &mut Context<Self>) {
        let id = change_id(row, path);
        self.resize_entry(row);
        let diffs = &mut self.rooms.diffs;
        if diffs.open.remove(&id) {
            return;
        }
        diffs.open.insert(id.clone());
        if matches!(diffs.known.get(&id), Some(Ok(_))) {
            return;
        }
        diffs.known.remove(&id);
        let message = self.rooms.page_with(row).message(row);
        let files = message.and_then(|message| message.changes.as_ref());
        let files = files.map_or(&[][..], |changes| &changes.files);
        let Some(change) = files.iter().find(|file| file.path == path).cloned() else {
            return;
        };
        let request = json!({"messageId":row,"path":path});
        let (relay, row) = (self.relay.clone(), row.to_owned());
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move { relay.request("roomChangeDiff", request) })
                .await;
            let answer = answer.map(|answer| ToolDetail::from_diff(change, &answer));
            let _ = owner.update(cx, |panel, cx| {
                panel.take_room_diff(&row, id, answer.map_err(|_| ()));
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn take_room_diff(
        &mut self,
        row: &str,
        id: String,
        answer: Result<ToolDetail, ()>,
    ) {
        let RoomDiffs { open, known, .. } = &mut self.rooms.diffs;
        if known.len() >= MAX_KEPT {
            known.retain(|id, _| open.contains(id));
        }
        known.insert(id, answer);
        self.resize_entry(row);
    }
}
