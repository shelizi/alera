//! Markdown rendering shared by the preview and its reference dialog:
//! formulas, Mermaid diagrams, images and the copy buttons on each of them.
use super::*;
use crate::native_markdown_preview_ui::{MarkdownPreview, PreviewEvent};
use gpui::{ClipboardItem, Pixels};
use alera_gpui_desktop::markdown_graphics::{render_diagram, render_formula, DiagramResult, DiagramTheme, Formula};
use alera_gpui_desktop::markdown_references::{is_diagram_fence, is_formula, is_web_link, local_image};
use alera_gpui_desktop::markdown_rich_text::rich_text;
use alera_gpui_desktop::native_i18n::tr;
use gpui::{AnyElement, ImageFormat, ImageSource};
use gpui_kit::component::text::{
    markdown_ast::Node, FrontmatterPlugin, InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode,
    MarkdownParseContext, MarkdownPlugin, TextView, TextViewState,
};

/// Formulas are set slightly larger than the text, as KaTeX does.
const FORMULA_SCALE: f32 = 1.15;
const COPY_BUTTON_GROUP: &str = "markdown-media";

/// The document a view belongs to. `current` is relative to `root`.
#[derive(Clone)]
pub(super) struct MarkdownContext {
    pub(super) root: PathBuf,
    pub(super) current: PathBuf,
    pub(super) locale: UiLocale,
    pub(super) owner: gpui::WeakEntity<MarkdownPreview>,
}

impl MarkdownContext {
    fn image(&self, url: &str) -> ImageSource {
        if let Some(path) = local_image(&self.root, &self.current, url) {
            return path.into();
        }
        if url.starts_with("data:image/") || (is_web_link(url) && !url.starts_with("mailto:")) {
            return gpui::SharedUri::from(url.to_owned()).into();
        }
        ImageSource::Custom(Arc::new(|_, _| None))
    }
}

pub(super) fn markdown_view(state: &Entity<TextViewState>, context: MarkdownContext) -> TextView {
    let (images, links, tables, codes) = (context.clone(), context.clone(), context.clone(), context.clone());
    let extensions = MarkdownExtensions::default().frontmatter()
        .plugin(FrontmatterPlugin::new())
        .plugin(DiagramPlugin(context.clone()))
        .plugin(FormulaBlockPlugin)
        .plugin(ImagePlugin(context))
        .plugin(FormulaPlugin);
    TextView::new(state)
        .selectable(true)
        .scrollable(true)
        .markdown_extensions(extensions)
        .image_source(move |url: &gpui::SharedUri| images.image(&url.to_string()))
        .on_link_click(move |url, event, window, cx| {
            let modifiers = event.modifiers();
            let navigate = modifiers.control || modifiers.platform;
            let url = url.to_string();
            let _ = links.owner.update(cx, |preview, cx| preview.open_link(&url, navigate, window, cx));
        })
        .table_actions(move |table, _, _| {
            let (context, markdown) = (tables.clone(), table.markdown.clone());
            icon_button("markdown-copy-table", UiIcon::Copy, tr(tables.locale, "Copy Table With Formatting"), false)
                .on_click(move |_, _, cx| copy_formatted(&context, markdown.clone(), "Table copied", cx))
        })
        .code_block_actions(move |block, _, _| {
            let (context, code) = (codes.clone(), block.code());
            icon_button("markdown-copy-code", UiIcon::Copy, tr(codes.locale, "Copy Code"), false)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
                    copy_result(&context, Ok("Code copied"), cx);
                })
        })
}

fn copy_result(context: &MarkdownContext, result: Result<&'static str, &'static str>, cx: &mut App) {
    let (Ok(text) | Err(text)) = result;
    let _ = context.owner.update(cx, |_, cx| cx.emit(PreviewEvent::Message { text, error: result.is_err() }));
}

fn copy_button(id: &'static str, label: String, on_click: impl Fn(&mut App) + 'static) -> AnyElement {
    div().absolute().top_1().right_1().invisible().group_hover(COPY_BUTTON_GROUP, |style| style.visible())
        .bg(rgb(PANEL)).rounded_md()
        .child(icon_button(id, UiIcon::Copy, label, false).on_click(move |_, _, cx| on_click(cx)))
        .into_any_element()
}

struct FormulaNode {
    formula: Arc<Formula>,
    image: Arc<gpui::Image>,
}

fn formula_node(name: &'static str, latex: &str, display: bool, source: &str) -> Option<MarkdownNode> {
    let formula = render_formula(latex, display, TEXT)?;
    let image = Arc::new(gpui::Image::from_bytes(ImageFormat::Svg, formula.svg.clone()));
    Some(MarkdownNode::new(name, FormulaNode { formula, image }).text(latex.trim().to_owned()).markdown(source.to_owned()))
}

fn formula_image(node: &FormulaNode, font_size: Pixels) -> gpui::Img {
    let em = font_size * FORMULA_SCALE;
    gpui::img(ImageSource::Image(node.image.clone())).flex_none().w(em * node.formula.width).h(em * node.formula.height)
}

struct FormulaPlugin;

impl MarkdownPlugin for FormulaPlugin {
    fn name(&self) -> &str {
        "formula"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::InlineMath(math) = node else { return None };
        let source = cx.node_source(node)?;
        let after = cx.source().get(math.position.as_ref()?.end.offset..).unwrap_or_default();
        if !is_formula(source, after) {
            return None;
        }
        formula_node("formula", &math.value, source.starts_with("$$"), source)
    }

    fn render_inline(
        &self, node: &MarkdownNode, context: &InlineRenderContext, _: &mut Window, _: &mut App,
    ) -> Option<InlineElement> {
        let data = node.data::<FormulaNode>()?;
        let baseline = context.font_size() * FORMULA_SCALE * data.formula.baseline;
        Some(InlineElement::new(formula_image(data, context.font_size())).with_baseline(baseline))
    }
}

/// `$$` on its own lines, or a paragraph that is one `$$x$$`.
struct FormulaBlockPlugin;

impl MarkdownPlugin for FormulaBlockPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "formula-block"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let source = cx.node_source(node)?;
        let latex = match node {
            Node::Math(math) => &math.value,
            Node::Paragraph(paragraph) => match paragraph.children.as_slice() {
                [Node::InlineMath(math)] if source.starts_with("$$") => &math.value,
                _ => return None,
            },
            _ => return None,
        };
        formula_node("formula-block", latex, true, source)
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, _: &mut App) -> impl IntoElement {
        let size = window.text_style().font_size.to_pixels(window.rem_size());
        div().id(("markdown-formula", node.source_range().map_or(0, |range| range.start)))
            .w_full().py_2().flex().overflow_x_scroll()
            .children(node.data::<FormulaNode>().map(|data| formula_image(data, size).mx_auto()))
    }
}

struct DiagramNode {
    source: String,
    drawn: Result<Arc<gpui::Image>, Arc<str>>,
}

struct DiagramPlugin(MarkdownContext);

impl MarkdownPlugin for DiagramPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "mermaid"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Code(code) = node else { return None };
        if !is_diagram_fence(code.lang.as_deref()?) {
            return None;
        }
        let drawn = render_diagram(&code.value, DiagramTheme::Dark)
            .map(|svg| Arc::new(gpui::Image::from_bytes(ImageFormat::Svg, svg.to_vec())));
        Some(MarkdownNode::new("mermaid", DiagramNode { source: code.value.clone(), drawn })
            .text(code.value.clone()).markdown(cx.node_source(node)?.to_owned()))
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        let locale = self.0.locale;
        let block = div().id(("markdown-diagram", node.source_range().map_or(0, |range| range.start)))
            .group(COPY_BUTTON_GROUP).relative().w_full().p_3().rounded_md()
            .border_1().border_color(rgb(alera_gpui_desktop::visual_tokens::BORDER));
        let Some(data) = node.data::<DiagramNode>() else { return block };
        match &data.drawn {
            Ok(image) => {
                let (context, source) = (self.0.clone(), data.source.clone());
                block.flex().justify_center()
                    .child(gpui::img(ImageSource::Image(image.clone())).max_w_full())
                    .child(copy_button("markdown-copy-diagram", tr(locale, "Copy Diagram as Image"),
                        move |cx| copy_diagram(&context, source.clone(), cx)))
            }
            // The source stays readable when it cannot be drawn.
            Err(error) => block.flex().flex_col().gap_2()
                .child(div().text_sm().child(tr(locale, "Diagram cannot be rendered")))
                .child(div().text_xs().text_color(rgb(MUTED)).child(error.to_string()))
                .child(div().text_xs().font_family("JetBrains Mono").child(data.source.clone())),
        }
    }
}

struct ImageNode {
    url: String,
}

/// A paragraph that is one image. Images inside text keep the Kit's layout.
struct ImagePlugin(MarkdownContext);

impl MarkdownPlugin for ImagePlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "image"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Paragraph(paragraph) = node else { return None };
        let [Node::Image(image)] = paragraph.children.as_slice() else { return None };
        Some(MarkdownNode::new("image", ImageNode { url: image.url.clone() })
            .text(image.alt.clone()).markdown(cx.node_source(node)?.to_owned()))
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, _: &mut App) -> impl IntoElement {
        let locale = self.0.locale;
        let block = div().id(("markdown-image", node.source_range().map_or(0, |range| range.start)))
            .group(COPY_BUTTON_GROUP).relative().max_w_full().flex();
        let Some(data) = node.data::<ImageNode>() else { return block };
        let missing = match node.as_text() {
            "" => tr(locale, "Image cannot be shown"),
            alt => format!("{}: {alt}", tr(locale, "Image cannot be shown")),
        };
        let placeholder = move || div().px_3().py_2().rounded_md().text_sm().text_color(rgb(MUTED))
            .bg(rgb(PANEL)).child(missing.clone()).into_any_element();
        let local = local_image(&self.0.root, &self.0.current, &data.url);
        let source = self.0.image(&data.url);
        if matches!(source, ImageSource::Custom(_)) {
            return block.child(placeholder());
        }
        let context = self.0.clone();
        block.child(gpui::img(source).max_w_full().with_fallback(placeholder))
            .children(local.map(|path| copy_button("markdown-copy-image", tr(locale, "Copy Image"),
                move |cx| copy_local_image(&context, path.clone(), cx))))
    }
}

/// Bytes a paste target can read: PNG or JPEG as they are, the rest as PNG.
fn portable_image(renderer: &gpui::SvgRenderer, path: &Path) -> Option<Vec<u8>> {
    const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
    if std::fs::metadata(path).ok()?.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("svg")) {
        return svg_png(renderer, &bytes);
    }
    if matches!(image::guess_format(&bytes).ok()?, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return Some(bytes);
    }
    png(image::load_from_memory(&bytes).ok()?.into_rgba8())
}

fn png(image: image::RgbaImage) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
    Some(bytes)
}

pub(super) fn svg_png(renderer: &gpui::SvgRenderer, svg: &[u8]) -> Option<Vec<u8>> {
    let drawn = renderer.render_single_frame(svg, 2.).ok()?;
    let size = drawn.size(0);
    let mut pixels = drawn.as_bytes(0)?.to_vec();
    // GPUI keeps images as BGRA.
    pixels.chunks_exact_mut(4).for_each(|pixel| pixel.swap(0, 2));
    png(image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?)
}

fn write_image(bytes: Vec<u8>, _cx: &mut App) -> std::io::Result<()> {
    #[cfg(windows)]
    return alera_gpui_desktop::native_rich_clipboard::write_image(&bytes);
    #[cfg(not(windows))]
    {
        let format = if bytes.starts_with(&[0xff, 0xd8]) { ImageFormat::Jpeg } else { ImageFormat::Png };
        _cx.write_to_clipboard(ClipboardItem::new_image(&gpui::Image::from_bytes(format, bytes)));
        Ok(())
    }
}

/// Prepare an image off the UI thread, then put it on the clipboard.
fn copy_prepared(
    context: &MarkdownContext, done: &'static str, failed: &'static str, cx: &mut App,
    prepare: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
) {
    let context = context.clone();
    cx.spawn(async move |cx| {
        let bytes = cx.background_spawn(async move { prepare() }).await;
        cx.update(|cx| {
            let copied = bytes.is_some_and(|bytes| write_image(bytes, cx).is_ok());
            copy_result(&context, if copied { Ok(done) } else { Err(failed) }, cx);
        });
    }).detach();
}

pub(super) fn copy_diagram(context: &MarkdownContext, source: String, cx: &mut App) {
    let renderer = cx.svg_renderer();
    copy_prepared(context, "Diagram copied", "Cannot copy diagram", cx, move || {
        svg_png(&renderer, &DiagramResult::ok(render_diagram(&source, DiagramTheme::Neutral))?)
    });
}

fn copy_local_image(context: &MarkdownContext, path: PathBuf, cx: &mut App) {
    let renderer = cx.svg_renderer();
    copy_prepared(context, "Image copied", "Cannot copy image", cx, move || portable_image(&renderer, &path));
}

pub(super) fn copy_formatted(context: &MarkdownContext, markdown: String, done: &'static str, cx: &mut App) {
    let (renderer, context) = (cx.svg_renderer(), context.clone());
    cx.spawn(async move |cx| {
        let media = context.clone();
        let rich = cx.background_spawn(async move {
            rich_text(&markdown,
                |url| portable_image(&renderer, &local_image(&media.root, &media.current, url)?),
                |source| svg_png(&renderer, &DiagramResult::ok(render_diagram(source, DiagramTheme::Neutral))?))
        }).await;
        cx.update(|cx| {
            #[cfg(windows)]
            let result = alera_gpui_desktop::native_rich_clipboard::write_html(&rich.html, &rich.plain)
                .map(|()| done).map_err(|_| "Cannot copy Markdown preview");
            #[cfg(not(windows))]
            let result = {
                let _ = done;
                cx.write_to_clipboard(ClipboardItem::new_string(rich.plain));
                Ok::<_, &'static str>("Copied as plain text")
            };
            copy_result(&context, result, cx);
        });
    }).detach();
}
