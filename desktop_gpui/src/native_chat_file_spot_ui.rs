//! Where a file name in a message leads: a line, in a worktree that need not be
//! the open one.
use super::*;
use crate::native_chat_file_ui::{ChatFileView, Shown};
use alera_gpui_desktop::{markdown_references::is_markdown_path, worktree_review::place_text};
use gpui_kit::component::input::Position;

const LINES_BELOW: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChatFileSpot {
    pub line: Option<usize>,
    /// `project › worktree`.
    pub place: String,
}

impl ChatFileView {
    /// A text can only scroll once it was laid out.
    pub(crate) fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(line), Shown::Text(state)) = (self.line, &self.shown) else {
            return;
        };
        if state.read(cx).visible_row_range().is_none() {
            return window.request_animation_frame();
        }
        // Otherwise the line would be the last one in view.
        let made_room = std::mem::replace(&mut self.made_room, true);
        let row = line.saturating_sub(1) + if made_room { 0 } else { LINES_BELOW };
        if made_room {
            self.line = None;
        } else {
            window.request_animation_frame();
        }
        let row = u32::try_from(row).unwrap_or(u32::MAX);
        state.clone().update(cx, |state, cx| {
            state.set_cursor_position(Position::new(row, 0), window, cx);
        });
    }

    pub(crate) fn spot_label(&self) -> Option<gpui::Div> {
        let spot = self.link.spot.as_ref()?;
        let label = div().flex_shrink_0().max_w(gpui::relative(0.5)).truncate();
        Some(
            label
                .pr_2()
                .text_sm()
                .text_color(rgb(TEXT))
                .child(spot.place.clone()),
        )
    }
}

impl Workbench {
    /// `project › worktree` of the open one, or empty when it is not known.
    pub(crate) fn open_place_text(&self) -> String {
        let Some(catalog) = &self.runtime_catalog else {
            return String::new();
        };
        let root = self.model.root();
        let open = catalog.workspaces.iter().find(|one| one.path == root);
        let named = open.and_then(|open| {
            let mut projects = catalog.projects.iter();
            Some((projects.find(|one| one.id == open.project_id)?, open))
        });
        named.map_or_else(String::new, |(project, open)| {
            place_text(None, &project.name, &open.name, None)
        })
    }

    /// Opens a file of the open worktree in its editor.
    pub(crate) fn open_source_at_line(
        &mut self,
        path: &Path,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The preview of a document has no lines.
        if is_markdown_path(path) {
            self.open_markdown_source(path, window, cx);
        } else {
            self.open_explorer_file_in_alera(path, window, cx);
        }
        let detached = self.focus_detached_editor_path(path, Some((line, 1)), cx);
        if detached.is_some() {
            return;
        }
        let editor = self.focused_editor().filter(|editor| {
            let editor = editor.read(cx);
            !editor.tabs_empty() && editor.document().path() == Some(path)
        });
        let Some(editor) = editor else {
            return;
        };
        editor.update(cx, |editor, cx| {
            // The file may have become shorter since the message.
            let lines = editor.document().content().split('\n').count();
            let line = line.clamp(1, lines);
            // Only refused while something is being written there.
            let _ = editor.navigate_to_content_hit_in_window(path, line, 1, window, cx);
        });
        window.focus(&editor.read(cx).focus_handle(cx), cx);
        cx.notify();
    }
}
