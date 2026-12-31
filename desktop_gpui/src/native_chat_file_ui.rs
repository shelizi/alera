//! Files of chat messages in tabs beside the chat. They only show, are not
//! saved, and cover the workspace like the chat does.
use super::*;
use crate::editor_ui::{ensure_kit_grammars, kit_language, KitEditorState};
use crate::native_chat_file_spot_ui::ChatFileSpot;
use crate::native_chat_review_ui::ChatReview;
use crate::native_markdown_preview_ui::{MarkdownPreview, PreviewEvent};
use alera_gpui_desktop::{
    chat_file_kind::{look_at, runs, ChatFile},
    native_i18n::management_tr,
    workbench_toast::ToastTone,
};

const ZOOM: std::ops::RangeInclusive<f32> = 0.5..=12.;
const ZOOM_STEP: f32 = 1.25;

/// A file that a message names, or a picture that only this app has so far.
#[derive(Clone)]
pub(crate) struct ChatFileLink {
    pub name: String,
    pub path: Option<PathBuf>,
    pub picture: Option<Arc<gpui::Image>>,
    /// Where a name in the words leads. The open worktree then stays.
    pub spot: Option<ChatFileSpot>,
}

pub(crate) enum Shown {
    Picture(gpui::ImageSource),
    Text(Entity<KitEditorState>),
    Document(Entity<MarkdownPreview>),
}

pub(crate) struct ChatFileView {
    pub(crate) link: ChatFileLink,
    pub(crate) shown: Shown,
    /// Waits until the text has a place on the screen.
    pub(crate) line: Option<usize>,
    /// Lines below it are in view already.
    pub(crate) made_room: bool,
    cut: bool,
    locale: UiLocale,
    zoom: f32,
    moved: gpui::Point<gpui::Pixels>,
    drag: Option<gpui::Point<gpui::Pixels>>,
}

#[derive(Default)]
pub(crate) struct ChatFiles {
    pub(crate) tabs: Vec<(u64, Entity<ChatFileView>)>,
    /// Worktrees looked at. They count with the files.
    pub(crate) reviews: Vec<(u64, Entity<ChatReview>)>,
    next: u64,
}

impl ChatFiles {
    pub(crate) fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(crate) fn clear(&mut self) {
        self.tabs.clear();
        self.reviews.clear();
    }

    pub(crate) fn view(&self, id: u64) -> Option<gpui::AnyView> {
        let file = self.tabs.iter().find(|(known, _)| *known == id);
        let review = self.reviews.iter().find(|(known, _)| *known == id);
        file.map(|(_, view)| view.clone().into()).or(review.map(|(_, view)| view.clone().into()))
    }
}

impl ChatFileLink {
    fn same(&self, other: &Self) -> bool {
        match (&self.path, &other.path) {
            (Some(one), Some(other)) => one == other,
            (None, None) => match (&self.picture, &other.picture) {
                (Some(one), Some(other)) => Arc::ptr_eq(one, other),
                _ => false,
            },
            _ => false,
        }
    }
}

impl ChatFileView {
    fn zoom_by(&mut self, by: f32, cx: &mut Context<Self>) {
        let next = (self.zoom * by).clamp(*ZOOM.start(), *ZOOM.end());
        // The middle of the view stays where it is.
        self.moved = self.moved * (next / self.zoom);
        self.zoom = next;
        cx.notify();
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.zoom = 1.;
        self.moved = Default::default();
        cx.notify();
    }

    fn picture(&self, source: gpui::ImageSource, cx: &mut Context<Self>) -> gpui::AnyElement {
        let failed = management_tr(self.locale, "The picture could not be shown.");
        let inset = gpui::relative((1. - self.zoom) / 2.);
        let picture = gpui::img(source)
            .size_full()
            .object_fit(gpui::ObjectFit::Contain)
            .with_fallback(move || {
                let note = div().text_sm().text_color(rgb(MUTED)).child(failed.clone());
                div().size_full().flex().items_center().justify_center().child(note).into_any_element()
            });
        let placed = div()
            .absolute()
            .left(inset)
            .top(inset)
            .w(gpui::relative(self.zoom))
            .h(gpui::relative(self.zoom))
            .child(picture);
        let moved = div()
            .absolute()
            .left(self.moved.x)
            .top(self.moved.y)
            .size_full()
            .child(placed);
        div()
            .id("chat-file-picture")
            .relative()
            .flex_1()
            .min_h_0()
            .m_2()
            .overflow_hidden()
            .cursor(match self.drag {
                Some(_) => gpui::CursorStyle::ClosedHand,
                None => gpui::CursorStyle::OpenHand,
            })
            .on_scroll_wheel(cx.listener(|view, event: &gpui::ScrollWheelEvent, _, cx| {
                let by = f32::from(event.delta.pixel_delta(px(20.)).y);
                if by != 0. {
                    view.zoom_by(if by > 0. { ZOOM_STEP } else { 1. / ZOOM_STEP }, cx);
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|view, event: &gpui::MouseDownEvent, _, cx| {
                    view.drag = Some(event.position - view.moved);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|view, event: &gpui::MouseMoveEvent, _, cx| {
                let Some(from) = view.drag else {
                    return;
                };
                if event.pressed_button == Some(gpui::MouseButton::Left) {
                    view.moved = event.position - from;
                } else {
                    view.drag = None;
                }
                cx.notify();
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    view.drag = None;
                    cx.notify();
                }),
            )
            .child(moved)
            .into_any_element()
    }
}

impl gpui::Render for ChatFileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.go_to_line(window, cx);
        let locale = self.locale;
        let words = |source| management_tr(locale, source);
        let zooms = matches!(self.shown, Shown::Picture(_));
        let tool = |id: &'static str, kind, label| {
            native_components::icon_button(id, kind, management_tr(locale, label), false)
        };
        let place = self.link.path.clone().unwrap_or_else(|| self.link.name.clone().into());
        let note = div().flex_shrink_0().text_xs().text_color(rgb(MUTED));
        let open = self.link.path.clone().map(|path| {
            let runs = runs(&path);
            let label = if runs { "Show in Folder" } else { "Open With Default App" };
            tool("chat-file-open", UiIcon::External, label).on_click(cx.listener(
                move |_, _, _, cx| {
                    if runs {
                        cx.reveal_path(&path);
                    } else {
                        cx.open_with_system(&path);
                    }
                },
            ))
        });
        let bar = div()
            .h(px(EDITOR_TOOLBAR_HEIGHT))
            .flex_shrink_0()
            .px_3()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(BORDER))
            .children(self.spot_label())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(place.to_string_lossy().into_owned()),
            )
            .when(self.cut, |bar| {
                bar.child(note.child(words("Only the first part of this file is shown.")))
            })
            .when(zooms, |bar| {
                let percent = format!("{:.0}%", self.zoom * 100.);
                bar.child(
                    tool("chat-file-out", UiIcon::GitUnstage, "Zoom Out")
                        .on_click(cx.listener(|view, _, _, cx| view.zoom_by(1. / ZOOM_STEP, cx))),
                )
                .child(div().flex_shrink_0().text_xs().text_color(rgb(MUTED)).child(percent))
                .child(
                    tool("chat-file-in", UiIcon::GitStage, "Zoom In")
                        .on_click(cx.listener(|view, _, _, cx| view.zoom_by(ZOOM_STEP, cx))),
                )
                .child(
                    tool("chat-file-fit", UiIcon::Maximize, "Fit to Window")
                        .on_click(cx.listener(|view, _, _, cx| view.fit(cx))),
                )
            })
            .children(open);
        let body = match &self.shown {
            Shown::Picture(source) => self.picture(source.clone(), cx),
            Shown::Document(view) => {
                div().flex_1().min_h_0().min_w_0().child(view.clone()).into_any_element()
            }
            Shown::Text(state) => div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .font_family("JetBrains Mono")
                .text_sm()
                .child(
                    gpui_kit::component::input::Editor::new(state)
                        .h(gpui::relative(1.))
                        .appearance(false)
                        .bordered(false)
                        .readonly(true),
                )
                .into_any_element(),
        };
        div().size_full().min_w_0().flex().flex_col().bg(rgb(BG)).child(bar).child(body)
    }
}

impl Workbench {
    /// A click on a file of a message, from any window with the chat.
    pub(crate) fn open_chat_file(&mut self, link: ChatFileLink, cx: &mut Context<Self>) {
        let Some(window) = self.main_window_handle() else {
            return;
        };
        let open = self.model.root().to_path_buf();
        let stays = link.spot.is_some();
        let mut roots = vec![open.clone()];
        let known = self.runtime_catalog.iter().flat_map(|catalog| &catalog.workspaces);
        roots.extend(known.filter(|one| !one.is_archived).map(|one| one.path.clone()));
        cx.spawn(async move |view, cx| {
            // What this app has itself needs no file.
            let path = link.path.clone().filter(|_| link.picture.is_none());
            let (found, home) = cx
                .background_spawn(async move {
                    let Some(path) = path else {
                        return (ChatFile::Picture, None);
                    };
                    let found = look_at(&path);
                    // Pictures have no tab in the workspace.
                    let home = matches!(found, ChatFile::Text { .. } | ChatFile::Document { .. })
                        .then(|| home_of(&path, roots))
                        .flatten()
                        .filter(|(root, _)| !stays || *root == open);
                    (found, home)
                })
                .await;
            let _ = window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| view.show_chat_file(link, found, home, window, cx))
            });
        })
        .detach();
    }

    pub(crate) fn show_chat_file(
        &mut self,
        link: ChatFileLink,
        found: ChatFile,
        home: Option<(PathBuf, PathBuf)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line = link.spot.as_ref().and_then(|spot| spot.line);
        if let Some((root, path)) = home {
            if self.show_in_worktree(root, &path, line, window, cx) {
                return;
            }
        }
        let found = match found {
            // Only the source has lines.
            ChatFile::Document { text, cut } if line.is_some() => ChatFile::Text { text, cut },
            found => found,
        };
        let path = link.path.clone();
        let (shown, cut) = match (found, path) {
            (ChatFile::Picture, path) => match (link.picture.clone(), path) {
                (Some(picture), _) => (Shown::Picture(picture.into()), false),
                (None, Some(path)) => (Shown::Picture(path.into()), false),
                _ => return,
            },
            (ChatFile::Text { text, cut }, path) => {
                (Shown::Text(text_view(text, path.as_deref(), window, cx)), cut)
            }
            (ChatFile::Document { text, cut }, Some(path)) => {
                (Shown::Document(self.document_view(text, &path, link.spot.clone(), cx)), cut)
            }
            (ChatFile::Missing, _) => {
                let gone = management_tr(self.settings_menu_locale, "The file is no longer there.");
                return self.show_toast(ToastTone::Error, gone, cx);
            }
            (ChatFile::Program, Some(path)) => return cx.reveal_path(&path),
            (ChatFile::Other, Some(path)) => return cx.open_with_system(&path),
            _ => return,
        };
        let files = &mut self.chat_files;
        let known = files.tabs.iter().find(|(_, view)| view.read(cx).link.same(&link));
        let id = match known.map(|(id, view)| (*id, view.clone())) {
            Some((id, view)) => {
                view.update(cx, |view, cx| {
                    // The file may have changed since.
                    (view.shown, view.cut, view.line) = (shown, cut, line);
                    view.made_room = false;
                    if link.spot.is_some() {
                        view.link = link;
                    }
                    cx.notify();
                });
                id
            }
            None => {
                let (id, locale) = (files.next_id(), self.settings_menu_locale);
                let view = cx.new(|_| ChatFileView {
                    link,
                    shown,
                    line,
                    made_room: false,
                    cut,
                    locale,
                    zoom: 1.,
                    moved: Default::default(),
                    drag: None,
                });
                files.tabs.push((id, view));
                id
            }
        };
        self.show_chat_file_tab(id, cx);
    }

    /// False when it has to be shown beside the chat instead.
    fn show_in_worktree(
        &mut self,
        root: PathBuf,
        path: &Path,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.model.root() != root {
            self.switch_workspace_without_terminal(root.clone(), cx);
        }
        let markdown = alera_gpui_desktop::markdown_references::is_markdown_path(path);
        if self.model.root() != root
            || !markdown && self.model.external_open_reason(path).is_some()
        {
            return false;
        }
        self.uncover_workspace();
        self.global_agent_maximized = false;
        match line {
            Some(line) => self.open_source_at_line(path, line, window, cx),
            None => self.open_explorer_file_in_alera(path, window, cx),
        }
        true
    }

    fn document_view(
        &mut self,
        text: String,
        path: &Path,
        spot: Option<ChatFileSpot>,
        cx: &mut Context<Self>,
    ) -> Entity<MarkdownPreview> {
        let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let name = path.file_name().unwrap_or_default().into();
        let locale = self.settings_menu_locale;
        let shown = cx.new(|cx| {
            let mut shown = MarkdownPreview::new(folder.clone(), name, locale, cx);
            shown.show_text(text, cx);
            shown
        });
        cx.subscribe(&shown, move |view, _, event: &PreviewEvent, cx| match event {
            PreviewEvent::OpenSource => {}
            PreviewEvent::OpenReference(reference) => {
                let path = folder.join(&reference.path);
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let spot = spot.clone().map(|spot| ChatFileSpot { line: None, ..spot });
                view.open_chat_file(ChatFileLink { name, path: Some(path), picture: None, spot }, cx);
            }
            PreviewEvent::OpenWebPreview(url) => {
                view.open_web_preview_url(url, view.mixed_panes.focused_pane(), cx);
            }
            PreviewEvent::Message { text, error } => {
                let tone = if *error { ToastTone::Error } else { ToastTone::Success };
                view.show_toast(tone, tr(view.settings_menu_locale, text), cx);
            }
        })
        .detach();
        shown
    }

    pub(crate) fn show_chat_file_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        self.bot_tabs.state.visible = true;
        self.bot_tabs.state.file = Some(id);
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        // The worktree goes on while the tab is not shown.
        if let Some((_, review)) = self.chat_files.reviews.iter().find(|(known, _)| *known == id) {
            review.update(cx, |review, cx| review.load(cx));
        }
        cx.notify();
    }

    pub(crate) fn close_chat_file(&mut self, id: u64, cx: &mut Context<Self>) {
        let shown = self.shown_chat_file() == Some(id);
        self.chat_files.tabs.retain(|(known, _)| *known != id);
        self.chat_files.reviews.retain(|(known, _)| *known != id);
        let back = self.shown_places.leave_preview(id);
        if shown {
            match back {
                Some(place) => self.go_back_to(place, cx),
                None => self.uncover_workspace(),
            }
        }
        cx.notify();
    }

    pub(crate) fn shown_chat_file(&self) -> Option<u64> {
        self.bot_tabs.state.file.filter(|_| self.bot_chat_visible())
    }

    fn go_back_to(&mut self, place: Place<WorkbenchTabIdentity>, cx: &mut Context<Self>) {
        match place {
            Place::Chat => {
                self.bot_tabs.state.visible = true;
                self.bot_tabs.state.file = None;
            }
            Place::Preview(id) => self.show_chat_file_tab(id, cx),
            Place::Tab(_) => self.uncover_workspace(),
        }
    }

    /// Before each drawing: remembers what is shown, and goes back when the tab
    /// that was shown is closed.
    pub(crate) fn follow_shown_place(&mut self, cx: &mut Context<Self>) {
        if self.global_agent_maximized {
            return;
        }
        let shown = match (self.bot_chat_visible(), self.shown_chat_file()) {
            (_, Some(id)) => Some(Place::Preview(id)),
            (true, None) => Some(Place::Chat),
            _ => {
                let pane = self.mixed_panes.focused_pane();
                self.mixed_panes.active_in(pane).cloned().map(Place::Tab)
            }
        };
        let tabs = self.mixed_tabs.entries();
        let exists = |id: &WorkbenchTabIdentity| tabs.iter().any(|tab| tab.identity == *id);
        if let Some(place) = self.shown_places.follow(shown, exists) {
            self.go_back_to(place, cx);
        }
    }

    pub(crate) fn chat_tab_chip(
        &self,
        id: u64,
        selected: bool,
        kind: UiIcon,
        name: String,
        tooltip: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let color = if selected { TEXT } else { MUTED };
        native_components::tab_chip_shell(("chat-file-tab", id), selected)
            .flex_shrink_0()
            .gap_1()
            .cursor_pointer()
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .child(icon(kind, 14., color).flex_shrink_0())
            .child(div().max_w(px(140.)).truncate().text_sm().text_color(rgb(color)).child(name))
            .child(
                native_components::icon_button(
                    ("chat-file-close", id),
                    UiIcon::Close,
                    tr(self.settings_menu_locale, "Close Tab"),
                    false,
                )
                .xsmall()
                .on_click(cx.listener(move |view, _, _, cx| {
                    cx.stop_propagation();
                    view.close_chat_file(id, cx);
                })),
            )
            .on_mouse_up(
                gpui::MouseButton::Middle,
                cx.listener(move |view, _, _, cx| view.close_chat_file(id, cx)),
            )
            .on_click(cx.listener(move |view, _, _, cx| view.show_chat_file_tab(id, cx)))
            .into_any_element()
    }

    pub(crate) fn chat_file_tabs(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let tabs = &self.chat_files.tabs;
        if tabs.is_empty() && self.chat_files.reviews.is_empty() {
            return None;
        }
        let shown = self.shown_chat_file();
        let row = tabs.iter().map(|(id, view)| {
            let id = *id;
            let link = &view.read(cx).link;
            let place = link.path.as_ref().map(|path| path.to_string_lossy().into_owned());
            let place = place.unwrap_or_else(|| link.name.clone());
            let place = match &link.spot {
                Some(spot) => format!("{}\n{place}", spot.place),
                None => place,
            };
            (id, link.name.clone(), place)
        });
        let row = row.collect::<Vec<_>>().into_iter().map(|(id, name, place)| {
            self.chat_tab_chip(id, shown == Some(id), UiIcon::Visible, name, place, cx)
        });
        let mut row = row.collect::<Vec<_>>();
        row.extend(self.chat_review_tabs(cx));
        Some(
            div()
                .id("chat-file-tabs")
                .max_w(px(360.))
                .flex()
                .items_center()
                .overflow_x_scroll()
                .children(row)
                .into_any_element(),
        )
    }
}

/// The innermost of the known worktrees, and the file as it is called there.
fn home_of(path: &Path, roots: Vec<PathBuf>) -> Option<(PathBuf, PathBuf)> {
    let path = dunce::canonicalize(path).ok()?;
    let roots = roots.into_iter().filter_map(|root| dunce::canonicalize(root).ok());
    let root = roots.filter(|root| path.starts_with(root));
    let root = root.max_by_key(|root| root.components().count())?;
    Some((root, path))
}

fn text_view(
    text: String,
    path: Option<&Path>,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) -> Entity<KitEditorState> {
    ensure_kit_grammars();
    let language = kit_language(path);
    cx.new(|cx| {
        let state = KitEditorState::new(window, cx)
            .line_number(true)
            .soft_wrap(true)
            .default_value(text);
        match language {
            Some(language) => state.language(language),
            None => state,
        }
    })
}
