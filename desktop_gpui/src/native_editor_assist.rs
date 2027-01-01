//! Ctrl+I: the prompt box next to the cursor and the requests of each worktree,
//! which all go into the worktree's editor assistant conversation.
use super::*;
use alera_gpui_desktop::editor_assist_hunks::EditReview;
use alera_gpui_desktop::editor_assist_run::AssistMemory;
use alera_gpui_desktop::editor_chat_context::EditorChatContext;
use alera_gpui_desktop::management_runtime_bridge::ManagementRelay;
use alera_gpui_desktop::native_i18n::{management_template, management_tr};
use editor_ui::AskEditorAi;
use gpui::Global;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "native_editor_assist_box.rs"]
mod box_view;
#[path = "native_editor_assist_session.rs"]
mod session;
pub(crate) use box_view::AssistBox;
use session::{AssistRequest, AssistSession};

/// Older changes can no longer be reviewed from the chat.
const KEPT_TARGETS: usize = 32;

/// The file and place a request was about.
#[derive(Clone)]
pub(crate) struct AssistTarget {
    pub(crate) tab_id: String,
    pub(crate) root: PathBuf,
    pub(crate) path: PathBuf,
    /// UTF-16 offsets into `text`, which is the whole file of that moment.
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

/// Kept beside the editors, so a request goes on while its box is closed.
#[derive(Default)]
pub(crate) struct AssistHub {
    sessions: HashMap<String, gpui::Entity<AssistSession>>,
    targets: VecDeque<(String, Arc<AssistTarget>)>,
    /// Changes that were discarded or applied, which a box does not show again.
    handled: HashSet<String>,
    /// Words that were not sent when a box was closed, per tab.
    drafts: HashMap<String, String>,
    /// What still waits of a change that was accepted or discarded in part.
    reviews: HashMap<String, Arc<EditReview>>,
}

impl Global for AssistHub {}

impl AssistHub {
    pub(crate) fn target(&self, edit_id: &str) -> Option<Arc<AssistTarget>> {
        let found = self.targets.iter().find(|(id, _)| id == edit_id);
        found.map(|(_, target)| target.clone())
    }
}

impl Workbench {
    /// Null without a Host, which the conversation needs.
    fn editor_assist_session(
        &mut self,
        workspace_id: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Entity<AssistSession>> {
        let title = management_template(
            self.settings_menu_locale,
            "Editor Assistant - {name}",
            &[("name", name)],
        );
        let bridge = self.runtime_bridge.clone()?;
        let existing = cx
            .default_global::<AssistHub>()
            .sessions
            .get(workspace_id)
            .cloned();
        if let Some(session) =
            existing.filter(|session| bridge.owns_management_relay(&session.read(cx).relay))
        {
            session.update(cx, |session, _| session.title = title);
            return Some(session);
        }
        let session = cx.new(|_| AssistSession {
            workspace_id: workspace_id.to_owned(),
            title,
            relay: bridge.management_relay(),
            bridge,
            memory: Arc::new(AssistMemory::app()),
            queue: Default::default(),
            running: None,
            live: Default::default(),
            answered: Default::default(),
            conversation: None,
            error: None,
            missing_model: None,
            models: Vec::new(),
            model: None,
            asked: Vec::new(),
            since: Instant::now(),
        });
        cx.default_global::<AssistHub>()
            .sessions
            .insert(workspace_id.to_owned(), session.clone());
        self.watch_editor_assist(session.downgrade(), cx);
        Some(session)
    }

    /// Closing the tab or leaving the worktree cancels its requests, whether a
    /// box is open or not.
    fn watch_editor_assist(
        &self,
        session: gpui::WeakEntity<AssistSession>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |view, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let alive = view.update(cx, |view, cx| {
                let Some(session) = session.upgrade() else {
                    return false;
                };
                let state = session.read(cx);
                if state.running.is_none() && state.queue.waiting().next().is_none() {
                    return true;
                }
                let here = view.runtime_catalog.as_ref().is_some_and(|catalog| {
                    catalog
                        .workspaces
                        .iter()
                        .any(|one| one.id == state.workspace_id && one.path == view.model.root())
                });
                let open = |instance: u64| {
                    view.editor_for_instance(instance, cx).is_some()
                        || view.detached_editor_window.as_ref().is_some_and(|window| {
                            window.editor.read(cx).contains_tab_instance(instance)
                        })
                };
                let gone: Vec<String> = state
                    .queue
                    .waiting()
                    .filter(|request| !here || !open(request.instance))
                    .map(|request| request.tab_id.clone())
                    .collect();
                let stop = state.running.as_ref().is_some_and(|running| {
                    !running.cancelled.load(Ordering::SeqCst) && (!here || !open(running.instance))
                });
                if stop || !gone.is_empty() {
                    session.update(cx, |session, cx| {
                        session
                            .queue
                            .retain(|request| !gone.contains(&request.tab_id));
                        if stop {
                            session.cancel_current(cx);
                        }
                        cx.notify();
                    });
                }
                true
            });
            if !alive.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    /// The shortcut and the context menu. Only while the file editor itself has
    /// the keyboard and no input method composes.
    pub(crate) fn ask_editor_ai(
        &mut self,
        _: &AskEditorAi,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = self.focused_pane_editor().is_some_and(|(editor, _)| {
            editor
                .read(cx)
                .focus_handle(cx)
                .contains_focused(window, cx)
        });
        if focused {
            self.open_focused_editor_assist(window, cx);
        }
    }

    fn focused_pane_editor(&self) -> Option<(gpui::Entity<NativeEditor>, u64)> {
        let pane = self.mixed_panes.focused_pane();
        let Some(WorkbenchTabIdentity::Editor { instance, .. }) = self.mixed_panes.active_in(pane)
        else {
            return None;
        };
        Some((self.editor_for_pane(pane)?, *instance))
    }

    /// Also the command palette, which has the keyboard while it is chosen.
    pub(crate) fn open_focused_editor_assist(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((editor, instance)) = self.focused_pane_editor() else {
            return;
        };
        if !editor.read(cx).chat_input_pending(cx) {
            self.open_editor_assist(editor, instance, None, window, cx);
        }
    }

    /// `shown` is a change to put in front of the user, opened from the chat.
    fn open_editor_assist(
        &mut self,
        editor: gpui::Entity<NativeEditor>,
        instance: u64,
        shown: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_private_editor(instance, cx)
            || editor
                .read(cx)
                .assist_tab()
                .is_none_or(|(front, _)| front != instance)
        {
            return;
        }
        if let Some(open) = editor
            .read(cx)
            .assist_box()
            .filter(|open| open.read(cx).instance() == instance)
            .cloned()
        {
            open.update(cx, |open, cx| open.reopen(shown, window, cx));
            return;
        }
        let root = self.model.root().to_path_buf();
        let workspace = self.runtime_catalog.as_ref().and_then(|catalog| {
            let found = catalog.workspaces.iter().find(|one| one.path == root)?;
            Some((found.id.clone(), found.name.clone()))
        });
        let tab_id = alera_core::mcp_editor::native_content_id(
            &self.mcp_ui_window_id,
            alera_core::mcp_editor::NativeContentKind::Editor,
            instance,
        );
        let session = workspace.and_then(|(id, name)| self.editor_assist_session(&id, &name, cx));
        let (Some(session), Some(tab_id)) = (session, tab_id) else {
            self.show_toast(
                alera_gpui_desktop::workbench_toast::ToastTone::Error,
                management_tr(
                    self.settings_menu_locale,
                    "Management Agent requires a running Runtime Host",
                ),
                cx,
            );
            return;
        };
        let view = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let shown_box = cx.new(|cx| {
            AssistBox::new(
                view,
                editor.clone(),
                session,
                instance,
                tab_id,
                locale,
                window,
                cx,
            )
        });
        shown_box.update(cx, |open, cx| open.reopen(shown, window, cx));
        editor.update(cx, |editor, cx| editor.set_assist_box(Some(shown_box), cx));
    }

    /// What the editor shows and where a change would go, fixed when a request
    /// is made.
    fn editor_assist_capture(
        &mut self,
        editor: &gpui::Entity<NativeEditor>,
        instance: u64,
        secret: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<(EditorChatContext, String)> {
        let context = self.editor_file_context(editor, instance, secret, cx)?.0;
        let root = self.model.root().to_path_buf();
        let here = editor.read(cx);
        let (_, path) = here.assist_tab()?;
        let (start, end) = here.assist_selection();
        let target = AssistTarget {
            tab_id: context.tab_id.clone(),
            root,
            path,
            start,
            end,
            text: here.assist_text().to_owned(),
        };
        let edit_id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
        let targets = &mut cx.default_global::<AssistHub>().targets;
        targets.push_back((edit_id.clone(), Arc::new(target)));
        while targets.len() > KEPT_TARGETS {
            targets.pop_front();
        }
        Some((context, edit_id))
    }

    /// From the chat: the file comes to the front and shows the change.
    pub(crate) fn review_editor_change(
        &mut self,
        edit_id: String,
        proposal: String,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = cx.default_global::<AssistHub>().target(&edit_id) else {
            return;
        };
        let Some(window) = self.main_window_handle() else {
            return;
        };
        let hub = cx.default_global::<AssistHub>();
        hub.handled.remove(&edit_id);
        hub.reviews.remove(&edit_id);
        cx.spawn(async move |view, cx| {
            let opened = window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| {
                    if view.model.root() != target.root {
                        view.switch_workspace_without_terminal(target.root.clone(), cx);
                    }
                    if view.model.root() != target.root {
                        return false;
                    }
                    view.uncover_workspace();
                    view.global_agent_maximized = false;
                    view.open_explorer_file_in_alera(&target.path, window, cx);
                    true
                })
                .unwrap_or(false)
            });
            if !opened.unwrap_or(false) {
                return;
            }
            // A worktree that was just switched to mounts its editors later.
            for _ in 0..20 {
                let done = window.update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| {
                        let Some(editor) = view.focused_editor() else {
                            return false;
                        };
                        let Some((instance, path)) = editor.read(cx).assist_tab() else {
                            return false;
                        };
                        if path != target.path {
                            return false;
                        }
                        let shown = Some((edit_id.clone(), proposal.clone()));
                        view.open_editor_assist(editor, instance, shown, window, cx);
                        true
                    })
                    .unwrap_or(true)
                });
                if done.unwrap_or(true) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
        })
        .detach();
    }
}
