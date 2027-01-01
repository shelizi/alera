//! The prompt box next to the cursor, and the change drawn in the code until it
//! is accepted or discarded. The document stays as it is before that.
use super::*;
use crate::quick_open_ui::QuickOpenInput;
use alera_gpui_desktop::editor_assist_hunks::EditProposal;
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui::{point, Bounds, Pixels};
use gpui_kit::component::input::RangeDecorationCollection;
use std::rc::Rc;

#[path = "native_editor_assist_geometry.rs"]
mod geometry;
#[path = "native_editor_assist_header.rs"]
mod header;
#[path = "native_editor_assist_panel.rs"]
mod panel;
#[path = "native_editor_assist_review.rs"]
mod review;

#[derive(Clone)]
struct Shown {
    edit_id: String,
    /// What there is to copy of it.
    proposal: Arc<str>,
    /// `None` when the proposal does not fit the file.
    review: Option<Arc<EditReview>>,
    current: usize,
    /// Changes with every change of the above.
    step: u64,
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        self.step == other.step && self.edit_id == other.edit_id
    }
}

/// A reason of its own, since the file is open and only its tab is another.
const REOPENED: &str =
    "The file was opened again, so this change cannot be applied directly. You can copy it.";

/// Where the shown changes go now, or why they cannot be applied.
struct Placed {
    /// The line of each change that waits, when it has one.
    lines: Vec<Option<usize>>,
    refused: Option<&'static str>,
}

/// Some change has no certain place. The others can still be accepted.
const CHANGED: &str = "The file changed where this belongs, so it was not applied.";

const NO_FIT: &str = "The answer does not fit this file, so nothing was changed.";

pub(crate) struct AssistBox {
    view: gpui::WeakEntity<Workbench>,
    editor: gpui::WeakEntity<NativeEditor>,
    session: gpui::Entity<AssistSession>,
    instance: u64,
    tab_id: String,
    locale: UiLocale,
    input: gpui::Entity<QuickOpenInput>,
    shown: Option<Shown>,
    step: u64,
    _keys: gpui::Subscription,
    seen_reply: u64,
    /// The model for the next request only.
    model: Option<String>,
    models_open: bool,
    recall: usize,
    left_out: bool,
    secret: bool,
    /// The UTF-16 range that the box stays next to.
    anchor: (usize, usize),
    layout: Option<(geometry::LayoutKey, Rc<geometry::Layout>)>,
    marks: Option<(gpui::EntityId, RangeDecorationCollection)>,
    watch: Option<gpui::Subscription>,
}

impl AssistBox {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        view: gpui::WeakEntity<Workbench>,
        editor: gpui::Entity<NativeEditor>,
        session: gpui::Entity<AssistSession>,
        instance: u64,
        tab_id: String,
        locale: UiLocale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = management_tr(locale, "Ask about this file or describe a change");
        let input = cx.new(|cx| {
            let mut input = QuickOpenInput::management_composer(cx);
            input.set_placeholder(hint, cx);
            input
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        cx.observe(&session, |this, _, cx| {
            this.take_reply(cx);
            cx.notify();
        })
        .detach();
        cx.observe_in(&editor, window, |_, _, _, cx| cx.notify())
            .detach();
        if let Some(words) = cx.default_global::<AssistHub>().drafts.remove(&tab_id) {
            input.update(cx, |input, cx| input.set_query(&words, cx));
        }
        let this = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let _ = this.update(cx, |this, cx| this.intercept(&event.keystroke, window, cx));
        });
        Self {
            view,
            editor: editor.downgrade(),
            session,
            instance,
            tab_id,
            locale,
            input,
            shown: None,
            step: 0,
            _keys: keys,
            seen_reply: 0,
            model: None,
            models_open: false,
            recall: 0,
            left_out: false,
            secret: false,
            anchor: (0, 0),
            layout: None,
            marks: None,
            watch: None,
        }
    }

    pub(super) fn instance(&self) -> u64 {
        self.instance
    }

    /// Ctrl+I again, or a change opened from the chat.
    pub(super) fn reopen(
        &mut self,
        shown: Option<(String, EditProposal)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.editor.upgrade() {
            self.anchor = editor.read(cx).assist_selection();
        }
        match shown {
            Some((edit_id, proposal)) => {
                // Not replaced by the reply that came last.
                self.seen_reply = self
                    .session
                    .read(cx)
                    .queue
                    .reply(&self.tab_id)
                    .map_or(0, |reply| reply.1);
                if let Some(target) = cx.default_global::<AssistHub>().target(&edit_id) {
                    self.anchor = (target.start, target.end);
                }
                self.shown = self.shown_change(edit_id, proposal, cx);
            }
            // A box that was closed while the answer came shows its change now.
            None => self.take_reply(cx),
        }
        self.input
            .update(cx, |input, cx| input.focus_native_form(window, cx));
        cx.notify();
    }

    fn take_reply(&mut self, cx: &mut Context<Self>) {
        // Only the reply to this tab: another tab of the worktree never shows it.
        let session = self.session.read(cx);
        let Some((_, number)) = session.queue.reply(&self.tab_id) else {
            return;
        };
        if number == self.seen_reply {
            return;
        }
        let proposed = session.proposals.get(&self.tab_id).cloned();
        self.seen_reply = number;
        let Some((edit_id, proposal)) = proposed else {
            return;
        };
        let hub = cx.default_global::<AssistHub>();
        let target = hub
            .target(&edit_id)
            .filter(|_| !hub.handled.contains(&edit_id));
        let Some(target) = target.filter(|target| target.tab_id == self.tab_id) else {
            return;
        };
        self.anchor = (target.start, target.end);
        self.shown = self.shown_change(edit_id, proposal, cx);
    }

    /// A change belongs to one file of one tab and is shown nowhere else.
    fn placed(&self, editor: &NativeEditor, cx: &gpui::App) -> Placed {
        let refuse = |refused| Placed {
            lines: Vec::new(),
            refused: Some(refused),
        };
        let target = self.shown.as_ref().and_then(|shown| {
            cx.try_global::<AssistHub>()
                .and_then(|hub| hub.target(&shown.edit_id))
        });
        let here = target.filter(|target| {
            editor
                .assist_tab()
                .is_some_and(|(front, path)| front == self.instance && path == target.path)
        });
        let Some(target) = here else {
            return refuse("Open the file this change belongs to.");
        };
        if target.tab_id != self.tab_id {
            return refuse(REOPENED);
        }
        let Some(shown) = &self.shown else {
            return refuse(NO_FIT);
        };
        let Some(review) = &shown.review else {
            return refuse(NO_FIT);
        };
        if !editor.assist_can_change() {
            return refuse("This file is too large to apply a change to.");
        }
        let text = editor.assist_text();
        let lines = review.places(text);
        let refused = lines.contains(&None).then_some(CHANGED);
        Placed { lines, refused }
    }

    fn clear_marks(&mut self, cx: &mut Context<Self>) {
        if let Some((_, marks)) = &self.marks {
            marks.clear(cx);
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.clone();
        // An input method that still composes keeps its Enter.
        if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
            return;
        }
        let draft = input.read(cx).query().to_owned();
        let words = draft.trim().to_owned();
        if words.is_empty() {
            return;
        }
        let (Some(view), Some(editor)) = (self.view.upgrade(), self.editor.upgrade()) else {
            return;
        };
        if editor.read(cx).chat_input_pending(cx) {
            return;
        }
        // What the editor shows is fixed now, also for a request that waits.
        let secret = self.secret.then(|| self.tab_id.clone());
        let (instance, left_out) = (self.instance, self.left_out);
        let captured = (!left_out)
            .then(|| {
                view.update(cx, |view, cx| {
                    view.editor_assist_capture(&editor, instance, secret.as_deref(), cx)
                })
            })
            .flatten();
        let (context, edit_id) = captured.map_or((None, None), |(context, edit_id)| {
            (Some(context), Some(edit_id))
        });
        // Without the context of the file there is nothing to change.
        let file = edit_id.as_deref().and_then(|id| {
            let target = cx.default_global::<AssistHub>().target(id)?;
            Some(target.text.to_string())
        });
        self.discard(cx);
        let draft_input = input.downgrade();
        let request = AssistRequest {
            tab_id: self.tab_id.clone(),
            instance,
            words,
            context,
            edit_id,
            file,
            model: self.model.take(),
            restore_draft: Box::new(move |cx| {
                let _ = draft_input.update(cx, |input, cx| {
                    if input.query().is_empty() {
                        input.set_query(&draft, cx);
                    }
                });
            }),
        };
        (self.recall, self.models_open, self.left_out, self.secret) = (0, false, false, false);
        self.session
            .update(cx, |session, cx| session.ask(request, cx));
        input.update(cx, |input, cx| input.set_query("", cx));
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_marks(cx);
        let words = self.input.read(cx).query().to_owned();
        let drafts = &mut cx.default_global::<AssistHub>().drafts;
        if words.is_empty() {
            drafts.remove(&self.tab_id);
        } else {
            drafts.insert(self.tab_id.clone(), words);
        }
        if let Some(editor) = self.editor.upgrade() {
            editor.update(cx, |editor, cx| {
                editor.set_assist_box(None, cx);
                editor.assist_focus(window, cx);
            });
        }
    }

    fn recall_request(&mut self, cx: &mut Context<Self>) -> bool {
        let empty = self.input.read(cx).query().is_empty();
        let asked = &self.session.read(cx).asked;
        if !(empty || self.recall > 0) || self.recall >= asked.len() {
            return false;
        }
        self.recall += 1;
        let words = asked[asked.len() - self.recall].clone();
        self.input
            .update(cx, |input, cx| input.set_query(&words, cx));
        true
    }
}
