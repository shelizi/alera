//! Files and pictures that go with a message: chosen, dropped or pasted.
use super::{chat_sending::ChatState, management_center::ManagementAttachment, *};
use alera_gpui_desktop::management_bot_tabs::dropped_path_text;
use base64::Engine as _;
use std::sync::Arc;

const MAX_FILES: usize = 10;
const MAX_UPLOAD: usize = 10 * 1024 * 1024;
const PART: usize = 512 * 1024;
/// Pasted pictures that can still be shown without reading them back.
const MAX_PICTURES: usize = 16;

#[derive(Default)]
pub(super) struct DraftFiles {
    pub ready: Vec<ManagementAttachment>,
    /// Pasted pictures on their way to the Host, as upload ID and name.
    uploads: Vec<(String, String)>,
    pictures: Vec<(String, Arc<gpui::Image>)>,
}

/// The kinds of pictures the Host can put into a message.
fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["png", "jpg", "jpeg", "gif", "webp"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

impl DraftFiles {
    pub fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.uploads.is_empty()
    }
    pub fn uploading(&self) -> bool {
        !self.uploads.is_empty()
    }
    fn is_full(&self) -> bool {
        self.ready.len() + self.uploads.len() >= MAX_FILES
    }
    /// Returns false when there is no room left.
    fn add(&mut self, path: &Path) -> bool {
        let text = path.to_string_lossy().into_owned();
        if self
            .ready
            .iter()
            .any(|file| file.path.as_ref() == Some(&text))
        {
            return true;
        }
        if self.is_full() {
            return false;
        }
        self.ready.push(ManagementAttachment {
            name: path
                .file_name()
                .map_or_else(|| text.clone(), |name| name.to_string_lossy().into_owned()),
            path: Some(text),
            id: None,
            image: is_picture(path),
        });
        true
    }
}

/// The parts of a file, with where each begins.
fn parts(bytes: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    bytes
        .chunks(PART)
        .enumerate()
        .map(|(index, part)| (index * PART, part))
}

/// Windows hands screenshots over as bitmaps, which no Agent reads.
fn as_png(picture: &gpui::Image) -> Option<Vec<u8>> {
    let decoded =
        image::load_from_memory_with_format(&picture.bytes, image::ImageFormat::Bmp).ok()?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

fn upload(
    relay: &ManagementRelay,
    chat: &str,
    id: &str,
    name: &str,
    picture: &gpui::Image,
) -> std::io::Result<ManagementAttachment> {
    let converted = (picture.format == gpui::ImageFormat::Bmp)
        .then(|| as_png(picture).ok_or_else(|| std::io::Error::other("Unreadable picture")))
        .transpose()?;
    let bytes = converted.as_deref().unwrap_or(&picture.bytes);
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD {
        return Err(std::io::Error::other("Unsuitable picture size"));
    }
    let mut saved = Value::Null;
    for (offset, part) in parts(bytes) {
        let data = base64::engine::general_purpose::STANDARD.encode(part);
        saved = relay.request(
            "uploadAttachment",
            json!({"managementSessionId":chat,"uploadId":id,"name":name,"offset":offset,"data":data}),
        )?;
    }
    Ok(ManagementAttachment {
        name: saved["name"].as_str().unwrap_or(name).to_owned(),
        path: None,
        id: Some(id.to_owned()),
        image: saved["image"] == true,
    })
}

impl NativeManagementPanel {
    /// An older Host knows nothing of files, tool details and branches.
    pub(super) fn chat_features(&self) -> bool {
        self.view["chatVersion"].as_u64().unwrap_or(0) >= 1
    }

    fn can_attach(&self) -> bool {
        self.chat_features() && self.mode == Mode::Chat && self.view["record"]["archived"] != true
    }

    pub(super) fn attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if !self.can_attach() {
            return;
        }
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get_mut(id)) else {
            return;
        };
        let mut room = true;
        for path in paths {
            room &= local.chat.files.add(path);
        }
        if !room {
            self.error = Some("A message can carry up to 10 files.".into());
        }
        cx.notify();
    }

    /// Files are attached. A folder is only named, as before.
    pub(super) fn drop_paths(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (folders, files): (Vec<_>, Vec<_>) =
            paths.iter().cloned().partition(|path| path.is_dir());
        self.attach_paths(&files, cx);
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        if self.mode != Mode::Chat || self.view["record"]["archived"] == true {
            return;
        }
        let draft = local.draft.clone();
        for folder in folders {
            draft.update(cx, |input, cx| {
                input.insert_at_caret(
                    |before, after| dropped_path_text(&folder, before, after),
                    window,
                    cx,
                );
            });
        }
    }

    pub(super) fn choose_files(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.clone().filter(|_| self.can_attach()) else {
            return;
        };
        let selection = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(chat_text(self.locale, "Attach Files").into()),
        });
        cx.spawn(async move |owner, cx| {
            if let Ok(Ok(Some(paths))) = selection.await {
                let _ = owner.update(cx, |panel, cx| {
                    if panel.selected.as_ref() == Some(&chat) {
                        panel.attach_paths(&paths, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Whether the clipboard held something to attach. Text always wins,
    /// because office programs offer a picture of it as well.
    pub(super) fn paste_files(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_attach() {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let mut paths = Vec::new();
        let mut picture = None;
        for entry in item.into_entries() {
            match entry {
                gpui::ClipboardEntry::String(text) if !text.text().is_empty() => return false,
                gpui::ClipboardEntry::ExternalPaths(files) => {
                    paths.extend(files.paths().iter().filter(|path| path.is_file()).cloned())
                }
                gpui::ClipboardEntry::Image(image) => picture = Some(image),
                _ => {}
            }
        }
        if !paths.is_empty() {
            self.attach_paths(&paths, cx);
            return true;
        }
        let Some(picture) = picture else {
            return false;
        };
        self.upload_picture(picture, cx);
        true
    }

    pub(super) fn upload_picture(&mut self, picture: gpui::Image, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.clone() else {
            return;
        };
        let Some(local) = self.local.get_mut(&chat) else {
            return;
        };
        let files = &mut local.chat.files;
        if files.is_full() {
            self.error = Some("A message can carry up to 10 files.".into());
            return cx.notify();
        }
        let id = uuid::Uuid::new_v4().to_string();
        let extension = match picture.format {
            gpui::ImageFormat::Bmp => "png",
            format => format.extension(),
        };
        let name = format!(
            "{} {}.{extension}",
            chat_text(self.locale, "Pasted Picture"),
            files.pictures.len() + 1
        );
        let picture = Arc::new(picture);
        files.uploads.push((id.clone(), name.clone()));
        files.pictures.push((id.clone(), picture.clone()));
        if files.pictures.len() > MAX_PICTURES {
            files.pictures.remove(0);
        }
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let (target, upload_id) = (chat.clone(), id.clone());
            let result = cx
                .background_spawn(
                    async move { upload(&relay, &target, &upload_id, &name, &picture) },
                )
                .await;
            let _ = owner.update(cx, |panel, cx| {
                let Some(local) = panel.local.get_mut(&chat) else {
                    return;
                };
                let files = &mut local.chat.files;
                // Removed while it was on its way.
                let Some(at) = files.uploads.iter().position(|(known, _)| *known == id) else {
                    return;
                };
                files.uploads.remove(at);
                match result {
                    Ok(file) => files.ready.push(file),
                    Err(_) => {
                        panel.error = Some("The picture could not be attached.".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn thumbnail(
        &self,
        chat: &ChatState,
        file: &ManagementAttachment,
        size: f32,
    ) -> Option<gpui::AnyElement> {
        let known = file.id.as_ref().and_then(|id| {
            let pictures = &chat.files.pictures;
            Some(pictures.iter().find(|(known, _)| known == id)?.1.clone())
        });
        let picture = match (known, &file.path) {
            (Some(picture), _) => gpui::img(picture),
            (None, Some(path)) if file.image => gpui::img(PathBuf::from(path)),
            _ => return None,
        };
        Some(
            picture
                .size(px(size))
                .flex_shrink_0()
                .rounded_md()
                .object_fit(gpui::ObjectFit::Cover)
                .with_fallback(move || {
                    div()
                        .size(px(size))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(UiIcon::FileMedia, 16., MUTED))
                        .into_any_element()
                })
                .into_any_element(),
        )
    }

    fn chip(
        &self,
        id: String,
        picture: Option<gpui::AnyElement>,
        name: String,
        tooltip: String,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(gpui::SharedString::from(id))
            .flex()
            .items_center()
            .gap_1()
            .max_w(px(220.))
            .min_h(px(30.))
            .px_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(TOOLBAR))
            .text_xs()
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .children(picture)
            .child(div().min_w_0().truncate().child(name))
    }

    /// What the draft carries, above its text.
    pub(super) fn draft_files(
        &self,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let files = &local.chat.files;
        if files.is_empty() {
            return None;
        }
        let links_only = self.view["live"]["imagesSupported"] == false
            && matches!(self.phase(), "ready" | "running" | "queued" | "cancelling");
        let mut row = div().flex().flex_wrap().gap_1();
        for (index, file) in files.ready.iter().enumerate() {
            let mut tooltip = file.path.clone().unwrap_or_else(|| file.name.clone());
            if file.image && links_only {
                let note = "This Agent does not take pictures, so it gets a link to the file.";
                tooltip = format!("{tooltip}\n{}", chat_text(self.locale, note));
            }
            let chip = self.chip(
                format!("management-file-{index}"),
                self.thumbnail(&local.chat, file, 32.),
                file.name.clone(),
                tooltip,
            );
            row = row.child(
                chip.child(
                    icon_button(
                        gpui::SharedString::from(format!("management-file-remove-{index}")),
                        UiIcon::Close,
                        chat_text(self.locale, "Remove Attachment"),
                        false,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        let id = panel.selected.clone();
                        if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                            if index < local.chat.files.ready.len() {
                                local.chat.files.ready.remove(index);
                            }
                        }
                        cx.notify();
                    })),
                ),
            );
        }
        for (id, name) in &files.uploads {
            let label = chat_template(self.locale, "Attaching {name}…", "name", name);
            row = row.child(self.chip(
                format!("management-upload-{id}"),
                None,
                label.clone(),
                label,
            ));
        }
        Some(row)
    }

    /// What a sent message carried.
    pub(super) fn sent_files(
        &self,
        id: &str,
        key: &str,
        files: &[ManagementAttachment],
    ) -> Option<gpui::Div> {
        let chat = &self.local.get(id)?.chat;
        if files.is_empty() {
            return None;
        }
        let items =
            files
                .iter()
                .enumerate()
                .map(|(index, file)| match self.thumbnail(chat, file, 72.) {
                    Some(picture) => {
                        let name = file.name.clone();
                        div()
                            .id(gpui::SharedString::from(format!("{key}-file-{index}")))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(name.clone())
                                    .build(window, cx)
                            })
                            .child(picture)
                            .into_any_element()
                    }
                    None => self
                        .chip(
                            format!("{key}-file-{index}"),
                            None,
                            file.name.clone(),
                            file.path.clone().unwrap_or_else(|| file.name.clone()),
                        )
                        .into_any_element(),
                });
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(items.collect::<Vec<_>>()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_bot_chat_files_are_named_once_and_limited() {
        let mut files = DraftFiles::default();
        assert!(files.is_empty() && !files.uploading());
        assert!(files.add(Path::new("dir/Shot.PNG")) && files.add(Path::new("dir/Shot.PNG")));
        assert_eq!(files.ready.len(), 1);
        assert_eq!(files.ready[0].name, "Shot.PNG");
        assert!(files.ready[0].image);
        for index in 1..MAX_FILES {
            assert!(files.add(Path::new(&format!("dir/{index}.txt"))));
        }
        assert!(!files.ready[1].image);
        assert!(!files.add(Path::new("dir/more.txt")));
        assert!(files.add(Path::new("dir/1.txt")), "already there");
    }

    #[test]
    fn management_bot_chat_uploads_in_ordered_bounded_parts() {
        let bytes = vec![7; PART * 2 + 3];
        let found = parts(&bytes)
            .map(|(offset, part)| (offset, part.len()))
            .collect::<Vec<_>>();
        assert_eq!(found, [(0, PART), (PART, PART), (PART * 2, 3)]);
    }

    #[test]
    fn management_bot_chat_bitmaps_become_png() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 3)
            .write_to(&mut bytes, image::ImageFormat::Bmp)
            .unwrap();
        let picture = gpui::Image::from_bytes(gpui::ImageFormat::Bmp, bytes.into_inner());
        let png = as_png(&picture).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }
}
