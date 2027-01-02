//! A deleted item of the lead's list can be undone for a few seconds. It is
//! sent after that, or at once when the user leaves the list.
use super::*;

const TODO_UNDO_TIME: std::time::Duration = std::time::Duration::from_secs(6);
const NOT_CHANGED: &str = "Could not update the todo list. Try again.";

/// Whether the list where something was deleted is no longer the one shown.
fn left_todo_list(
    open: bool,
    chat: bool,
    shown: &Option<String>,
    deleted_in: &Option<String>,
) -> bool {
    !open || !chat || shown != deleted_in
}

impl NativeManagementPanel {
    /// Until it is sent the Host keeps the item with its words, place and what
    /// it waits for.
    pub(super) fn delete_room_todo(&mut self, id: String, cx: &mut Context<Self>) {
        if self.rooms.deleting_todos.contains_key(&id) {
            return;
        }
        let waiting = id.clone();
        let task = cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(TODO_UNDO_TIME).await;
            let _ = owner.update(cx, |panel, cx| panel.send_todo_delete(&waiting, cx));
        });
        self.rooms.deleted_in = self.rooms.open.clone();
        self.rooms.deleting_todos.insert(id, Some(task));
        cx.notify();
    }

    pub(super) fn undo_delete_room_todo(&mut self, id: &str, cx: &mut Context<Self>) {
        if matches!(self.rooms.deleting_todos.get(id), Some(Some(_))) {
            self.rooms.deleting_todos.remove(id);
            cx.notify();
        }
    }

    /// Runs after every change of the panel.
    pub(super) fn send_left_todo_deletes(&mut self, cx: &mut Context<Self>) {
        let rooms = &self.rooms;
        if left_todo_list(
            self.open,
            self.mode == Mode::Chat,
            &rooms.open,
            &rooms.deleted_in,
        ) {
            self.send_todo_deletes(cx);
        }
    }

    pub(super) fn send_todo_deletes(&mut self, cx: &mut Context<Self>) {
        for id in self.waiting_todo_deletes() {
            self.send_todo_delete(&id, cx);
        }
    }

    fn waiting_todo_deletes(&self) -> Vec<String> {
        let waiting = self.rooms.deleting_todos.iter();
        waiting
            .filter(|(_, task)| task.is_some())
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Does not wait for another change of the chat, which may outlast the
    /// panel.
    fn send_todo_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        if !matches!(self.rooms.deleting_todos.get(id), Some(Some(_))) {
            return;
        }
        self.rooms.deleting_todos.insert(id.to_owned(), None);
        let relay = self.relay.clone();
        let payload = json!({ "id": id });
        let sent = id.to_owned();
        // Started here, so it also goes when the panel is gone a moment later.
        let request =
            cx.background_spawn(async move { relay.request("deleteLeadTodo", payload).is_ok() });
        cx.spawn(async move |owner, cx| {
            let done = request.await;
            let _ = owner.update(cx, |panel, cx| {
                // It is still there, so the list shows it again.
                if !done {
                    panel.rooms.deleting_todos.remove(&sent);
                    panel.rooms.error = Some(NOT_CHANGED);
                }
                panel.rooms.epoch = panel.rooms.epoch.wrapping_add(1);
                panel.rooms.source.version = None;
                panel.rooms.looked = None;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// For a panel that goes away or an app that quits: sends what still waits
    /// and hands back the requests.
    pub(super) fn flush_todo_deletes(&mut self, cx: &gpui::App) -> Vec<gpui::Task<()>> {
        let ids = self.waiting_todo_deletes();
        ids.into_iter()
            .map(|id| {
                self.rooms.deleting_todos.insert(id.clone(), None);
                let relay = self.relay.clone();
                cx.background_executor().spawn(async move {
                    let _ = relay.request("deleteLeadTodo", json!({ "id": id }));
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delete_is_sent_once_its_list_is_left() {
        let here = Some("project".to_owned());
        assert!(!left_todo_list(true, true, &here, &here));
        assert!(left_todo_list(false, true, &here, &here));
        assert!(left_todo_list(true, false, &here, &here));
        assert!(left_todo_list(true, true, &None, &here));
        assert!(left_todo_list(true, true, &Some(String::new()), &here));
    }
}
