//! Pictures from the clipboard. An Agent in a terminal reads a picture from a
//! path, so a pasted one is saved as a private temporary file, as Classic does.
use super::*;
use std::io::Write as _;
use std::time::{Duration, SystemTime};

const PREFIX: &str = "alera-paste-";
const MAX_FILE: usize = 18 * 1024 * 1024;
/// 32 million pixels of four bytes, and the header.
const MAX_BITMAP: usize = 128 * 1024 * 1024 + 1024;
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

type SavedPicture = Result<String, &'static str>;

/// Windows hands screenshots over as bitmaps, which no Agent reads.
pub(super) fn as_png(picture: &gpui::Image) -> Option<Vec<u8>> {
    let decoded =
        image::load_from_memory_with_format(&picture.bytes, image::ImageFormat::Bmp).ok()?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

fn picture_in(item: gpui::ClipboardItem) -> Option<gpui::Image> {
    item.into_entries().find_map(|entry| match entry {
        gpui::ClipboardEntry::Image(picture) => Some(picture),
        _ => None,
    })
}

fn save(picture: &gpui::Image, folder: &std::path::Path) -> SavedPicture {
    use gpui::ImageFormat::{Bmp, Gif, Jpeg, Png, Webp};
    const TOO_LARGE: &str = "The clipboard picture is too large to paste";
    const UNSAVED: &str = "Could not save the clipboard picture";
    let converted;
    let (bytes, extension) = match picture.format {
        Bmp if picture.bytes.len() > MAX_BITMAP => return Err(TOO_LARGE),
        Bmp => {
            converted = as_png(picture).ok_or("The clipboard picture could not be read")?;
            (converted.as_slice(), "png")
        }
        Png => (picture.bytes.as_slice(), "png"),
        Jpeg => (picture.bytes.as_slice(), "jpg"),
        Gif => (picture.bytes.as_slice(), "gif"),
        Webp => (picture.bytes.as_slice(), "webp"),
        _ => return Err("This kind of clipboard picture cannot be pasted"),
    };
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return Err(TOO_LARGE);
    }
    remove_expired(folder, SystemTime::now());
    let mut file = tempfile::Builder::new()
        .prefix(PREFIX)
        .suffix(&format!(".{extension}"))
        .tempfile_in(folder)
        .map_err(|_| UNSAVED)?;
    file.write_all(bytes).map_err(|_| UNSAVED)?;
    let path = file.into_temp_path().keep().map_err(|_| UNSAVED)?;
    // An escape in a path would be read as a control sequence.
    Ok(path.to_string_lossy().replace('\x1b', "\u{241b}"))
}

fn remove_expired(folder: &std::path::Path, now: SystemTime) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|name| {
            name.starts_with(PREFIX)
                && [".png", ".jpg", ".gif", ".webp"]
                    .iter()
                    .any(|extension| name.ends_with(extension))
        });
        let expired = || {
            entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|modified| now.duration_since(modified).is_ok_and(|age| age > MAX_AGE))
        };
        if ours && expired() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Saves off the UI thread, then hands the text to paste to `done`. Text and
/// copied files win: only a clipboard without either pastes its picture.
pub(super) fn paste_into_terminal<V: 'static>(
    cx: &mut Context<V>,
    done: impl FnOnce(&mut V, SavedPicture, &mut Context<V>) + 'static,
) -> Option<String> {
    let item = cx.read_from_clipboard()?;
    if let Some(text) = item.text() {
        return Some(text);
    }
    let picture = picture_in(item)?;
    cx.spawn(async move |view, cx| {
        let saved = cx
            .background_spawn(async move { save(&picture, &std::env::temp_dir()) })
            .await;
        let _ = view.update(cx, |view, cx| done(view, saved, cx));
    })
    .detach();
    None
}

impl Workbench {
    pub(super) fn paste_clipboard_into_terminal_pane(
        &mut self,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) {
        let target = self.terminal_target_in_pane(pane);
        let text = paste_into_terminal(cx, move |view, saved, cx| match saved {
            // Never put the path into a terminal selected in the meantime.
            Ok(path) if target.is_some() && view.terminal_target_in_pane(pane) == target => {
                view.paste_text_into_terminal_pane(pane, &path, cx)
            }
            Ok(_) => view.report_terminal_paste("Picture not pasted: the terminal changed", cx),
            Err(message) => view.report_terminal_paste(message, cx),
        });
        if let Some(text) = text {
            self.paste_text_into_terminal_pane(pane, &text, cx);
        }
    }

    fn terminal_target_in_pane(&self, pane: PaneSlot) -> Option<TerminalTabContextTarget> {
        self.terminals
            .context_target_at(self.terminal_index_in_pane(pane)?)
    }

    fn report_terminal_paste(&mut self, message: &str, cx: &mut Context<Self>) {
        self.terminals.status = message.into();
        cx.notify();
    }

    fn paste_text_into_terminal_pane(
        &mut self,
        pane: PaneSlot,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let result = self.terminal_index_in_pane(pane).and_then(|index| {
            let screen = &self.terminals.tabs.get(index)?.screen;
            Some(terminal_clipboard_payload_on_screen(screen, text))
        });
        match result {
            Some(Ok(payload)) => {
                self.enqueue_terminal_text_for_pane(pane, payload, cx);
            }
            Some(Err(message)) => self.report_terminal_paste(message, cx),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bitmap() -> gpui::Image {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 3)
            .write_to(&mut bytes, image::ImageFormat::Bmp)
            .unwrap();
        gpui::Image::from_bytes(gpui::ImageFormat::Bmp, bytes.into_inner())
    }

    #[test]
    fn a_screenshot_is_saved_as_a_png_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = save(&bitmap(), folder.path()).unwrap();
        assert!(path.ends_with(".png"));
        assert!(path.contains(PREFIX));
        let saved = image::load_from_memory(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!((saved.width(), saved.height()), (2, 3));
    }

    #[test]
    fn encoded_pictures_keep_their_bytes() {
        let folder = tempfile::tempdir().unwrap();
        let picture = gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, vec![1, 2, 3]);
        let path = save(&picture, folder.path()).unwrap();
        assert!(path.ends_with(".jpg"));
        assert_eq!(std::fs::read(path).unwrap(), [1, 2, 3]);
    }

    #[test]
    fn unsuitable_pictures_leave_no_file() {
        let folder = tempfile::tempdir().unwrap();
        for (format, bytes) in [
            (gpui::ImageFormat::Bmp, b"not a bitmap".to_vec()),
            (gpui::ImageFormat::Svg, b"<svg/>".to_vec()),
            (gpui::ImageFormat::Png, Vec::new()),
            (gpui::ImageFormat::Png, vec![0; MAX_FILE + 1]),
        ] {
            assert!(save(&gpui::Image::from_bytes(format, bytes), folder.path()).is_err());
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn only_expired_pasted_pictures_are_removed() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["alera-paste-a.png", "alera-paste-b.txt", "holiday.png"] {
            std::fs::write(folder.path().join(name), "x").unwrap();
        }
        let names = || {
            let mut names = std::fs::read_dir(folder.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect::<Vec<_>>();
            names.sort();
            names
        };
        remove_expired(folder.path(), SystemTime::now());
        assert_eq!(names().len(), 3);
        remove_expired(folder.path(), SystemTime::now() + MAX_AGE * 2);
        assert_eq!(names(), ["alera-paste-b.txt", "holiday.png"]);
    }
}
