//! Native Workbench presentation setup before the first window opens.
use super::*;

pub(super) fn initialize_application(cx: &mut App, startup_started: Instant) {
    // GPUI has read the composition request by now.
    #[cfg(windows)]
    alera_native_preview::release_composition_request();
    gpui_kit::init(cx);
    // Kit initializes its global palette in Light mode. Alera Native
    // has a deliberately dark shell regardless of Windows appearance.
    // Configure Kit once at the root so buttons, menus, tabs and
    // dialogs share the same Classic-derived semantic colors.
    native_ui_theme::install_alera_dark_theme(cx);
    // Flutter embeds these licensed typefaces. Without explicitly
    // registering them GPUI silently falls back to a Windows font even
    // if font_family("Inter") is set on the native workbench root.
    if let Err(error) = cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../../assets/fonts/Inter-Variable.ttf").as_slice()),
        Cow::Borrowed(
            include_bytes!("../../assets/fonts/JetBrainsMono-Variable.ttf").as_slice(),
        ),
        Cow::Borrowed(
            include_bytes!("../../assets/fonts/VSCodeCodicons-0.0.46-24.ttf").as_slice(),
        ),
    ]) {
        eprintln!("Alera GPUI: cannot load bundled desktop fonts: {error}");
    }
    trace_native_startup(startup_started, "fonts_and_theme_loaded");
    bind_editor_keys(cx);
    native_markdown_preview_ui::bind_preview_keys(cx);
    native_management_agent_ui::bind_chat_keys(cx);
    #[cfg(windows)]
    native_document_preview_ui::bind_document_find_keys(cx);
    cx.bind_keys(native_workbench_shortcuts::classic_workbench_key_bindings());
    cx.bind_keys([
        KeyBinding::new("ctrl-p", ToggleFileSearch, None),
        KeyBinding::new("cmd-p", ToggleFileSearch, None),
        KeyBinding::new("ctrl-c", ExplorerCopy, Some("AleraGpuiExplorer")),
        KeyBinding::new("cmd-c", ExplorerCopy, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-x", ExplorerCut, Some("AleraGpuiExplorer")),
        KeyBinding::new("cmd-x", ExplorerCut, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-v", ExplorerPaste, Some("AleraGpuiExplorer")),
        KeyBinding::new("cmd-v", ExplorerPaste, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-c", GitCopyFiles, Some("AleraGpuiGit")),
        KeyBinding::new("cmd-c", GitCopyFiles, Some("AleraGpuiGit")),
        KeyBinding::new("ctrl-x", GitCutFiles, Some("AleraGpuiGit")),
        KeyBinding::new("cmd-x", GitCutFiles, Some("AleraGpuiGit")),
        KeyBinding::new("ctrl-v", GitPasteFiles, Some("AleraGpuiGit")),
        KeyBinding::new("cmd-v", GitPasteFiles, Some("AleraGpuiGit")),
        KeyBinding::new("ctrl-a", ExplorerSelectAll, Some("AleraGpuiExplorer")),
        KeyBinding::new("cmd-a", ExplorerSelectAll, Some("AleraGpuiExplorer")),
        KeyBinding::new("f2", ExplorerRename, Some("AleraGpuiExplorer")),
        KeyBinding::new("delete", ExplorerDelete, Some("AleraGpuiExplorer")),
        KeyBinding::new("f5", ExplorerRefresh, Some("AleraGpuiExplorer")),
        KeyBinding::new("up", ExplorerUp, Some("AleraGpuiExplorer")),
        KeyBinding::new("down", ExplorerDown, Some("AleraGpuiExplorer")),
        KeyBinding::new("home", ExplorerFirst, Some("AleraGpuiExplorer")),
        KeyBinding::new("end", ExplorerLast, Some("AleraGpuiExplorer")),
        KeyBinding::new("enter", ExplorerOpen, Some("AleraGpuiExplorer")),
        KeyBinding::new("space", ExplorerPreview, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-n", ExplorerNewFile, Some("AleraGpuiExplorer")),
        KeyBinding::new("cmd-n", ExplorerNewFile, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-shift-n", ExplorerNewFolder, Some("AleraGpuiExplorer")),
        KeyBinding::new("cmd-shift-n", ExplorerNewFolder, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-shift-f", ToggleContentSearch, None),
        KeyBinding::new("cmd-shift-f", ToggleContentSearch, None),
        KeyBinding::new("ctrl-alt-g", OpenGlobalAgentHistory, None),
        KeyBinding::new("cmd-alt-g", OpenGlobalAgentHistory, None),
        KeyBinding::new("ctrl-enter", RunContentSearch, Some("AleraGpuiSearch")),
        KeyBinding::new("cmd-enter", RunContentSearch, Some("AleraGpuiSearch")),
        KeyBinding::new("shift-f12", FindTextReferences, Some("AleraGpuiEditor")),
        KeyBinding::new("f7", ConflictNextDifference, Some("AleraGpuiConflict")),
        KeyBinding::new("shift-f7", ConflictPreviousDifference, Some("AleraGpuiConflict")),
        KeyBinding::new("alt-u", ConflictToggleContext, Some("AleraGpuiConflict")),
    ]);
    native_git_compare_viewport::install_compare_key_bindings(cx);
    native_keyboard_settings_ui::install_shared_keymap(&Default::default(), cx)
        .expect("install Classic-compatible default keymap");
}

pub(super) fn initial_window_options(
    cx: &mut App,
    graph_smoke: bool,
    native_preview_smoke: bool,
) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1200.0), px(800.0)), cx);
    let mut options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    if graph_smoke && !matches!(std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref(),Ok("ghostty-legacy-preview"|"ghostty-ime")) {
        // UI Automation requires a visible ancestor hierarchy. Only
        // the explicit navigation smoke shows its isolated fixture.
        options.show = native_preview_smoke
            && std::env::var("ALERA_GPUI_NATIVE_NAVIGATION_SMOKE").as_deref() == Ok("1")
            // Only a shown window is drawn at the pace of the display.
            || std::env::var("ALERA_GPUI_GRAPH_SMOKE_SHOW").as_deref() == Ok("1");
        options.focus = false;
    }
    options
}
