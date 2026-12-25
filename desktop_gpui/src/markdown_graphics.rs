//! Mermaid diagrams and LaTeX formulas as SVG, for the Markdown preview.
use merman::{render::HeadlessRenderer, MermaidConfig};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex};

/// Classic's limit for one diagram.
const MAX_DIAGRAM_BYTES: usize = 1024 * 1024;
const MAX_FORMULA_BYTES: usize = 4096;
/// The formula parser is recursive.
const MAX_FORMULA_NESTING: usize = 64;
const MAX_CACHED: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiagramTheme {
    /// On screen.
    Dark,
    /// Copied into documents and mail, which are usually white.
    Neutral,
}

/// Sizes are in em; `baseline` is measured from the top.
#[derive(Debug)]
pub struct Formula {
    pub svg: Vec<u8>,
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
}

type Cache<K, V> = LazyLock<Mutex<HashMap<K, V>>>;

/// The preview parses its whole text again after each change, so unchanged
/// graphics must not be drawn again.
fn cached<K: Eq + std::hash::Hash, V: Clone>(cache: &Cache<K, V>, key: K, make: impl FnOnce() -> V) -> V {
    let lock = || cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(value) = lock().get(&key) {
        return value.clone();
    }
    let value = make();
    let mut cache = lock();
    if cache.len() >= MAX_CACHED {
        cache.clear();
    }
    cache.insert(key, value.clone());
    value
}

pub type DiagramResult = Result<Arc<Vec<u8>>, Arc<str>>;

pub fn render_diagram(source: &str, theme: DiagramTheme) -> DiagramResult {
    static CACHE: Cache<(String, DiagramTheme), DiagramResult> = LazyLock::new(Default::default);
    if source.len() > MAX_DIAGRAM_BYTES || source.contains('\0') {
        return Err("Diagram is too large or not text".into());
    }
    cached(&CACHE, (source.to_owned(), theme), || {
        let dark = theme == DiagramTheme::Dark;
        let theme = if dark { "dark" } else { "neutral" };
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            HeadlessRenderer::new()
                .with_site_config(MermaidConfig::from_value(serde_json::json!({ "theme": theme })))
                .with_diagram_id("alera-diagram")
                .render_svg_resvg_safe_sync(source)
        }));
        match drawn {
            // The renderer paints white behind every theme, which hides the
            // light lines and labels of the dark one.
            Ok(Ok(Some(svg))) if dark => {
                Ok(Arc::new(svg.replacen("background-color:white", "background-color:transparent", 1).into_bytes()))
            }
            Ok(Ok(Some(svg))) => Ok(Arc::new(svg.into_bytes())),
            Ok(Ok(None)) => Err("No Mermaid diagram found".into()),
            Ok(Err(error)) => Err(error.to_string().into()),
            Err(_) => Err("The Mermaid renderer stopped".into()),
        }
    })
}

/// Natural size of a drawn diagram, from its `viewBox`.
pub fn svg_size(svg: &[u8]) -> Option<(f32, f32)> {
    let text = std::str::from_utf8(svg).ok()?;
    let root = &text[text.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let numbers = root.split_once("viewBox=\"")?.1.split('"').next()?;
    let numbers = numbers.split([' ', ',']).filter_map(|part| part.parse::<f32>().ok()).collect::<Vec<_>>();
    match numbers[..] {
        [_, _, width, height] if width > 0. && height > 0. => Some((width, height)),
        _ => None,
    }
}

/// `None` when the text is not LaTeX this engine can lay out.
pub fn render_formula(latex: &str, display: bool, rgb: u32) -> Option<Arc<Formula>> {
    static CACHE: Cache<(String, bool, u32), Option<Arc<Formula>>> = LazyLock::new(Default::default);
    if latex.trim().is_empty() || latex.len() > MAX_FORMULA_BYTES || nesting(latex) > MAX_FORMULA_NESTING {
        return None;
    }
    cached(&CACHE, (latex.to_owned(), display, rgb), || {
        catch_unwind(AssertUnwindSafe(|| {
            let tree = ratex_parser::parse(latex).ok()?;
            let channel = |shift: u32| ((rgb >> shift) & 0xff) as f32 / 255.;
            let options = ratex_layout::LayoutOptions::default()
                .with_style(if display { ratex_types::MathStyle::Display } else { ratex_types::MathStyle::Text })
                .with_color(ratex_types::Color { r: channel(16), g: channel(8), b: channel(0), a: 1. });
            let list = ratex_layout::to_display_list(&ratex_layout::layout(&tree, &options));
            // Drawn at the size it is shown, plus room for strokes at the edge.
            const PIXELS_PER_EM: f64 = 20.;
            const PADDING: f64 = 1.;
            let svg = ratex_svg::render_to_svg_with_color_syntax(&list, &ratex_svg::SvgOptions {
                font_size: PIXELS_PER_EM, padding: PADDING, stroke_width: PIXELS_PER_EM * 0.04,
                embed_glyphs: true, font_dir: String::new(),
            }, ratex_svg::SvgColorSyntax::Rgb);
            let em = |size: f64| ((size * PIXELS_PER_EM + PADDING) / PIXELS_PER_EM) as f32;
            let formula = Formula {
                svg: svg.into_bytes(),
                width: em(list.width) + (PADDING / PIXELS_PER_EM) as f32,
                height: em(list.height + list.depth) + (PADDING / PIXELS_PER_EM) as f32,
                baseline: em(list.height),
            };
            (list.width > 0. && formula.width.is_finite() && formula.height.is_finite()).then(|| Arc::new(formula))
        })).ok().flatten()
    })
}

fn nesting(latex: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0);
    for byte in latex.bytes() {
        match byte {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        deepest = deepest.max(depth);
    }
    deepest.max(latex.matches("\\left").count()).max(latex.matches("\\begin").count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagrams_render_in_both_themes_and_report_errors() {
        let source = "flowchart TD\n  A[開始] --> B[Done]\n";
        let dark = render_diagram(source, DiagramTheme::Dark).unwrap();
        let light = render_diagram(source, DiagramTheme::Neutral).unwrap();
        let root = std::str::from_utf8(&dark).unwrap();
        let root = &root[root.find("<svg").unwrap()..];
        let root = &root[..root.find('>').unwrap()];
        assert!(root.contains("background-color:transparent") && !root.contains("white"), "{root}");
        assert!(svg_size(&dark).is_some_and(|(width, height)| width > 20. && height > 50.));
        assert!(std::str::from_utf8(&dark).unwrap().contains("<svg") && dark != light);
        assert!(render_diagram("plain text", DiagramTheme::Dark).is_err());
        assert!(render_diagram("flowchart TD\0", DiagramTheme::Dark).is_err());
    }

    #[test]
    fn formulas_have_a_size_and_bad_ones_stay_text() {
        let formula = render_formula(r"\frac{a}{b} + \sqrt{x^2}", true, 0xffffff).unwrap();
        assert!(formula.width > 1. && formula.baseline > 0.5 && formula.baseline < formula.height);
        let svg = std::str::from_utf8(&formula.svg).unwrap();
        assert!(svg.contains("<path") && !svg.contains("<text"), "glyphs need no installed font");
        assert!(render_formula(r"\frac{a", false, 0).is_none());
        assert!(render_formula(&"{".repeat(3000), false, 0).is_none());
    }
}
