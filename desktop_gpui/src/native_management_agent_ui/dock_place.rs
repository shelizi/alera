//! Which conversation the small window shows when it opens.
use super::*;
use alera_gpui_desktop::management_bot_tabs::{load_dock_chat, save_dock_chat, ROOM_TAB};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct DockPlace {
    directory: Option<PathBuf>,
    /// Known only until the window opens for the first time.
    pub(super) restore: Option<String>,
    pub(super) saved: Option<String>,
}

impl DockPlace {
    pub fn load(directory: PathBuf) -> Self {
        let chat = load_dock_chat(&directory);
        Self {
            directory: Some(directory),
            restore: Some(chat.clone()),
            saved: Some(chat),
        }
    }
}

impl NativeManagementPanel {
    /// Only what a person opened is kept, not what took the place of a
    /// conversation that is gone.
    pub(super) fn keep_dock_place(&mut self, chat: &str) {
        if self.center || self.hub || self.dock_place.saved.as_deref() == Some(chat) {
            return;
        }
        self.dock_place.saved = Some(chat.to_owned());
        if let Some(directory) = &self.dock_place.directory {
            // Without it the window opens with the group chat again.
            let _ = save_dock_chat(directory, chat);
        }
    }

    pub(super) fn restore_dock_place(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.dock_place.restore.take() else {
            return;
        };
        if chat == ROOM_TAB || self.elsewhere.contains(&chat) {
            self.open_room(Some(String::new()), cx);
        } else {
            self.select(Some(chat), cx);
        }
    }

    /// The conversation on screen is gone, and the Host named another one.
    pub(super) fn leave_lost_chat(&mut self, cx: &mut Context<Self>) {
        let dock = !self.center && !self.hub;
        if dock && self.selected.is_some() && !self.in_room() {
            self.open_room(Some(String::new()), cx);
        }
    }
}
