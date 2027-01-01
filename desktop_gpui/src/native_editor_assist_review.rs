//! The changes of the shown proposal: accepting and discarding them one by one
//! or together, going from one to the next, and their shortcuts.
use super::*;
use alera_gpui_desktop::editor_assist_hunks::{edit_splice, EditProposal};
use gpui::Keystroke;

#[derive(Clone, Copy)]
enum ReviewKey {
    AcceptAll,
    DiscardAll,
    Accept,
    Discard,
    Next,
    Previous,
}

fn review_key(key: &Keystroke) -> Option<ReviewKey> {
    let held = &key.modifiers;
    let (primary, other) = if cfg!(target_os = "macos") {
        (held.platform, held.control)
    } else {
        (held.control, held.platform)
    };
    if other {
        return None;
    }
    if held.alt && !primary && key.key == "f5" {
        return Some(if held.shift {
            ReviewKey::Previous
        } else {
            ReviewKey::Next
        });
    }
    if !primary || held.alt || held.shift {
        return None;
    }
    match key.key.as_str() {
        "enter" | "return" => Some(ReviewKey::AcceptAll),
        "backspace" => Some(ReviewKey::DiscardAll),
        "y" => Some(ReviewKey::Accept),
        "n" => Some(ReviewKey::Discard),
        _ => None,
    }
}

impl AssistBox {
    /// A change that was shown before keeps what still waits of it.
    pub(super) fn shown_change(
        &mut self,
        edit_id: String,
        proposal: EditProposal,
        cx: &mut Context<Self>,
    ) -> Option<Shown> {
        let hub = cx.default_global::<AssistHub>();
        let review = hub.reviews.get(&edit_id).cloned().or_else(|| {
            let target = hub.target(&edit_id)?;
            EditReview::of(&target.text, target.start, target.end, &proposal).map(Arc::new)
        });
        // An answer that changes nothing has nothing to review.
        if review
            .as_ref()
            .is_some_and(|review| review.hunks.is_empty())
        {
            hub.handled.insert(edit_id);
            return None;
        }
        self.step += 1;
        Some(Shown {
            edit_id,
            proposal: proposal.copy_text().into(),
            review,
            current: 0,
            step: self.step,
        })
    }

    /// How many changes wait.
    pub(super) fn waiting_changes(&self) -> usize {
        self.shown
            .as_ref()
            .and_then(|shown| shown.review.as_ref())
            .map_or(0, |review| review.hunks.len())
    }

    /// Before the editor and the prompt see the key.
    pub(super) fn intercept(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = review_key(keystroke) else {
            return;
        };
        if self.waiting_changes() == 0 {
            return;
        }
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let front = editor
            .read(cx)
            .assist_tab()
            .is_some_and(|(front, _)| front == self.instance);
        let input = self.input.read(cx);
        let in_input = input.focus_handle(cx).is_focused(window) && !input.composing();
        let in_editor = editor
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx);
        // Deleting a word stays with the prompt while it has words.
        let typing = in_input && !input.query().is_empty();
        if !front || !(in_input || in_editor) || (typing && matches!(key, ReviewKey::DiscardAll)) {
            return;
        }
        match key {
            ReviewKey::AcceptAll => self.accept_all(window, cx),
            ReviewKey::DiscardAll => self.discard(cx),
            ReviewKey::Accept => self.accept_current(window, cx),
            ReviewKey::Discard => self.discard_current(cx),
            ReviewKey::Next => self.go(1, cx),
            ReviewKey::Previous => self.go(-1, cx),
        }
        cx.stop_propagation();
    }

    /// Makes `text` the document in one step to undo.
    fn write(
        &mut self,
        editor: &gpui::Entity<NativeEditor>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (start, end, inserted) = edit_splice(editor.read(cx).assist_text(), text);
        self.clear_marks(cx);
        editor.update(cx, |editor, cx| {
            editor.assist_apply(start, end, &inserted, window, cx)
        })
    }

    fn can_apply(&self, cx: &gpui::App) -> bool {
        self.editor.upgrade().is_some_and(|editor| {
            let refused = self.placed(editor.read(cx), cx).refused;
            refused.is_none_or(|reason| reason == CHANGED)
        })
    }

    pub(super) fn accept_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(shown), Some(editor)) = (self.shown.clone(), self.editor.upgrade()) else {
            return;
        };
        let Some(review) = shown.review.filter(|_| self.can_apply(cx)) else {
            return;
        };
        let current = editor.read(cx).assist_text().to_owned();
        let Some((text, rest)) = review.accept(&current, shown.current) else {
            return;
        };
        if self.write(&editor, &text, window, cx) {
            self.keep(rest, cx);
            if self.shown.is_none() {
                self.close(window, cx);
            }
        }
    }

    /// All or nothing: one change without a place keeps the file as it is.
    pub(super) fn accept_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(shown), Some(editor)) = (self.shown.clone(), self.editor.upgrade()) else {
            return;
        };
        let Some(review) = shown.review.filter(|_| self.can_apply(cx)) else {
            return;
        };
        let Some(text) = review.accept_all(editor.read(cx).assist_text()) else {
            return;
        };
        if self.write(&editor, &text, window, cx) {
            cx.default_global::<AssistHub>()
                .handled
                .insert(shown.edit_id);
            self.shown = None;
            self.close(window, cx);
        }
    }

    pub(super) fn discard_current(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let Some(review) = &shown.review else {
            return;
        };
        let rest = review.discard(shown.current);
        self.keep(rest, cx);
    }

    /// What still waits. Nothing left is the end of the proposal.
    fn keep(&mut self, rest: EditReview, cx: &mut Context<Self>) {
        if rest.hunks.is_empty() {
            self.discard(cx);
            return;
        }
        self.step += 1;
        let Some(shown) = &mut self.shown else {
            return;
        };
        shown.current = shown.current.min(rest.hunks.len() - 1);
        let rest = Arc::new(rest);
        cx.default_global::<AssistHub>()
            .reviews
            .insert(shown.edit_id.clone(), rest.clone());
        shown.review = Some(rest);
        shown.step = self.step;
        cx.notify();
    }

    pub(super) fn discard(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = self.shown.take() {
            let hub = cx.default_global::<AssistHub>();
            hub.reviews.remove(&shown.edit_id);
            hub.handled.insert(shown.edit_id);
            self.clear_marks(cx);
            cx.notify();
        }
    }

    pub(super) fn go(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.waiting_changes() as isize;
        if count == 0 {
            return;
        }
        if let Some(shown) = &self.shown {
            let next = (shown.current as isize + by).rem_euclid(count) as usize;
            self.show_change(next, cx);
        }
    }

    /// Makes change `index` the current one and brings it into view.
    pub(super) fn show_change(&mut self, index: usize, cx: &mut Context<Self>) {
        self.step += 1;
        let Some(shown) = &mut self.shown else {
            return;
        };
        (shown.current, shown.step) = (index, self.step);
        let review = shown.review.clone();
        cx.notify();
        let (Some(review), Some(editor)) = (review, self.editor.upgrade()) else {
            return;
        };
        let here = editor.read(cx);
        let Some(line) = review.line_in(here.assist_text(), index) else {
            return;
        };
        let range = here.assist_line_ranges(line..line + 1).pop();
        if let (Some((_, range)), Some(state)) = (range, here.assist_kit()) {
            state.update(cx, |state, cx| {
                state.set_selected_range(range.start..range.start, cx)
            });
        }
    }
}
