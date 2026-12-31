//! The editor tab in front, above the composer and on the messages that took
//! it along. The text of a file leaves only with a message the user sends.
use super::*;
use crate::native_chat_file_spot_ui::ChatFileSpot;
use crate::native_chat_file_ui::ChatFileLink;
use alera_gpui_desktop::{
    editor_chat_context::{split_editor_context, with_editor_context, EditorChatContext},
    workbench_panes::WorkbenchTabIdentity,
};
use std::path::PathBuf;

/// What the panel knows about the editor in front.
#[derive(Default)]
pub(super) struct EditorBeside {
    context: Option<EditorChatContext>,
    /// The editor, its tab and its mount, to read it again when sending.
    live: Option<(gpui::WeakEntity<NativeEditor>, u64, u64)>,
    /// Tabs left out, or whose secret text is taken along, until the next
    /// message or until another tab is in front.
    left_out: Option<String>,
    secret_tab: Option<String>,
    dropped: bool,
    /// A request of the editor assistant to scroll to once it is loaded.
    wanted_edit: Option<String>,
    /// A hash of the unsaved text each conversation already has, per tab.
    sent: std::collections::HashMap<(String, String), u64>,
}

impl EditorBeside {
    fn front(&mut self, context: Option<EditorChatContext>) {
        let tab = context.as_ref().map(|one| one.tab_id.clone());
        if self.left_out != tab {
            self.left_out = None;
        }
        if self.secret_tab != tab {
            self.secret_tab = None;
        }
        self.context = context;
    }

    fn secret_allowed(&self) -> bool {
        let tab = self.context.as_ref().map(|one| &one.tab_id);
        tab.is_some() && self.secret_tab.as_ref() == tab
    }

    fn attached(&self) -> Option<&EditorChatContext> {
        let context = self.context.as_ref()?;
        (self.left_out.as_ref() != Some(&context.tab_id)).then_some(context)
    }

    /// Reads the editor again. Scrolling alone does not repaint, so lines and
    /// selection are taken at the moment they are used.
    fn refresh(&mut self, cx: &gpui::App) {
        let Some((editor, instance, epoch)) = self.live.clone() else {
            return;
        };
        let secret = self.secret_allowed();
        let Some(mut context) = self.context.take() else {
            return;
        };
        let Some(editor) = editor.upgrade() else {
            return;
        };
        let editor = editor.read(cx);
        match editor.chat_view(cx) {
            // Composing: the document is behind, so what was there stays.
            _ if editor.chat_input_pending(cx) => self.context = Some(context),
            Some((shown, mounted, view)) if shown == instance && mounted == epoch => {
                context.set_view(&view, secret);
                self.context = Some(context);
            }
            _ => {}
        }
    }
}

impl Workbench {
    /// The panel only repaints when what the editor shows has changed.
    pub(crate) fn push_editor_chat_context(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.management_panel.clone() else {
            return;
        };
        let secret = panel.read(cx).editor_beside.secret_tab.clone();
        let (context, live) = match self.editor_chat_context(secret.as_deref(), cx) {
            Front::Composing => return,
            Front::Nothing => (None, None),
            Front::File(context, live) => (Some(context), Some(live)),
        };
        panel.update(cx, |panel, cx| {
            panel.editor_beside.live = live;
            if panel.editor_beside.context != context {
                panel.editor_beside.front(context);
                cx.notify();
            }
        });
    }

    /// Nothing unless the focused pane shows a file of the open worktree.
    fn editor_chat_context(&self, secret: Option<&str>, cx: &gpui::App) -> Front {
        let pane = self.mixed_panes.focused_pane();
        let Some(WorkbenchTabIdentity::Editor { instance, .. }) = self.mixed_panes.active_in(pane)
        else {
            return Front::Nothing;
        };
        let instance = *instance;
        if self.is_private_editor(instance, cx) {
            return Front::Nothing;
        }
        let Some(owner) = self.editor_for_pane(pane) else {
            return Front::Nothing;
        };
        if owner.read(cx).chat_input_pending(cx) {
            return Front::Composing;
        }
        match self.editor_file_context(&owner, instance, secret, cx) {
            Some((context, epoch)) => Front::File(context, (owner.downgrade(), instance, epoch)),
            None => Front::Nothing,
        }
    }

    /// What `owner` shows of the tab `instance`, with the number that changes
    /// when the tab is mounted anew.
    pub(crate) fn editor_file_context(
        &self,
        owner: &gpui::Entity<NativeEditor>,
        instance: u64,
        secret: Option<&str>,
        cx: &gpui::App,
    ) -> Option<(EditorChatContext, u64)> {
        let (shown, epoch, view) = owner.read(cx).chat_view(cx)?;
        let root = self.model.root();
        let relative = view.path.strip_prefix(root).ok()?;
        if shown != instance {
            return None;
        }
        let catalog = self.runtime_catalog.as_ref()?;
        let workspace = catalog.workspaces.iter().find(|one| one.path == root)?;
        let project = catalog.projects.iter().find(|one| one.id == workspace.project_id);
        let mut context = EditorChatContext {
            tab_id: alera_core::mcp_editor::native_content_id(
                &self.mcp_ui_window_id,
                alera_core::mcp_editor::NativeContentKind::Editor,
                instance,
            )?,
            path: relative.to_string_lossy().replace('\\', "/"),
            absolute_path: view.path.to_string_lossy().into_owned(),
            project_id: workspace.project_id.clone(),
            project_name: project.map(|one| one.name.clone()).unwrap_or_default(),
            workspace_id: workspace.id.clone(),
            workspace_name: workspace.name.clone(),
            ..Default::default()
        };
        context.set_view(&view, secret == Some(context.tab_id.as_str()));
        Some((context, epoch))
    }
}

enum Front {
    File(EditorChatContext, (gpui::WeakEntity<NativeEditor>, u64, u64)),
    /// An input method is composing, so what was shown before stays.
    Composing,
    Nothing,
}

impl NativeManagementPanel {
    /// `words` with what the editor shows now, which is then fixed in the
    /// message and counts as sent to `conversation`.
    pub(super) fn with_shown_editor(
        &mut self,
        words: &str,
        conversation: Option<&str>,
        max_bytes: usize,
        cx: &mut Context<Self>,
    ) -> String {
        // A command such as `/compact` may make the Agent forget.
        if let Some(one) = conversation.filter(|_| words.starts_with('/')) {
            self.forget_sent_editor(one);
        }
        let beside = &mut self.editor_beside;
        beside.refresh(cx);
        let Some(mut context) = beside.attached().cloned() else {
            return words.to_owned();
        };
        let key = conversation.map(|one| (one.to_owned(), context.tab_id.clone()));
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            context.content.hash(&mut hasher);
            hasher.finish()
        };
        let known = key.as_ref().and_then(|key| beside.sent.get(key));
        if context.content_state == "full" && known == Some(&hash) {
            context.content.clear();
            context.content_state = "unchanged".into();
        }
        let text = with_editor_context(words, Some(&context), max_bytes);
        let went = split_editor_context(&text).1;
        if let Some(key) = key.filter(|_| went.as_ref().is_some_and(|one| one.content_state == "full")) {
            beside.sent.insert(key, hash);
        }
        beside.dropped = went.is_none() && !words.starts_with('/');
        beside.left_out = None;
        beside.secret_tab = None;
        beside.refresh(cx);
        cx.notify();
        text
    }

    pub(super) fn want_edit(&mut self, edit_id: Option<String>, cx: &mut Context<Self>) {
        self.editor_beside.wanted_edit = edit_id;
        cx.notify();
    }

    /// Runs after the rows are laid out.
    pub(super) fn reveal_wanted_edit(&mut self) {
        let Some(edit_id) = &self.editor_beside.wanted_edit else {
            return;
        };
        let tag = format!("alera-edit:{edit_id}");
        let asked = |message: &ManagementMessage| message.kind == "You" && message.text.contains(&tag);
        let Some(at) = self.messages.iter().rposition(asked) else {
            return;
        };
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        let Some(row) = local.chat.rows.iter().position(|row| row.covers(at)) else {
            return;
        };
        self.editor_beside.wanted_edit = None;
        self.follow = false;
        local.history_list.pause_following_tail();
        local.history_list.scroll_to(gpui::ListOffset { item_ix: row + 1, offset_in_item: px(0.) });
    }

    /// Under an answer that proposes a change for the editor.
    pub(super) fn review_change_button(
        &self,
        key: &str,
        message: &ManagementMessage,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        if !message.text.contains("alera-edit:") {
            return None;
        }
        let reply = alera_gpui_desktop::editor_assist::edit_reply(&message.text);
        let (edit_id, proposal) = (reply.edit_id?, reply.proposal?);
        cx.try_global::<crate::native_editor_assist::AssistHub>()?.target(&edit_id)?;
        Some(
            div()
                .id(gpui::SharedString::from(format!("{key}-review-change")))
                .self_start()
                .py_1()
                .text_xs()
                .text_color(rgb(MUTED))
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .child(self.t("Review Change"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let (edit_id, proposal) = (edit_id.clone(), proposal.clone());
                    cx.emit(BotChatEvent::ReviewEdit { edit_id, proposal });
                })),
        )
    }

    /// `conversation` may not have received what was sent to it.
    /// Also every generation and recipient under `conversation`.
    pub(super) fn forget_sent_editor(&mut self, conversation: &str) {
        let under = format!("{conversation}:");
        self.editor_beside
            .sent
            .retain(|(one, _), _| one != conversation && !one.starts_with(&under));
    }

    fn editor_context_label(&self, context: &EditorChatContext) -> String {
        let name = context.file_name();
        let mut label = match (context.selection_start_line, context.selection_end_line) {
            (Some(start), Some(end)) if start == end => self.tf(
                "{name}, line {start}",
                &[("name", name), ("start", &start.to_string())],
            ),
            (Some(start), Some(end)) => self.tf(
                "{name}, lines {start}-{end}",
                &[("name", name), ("start", &start.to_string()), ("end", &end.to_string())],
            ),
            _ => name.to_owned(),
        };
        if context.unsaved_changes {
            label = format!("{label} · {}", self.t("Unsaved"));
        }
        if context.selection_start_line.is_some() && context.selection.is_empty() {
            label = format!("{label} · {}", self.t("Selection not attached"));
        }
        label
    }

    /// Takes no room while there is nothing to say.
    pub(super) fn editor_context_bar(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let context = self.editor_beside.attached()?;
        let tab = context.tab_id.clone();
        let secret = (context.secret_file && !self.editor_beside.secret_allowed())
            .then(|| context.tab_id.clone());
        let remove = icon_button(
            "management-editor-context-remove",
            UiIcon::Close,
            self.t("Leave Out This Time"),
            false,
        )
        .w(px(22.))
        .h(px(22.))
        .on_click(cx.listener(move |panel, _, _, cx| {
            panel.editor_beside.left_out = Some(tab.clone());
            cx.notify();
        }));
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .child(self.editor_context_card("management-editor-context", context, cx))
                .children(secret.map(|tab| {
                    div()
                        .id("management-editor-context-secret")
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(TEXT)))
                        .child(self.t("Attach Anyway"))
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.editor_beside.secret_tab = Some(tab.clone());
                            panel.editor_beside.refresh(cx);
                            cx.notify();
                        }))
                }))
                .child(remove)
                .when(self.editor_beside.dropped, |bar| {
                    bar.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(self.t("The last message was too long to take this")),
                    )
                }),
        )
    }

    /// Opens the file at its lines again.
    pub(super) fn editor_context_card(
        &self,
        id: &str,
        context: &EditorChatContext,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let link = ChatFileLink {
            name: context.file_name().to_owned(),
            path: Some(PathBuf::from(&context.absolute_path)),
            picture: None,
            spot: Some(ChatFileSpot {
                line: context.selection_start_line.or(context.visible_start_line),
                place: format!("{} › {}", context.project_name, context.workspace_name),
            }),
        };
        div()
            .id(gpui::SharedString::from(id.to_owned()))
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .text_xs()
            .text_color(rgb(MUTED))
            .cursor_pointer()
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(div().min_w_0().truncate().child(self.editor_context_label(context)))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(BotChatEvent::OpenFile(link.clone()))))
    }
}
