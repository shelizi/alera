//! First experimental native GPUI file editor surface.
//!
//! The OS IME enters through EntityInputHandler; the pure EditorDocument
//! owns Unicode indexing and conflict-safe writes. A native uniform_list
//! virtualizes displayed rows beyond line 600; this still is NOT a full IDE
//! editor. Mouse and Traditional Chinese IME need independent GUI acceptance.
use crate::native_components;
use crate::native_ui_icons::{icon_button, UiIcon};
use gpui_kit::component::{
    menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
    Disableable as _,
};
use alera_gpui_desktop::editor::{
    byte_to_utf16, edge_scroll_offset, utf16_to_byte, EditorDocument, EditorLineIndex, KitLineEnding,
};
use alera_gpui_desktop::editor_session::{OpenEffect, RECOVERY_PLAINTEXT_NOTICE};
use alera_gpui_desktop::editor_syntax_theme::palette_for_name;
use alera_gpui_desktop::editor_tabs::{
    DetachedEditorTab, EditorSaveGuard, EditorTabDragIdentity, EditorTabLabel, EditorTabs,
    SaveAllReport,
};
use alera_gpui_desktop::editor_text_runs::editor_shaped_segments;
use alera_gpui_desktop::syntax_highlighting::{compose_line_styles, SyntaxHighlightCache};
use alera_gpui_desktop::visible_line_hit::{
    apply_pointer_hit, VisibleLineGeometry, VisibleLineHitSet,
};
use alera_gpui_desktop::visual_tokens::{BG as PANEL_BG, MUTED as MUTED_TEXT, TEXT as EDITOR_TEXT};
use gpui::{
    actions, div, fill, point, prelude::*, px, relative, rgb, size, uniform_list, App, Bounds,
    ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId, KeyBinding,
    LayoutId, MouseButton, PathPromptOptions, Pixels, Point, ScrollHandle, ScrollStrategy,
    ShapedLine, Style, TextRun, UTF16Selection, UniformListScrollHandle, Window,
};
use std::collections::BTreeMap;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "editor_find_ui.rs"]
mod editor_find_ui;
use editor_find_ui::EditorFindUi;
#[path = "editor_go_to_line_ui.rs"]
mod editor_go_to_line_ui;
use editor_go_to_line_ui::{GoToLineUi, ShowGoToLine};
#[path = "editor_outline_ui.rs"]
mod editor_outline_ui;
use editor_outline_ui::OutlineUi;
#[path = "editor_text_actions_ui.rs"]
mod editor_text_actions_ui;
use editor_text_actions_ui::TextActionsUi;
pub(super) use editor_find_ui::ShowFind;

const EDITOR_LINE_HEIGHT: f32 = 19.0;
// Match the Flutter desktop's neutral theme rather than the old blue-tinted
// GPUI prototype. Keep selection distinct from the editor surface.
const SELECTED_BG: u32 = 0x3b3b3b;
const COMPOSITION_COLOR: u32 = 0xe0e0e0;
// The native caret uses the active Classic syntax theme foreground.

actions!(
    alera_gpui_native_editor,
    [
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        MoveHome,
        MoveEnd,
        SelectHome,
        SelectEnd,
        DocumentStart,
        DocumentEnd,
        SelectDocumentStart,
        SelectDocumentEnd,
        UndoEdit,
        RedoEdit,
        Backspace,
        Delete,
        Newline,
        InsertIndent,
        ToggleComments,
        ToggleOutline,
        SelectAll,
        SaveFile,
        SaveAsFile,
        Paste,
        Copy,
        Cut,
        NextEditorTab,
        PreviousEditorTab,
        NewUntitledTab,
        CloseCurrentEditorTab
    ]
);

pub fn bind_editor_keys(cx: &mut App) {
    editor_find_ui::bind_find_keys(cx);
    editor_go_to_line_ui::bind_go_to_line_keys(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-o", ToggleOutline, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("cmd-shift-o", ToggleOutline, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("left", MoveLeft, Some("AleraGpuiEditor")),
        KeyBinding::new("right", MoveRight, Some("AleraGpuiEditor")),
        KeyBinding::new("up", MoveUp, Some("AleraGpuiEditor")),
        KeyBinding::new("down", MoveDown, Some("AleraGpuiEditor")),
        KeyBinding::new("shift-left", SelectLeft, Some("AleraGpuiEditor")),
        KeyBinding::new("shift-right", SelectRight, Some("AleraGpuiEditor")),
        KeyBinding::new("shift-up", SelectUp, Some("AleraGpuiEditor")),
        KeyBinding::new("shift-down", SelectDown, Some("AleraGpuiEditor")),
        KeyBinding::new("home", MoveHome, Some("AleraGpuiEditor")),
        KeyBinding::new("end", MoveEnd, Some("AleraGpuiEditor")),
        KeyBinding::new("shift-home", SelectHome, Some("AleraGpuiEditor")),
        KeyBinding::new("shift-end", SelectEnd, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-home", DocumentStart, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-end", DocumentEnd, Some("AleraGpuiEditor")),
        KeyBinding::new(
            "ctrl-shift-home",
            SelectDocumentStart,
            Some("AleraGpuiEditor"),
        ),
        KeyBinding::new("ctrl-shift-end", SelectDocumentEnd, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-up", DocumentStart, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-down", DocumentEnd, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-shift-up", SelectDocumentStart, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-shift-down", SelectDocumentEnd, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-z", UndoEdit, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-z", UndoEdit, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-y", RedoEdit, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-shift-z", RedoEdit, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-shift-z", RedoEdit, Some("AleraGpuiEditor")),
        KeyBinding::new("backspace", Backspace, Some("AleraGpuiEditor")),
        KeyBinding::new("delete", Delete, Some("AleraGpuiEditor")),
        KeyBinding::new("enter", Newline, Some("AleraGpuiEditor")),
        KeyBinding::new("tab", InsertIndent, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-/", ToggleComments, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-/", ToggleComments, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-/", ToggleComments, Some("AleraKitEditor > Input")),
        KeyBinding::new("cmd-/", ToggleComments, Some("AleraKitEditor > Input")),
        KeyBinding::new("ctrl-a", SelectAll, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-a", SelectAll, Some("AleraGpuiEditor")),
        // Preserve the document's transferable history; the rest of the
        // editing keys are handled directly by the Kit input.
        KeyBinding::new("ctrl-z", UndoEdit, Some("AleraKitEditor > Input")),
        KeyBinding::new("cmd-z", UndoEdit, Some("AleraKitEditor > Input")),
        KeyBinding::new("ctrl-y", RedoEdit, Some("AleraKitEditor > Input")),
        KeyBinding::new("ctrl-shift-z", RedoEdit, Some("AleraKitEditor > Input")),
        KeyBinding::new("cmd-shift-z", RedoEdit, Some("AleraKitEditor > Input")),
        KeyBinding::new("ctrl-s", SaveFile, Some("AleraKitEditor")),
        KeyBinding::new("cmd-s", SaveFile, Some("AleraKitEditor")),
        KeyBinding::new("ctrl-shift-s", SaveAsFile, Some("AleraKitEditor")),
        KeyBinding::new("cmd-shift-s", SaveAsFile, Some("AleraKitEditor")),
        KeyBinding::new("ctrl-n", NewUntitledTab, Some("AleraKitEditor")),
        KeyBinding::new("cmd-n", NewUntitledTab, Some("AleraKitEditor")),
        KeyBinding::new("ctrl-s", SaveFile, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-s", SaveFile, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-shift-s", SaveAsFile, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-shift-s", SaveAsFile, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-v", Paste, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-v", Paste, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-c", Copy, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-c", Copy, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-x", Cut, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-x", Cut, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-n", NewUntitledTab, Some("AleraGpuiEditor")),
        KeyBinding::new("cmd-n", NewUntitledTab, Some("AleraGpuiEditor")),
    ]);
}

#[derive(Clone)]
struct EditorTabDrag {
    identity: Option<EditorTabDragIdentity>,
}

struct EditorTabDragPreview {
    title: String,
}

impl gpui::Render for EditorTabDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        div()
            .bg(rgb(PANEL_BG))
            .px_2()
            .py_1()
            .text_sm()
            .child(self.title.clone())
    }
}

type KitEditorState = gpui_kit::component::input::EditorState;

/// A native widget is a projection of one exact live EditorDocument.
struct KitFileEditor {
    state: Entity<KitEditorState>,
    instance: u64,
    epoch: u64,
    // Raw document snapshot and its reversible LF widget projection.
    committed: String,
    widget_committed: String,
    eol: KitLineEnding,
    line_count: usize,
    widget_selection: Range<usize>,
    selection: Range<usize>,
    reversed: bool,
    composing: bool,
    _subscriptions: Vec<gpui::Subscription>,
}

/// Compare the Kit rope to its last committed projection without allocating a
/// second whole-document String for cursor, focus or blink notifications.
fn kit_buffer_matches(input: &KitEditorState, expected: &str) -> bool {
    let rope = input.text();
    if rope.len() != expected.len() { return false; }
    let mut offset = 0;
    rope.chunks().all(|chunk| {
        let end = offset + chunk.len();
        let equal = expected.as_bytes().get(offset..end) == Some(chunk.as_bytes());
        offset = end;
        equal
    })
}

/// Kit 0.9.0 ships a C# parser with an empty highlight query and does not
/// include Dart. Register the upstream queries once, before any input state
/// asks the Kit factory for a highlighter. Do not patch the Cargo cache.
pub(super) fn ensure_kit_grammars() {
    use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        let registry = LanguageRegistry::singleton();
        // C++'s upstream query only defines the language-specific additions;
        // ordinary C-compatible keywords, numbers and comments use C's base.
        if let (Some(c), Some(mut cpp)) = (registry.language("c"), registry.language("cpp")) {
            cpp.highlights = format!("{}\n{}", c.highlights, cpp.highlights).into();
            registry.register("cpp", &cpp);
        }
        registry.register("csharp", &GrammarConfig::new(
            "csharp", tree_sitter_c_sharp::LANGUAGE.into(), vec![],
            tree_sitter_c_sharp::HIGHLIGHTS_QUERY, "", "",
        ));
        registry.register("dart", &GrammarConfig::new(
            "dart", tree_sitter_dart::LANGUAGE.into(), vec![],
            tree_sitter_dart::HIGHLIGHTS_QUERY, "", tree_sitter_dart::LOCALS_QUERY,
        ));
    });
}

#[cfg(feature = "kit-interaction-smoke")]
pub(super) fn verify_kit_grammar_styles() -> Result<(), String> {
    use gpui_kit::component::{highlighter::SyntaxHighlighter, input::Rope};
    ensure_kit_grammars();
    let theme = crate::native_ui_theme::classic_editor_highlight_theme("GitHub Dark")
        .map_err(|error| error.to_string())?;
    let samples = [
        ("bash", "# comment\necho \"hello\""),
        ("c", "int main(void) { return 42; }"),
        ("cpp", "int main() { return 42; }"),
        ("csharp", "class Example { string Name = \"hello\"; } // comment"),
        ("css", "body { color: red; } /* comment */"),
        ("dart", "void main() { print('hello'); } // comment"),
        ("go", "package main\nfunc main() { println(\"hello\") }"),
        ("html", "<div class=\"test\">Hello</div>"),
        ("java", "class Example { int value = 42; }"),
        ("javascript", "const text = \"hello\"; // comment"),
        ("json", "{\"name\": \"hello\", \"number\": 42}"),
        ("markdown", "# Heading\n\n**bold** and `code`"),
        ("php", "<?php function example() { return \"hello\"; }"),
        ("python", "def example():\n    return 'hello'"),
        ("rust", "fn example() { let text = \"hello\"; }"),
        ("sql", "SELECT name FROM example WHERE value = 42;"),
        ("toml", "[section]\nname = \"hello\"\nvalue = 42"),
        ("tsx", "const App = () => <div>Hello</div>;"),
        ("typescript", "const text: string = \"hello\";"),
        ("yaml", "name: \"hello\"\nvalue: 42"),
    ];
    let mut failures = Vec::new();
    for (name, sample) in samples {
        let text = Rope::from(sample);
        let mut highlighter = SyntaxHighlighter::new(name);
        let passed = highlighter.language().as_ref() == name
            && highlighter.update(None, &text, None) && highlighter.tree().is_some()
            && highlighter.styles(&(0..sample.len()), &theme).iter().any(|(range, style)|
                !range.is_empty() && style.color.is_some() && style.color != theme.style.editor_foreground);
        if passed { println!("EDITOR_GRAMMAR_PASS {name}"); }
        else { failures.push(name); println!("EDITOR_GRAMMAR_FAIL {name}"); }
    }
    if failures.is_empty() { Ok(()) } else { Err(format!("Grammar/style failures: {failures:?}")) }
}

fn kit_language(path: Option<&Path>) -> Option<&'static str> {
    let extension = path?.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "rs" => "rust", "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript", "tsx" => "tsx",
        "php" => "php", "dart" => "dart",
        "py" => "python", "json" => "json", "toml" => "toml", "yml" | "yaml" => "yaml",
        "md" | "markdown" => "markdown", "html" | "htm" => "html", "css" => "css",
        "c" | "h" => "c", "cpp" | "hpp" | "cc" => "cpp", "cs" => "csharp",
        "go" => "go", "java" => "java", "sh" | "bash" => "bash", "sql" => "sql",
        _ => return None,
    })
}

pub struct NativeEditor {
    kit_editor_enabled: bool,
    kit_editor: Option<KitFileEditor>,
    find: EditorFindUi,
    go_to_line: GoToLineUi,
    outline: OutlineUi,
    text_actions: TextActionsUi,
    tabs: EditorTabs,
    syntax: SyntaxHighlightCache,
    show_local_tab_strip: bool,
    workspace_root: PathBuf,
    picking_save_as: bool,
    single_window_tab: bool,
    input_mount_epoch: u64,
    // The asynchronous picker checks all other live writable owners before
    // adopting its path. This hook never owns the Workbench strongly.
    workspace_save_as_guard: Option<std::rc::Rc<dyn Fn(&Path, &App) -> bool>>,
    focus: FocusHandle,
    status: String,
    line_geometry: BTreeMap<usize, EditorLineGeometry>,
    scroll: ScrollHandle,
    list_scroll: UniformListScrollHandle,
    mouse_selecting: bool,
    last_drag_position: Option<Point<Pixels>>,
    edge_scroll_running: bool,
    edge_scroll_ticks: u16,
    tab_size: usize,
    last_edit: Instant,
}

/// Geometry is produced by GPUI's actual native font shaper during paint.
/// It is not inferred from byte offsets, fixed-width guesses, or the scroll
/// position. ContentMask is the visible part of the scroll container.
fn painted_frame(row: &EditorLineGeometry) -> VisibleLineGeometry {
    VisibleLineGeometry {
        start: row.start,
        end: row.end,
        top: f32::from(row.bounds.top()),
        bottom: f32::from(row.bounds.bottom()),
        left: f32::from(row.bounds.left()),
        clip_top: f32::from(row.clip.top()),
        clip_bottom: f32::from(row.clip.bottom()),
        clip_left: f32::from(row.clip.left()),
        clip_right: f32::from(row.clip.right()),
    }
}

fn same_painted_row(row: &EditorLineGeometry, frame: &VisibleLineGeometry) -> bool {
    row.start == frame.start
        && row.end == frame.end
        && f32::from(row.bounds.top()) == frame.top
        && f32::from(row.bounds.left()) == frame.left
}

struct EditorLineGeometry {
    start: usize,
    end: usize,
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    shaped: ShapedLine,
}

impl NativeEditor {
    pub fn new(tabs: EditorTabs, cx: &mut Context<Self>) -> Self {
        // Retain the workspace even after the user closes the final tab.
        let workspace_root = tabs
            .document()
            .expect("native editor requires an initial document")
            .root()
            .to_path_buf();
        let recovered = tabs.document().is_some_and(EditorDocument::is_dirty);
        let initial_line = tabs
            .document()
            .map(|document| document.line_column().0)
            .unwrap_or(0);
        let list_scroll = UniformListScrollHandle::new();
        let scroll = list_scroll.0.borrow().base_handle.clone();
        // File-backed documents currently open with the caret at EOF.
        // A long-file editor must reveal that actual position on first paint.
        list_scroll.scroll_to_item(initial_line, ScrollStrategy::Center);
        Self {
            // Native Kit is the default for supported text; explicit 0 is the emergency rollback.
            kit_editor_enabled: std::env::var("ALERA_GPUI_KIT_EDITOR").as_deref() != Ok("0"),
            kit_editor: None,
            find: EditorFindUi::new(cx),
            go_to_line: GoToLineUi::default(),
            outline: OutlineUi::default(),
            text_actions: TextActionsUi::default(),
            tabs,
            syntax: SyntaxHighlightCache::default(),
            // Workbench owns the only visible mixed Editor/Terminal/Agent
            // strip. Keep the legacy local row opt-in for standalone views.
            show_local_tab_strip: false,
            workspace_root,
            picking_save_as: false,
            single_window_tab: false,
            input_mount_epoch: 0,
            workspace_save_as_guard: None,
            focus: cx.focus_handle(),
            status: if recovered {
                "Recovered local unsaved edit; review before saving".into()
            } else {
                "Native UTF-8 text editor (experimental)".into()
            },
            line_geometry: BTreeMap::new(),
            scroll,
            list_scroll,
            mouse_selecting: false,
            last_drag_position: None,
            edge_scroll_running: false,
            edge_scroll_ticks: 0,
            tab_size: 4,
            last_edit: Instant::now(),
        }
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(kit) = self.kit_editor.as_ref() {
            kit.state.update(cx, |state, cx| {
                let height = state.line_height().unwrap_or(px(EDITOR_LINE_HEIGHT));
                state.set_scroll_offset(point(px(0.), height * -(row as f32)), cx);
            });
        } else {
            self.list_scroll.scroll_to_item(row, ScrollStrategy::Top);
        }
        cx.notify();
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_visible_rows(&self, cx: &App) -> Option<Range<usize>> {
        if let Some(kit) = self.kit_editor.as_ref() {
            return kit.state.read(cx).visible_row_range();
        }
        Some(*self.line_geometry.keys().next()?..self.line_geometry.keys().next_back()?.saturating_add(1))
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_legacy_syntax_rows(&self) -> usize {
        self.syntax.snapshot().line_count()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_kit_state(&self) -> Option<Entity<KitEditorState>> {
        self.kit_editor.as_ref().filter(|kit| self.active_tab_instance() == Some(kit.instance)
            && kit.epoch == self.input_mount_epoch).map(|kit| kit.state.clone())
    }

    fn kit_composing(&self) -> bool {
        self.kit_editor.as_ref().is_some_and(|kit| kit.composing
            && self.active_tab_instance() == Some(kit.instance) && kit.epoch == self.input_mount_epoch)
    }

    /// Observe may not have delivered the provisional input notification yet.
    /// Never save or detach a document while the live widget differs from
    /// the committed mirror; this also covers queued committed events.
    fn kit_has_pending_input(&self, cx: &App) -> bool {
        self.kit_composing() || self.kit_editor.as_ref().is_some_and(|kit| {
            self.active_tab_instance() == Some(kit.instance) && kit.epoch == self.input_mount_epoch
                && !kit_buffer_matches(kit.state.read(cx), &kit.widget_committed)
        })
    }

    fn kit_current(&self, state: &Entity<KitEditorState>) -> bool {
        self.kit_editor.as_ref().is_some_and(|kit| kit.state.entity_id() == state.entity_id()
            && self.active_tab_instance() == Some(kit.instance) && kit.epoch == self.input_mount_epoch)
    }

    fn publish_kit_editor(&mut self, state: Entity<KitEditorState>, blurred: bool,
        window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.kit_current(&state) { return; }
        let marked = state.update(cx, |input, cx| {
            EntityInputHandler::marked_text_range(input, window, cx).is_some()
        });
        // Stale notifications cannot overwrite an external reload, find or Undo.
        if !self.kit_editor.as_ref().is_some_and(|kit| kit.committed == self.doc().content()
            && kit.selection == self.doc().selection() && kit.reversed == self.doc().selection_reversed())
        { cx.notify(); return; }
        if marked {
            if blurred {
                let _ = crate::win_ime::cancel_focused_composition();
                self.reset_kit_to_document(&state, window, cx);
            } else if let Some(kit) = self.kit_editor.as_mut() {
                if !kit.composing { kit.composing = true; cx.notify(); }
            }
            return;
        }
        let Some(kit) = self.kit_editor.as_ref() else { return; };
        let eol = kit.eol;
        let (same_text, widget_selection, reversed) = {
            let input = state.read(cx);
            (kit_buffer_matches(input, &kit.widget_committed), input.selected_range(), input.is_selection_reversed())
        };
        if same_text {
            if !kit.composing && kit.widget_selection == widget_selection && kit.reversed == reversed {
                return;
            }
            let Some(selection) = eol.from_widget_range(&kit.widget_committed, widget_selection.clone()) else {
                self.reset_kit_to_document(&state, window, cx);
                return;
            };
            if self.doc_mut().apply_editor_selection(selection.clone(), reversed).is_err() {
                self.reset_kit_to_document(&state, window, cx);
                return;
            }
            if let Some(kit) = self.kit_editor.as_mut() {
                kit.selection = selection;
                kit.widget_selection = widget_selection;
                kit.reversed = reversed;
                kit.composing = false;
            }
            cx.notify();
            return;
        }
        let widget = state.read(cx).text().to_string();
        let (Some(raw), Some(selection)) = (eol.from_widget(&widget),
            eol.from_widget_range(&widget, widget_selection.clone())) else {
            self.status = "Edit rejected: invalid Kit text or selection".into();
            self.reset_kit_to_document(&state, window, cx);
            return;
        };
        let text = raw.into_owned();
        match self.doc_mut().apply_editor_snapshot(&text, selection.clone(), reversed) {
            Ok(changed) => {
                if let Some(kit) = self.kit_editor.as_mut() {
                    kit.line_count = widget.bytes().filter(|byte| *byte == b'\n').count() + 1;
                    kit.committed = text; kit.widget_committed = widget;
                    kit.widget_selection = widget_selection;
                    kit.selection = selection; kit.reversed = reversed;
                    kit.composing = false;
                }
                if changed {
                    self.last_edit = Instant::now();
                    if let Err(error) = self.tabs.persist_draft() {
                        self.status = format!("Local recovery save failed: {error}");
                    }
                }
            }
            Err(error) => {
                self.status = format!("Edit rejected: {error}");
                self.reset_kit_to_document(&state, window, cx);
            }
        }
        cx.notify();
    }

    /// Undo/Redo and find actions must synchronize before the next native
    /// input, not wait for the next frame (which can be delayed or hidden).
    fn sync_kit_after_document_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.kit_editor.as_ref().filter(|kit| self.active_tab_instance() == Some(kit.instance)
            && kit.epoch == self.input_mount_epoch).map(|kit| kit.state.clone());
        if let Some(state) = state { self.reset_kit_to_document(&state, window, cx); }
    }

    fn reset_kit_to_document(&mut self, state: &Entity<KitEditorState>,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let text = self.doc().content().to_owned();
        let selection = self.doc().selection();
        let reversed = self.doc().selection_reversed();
        let Some(eol) = self.doc().kit_line_ending() else {
            self.kit_editor = None;
            cx.notify();
            return;
        };
        // Keep CRLF preference if this tab temporarily has no line endings.
        let eol = if !text.contains(['\r', '\n']) {
            self.kit_editor.as_ref().map(|kit| kit.eol).unwrap_or(eol)
        } else { eol };
        let widget = eol.to_widget(&text).into_owned();
        let Some(widget_selection) = eol.to_widget_range(&text, selection.clone()) else { return; };
        state.update(cx, |input, cx| {
            if !kit_buffer_matches(input, &widget) || EntityInputHandler::marked_text_range(input, window, cx).is_some() {
                input.set_value(widget.clone(), window, cx);
            }
            // Search/navigation and Undo may target text hidden by a
            // native fold. Open only the covering folds before setting the
            // exact UTF-8 selection, otherwise Kit clips it to a fold edge.
            use gpui_kit::component::input::RopeExt;
            let start = input.text().offset_to_position(widget_selection.start);
            let end = input.text().offset_to_position(widget_selection.end);
            input.unfold_at(start, cx);
            input.unfold_at(end, cx);
            input.set_selected_range_with_direction(widget_selection.clone(), reversed, cx);
        });
        if let Some(kit) = self.kit_editor.as_mut() {
            kit.line_count = widget.bytes().filter(|byte| *byte == b'\n').count() + 1;
            kit.widget_selection = widget_selection;
            kit.committed = text; kit.widget_committed = widget; kit.eol = eol;
            kit.selection = selection; kit.reversed = reversed;
            kit.composing = false;
        }
        cx.notify();
    }

    fn prepare_kit_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Option<Entity<KitEditorState>>
    {
        use gpui_kit::component::input::InputEvent;
        let instance = self.active_tab_instance()?;
        if !self.kit_editor_enabled {
            self.kit_editor = None;
            return None;
        }
        // On normal repaint nothing about the document changed. Do not
        // clone its bytes, scan for line endings, or rebuild the projection.
        if let Some(kit) = self.kit_editor.as_ref().filter(|kit| {
            kit.instance == instance && kit.epoch == self.input_mount_epoch
                && kit.committed == self.doc().content()
                && kit.selection == self.doc().selection()
                && kit.reversed == self.doc().selection_reversed()
        }) {
            return Some(kit.state.clone());
        }
        let Some(eol) = self.doc().kit_line_ending() else {
            // Preserve mixed EOL and lone CR files on the byte-exact legacy surface.
            self.kit_editor = None;
            return None;
        };
        let text = self.doc().content().to_owned();
        let selection = self.doc().selection();
        let reversed = self.doc().selection_reversed();
        let eol = if !text.contains(['\r', '\n']) {
            self.kit_editor.as_ref().filter(|kit| kit.instance == instance)
                .map(|kit| kit.eol).unwrap_or(eol)
        } else { eol };
        if self.kit_editor.as_ref().is_none_or(|kit| kit.instance != instance || kit.epoch != self.input_mount_epoch) {
            // Carry focus when a tab remounts, but do not steal it from
            // another pane or the Find bar. The retired handle is retained
            // until the deferred focus transfer has been validated.
            let retired_focus = self.kit_editor.as_ref().map(|kit| kit.state.read(cx).focus_handle(cx));
            self.kit_editor = None;
            ensure_kit_grammars();
            let language = kit_language(self.doc().path());
            let widget = eol.to_widget(&text).into_owned();
            let widget_selection = eol.to_widget_range(&text, selection.clone())?;
            let initial = widget.clone();
            let state = cx.new(|cx| {
                let input = KitEditorState::new(window, cx).line_number(true).soft_wrap(false)
                    .tab_size(gpui_kit::component::input::TabSize { tab_size: self.tab_size, hard_tabs: false })
                    .default_value(initial);
                if let Some(language) = language { input.language(language) } else { input }
            });
            if !kit_buffer_matches(state.read(cx), &widget) {
                return None;
            }
            state.update(cx, |input, cx| input.set_selected_range_with_direction(widget_selection.clone(), reversed, cx));
            let subscriptions = vec![
                cx.observe_in(&state, window, |this, state, window, cx| {
                    this.publish_kit_editor(state, false, window, cx);
                }),
                cx.subscribe_in(&state, window, |this, state, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::Change => this.publish_kit_editor(state.clone(), false, window, cx),
                        InputEvent::Blur => this.publish_kit_editor(state.clone(), true, window, cx),
                        _ => {}
                    }
                }),
            ];
            self.kit_editor = Some(KitFileEditor {
                state: state.clone(), instance, epoch: self.input_mount_epoch, committed: text,
                line_count: widget.bytes().filter(|byte| *byte == b'\n').count() + 1,
                widget_committed: widget, eol, widget_selection, selection, reversed, composing: false, _subscriptions: subscriptions,
            });
            let target = state.clone();
            cx.defer_in(window, move |this, window, cx| {
                if this.kit_current(&target) && (this.focus.is_focused(window)
                    || retired_focus.as_ref().is_some_and(|focus| focus.is_focused(window))) {
                    window.focus(&target.read(cx).focus_handle(cx), cx);
                }
            });
            return Some(state);
        }
        let kit = self.kit_editor.as_ref()?;
        let state = kit.state.clone();
        if kit.committed != text || kit.selection != selection || kit.reversed != reversed || kit.eol != eol {
            if kit.composing { let _ = crate::win_ime::cancel_focused_composition(); }
            self.reset_kit_to_document(&state, window, cx);
        }
        Some(state)
    }

    pub fn set_tab_size(&mut self, tab_size: u64, cx: &mut Context<Self>) {
        if (1..=16).contains(&tab_size) && self.tab_size != tab_size as usize {
            self.tab_size = tab_size as usize;
            if let Some(kit) = self.kit_editor.as_ref() {
                kit.state.update(cx, |input, cx| input.set_tab_size(
                    gpui_kit::component::input::TabSize { tab_size: tab_size as usize, hard_tabs: false }, cx));
            }
            cx.notify();
        }
    }

    /// Classic's Host-owned syntax theme applies to live and transferred
    /// editors without modifying the document, dirty state, or Undo history.
    pub fn set_syntax_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        let changed = self.syntax.set_theme_name(name);
        if self.kit_editor_enabled && !crate::native_ui_theme::apply_classic_editor_theme(name, cx) {
            self.status = "Kit syntax palette could not be loaded".into();
        }
        if changed { cx.notify(); }
    }

    /// Leave untitled drafts in recovery. Autosave only an idle file-backed
    /// document without any in-progress IME composition.
    pub fn autosave_if_idle(&mut self, idle_seconds: u64, cx: &mut Context<Self>) {
        if !self.tabs.is_empty()
            && self.doc().is_dirty()
            && self.doc().path().is_some()
            && self.doc().marked().is_none()
            && self.last_edit.elapsed() >= Duration::from_secs(idle_seconds.clamp(1, 60))
        {
            self.save(cx);
        }
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    pub fn set_tab_capacity(&mut self, capacity: usize) {
        self.tabs.set_capacity(capacity);
    }

    pub fn set_single_window_tab(&mut self) {
        self.single_window_tab = true;
        self.tabs.set_capacity(1);
    }

    pub fn set_workspace_save_as_guard(&mut self, guard: std::rc::Rc<dyn Fn(&Path, &App) -> bool>) {
        self.workspace_save_as_guard = Some(guard);
    }

    pub fn can_receive_tab(&self, cx: &App) -> bool {
        !self.picking_save_as && !self.kit_has_pending_input(cx) && self.tabs.document().is_none_or(|document| document.marked().is_none())
    }

    pub fn can_transfer_tab(&self, instance: u64, cx: &App) -> bool {
        self.can_receive_tab(cx) && self.tabs.can_take_for_pane(instance)
    }

    /// The platform destroyed the original IME owner. Cancel only its
    /// uncommitted preedit, never Undo a committed document change.
    pub fn cancel_preedit_after_window_loss(&mut self, cx: &mut Context<Self>) {
        self.kit_editor = None;
        self.input_mount_epoch = self.input_mount_epoch.wrapping_add(1);
        if self.tabs.document().is_some_and(|document| document.marked().is_some()) {
            self.doc_mut().undo();
            self.edit_result(Ok(()), cx);
        }
    }

    pub fn persist_transfer_drafts(&self) -> io::Result<()> {
        self.tabs.persist_draft()
    }

    pub fn document(&self) -> &EditorDocument {
        self.doc()
    }

    /// Reconcile the live Kit caret and unsaved text before an LSP request.
    pub fn capture_navigation_snapshot(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Option<alera_gpui_desktop::native_language_worker::EditorNavigationSnapshot>
    {
        if let Some(state) = self.kit_editor.as_ref().map(|kit| kit.state.clone()) {
            self.publish_kit_editor(state, false, window, cx);
        }
        self.navigation_snapshot(cx)
    }

    pub fn navigation_snapshot(&self, cx: &App)
        -> Option<alera_gpui_desktop::native_language_worker::EditorNavigationSnapshot>
    {
        if self.kit_has_pending_input(cx) { return None; }
        let document = self.tabs.document()?;
        if document.marked().is_some() { return None; }
        Some(alera_gpui_desktop::native_language_worker::EditorNavigationSnapshot {
            instance: self.active_tab_instance()?,
            epoch: self.input_mount_epoch,
            root: document.root().to_path_buf(),
            path: document.path()?.to_path_buf(),
            text: document.content().to_owned(),
            cursor: document.cursor(),
            selection: document.selection(),
            reversed: document.selection_reversed(),
        })
    }

    /// Borrow the committed tab mirror without changing the active pane.
    /// Refuse a live widget that has not reconciled, including IME preedit.
    pub fn navigation_content_for_instance(&self, instance: u64, cx: &App) -> Option<&str> {
        if self.active_tab_instance() == Some(instance) {
            if self.kit_has_pending_input(cx) || self.tabs.document().is_some_and(|doc| doc.marked().is_some()) {
                return None;
            }
        }
        self.tabs.content_for_instance(instance)
    }

    pub fn navigation_target_hash(&self, instance: u64, cx: &App) -> Option<u64> {
        if self.active_tab_instance() == Some(instance) && self.kit_has_pending_input(cx) {
            return None;
        }
        self.tabs.content_for_instance(instance).map(alera_gpui_desktop::native_language_server::navigation_text_hash)
    }

    pub fn status_text(&self) -> &str {
        &self.status
    }

    /// For a standalone native editor without the Workbench's common strip.
    pub fn set_local_tab_strip_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.show_local_tab_strip != visible {
            self.show_local_tab_strip = visible;
            if !visible {
            }
            cx.notify();
        }
    }

    /// File-backed tabs can be restored across restarts by their checked
    /// workspace paths; scratch buffers stay under draft recovery ownership.
    pub fn file_backed_tab_instances(&self) -> Vec<(u64, PathBuf)> {
        self.tabs.file_backed_instances()
    }

    pub fn file_path_for_instance(&self, instance: u64) -> Option<&Path> {
        self.tabs.file_path_for_instance(instance)
    }

    pub fn dirty_content_for_instance(&self, instance: u64) -> Option<&str> {
        self.tabs.dirty_content_for_instance(instance)
    }

    pub fn reload_file_instance(
        &mut self,
        instance: u64,
        expected_path: &Path,
        confirmed_content: Option<&str>,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        if self.kit_has_pending_input(cx) {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "Finish editor composition before reload"));
        }
        self.tabs
            .reload_file_instance(instance, expected_path, confirmed_content)?;
        self.line_geometry.clear();
        self.mouse_selecting = false;
        if self.active_tab_instance() == Some(instance) {
            self.reveal_caret();
        }
        self.status = "Document reloaded from disk".into();
        cx.notify();
        Ok(())
    }

    /// Pair local untitled drafts with their stable on-disk recovery identity.
    /// The Workbench layout persists only this opaque ID, never the text.
    pub fn scratch_tab_instances(&self) -> Vec<(u64, String)> {
        self.tabs.scratch_tab_instances()
    }

    /// An immutable content snapshot for a second-pane read-only projection.
    /// The returned text never becomes part of the saved pane layout.
    pub fn tab_content_snapshot(&self, instance: u64) -> Option<String> {
        self.tabs
            .content_for_instance(instance)
            .map(ToOwned::to_owned)
    }

    pub fn discard_armed(&self) -> bool {
        self.tabs.discard_armed()
    }

    pub fn open_in_place(
        &mut self,
        root: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> io::Result<OpenEffect> {
        if self.kit_has_pending_input(cx) {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "Finish editor composition before opening another file"));
        }
        let effect = self.tabs.open_file(root, path)?;
        self.workspace_root = root.to_path_buf();
        if !matches!(effect, OpenEffect::AlreadyOpen) {
            self.line_geometry.clear();
            self.mouse_selecting = false;
            self.status = if matches!(effect, OpenEffect::Focused) {
                effect.status()
            } else if self.doc().is_dirty() {
                "Recovered local unsaved edit; review before saving".into()
            } else {
                "Native UTF-8 text editor (experimental)".into()
            };
            self.reveal_caret();
            cx.notify();
        }
        Ok(effect)
    }

    /// Locate a content-search hit in the active native editor. The path
    /// guard prevents a failed open from moving another document's caret.
    pub fn navigate_to_content_hit(
        &mut self,
        path: &Path,
        line: usize,
        column: usize,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        if self.kit_has_pending_input(cx) {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "Finish editor composition before navigating"));
        }
        if self.doc().path() != Some(path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Search result does not match the active editor",
            ));
        }
        self.doc_mut().navigate_to_content_hit(line, column)?;
        self.stop_drag();
        self.line_geometry.clear();
        self.reveal_caret();
        self.status = format!("Navigated to content search result {line}:{column}");
        cx.notify();
        Ok(())
    }

    pub fn navigate_to_content_hit_in_window(
        &mut self, path: &Path, line: usize, column: usize,
        window: &mut Window, cx: &mut Context<Self>,
    ) -> io::Result<()> {
        self.navigate_to_content_hit(path, line, column, cx)?;
        self.sync_kit_after_document_action(window, cx);
        // Prepare the newly opened target before the caller focuses it.
        // Otherwise the legacy focus handle disappears on the next paint
        // when the actual Kit input is mounted.
        let _ = self.prepare_kit_editor(window, cx);
        Ok(())
    }

    pub fn open_scratch(&mut self, root: &Path, cx: &mut Context<Self>) -> io::Result<OpenEffect> {
        if self.kit_has_pending_input(cx) {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "Finish editor composition before opening another tab"));
        }
        let effect = self.tabs.open_scratch(root)?;
        self.workspace_root = root.to_path_buf();
        self.line_geometry.clear();
        self.mouse_selecting = false;
        self.status = effect.status();
        self.reveal_caret();
        cx.notify();
        Ok(effect)
    }

    /// Explicitly make an editable scratch copy of a Git revision or other
    /// read-only snapshot. The source file and Git object are never opened
    /// for writing; Save As uses normal scratch document safeguards.
    pub fn open_scratch_with_text(
        &mut self,
        root: &Path,
        text: &str,
        cx: &mut Context<Self>,
    ) -> io::Result<OpenEffect> {
        let effect = self.open_scratch(root, cx)?;
        let document = self.tabs.document_mut().ok_or_else(|| {
            io::Error::new(io::ErrorKind::Other, "New scratch document unavailable")
        })?;
        document.replace(None, text)?;
        self.status = "Copied Git original into new editable scratch; Save As to keep it".into();
        cx.notify();
        Ok(effect)
    }

    pub fn activate_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.kit_has_pending_input(cx) {
            self.status = "Finish editor composition before switching tabs".into();
            cx.notify();
            return;
        }
        if self.tabs.activate(index) {
            self.line_geometry.clear();
            self.mouse_selecting = false;
            self.status = "Switched editor file".into();
            self.reveal_caret();
            cx.notify();
        }
    }

    /// Read-only projection consumed by the mixed Host/Editor tab strip.
    pub fn tab_instances(&self) -> Vec<(u64, EditorTabLabel)> {
        self.tabs
            .tab_labels()
            .into_iter()
            .enumerate()
            .filter_map(|(index, label)| {
                self.tabs
                    .tab_instance_at(index)
                    .map(|instance| (instance, label))
            })
            .collect()
    }

    pub fn active_tab_instance(&self) -> Option<u64> {
        self.tabs.tab_instance_at(self.tabs.active_index()?)
    }

    pub fn contains_tab_instance(&self, instance: u64) -> bool {
        self.tabs.index_for_instance(instance).is_some()
    }

    pub fn activate_tab_instance(&mut self, instance: u64, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.tabs.index_for_instance(instance) else {
            return false;
        };
        self.activate_tab(index, cx);
        self.active_tab_instance() == Some(instance)
    }

    /// Align native keyboard traversal with the restored workbench strip.
    pub fn restore_tab_order_by_instances(
        &mut self,
        desired: &[u64],
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = self.tabs.restore_order_by_instances(desired);
        if changed {
            cx.notify();
        }
        changed
    }
    pub fn close_tab_instance(&mut self, instance: u64, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.tabs.index_for_instance(instance) else {
            return false;
        };
        self.close_editor_tab(index, false, cx);
        !self.contains_tab_instance(instance)
    }

    /// Only the explicit workbench confirmation dialog calls this method.
    pub fn close_tab_instance_confirmed_discard(
        &mut self,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.kit_has_pending_input(cx) { return false; }
        let effect = self.tabs.close_tab_confirmed_discard(instance);
        let closed = effect.closed();
        self.apply_tab_close_effect(effect, cx);
        closed
    }

    fn new_untitled_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.workspace_root.clone();
        match self.open_scratch(&root, cx) {
            Ok(_) => window.focus(&self.focus, cx),
            Err(error) => {
                self.status = format!("Cannot create new file: {error}");
                cx.notify();
            }
        }
    }

    fn new_untitled_action(
        &mut self,
        _: &NewUntitledTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_untitled_tab(window, cx);
    }

    fn close_current_tab_action(
        &mut self,
        _: &CloseCurrentEditorTab,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.single_window_tab {
            self.status = "Use Move to Main Window before closing this editor".into();
            cx.notify();
            return;
        }
        if let Some(index) = self.tabs.active_index() {
            // Ctrl+W closes clean tabs. Dirty drafts are never discarded by
            // a shortcut; the tab's explicit Close / Confirm remains required.
            self.close_editor_tab(index, false, cx);
        }
    }

    fn next_editor_tab(&mut self, _: &NextEditorTab, _: &mut Window, cx: &mut Context<Self>) {
        if !self.kit_has_pending_input(cx) && self.tabs.activate_next() {
            self.on_tab_navigation(cx);
        }
    }

    fn previous_editor_tab(
        &mut self,
        _: &PreviousEditorTab,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.kit_has_pending_input(cx) && self.tabs.activate_previous() {
            self.on_tab_navigation(cx);
        }
    }

    fn on_tab_navigation(&mut self, cx: &mut Context<Self>) {
        self.line_geometry.clear();
        self.mouse_selecting = false;
        self.status = "Switched editor tab".into();
        self.reveal_caret();
        cx.notify();
    }

    fn close_other_clean_tabs(&mut self, cx: &mut Context<Self>) {
        if self.kit_has_pending_input(cx) { return; }
        if let Some(keep) = self.tabs.active_index() {
            let outcome = self.tabs.close_clean_others(keep);
            self.status = format!(
                "Closed {} other tab(s); {} unsaved tab(s) kept",
                outcome.closed, outcome.blocked
            );
            self.line_geometry.clear();
            self.reveal_caret();
            cx.notify();
        }
    }

    fn close_clean_tabs_to_right(&mut self, cx: &mut Context<Self>) {
        if self.kit_has_pending_input(cx) { return; }
        if let Some(keep) = self.tabs.active_index() {
            let outcome = self.tabs.close_clean_to_right(keep);
            self.status = format!(
                "Closed {} tab(s) to right; {} unsaved tab(s) kept",
                outcome.closed, outcome.blocked
            );
            self.line_geometry.clear();
            self.reveal_caret();
            cx.notify();
        }
    }

    /// A popup is bound to the tab's render-time identity and revision.
    /// Right-click never selects a different tab, and an old menu cannot
    /// close a replacement buffer after an edit, move or tab transfer.
    fn tab_context_menu(
        owner: gpui::WeakEntity<Self>,
        guard: Option<EditorSaveGuard>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
        move |mut menu, _, _| {
            for (label, action) in [
                ("Close", 0),
                ("Close Others", 1),
                ("Close to Right", 2),
            ] {
                let owner = owner.clone();
                let guard = guard.clone();
                menu = menu.item(PopupMenuItem::new(label)
                    .disabled(guard.is_none())
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |editor, cx| {
                            let index = guard.as_ref().and_then(|guard| editor.tabs.index_for_guard(guard));
                            let Some(index) = index else {
                                editor.status = "Editor tab changed; reopen its context menu".into();
                                cx.notify();
                                return;
                            };
                            match action {
                                0 => editor.close_editor_tab(index, false, cx),
                                1 | 2 => {
                                    if editor.kit_has_pending_input(cx) { return; }
                                    if editor.single_window_tab {
                                        editor.status = "Use Move to Main Window before closing this editor".into();
                                        cx.notify();
                                        return;
                                    }
                                    let report = if action == 1 {
                                        editor.tabs.close_clean_others(index)
                                    } else {
                                        editor.tabs.close_clean_to_right(index)
                                    };
                                    let scope = if action == 1 { "other" } else { "right-side" };
                                    editor.status = format!("Closed {} {scope} tab(s); {} unsaved tab(s) kept", report.closed, report.blocked);
                                    editor.line_geometry.clear();
                                    if !editor.tabs.is_empty() {
                                        editor.reveal_caret();
                                    }
                                    cx.notify();
                                }
                                _ => {}
                            }
                        });
                    }));
            }
            menu
        }
    }

    pub fn tabs_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Transfer ownership of this exact live document to another native
    /// viewport. Dirty edits, undo history and recovery remain inside the
    /// detached EditorSession, never re-opened from disk or force-closed.
    pub fn take_tab_for_pane(
        &mut self,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> Option<DetachedEditorTab> {
        if !self.can_transfer_tab(instance, cx) {
            return None;
        }
        let detached = self.tabs.take_for_pane(instance)?;
        self.input_mount_epoch = self.input_mount_epoch.wrapping_add(1);
        self.stop_drag();
        self.line_geometry.clear();
        if !self.tabs.is_empty() {
            self.reveal_caret();
        }
        self.status = "Moved editor buffer to another pane".into();
        cx.notify();
        Some(detached)
    }

    /// Insert a live detached tab; return it unchanged on rejection so that
    /// Workbench can put it back into the source owner.
    pub fn install_tab_from_pane(
        &mut self,
        detached: DetachedEditorTab,
        cx: &mut Context<Self>,
    ) -> Result<(), DetachedEditorTab> {
        if !self.can_receive_tab(cx) {
            return Err(detached);
        }
        self.tabs.insert_from_pane(detached)?;
        self.input_mount_epoch = self.input_mount_epoch.wrapping_add(1);
        self.stop_drag();
        self.line_geometry.clear();
        self.reveal_caret();
        self.status = "Editor buffer moved into this pane".into();
        cx.notify();
        Ok(())
    }

    pub fn close_editor_tab(&mut self, index: usize, discard: bool, cx: &mut Context<Self>) {
        if self.kit_has_pending_input(cx) { self.status = "Finish IME composition before closing the editor".into(); cx.notify(); return; }
        if self.single_window_tab {
            self.status = "Use Move to Main Window before closing this editor".into();
            cx.notify();
            return;
        }
        let effect = self.tabs.close_tab(index, discard);
        self.apply_tab_close_effect(effect, cx);
    }

    fn apply_tab_close_effect(
        &mut self,
        effect: alera_gpui_desktop::editor_session::CloseEffect,
        cx: &mut Context<Self>,
    ) {
        self.status = effect.status();
        if effect.closed() {
            self.line_geometry.clear();
            self.mouse_selecting = false;
            if !self.tabs.is_empty() {
                self.reveal_caret();
            }
        }
        cx.notify();
    }

    pub fn close_editor(
        &mut self,
        discard: bool,
        cx: &App,
    ) -> alera_gpui_desktop::editor_session::CloseEffect {
        if self.kit_has_pending_input(cx) { return alera_gpui_desktop::editor_session::CloseEffect::RefusedUnsaved; }
        let effect = self.tabs.close_active(discard);
        if effect.closed() {
            self.line_geometry.clear();
            self.mouse_selecting = false;
        }
        effect
    }

    pub fn switch_allowed(&self, cx: &App) -> Result<(), &'static str> {
        if self.kit_has_pending_input(cx) { return Err("Finish IME composition before switching workspace"); }
        self.tabs.can_switch_workspace()
    }

    fn doc(&self) -> &EditorDocument {
        self.tabs.document().expect("native editor is installed")
    }

    fn doc_mut(&mut self) -> &mut EditorDocument {
        self.tabs
            .document_mut()
            .expect("native editor is installed")
    }

    pub fn has_unsaved_changes(&self, cx: &App) -> bool {
        // Inactive tabs may contain unsaved edits even if the current tab
        // is clean. Explorer mutations must not overlook their buffers.
        self.kit_has_pending_input(cx) || self.tabs.can_switch_workspace().is_err()
    }

    /// GPUI's native uniform list uses absolute source line indices and only
    /// constructs visible rows, so navigation works beyond line 600.
    fn reveal_caret(&self) {
        let line = self.doc().line_column().0;
        self.list_scroll
            .scroll_to_item(line, ScrollStrategy::Center);
    }

    fn next_edge_scroll(&self) -> Option<f32> {
        let pointer = self.last_drag_position?;
        let viewport = self.scroll.bounds();
        edge_scroll_offset(
            f32::from(pointer.y),
            f32::from(viewport.top()),
            f32::from(viewport.bottom()),
            f32::from(self.scroll.offset().y),
            f32::from(self.scroll.max_offset().y),
        )
    }

    fn stop_drag(&mut self) {
        self.mouse_selecting = false;
        self.last_drag_position = None;
        self.edge_scroll_ticks = 0;
        // An active timer will observe !mouse_selecting and end itself.
    }

    fn ensure_drag_autoscroll(&mut self, cx: &mut Context<Self>) {
        if self.edge_scroll_running || self.next_edge_scroll().is_none() {
            return;
        }
        self.edge_scroll_running = true;
        self.edge_scroll_ticks = 0;
        // Only one 40ms timer per active pointer drag. It terminates after
        // release, at scroll bounds, on entity destruction or after a bounded
        // 10s fallback in case the OS loses the release event.
        cx.spawn(async move |editor, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            match editor.update(cx, |editor, cx| editor.tick_drag_autoscroll(cx)) {
                Ok(true) => {}
                Ok(false) | Err(_) => break,
            }
        })
        .detach();
    }

    fn tick_drag_autoscroll(&mut self, cx: &mut Context<Self>) -> bool {
        const MAX_TICKS: u16 = 250;
        if !self.mouse_selecting || self.edge_scroll_ticks >= MAX_TICKS {
            self.edge_scroll_running = false;
            return false;
        }
        let Some(offset_y) = self.next_edge_scroll() else {
            self.edge_scroll_running = false;
            return false;
        };
        self.edge_scroll_ticks += 1;
        let offset = self.scroll.offset();
        self.scroll.set_offset(point(offset.x, px(offset_y)));
        if let Some(position) = self.last_drag_position {
            let offset = self.pointer_index_at(position);
            let _ = apply_pointer_hit(self.doc_mut(), offset, true);
        }
        cx.notify();
        true
    }

    fn pointer_index_at(&self, position: Point<Pixels>) -> Option<usize> {
        let document = self.tabs.document()?;
        let stored: Vec<&EditorLineGeometry> = self.line_geometry.values().collect();
        let frames: Vec<VisibleLineGeometry> = stored.iter().copied().map(painted_frame).collect();
        let mut hits = VisibleLineHitSet::default();
        hits.replace(frames);
        let shaped = |frame: &VisibleLineGeometry| {
            stored.iter().find(|row| {
                row.start == frame.start
                    && row.end == frame.end
                    && f32::from(row.bounds.top()) == frame.top
                    && f32::from(row.bounds.left()) == frame.left
            })
        };
        hits.pointer_offset(
            document.content(),
            f32::from(position.x),
            f32::from(position.y),
            |frame, index| {
                shaped(frame)
                    .map(|row| f32::from(row.shaped.x_for_index(index)))
                    .unwrap_or(0.0)
            },
            |frame, local_x| {
                shaped(frame)
                    .map(|row| row.shaped.closest_index_for_x(px(local_x)))
                    .unwrap_or(0)
            },
        )
    }

    fn pointer_down(&mut self, event: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let offset = self.pointer_index_at(event.position);
        match apply_pointer_hit(self.doc_mut(), offset, event.modifiers.shift) {
            Ok(true) => {
                self.mouse_selecting = true;
                self.last_drag_position = Some(event.position);
            }
            Ok(false) => {}
            Err(error) => self.status = format!("Pointer input blocked: {error}"),
        }
        cx.notify();
    }

    fn pointer_move(&mut self, event: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.mouse_selecting {
            return;
        }
        if !event.dragging() {
            self.stop_drag();
            return;
        }
        self.last_drag_position = Some(event.position);
        let offset = self.pointer_index_at(event.position);
        if apply_pointer_hit(self.doc_mut(), offset, true).unwrap_or(false) {
            cx.notify();
        }
        self.ensure_drag_autoscroll(cx);
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> bool {
        if self.kit_has_pending_input(cx) { self.status = "Finish IME composition before saving".into(); cx.notify(); return false; }
        let commit = self.tabs.save();
        let wrote = commit.wrote_file();
        self.status = commit.status();
        cx.notify();
        wrote
    }

    pub fn save_all(&mut self, cx: &mut Context<Self>) -> SaveAllReport {
        if self.kit_has_pending_input(cx) { let report = SaveAllReport { composing: 1, ..Default::default() }; self.status = report.status(); cx.notify(); return report; }
        let report = self.tabs.save_all();
        self.status = report.status();
        cx.notify();
        report
    }

    /// A bulk save can only finish an untitled file after the user chooses
    /// its destination. Activate one such tab and use the guarded picker.
    pub fn prompt_first_dirty_untitled_save_as(&mut self, cx: &mut Context<Self>) -> bool {
        if self.kit_has_pending_input(cx) { return false; }
        let Some(index) = self.tabs.first_dirty_untitled_index() else {
            return false;
        };
        self.activate_tab(index, cx);
        self.prompt_save_as(cx);
        true
    }

    /// Flutter-like Save on an untitled tab opens the native Save As dialog.
    /// The response is scoped to the original editor tab; switching tabs,
    /// closing/reopening or reordering while the dialog is open cancels it.
    pub fn prompt_save_as(&mut self, cx: &mut Context<Self>) {
        if self.kit_has_pending_input(cx) { self.status = "Finish IME composition before Save As".into(); cx.notify(); return; }
        if self.picking_save_as {
            self.status = "A Save As dialog is already open".into();
            cx.notify();
            return;
        }
        let Some(guard) = self.tabs.active_save_guard() else {
            self.status = "Open or create a file before saving".into();
            cx.notify();
            return;
        };
        self.picking_save_as = true;
        self.status = "Choose a workspace path for Save As".into();
        cx.notify();
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Save As".into()),
        });
        cx.spawn(async move |editor, cx| {
            let response = selection.await;
            editor
                .update(cx, |editor, cx| {
                    editor.picking_save_as = false;
                    match response {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.into_iter().next() {
                                let allowed = editor.tabs.document()
                                    .and_then(|document| document.checked_save_as_destination(&path).ok())
                                    .is_some_and(|destination| editor.workspace_save_as_guard.as_ref()
                                        .is_none_or(|guard| guard(&destination, cx)));
                                if editor.workspace_save_as_guard.is_some() && !allowed {
                                    editor.status = "Save As refused: invalid destination or another Editor owns this path".into();
                                    cx.notify();
                                    return;
                                }
                                match editor.tabs.save_as_if_current(&guard, &path, false) {
                                    Some(commit) => {
                                        if commit.wrote_file() {
                                            editor.line_geometry.clear();
                                        }
                                        editor.status = commit.status();
                                    }
                                    None => {
                                        editor.status =
                                            "Save As canceled: editor tab changed while choosing path".into();
                                    }
                                }
                            }
                        }
                        Ok(Ok(None)) => editor.status = "Save As canceled".into(),
                        Ok(Err(error)) => editor.status = format!("Save As failed: {error}"),
                        Err(error) => editor.status = format!("Save As canceled: {error}"),
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn navigated(&self, cx: &mut Context<Self>) {
        self.reveal_caret();
        cx.notify();
    }

    fn move_left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_left();
        self.navigated(cx);
    }
    fn move_right(&mut self, _: &MoveRight, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_right();
        self.navigated(cx);
    }
    fn move_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_up(false);
        self.navigated(cx);
    }
    fn move_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_down(false);
        self.navigated(cx);
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().select_left();
        self.navigated(cx);
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().select_right();
        self.navigated(cx);
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_up(true);
        self.navigated(cx);
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_down(true);
        self.navigated(cx);
    }
    fn move_home(&mut self, _: &MoveHome, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_home(false);
        self.navigated(cx);
    }
    fn move_end(&mut self, _: &MoveEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_end(false);
        self.navigated(cx);
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_home(true);
        self.navigated(cx);
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_end(true);
        self.navigated(cx);
    }
    fn document_start(&mut self, _: &DocumentStart, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_document_start(false);
        self.navigated(cx);
    }
    fn document_end(&mut self, _: &DocumentEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().move_document_end(false);
        self.navigated(cx);
    }
    fn select_document_start(
        &mut self,
        _: &SelectDocumentStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.doc_mut().move_document_start(true);
        self.navigated(cx);
    }
    fn select_document_end(
        &mut self,
        _: &SelectDocumentEnd,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.doc_mut().move_document_end(true);
        self.navigated(cx);
    }
    fn undo_edit(&mut self, _: &UndoEdit, window: &mut Window, cx: &mut Context<Self>) {
        if !self.kit_has_pending_input(cx) && self.doc_mut().undo() {
            self.sync_kit_after_document_action(window, cx);
            self.edit_result(Ok(()), cx);
        }
    }
    fn redo_edit(&mut self, _: &RedoEdit, window: &mut Window, cx: &mut Context<Self>) {
        if !self.kit_has_pending_input(cx) && self.doc_mut().redo() {
            self.sync_kit_after_document_action(window, cx);
            self.edit_result(Ok(()), cx);
        }
    }
    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let result = self.doc_mut().backspace();
        self.edit_result(result, cx);
    }
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        let result = self.doc_mut().delete_forward();
        self.edit_result(result, cx);
    }
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        if self.doc_mut().marked().is_some() {
            return;
        }
        let result = self.doc_mut().replace(None, "\n");
        self.edit_result(result, cx);
    }
    fn insert_indent(&mut self, _: &InsertIndent, _: &mut Window, cx: &mut Context<Self>) {
        if self.doc_mut().marked().is_some() {
            return;
        }
        let indent = " ".repeat(self.tab_size);
        let result = self.doc_mut().replace(None, &indent);
        self.edit_result(result, cx);
    }
    fn toggle_comments(&mut self, _: &ToggleComments, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || self.kit_has_pending_input(cx) {
            return;
        }
        // A mouse selection event may still be queued when the shortcut fires.
        // Read the current Kit selection before editing the document mirror.
        if let Some(state) = self.kit_editor.as_ref().map(|kit| kit.state.clone()) {
            self.publish_kit_editor(state, false, window, cx);
            if self.kit_has_pending_input(cx) { return; }
        }
        match self.doc_mut().toggle_comments() {
            Ok(true) => {
                self.sync_kit_after_document_action(window, cx);
                self.edit_result(Ok(()), cx);
            }
            Ok(false) => {},
            Err(error) => self.edit_result(Err(error), cx),
        }
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.doc_mut().marked().is_some() {
            return;
        }
        let size = self.doc_mut().content().len();
        let result = self.doc_mut().set_selection(0..size);
        if let Err(error) = result {
            self.status = format!("Selection rejected: {error}");
        }
        self.navigated(cx);
    }
    fn save_file(&mut self, _: &SaveFile, _: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            self.status = "Open or create a file before saving".into();
            cx.notify();
        } else if self.doc().path().is_none() {
            self.prompt_save_as(cx);
        } else {
            self.save(cx);
        }
    }
    fn save_as_file(&mut self, _: &SaveAsFile, _: &mut Window, cx: &mut Context<Self>) {
        self.prompt_save_as(cx);
    }
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let result = self.doc_mut().replace(None, &value);
            self.edit_result(result, cx);
        }
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let copied = self.doc().copied_text().to_owned();
        if !copied.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
    }
    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        let copied = self.doc().copied_text().to_owned();
        if !copied.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
            let result = self.doc_mut().replace(None, "");
            self.edit_result(result, cx);
        }
    }
    fn edit_result(&mut self, result: std::io::Result<()>, cx: &mut Context<Self>) {
        match result {
            Err(error) => self.status = format!("Edit rejected: {error}"),
            Ok(()) => {
                self.last_edit = Instant::now();
                if let Err(error) = self.tabs.persist_draft() {
                    self.status = format!("Local recovery save failed: {error}");
                }
                self.reveal_caret();
            }
        }
        cx.notify();
    }
}

impl Focusable for NativeEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.kit_editor.as_ref().filter(|kit| self.active_tab_instance() == Some(kit.instance) && kit.epoch == self.input_mount_epoch)
            .map(|kit| kit.state.read(cx).focus_handle(cx)).unwrap_or_else(|| self.focus.clone())
    }
}

impl EntityInputHandler for NativeEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (content, actual) = self.doc_mut().text_for_utf16_range(range_utf16);
        *actual_range = Some(actual);
        Some(content)
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.doc_mut().utf16_selection(),
            reversed: self.doc_mut().selection_reversed(),
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.doc().utf16_marked()
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.doc_mut().unmark();
        self.edit_result(Ok(()), cx);
    }
    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = self.doc_mut().replace(range_utf16, text);
        self.edit_result(result, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = self
            .doc_mut()
            .replace_and_mark(range_utf16, text, selected_utf16);
        self.edit_result(result, cx);
    }
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line_geometry = &self.line_geometry;
        let document = self.tabs.document()?;
        let content = document.content();
        let byte = utf16_to_byte(content, range_utf16.start);
        let mut hits = VisibleLineHitSet::default();
        hits.replace(line_geometry.values().map(painted_frame));
        let caret = hits.caret_bounds(content, byte, |frame, index| {
            line_geometry
                .values()
                .find(|row| same_painted_row(row, frame))
                .map(|row| f32::from(row.shaped.x_for_index(index)))
                .unwrap_or(f32::NAN)
        })?;
        Some(Bounds::new(
            point(px(caret.x), px(caret.top)),
            size(px(2.0), px(caret.bottom - caret.top)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.pointer_index_at(point)
            .map(|byte| byte_to_utf16(self.doc_mut().content(), byte))
    }
}

/// A previously painted OS input handler may outlive the tab it was
/// attached to (especially while moving a tab across windows). Fence all
/// callbacks by the original mounted owner and document, not just its Entity.
struct ScopedEditorInput {
    editor: Entity<NativeEditor>,
    instance: u64,
    mount_epoch: u64,
    window: gpui::AnyWindowHandle,
    inner: ElementInputHandler<NativeEditor>,
}

impl ScopedEditorInput {
    fn current(&self, window: &Window, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        self.window == window.window_handle()
            && editor.input_mount_epoch == self.mount_epoch
            && editor.active_tab_instance() == Some(self.instance)
    }

    fn focused(&self, window: &Window, cx: &App) -> bool {
        self.current(window, cx) && window.is_window_active()
            && self.editor.read(cx).focus_handle(cx).is_focused(window)
    }
}

impl gpui::InputHandler for ScopedEditorInput {
    fn selected_text_range(&mut self, ignore_disabled_input: bool, window: &mut Window, cx: &mut App) -> Option<UTF16Selection> {
        if !self.current(window, cx) { return None; }
        self.inner.selected_text_range(ignore_disabled_input, window, cx)
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        if !self.current(window, cx) { return None; }
        self.inner.marked_text_range(window, cx)
    }

    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, window: &mut Window, cx: &mut App) -> Option<String> {
        if !self.current(window, cx) { return None; }
        self.inner.text_for_range(range, adjusted, window, cx)
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut App) {
        if self.focused(window, cx) {
            self.inner.replace_text_in_range(range, text, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str,
        selection: Option<Range<usize>>, window: &mut Window, cx: &mut App) {
        if self.focused(window, cx) {
            self.inner.replace_and_mark_text_in_range(range, text, selection, window, cx);
        }
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        // An exact still-mounted tab may finish its IME on blur. An old
        // input handler can never commit into the new owner's document.
        if self.current(window, cx) {
            self.inner.unmark_text(window, cx);
        }
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut App) {
        if self.focused(window, cx) { self.inner.paste(item, window, cx); }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        if !self.current(window, cx) { return None; }
        self.inner.bounds_for_range(range, window, cx)
    }

    fn selection_bounds_for_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) -> Vec<Bounds<Pixels>> {
        if !self.current(window, cx) { return Vec::new(); }
        self.inner.selection_bounds_for_range(range, window, cx)
    }

    fn character_index_for_point(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut App) -> Option<usize> {
        if !self.current(window, cx) { return None; }
        self.inner.character_index_for_point(point, window, cx)
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) {
        if self.focused(window, cx) { self.inner.set_selected_text_range(range, window, cx); }
    }

    fn element_bounds(&mut self, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        if !self.current(window, cx) { return None; }
        self.inner.element_bounds(window, cx)
    }

    fn text_length_utf16(&mut self, window: &mut Window, cx: &mut App) -> Option<usize> {
        if !self.current(window, cx) { return None; }
        self.inner.text_length_utf16(window, cx)
    }

    fn accepts_text_input(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.focused(window, cx) && self.inner.accepts_text_input(window, cx)
    }

    fn prefers_ime_for_printable_keys(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.focused(window, cx) && self.inner.prefers_ime_for_printable_keys(window, cx)
    }

    fn text_input_configuration(&mut self, window: &mut Window, cx: &mut App) -> gpui::TextInputConfiguration {
        if !self.current(window, cx) { return Default::default(); }
        self.inner.text_input_configuration(window, cx)
    }

    fn text_input_editable_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        if !self.current(window, cx) { return None; }
        self.inner.text_input_editable_range(window, cx)
    }
}

/// GPUI registers input on paint. A small nonvisible element is enough
/// for keyboard and native IME dispatch; multiline text is rendered below.
struct NativeInputCapture {
    editor: Entity<NativeEditor>,
}

impl Element for NativeInputCapture {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(1.0).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let editor = self.editor.read(cx);
        let Some(instance) = editor.active_tab_instance() else { return; };
        let focus = editor.focus_handle(cx);
        let mount_epoch = editor.input_mount_epoch;
        window.handle_input(
            &focus,
            ScopedEditorInput {
                editor: self.editor.clone(), instance, mount_epoch,
                window: window.window_handle(),
                inner: ElementInputHandler::new(bounds, self.editor.clone()),
            },
            cx,
        );
    }
}

impl IntoElement for NativeInputCapture {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

/// Transparent overlay occupying exactly the painted row. Unlike heuristic
/// character-width hit testing, its native ShapedLine uses the same GPUI
/// styled font runs as the visible syntax-highlighted Editor text.
struct EditorLineMetrics {
    editor: Entity<NativeEditor>,
    index: usize,
    start: usize,
    end: usize,
    text: String,
    caret: usize,
    /// The same StyledText runs must shape pointer/IME geometry, even when
    /// Classic themes use bold or italic glyphs with different advances.
    highlights: Vec<(Range<usize>, gpui::HighlightStyle)>,
}

impl IntoElement for EditorLineMetrics {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for EditorLineMetrics {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Option<ShapedLine> {
        let style = window.text_style();
        let runs: Vec<TextRun> = editor_shaped_segments(&self.text, &self.highlights)
            .into_iter()
            .map(|(range, highlight)| {
                let len = range.end - range.start;
                if let Some(highlight) = highlight {
                    style.clone().highlight(highlight).to_run(len)
                } else {
                    style.to_run(len)
                }
            })
            .collect();
        let font_size = style.font_size.to_pixels(window.rem_size());
        Some(
            window
                .text_system()
                .shape_line(self.text.clone().into(), font_size, &runs, None),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        shaped: &mut Option<ShapedLine>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(line) = shaped.take() else { return };
        let clip = window.content_mask().bounds;
        // Paint a 1px native caret without inserting a fake glyph into
        // the visible text, which previously shifted all later glyphs.
        if self.caret >= self.start
            && self.caret <= self.end
            && self.editor.read(cx).document().selection().is_empty()
            && self.editor.read(cx).focus_handle(cx).is_focused(window)
        {
            let local = self.caret - self.start;
            let cursor_x = bounds.left() + line.x_for_index(local);
            if bounds.bottom() > clip.top() && bounds.top() < clip.bottom() {
                let caret_color =
                    palette_for_name(self.editor.read(cx).syntax.theme_name()).foreground;
                window.paint_quad(fill(
                    Bounds::new(
                        point(cursor_x, bounds.top()),
                        size(px(1.5), bounds.size.height),
                    ),
                    rgb(caret_color),
                ));
            }
        }
        self.editor.update(cx, |editor, _| {
            editor.line_geometry.insert(
                self.index,
                EditorLineGeometry {
                    start: self.start,
                    end: self.end,
                    bounds,
                    clip,
                    shaped: line,
                },
            );
        });
    }
}

impl NativeEditor {
    /// Construct exactly one source row requested by GPUI's uniform list.
    /// The list never calls this for offscreen rows; selection and IME
    /// highlighting continue to use document-global byte ranges.
    fn render_row(
        &self,
        index: usize,
        span: Range<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (raw, text_len, marked, selection, caret) = {
            let document = self.doc();
            (
                document.content()[span.clone()].to_owned(),
                document.content().len(),
                document.marked(),
                document.selection(),
                document.cursor(),
            )
        };
        let start = span.start;
        let end = span.end;
        let mut display = raw.clone();
        let is_composing = marked.is_some();
        let local_marked = marked.and_then(|range| {
            let from = range.start.max(start);
            let to = range.end.min(end);
            (from < to).then_some(from - start..to - start)
        });
        let local_selection = if !is_composing && !selection.is_empty() {
            let from = selection.start.max(start);
            let to = selection.end.min(end);
            (from < to).then_some(from - start..to - start)
        } else {
            None
        };
        let mut highlights: Vec<_> = compose_line_styles(
            &raw,
            self.syntax.snapshot().line(index),
            local_selection,
            local_marked,
        )
        .into_iter()
        .map(|span| {
            (
                span.range,
                gpui::HighlightStyle {
                    color: span.rgb.map(|color| rgb(color).into()),
                    font_weight: span.bold.then_some(gpui::FontWeight::BOLD),
                    font_style: span.italic.then_some(gpui::FontStyle::Italic),
                    // Classic token backgrounds (diff additions/deletions) are
                    // visible unless the user selection takes precedence.
                    background_color: span
                        .selected
                        .then(|| rgb(SELECTED_BG).into())
                        .or_else(|| span.bg.map(|background| rgb(background).into())),
                    underline: span.composing.then(|| gpui::UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(rgb(COMPOSITION_COLOR).into()),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            )
        })
        .collect();
        if !is_composing && !selection.is_empty() {
            if end < text_len && selection.start <= end && selection.end > end {
                let from = display.len();
                display.push('↵');
                highlights.push((
                    from..display.len(),
                    gpui::HighlightStyle {
                        background_color: Some(rgb(SELECTED_BG).into()),
                        ..Default::default()
                    },
                ));
            }
        }
        let metrics_highlights = highlights.clone();
        let styled = gpui::StyledText::new(display).with_highlights(highlights);
        div()
            .id(("editable-line", index))
            .relative()
            .h(px(EDITOR_LINE_HEIGHT))
            .line_height(px(EDITOR_LINE_HEIGHT))
            .whitespace_nowrap()
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.pointer_down(event, cx);
                }),
            )
            .child(styled)
            .child(div().absolute().inset_0().child(EditorLineMetrics {
                editor: cx.entity(),
                index,
                start,
                end,
                text: raw,
                caret,
                highlights: metrics_highlights,
            }))
    }
}

impl Render for NativeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let syntax_palette = palette_for_name(self.syntax.theme_name());
        if self.tabs.is_empty() {
            self.kit_editor = None;
            self.prepare_outline(cx);
            self.discard_stale_go_to_line();
            self.reset_find();
            self.cancel_text_actions();
            return div()
                .size_full()
                .bg(rgb(syntax_palette.background))
                .p_4()
                .text_sm()
                .text_color(rgb(MUTED_TEXT))
                .key_context("AleraGpuiEditor")
                .track_focus(&self.focus)
                .on_action(cx.listener(Self::new_untitled_action))
                .child(self.status.clone())
                .child(
                    native_components::action_button("editor-empty-new-file", "+ New File", true, false)
                        .mt_3()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.new_untitled_tab(window, cx);
                        })),
                )
                .into_any_element();
        }
        let kit_editor = self.prepare_kit_editor(window, cx);
        let show_local_tab_strip = self.show_local_tab_strip;
        self.line_geometry.clear();
        // The Kit owns parsing and its display map. Build the old Syntect
        // snapshot and per-line index only for the actual legacy surface.
        let (legacy_offsets, line_count, language) = if let Some(kit) = self.kit_editor.as_ref().filter(|_| kit_editor.is_some()) {
            (None, kit.line_count, kit_language(self.doc().path()).unwrap_or("Plain Text").to_owned())
        } else {
            if let (Some(tab), Some(document)) = (self.active_tab_instance(), self.tabs.document()) {
                self.syntax.refresh(tab, document.content(), document.path(), None);
            }
            let offsets = Arc::new(EditorLineIndex::new(self.doc().content()));
            let count = offsets.line_count();
            (Some(offsets), count, self.syntax.snapshot().language().unwrap_or("Plain Text").to_owned())
        };
        let (line_index, column_index) = self.doc().line_column();
        let (undo_count, redo_count) = self.doc().history_depth();
        let dirty = self.doc().is_dirty();
        let composing = self.doc().marked().is_some() || self.kit_composing();
        let recovery =
            if self.tabs.has_draft_store() && !self.status.contains(RECOVERY_PLAINTEXT_NOTICE) {
                format!(" · {RECOVERY_PLAINTEXT_NOTICE}")
            } else {
                String::new()
            };
        let tab_labels = self.tabs.tab_labels();
        let drag_identities: Vec<_> = (0..tab_labels.len())
            .map(|index| self.tabs.drag_identity_at(index))
            .collect();
        let active_tab = self.tabs.active_index();
        let tab_count = tab_labels.len();
        let tab_guards: Vec<_> = (0..tab_count).map(|index| self.tabs.tab_guard_at(index)).collect();
        let status = format!(
            "{} · Ln {} / {} Col {} · {} · Undo {} / Redo {} · {}{}{}",
            self.status,
            line_index + 1,
            line_count,
            column_index + 1,
            language,
            undo_count,
            redo_count,
            if dirty { "Modified" } else { "Saved" },
            if composing { " · composing" } else { "" },
            recovery
        );
        // Classic puts persistent editing metadata in compact chrome. Keep
        // important recovery/errors visible, with full diagnostics in Tooltip.
        let status_needs_attention = self.status.starts_with("Recovered")
            || self.status.to_ascii_lowercase().contains("failed")
            || self.status.to_ascii_lowercase().contains("blocked");
        let compact_status = if status_needs_attention {
            format!(
                "{} · Ln {}/{} Col {}",
                self.status,
                line_index + 1,
                line_count,
                column_index + 1,
            )
        } else {
            format!(
                "Ln {}/{} Col {} · {}",
                line_index + 1,
                line_count,
                column_index + 1,
                if dirty { "Modified" } else { "Saved" },
            )
        };
        let has_draft_store = self.tabs.has_draft_store();
        let find_toolbar = self.render_find_toolbar(window, cx);
        let go_to_line = self.render_go_to_line(line_count, window, cx);
        self.prepare_outline(cx);
        let outline = self.outline_visible().then(|| self.render_outline(cx));
        let outline_open = outline.is_some();
        let text_actions_enabled = self.text_actions_available(cx);
        let text_actions = self.render_text_actions(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(syntax_palette.background))
            .text_color(rgb(syntax_palette.foreground))
            .key_context("AleraGpuiEditorSurface")
            .on_action(cx.listener(Self::show_find))
            .on_action(cx.listener(Self::show_replace))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::hide_find))
            .on_action(cx.listener(Self::focus_find_input))
            .on_action(cx.listener(Self::show_go_to_line))
            .on_action(cx.listener(Self::submit_go_to_line))
            .on_action(cx.listener(Self::hide_go_to_line))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::move_left))
            .on_action(cx.listener(Self::move_right))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::move_home))
            .on_action(cx.listener(Self::move_end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::document_start))
            .on_action(cx.listener(Self::document_end))
            .on_action(cx.listener(Self::select_document_start))
            .on_action(cx.listener(Self::select_document_end))
            .on_action(cx.listener(Self::undo_edit))
            .on_action(cx.listener(Self::redo_edit))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::insert_indent))
            .on_action(cx.listener(Self::toggle_comments))
            .on_action(cx.listener(Self::toggle_outline))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::save_file))
            .on_action(cx.listener(Self::save_as_file))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::next_editor_tab))
            .on_action(cx.listener(Self::previous_editor_tab))
            .on_action(cx.listener(Self::new_untitled_action))
            .on_action(cx.listener(Self::close_current_tab_action))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    // GPUI .flex() sets display:flex; apply .hidden() *after*
                    // display-changing methods or the local tab row reappears.
                    .when(!show_local_tab_strip, |row| row.hidden())
                    .child(
                        div()
                            .id("editor-tab-scroll")
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .overflow_x_scroll()
                            .children(tab_labels.into_iter().zip(drag_identities).enumerate().map(
                                |(index, (label, drag_identity))| {
                                    let active = active_tab == Some(index);
                                    let drag_title = label.title.clone();
                                    div()
                                        .id(("editor-file-tab", index))
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .id(("editor-file-tab-select", index))
                                                .cursor_pointer()
                                                .text_sm()
                                                .text_color(rgb(if active {
                                                    EDITOR_TEXT
                                                } else {
                                                    MUTED_TEXT
                                                }))
                                                .child(format!(
                                                    "{}{}",
                                                    label.title,
                                                    if label.dirty { " ●" } else { "" }
                                                ))
                                                .on_mouse_up(
                                                    MouseButton::Middle,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.close_editor_tab(index, false, cx);
                                                    }),
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.activate_tab(index, cx);
                                                        window.focus(&this.focus, cx);
                                                    },
                                                ))
                                                .on_drag(
                                                    EditorTabDrag {
                                                        identity: drag_identity,
                                                    },
                                                    move |_, _, _, cx| {
                                                        cx.new(|_| EditorTabDragPreview {
                                                            title: drag_title.clone(),
                                                        })
                                                    },
                                                )
                                                .on_drop(cx.listener(
                                                    move |this, payload: &EditorTabDrag, _, cx| {
                                                        if let Some(identity) = &payload.identity {
                                                            if this
                                                                .tabs
                                                                .move_tab_identity(identity, index)
                                                            {
                                                                this.status =
                                                                    "Editor tab reordered".into();
                                                                this.on_tab_navigation(cx);
                                                            }
                                                        }
                                                    },
                                                ))
                                                .context_menu(Self::tab_context_menu(cx.entity().downgrade(), tab_guards[index].clone())),
                                        )
                                        .child(
                                            native_components::action_button(
                                                ("editor-file-tab-close", index),
                                                if label.armed { "Confirm" } else { "Close" },
                                                false, label.armed,
                                            ).tab_stop(false)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.close_editor_tab(index, true, cx);
                                                })),
                                        )
                                },
                            ))
                            .child(
                                div()
                                    .id("editor-tab-empty-area")
                                    .flex_1()
                                    .min_w(px(40.0))
                                    .h(px(28.0))
                                    .on_click(cx.listener(
                                        |this, event: &gpui::ClickEvent, window, cx| {
                                            if event.click_count() == 2 {
                                                this.new_untitled_tab(window, cx);
                                            }
                                        },
                                    )),
                            ),
                    )
                    .child(
                        native_components::compact_action("editor-tab-new-file", "+ New File", true)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.new_untitled_tab(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .text_color(rgb(MUTED_TEXT))
                    .when(!show_local_tab_strip, |row| row.hidden())
                    .child(
                        native_components::compact_action("editor-tab-previous", "◀ Tab", tab_count > 1).tab_stop(false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.kit_has_pending_input(cx) && this.tabs.activate_previous() {
                                    this.on_tab_navigation(cx);
                                }
                            })),
                    )
                    .child(
                        native_components::compact_action("editor-tab-next", "Tab ▶", tab_count > 1).tab_stop(false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.kit_has_pending_input(cx) && this.tabs.activate_next() {
                                    this.on_tab_navigation(cx);
                                }
                            })),
                    )
                    .child(
                        native_components::compact_action("editor-tab-move-left", "Move ←", active_tab.is_some_and(|index| index > 0)).tab_stop(false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(index) = this.tabs.active_index() {
                                    if index > 0 && this.tabs.move_tab(index, index - 1) {
                                        this.status = "Editor tab moved left".into();
                                        this.on_tab_navigation(cx);
                                    }
                                }
                            })),
                    )
                    .child(
                        native_components::compact_action("editor-tab-move-right", "Move →", active_tab.is_some_and(|index| index + 1 < tab_count)).tab_stop(false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(index) = this.tabs.active_index() {
                                    if this.tabs.move_tab(index, index + 1) {
                                        this.status = "Editor tab moved right".into();
                                        this.on_tab_navigation(cx);
                                    }
                                }
                            })),
                    )
                    .child(
                        native_components::compact_action("editor-tab-close-others", "Close others", tab_count > 1).tab_stop(false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_other_clean_tabs(cx);
                            })),
                    )
                    .child(
                        native_components::compact_action("editor-tab-close-right", "Close right", active_tab.is_some_and(|index| index + 1 < tab_count)).tab_stop(false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_clean_tabs_to_right(cx);
                            })),
                    ),
            )
            .child(find_toolbar)
            .child(go_to_line)
            .child(text_actions)
            .on_mouse_move(cx.listener(|this, event, _, cx| {
                this.pointer_move(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.stop_drag()),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.stop_drag()),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(MUTED_TEXT))
                    .child(
                        div()
                            .id("editor-compact-status")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| this.show_go_to_line(&ShowGoToLine, window, cx)))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(format!("{} · Go to Line (Ctrl+G)", status))
                                    .build(window, cx)
                            })
                            .child(compact_status),
                    )
                    // The security warning remains visible, but no longer
                    // repeats a long plaintext-recovery paragraph every frame.
                    .child(
                        div()
                            .id("editor-draft-plaintext-warning")
                            .text_xs()
                            .text_color(rgb(MUTED_TEXT))
                            .whitespace_nowrap()
                            .when(!has_draft_store, |hint| hint.hidden())
                            .tooltip(|window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(
                                    RECOVERY_PLAINTEXT_NOTICE,
                                )
                                .build(window, cx)
                            })
                            .child("Drafts: plaintext"),
                    )
                    .child(
                        icon_button(
                            "editor-show-find",
                            UiIcon::Search,
                            "Find / Replace (Ctrl+F)",
                            false,
                        )
                        .w(px(24.0))
                        .h(px(24.0))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_find(&ShowFind, window, cx);
                        })),
                    )
                    .when(text_actions_enabled, |bar| bar.child(icon_button("editor-text-actions-open", UiIcon::Sparkles, "Text Actions · selected text", false)
                        .w(px(24.)).h(px(24.))
                        .on_click(cx.listener(|this, _, window, cx| this.open_text_actions(window, cx)))))
                    .child(icon_button("editor-toggle-outline", UiIcon::Outline, "Show / Hide Outline (Ctrl+Shift+O)", outline_open)
                        .w(px(24.)).h(px(24.))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_outline(&ToggleOutline, window, cx))))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                native_components::compact_action("editor-undo-click", "↶ Undo", undo_count > 0 && !composing)
                                    .tab_stop(false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.doc().marked().is_none() {
                                            this.undo_edit(&UndoEdit, window, cx);
                                        }
                                        window.focus(&this.focus_handle(cx), cx);
                                    })),
                            )
                            .child(
                                native_components::compact_action("editor-redo-click", "↷ Redo", redo_count > 0 && !composing)
                                    .tab_stop(false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.doc().marked().is_none() {
                                            this.redo_edit(&RedoEdit, window, cx);
                                        }
                                        window.focus(&this.focus_handle(cx), cx);
                                    })),
                            ),
                    ),
            )
            .child(div().flex().flex_1().min_h_0().min_w_0().overflow_hidden().child(if let Some(state) = kit_editor {
                let surface = div().id("kit-file-editor").key_context("AleraKitEditor").track_focus(&self.focus)
                    .flex_1().min_h_0().min_w_0().overflow_hidden().font_family("JetBrains Mono").text_sm()
                    .child(gpui_kit::component::input::Editor::new(&state)
                        .h(relative(1.)).appearance(false).bordered(false));
                surface.into_any_element()
            } else {
                let line_offsets = legacy_offsets.expect("legacy surface requires its line index");
                let surface = div()
                    .id("legacy-file-editor")
                    .key_context("AleraGpuiEditor")
                    .track_focus(&self.focus)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
                    )
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .font_family("JetBrains Mono")
                    .text_sm()
                    .child(NativeInputCapture {
                        editor: cx.entity(),
                    })
                    .child(
                        uniform_list(
                            "gpui-editor-text-scroll",
                            line_count,
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                // Unlike a normal Div scroll, uniform_list
                                // re-renders only the visible rows even when
                                // the parent entity is not re-rendered.
                                this.line_geometry.clear();
                                let mut rows = Vec::with_capacity(range.len());
                                for index in range {
                                    if let Some(span) =
                                        line_offsets.line_range(this.doc_mut().content(), index)
                                    {
                                        rows.push(this.render_row(index, span, cx));
                                    }
                                }
                                rows
                            }),
                        )
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .px_3()
                        .py_2()
                        .track_scroll(&self.list_scroll),
                    );
                surface.into_any_element()
            }).children(outline))
            .into_any_element()
    }
}
