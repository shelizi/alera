//! Files and pictures that go with a message: chosen, dropped or pasted.
use super::{management_center::ManagementAttachment, *};
use super::center_tabs::BotChatEvent;
use crate::native_chat_file_ui::ChatFileLink;
use alera_gpui_desktop::{chat_file_kind::is_picture_path, management_bot_tabs::dropped_path_text};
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

const FULL: &str = "A message can carry up to 10 files.";
const NOT_ATTACHED: &str = "The picture could not be attached.";

/// The message that files are added to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FilesOf {
    Chat(String),
    Room,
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
    fn picture(&self, id: &str) -> Option<Arc<gpui::Image>> {
        let mut known = self.pictures.iter();
        known.find(|(known, _)| known == id).map(|(_, picture)| picture.clone())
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

fn upload(
    relay: &ManagementRelay,
    chat: &str,
    id: &str,
    name: &str,
    picture: &gpui::Image,
) -> std::io::Result<ManagementAttachment> {
    let converted = (picture.format == gpui::ImageFormat::Bmp)
        .then(|| {
            crate::pasted_picture::as_png(picture)
                .ok_or_else(|| std::io::Error::other("Unreadable picture"))
        })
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

    /// The message being written, unless it takes no files.
    fn files_target(&self) -> Option<FilesOf> {
        if self.mode != Mode::Chat {
            return None;
        }
        if self.in_room() {
            return self.room_can("attachments").then_some(FilesOf::Room);
        }
        let open = self.chat_features() && self.view["record"]["archived"] != true;
        self.selected.clone().filter(|_| open).map(FilesOf::Chat)
    }

    fn files_of(&mut self, target: &FilesOf) -> Option<&mut DraftFiles> {
        match target {
            FilesOf::Chat(id) => Some(&mut self.local.get_mut(id)?.chat.files),
            FilesOf::Room => Some(&mut self.rooms.files),
        }
    }

    fn files_failed(&mut self, target: &FilesOf, problem: &'static str) {
        match target {
            FilesOf::Chat(_) => self.error = Some(problem.into()),
            FilesOf::Room => self.rooms.error = Some(problem),
        }
    }

    pub(super) fn attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let Some(target) = self.files_target() else {
            return;
        };
        let Some(files) = self.files_of(&target) else {
            return;
        };
        let mut room = true;
        for path in paths {
            room &= files.add(path);
        }
        if !room {
            self.files_failed(&target, FULL);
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
        // An older Host takes no files in the group chat.
        let named = self.in_room() && self.files_target().is_none();
        let (folders, files): (Vec<_>, Vec<_>) = paths
            .iter()
            .cloned()
            .partition(|path| named || path.is_dir());
        self.attach_paths(&files, cx);
        self.write_paths(&folders, window, cx);
    }

    /// Only names them, in the message being written.
    pub(super) fn write_paths(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = if self.in_room() {
            self.room_draft()
        } else {
            let local = self.selected.as_ref().and_then(|id| self.local.get(id));
            let open = self.view["record"]["archived"] != true;
            local.filter(|_| open).map(|local| &local.draft)
        };
        let Some(draft) = draft.cloned().filter(|_| self.mode == Mode::Chat) else {
            return;
        };
        for path in paths {
            draft.update(cx, |input, cx| {
                input.insert_at_caret(
                    |before, after| dropped_path_text(path, before, after),
                    window,
                    cx,
                );
            });
        }
    }

    pub(super) fn choose_files(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.files_target() else {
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
                    if panel.files_target().as_ref() == Some(&target) {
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
        if self.files_target().is_none() {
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
        let target = match self.in_room() {
            true => FilesOf::Room,
            false => match self.selected.clone() {
                Some(id) => FilesOf::Chat(id),
                None => return,
            },
        };
        let chat = match &target {
            FilesOf::Chat(id) => Some(id.clone()),
            FilesOf::Room => self.room_upload_chat(),
        };
        let Some(chat) = chat else {
            self.files_failed(&target, NOT_ATTACHED);
            return cx.notify();
        };
        let locale = self.locale;
        let Some(files) = self.files_of(&target) else {
            return;
        };
        if files.is_full() {
            self.files_failed(&target, FULL);
            return cx.notify();
        }
        let id = uuid::Uuid::new_v4().to_string();
        let extension = match picture.format {
            gpui::ImageFormat::Bmp => "png",
            format => format.extension(),
        };
        let name = format!(
            "{} {}.{extension}",
            chat_text(locale, "Pasted Picture"),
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
            let upload_id = id.clone();
            let result = cx
                .background_spawn(
                    async move { upload(&relay, &chat, &upload_id, &name, &picture) },
                )
                .await;
            let _ = owner.update(cx, |panel, cx| {
                let Some(files) = panel.files_of(&target) else {
                    return;
                };
                // Removed while it was on its way.
                let Some(at) = files.uploads.iter().position(|(known, _)| *known == id) else {
                    return;
                };
                files.uploads.remove(at);
                match result {
                    Ok(file) => files.ready.push(file),
                    Err(_) => panel.files_failed(&target, NOT_ATTACHED),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn thumbnail(
        &self,
        files: &DraftFiles,
        file: &ManagementAttachment,
        size: f32,
    ) -> Option<gpui::AnyElement> {
        let known = file.id.as_ref().and_then(|id| files.picture(id));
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
        files: &DraftFiles,
        links_only: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if files.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap_1();
        for (index, file) in files.ready.iter().enumerate() {
            let mut tooltip = file.path.clone().unwrap_or_else(|| file.name.clone());
            if file.image && links_only {
                let note = "This Agent does not take pictures, so it gets a link to the file.";
                tooltip = format!("{tooltip}\n{}", chat_text(self.locale, note));
            }
            let chip = self.chip(
                format!("management-file-{index}"),
                self.thumbnail(files, file, 32.),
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
                        let target = match panel.in_room() {
                            true => Some(FilesOf::Room),
                            false => panel.selected.clone().map(FilesOf::Chat),
                        };
                        if let Some(files) = target.and_then(|target| panel.files_of(&target)) {
                            if index < files.ready.len() {
                                files.ready.remove(index);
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

    /// What a sent message carried. A picture is shown whole, everything else
    /// is named, and a click shows more of both.
    pub(super) fn sent_files(
        &self,
        known: &DraftFiles,
        key: &str,
        files: &[ManagementAttachment],
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if files.is_empty() {
            return None;
        }
        let mut row = div().min_w_0().max_w_full().flex().flex_wrap().items_start().gap_1();
        for (index, file) in files.iter().enumerate() {
            let id = format!("{key}-file-{index}");
            let picture = file.id.as_ref().and_then(|id| known.picture(id));
            let path = file.path.as_ref().map(PathBuf::from);
            let link = ChatFileLink {
                name: file.name.clone(),
                path: path.clone(),
                picture: picture.clone(),
            };
            let tooltip = file.path.clone().unwrap_or_else(|| file.name.clone());
            let shown = path.filter(|path| file.image || is_picture_path(path));
            let shown = match (picture, shown) {
                (Some(picture), _) => Some(InlinePicture::Known(picture)),
                (None, Some(path)) => Some(InlinePicture::File(path)),
                _ => None,
            };
            let opens = link.path.is_some() || link.picture.is_some();
            let item = match shown {
                Some(picture) => div()
                    .id(gpui::SharedString::from(id))
                    .min_w_0()
                    .max_w_full()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                            .build(window, cx)
                    })
                    .child(picture),
                None => {
                    let kind = icon(UiIcon::File, 14., MUTED).flex_shrink_0().into_any_element();
                    self.chip(id, Some(kind), file.name.clone(), tooltip)
                }
            };
            row = row.child(item.when(opens, |item| {
                item.cursor_pointer().on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(BotChatEvent::OpenFile(link.clone()));
                }))
            }));
        }
        Some(row)
    }
}

/// A picture in a message, as large as it is but never higher than this.
const INLINE_HEIGHT: f32 = 240.;

#[derive(IntoElement)]
enum InlinePicture {
    Known(Arc<gpui::Image>),
    File(PathBuf),
}

impl gpui::RenderOnce for InlinePicture {
    fn render(self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let note = || {
            div()
                .size(px(72.))
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(UiIcon::FileMedia, 16., MUTED))
                .into_any_element()
        };
        let decoded = match &self {
            Self::Known(picture) => picture.clone().use_render_image(window, cx),
            Self::File(path) => {
                let file = gpui::Resource::Path(path.clone().into());
                window
                    .use_asset::<gpui::ImgResourceLoader>(&file, cx)
                    .and_then(Result::ok)
            }
        };
        let Some(decoded) = decoded else {
            return note();
        };
        let size = decoded.size(0);
        let (width, height) = (size.width.0 as f32, size.height.0 as f32);
        if width < 1. || height < 1. {
            return note();
        }
        let scale = (INLINE_HEIGHT / height).min(1.);
        gpui::img(decoded)
            .w(px(width * scale))
            .h(px(height * scale))
            .max_w_full()
            .rounded_md()
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element()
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
        let png = crate::pasted_picture::as_png(&picture).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }
}
