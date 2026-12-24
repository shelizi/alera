//! Classic Text Actions for the active document selection. A worker runs
//! the configured read-only Agent. Only an unchanged target can accept output.
use alera_gpui_desktop::native_i18n::tr;
use super::*;
use alera_gpui_desktop::{
    runtime_bridge::RuntimeCliBridge,
    text_action_bridge::{
        TextActionCatalog, TextActionEntry, TextActionOutput, MAX_SELECTION_BYTES,
    },
};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
struct Capture {
    instance: u64,
    epoch: u64,
    path: Option<PathBuf>,
    root: PathBuf,
    text: String,
    selection: Range<usize>,
    reversed: bool,
}

impl Capture {
    fn new(instance: u64, epoch: u64, doc: &EditorDocument) -> Option<Self> {
        let selection = doc.selection();
        if doc.marked().is_some()
            || selection.is_empty()
            || selection.len() > MAX_SELECTION_BYTES
            || doc.content().get(selection.clone()).is_none()
        {
            return None;
        }
        Some(Self {
            instance,
            epoch,
            path: doc.path().map(Path::to_path_buf),
            root: doc.root().to_path_buf(),
            text: doc.content().to_owned(),
            selection,
            reversed: doc.selection_reversed(),
        })
    }

    fn matches(&self, instance: Option<u64>, epoch: u64, doc: &EditorDocument) -> bool {
        instance == Some(self.instance)
            && epoch == self.epoch
            && doc.path() == self.path.as_deref()
            && doc.root() == self.root
            && doc.content() == self.text
            && doc.selection() == self.selection
            && doc.selection_reversed() == self.reversed
            && doc.marked().is_none()
    }

    fn selected(&self) -> &str {
        &self.text[self.selection.clone()]
    }

    fn replace(&self, doc: &mut EditorDocument, replacement: &str) -> io::Result<()> {
        if replacement.trim().is_empty()
            || replacement.contains('\0')
            || replacement.len() > MAX_SELECTION_BYTES
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Text Action returned invalid replacement",
            ));
        }
        // Keep the document's uniform newline policy. Mixed-EOL documents
        // retain the Agent's exact replacement bytes, without normalizing the
        // rest of the document.
        let replacement = match doc.kit_line_ending() {
            Some(alera_gpui_desktop::editor::KitLineEnding::CrLf) => {
                replacement.replace("\r\n", "\n").replace('\n', "\r\n")
            }
            Some(alera_gpui_desktop::editor::KitLineEnding::Lf) => {
                replacement.replace("\r\n", "\n")
            }
            None => replacement.to_owned(),
        };
        doc.replace(None, &replacement)
    }
}

struct TextActionRequest {
    capture: Capture,
    canceled: AtomicBool,
}

enum Phase {
    Loading,
    Choose(TextActionCatalog),
    Running(String),
}

struct Session {
    request: Arc<TextActionRequest>,
    phase: Phase,
}

#[derive(Default)]
pub(super) struct TextActionsUi {
    session: Option<Session>,
}

impl TextActionsUi {
    fn cancel(&mut self) {
        if let Some(session) = self.session.take() {
            session.request.canceled.store(true, Ordering::Release);
        }
    }
}

impl Drop for TextActionsUi {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl NativeEditor {
    pub(super) fn text_actions_available(&self, cx: &App) -> bool {
        !self.tabs.is_empty()
            && !self.kit_has_pending_input(cx)
            && self.tabs.document().is_some_and(|doc| {
                doc.marked().is_none()
                    && !doc.selection().is_empty()
                    && doc.selection().len() <= MAX_SELECTION_BYTES
            })
    }

    fn sync_text_action_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.kit_editor.as_ref().map(|kit| kit.state.clone()) {
            self.publish_kit_editor(state, false, window, cx);
        }
    }

    fn capture_text_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Arc<TextActionRequest>> {
        self.sync_text_action_selection(window, cx);
        if !self.text_actions_available(cx) {
            return None;
        }
        let capture = Capture::new(
            self.active_tab_instance()?,
            self.input_mount_epoch,
            self.doc(),
        )?;
        Some(Arc::new(TextActionRequest {
            capture,
            canceled: AtomicBool::new(false),
        }))
    }

    fn request_current(&self, request: &Arc<TextActionRequest>, cx: &App) -> bool {
        self.text_actions
            .session
            .as_ref()
            .is_some_and(|session| Arc::ptr_eq(&session.request, request))
            && !request.canceled.load(Ordering::Acquire)
            && !self.kit_has_pending_input(cx)
            && self.tabs.document().is_some_and(|doc| {
                request
                    .capture
                    .matches(self.active_tab_instance(), self.input_mount_epoch, doc)
            })
    }

    pub(super) fn cancel_text_actions(&mut self) {
        self.text_actions.cancel();
    }

    pub(super) fn open_text_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_actions.session.is_some() {
            self.text_actions.cancel();
            cx.notify();
            return;
        }
        let Some(request) = self.capture_text_action(window, cx) else {
            return;
        };
        self.open_captured_text_actions(request, cx);
    }

    fn open_captured_text_actions(
        &mut self,
        request: Arc<TextActionRequest>,
        cx: &mut Context<Self>,
    ) {
        if self.text_actions.session.is_some()
            || self.kit_has_pending_input(cx)
            || self.tabs.document().is_none_or(|doc| {
                !request
                    .capture
                    .matches(self.active_tab_instance(), self.input_mount_epoch, doc)
            })
        {
            return;
        }
        self.stop_drag();
        self.text_actions.session = Some(Session {
            request: request.clone(),
            phase: Phase::Loading,
        });
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let worker = request.clone();
            let result = cx
                .background_spawn(async move {
                    RuntimeCliBridge::discover()?.list_text_actions(&worker.canceled)
                })
                .await;
            let _ = editor.update(cx, |editor, cx| {
                editor.finish_text_action_catalog(&request, result, cx);
            });
        })
        .detach();
    }

    fn finish_text_action_catalog(
        &mut self,
        request: &Arc<TextActionRequest>,
        result: io::Result<TextActionCatalog>,
        cx: &mut Context<Self>,
    ) {
        if !self.request_current(request, cx) {
            return;
        }
        match result {
            Ok(catalog) => {
                self.text_actions.session.as_mut().unwrap().phase = Phase::Choose(catalog)
            }
            Err(error) => {
                self.text_actions.cancel();
                self.status = format!("Text Actions unavailable: {error}");
            }
        }
        cx.notify();
    }

    fn run_text_action(
        &mut self,
        entry: TextActionEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_text_action_selection(window, cx);
        let Some(session) = self.text_actions.session.as_ref() else {
            return;
        };
        if !entry.available
            || !matches!(&session.phase, Phase::Choose(catalog) if catalog.enabled
            && catalog.actions.iter().any(|candidate| candidate == &entry))
        {
            return;
        }
        let request = session.request.clone();
        if !self.request_current(&request, cx) {
            self.text_actions.cancel();
            self.status = "Selection changed; reopen Text Actions".into();
            cx.notify();
            return;
        }
        self.text_actions.session.as_mut().unwrap().phase = Phase::Running(entry.name.clone());
        self.status = format!("Running {}…", entry.name);
        let action_id = entry.id;
        let window_handle = window.window_handle();
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let worker = request.clone();
            let expected = action_id.clone();
            let result = cx
                .background_spawn(async move {
                    RuntimeCliBridge::discover()?.run_text_action(
                        &expected,
                        worker.capture.selected(),
                        &worker.canceled,
                    )
                })
                .await;
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = editor.update(cx, |editor, cx| {
                    editor.finish_text_action(&request, &action_id, result, window, cx);
                });
            });
        })
        .detach();
    }

    fn finish_text_action(
        &mut self,
        request: &Arc<TextActionRequest>,
        expected_id: &str,
        result: io::Result<TextActionOutput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A queued native selection notification may not yet have reached
        // the document. Reconcile it before accepting any Agent result.
        self.sync_text_action_selection(window, cx);
        if !self.request_current(request, cx) {
            return;
        }
        self.text_actions.cancel();
        match result {
            Ok(output) if output.action_id == expected_id => {
                let changed = request.capture.replace(self.doc_mut(), &output.text);
                if changed.is_ok() {
                    self.status = "Text Action applied".into();
                    self.line_geometry.clear();
                    self.sync_kit_after_document_action(window, cx);
                }
                self.edit_result(changed, cx);
            }
            Ok(_) => {
                self.status = "Text Action rejected: mismatched result".into();
                cx.notify();
            }
            Err(error) => {
                self.status = format!("Text Action failed: {error}");
                cx.notify();
            }
        }
    }

    pub(super) fn render_text_actions(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(session) = self.text_actions.session.as_ref() else {
            return div().h(px(0.)).into_any_element();
        };
        if !self.request_current(&session.request, cx) {
            self.text_actions.cancel();
            self.status = "Text Actions canceled: selection or document changed".into();
            return div().h(px(0.)).into_any_element();
        }
        let locale = self.locale;
        let phase = &session.phase;
        let mut bar = div()
            .id("editor-text-actions")
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().child(match phase {
                        Phase::Loading => tr(locale, "Loading Text Actions..."),
                        Phase::Choose(catalog) if !catalog.enabled => {
                            tr(locale, "AI Assist is disabled")
                        }
                        Phase::Choose(catalog) if catalog.actions.is_empty() => {
                            tr(locale, "No enabled Text Actions")
                        }
                        Phase::Choose(_) => tr(locale, "Text Actions"),
                        Phase::Running(name) => tr(locale, "Running {name}...").replace("{name}", name),
                    }))
                    .child(
                        icon_button(
                            "text-actions-close",
                            UiIcon::Close,
                            tr(locale, "Close Text Actions"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.text_actions.cancel();
                            this.status = "Text Actions closed".into();
                            cx.notify();
                        })),
                    ),
            );
        if let Phase::Choose(catalog) = phase {
            let entries = catalog.actions.clone();
            bar = bar.child(
                div()
                    .id("text-actions-list")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(entries.into_iter().enumerate().map(|(index, entry)| {
                        let available = entry.available;
                        let name = entry.name.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .child(
                                div().text_xs().text_color(rgb(MUTED_TEXT)).child(
                                    entry
                                        .agent_label
                                        .clone()
                                        .unwrap_or_else(|| tr(locale, "Unsupported Agent")),
                                ),
                            )
                            .child(
                                native_components::compact_action(
                                    ("text-action-run", index),
                                    tr(locale, "Run"),
                                    available,
                                )
                                .tab_stop(false)
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.run_text_action(entry.clone(), window, cx);
                                    },
                                )),
                            )
                    })),
            );
        }
        bar.into_any_element()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_prepare_text_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(request) = self.capture_text_action(window, cx) else {
            return false;
        };
        self.text_actions.cancel();
        self.text_actions.session = Some(Session {
            request,
            phase: Phase::Running("fixture".into()),
        });
        cx.notify();
        true
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_text_action_pending(&self) -> bool {
        self.text_actions.session.is_some()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_finish_text_action(
        &mut self,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(request) = self
            .text_actions
            .session
            .as_ref()
            .map(|session| session.request.clone())
        {
            self.finish_text_action(
                &request,
                "fixture",
                Ok(TextActionOutput {
                    action_id: "fixture".into(),
                    text: replacement.to_owned(),
                    agent_label: "Codex".into(),
                }),
                window,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_action_capture_requires_nonempty_unchanged_selection_and_document() {
        let temp = tempfile::tempdir().unwrap();
        let mut doc = EditorDocument::scratch(temp.path()).unwrap();
        doc.replace(None, "abc 中文🦀").unwrap();
        assert!(Capture::new(1, 2, &doc).is_none());
        doc.apply_editor_selection(4..doc.content().len(), true)
            .unwrap();
        let capture = Capture::new(1, 2, &doc).unwrap();
        assert_eq!(capture.selected(), "中文🦀");
        assert!(capture.matches(Some(1), 2, &doc));
        assert!(!capture.matches(Some(2), 2, &doc));
        assert!(!capture.matches(Some(1), 3, &doc));
        doc.apply_editor_selection(4..doc.content().len(), false)
            .unwrap();
        assert!(!capture.matches(Some(1), 2, &doc));
    }

    #[test]
    fn text_action_replacement_is_one_undo_and_preserves_newline_policy() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("text.rs");
        let original = "  中文\r\nend\r\n";
        std::fs::write(&path, original).unwrap();
        let mut doc = EditorDocument::open(temp.path(), &path).unwrap();
        doc.apply_editor_selection(2..8, true).unwrap();
        let capture = Capture::new(1, 1, &doc).unwrap();
        capture.replace(&mut doc, "hello\nworld").unwrap();
        assert_eq!(doc.content(), "  hello\r\nworld\r\nend\r\n");
        assert_eq!(doc.history_depth(), (1, 0));
        assert!(doc.undo());
        assert_eq!(doc.content(), original);
        assert!(doc.selection_reversed());
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    }
}
