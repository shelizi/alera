//! The prompt box next to the cursor, and the change drawn in the code until it
//! is accepted or discarded. The document stays as it is before that.
use super::*;
use crate::quick_open_ui::QuickOpenInput;
use alera_gpui_desktop::editor_assist::{edit_insertion, edit_place, edit_reply};
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui::{point, Bounds, Pixels};
use gpui_kit::component::input::RangeDecorationCollection;
use std::rc::Rc;

#[path = "native_editor_assist_geometry.rs"]
mod geometry;
#[path = "native_editor_assist_panel.rs"]
mod panel;

#[derive(Clone, PartialEq)]
struct Shown {
    edit_id: String,
    proposal: Arc<str>,
}

/// A reason of its own, since the file is open and only its tab is another.
const REOPENED: &str =
    "The file was opened again, so this change cannot be applied directly. You can copy it.";

/// Where a shown change goes now, or why it cannot be applied.
struct Placed {
    place: Option<(usize, usize)>,
    refused: Option<&'static str>,
}

pub(crate) struct AssistBox {
    view: gpui::WeakEntity<Workbench>,
    editor: gpui::WeakEntity<NativeEditor>,
    session: gpui::Entity<AssistSession>,
    instance: u64,
    tab_id: String,
    locale: UiLocale,
    input: gpui::Entity<QuickOpenInput>,
    shown: Option<Shown>,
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
        Self {
            view,
            editor: editor.downgrade(),
            session,
            instance,
            tab_id,
            locale,
            input,
            shown: None,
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
        shown: Option<(String, String)>,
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
                let proposal = proposal.into();
                self.shown = Some(Shown { edit_id, proposal });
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
        let Some((reply, number)) = self.session.read(cx).queue.reply(&self.tab_id) else {
            return;
        };
        if number == self.seen_reply {
            return;
        }
        let parsed = edit_reply(reply);
        self.seen_reply = number;
        let (Some(edit_id), Some(proposal)) = (parsed.edit_id, parsed.proposal) else {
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
        let proposal = proposal.into();
        self.shown = Some(Shown { edit_id, proposal });
    }

    /// A change belongs to one file of one tab and is shown nowhere else.
    fn placed(&self, editor: &NativeEditor, cx: &gpui::App) -> Placed {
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
            return Placed {
                place: None,
                refused: Some("Open the file this change belongs to."),
            };
        };
        if target.tab_id != self.tab_id {
            return Placed {
                place: None,
                refused: Some(REOPENED),
            };
        }
        let place = edit_place(&target.text, target.start, target.end, editor.assist_text());
        let refused = if !editor.assist_can_change() {
            Some("This file is too large to apply a change to.")
        } else if place.is_none() {
            Some("The file changed where this belongs, so it was not applied.")
        } else {
            None
        };
        Placed {
            place: place.filter(|_| refused.is_none()),
            refused,
        }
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
        self.discard(cx);
        let draft_input = input.downgrade();
        let request = AssistRequest {
            tab_id: self.tab_id.clone(),
            instance,
            words,
            context,
            edit_id,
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

    fn discard(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = self.shown.take() {
            cx.default_global::<AssistHub>()
                .handled
                .insert(shown.edit_id);
            self.clear_marks(cx);
            cx.notify();
        }
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(shown), Some(editor)) = (self.shown.clone(), self.editor.upgrade()) else {
            return;
        };
        let Some((start, end)) = self.placed(editor.read(cx), cx).place else {
            return;
        };
        let inserted = edit_insertion(editor.read(cx).assist_text(), start, end, &shown.proposal);
        self.clear_marks(cx);
        if editor.update(cx, |editor, cx| {
            editor.assist_apply(start, end, &inserted, window, cx)
        }) {
            cx.default_global::<AssistHub>()
                .handled
                .insert(shown.edit_id);
            self.shown = None;
            self.close(window, cx);
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_marks(cx);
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
