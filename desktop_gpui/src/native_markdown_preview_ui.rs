//! Markdown and Mermaid preview tabs, matching Classic's Markdown viewer.
//! A preview only reads: the editor or the disk stays the owner of the text.
use super::*;
use alera_gpui_desktop::markdown_preview as rules;
use alera_gpui_desktop::markdown_preview::MarkdownReference;
use alera_gpui_desktop::visual_tokens::{ACTIVE, AGENT_BLOCKED, SECTION_HEADER_HEIGHT};
use alera_gpui_desktop::workbench_tabs::WorkbenchTabKind;
use alera_gpui_desktop::editor::same_editor_path;
use gpui::{img, ClipboardItem, EventEmitter, FocusHandle, Image, ImageFormat, ImageSource, ObjectFit, StyledImage as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::text::{
    markdown_ast, MarkdownExtensions, MarkdownNode, RangeHighlight, TextView, TextViewState,
};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, WindowExt as _};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Mutex;

actions!(alera_markdown_preview, [FindInPreview, CloseFind, FindNextInPreview, FindPreviousInPreview, CopyPreviewFormatted]);

/// Wait for a pause in typing before the preview is parsed again.
const LIVE_DELAY: Duration = Duration::from_millis(150);
const MAX_DIAGRAM_HEIGHT: f32 = 640.0;
const MAX_PREVIEW_TABS: usize = 16;
const DIAGRAM: &str = "alera-mermaid";

pub(super) fn bind_preview_keys(cx: &mut App) {
    const PREVIEW: Option<&str> = Some("AleraMarkdownPreview");
    const FIND: Option<&str> = Some("AleraMarkdownPreviewFind");
    cx.bind_keys([
        KeyBinding::new("ctrl-f", FindInPreview, PREVIEW),
        KeyBinding::new("cmd-f", FindInPreview, PREVIEW),
        KeyBinding::new("ctrl-shift-c", CopyPreviewFormatted, PREVIEW),
        KeyBinding::new("cmd-shift-c", CopyPreviewFormatted, PREVIEW),
        KeyBinding::new("f3", FindNextInPreview, PREVIEW),
        KeyBinding::new("shift-f3", FindPreviousInPreview, PREVIEW),
        KeyBinding::new("escape", CloseFind, FIND),
    ]);
}

pub(super) enum PreviewEvent {
    OpenSource,
    OpenReference(MarkdownReference),
    Message { text: &'static str, error: bool },
}

/// `Err` holds a diagram that cannot be drawn.
type Diagrams = Arc<Mutex<HashMap<String, Result<Arc<Image>, String>>>>;

struct FindBar {
    input: Entity<InputState>,
    hits: Vec<Range<usize>>,
    selected: usize,
    /// The query and text that `hits` belong to.
    searched: (String, String),
    _subscription: gpui::Subscription,
}

pub(super) struct MarkdownPreview {
    root: PathBuf,
    relative: PathBuf,
    locale: UiLocale,
    /// The document as the editor or the disk holds it.
    source: Option<String>,
    live: bool,
    /// A section shown in a dialog has no file bar.
    embedded: bool,
    error: Option<&'static str>,
    loading: bool,
    request: u64,
    view: Entity<TextViewState>,
    diagrams: Diagrams,
    extensions: MarkdownExtensions,
    find: Option<FindBar>,
    fragment: Option<String>,
    focus: FocusHandle,
    _observer: gpui::Subscription,
}

impl EventEmitter<PreviewEvent> for MarkdownPreview {}

impl Focusable for MarkdownPreview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn message_for(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "File not found",
        std::io::ErrorKind::InvalidData => "File cannot be previewed",
        _ => "File operation failed",
    }
}

fn copy_formatted(markdown_text: &str, cx: &mut App) -> bool {
    #[cfg(windows)]
    if alera_gpui_desktop::native_file_clipboard::write_formatted_text(&rules::to_html(markdown_text), markdown_text).is_ok() {
        return true;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(markdown_text.to_owned()));
    false
}

/// Other programs paste a bitmap more reliably than an SVG.
fn copy_diagram(diagram: &Image, cx: &mut App) -> Option<()> {
    let drawn = diagram.to_image_data(cx.svg_renderer()).ok()?;
    let size = drawn.size(0);
    let mut pixels = drawn.as_bytes(0)?.to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let bitmap = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?;
    let mut png = std::io::Cursor::new(Vec::new());
    bitmap.write_to(&mut png, image::ImageFormat::Png).ok()?;
    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png.into_inner())));
    Some(())
}

/// Shown instead of a picture that may not or cannot be read.
fn missing_image() -> ImageSource {
    static PLACEHOLDER: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="36" viewBox="0 0 24 18" fill="none" stroke="#a1a1a1" stroke-width="1.2"><rect x="1" y="1" width="22" height="16" rx="2"/><circle cx="7" cy="6" r="1.6"/><path d="m2 15 6-5 4 3 4-4 6 5M2 1l20 16"/></svg>"##.to_vec(),
    )));
    PLACEHOLDER.clone().into()
}

impl MarkdownPreview {
    pub(super) fn new(root: PathBuf, relative: PathBuf, locale: UiLocale, cx: &mut Context<Self>) -> Self {
        let view = cx.new(|cx| TextViewState::markdown("", cx).scrollable(true).selectable(true));
        let observer = cx.observe(&view, |this, _, cx| this.text_was_laid_out(cx));
        let diagrams = Diagrams::default();
        let extensions = Self::extensions(&diagrams, locale, cx.entity().downgrade());
        Self {
            root, relative, locale, source: None, live: false, embedded: false, error: None, loading: false, request: 0,
            view, diagrams, extensions, find: None, fragment: None, focus: cx.focus_handle(), _observer: observer,
        }
    }

    pub(super) fn relative(&self) -> &Path {
        &self.relative
    }

    pub(super) fn set_locale(&mut self, locale: UiLocale, cx: &mut Context<Self>) {
        if self.locale != locale {
            self.locale = locale;
            self.extensions = Self::extensions(&self.diagrams, locale, cx.entity().downgrade());
            cx.notify();
        }
    }

    /// Mermaid fences become pictures, every other block stays as it is.
    fn extensions(diagrams: &Diagrams, locale: UiLocale, owner: gpui::WeakEntity<Self>) -> MarkdownExtensions {
        let diagrams = diagrams.clone();
        MarkdownExtensions::default()
            .block_parser(|node, _| match node {
                markdown_ast::Node::Code(code) if code.lang.as_deref().is_some_and(rules::is_mermaid_fence) => Some(
                    MarkdownNode::new(DIAGRAM, code.value.clone())
                        .text(code.value.clone())
                        .markdown(format!("```mermaid\n{}\n```", code.value)),
                ),
                _ => None,
            })
            .block_renderer(DIAGRAM, move |node, _, _| {
                let source = node.data::<String>().cloned().unwrap_or_default();
                let drawn = diagrams.lock().ok().and_then(|found| found.get(&source).cloned());
                let owner = owner.clone();
                let block = div().w_full().my_2().p_3().rounded_md().border_1().border_color(rgb(BORDER)).bg(rgb(PANEL));
                match drawn {
                    Some(Ok(picture)) => block.relative().bg(rgb(0xffffff)).flex().justify_center()
                        .child(img(picture.clone()).max_w_full().max_h(px(MAX_DIAGRAM_HEIGHT)).object_fit(ObjectFit::Contain))
                        .child(div().absolute().top_1().right_1().rounded_md().bg(rgb(PANEL)).child(
                            icon_button(("markdown-copy-diagram", node.source_range().map_or(0, |range| range.start)),
                                UiIcon::Copy, tr(locale, "Copy diagram as image"), false)
                                .on_click(move |_, _, cx| {
                                    let copied = copy_diagram(&picture, cx).is_some();
                                    let _ = owner.update(cx, |_, cx| cx.emit(PreviewEvent::Message {
                                        text: if copied { "Copied diagram as image" } else { "Cannot copy diagram" },
                                        error: !copied,
                                    }));
                                }),
                        )),
                    Some(Err(reason)) => block.flex().flex_col().gap_2().text_sm()
                        .child(div().text_color(rgb(AGENT_BLOCKED)).child(tr(locale, "Mermaid diagram cannot be rendered")))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(reason))
                        .child(div().font_family("JetBrains Mono").text_xs().child(source)),
                    None => block.text_sm().text_color(rgb(MUTED)).child(tr(locale, "Rendering diagram...")),
                }
            })
            // The parser never changes, only what it draws.
            .parser_revision(1)
    }

    /// Text of an editor with unsaved changes, or None to follow the disk.
    pub(super) fn follow_editor(&mut self, text: Option<&str>, cx: &mut Context<Self>) {
        match text {
            Some(text) => {
                if self.source.as_deref() == Some(text) && self.live {
                    return;
                }
                self.live = true;
                self.error = None;
                self.loading = false;
                self.source = Some(text.to_owned());
                self.request += 1;
                let request = self.request;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(LIVE_DELAY).await;
                    let _ = this.update(cx, |this, cx| if this.request == request { this.show_source(cx) });
                }).detach();
            }
            None if self.live => {
                self.live = false;
                self.reload(cx);
            }
            None => {}
        }
    }

    /// The old content stays until the new content is ready.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        if self.live {
            return;
        }
        self.request += 1;
        self.loading = true;
        let (request, root, relative) = (self.request, self.root.clone(), self.relative.clone());
        cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move { rules::read_text(&root, &relative) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                this.loading = false;
                match read {
                    Ok(text) => {
                        this.error = None;
                        if this.source.as_deref() != Some(text.as_str()) {
                            this.source = Some(text);
                            this.show_source(cx);
                        }
                    }
                    Err(error) => {
                        this.error = Some(message_for(&error));
                        this.source = None;
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn show_source(&mut self, cx: &mut Context<Self>) {
        let text = rules::preview_markdown(&self.relative, self.source.as_deref().unwrap_or_default());
        self.draw_diagrams(text.clone(), cx);
        self.view.update(cx, |view, cx| view.set_text(&text, cx));
        cx.notify();
    }

    fn draw_diagrams(&self, text: String, cx: &mut Context<Self>) {
        let diagrams = self.diagrams.clone();
        cx.spawn(async move |this, cx| {
            let drawn = cx.background_spawn(async move {
                let mut drawn = false;
                for source in rules::diagram_sources(&text) {
                    if diagrams.lock().map_or(true, |found| found.contains_key(&source)) {
                        continue;
                    }
                    let id = format!("markdown-diagram-{}", uuid::Uuid::new_v4().simple());
                    let picture = rules::render_mermaid(&source, &id)
                        .map(|svg| Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())));
                    if let Ok(mut found) = diagrams.lock() {
                        // Every keystroke in a diagram leaves one behind.
                        if found.len() >= 64 {
                            found.clear();
                        }
                        found.insert(source, picture);
                        drawn = true;
                    }
                }
                drawn
            }).await;
            if drawn {
                let _ = this.update(cx, |this, cx| {
                    // A new renderer makes the finished pictures take their room.
                    this.extensions = Self::extensions(&this.diagrams, this.locale, cx.entity().downgrade());
                    cx.notify();
                });
            }
        }).detach();
    }

    pub(super) fn reveal_fragment(&mut self, fragment: Option<String>, cx: &mut Context<Self>) {
        self.fragment = fragment;
        self.text_was_laid_out(cx);
    }

    fn text_was_laid_out(&mut self, cx: &mut Context<Self>) {
        if self.fragment.is_none() && self.find.is_none() {
            return;
        }
        let rendered = self.view.read(cx).rendered_text();
        let text = rendered.as_str();
        if text.is_empty() {
            return;
        }
        if let Some(target) = self.fragment.take() {
            let target = target.to_lowercase();
            let mut offset = 0;
            let mut found = None;
            for line in text.split_inclusive('\n') {
                if rules::heading_slug(line) == target {
                    found = Some(offset..offset + line.trim_end().len());
                    break;
                }
                offset += line.len();
            }
            match found {
                Some(range) => { let _ = self.view.update(cx, |view, cx| view.reveal_range(range, cx)); }
                None => cx.emit(PreviewEvent::Message { text: "Referenced section was not found", error: true }),
            }
        }
        let stale = self.find.as_ref().is_some_and(|find| find.searched.1 != text);
        if stale {
            self.search(false, cx);
        }
    }

    fn open_find(&mut self, _: &FindInPreview, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let placeholder = tr(self.locale, "Find in Preview");
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => this.search(true, cx),
                InputEvent::PressEnter { shift, .. } => this.step(if *shift { -1 } else { 1 }, cx),
                _ => {}
            });
            self.find = Some(FindBar {
                input, hits: Vec::new(), selected: 0, searched: Default::default(), _subscription: subscription,
            });
        }
        if let Some(find) = &self.find {
            window.focus(&find.input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn close_find(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        let _ = self.view.update(cx, |view, cx| view.set_range_highlights([], cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn search(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else { return };
        let query = find.input.read(cx).value().to_string();
        let text = self.view.read(cx).rendered_text().as_str().to_owned();
        find.hits = rules::search(&text, &query);
        find.selected = if reveal { 0 } else { find.selected.min(find.hits.len().saturating_sub(1)) };
        find.searched = (query, text);
        self.paint_hits(reveal, cx);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut().filter(|find| !find.hits.is_empty()) else { return };
        find.selected = (find.selected as isize + by).rem_euclid(find.hits.len() as isize) as usize;
        self.paint_hits(true, cx);
    }

    fn paint_hits(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let selected = find.selected;
        let highlights = find.hits.iter().enumerate()
            .map(|(index, range)| RangeHighlight::new(
                range.clone(), gpui::rgba(if index == selected { 0xF59E0B99 } else { 0xF59E0B40 })))
            .collect::<Vec<_>>();
        let current = find.hits.get(selected).cloned().filter(|_| reveal);
        self.view.update(cx, |view, cx| {
            let _ = view.set_range_highlights(highlights, cx);
            if let Some(range) = current {
                let _ = view.reveal_range(range, cx);
            }
        });
        cx.notify();
    }

    fn copy_document(&mut self, _: &CopyPreviewFormatted, _: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = &self.source else { return };
        let text = rules::preview_markdown(&self.relative, source);
        let rich = copy_formatted(&text, cx);
        cx.emit(PreviewEvent::Message { text: if rich { "Copied with formatting" } else { "Copied as plain text" }, error: false });
    }

    /// Links act as in Classic: a section opens in a dialog, Ctrl opens a tab.
    fn open_link(&mut self, url: &str, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(reference) = rules::resolve_reference(&self.relative, url) {
            if new_tab {
                cx.emit(PreviewEvent::OpenReference(reference));
            } else {
                self.show_reference(reference, window, cx);
            }
        } else if rules::is_web_url(url) {
            cx.open_url(url.trim());
        } else {
            cx.emit(PreviewEvent::Message { text: "Link cannot be opened", error: true });
        }
    }

    fn show_reference(&mut self, reference: MarkdownReference, window: &mut Window, cx: &mut Context<Self>) {
        let own = (reference.relative == self.relative).then(|| self.source.clone()).flatten();
        let root = self.root.clone();
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let (reference, section) = cx.background_spawn(async move {
                let text = match own {
                    Some(text) => Ok(text),
                    None => rules::read_text(&root, &reference.relative),
                };
                let section = text.map(|text| rules::reference_section(&text, reference.fragment.as_deref()));
                (reference, section)
            }).await;
            let _ = this.update(cx, |this, cx| {
                let section = match section {
                    Ok(Some(section)) => section,
                    Ok(None) => return cx.emit(PreviewEvent::Message { text: "Referenced section was not found", error: true }),
                    Err(error) => return cx.emit(PreviewEvent::Message { text: message_for(&error), error: true }),
                };
                // The section is a preview of its own, without the file bar.
                let (root, relative, locale) = (this.root.clone(), reference.relative.clone(), this.locale);
                let shown = cx.new(|cx| MarkdownPreview::new(root, relative, locale, cx));
                shown.update(cx, |shown, cx| {
                    shown.live = true;
                    shown.embedded = true;
                    shown.source = Some(section);
                    shown.show_source(cx);
                });
                cx.subscribe(&shown, |_, _, event: &PreviewEvent, cx| cx.emit(match event {
                    PreviewEvent::OpenSource => return,
                    PreviewEvent::OpenReference(reference) => PreviewEvent::OpenReference(reference.clone()),
                    PreviewEvent::Message { text, error } => PreviewEvent::Message { text, error: *error },
                })).detach();
                let mut title = reference.relative.to_string_lossy().replace('\\', "/");
                if let Some(fragment) = &reference.fragment {
                    title = format!("{title}#{fragment}");
                }
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        window.open_dialog(cx, move |dialog, _, _| {
                            dialog.title(title.clone()).w(px(820.)).child(div().h(px(560.)).child(shown.clone()))
                        });
                    });
                });
            });
        }).detach();
    }

    fn document_view(&self, cx: &mut Context<Self>) -> TextView {
        let owner = cx.entity().downgrade();
        let table_owner = owner.clone();
        let locale = self.locale;
        let (root, relative) = (self.root.clone(), self.relative.clone());
        TextView::new(&self.view)
            .selectable(true)
            .scrollable(true)
            .markdown_extensions(self.extensions.clone())
            .image_source(move |url| match rules::local_image(&root, &relative, url) {
                Some(path) => path.into(),
                None => missing_image(),
            })
            .on_link_click(move |url, event, window, cx| {
                let new_tab = event.modifiers().secondary(cx);
                let _ = owner.update(cx, |this, cx| this.open_link(url, new_tab, window, cx));
            })
            .code_block_actions(move |block, _, _| {
                let code = block.code();
                icon_button("markdown-copy-code", UiIcon::Copy, tr(locale, "Copy code"), false)
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(code.to_string())))
            })
            .table_actions(move |table, _, _| {
                let (table, owner) = (table.markdown.clone(), table_owner.clone());
                icon_button("markdown-copy-table", UiIcon::Copy, tr(locale, "Copy table with formatting"), false)
                    .on_click(move |_, _, cx| {
                        let rich = copy_formatted(&table, cx);
                        let _ = owner.update(cx, |_, cx| cx.emit(PreviewEvent::Message {
                            text: if rich { "Copied table with formatting" } else { "Copied table as text" }, error: false,
                        }));
                    })
            })
    }

    fn render_find(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let find = self.find.as_ref()?;
        let none = find.hits.is_empty();
        let count = if find.searched.0.trim().is_empty() {
            String::new()
        } else if none {
            tr(self.locale, "No results")
        } else {
            format!("{}/{}", find.selected + 1, find.hits.len())
        };
        Some(div().key_context("AleraMarkdownPreviewFind").flex().items_center().gap_1().p_1()
            .bg(rgb(TOOLBAR)).border_b_1().border_color(rgb(BORDER))
            .child(div().flex_1().min_w_0().child(Input::new(&find.input).w_full()))
            .child(div().px_1().text_xs().font_family("JetBrains Mono").whitespace_nowrap().child(count))
            .child(icon_button("markdown-find-previous", UiIcon::ChevronUp, tr(self.locale, "Previous Match"), false)
                .disabled(none).on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))))
            .child(icon_button("markdown-find-next", UiIcon::ChevronDown, tr(self.locale, "Next Match"), false)
                .disabled(none).on_click(cx.listener(|this, _, _, cx| this.step(1, cx))))
            .child(icon_button("markdown-find-close", UiIcon::Close, tr(self.locale, "Close Search"), false)
                .on_click(cx.listener(|this, _, window, cx| this.close_find(&CloseFind, window, cx)))))
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let path = self.relative.to_string_lossy().replace('\\', "/");
        let open = self.find.is_some();
        let ready = self.source.is_some();
        let body = match (self.error, ready) {
            (Some(message), _) => centered(tr(locale, message)),
            (None, false) => centered(tr(locale, "Loading preview...")),
            _ => div().size_full().when(!self.embedded, |body| body.p_6()).text_sm().line_height(gpui::relative(1.45))
                .text_color(cx.theme().foreground).child(self.document_view(cx)),
        };
        if self.embedded {
            return body.into_any_element();
        }
        div().id("markdown-preview").key_context("AleraMarkdownPreview").track_focus(&self.focus)
            .size_full().min_h_0().flex().flex_col().bg(rgb(BG))
            .on_action(cx.listener(Self::open_find))
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(Self::copy_document))
            .on_action(cx.listener(|this, _: &FindNextInPreview, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &FindPreviousInPreview, _, cx| this.step(-1, cx)))
            .child(div().h(px(SECTION_HEADER_HEIGHT)).flex_shrink_0().px_2().flex().items_center().gap_0p5()
                .child(explorer_file_icon_element(&path, false, false, 16., MUTED).flex_shrink_0())
                .child(div().flex_1().min_w_0().px_1p5().truncate().text_xs().font_family("JetBrains Mono")
                    .text_color(rgb(MUTED)).child(path))
                .child(icon_button("markdown-preview-search", UiIcon::Search,
                    tr(locale, if open { "Focus preview search" } else { "Search preview" }), open)
                    .on_click(cx.listener(|this, _, window, cx| this.open_find(&FindInPreview, window, cx))))
                .child(icon_button("markdown-preview-refresh", if self.loading { UiIcon::Loading } else { UiIcon::Refresh },
                    tr(locale, if self.loading { "Refreshing preview" } else { "Refresh preview" }), false)
                    .disabled(self.loading)
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
                .child(icon_button("markdown-preview-copy-formatted", UiIcon::Copy, tr(locale, "Copy document with formatting"), false)
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.copy_document(&CopyPreviewFormatted, window, cx))))
                .child(icon_button("markdown-preview-open-source", UiIcon::Code, tr(locale, "Open source file"), false)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PreviewEvent::OpenSource)))))
            .children(self.render_find(cx))
            .child(div().flex_1().min_h_0().min_w_0().overflow_hidden().border_t_1().border_color(rgb(ACTIVE)).child(body))
            .into_any_element()
    }
}

fn centered(message: String) -> gpui::Div {
    div().size_full().flex().items_center().justify_center().text_sm().text_color(rgb(MUTED)).child(message)
}

/// Open preview tabs of the current workspace.
#[derive(Default)]
pub(super) struct MarkdownPreviews {
    next: u64,
    tabs: Vec<(u64, Entity<MarkdownPreview>)>,
    pub(super) active: Option<u64>,
}

impl MarkdownPreviews {
    pub(super) fn get(&self, instance: u64) -> Option<&Entity<MarkdownPreview>> {
        self.tabs.iter().find(|(id, _)| *id == instance).map(|(_, preview)| preview)
    }
    pub(super) fn close(&mut self, instance: u64) {
        self.tabs.retain(|(id, _)| *id != instance);
        if self.active == Some(instance) {
            self.active = None;
        }
    }
    pub(super) fn reset(&mut self) {
        self.tabs.clear();
        self.active = None;
    }
    fn find(&self, relative: &Path, cx: &App) -> Option<u64> {
        self.tabs.iter().find(|(_, preview)| preview.read(cx).relative() == relative).map(|(id, _)| *id)
    }
    /// The tab strip's entries, and the active one while it still exists.
    pub(super) fn observed(&self, cx: &App) -> Vec<WorkbenchTab> {
        self.tabs.iter().map(|(id, preview)| {
            let name = preview.read(cx).relative().file_name().unwrap_or_default().to_string_lossy().into_owned();
            WorkbenchTab {
                identity: WorkbenchTabIdentity::MarkdownPreview(*id),
                kind: WorkbenchTabKind::MarkdownPreview,
                title: name,
                dirty: false, running: true, agent_state: None, interrupted: false,
            }
        }).collect()
    }
    pub(super) fn preferred(&self) -> Option<WorkbenchTabIdentity> {
        self.active.filter(|id| self.get(*id).is_some()).map(WorkbenchTabIdentity::MarkdownPreview)
    }
}

impl Workbench {
    /// Classic opens a Markdown file as its preview. The source is one click
    /// away in the preview's file bar.
    pub(super) fn open_markdown_file(&mut self, path: &Path, beside: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Ok(relative) = path.strip_prefix(self.model.root()).map(Path::to_path_buf) else { return false };
        if !rules::is_markdown(&relative) || !path.is_file() {
            return false;
        }
        self.open_markdown_preview(relative, None, beside, window, cx);
        true
    }

    pub(super) fn open_markdown_preview(
        &mut self, relative: PathBuf, fragment: Option<String>, beside: bool, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if !rules::is_previewable(&relative) {
            return;
        }
        let instance = match self.markdown_previews.find(&relative, cx) {
            Some(instance) => instance,
            None if self.markdown_previews.tabs.len() >= MAX_PREVIEW_TABS => {
                self.model.set_error_status(tr(self.settings_menu_locale, "Close a preview tab before opening another one"));
                cx.notify();
                return;
            }
            None => self.add_markdown_preview(relative, window, cx),
        };
        let identity = WorkbenchTabIdentity::MarkdownPreview(instance);
        self.reveal_git_tab(&identity, cx);
        if beside {
            self.move_non_editor_tab_beside(&identity, cx);
        }
        self.sync_markdown_previews(false, cx);
        if let Some(preview) = self.markdown_previews.get(instance).cloned() {
            if fragment.is_some() {
                preview.update(cx, |preview, cx| preview.reveal_fragment(fragment, cx));
            }
            window.focus(&preview.read(cx).focus_handle(cx), cx);
        }
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    fn add_markdown_preview(&mut self, relative: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        let (root, locale) = (self.model.root().to_path_buf(), self.settings_menu_locale);
        let preview = cx.new(|cx| MarkdownPreview::new(root, relative, locale, cx));
        cx.subscribe_in(&preview, window, |view, preview, event: &PreviewEvent, window, cx| match event {
            PreviewEvent::OpenSource => {
                let path = view.model.root().join(preview.read(cx).relative());
                view.open_markdown_source(&path, window, cx);
            }
            PreviewEvent::OpenReference(reference) =>
                view.open_markdown_preview(reference.relative.clone(), reference.fragment.clone(), false, window, cx),
            PreviewEvent::Message { text, error } => {
                let text = tr(view.settings_menu_locale, text);
                if *error { view.model.set_error_status(text) } else { view.model.set_success_status(text) }
                cx.notify();
            }
        }).detach();
        self.markdown_previews.next += 1;
        let instance = self.markdown_previews.next;
        self.markdown_previews.tabs.push((instance, preview.clone()));
        preview.update(cx, |preview, cx| preview.reload(cx));
        instance
    }

    fn open_markdown_source(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_main_working_editor_path(path, cx).is_ok() {
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            }
        }
    }

    /// Follow unsaved editor text, and the disk for every other preview.
    pub(super) fn sync_markdown_previews(&mut self, disk_changed: bool, cx: &mut Context<Self>) {
        if self.markdown_previews.tabs.is_empty() {
            return;
        }
        let editors = self.all_editor_owners().collect::<Vec<_>>();
        for (_, preview) in &self.markdown_previews.tabs {
            let path = self.model.root().join(preview.read(cx).relative());
            let live = editors.iter().find_map(|editor| {
                let editor = editor.read(cx);
                let (instance, _) = editor.file_backed_tab_instances().into_iter()
                    .find(|(_, open)| same_editor_path(open, &path))?;
                editor.dirty_content_for_instance(instance).map(|text| {
                    let shown = preview.read(cx);
                    (!shown.live || shown.source.as_deref() != Some(text)).then(|| text.to_owned())
                })
            });
            let locale = self.settings_menu_locale;
            preview.update(cx, |preview, cx| {
                preview.set_locale(locale, cx);
                match live {
                    // Unsaved text that the preview already shows.
                    Some(None) => {}
                    Some(Some(text)) => preview.follow_editor(Some(&text), cx),
                    None if preview.live => preview.follow_editor(None, cx),
                    None if disk_changed => preview.reload(cx),
                    None => {}
                }
            });
        }
    }
}
