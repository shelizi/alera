use super::*;

impl Workbench {
    pub(super) fn find_text_references_action(
        &mut self,
        _: &FindTextReferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_language_navigation(
            alera_gpui_desktop::native_language_server::NavigationKind::References,
            window,
            cx,
        );
    }

    pub(super) fn open_references_panel(&mut self, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::References;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    /// Find whole-identifier text occurrences in saved workspace files.
    /// No LSP provider is connected yet; this cannot distinguish definitions,
    /// comments, strings, shadowing or language-specific symbols.
    pub(super) fn find_text_references(&mut self, cx: &mut Context<Self>) {
        self.semantic_navigation.reset();
        self.open_references_panel(cx);
        let Some(owner) = self.focused_editor() else {
            self.references_error =
                Some("Open an Editor file, select a symbol, then run Find Text References".into());
            cx.notify();
            return;
        };
        let (path, symbol) = {
            let editor = owner.read(cx);
            let document = editor.document();
            (
                document.path().map(Path::to_path_buf),
                identifier_at_cursor(document.content(), document.selection(), document.cursor()),
            )
        };
        let Some(path) = path.filter(|path| path.starts_with(self.model.root())) else {
            self.references_error =
                Some("Find Text References requires a saved file inside this workspace".into());
            cx.notify();
            return;
        };
        let _ = path; // The root and identifier, not a user's absolute path, define the scan.
        let Some(symbol) = symbol else {
            self.references_error =
                Some("Select a single identifier or place the Editor caret on a symbol".into());
            cx.notify();
            return;
        };
        self.references_request = self.references_request.wrapping_add(1);
        let ticket = self.references_request;
        let workspace_generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        self.references_symbol = Some(symbol.clone());
        self.clear_reference_search_matches();
        self.references_truncated = false;
        self.references_error = None;
        self.references_loading = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut result =
                        search_worktree_contents(&root, &symbol, WorktreeContentScope::Current)?;
                    result.matches.retain(|hit| {
                        is_whole_identifier_hit(&hit.hit.snippet, hit.hit.column, &symbol)
                    });
                    Ok::<_, std::io::Error>(result)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != workspace_generation
                    || view.references_request != ticket
                {
                    return;
                }
                view.references_loading = false;
                match result {
                    Ok(found) => {
                        view.references_matches = Arc::new(found.matches);
                        view.references_truncated = found.truncated;
                        view.references_error = None;
                    }
                    Err(error) => {
                        view.clear_reference_search_matches();
                        view.references_truncated = false;
                        view.references_error =
                            Some(format!("Text reference scan failed: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn clear_reference_search_matches(&mut self) {
        self.references_matches = Arc::default();
        self.references_results_scroll
            .set_offset(gpui::point(px(0.), px(0.)));
    }

    pub(super) fn clear_text_references(&mut self, cx: &mut Context<Self>) {
        self.references_request = self.references_request.wrapping_add(1);
        self.references_symbol = None;
        self.clear_reference_search_matches();
        self.references_loading = false;
        self.references_error = None;
        self.references_truncated = false;
        cx.notify();
    }

    fn open_reference_hit(
        &mut self,
        hit: &WorktreeContentMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_reference_hit_with_mode(hit, false, window, cx);
    }

    pub(super) fn open_reference_hit_with_mode(
        &mut self,
        hit: &WorktreeContentMatch,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.references_matches.iter().any(|item| item == hit) {
            self.model
                .set_status("Text references changed; run Find Text References again");
            cx.notify();
            return;
        }
        self.open_checked_search_hit_with_mode(hit, beside, window, cx);
    }
}
