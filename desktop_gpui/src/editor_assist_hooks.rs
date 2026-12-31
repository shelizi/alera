//! What the editor assistant needs of an editor. Offsets given to it are UTF-16
//! code units of the document, which is converted to the bytes of the editor
//! here and nowhere else.
use super::*;
use alera_gpui_desktop::editor::{byte_to_utf16, utf16_to_byte, KitLineEnding};
use gpui::Bounds;

impl NativeEditor {
    /// The tab in front and its file.
    pub(crate) fn assist_tab(&self) -> Option<(u64, PathBuf)> {
        let instance = self.active_tab_instance()?;
        Some((
            instance,
            self.tabs.file_path_for_instance(instance)?.to_path_buf(),
        ))
    }

    pub(crate) fn assist_text(&self) -> &str {
        self.tabs
            .document()
            .map_or("", |document| document.content())
    }

    pub(crate) fn assist_selection(&self) -> (usize, usize) {
        let Some(document) = self.tabs.document() else {
            return (0, 0);
        };
        let range = document.selection();
        (
            byte_to_utf16(document.content(), range.start),
            byte_to_utf16(document.content(), range.end),
        )
    }

    /// False in large file mode, where a file can only be asked about.
    pub(crate) fn assist_can_change(&self) -> bool {
        editor_file_bar_ui::rich_editing(self.assist_text())
    }

    pub(crate) fn assist_box(&self) -> Option<&Entity<AssistBox>> {
        self.assist.as_ref()
    }

    pub(crate) fn set_assist_box(
        &mut self,
        shown: Option<Entity<AssistBox>>,
        cx: &mut Context<Self>,
    ) {
        self.assist = shown;
        cx.notify();
    }

    /// The widget of the tab in front, which large files do not have.
    pub(crate) fn assist_kit(&self) -> Option<Entity<KitEditorState>> {
        self.kit_editor
            .as_ref()
            .filter(|kit| {
                self.active_tab_instance() == Some(kit.instance)
                    && kit.epoch == self.input_mount_epoch
            })
            .map(|kit| kit.state.clone())
    }

    /// The bytes of the widget for a range of the document.
    pub(crate) fn assist_widget_range(&self, start: usize, end: usize) -> Option<Range<usize>> {
        let text = self.assist_text();
        let range = utf16_to_byte(text, start)..utf16_to_byte(text, end);
        self.kit_editor.as_ref()?.eol.to_widget_range(text, range)
    }

    /// The bytes of the widget for the lines in `wanted`, counted from 0,
    /// without their line breaks. One pass, however many lines there are.
    pub(crate) fn assist_line_ranges(&self, wanted: Range<usize>) -> Vec<(usize, Range<usize>)> {
        let Some(eol) = self.kit_editor.as_ref().map(|kit| kit.eol) else {
            return Vec::new();
        };
        let (mut from, mut dropped) = (0, 0);
        let mut found = Vec::new();
        for (index, whole) in self.assist_text().split_inclusive('\n').enumerate() {
            if index >= wanted.end {
                break;
            }
            if index >= wanted.start {
                let length = whole.trim_end_matches(['\r', '\n']).len();
                found.push((index, from - dropped..from - dropped + length));
            }
            from += whole.len();
            // The widget of a CRLF file has no carriage returns.
            if eol == KitLineEnding::CrLf && whole.ends_with("\r\n") {
                dropped += 1;
            }
        }
        found
    }

    pub(crate) fn assist_version(&self) -> u64 {
        self.tabs
            .document()
            .map_or(0, |document| document.version())
    }

    pub(crate) fn assist_selection_bytes(&self) -> Range<usize> {
        self.tabs
            .document()
            .map_or(0..0, |document| document.selection())
    }

    /// Where the file is shown, in the window.
    pub(crate) fn assist_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let bounds = match self.assist_kit() {
            Some(state) => state.read(cx).input_bounds(),
            None => self.list_scroll.0.borrow().base_handle.bounds(),
        };
        (bounds.size.width > gpui::px(0.)).then_some(bounds)
    }

    /// One step to undo, and nothing is saved.
    pub(crate) fn assist_apply(
        &mut self,
        start: usize,
        end: usize,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kit_has_pending_input(cx)
            || self
                .tabs
                .document()
                .is_none_or(|document| document.marked().is_some())
        {
            return false;
        }
        let result = self.doc_mut().replace(Some(start..end), text);
        let applied = result.is_ok();
        if applied {
            self.sync_kit_after_document_action(window, cx);
        }
        self.edit_result(result, cx);
        applied
    }

    pub(crate) fn assist_focus(&self, window: &mut Window, cx: &mut App) {
        // The text widget when there is one, or typing and undo go nowhere.
        window.focus(&self.focus_handle(cx), cx);
    }
}
