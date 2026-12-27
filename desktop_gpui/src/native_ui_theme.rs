//! Adapt GPUI Kit's semantic component palette to the existing Alera dark
//! shell. Keep this at the application root, never hardcode per-widget fixes.

use alera_gpui_desktop::visual_tokens::{
    ACTIVE, BG, BORDER, ELEVATED, MUTED, PANEL, SELECTION, TEXT, TOOLBAR,
};
use gpui::{rgb, App};
use gpui_kit::component::theme::{Theme, ThemeColor, ThemeMode};

/// Kit explicitly defaults to Light even when Alera's shell paints dark.
/// Switching mode first is important: a later mode change reloads the palette
/// and would otherwise erase the Classic-derived color overrides.
pub(super) fn install_alera_dark_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.colors = alera_dark_palette(theme.colors);
    });
}

/// Kit consumes Tree-sitter capture names while Classic stores highlight.js
/// categories. Translate semantic colors from the existing Classic catalog,
/// without changing the shell's semantic component palette.
pub(super) fn classic_editor_highlight_theme(name: &str) -> Result<gpui_kit::component::highlighter::HighlightTheme, serde_json::Error> {
    use alera_gpui_desktop::editor_syntax_theme::palette_for_name;
    use gpui_kit::component::highlighter::{HighlightTheme, SyntaxColors};
    let palette = palette_for_name(name);
    let mapping: &[(&str, &[&str])] = &[
        ("attribute", &["attr", "attribute"]),
        ("boolean", &["literal"]),
        ("comment", &["comment"]),
        ("comment.doc", &["doctag", "comment"]),
        ("constant", &["literal", "number"]),
        ("constructor", &["title.class_", "class-title", "type"]),
        ("embedded", &["subst", "meta"]),
        ("emphasis", &["emphasis"]),
        ("emphasis.strong", &["strong"]),
        ("enum", &["type", "title.class_"]),
        ("function", &["function", "title.function_", "title"]),
        ("hint", &["comment"]),
        ("keyword", &["keyword"]),
        ("label", &["symbol", "name"]),
        ("link_text", &["link", "string"]),
        ("link_uri", &["link", "string"]),
        ("number", &["number", "literal"]),
        ("operator", &["operator"]),
        ("predictive", &["comment"]),
        ("preproc", &["meta-keyword", "meta"]),
        ("primary", &["root"]),
        ("property", &["property", "attr", "variable"]),
        ("punctuation", &["punctuation"]),
        ("punctuation.bracket", &["punctuation"]),
        ("punctuation.delimiter", &["punctuation"]),
        ("punctuation.list_marker", &["bullet", "punctuation"]),
        ("punctuation.special", &["operator", "punctuation"]),
        ("string", &["string"]),
        ("string.escape", &["char.escape", "symbol", "string"]),
        ("string.regex", &["regexp", "string"]),
        ("string.special", &["meta-string", "string"]),
        ("string.special.symbol", &["symbol", "string"]),
        ("tag", &["name", "tag"]),
        ("tag.doctype", &["meta", "tag"]),
        ("text.code.span", &["code", "string"]),
        ("text.literal", &["literal", "string"]),
        ("title", &["section", "title"]),
        ("type", &["type", "title.class_", "built_in"]),
        ("variable", &["variable"]),
        ("variable.special", &["built_in", "variable"]),
        ("variant", &["literal", "type"]),
    ];
    let mut styles = serde_json::Map::new();
    for &(capture, categories) in mapping {
        let color = palette.first_color(categories).unwrap_or(palette.foreground);
        let mut style = serde_json::Map::new();
        style.insert("color".into(), serde_json::json!(format!("#{color:06x}")));
        let modifiers = palette.first_modifier(categories).unwrap_or(0);
        if modifiers & 1 != 0 { style.insert("font_weight".into(), serde_json::json!(700)); }
        if modifiers & 2 != 0 { style.insert("font_style".into(), serde_json::json!("italic")); }
        styles.insert(capture.into(), serde_json::Value::Object(style));
    }
    let syntax: SyntaxColors = serde_json::from_value(serde_json::Value::Object(styles))?;
    let mut theme = HighlightTheme::default_dark().as_ref().clone();
    theme.name = format!("Alera Classic / {}", palette.name);
    theme.style.editor_background = Some(rgb(palette.background).into());
    theme.style.editor_foreground = Some(rgb(palette.foreground).into());
    theme.style.editor_gutter_background = Some(rgb(palette.background).into());
    theme.style.syntax = syntax;
    Ok(theme)
}

/// The Host has one global editor-theme preference. Update Kit only when
/// that preference changes, never during the frame render path.
pub(super) fn apply_classic_editor_theme(name: &str, cx: &mut App) -> bool {
    let palette = alera_gpui_desktop::editor_syntax_theme::palette_for_name(name);
    let target = format!("Alera Classic / {}", palette.name);
    if Theme::global(cx).highlight_theme.name == target { return true; }
    let Ok(highlight) = classic_editor_highlight_theme(palette.name) else { return false; };
    Theme::update(cx, |theme| theme.highlight_theme = std::sync::Arc::new(highlight));
    true
}

fn alera_dark_palette(mut colors: ThemeColor) -> ThemeColor {
    // Main window surfaces and text must match Flutter AleraTokens.
    colors.background = rgb(BG).into();
    colors.foreground = rgb(TEXT).into();
    colors.muted_foreground = rgb(MUTED).into();
    colors.table_head_foreground = rgb(MUTED).into();
    colors.border = rgb(BORDER).into();
    colors.input = rgb(BORDER).into();
    colors.caret = rgb(TEXT).into();
    colors.selection = rgb(SELECTION).into();
    colors.muted = rgb(PANEL).into();
    colors.accent = rgb(ACTIVE).into();
    colors.accent_foreground = rgb(TEXT).into();

    // Buttons: Kit's default Light buttons caused white blocks on the dark
    // Terminal tab strip. The outline/default/primary variants all inherit
    // dark surfaces without sacrificing text contrast.
    colors.button = rgb(PANEL).into();
    colors.button_foreground = rgb(TEXT).into();
    colors.button_hover = rgb(ACTIVE).into();
    colors.button_active = rgb(ACTIVE).into();
    colors.button_primary = rgb(ELEVATED).into();
    colors.button_primary_foreground = rgb(TEXT).into();
    colors.button_primary_hover = rgb(ACTIVE).into();
    colors.button_primary_active = rgb(ACTIVE).into();
    colors.button_secondary = rgb(PANEL).into();
    colors.button_secondary_foreground = rgb(TEXT).into();
    colors.button_secondary_hover = rgb(ACTIVE).into();
    colors.button_secondary_active = rgb(ACTIVE).into();
    colors.secondary = rgb(PANEL).into();
    colors.secondary_foreground = rgb(TEXT).into();
    colors.secondary_hover = rgb(ACTIVE).into();
    colors.secondary_active = rgb(ACTIVE).into();

    // Explorer/Git segmented tabs, Popups and Dialogs are also Kit-owned.
    colors.tab = rgb(PANEL).into();
    colors.tab_foreground = rgb(MUTED).into();
    colors.tab_active = rgb(ACTIVE).into();
    colors.tab_active_foreground = rgb(TEXT).into();
    colors.tab_bar = rgb(TOOLBAR).into();
    colors.tab_bar_segmented = rgb(PANEL).into();
    colors.popover = rgb(ELEVATED).into();
    colors.popover_foreground = rgb(TEXT).into();
    // Preserve Kit Dark's translucent dialog backdrop. Making this an
    // opaque Alera surface would hide the entire workbench under a modal.
    colors.list = rgb(PANEL).into();
    colors.list_active = rgb(ACTIVE).into();
    colors.list_hover = rgb(ACTIVE).into();
    colors.sidebar = rgb(PANEL).into();
    colors.sidebar_foreground = rgb(TEXT).into();
    colors.sidebar_border = rgb(BORDER).into();
    colors.sidebar_accent = rgb(ACTIVE).into();
    colors.sidebar_accent_foreground = rgb(TEXT).into();
    colors.title_bar = rgb(TOOLBAR).into();
    colors.title_bar_border = rgb(BORDER).into();
    colors.status_bar = rgb(TOOLBAR).into();
    colors.status_bar_border = rgb(BORDER).into();
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_controls_share_alera_shell_colors() {
        let theme = alera_dark_palette(ThemeColor::default());
        assert_eq!(theme.background, rgb(BG).into());
        assert_eq!(theme.foreground, rgb(TEXT).into());
        assert_eq!(theme.button, rgb(PANEL).into());
        assert_eq!(theme.button_foreground, rgb(TEXT).into());
        assert_eq!(theme.tab_bar_segmented, rgb(PANEL).into());
        assert_eq!(theme.tab_active, rgb(ACTIVE).into());
        assert_eq!(theme.tab_active_foreground, rgb(TEXT).into());
        assert_eq!(theme.popover, rgb(ELEVATED).into());
    }
}
