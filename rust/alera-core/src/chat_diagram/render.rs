//! What the child does: draw with `merman`, then flatten for apps that read no
//! `<style>` and no `<marker>`. Text becomes outlines, so no app needs the font
//! the layout was measured for.

use super::{Drawing, Failure, Order, MAX_SOURCE_BYTES, MAX_SVG_BYTES};
use merman::render::HeadlessRenderer;
use merman::MermaidConfig;
use std::io::{Read as _, Write as _};
use std::sync::{Arc, LazyLock};
use usvg::{fontdb, FontResolver, ImageHrefResolver, Indent, Options, Tree, WriteOptions};

/// Traditional Chinese first, or a random face with the character is taken.
const CJK_FAMILIES: &[&str] = &[
    "Microsoft JhengHei",
    "PingFang TC",
    "Noto Sans CJK TC",
    "Noto Sans TC",
    "Microsoft YaHei",
    "Noto Sans CJK SC",
];

/// Everything a flattened diagram may hold. `filter` and `fe*` are shadows,
/// which an app may leave out.
const ELEMENTS: &[&str] = &[
    "svg",
    "defs",
    "g",
    "path",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "pattern",
    "filter",
];

static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

const EDGE_GROUND: &str = "#27272a";

/// The dark theme of the engine, with slices that stand out from the ground and
/// words on edges that can be read.
fn look() -> serde_json::Value {
    serde_json::json!({
        "theme": "dark",
        "themeVariables": {
            "edgeLabelBackground": EDGE_GROUND,
            "pie1": "#3b82f6", "pie2": "#f59e0b", "pie3": "#10b981", "pie4": "#ef4444",
            "pie5": "#a855f7", "pie6": "#14b8a6", "pie7": "#ec4899", "pie8": "#84cc16",
            "pieOpacity": "1",
        },
    })
}

/// Every theme of the apps is dark, so `theme` has one answer for now.
pub fn render(source: &str, _theme: &str) -> Result<Drawing, Failure> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Failure::TooLarge);
    }
    if source.contains('\0') {
        return Err(Failure::Invalid);
    }
    let svg = HeadlessRenderer::new()
        .with_site_config(MermaidConfig::from_value(look()))
        .with_diagram_id("alera-diagram")
        .render_svg_resvg_safe_sync(source)
        .ok()
        .flatten()
        .ok_or(Failure::Invalid)?;
    flatten(&svg).map(cover_lines)
}

/// The engine draws the ground behind the words of an edge half transparent,
/// so the edge would show through the words.
fn cover_lines(mut drawing: Drawing) -> Drawing {
    let ground = format!("<path fill='{EDGE_GROUND}'");
    drawing.svg = drawing.svg.replace(
        &format!("<g opacity='0.5'>{ground}"),
        &format!("<g>{ground}"),
    );
    drawing
}

/// Turns CSS, markers and text into plain shapes.
pub fn flatten(svg: &str) -> Result<Drawing, Failure> {
    let options = Options {
        fontdb: FONTS.clone(),
        font_family: "Arial".to_owned(),
        font_resolver: fonts(),
        // Nothing outside of the drawing is read.
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    // The engine asks for white behind every theme, which the parser would
    // paint and which hides the light lines of the dark one.
    let svg = svg.replacen("background-color:white", "background-color:transparent", 1);
    let tree = Tree::from_str(&svg, &options).map_err(|_| Failure::Invalid)?;
    let written = tree.to_string(&WriteOptions {
        // Single quotes need no escaping inside JSON.
        use_single_quote: true,
        coordinates_precision: 2,
        transforms_precision: 4,
        indent: Indent::None,
        attributes_indent: Indent::None,
        ..WriteOptions::default()
    });
    // `flutter_svg` reports the empty list of definitions as unknown.
    let flat = written.replacen("<defs/>", "", 1);
    if flat.len() > MAX_SVG_BYTES {
        return Err(Failure::TooLarge);
    }
    if !is_plain(&flat) {
        return Err(Failure::Invalid);
    }
    Ok(Drawing {
        svg: flat,
        width: tree.size().width(),
        height: tree.size().height(),
    })
}

fn fonts() -> FontResolver<'static> {
    let fallback = FontResolver::default_fallback_selector();
    FontResolver {
        select_font: FontResolver::default_font_selector(),
        select_fallback: Box::new(move |character, used, fonts| {
            let chinese = is_wide(character)
                .then(|| {
                    CJK_FAMILIES.iter().find_map(|name| {
                        let families = [fontdb::Family::Name(name)];
                        let query = fontdb::Query {
                            families: &families,
                            ..fontdb::Query::default()
                        };
                        fonts.query(&query).filter(|id| !used.contains(id))
                    })
                })
                .flatten();
            chinese.or_else(|| fallback(character, used, fonts))
        }),
    }
}

fn is_wide(character: char) -> bool {
    matches!(character,
        '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}'
            | '\u{20000}'..='\u{3FFFF}')
}

/// Whether only shapes are left, and every reference stays inside.
fn is_plain(svg: &str) -> bool {
    let known = svg.split('<').skip(1).all(|rest| {
        let name = rest
            .split(|c: char| c.is_whitespace() || c == '>' || (c == '/'))
            .next()
            .unwrap_or_default();
        name.is_empty() || ELEMENTS.contains(&name) || name.starts_with("fe")
    });
    let inside = |marker: &str| svg.split(marker).skip(1).all(|rest| rest.starts_with('#'));
    known && inside("href='") && inside("url(")
}

/// One order from stdin, one answer to stdout.
pub fn run_worker() -> i32 {
    let mut order = Vec::new();
    // JSON may spend six bytes on one of the source.
    let limit = 6 * MAX_SOURCE_BYTES as u64 + 1024;
    if std::io::stdin()
        .take(limit)
        .read_to_end(&mut order)
        .is_err()
    {
        return 1;
    }
    let Ok(order) = serde_json::from_slice::<Order>(&order) else {
        return 1;
    };
    let drawn = render(&order.source, &order.theme);
    let written = serde_json::to_vec(&drawn)
        .ok()
        .and_then(|answer| std::io::stdout().write_all(&answer).ok());
    i32::from(written.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine estimates widths, so long Chinese labels are the case where
    /// outlines could leave the canvas.
    const CHINESE: &str = "flowchart TD\n  \
        A[使用者在聊天裡要求畫出整個部署流程，包含所有檢查步驟與失敗時的處理方式] -->|是否通過全部的自動測試與人工審查| B{決定}\n  \
        B --> C[發布到正式環境並通知所有相關的團隊成員]\n";

    fn assert_within(drawing: &Drawing) {
        let tree = Tree::from_str(&drawing.svg, &Options::default()).unwrap();
        let painted = tree.root().abs_stroke_bounding_box();
        assert!(
            painted.left() >= -1.0
                && painted.top() >= -1.0
                && painted.right() <= drawing.width + 1.0
                && painted.bottom() <= drawing.height + 1.0,
            "{painted:?} in {}x{}",
            drawing.width,
            drawing.height
        );
    }

    #[test]
    fn diagrams_and_charts_become_plain_shapes() {
        for source in [
            "flowchart LR\n  A[Start] --> B[Done]\n",
            CHINESE,
            "pie title 時間\n  \"寫程式\" : 60\n  \"測試\" : 40\n",
            "xychart-beta\n  x-axis [a, b, c]\n  y-axis 0 --> 10\n  bar [3, 7, 5]\n  line [2, 6, 4]\n",
        ] {
            let drawing = render(source, "dark").unwrap();
            for gone in ["<style", "<marker", "<text", "<foreignObject", "<image"] {
                assert!(!drawing.svg.contains(gone), "{gone} in {source}");
            }
            assert!(drawing.svg.contains("<path"), "{source}");
            assert_within(&drawing);
            assert!(
                !drawing
                    .svg
                    .contains("fill='#ffffff' stroke='none' d='M 0 0 L"),
                "white behind {source}"
            );
        }
    }

    #[test]
    fn words_on_an_edge_cover_the_line() {
        let source = "flowchart LR\n  A -->|pass| B\n  A -->|fail| C\n";
        let drawing = render(source, "dark").unwrap();
        let ground = format!("<path fill='{EDGE_GROUND}'");
        assert!(drawing.svg.contains(&ground), "{}", drawing.svg);
        assert!(!drawing.svg.contains("opacity='0.5'"), "{}", drawing.svg);
    }

    #[test]
    fn nothing_outside_of_the_drawing_is_kept() {
        let drawing = flatten(
            "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>\
             <script>alert(1)</script><a href='https://example.com'>\
             <rect width='5' height='5'/></a>\
             <image href='https://example.com/a.png' width='5' height='5'/></svg>",
        )
        .unwrap();
        assert!(!drawing.svg.contains("example.com") && !drawing.svg.contains("script"));
        assert!(!is_plain("<svg><a/></svg>"));
        assert!(!is_plain(
            "<svg><g fill='url(https://example.com/a)'/></svg>"
        ));
    }

    #[test]
    fn bad_sources_say_why() {
        assert_eq!(render("plain text", "dark"), Err(Failure::Invalid));
        assert_eq!(render("flowchart TD\0", "dark"), Err(Failure::Invalid));
        let long = "a".repeat(MAX_SOURCE_BYTES + 1);
        assert_eq!(render(&long, "dark"), Err(Failure::TooLarge));
    }
}
