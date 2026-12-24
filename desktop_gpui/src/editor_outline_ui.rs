//! Native document outline using the existing Kit Tree-sitter grammar registry.
//! The outline is a read-only snapshot of the active unsaved document.
use alera_gpui_desktop::native_i18n::tr;
use super::*;
use gpui_kit::component::{highlighter::SyntaxHighlighter, input::Rope};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_SYMBOLS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Symbol {
    name: String,
    kind: &'static str,
    offset: usize,
    line: usize,
    depth: usize,
}

#[derive(Default)]
struct OutlineResult {
    symbols: Vec<Symbol>,
    truncated: bool,
    supported: bool,
}

fn parse_outline(language: &str, text: &str) -> OutlineResult {
    let mut parser = SyntaxHighlighter::new(language);
    if parser.language().as_ref() != language || !parser.update(None, &Rope::from(text), None) {
        return OutlineResult::default();
    }
    let Some(tree) = parser.tree() else {
        return OutlineResult::default();
    };
    let mut result = OutlineResult {
        supported: true,
        ..Default::default()
    };
    let mut stack = vec![(tree.root_node(), 0usize)];
    while let Some((node, depth)) = stack.pop() {
        let kind = match node.kind() {
            "function_item"
            | "function_declaration"
            | "function_definition"
            | "generator_function_declaration"
            | "function_signature"
            | "local_function_statement" => Some("fn"),
            "method_declaration"
            | "method_definition"
            | "constructor_declaration"
            | "constructor_definition" => Some("method"),
            "class_declaration" | "class_definition" => Some("class"),
            "struct_item" | "struct_declaration" | "struct_specifier" => Some("struct"),
            "enum_item" | "enum_declaration" | "enum_specifier" => Some("enum"),
            "trait_item" | "interface_declaration" => Some("interface"),
            "impl_item" => Some("impl"),
            "mod_item"
            | "module"
            | "namespace_definition"
            | "namespace_declaration"
            | "namespace_use_declaration" => Some("module"),
            "type_item" | "type_alias_declaration" | "type_spec" => Some("type"),
            "const_item" | "static_item" => Some("const"),
            "variable_declarator"
                if node.child_by_field_name("value").is_some_and(|value| {
                    matches!(
                        value.kind(),
                        "arrow_function" | "function_expression" | "generator_function" | "class"
                    )
                }) =>
            {
                Some("fn")
            }
            "atx_heading" | "setext_heading" => Some("heading"),
            _ => None,
        };
        let mut child_depth = depth;
        if let Some(kind) = kind {
            let mut name = node.child_by_field_name("name");
            if kind == "impl" {
                name = node.child_by_field_name("type").or(name);
            }
            // C/C++ nests a function's identifier inside its declarator.
            if name.is_none() && kind == "fn" {
                let mut declaration = node.child_by_field_name("declarator");
                while let Some(d) = declaration {
                    if matches!(
                        d.kind(),
                        "identifier" | "field_identifier" | "qualified_identifier"
                    ) {
                        name = Some(d);
                        break;
                    }
                    declaration = d.child_by_field_name("declarator");
                }
            }
            if name.is_none() {
                let mut cursor = node.walk();
                name = node.named_children(&mut cursor).find(|child| {
                    matches!(
                        child.kind(),
                        "identifier"
                            | "type_identifier"
                            | "property_identifier"
                            | "simple_identifier"
                            | "name"
                    )
                });
            }
            // Heading text is syntax-derived, never inferred from arbitrary
            // text in code fences or comments.
            if kind == "heading" {
                name = Some(node);
            }
            if let Some(name_node) = name {
                if let Ok(raw) = name_node.utf8_text(text.as_bytes()) {
                    let label = if kind == "heading" {
                        raw.lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches('#')
                            .trim()
                    } else {
                        raw.trim()
                    };
                    if !label.is_empty() {
                        if result.symbols.len() == MAX_SYMBOLS {
                            result.truncated = true;
                            break;
                        }
                        result.symbols.push(Symbol {
                            name: label.chars().take(160).collect(),
                            kind,
                            offset: name_node.start_byte(),
                            line: name_node.start_position().row + 1,
                            depth,
                        });
                        child_depth = depth.saturating_add(1);
                    }
                }
            }
        }
        let mut cursor = node.walk();
        let children: Vec<_> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev().map(|child| (child, child_depth)));
    }
    result
}

struct Request {
    instance: u64,
    path: Option<PathBuf>,
    text: String,
    language: Option<&'static str>,
    canceled: AtomicBool,
}

#[derive(Default)]
pub(super) struct OutlineUi {
    visible: bool,
    request: Option<Arc<Request>>,
    result: Option<Arc<OutlineResult>>,
}

impl OutlineUi {
    fn invalidate(&mut self) {
        if let Some(request) = self.request.take() {
            request.canceled.store(true, Ordering::Release);
        }
        self.result = None;
    }
}

impl Drop for OutlineUi {
    fn drop(&mut self) {
        self.invalidate();
    }
}

impl NativeEditor {
    pub(super) fn outline_visible(&self) -> bool {
        self.outline.visible
    }

    pub(super) fn toggle_outline(
        &mut self,
        _: &ToggleOutline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.outline.visible = !self.outline.visible;
        self.outline.invalidate();
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    fn outline_matches(&self, request: &Request) -> bool {
        self.active_tab_instance() == Some(request.instance)
            && self.tabs.document().is_some_and(|doc| {
                doc.path() == request.path.as_deref() && doc.content() == request.text
            })
    }

    fn refresh_outline(&mut self, cx: &mut Context<Self>) {
        self.outline.invalidate();
        cx.notify();
    }

    pub(super) fn prepare_outline(&mut self, cx: &mut Context<Self>) {
        if !self.outline.visible || self.tabs.is_empty() {
            self.outline.invalidate();
            return;
        }
        if self
            .outline
            .request
            .as_ref()
            .is_some_and(|request| self.outline_matches(request))
        {
            return;
        }
        self.outline.invalidate();
        let Some(instance) = self.active_tab_instance() else {
            return;
        };
        let request = Arc::new(Request {
            instance,
            path: self.doc().path().map(Path::to_path_buf),
            text: self.doc().content().to_owned(),
            language: kit_language(self.doc().path()),
            canceled: AtomicBool::new(false),
        });
        self.outline.request = Some(request.clone());
        let Some(language) = request.language else {
            self.outline.result = Some(Arc::new(OutlineResult::default()));
            return;
        };
        ensure_kit_grammars();
        cx.spawn(async move |editor, cx| {
            // Match Classic's edit debounce; no parse runs on the UI thread.
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            if request.canceled.load(Ordering::Acquire) {
                return;
            }
            let work = request.clone();
            let result = cx
                .background_spawn(async move {
                    if work.canceled.load(Ordering::Acquire) {
                        return OutlineResult::default();
                    }
                    parse_outline(language, &work.text)
                })
                .await;
            let _ = editor.update(cx, |editor, cx| {
                if editor.outline.visible
                    && editor
                        .outline
                        .request
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &request))
                    && editor.outline_matches(&request)
                {
                    editor.outline.result = Some(Arc::new(result));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn navigate_outline(
        &mut self,
        request: &Arc<Request>,
        symbol: &Symbol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.outline.visible
            || self.kit_has_pending_input(cx)
            || !self
                .outline
                .request
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, request))
            || !self.outline_matches(request)
            || self.doc().marked().is_some()
        {
            return;
        }
        if self
            .doc_mut()
            .apply_editor_selection(symbol.offset..symbol.offset, false)
            .is_err()
        {
            return;
        }
        self.stop_drag();
        self.line_geometry.clear();
        self.sync_kit_after_document_action(window, cx);
        self.status = format!("Outline: {} (line {})", symbol.name, symbol.line);
        window.focus(&self.focus_handle(cx), cx);
        self.navigated(cx);
    }

    pub(super) fn render_outline(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let result = self.outline.result.clone();
        let request = self.outline.request.clone();
        let count = result.as_ref().map_or(0, |r| r.symbols.len());
        let locale = self.locale;
        let message = match result.as_ref() {
            None => "Loading symbols...",
            Some(r) if !r.supported => "Outline unavailable for this file type",
            Some(_) if count == 0 => "No symbols",
            _ => "",
        };
        let mut panel = div()
            .id("editor-outline")
            .w(px(280.))
            .max_w(relative(0.45))
            .min_h_0()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(rgb(alera_gpui_desktop::visual_tokens::BORDER))
            .bg(rgb(PANEL_BG))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .h(px(alera_gpui_desktop::visual_tokens::SECTION_HEADER_HEIGHT))
                    .px_3()
                    .border_b_1()
                    .border_color(rgb(alera_gpui_desktop::visual_tokens::BORDER))
                    .child(div().flex_1().min_w_0().text_sm().child(tr(locale, "Outline")))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED_TEXT))
                            .child("Tree-sitter"),
                    )
                    .child(
                        icon_button(
                            "editor-outline-refresh",
                            UiIcon::Refresh,
                            tr(locale, "Refresh Outline"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_outline(cx))),
                    )
                    .child(
                        icon_button("editor-outline-close", UiIcon::Close, tr(locale, "Hide Outline"), false)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_outline(&ToggleOutline, window, cx)
                            })),
                    ),
            );
        if count == 0 {
            panel = panel.child(
                div()
                    .p_3()
                    .text_xs()
                    .text_color(rgb(MUTED_TEXT))
                    .child(if message.is_empty() { String::new() } else { tr(locale, message) }),
            );
        } else if let (Some(result), Some(request)) = (result, request) {
            if result.truncated {
                panel = panel.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(rgb(MUTED_TEXT))
                        .child(tr(locale, "Showing the first 1000 symbols")),
                );
            }
            panel = panel.child(
                uniform_list(
                    "editor-outline-symbols",
                    count,
                    cx.processor(move |_, range: Range<usize>, _, cx| {
                        range
                            .map(|index| {
                                let symbol = result.symbols[index].clone();
                                let request = request.clone();
                                div()
                                    .id(("editor-outline-symbol", index))
                                    .h(px(26.))
                                    .w_full()
                                    .pl(px(8. + 12. * symbol.depth.min(8) as f32))
                                    .pr_2()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .cursor_pointer()
                                    .hover(|row| {
                                        row.bg(rgb(alera_gpui_desktop::visual_tokens::ACTIVE))
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(MUTED_TEXT))
                                            .child(symbol.kind),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_sm()
                                            .truncate()
                                            .child(symbol.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(MUTED_TEXT))
                                            .child(symbol.line.to_string()),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.navigate_outline(&request, &symbol, window, cx)
                                    }))
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h_0()
                .w_full(),
            );
        }
        panel.into_any_element()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_outline_symbols(&self) -> Vec<(String, usize, usize)> {
        self.outline
            .result
            .as_ref()
            .map(|result| {
                result
                    .symbols
                    .iter()
                    .map(|symbol| (symbol.name.clone(), symbol.line, symbol.depth))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_navigate_outline(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let (Some(request), Some(symbol)) = (
            self.outline.request.clone(),
            self.outline
                .result
                .as_ref()
                .and_then(|result| result.symbols.get(index))
                .cloned(),
        ) {
            self.navigate_outline(&request, &symbol, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_rust_nested_symbols_unicode_crlf_and_comments() {
        ensure_kit_grammars();
        let text = "// fn fake() {}\r\nstruct Thing {}\r\nimpl Thing {\r\n    fn 工作() {}\r\n}\r\nfn main() {}";
        let result = parse_outline("rust", text);
        let names: Vec<_> = result
            .symbols
            .iter()
            .map(|s| (s.name.as_str(), s.line, s.depth))
            .collect();
        assert_eq!(
            names,
            [
                ("Thing", 2, 0),
                ("Thing", 3, 0),
                ("工作", 4, 1),
                ("main", 6, 0)
            ]
        );
        assert_eq!(&text[result.symbols[2].offset..][.."工作".len()], "工作");
    }

    #[test]
    fn outline_python_and_typescript() {
        ensure_kit_grammars();
        let result = parse_outline(
            "python",
            "class Example:\n    def run(self):\n        pass\n\ndef other():\n    pass",
        );
        assert_eq!(
            result
                .symbols
                .iter()
                .map(|s| (s.name.as_str(), s.depth))
                .collect::<Vec<_>>(),
            [("Example", 0), ("run", 1), ("other", 0)]
        );
        let result = parse_outline("typescript", "class Foo { bar() {} }\nconst baz = () => 1;");
        assert_eq!(
            result
                .symbols
                .iter()
                .map(|s| (s.name.as_str(), s.depth))
                .collect::<Vec<_>>(),
            [("Foo", 0), ("bar", 1), ("baz", 0)]
        );
    }

    #[test]
    fn outline_caps_symbol_count() {
        ensure_kit_grammars();
        let text = (0..1001)
            .map(|i| format!("fn item_{i}() {{}}\n"))
            .collect::<String>();
        let result = parse_outline("rust", &text);
        assert_eq!(result.symbols.len(), 1000);
        assert!(result.truncated);
    }
}
