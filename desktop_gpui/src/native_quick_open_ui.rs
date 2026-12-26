//! Quick Open state the Explorer filter does not share: the Git-ignored mode
//! with its own index, and full paths that open outside Alera.
use super::*;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::quick_open_path::{absolute_query_path, probe, QuickOpenPathKind};
use gpui_kit::component::list::ListItem;

/// Long enough to skip the partial paths of someone who types.
const PATH_CHECK_DELAY: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, PartialEq, Eq)]
struct QuickOpenIndexMode {
    include_ignored: bool,
    show_hidden: bool,
}

/// Holds one mode at a time. An index of the other mode is never shown.
#[derive(Default)]
pub(super) struct QuickOpenIndexSlot {
    index: Option<(QuickOpenIndexMode, Arc<WorkspaceFileIndex>)>,
    loading: Option<QuickOpenIndexMode>,
    dirty: bool,
    request: u64,
}

impl QuickOpenIndexSlot {
    pub(super) fn invalidate(&mut self) {
        *self = Self { request: self.request.wrapping_add(1), ..Self::default() };
    }

    pub(super) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn current(&self, mode: QuickOpenIndexMode, root: &Path) -> Option<&Arc<WorkspaceFileIndex>> {
        self.index.as_ref()
            .filter(|(kept, index)| *kept == mode && index.root() == root)
            .map(|(_, index)| index)
    }

    /// The ticket of the scan to start, or none while the slot is up to date.
    fn begin(&mut self, mode: QuickOpenIndexMode, root: &Path) -> Option<u64> {
        if self.loading == Some(mode) || (!self.dirty && self.current(mode, root).is_some()) {
            return None;
        }
        self.request = self.request.wrapping_add(1);
        self.loading = Some(mode);
        self.dirty = false;
        Some(self.request)
    }
}

pub(super) type QuickOpenPathOpener = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuickOpenPathState {
    Checking,
    Found(QuickOpenPathKind),
    Missing,
}

pub(super) struct QuickOpenPathCheck {
    target: Option<(PathBuf, QuickOpenPathState)>,
    open_when_checked: bool,
    request: u64,
    pub(super) opener: QuickOpenPathOpener,
}

impl Default for QuickOpenPathCheck {
    fn default() -> Self {
        Self {
            target: None,
            open_when_checked: false,
            request: 0,
            opener: Arc::new(alera_gpui_desktop::git_external_open::launch_absolute_path),
        }
    }
}

impl QuickOpenPathCheck {
    pub(super) fn clear(&mut self) {
        self.target = None;
        self.open_when_checked = false;
        self.request = self.request.wrapping_add(1);
    }

    /// The ticket of the check to run, or none when this path is known.
    fn begin(&mut self, path: Option<&Path>) -> Option<u64> {
        if self.target.as_ref().map(|(path, _)| path.as_path()) == path {
            return None;
        }
        self.clear();
        self.target = Some((path?.to_path_buf(), QuickOpenPathState::Checking));
        Some(self.request)
    }

    /// Whether Enter was pressed while the check ran and can now be answered.
    fn finish(&mut self, request: u64, kind: Option<QuickOpenPathKind>) -> bool {
        let Some((_, state)) = self.target.as_mut().filter(|_| self.request == request) else {
            return false;
        };
        *state = kind.map_or(QuickOpenPathState::Missing, QuickOpenPathState::Found);
        std::mem::take(&mut self.open_when_checked) && kind.is_some()
    }

    /// The path Enter opens now. A running check opens it when it is done.
    fn accept(&mut self) -> Option<(PathBuf, QuickOpenPathKind)> {
        match self.target.as_ref()? {
            (path, QuickOpenPathState::Found(kind)) => Some((path.clone(), *kind)),
            (_, QuickOpenPathState::Checking) => {
                self.open_when_checked = true;
                None
            }
            (_, QuickOpenPathState::Missing) => None,
        }
    }

    pub(super) fn state(&self) -> Option<QuickOpenPathState> {
        self.target.as_ref().map(|(_, state)| *state)
    }
}

impl Workbench {
    fn quick_open_index_mode(&self) -> QuickOpenIndexMode {
        QuickOpenIndexMode {
            include_ignored: self.quick_open_include_ignored,
            show_hidden: self.explorer_visibility.show_hidden,
        }
    }

    /// The Explorer filter's index fits as long as both hide ignored files.
    fn quick_open_uses_explorer_index(&self) -> bool {
        !self.quick_open_include_ignored && !self.explorer_visibility.show_ignored
    }

    pub(super) fn quick_open_active_index(&self) -> Option<&Arc<WorkspaceFileIndex>> {
        if self.quick_open_uses_explorer_index() {
            self.file_index.as_ref()
        } else {
            self.quick_open_index.current(self.quick_open_index_mode(), self.model.root())
        }
    }

    pub(super) fn quick_open_index_loading(&self) -> bool {
        if self.quick_open_uses_explorer_index() {
            self.file_index_loading
        } else {
            self.quick_open_index.loading.is_some()
        }
    }

    pub(super) fn ensure_quick_open_index(&mut self, cx: &mut Context<Self>) {
        if self.quick_open_uses_explorer_index() {
            self.quick_open_index.dirty = false;
            self.ensure_file_index(cx);
            return;
        }
        let mode = self.quick_open_index_mode();
        let root = self.model.root().to_path_buf();
        let Some(request) = self.quick_open_index.begin(mode, &root) else { return };
        let excluded = self.quick_open_excluded_directories();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                if mode.include_ignored {
                    WorkspaceFileIndex::scan_with_ignored(&root, mode.show_hidden, &excluded)
                } else {
                    WorkspaceFileIndex::scan_with_options(&root, ExplorerVisibilityOptions {
                        show_ignored: false,
                        show_hidden: mode.show_hidden,
                    })
                }
            }).await;
            view.update(cx, |view, cx| {
                if view.quick_open_index.request != request {
                    return;
                }
                view.quick_open_index.loading = None;
                match result {
                    Ok(index) => {
                        let selection = view.quick_open_selection(cx);
                        view.quick_open_index.index = Some((mode, Arc::new(index)));
                        view.restore_quick_open_selection(selection);
                    }
                    Err(error) => view.model.set_status(format!("Quick Open scan failed: {error}")),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    pub(super) fn quick_open_selection(&self, cx: &App) -> Option<(String, PathBuf)> {
        let query = self.quick_open.as_ref()?.read(cx).query().to_owned();
        let path = self.quick_open_matches(&query).get(self.quick_open_selected_index)?.clone();
        Some((query, path))
    }

    pub(super) fn restore_quick_open_selection(&mut self, selection: Option<(String, PathBuf)>) {
        let Some((query, path)) = selection else { return };
        let matches = self.quick_open_matches(&query);
        self.quick_open_selected_index = matches.iter().position(|candidate| candidate == &path)
            .unwrap_or_else(|| self.quick_open_selected_index.min(matches.len().saturating_sub(1)));
    }

    fn reset_quick_open_selection(&mut self) {
        self.quick_open_selected_index = 0;
        self.quick_open_results_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
    }

    pub(super) fn set_quick_open_include_ignored(
        &mut self, include: bool, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.quick_open_include_ignored != include {
            self.cancel_implicit_code_open();
            self.quick_open_include_ignored = include;
            self.reset_quick_open_selection();
            self.save_sidebar_layout(cx);
            self.ensure_quick_open_index(cx);
        }
        // Arrows and Enter belong to the search field.
        if let Some(input) = &self.quick_open {
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    pub(super) fn quick_open_query_changed(
        &mut self, query: String, window: &mut Window, cx: &mut Context<Self>,
    ) {
        self.check_quick_open_path(&query, window, cx);
        self.quick_open_selection_query = query;
        self.reset_quick_open_selection();
    }

    fn check_quick_open_path(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let path = absolute_query_path(query);
        let Some(request) = self.quick_open_path.begin(path.as_deref()) else { return };
        let Some(path) = path else { return };
        cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(PATH_CHECK_DELAY).await;
            if !view.update(cx, |view, _| view.quick_open_path.request == request).unwrap_or(false) {
                return;
            }
            let kind = cx.background_spawn(async move { probe(&path) }).await;
            let _ = view.update_in(cx, |view, window, cx| {
                if view.quick_open_path.finish(request, kind) {
                    view.launch_quick_open_path(window, cx);
                }
                cx.notify();
            });
        }).detach();
    }

    /// Enter on a full path, also when it was pasted a moment ago.
    pub(super) fn open_quick_open_path(
        &mut self, query: String, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.quick_open_selection_query != query {
            self.quick_open_query_changed(query, window, cx);
        }
        self.launch_quick_open_path(window, cx);
        cx.notify();
    }

    fn launch_quick_open_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_open.is_none() {
            return;
        }
        let Some((path, kind)) = self.quick_open_path.accept() else { return };
        let opener = self.quick_open_path.opener.clone();
        self.close_quick_open_dialog(window, cx);
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { opener(&path) }).await;
            let _ = view.update(cx, |view, cx| {
                let locale = view.settings_menu_locale;
                match result {
                    Ok(()) => view.model.set_quiet_status(tr(locale, match kind {
                        QuickOpenPathKind::File => "Opened file with system default application",
                        QuickOpenPathKind::Folder => "Opened system file manager",
                    })),
                    Err(error) => view.model.set_error_status(
                        tr(locale, "Could not open this path: {error}").replace("{error}", &error),
                    ),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_quick_open_path(
        &self, query: &str, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let path = absolute_query_path(query)?;
        let locale = self.settings_menu_locale;
        let state = self.quick_open_path.target.as_ref()
            .filter(|(checked, _)| *checked == path)
            .map_or(QuickOpenPathState::Checking, |(_, state)| *state);
        let label = match state {
            QuickOpenPathState::Found(QuickOpenPathKind::File) => "Open with Default App",
            QuickOpenPathState::Found(QuickOpenPathKind::Folder) => "Open Folder",
            QuickOpenPathState::Checking | QuickOpenPathState::Missing => {
                let message = if state == QuickOpenPathState::Missing { "Path not found" } else { "Checking path…" };
                return Some(div().px_2().py_1().text_sm().text_color(rgb(MUTED)).child(tr(locale, message)).into_any_element());
            }
        };
        let full_path = path.display().to_string();
        let query = query.to_owned();
        Some(
            ListItem::new("native-quick-open-path")
                .w_full().min_w_0().px_2().py_1().rounded_sm().text_sm()
                .selected(true)
                .accessibility_label(format!("{}: {full_path}", tr(locale, label)))
                .child(
                    div().min_w_0().flex_1().flex().items_center().gap_2()
                        .child(div().flex_shrink_0().child(tr(locale, label)))
                        .child(div().min_w_0().flex_1().truncate().text_xs().text_color(rgb(MUTED)).child(full_path)),
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |view, _: &gpui::ClickEvent, window, cx| {
                    view.open_quick_open_path(query.clone(), window, cx);
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_slot_never_offers_the_other_mode() {
        let dir = tempfile::tempdir().unwrap();
        let index = Arc::new(WorkspaceFileIndex::scan(dir.path()).unwrap());
        let root = index.root().to_path_buf();
        let ignored = QuickOpenIndexMode { include_ignored: true, show_hidden: false };
        let visible = QuickOpenIndexMode { include_ignored: false, ..ignored };
        let mut slot = QuickOpenIndexSlot::default();
        let first = slot.begin(ignored, &root).unwrap();
        assert_eq!(slot.begin(ignored, &root), None);
        // Switching while a scan runs retires it.
        assert_ne!(slot.begin(visible, &root), Some(first));
        assert_ne!(slot.request, first);
        slot.loading = None;
        slot.index = Some((visible, index));
        assert!(slot.current(visible, &root).is_some());
        assert!(slot.current(ignored, &root).is_none());
        assert!(slot.current(visible, Path::new("elsewhere")).is_none());
        assert_eq!(slot.begin(visible, &root), None);
        slot.mark_dirty();
        assert!(slot.begin(visible, &root).is_some());
        assert!(slot.current(visible, &root).is_some());
        let retired = slot.request;
        slot.invalidate();
        assert_ne!(slot.request, retired);
        assert!(slot.current(visible, &root).is_none());
    }

    #[test]
    fn enter_waits_for_the_check_of_the_current_path_only() {
        let mut check = QuickOpenPathCheck::default();
        assert_eq!(check.accept(), None);
        let old = check.begin(Some(Path::new("old"))).unwrap();
        assert_eq!(check.accept(), None);
        // Typing on drops the Enter meant for the previous path.
        let new = check.begin(Some(Path::new("new"))).unwrap();
        assert!(!check.finish(old, Some(QuickOpenPathKind::File)));
        assert_eq!(check.state(), Some(QuickOpenPathState::Checking));
        assert!(!check.finish(new, Some(QuickOpenPathKind::Folder)));
        assert_eq!(check.begin(Some(Path::new("new"))), None);
        assert_eq!(check.accept(), Some((PathBuf::from("new"), QuickOpenPathKind::Folder)));

        let pasted = check.begin(Some(Path::new("pasted"))).unwrap();
        assert_eq!(check.accept(), None);
        assert!(check.finish(pasted, Some(QuickOpenPathKind::File)));
        let missing = check.begin(Some(Path::new("missing"))).unwrap();
        assert_eq!(check.accept(), None);
        assert!(!check.finish(missing, None));
        assert_eq!((check.accept(), check.state()), (None, Some(QuickOpenPathState::Missing)));
        assert_eq!(check.begin(None), None);
        assert_eq!(check.state(), None);
    }

    #[test]
    fn quick_open_texts_are_translated() {
        use alera_gpui_desktop::native_i18n::UiLocale;
        for source in [
            "Include Git-ignored files", "Open with Default App", "Open Folder", "Path not found",
            "Checking path…", "Could not open this path: {error}",
        ] {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                assert_ne!(tr(locale, source), source, "{source} in {}", locale.tag());
            }
        }
    }
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_quick_open_smoke.rs"]
pub(crate) mod smoke;
