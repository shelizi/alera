//! Clipboard and dropped files typed into a terminal, as Classic does.
use super::*;
use alera_gpui_desktop::terminal::{split_terminal_paste, terminal_paste_payload};

/// A clipboard larger than this is refused rather than queued for minutes.
const MAX_QUEUED_PASTE: usize = 1024 * 1024;

fn image_extension(format: gpui::ImageFormat) -> &'static str {
    match format {
        gpui::ImageFormat::Png => "png",
        gpui::ImageFormat::Jpeg => "jpg",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Gif => "gif",
        gpui::ImageFormat::Svg => "svg",
        gpui::ImageFormat::Bmp => "bmp",
        gpui::ImageFormat::Tiff => "tiff",
        _ => "img",
    }
}

/// Windows hands screenshots over as bitmaps, which no Agent reads.
fn bitmap_as_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Bmp).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// Blocking. The Agent reads the file later, so it outlives this window.
pub(super) fn save_clipboard_image(image: &gpui::Image) -> std::io::Result<PathBuf> {
    let png = (image.format() == gpui::ImageFormat::Bmp).then(|| bitmap_as_png(image.bytes())).flatten();
    let extension = if png.is_some() { "png" } else { image_extension(image.format()) };
    let mut file = tempfile::Builder::new().prefix("alera-paste-").suffix(&format!(".{extension}")).tempfile()?;
    std::io::Write::write_all(&mut file, png.as_deref().unwrap_or_else(|| image.bytes()))?;
    file.into_temp_path().keep().map_err(|error| error.error)
}

impl Workbench {
    /// Typing always shows the prompt again, even from far up the history.
    pub(super) fn follow_terminal_input(&mut self, pane: PaneSlot) {
        if let Some(tab) = self.terminal_index_in_pane(pane).and_then(|index| self.terminals.tabs.get_mut(index)) {
            tab.screen.scroll_to_live();
        }
    }

    pub(super) fn paste_clipboard_into_terminal_pane(&mut self, pane: PaneSlot, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if let Some(text) = item.text().filter(|text| !text.is_empty()) {
            self.paste_text_into_terminal_pane(pane, &text, cx);
            return;
        }
        let mut image = None;
        for entry in item.entries() {
            match entry {
                gpui::ClipboardEntry::ExternalPaths(paths) => {
                    let text = native_project_sidebar_ui::terminal_paths_text(paths.paths(), self.model.root());
                    self.paste_text_into_terminal_pane(pane, &text, cx);
                    return;
                }
                gpui::ClipboardEntry::Image(found) => image = Some(found.clone()),
                _ => {}
            }
        }
        let Some(image) = image else { return };
        let Some(target) = self.terminal_index_in_pane(pane).and_then(|index| self.terminals.context_target_at(index))
        else { return };
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let saved = cx.background_spawn(async move { save_clipboard_image(&image) }).await;
            view.update(cx, |view, cx| {
                let same_tab = view.terminal_index_in_pane(pane)
                    .and_then(|index| view.terminals.context_target_at(index)).as_ref() == Some(&target);
                match saved {
                    Ok(path) if same_tab && view.workspace_generation == generation => {
                        let text = native_project_sidebar_ui::terminal_paths_text(&[path], view.model.root());
                        view.paste_text_into_terminal_pane(pane, &text, cx);
                    }
                    Ok(path) => { let _ = std::fs::remove_file(path); }
                    Err(error) => {
                        view.terminals.status = format!("Pasted image could not be saved: {error}");
                        cx.notify();
                    }
                }
            }).ok();
        }).detach();
    }

    pub(super) fn paste_text_into_terminal_pane(
        &mut self, pane: PaneSlot, text: &str, cx: &mut Context<Self>,
    ) -> bool {
        let Some(bracketed) = self.terminal_index_in_pane(pane)
            .and_then(|index| self.terminals.tabs.get(index)).map(|tab| tab.screen.bracketed_paste())
        else { return false };
        let Some(payload) = terminal_paste_payload(text, bracketed).filter(|payload| payload.len() <= MAX_QUEUED_PASTE)
        else {
            if !text.is_empty() {
                self.terminals.status = "Clipboard text is too large to paste".into();
                cx.notify();
            }
            return false;
        };
        let mut chunks = split_terminal_paste(&payload).into_iter();
        let Some(first) = chunks.next() else { return false };
        // The first part goes through every ownership check of ordinary keys;
        // the rest is only appended behind it for the same terminal.
        let queued = self.terminal_key_queue.iter().map(String::len).sum::<usize>();
        if queued + first.len() > 4096 {
            self.terminals.status = "Terminal key queue full; stopped accepting input".into();
            cx.notify();
            return false;
        }
        if !self.enqueue_terminal_text_for_pane(pane, first.to_owned(), cx) { return false; }
        self.terminal_key_queue_target = self.terminals.active_tab
            .and_then(|index| self.terminals.context_target_at(index));
        self.terminal_key_queue.extend(chunks.map(str::to_owned));
        while !self.terminal_key_queue.is_empty() {
            let before = self.terminal_key_queue.len();
            self.flush_terminal_key_queue(cx);
            if self.terminal_key_queue.len() >= before { break; }
        }
        self.follow_terminal_input(pane);
        self.terminal_line_selection = None;
        cx.notify();
        true
    }
}
