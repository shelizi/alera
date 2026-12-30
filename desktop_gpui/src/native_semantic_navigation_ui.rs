//! Native semantic navigation and local executable approval UI.
//! A bounded worker owns all LSP processes and protocol operations.
use super::*;
#[path = "native_mobile_language_approval_ui.rs"]
mod mobile_approval_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_semantic_navigation_smoke.rs"]
pub(crate) mod smoke;
use alera_gpui_desktop::{
    native_classic_language_import::{
        default_classic_database, read_classic_language_preview, ImportDisposition, ImportPreview,
    },
    native_language_discovery::{discover_language_servers, DiscoveredServer},
    native_language_providers::{language_for_path, LocalLanguageServer, LANGUAGES},
    native_language_server::{
        NavigationBuffer, NavigationKind, NavigationLocation, MAX_DOCUMENT, MAX_OPEN_DOCUMENTS,
        MAX_OPEN_DOCUMENT_BYTES,
    },
    native_language_watch::NavigationFreshness,
    native_language_worker::{
        EditorNavigationSnapshot, LanguageWorker, NavigationJob, NavigationReply,
    },
};

pub(super) struct SemanticNavigationUi {
    worker: Option<LanguageWorker>,
    visible: bool,
    loading: bool,
    request: u64,
    kind: NavigationKind,
    status: String,
    root: Option<PathBuf>,
    results: Arc<Vec<NavigationLocation>>,
    pub(super) freshness: Option<NavigationFreshness>,
    buffer_context: Option<Arc<NavigationBufferContext>>,
    scroll: UniformListScrollHandle,
    setting_input: Entity<QuickOpenInput>,
    setting_draft: Option<LanguageDraft>,
    setting_busy: bool,
    setting_status: String,
    discovery: Option<Arc<std::sync::atomic::AtomicBool>>,
    discovered: Arc<Vec<DiscoveredServer>>,
    discovery_status: String,
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    smoke_discovery_dirs: Option<Vec<PathBuf>>,
    import_input: Entity<QuickOpenInput>,
    import_open: bool,
    import_request: u64,
    import_busy: bool,
    import_preview: Option<Arc<ImportPreview>>,
    import_status: String,
    mobile_approval: mobile_approval_ui::MobileLanguageApprovalUi,
}

struct NavigationBufferContext {
    source: EditorNavigationSnapshot,
    buffers: Arc<Vec<NavigationBuffer>>,
}

struct LanguageDraft {
    language: &'static str,
    provider: &'static str,
    expected: Option<LocalLanguageServer>,
    node_entrypoint: Option<String>,
}

impl SemanticNavigationUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            worker: None,
            visible: false,
            loading: false,
            request: 0,
            kind: NavigationKind::References,
            status: String::new(),
            root: None,
            results: Arc::default(),
            freshness: None,
            buffer_context: None,
            scroll: UniformListScrollHandle::new(),
            setting_input: cx.new(|cx| {
                QuickOpenInput::with_placeholder("Absolute local language server executable", cx)
            }),
            setting_draft: None,
            setting_busy: false,
            setting_status: String::new(),
            discovery: None,
            discovered: Arc::default(),
            discovery_status: String::new(),
            #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
            smoke_discovery_dirs: None,
            import_input: cx.new(|cx| {
                QuickOpenInput::with_placeholder("Absolute path to Classic alera.sqlite", cx)
            }),
            import_open: false,
            import_request: 0,
            import_busy: false,
            import_preview: None,
            import_status: String::new(),
            mobile_approval: Default::default(),
        }
    }

    pub(super) fn reset(&mut self) {
        // Dropping the handle cancels work; process cleanup is on the worker.
        self.worker.take();
        self.cancel_discovery();
        self.cancel_classic_import();
        self.mobile_approval.reset();
        self.request = self.request.wrapping_add(1);
        self.visible = false;
        self.loading = false;
        self.results = Arc::default();
        self.freshness = None;
        self.buffer_context = None;
        self.root = None;
        self.status.clear();
    }

    fn cancel_discovery(&mut self) {
        if let Some(flag) = self.discovery.take() {
            flag.store(true, std::sync::atomic::Ordering::Release);
        }
        self.discovered = Arc::default();
        self.discovery_status.clear();
    }

    fn cancel_classic_import(&mut self) {
        self.import_request = self.import_request.wrapping_add(1);
        self.import_open = false;
        self.import_busy = false;
        self.import_preview = None;
        self.import_status.clear();
    }

    pub(super) fn visible(&self) -> bool {
        self.visible
    }
}

fn title(kind: NavigationKind) -> &'static str {
    match kind {
        NavigationKind::Definition => "Definitions",
        NavigationKind::Implementation => "Implementations",
        NavigationKind::References => "Semantic References",
    }
}

fn language_title(id: &str) -> &str {
    match id {
        "csharp" => "C#",
        "dart" => "Dart",
        "go" => "Go",
        "javascript" => "JavaScript",
        "php" => "PHP",
        "python" => "Python",
        "rust" => "Rust",
        "typescript" => "TypeScript",
        _ => id,
    }
}

impl Workbench {
    fn current_semantic_editor(&self, cx: &App) -> Option<Entity<NativeEditor>> {
        if self.settings_section.is_some() || self.global_agent_maximized {
            return None;
        }
        let pane = self.mixed_panes.focused_pane();
        let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = self.mixed_panes.active_in(pane)?
        else {
            return None;
        };
        if *editor_epoch != self.editor_epoch {
            return None;
        }
        self.editor_for_pane(pane)
            .filter(|editor| editor.read(cx).active_tab_instance() == Some(*instance))
    }

    pub(super) fn go_to_definition_action(
        &mut self,
        _: &GoToDefinition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_language_navigation(NavigationKind::Definition, window, cx);
    }

    pub(super) fn go_to_implementation_action(
        &mut self,
        _: &GoToImplementation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_language_navigation(NavigationKind::Implementation, window, cx);
    }

    // Visit only same-workspace, same-provider dirty file-backed buffers.
    // Never force a second pane/child window to publish provisional input.
    fn visit_navigation_buffers(
        &self,
        source: &EditorNavigationSnapshot,
        cx: &App,
        mut visit: impl FnMut(u64, &Path, &str) -> bool,
    ) -> bool {
        let Some(language) = language_for_path(&source.path) else {
            return false;
        };
        for owner in self.all_editor_owners() {
            let editor = owner.read(cx);
            for (instance, path) in editor.file_backed_tab_instances() {
                if instance == source.instance
                    || !path.starts_with(&source.root)
                    || language_for_path(&path)
                        .is_none_or(|item| item.settings_id != language.settings_id)
                {
                    continue;
                }
                // Also refuse pending input in an otherwise clean active tab;
                // its committed dirty flag may not reflect the live widget.
                if editor.active_tab_instance() == Some(instance)
                    && editor
                        .navigation_content_for_instance(instance, cx)
                        .is_none()
                {
                    return false;
                }
                if let Some(text) = editor.dirty_content_for_instance(instance) {
                    if !visit(instance, &path, text) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn capture_navigation_buffers(
        &self,
        source: &EditorNavigationSnapshot,
        cx: &App,
    ) -> Option<Arc<Vec<NavigationBuffer>>> {
        let mut buffers = Vec::new();
        let mut total = source.text.len();
        if !self.visit_navigation_buffers(source, cx, |instance, path, text| {
            total = total.saturating_add(text.len());
            if buffers.len() + 1 >= MAX_OPEN_DOCUMENTS
                || text.len() > MAX_DOCUMENT
                || total > MAX_OPEN_DOCUMENT_BYTES
                || text.contains('\0')
            {
                return false;
            }
            buffers.push(NavigationBuffer {
                instance,
                path: path.to_path_buf(),
                text: text.to_owned(),
            });
            true
        }) {
            return None;
        }
        Some(Arc::new(buffers))
    }

    // Check exact text, path and stable instance, not caret or tab order.
    // Comparison borrows existing buffers and never allocates source copies.
    fn navigation_buffers_current(&self, context: &NavigationBufferContext, cx: &App) -> bool {
        let source = &context.source;
        if self.model.root() != source.root {
            return false;
        }
        let source_current = self.all_editor_owners().any(|owner| {
            let editor = owner.read(cx);
            editor.file_path_for_instance(source.instance) == Some(source.path.as_path())
                && editor.navigation_content_for_instance(source.instance, cx)
                    == Some(source.text.as_str())
        });
        if !source_current {
            return false;
        }
        let mut matched = 0;
        self.visit_navigation_buffers(source, cx, |instance, path, text| {
            let exact = context.buffers.iter().any(|buffer| {
                buffer.instance == instance && buffer.path == path && buffer.text == text
            });
            if exact {
                matched += 1;
            }
            exact
        }) && matched == context.buffers.len()
    }

    pub(super) fn run_language_navigation(
        &mut self,
        kind: NavigationKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.current_semantic_editor(cx) else {
            self.model
                .set_status("Open a source file in the Native Editor first");
            cx.notify();
            return;
        };
        let Some(source) = editor.update(cx, |editor, cx| {
            editor.capture_navigation_snapshot(window, cx)
        }) else {
            self.model.set_status(
                "Finish IME composition and open a saved source file before language navigation",
            );
            cx.notify();
            return;
        };
        let config = language_for_path(&source.path)
            .and_then(|language| {
                self.native_settings
                    .language_servers
                    .get(language.settings_id)
            })
            .cloned();
        let Some(server) = config else {
            if kind == NavigationKind::References {
                // Preserve Classic GPUI's existing explicit text fallback.
                // A configured server error is never silently downgraded.
                self.find_text_references(cx);
            } else {
                self.model.set_status(
                    "Enable a local language server in Settings > Editor > Language Intelligence",
                );
                cx.notify();
            }
            return;
        };
        let Some(settings) = self.native_settings_store.clone() else {
            self.model
                .set_status("Local language server settings unavailable");
            cx.notify();
            return;
        };
        if source.root != self.model.root() {
            self.model
                .set_status("Language navigation requires the current local workspace");
            cx.notify();
            return;
        }
        if self.semantic_navigation.setting_busy {
            self.model
                .set_status("Language server setting is being saved");
            cx.notify();
            return;
        }
        let Some(buffers) = self.capture_navigation_buffers(&source, cx) else {
            self.model.set_status("Finish other editor composition or save some buffers before language navigation (4 MiB limit)");
            cx.notify();
            return;
        };
        let context = Arc::new(NavigationBufferContext {
            source: source.clone(),
            buffers: buffers.clone(),
        });
        // Invalidate the separate textual scan and its stale callbacks.
        self.clear_text_references(cx);
        self.open_references_panel(cx);
        let state = &mut self.semantic_navigation;
        state.visible = true;
        state.kind = kind;
        state.request = state.request.wrapping_add(1);
        state.root = Some(source.root.clone());
        state.results = Arc::default();
        state.freshness = None;
        state.buffer_context = None;
        state
            .scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        state.loading = true;
        state.status = format!("Requesting {} from {}…", title(kind), server.provider_id);
        let request = state.request;
        let generation = self.workspace_generation;
        let ticket = (|| -> std::io::Result<_> {
            if state.worker.is_none() {
                state.worker = Some(LanguageWorker::new()?);
            }
            state.worker.as_mut().unwrap().submit(NavigationJob {
                source: source.clone(),
                buffers,
                server,
                settings,
                kind,
            })
        })();
        let ticket = match ticket {
            Ok(ticket) => ticket,
            Err(error) => {
                state.loading = false;
                state.status = format!("Language navigation unavailable: {error}");
                cx.notify();
                return;
            }
        };
        let source_owner = editor.downgrade();
        let window_handle = window.window_handle();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { ticket.wait() }).await;
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    if view.workspace_generation != generation
                        || view.semantic_navigation.request != request
                    {
                        return;
                    }
                    let same_editor = source_owner.upgrade().is_some_and(|original| {
                        view.current_semantic_editor(cx)
                            .is_some_and(|current| current.entity_id() == original.entity_id())
                    });
                    let snapshot_current = source_owner.upgrade().is_some_and(|editor| {
                        editor.read(cx).navigation_snapshot(cx).as_ref() == Some(&source)
                    });
                    if !same_editor
                        || !snapshot_current
                        || view.right_sidebar_view != RightSidebarView::References
                    {
                        view.semantic_navigation.loading = false;
                        view.semantic_navigation.status =
                            "Editor context changed; rerun language navigation".into();
                        cx.notify();
                        return;
                    }
                    if !view.navigation_buffers_current(&context, cx) {
                        view.semantic_navigation.loading = false;
                        view.semantic_navigation.status =
                            "Editor buffers changed; rerun language navigation".into();
                        cx.notify();
                        return;
                    }
                    view.semantic_navigation.buffer_context = Some(context.clone());
                    view.finish_language_navigation(kind, result, window, cx);
                });
            });
        })
        .detach();
    }

    fn finish_language_navigation(
        &mut self,
        kind: NavigationKind,
        result: std::io::Result<NavigationReply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let state = &mut self.semantic_navigation;
        state.loading = false;
        match result {
            Ok(found) if !found.is_current() => {
                state.status = "Workspace files changed; rerun language navigation".into();
            }
            Ok(found) => {
                let unmonitored = found.freshness.is_none();
                state.freshness = found.freshness;
                self.git_watch_signal.raise();
                let found = found.result;
                state.status = format!(
                    "{} location(s){}{}",
                    found.locations.len(),
                    if found.truncated {
                        " · partial results"
                    } else {
                        ""
                    },
                    if found.rejected > 0 {
                        format!(" · {} invalid/outside locations omitted", found.rejected)
                    } else {
                        String::new()
                    }
                );
                if unmonitored {
                    state
                        .status
                        .push_str(&tr(locale, " · filesystem watching unavailable; new session per query"));
                }
                state.results = Arc::new(found.locations);
                // A single definition/implementation follows Classic's jump
                // behavior. References always retain the result list.
                if kind != NavigationKind::References && state.results.len() == 1 {
                    let target = state.results[0].clone();
                    self.open_semantic_location(&target, window, cx);
                }
            }
            Err(error) => {
                state.status = format!("{} failed: {error}", title(kind));
            }
        }
        cx.notify();
    }

    /// Piggyback on the existing 250ms Workbench watch timer; idle
    /// polling is an atomic read, not a second UI timer or filesystem scan.
    pub(super) fn pump_semantic_freshness(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.semantic_navigation;
        if state
            .freshness
            .as_ref()
            .is_some_and(|stamp| !stamp.is_current())
        {
            state.results = Arc::default();
            state.freshness = None;
            state.buffer_context = None;
            state.status =
                "Workspace files changed or language session expired; rerun navigation".into();
            cx.notify();
        }
    }

    fn open_semantic_location(
        &mut self,
        target: &NavigationLocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.semantic_navigation.visible
            || !self
                .semantic_navigation
                .results
                .iter()
                .any(|item| item == target)
            || self.semantic_navigation.root.as_deref() != Some(self.model.root())
        {
            return;
        }
        // A painted row may be clicked before the next periodic repaint.
        // Check the same watch stamp immediately before navigation too.
        if self
            .semantic_navigation
            .freshness
            .as_ref()
            .is_some_and(|stamp| !stamp.is_current())
        {
            self.pump_semantic_freshness(cx);
            return;
        }
        if self
            .semantic_navigation
            .buffer_context
            .as_ref()
            .is_some_and(|context| !self.navigation_buffers_current(context, cx))
        {
            self.semantic_navigation.results = Arc::default();
            self.semantic_navigation.freshness = None;
            self.semantic_navigation.buffer_context = None;
            self.semantic_navigation.status =
                "Target buffer changed or workspace buffers changed; rerun language navigation"
                    .into();
            cx.notify();
            return;
        }
        let valid_path = dunce::canonicalize(self.model.root())
            .ok()
            .zip(dunce::canonicalize(&target.path).ok())
            .is_some_and(|(root, path)| {
                path == target.path && path.starts_with(root) && path.is_file()
            });
        if !valid_path {
            self.semantic_navigation.status =
                "Target path changed; rerun language navigation".into();
            cx.notify();
            return;
        }
        let path = &target.path;
        // Validate already-open buffers before changing the active tab.
        if let Some(detached) = self.detached_editor_for_path(path, cx) {
            let current = detached.read(cx);
            let exact = current.active_tab_instance().is_some_and(|instance| {
                current.navigation_target_hash(instance, cx) == Some(target.text_hash)
                    && current.file_path_for_instance(instance) == Some(path.as_path())
            });
            if exact {
                self.focus_detached_editor_path(path, Some((target.line, target.column)), cx);
            } else {
                self.semantic_navigation.status = "Detached target changed; rerun navigation after returning it to the main window".into();
                cx.notify();
            }
            return;
        }
        if let Some((pane, instance)) = self.editor_instance_for_path(path, cx) {
            if self.editor_for_pane(pane).is_none_or(|editor| {
                editor.read(cx).navigation_target_hash(instance, cx) != Some(target.text_hash)
            }) {
                self.semantic_navigation.status =
                    "Target buffer changed; rerun language navigation".into();
                cx.notify();
                return;
            }
            if !self.focus_editor_instance(pane, instance, cx) {
                return;
            }
            self.preview_editors.remove(&instance);
            self.release_primary_center_overlays(pane);
            self.explorer_preview_active = false;
        } else {
            if !self.model.open_path(path) {
                self.semantic_navigation.status = "Could not open language server target".into();
                cx.notify();
                return;
            }
            self.open_editor(cx);
        }
        let Some(editor) = self.focused_editor().filter(|editor| {
            let editor = editor.read(cx);
            !editor.tabs_empty()
                && editor.document().path() == Some(path.as_path())
                && editor.active_tab_instance().is_some_and(|instance| {
                    editor.navigation_target_hash(instance, cx) == Some(target.text_hash)
                })
        }) else {
            self.semantic_navigation.status =
                "Target changed since the language server result; rerun navigation".into();
            cx.notify();
            return;
        };
        match editor.update(cx, |editor, cx| {
            editor.navigate_to_content_hit_in_window(path, target.line, target.column, window, cx)
        }) {
            Ok(()) => window.focus(&editor.read(cx).focus_handle(cx), cx),
            Err(error) => {
                self.semantic_navigation.status = format!("Cannot navigate to target: {error}")
            }
        }
        self.persist_session();
        cx.notify();
    }

    pub(super) fn render_semantic_navigation(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.semantic_navigation;
        let rows = state.results.clone();
        let generation = self.workspace_generation;
        let request = state.request;
        let root = state.root.clone();
        div()
            .id("semantic-navigation-results")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(SECTION_HEADER_HEIGHT))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(tr(locale, title(state.kind))),
                    )
                    .child(
                        native_components::compact_action(
                            "semantic-text-fallback",
                            tr(locale, "Text search"),
                            true,
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.find_text_references(cx))),
                    )
                    .child(
                        icon_button(
                            "semantic-clear",
                            UiIcon::Close,
                            tr(locale, "Cancel / Clear semantic navigation"),
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.semantic_navigation.reset();
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &state.status)),
            )
            .child(
                gpui::uniform_list(
                    "semantic-navigation-locations",
                    rows.len(),
                    cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|index| {
                                let target = rows[index].clone();
                                let name = target
                                    .path
                                    .strip_prefix(root.as_deref().unwrap_or(Path::new("")))
                                    .unwrap_or(&target.path)
                                    .display()
                                    .to_string();
                                let row_snapshot = rows.clone();
                                gpui_kit::component::list::ListItem::new(("semantic-target", index))
                                    .h(px(48.))
                                    .w_full()
                                    .min_w_0()
                                    .px_3()
                                    .py_1()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .min_w_0()
                                            .child(div().text_xs().text_color(rgb(MUTED)).child(
                                                format!("{}:{}", target.line, target.column),
                                            ))
                                            .child(div().text_sm().truncate().child(name)),
                                    )
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        if view.workspace_generation == generation
                                            && view.semantic_navigation.request == request
                                            && Arc::ptr_eq(
                                                &view.semantic_navigation.results,
                                                &row_snapshot,
                                            )
                                        {
                                            view.open_semantic_location(&target, window, cx);
                                        }
                                    }))
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&state.scroll)
                .flex_1()
                .min_h_0()
                .w_full(),
            )
            .into_any_element()
    }

    fn open_classic_language_import(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.semantic_navigation;
        if state.setting_busy {
            return;
        }
        if state.import_open {
            state.cancel_classic_import();
            cx.notify();
            return;
        }
        let default = default_classic_database()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        if !state
            .import_input
            .update(cx, |input, cx| input.set_query(&default, cx))
        {
            return;
        }
        state.import_open = true;
        state.import_status =
            "Choose a Classic database, then Preview. Nothing is enabled or copied yet.".into();
        cx.notify();
    }

    fn scan_classic_language_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.semantic_navigation;
        if !state.import_open || state.import_busy || state.setting_busy {
            return;
        }
        if !state
            .import_input
            .update(cx, |input, cx| input.form_action_ready(window, cx))
        {
            return;
        }
        let raw = state.import_input.read(cx).query().trim().to_owned();
        if raw.is_empty() || raw.len() > 2048 || raw.chars().any(char::is_control) {
            state.import_status = "Choose an absolute Classic alera.sqlite path".into();
            cx.notify();
            return;
        }
        let path = PathBuf::from(raw);
        let native = self.native_settings.language_servers.clone();
        state.import_request = state.import_request.wrapping_add(1);
        let request = state.import_request;
        state.import_busy = true;
        state.import_preview = None;
        state.import_status = "Reading Classic language settings (read-only)…".into();
        cx.notify();
        cx.spawn(async move |owner,cx|{
            let result=cx.background_spawn(async move {read_classic_language_preview(&path,&native)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.semantic_navigation;
                if !state.import_open || state.import_request!=request {return;}
                state.import_busy=false;
                match result {
                    Ok(preview)=>{
                        state.import_status=if preview.entries.is_empty() {"No Classic language settings found".into()}
                            else if preview.unknown_languages>0 {"Review each entry before enabling. Settings for unsupported languages were left out.".into()} else {"Review each entry before enabling.".into()};
                        state.import_preview=Some(Arc::new(preview));
                    }
                    Err(error)=>state.import_status=format!("Classic preview unavailable: {error}"),
                }
                cx.notify();
            });
        }).detach();
    }

    fn review_classic_language_entry(
        &mut self,
        snapshot: &Arc<ImportPreview>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.semantic_navigation;
        if state.setting_busy
            || state.import_busy
            || !state.import_open
            || state
                .import_preview
                .as_ref()
                .is_none_or(|active| !Arc::ptr_eq(active, snapshot))
        {
            return;
        }
        let Some(entry) = snapshot.entries.get(index) else {
            return;
        };
        if entry.disposition != ImportDisposition::Review
            || self
                .native_settings
                .language_servers
                .contains_key(entry.language)
        {
            return;
        }
        let Some(provider) = entry.provider_id else {
            return;
        };
        let language = entry.language;
        let executable = entry
            .reviewed_candidate
            .as_ref()
            .map_or("", |candidate| candidate.executable.as_str())
            .to_owned();
        // A review draft still requires a separate native CAS approval.
        // Never overwrite an existing Native provider or import extra args.
        let state = &mut self.semantic_navigation;
        let had_draft = state.setting_draft.is_some();
        // A closed input has not been mounted to reconcile its cleared
        // value. Only check composition when replacing a visible draft.
        if !state.setting_input.update(cx, |input, cx| {
            (!had_draft || input.form_action_ready(window, cx)) && input.set_query(&executable, cx)
        }) {
            state.import_status =
                "Finish editing the existing draft before reviewing this entry.".into();
            cx.notify();
            return;
        }
        state.cancel_classic_import();
        state.setting_draft = Some(LanguageDraft {
            language,
            provider,
            expected: None,
            node_entrypoint: None,
        });
        state.setting_status="Classic suggestion loaded. Review the local executable and fixed arguments; Approve & Enable to save.".into();
        self.scan_language_servers(cx);
    }

    fn begin_language_setting(&mut self, language: &'static str, cx: &mut Context<Self>) {
        if self.semantic_navigation.setting_busy {
            return;
        }
        let Some(item) = LANGUAGES.iter().find(|item| item.settings_id == language) else {
            return;
        };
        let expected = self.native_settings.language_servers.get(language).cloned();
        let provider = expected
            .as_ref()
            .and_then(|config| config.provider(language))
            .unwrap_or(&item.providers[0]);
        let path = expected
            .as_ref()
            .map_or("", |config| config.executable.as_str());
        if !self
            .semantic_navigation
            .setting_input
            .update(cx, |input, cx| input.set_query(path, cx))
        {
            self.semantic_navigation.setting_status =
                "Could not prepare language server executable input".into();
            cx.notify();
            return;
        }
        self.semantic_navigation.setting_draft = Some(LanguageDraft {
            language,
            provider: provider.id,
            node_entrypoint: expected
                .as_ref()
                .and_then(|server| server.node_entrypoint.clone()),
            expected,
        });
        self.semantic_navigation.setting_status =
            "Review the exact local executable before enabling. It can access your workspace."
                .into();
        self.scan_language_servers(cx);
    }

    fn scan_language_servers(&mut self, cx: &mut Context<Self>) {
        if self.semantic_navigation.setting_busy {
            return;
        }
        let Some(language) = self
            .semantic_navigation
            .setting_draft
            .as_ref()
            .map(|draft| draft.language)
        else {
            return;
        };
        self.semantic_navigation.cancel_discovery();
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let smoke_dirs = self.semantic_navigation.smoke_discovery_dirs.clone();
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.semantic_navigation.discovery = Some(flag.clone());
        self.semantic_navigation.discovery_status = "Checking installed local tools…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let canceled = flag.clone();
            let candidates = cx
                .background_spawn(
                    async move {
                        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
                        if let Some(dirs)=smoke_dirs.as_ref(){
                            return alera_gpui_desktop::native_language_discovery::smoke_discover_language_servers(language,&root,dirs,&canceled);
                        }
                        discover_language_servers(language,&root,&canceled)
                    },
                )
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.semantic_navigation;
                if view.workspace_generation != generation
                    || state.setting_busy
                    || state.setting_draft.as_ref().map(|draft| draft.language) != Some(language)
                    || state
                        .discovery
                        .as_ref()
                        .is_none_or(|active| !Arc::ptr_eq(active, &flag))
                {
                    return;
                }
                state.discovery = None;
                state.discovery_status = if candidates.is_empty() {
                    "No supported executable found. Enter the path manually.".into()
                } else {
                    "Choose a detected server, then Approve & Enable.".into()
                };
                state.discovered = Arc::new(candidates);
                cx.notify();
            });
        })
        .detach();
    }

    fn select_discovered_language_server(
        &mut self,
        language: &'static str,
        snapshot: &Arc<Vec<DiscoveredServer>>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.semantic_navigation;
        if state.setting_busy
            || !Arc::ptr_eq(&state.discovered, snapshot)
            || state.setting_draft.as_ref().map(|draft| draft.language) != Some(language)
        {
            return;
        }
        let Some(candidate) = snapshot.get(index) else {
            return;
        };
        let Some(provider) = candidate.server.provider(language) else {
            return;
        };
        if !state.setting_input.update(cx, |input, cx| {
            input.form_action_ready(window, cx) && input.set_query(&candidate.server.executable, cx)
        }) {
            state.setting_status =
                "Finish input composition before selecting a detected executable".into();
            cx.notify();
            return;
        }
        let draft = state.setting_draft.as_mut().unwrap();
        draft.provider = provider.id;
        draft.node_entrypoint = candidate.server.node_entrypoint.clone();
        state.setting_status =
            "Candidate selected. Review the path and arguments, then Approve & Enable.".into();
        cx.notify();
    }

    fn save_language_setting(
        &mut self,
        disable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.semantic_navigation.setting_busy {
            return;
        }
        let Some(draft) = self.semantic_navigation.setting_draft.as_ref() else {
            return;
        };
        let Some(store) = self.native_settings_store.clone() else {
            return;
        };
        if !disable
            && !self
                .semantic_navigation
                .setting_input
                .update(cx, |input, cx| input.form_action_ready(window, cx))
        {
            return;
        }
        let language = draft.language;
        let expected = draft.expected.clone();
        let next = (!disable).then(|| LocalLanguageServer {
            node_entrypoint: draft.node_entrypoint.clone(),
            provider_id: draft.provider.into(),
            executable: self
                .semantic_navigation
                .setting_input
                .read(cx)
                .query()
                .trim()
                .to_owned(),
        });
        if next
            .as_ref()
            .is_some_and(|server| !server.valid_shape(language))
        {
            self.semantic_navigation.setting_status = "Choose a local executable or a detected npm package with its Node runtime; shell wrappers are not supported".into();
            cx.notify();
            return;
        }
        self.semantic_navigation.reset();
        self.semantic_navigation.setting_busy = true;
        self.semantic_navigation.setting_status =
            "Saving reviewed device-local language server…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    store.compare_and_set_language_server(
                        language,
                        expected.as_ref(),
                        next.as_ref(),
                    )
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.semantic_navigation.setting_busy = false;
                match result {
                    Ok(settings) => {
                        view.native_settings.language_servers = settings.language_servers;
                        view.semantic_navigation.setting_draft = None;
                        view.semantic_navigation
                            .setting_input
                            .update(cx, |input, cx| input.clear(cx));
                        view.semantic_navigation.setting_status = if disable {
                            "Language server disabled"
                        } else {
                            "Local language server enabled; press F12 in its editor"
                        }
                        .into();
                    }
                    Err(error) => {
                        view.semantic_navigation.setting_status =
                            format!("Could not confirm setting: {error}")
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_language_server_settings(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let state = &self.semantic_navigation;
        let locale = self.settings_menu_locale;
        let ready = !state.setting_busy && self.native_settings_store.is_some();
        let mut panel = div().id("native-language-server-settings").p_4().flex().flex_col().gap_2()
            .when(!state.setting_status.is_empty(), |panel| panel.child(native_settings_row::setting_note(native_settings_row::setting_status(locale, &state.setting_status))))
            .child(self.render_mobile_language_approval(cx));
        panel=panel.child(
            div().flex().items_center().gap_2()
                .child(div().flex_1().text_xs().text_color(rgb(MUTED)).child(tr(locale,"Import language settings from the Classic app. Existing settings are kept.")))
                .child(native_components::graph_review_action("lsp-classic-import",ready,
                    native_components::compact_action("language-classic-import",tr(locale,if state.import_open {"Close"}else{"Import from Classic"}),ready)
                    .on_click(cx.listener(|view,_,_,cx|view.open_classic_language_import(cx)))))
        );
        if state.import_open {
            let mut import = div()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .flex()
                .flex_col()
                .gap_2()
                .child(state.import_input.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(native_settings_row::setting_status(locale, &state.import_status)),
                        )
                        .child(native_components::graph_review_action(
                            "lsp-classic-preview",
                            ready && !state.import_busy,
                            native_components::compact_action(
                                "language-classic-preview",
                                tr(locale, "Preview"),
                                ready && !state.import_busy,
                            )
                            .on_click(cx.listener(
                                |view, _, window, cx| view.scan_classic_language_import(window, cx),
                            )),
                        )),
                );
            if let Some(preview) = state.import_preview.as_ref() {
                for (index, entry) in preview.entries.iter().enumerate() {
                    let already = self
                        .native_settings
                        .language_servers
                        .contains_key(entry.language);
                    let disposition = if already {
                        ImportDisposition::AlreadyConfigured
                    } else {
                        entry.disposition
                    };
                    let snapshot = preview.clone();
                    import = import.child(
                        div()
                            .p_2()
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_sm().child(format!(
                                                "{} · {}",
                                                entry.language,
                                                entry.provider_id.unwrap_or("-")
                                            )))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .child(tr(locale, disposition.label())),
                                            ),
                                    )
                                    .when(disposition == ImportDisposition::Review, |row| {
                                        row.child({
                                            let button = native_components::compact_action(
                                                ("language-classic-review", index),
                                                tr(locale, "Review"),
                                                ready,
                                            )
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.review_classic_language_entry(
                                                    &snapshot, index, window, cx,
                                                )
                                            }));
                                            if entry.language == "go" {
                                                native_components::graph_review_action(
                                                    "lsp-classic-review-go",
                                                    ready,
                                                    button,
                                                )
                                            } else {
                                                button.into_any_element()
                                            }
                                        })
                                    }),
                            )
                            .when_some(entry.classic_path.clone(), |row, path| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .truncate()
                                        .child(path),
                                )
                            }),
                    );
                }
            }
            panel = panel.child(import);
        }
        for language in LANGUAGES {
            let id = language.settings_id;
            let config = self.native_settings.language_servers.get(id);
            let status = config.map_or_else(|| tr(locale, "Disabled"), |server| {
                format!("{} · {}", tr(locale, "Enabled"), server.provider_id)
            });
            panel = panel.child(
                div()
                    .id(format!("language-server-row-{id}"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().text_sm().font_weight(gpui::FontWeight::MEDIUM).child(language_title(id)))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &status)))
                            .child({
                                let button = native_components::compact_action(
                                    format!("language-server-configure-{id}"),
                                    tr(locale, "Configure"),
                                    ready,
                                )
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.begin_language_setting(id, cx)
                                }));
                                if id == "go" {
                                    native_components::graph_review_action(
                                        "lsp-configure-go",
                                        ready,
                                        button,
                                    )
                                } else if id == "python" {
                                    native_components::graph_review_action(
                                        "lsp-configure-python",
                                        ready,
                                        button,
                                    )
                                } else {
                                    button.into_any_element()
                                }
                            }),
                    )
                    .when_some(
                        config.and_then(|server| server.node_entrypoint.clone()),
                        |row, entry| {
                            row.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr_message(locale, &format!("Node package entry: {entry}"))),
                            )
                        },
                    )
                    .when_some(
                        config.map(|server| server.executable.clone()),
                        |row, path| {
                            row.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .truncate()
                                    .child(path),
                            )
                        },
                    ),
            );
            // Expand configuration directly under the selected language,
            // not at the end of the entire settings catalog.
            if let Some(draft) = state
                .setting_draft
                .as_ref()
                .filter(|draft| !state.setting_busy && draft.language == id)
            {
                let provider = language
                    .providers
                    .iter()
                    .find(|item| item.id == draft.provider)
                    .unwrap_or(&language.providers[0]);
                let mut form = div()
                    .p_2()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded_md()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .child(format!("{} {}", tr(locale, "Configure"), language_title(draft.language))),
                    )
                    .child(div().flex().flex_wrap().gap_1().children(
                        language.providers.iter().map(|item| {
                            let id = item.id;
                            let language_id = language.settings_id;
                            native_components::compact_action(
                                format!("language-server-provider-{id}"),
                                item.program,
                                ready && id != draft.provider,
                            )
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    let state=&mut view.semantic_navigation;
                                    if !state.setting_busy && state.setting_draft.as_ref().is_some_and(|draft|draft.language==language_id && draft.provider!=id)
                                        && state.setting_input.update(cx,|input,cx|input.form_action_ready(window,cx)&&input.set_query("",cx)) {
                                        let draft=state.setting_draft.as_mut().unwrap();
                                        draft.provider=id;
                                        draft.node_entrypoint=None;
                                        state.setting_status="Provider changed; select a new executable or detected package.".into();
                                    }
                                    cx.notify();
                                },
                            ))
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(native_settings_row::setting_status(locale, &state.discovery_status)),
                            )
                            .child(
                                native_components::compact_action(
                                    "language-server-rescan",
                                    tr(locale, "Detect Installed"),
                                    ready && state.discovery.is_none(),
                                )
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.scan_language_servers(cx)),
                                ),
                            ),
                    )
                    .children(
                        state
                            .discovered
                            .iter()
                            .enumerate()
                            .map(|(index, candidate)| {
                                let snapshot = state.discovered.clone();
                                let language_id = draft.language;
                                let label = candidate
                                    .server
                                    .provider(language_id)
                                    .map_or_else(|| tr(locale, "Language server"), |provider| provider.program.to_owned());
                                div()
                                    .id(("detected-language-server", index))
                                    .p_2()
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .rounded_md()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_sm().child(format!(
                                                "{label} · {}",
                                                tr(locale, candidate.source.label())
                                            )))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .truncate()
                                                    .child(candidate.server.executable.clone()),
                                            )
                                            .when_some(candidate.server.node_entrypoint.clone(),|row,entry|row.child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!("Script: {entry}"))))),
                                    )
                                    .child({
                                        let button = native_components::compact_action(
                                            ("use-detected-language-server", index),
                                            tr(locale, "Use"),
                                            ready,
                                        )
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.select_discovered_language_server(
                                                language_id,
                                                &snapshot,
                                                index,
                                                window,
                                                cx,
                                            )
                                        }));
                                        if index == 0 {
                                            native_components::graph_review_action(
                                                "lsp-use-first",
                                                ready,
                                                button,
                                            )
                                        } else {
                                            button.into_any_element()
                                        }
                                    })
                            }),
                    )
                    .when_some(draft.node_entrypoint.clone(),|form,entry|form.child(
                        div().p_2().rounded_md().border_1().border_color(rgb(BORDER)).flex().flex_col().gap_1()
                            .child(div().text_sm().child(tr(locale, "Direct Node launcher")))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!("Reviewed package script: {entry}"))))
                            .child(native_components::compact_action("lsp-clear-node-entry",tr(locale, "Use direct executable instead"),ready)
                                .on_click(cx.listener(|view,_,window,cx|{
                                    let state=&mut view.semantic_navigation;
                                    if !state.setting_busy && state.setting_input.update(cx,|input,cx|input.form_action_ready(window,cx)&&input.set_query("",cx)){
                                        if let Some(draft)=state.setting_draft.as_mut(){draft.node_entrypoint=None;}
                                        cx.notify();
                                    }
                                })))))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, if draft.node_entrypoint.is_some() {"Node executable"}else{"Server executable"})))
                    .child(state.setting_input.clone())
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{} {}",
                        tr(locale, "Fixed arguments:"),
                        provider.default_args.join(" ")
                    )))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(native_components::graph_review_action(
                                "lsp-enable",
                                ready,
                                native_components::compact_action(
                                    "language-server-enable",
                                    tr(locale, "Approve and Enable"),
                                    ready,
                                )
                                .on_click(cx.listener(
                                    |view, _, window, cx| {
                                        view.save_language_setting(false, window, cx)
                                    },
                                )),
                            ))
                            .child(native_components::graph_review_action(
                                "lsp-disable",
                                ready && draft.expected.is_some(),
                                native_components::compact_action(
                                    "language-server-disable",
                                    tr(locale, "Disable"),
                                    ready && draft.expected.is_some(),
                                )
                                .on_click(cx.listener(
                                    |view, _, window, cx| {
                                        view.save_language_setting(true, window, cx)
                                    },
                                )),
                            ))
                            .child(
                                native_components::compact_action(
                                    "language-server-cancel",
                                    tr(locale, "Cancel"),
                                    ready,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.semantic_navigation.setting_draft = None;
                                        view.semantic_navigation.cancel_discovery();
                                        cx.notify();
                                    },
                                )),
                            ),
                    );
                if cfg!(windows) {
                    form = form.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, "Windows uses an .exe file or a detected npm package through Node. Batch scripts are never run.")),
                    );
                }
                panel = panel.child(form);
            }
        }
        panel.into_any_element()
    }
}
