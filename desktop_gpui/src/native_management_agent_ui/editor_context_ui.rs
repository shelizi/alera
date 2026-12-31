//! The editor tab in front, above the composer and on the messages that took
//! it along. The text of a file leaves only with a message the user sends.
use super::*;
use crate::native_chat_file_spot_ui::ChatFileSpot;
use crate::native_chat_file_ui::ChatFileLink;
use alera_gpui_desktop::{
    editor_chat_context::{with_editor_context, EditorChatContext},
    workbench_panes::WorkbenchTabIdentity,
};
use std::path::PathBuf;

impl Workbench {
    /// The panel only repaints when what the editor shows has changed.
    pub(crate) fn push_editor_chat_context(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.management_panel.clone() else {
            return;
        };
        let context = self.editor_chat_context(cx);
        panel.update(cx, |panel, cx| panel.set_editor_context(context, cx));
    }

    /// None unless the focused pane shows a file of the open worktree.
    fn editor_chat_context(&self, cx: &gpui::App) -> Option<EditorChatContext> {
        let pane = self.mixed_panes.focused_pane();
        let Some(WorkbenchTabIdentity::Editor { instance, .. }) = self.mixed_panes.active_in(pane)
        else {
            return None;
        };
        let instance = *instance;
        if self.is_private_editor(instance, cx) {
            return None;
        }
        let owner = self.editor_for_pane(pane)?;
        let (shown, view) = owner.read(cx).chat_view(cx)?;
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
        context.set_view(&view);
        Some(context)
    }
}

impl NativeManagementPanel {
    pub(super) fn set_editor_context(&mut self, context: Option<EditorChatContext>, cx: &mut Context<Self>) {
        if self.editor_context != context {
            self.editor_context = context;
            cx.notify();
        }
    }

    fn attached_editor_context(&self) -> Option<&EditorChatContext> {
        let context = self.editor_context.as_ref()?;
        (self.editor_left_out.as_ref() != Some(&context.key())).then_some(context)
    }

    /// `words` with what the editor shows, which is then fixed in the message.
    pub(super) fn with_shown_editor(&mut self, words: &str, max_bytes: usize) -> String {
        let text = with_editor_context(words, self.attached_editor_context(), max_bytes);
        if text != words {
            self.editor_left_out = None;
        }
        text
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
        if context.secret_file {
            label = format!("{label} · {}", self.t("Selection not attached"));
        }
        label
    }

    /// Takes no room while there is nothing to say.
    pub(super) fn editor_context_bar(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let context = self.attached_editor_context()?;
        let key = context.key();
        let remove = icon_button(
            "management-editor-context-remove",
            UiIcon::Close,
            self.t("Leave Out This Time"),
            false,
        )
        .w(px(22.))
        .h(px(22.))
        .on_click(cx.listener(move |panel, _, _, cx| {
            panel.editor_left_out = Some(key.clone());
            cx.notify();
        }));
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .child(self.editor_context_card("management-editor-context", context, cx))
                .child(remove),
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
