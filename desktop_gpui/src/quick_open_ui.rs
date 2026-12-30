//! Shared form input backed by GPUI Kit's standard Input and Textarea.
//! Only the invisible Terminal IME sink keeps the bespoke native capture.
//! The adapter preserves Alera's existing query, focus and Host submit contracts.
use crate::native_ui_language::ui_locale;
use alera_gpui_desktop::editor::{byte_to_utf16, utf16_to_byte};
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use alera_gpui_desktop::terminal::TerminalTextCommitGate;
use gpui::{
    div, prelude::*, px, relative, App, Bounds, Context, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Point, Style, Subscription, UTF16Selection, Window,
};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use std::collections::VecDeque;
use std::ops::Range;
use std::time::Instant;
#[cfg(test)]
use unicode_segmentation::UnicodeSegmentation;

// A late Windows IME event must never enter *any* previously focused input.
// Terminal and Explorer share a native HWND; OS focus alone cannot distinguish them.
fn accepts_native_text_event(has_focus: bool) -> bool {
    has_focus
}

/// Enter accepts an actual Quick Open result only after IME candidate
/// composition has finished. During zhuyin/other IME preedit, Enter belongs
/// to the native candidate picker and must not navigate away from the query.
pub(super) fn quick_open_enter_accepts_match(key: &str, composing: bool, has_match: bool) -> bool {
    has_match
        && !composing
        && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
}

/// Only unmodified navigation keys belong to result lists. The Kit retains
/// text editing, clipboard, undo and modifier chords.
pub(super) fn search_navigation_key(key: &gpui::Keystroke) -> Option<&'static str> {
    if key.modifiers != gpui::Modifiers::none() {
        return None;
    }
    match key.key.as_str() {
        "up" => Some("up"),
        "down" => Some("down"),
        "enter" | "return" => Some("enter"),
        "escape" => Some("escape"),
        _ => None,
    }
}

/// Matches Classic's explicit open-in-other-pane chord on Enter/Return inside
/// Quick Open (`Ctrl+Alt+Enter` on Windows/Linux, `Cmd+Option+Enter` on macOS).
pub(super) fn quick_open_beside_key(key: &gpui::Keystroke) -> bool {
    (key.key.eq_ignore_ascii_case("enter") || key.key.eq_ignore_ascii_case("return"))
        && alera_gpui_desktop::workbench_panes::is_open_beside_chord(
            key.modifiers.control,
            key.modifiers.platform,
            key.modifiers.alt,
            key.modifiers.shift,
            cfg!(target_os = "macos"),
        )
}

/// Quick Open keyboard navigation targets the *current* result set.
/// IME candidate selection owns Up/Down while a composition is active, and
/// there is no synthetic selection when no files match the query.
pub(super) fn quick_open_move_selection(
    key: &str,
    composing: bool,
    selected: usize,
    count: usize,
) -> Option<usize> {
    if composing || count == 0 {
        return None;
    }
    match key.to_ascii_lowercase().as_str() {
        "up" => Some(selected.min(count - 1).saturating_sub(1)),
        "down" => Some(selected.saturating_add(1).min(count - 1)),
        _ => None,
    }
}

/// Windows IME owns Backspace while a candidate is being composed.
/// Otherwise remove one Unicode grapheme or the selected range. Never slice
/// through a stale/invalid UTF-8 selection from a previous focus owner.
#[cfg(test)]
fn query_backspace_range(
    text: &str,
    selection: Range<usize>,
    composing: bool,
) -> Option<Range<usize>> {
    if composing
        || selection.start > selection.end
        || selection.end > text.len()
        || !text.is_char_boundary(selection.start)
        || !text.is_char_boundary(selection.end)
    {
        return None;
    }
    if !selection.is_empty() {
        return Some(selection);
    }
    let left = text[..selection.start]
        .grapheme_indices(true)
        .last()
        .map(|(i, _)| i)
        .unwrap_or(0);
    Some(left..selection.start)
}

/// Only dismiss Quick Open after the active Native Editor owns the exact
/// requested disk file. A failed open must not silently close the dialog
/// while leaving some unrelated dirty buffer focused.
pub(super) fn quick_open_target_is_active(
    requested: &std::path::Path,
    active: Option<&std::path::Path>,
) -> bool {
    let Ok(target) = dunce::canonicalize(requested) else {
        return false;
    };
    active == Some(target.as_path())
}

/// Drop only the provisional marked text when an Explorer input loses focus.
/// Previously committed query content must survive a Terminal focus switch.
fn remove_marked_preedit(text: &mut String, marked: Option<Range<usize>>) -> Option<usize> {
    let range = marked?;
    if range.start > range.end
        || range.end > text.len()
        || !text.is_char_boundary(range.start)
        || !text.is_char_boundary(range.end)
    {
        return None;
    }
    text.replace_range(range.clone(), "");
    Some(range.start)
}

/// Git commit messages and Profile prompts preserve newlines; searches remain single-line.
fn normalize_input_text(raw: &str, multiline: bool) -> String {
    if multiline {
        raw.replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\0', "")
    } else {
        raw.replace(['\r', '\n', '\0'], " ")
    }
}

/// Windows often delivers plain ASCII only as KeyDown. IME composition and
/// Unicode commits stay on the input handler, so this returns nothing while
/// a candidate is open or IMM is in native conversion mode.
#[cfg(test)]
pub(super) fn plain_query_key_insert(
    key: &str,
    key_char: Option<&str>,
    control: bool,
    alt: bool,
    platform: bool,
    function: bool,
    composing: bool,
    native_ime: bool,
) -> Option<String> {
    if composing || native_ime || control || alt || platform || function {
        return None;
    }
    // Enter, Tab and Escape belong to the dialog or the multiline newline action.
    if matches!(
        key,
        "enter" | "return" | "tab" | "escape" | "backspace" | "delete"
    ) {
        return None;
    }
    if let Some(text) = key_char {
        // A non-ASCII character belongs to the IME commit, not this KeyDown.
        if text.is_empty() || !text.chars().all(|ch| ch.is_ascii_graphic() || ch == ' ') {
            return None;
        }
        return Some(text.to_owned());
    }
    (key.len() == 1 && key.chars().all(|ch| ch.is_ascii_graphic())).then(|| key.to_owned())
}

enum NativeFormInput {
    Single(Entity<InputState>),
    Multiline(Entity<TextareaState>),
}

impl NativeFormInput {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Single(state) => state.read(cx).focus_handle(cx),
            Self::Multiline(state) => state.read(cx).focus_handle(cx),
        }
    }
}

/// Register only committed edits with the existing form/query observers.
/// Provisional IME text stays in the standard widget until it is committed.
macro_rules! watch_native_form {
    ($owner:expr, $state:expr, $window:expr, $cx:expr) => {{
        $owner.native_subscriptions.push($cx.observe_in(
            &$state,
            $window,
            |this, state, window, cx| {
                if this.native_value_dirty {
                    return;
                }
                let composing = state.update(cx, |state, cx| {
                    EntityInputHandler::marked_text_range(state, window, cx).is_some()
                });
                if this.native_composing != composing {
                    if composing {
                        this.native_composing = true;
                        cx.notify();
                    } else {
                        // Some platforms complete a candidate through unmark
                        // without a separate Change event. The marker, not
                        // our cached flag, defines whether the value is final.
                        let value = state.read(cx).value().to_string();
                        this.publish_committed_native_value(value, cx);
                    }
                }
            },
        ));
        $owner.native_subscriptions.push($cx.subscribe_in(
            &$state,
            $window,
            |this, state, event: &InputEvent, window, cx| {
                if this.native_value_dirty {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        let value = state.read(cx).value().to_string();
                        let composing = state.update(cx, |state, cx| {
                            EntityInputHandler::marked_text_range(state, window, cx).is_some()
                        });
                        if composing {
                            if !this.native_composing {
                                this.native_composing = true;
                                cx.notify();
                            }
                        } else {
                            this.publish_committed_native_value(value, cx);
                        }
                    }
                    InputEvent::Blur => {
                        let composing = state.update(cx, |state, cx| {
                            EntityInputHandler::marked_text_range(state, window, cx).is_some()
                        });
                        // GPUI focus changes share one HWND on Windows. Do not
                        // leak preedit into the next form or the Terminal PTY.
                        if composing {
                            let _ = crate::win_ime::cancel_focused_composition();
                            // Invalidate any queued Change from the canceled
                            // composition before restoring our committed value.
                            this.native_composing = false;
                            this.native_value_dirty = true;
                            let previous = this.text.clone();
                            state.update(cx, |state, cx| state.set_value(previous, window, cx));
                            cx.notify();
                        } else {
                            // Do not undo a valid candidate that was already
                            // unmarked immediately before the focus transfer.
                            let value = state.read(cx).value().to_string();
                            this.publish_committed_native_value(value, cx);
                        }
                    }
                    _ => {}
                }
            },
        ));
    }};
}

pub struct QuickOpenInput {
    focus: FocusHandle,
    text: String,
    placeholder: String,
    terminal_mode: bool,
    multiline_mode: bool,
    composer_mode: bool,
    /// Grows with its text and leaves the frame to its owner.
    frameless: bool,
    max_input_bytes: usize,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
    terminal_committed: VecDeque<String>,
    terminal_commit_gate: TerminalTextCommitGate,
    native_form: Option<NativeFormInput>,
    /// The form belongs to one window. Another one gets its own, with the text.
    native_window: Option<gpui::WindowId>,
    native_subscriptions: Vec<Subscription>,
    native_value_dirty: bool,
    native_placeholder_dirty: bool,
    /// Language the native form was given its hint in.
    hint_locale: UiLocale,
    /// Typing replaces the initial value, like in Classic's rename dialogs.
    select_initial: bool,
    native_composing: bool,
}

impl QuickOpenInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_placeholder("Type to filter files…", cx)
    }

    pub fn with_placeholder(placeholder: impl Into<String>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            placeholder: placeholder.into(),
            terminal_mode: false,
            multiline_mode: false,
            composer_mode: false,
            frameless: false,
            max_input_bytes: 512,
            selection: 0..0,
            marked: None,
            terminal_committed: VecDeque::new(),
            terminal_commit_gate: TerminalTextCommitGate::default(),
            native_form: None,
            native_window: None,
            native_subscriptions: Vec::new(),
            native_value_dirty: false,
            native_placeholder_dirty: false,
            hint_locale: UiLocale::default(),
            select_initial: false,
            native_composing: false,
        }
    }

    pub fn terminal(cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_placeholder("Command for selected Host session…", cx);
        input.terminal_mode = true;
        input.max_input_bytes = 4096;
        input
    }

    /// Editable single-line Host Profile command; unlike file search it
    /// supports the validated 4 KiB Host command limit.
    pub fn profile_command(cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_placeholder("Host Command (4 KiB max)…", cx);
        input.max_input_bytes = 4096;
        input
    }

    /// Classic Source Control edits multiline commit messages directly.
    /// The Git service rejects messages over 64 KiB, so cap at entry.
    pub fn git_commit_message(cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_placeholder("Message", cx);
        input.multiline_mode = true;
        input.max_input_bytes = alera_gpui_desktop::git_actions::MAX_COMMIT_MESSAGE_BYTES;
        input
    }

    /// Host-owned Custom Prompt requires real newlines, not Quick Open query
    /// filtering. This mode is opt-in and does not alter search or Terminal.
    pub fn text_action_prompt(cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_placeholder("Instruction (up to 16 KiB)", cx);
        input.multiline_mode = true;
        input.max_input_bytes = 16 * 1024;
        input
    }

    /// Automation prompt and advanced policy documents preserve multiline text.
    pub fn automation_input(
        placeholder: impl Into<String>,
        multiline: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut input = Self::with_placeholder(placeholder, cx);
        input.multiline_mode = multiline;
        input.max_input_bytes = if multiline { 128 * 1024 } else { 4096 };
        input
    }

    pub fn profile_multiline(cx: &mut Context<Self>) -> Self {
        let mut input =
            Self::with_placeholder("Custom Prompt (up to 8 KiB, Enter for newline)…", cx);
        input.multiline_mode = true;
        input.max_input_bytes = 8192;
        input
    }

    pub fn pull_request_comment(placeholder: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_placeholder(placeholder, cx);
        input.multiline_mode = true;
        input.max_input_bytes = 8192;
        input
    }

    /// Composer Enter is an explicit parent submit action. Shift+Enter
    /// edits the local draft and never uses the raw terminal IME sink.
    pub fn terminal_composer(placeholder: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_placeholder(placeholder, cx);
        input.multiline_mode = true;
        input.composer_mode = true;
        input.max_input_bytes = 4096;
        input.frameless = true;
        input
    }

    pub fn management_composer(cx: &mut Context<Self>) -> Self {
        let mut input = Self::terminal_composer("Ask Management Agent...", cx);
        input.max_input_bytes = 64 * 1024;
        input
    }

    pub fn query(&self) -> &str {
        &self.text
    }

    /// Change a localized hint without changing the user's search query.
    pub fn set_placeholder(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        let value = value.into();
        if self.placeholder != value {
            self.placeholder = value;
            self.native_placeholder_dirty = true;
            cx.notify();
        }
    }

    pub fn composing(&self) -> bool {
        self.marked.is_some() || self.native_composing
    }

    /// Publish only text whose native marked range has ended. Invalid
    /// commits are restored by the next render, and no action may use them
    /// while the native widget and the committed adapter value disagree.
    /// Inserts text at the real caret of a multiline form, keeps the draft and
    /// moves the keyboard here. `text` sees the draft around the caret.
    pub(super) fn insert_at_caret(
        &mut self,
        text: impl FnOnce(&str, &str) -> Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.ensure_native_form(window, cx);
        if self.native_composing || self.native_value_dirty {
            return false;
        }
        let Some(NativeFormInput::Multiline(state)) = &self.native_form else {
            return false;
        };
        let state = state.clone();
        let value = state.read(cx).value().to_string();
        let mut range = state.read(cx).selected_range();
        // A form that nobody clicked yet reports its start, not a caret.
        if range == (0..0) && !self.focus_handle(cx).is_focused(window) {
            range = value.len()..value.len();
        }
        let (Some(before), Some(after)) = (value.get(..range.start), value.get(range.end..)) else {
            return false;
        };
        let Some(text) = text(before, after) else {
            return false;
        };
        if before.len() + text.len() + after.len() > self.max_input_bytes {
            return false;
        }
        let range = byte_to_utf16(&value, range.start)..byte_to_utf16(&value, range.end);
        state.update(cx, |state, cx| {
            EntityInputHandler::replace_text_in_range(state, Some(range), &text, window, cx);
        });
        let value = state.read(cx).value().to_string();
        self.publish_committed_native_value(value, cx);
        window.focus(&self.focus_handle(cx), cx);
        true
    }

    /// The caret of a multiline form with nothing selected, as a byte offset.
    pub(super) fn caret(&self, cx: &App) -> Option<usize> {
        let Some(NativeFormInput::Multiline(state)) = &self.native_form else {
            return None;
        };
        let state = state.read(cx);
        let range = state.selected_range();
        (!self.composing()
            && !self.native_value_dirty
            && range.is_empty()
            && self.text.is_char_boundary(range.start)
            && state.value().as_ref() == self.text.as_str())
        .then_some(range.start)
    }

    /// Replaces the `length` bytes before the caret.
    pub(super) fn replace_before_caret(
        &mut self,
        length: usize,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(caret) = self.caret(cx) else {
            return false;
        };
        let Some(start) = caret
            .checked_sub(length)
            .filter(|at| self.text.is_char_boundary(*at))
        else {
            return false;
        };
        if self.text.len() - length + text.len() > self.max_input_bytes {
            return false;
        }
        let Some(NativeFormInput::Multiline(state)) = &self.native_form else {
            return false;
        };
        let state = state.clone();
        let range = byte_to_utf16(&self.text, start)..byte_to_utf16(&self.text, caret);
        state.update(cx, |state, cx| {
            EntityInputHandler::replace_text_in_range(state, Some(range), text, window, cx);
        });
        let value = state.read(cx).value().to_string();
        self.publish_committed_native_value(value, cx);
        window.focus(&self.focus_handle(cx), cx);
        true
    }

    fn publish_committed_native_value(&mut self, value: String, cx: &mut Context<Self>) {
        let was_composing = std::mem::take(&mut self.native_composing);
        if value.len() > self.max_input_bytes
            || value.contains('\0')
            || (!self.multiline_mode && value.contains(['\r', '\n']))
        {
            self.native_value_dirty = true;
            cx.notify();
        } else if self.text != value {
            self.text = value;
            cx.notify();
        } else if was_composing {
            cx.notify();
        }
    }

    /// Verify the authoritative standard widget before a form action. The
    /// cached composing flag may lag an OS unmark_text callback. Reconcile
    /// a completed edit, but reject this action if it saw a different value:
    /// a result list or confirmation ticket must first be rebuilt for it.
    pub(super) fn form_action_ready(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.terminal_mode || self.marked.is_some() {
            return false;
        }
        // A field that was never on screen has no widget to disagree with.
        // Waiting for one would block the form's visible fields forever.
        if self.native_form.is_some() && self.native_value_dirty {
            return false;
        }
        let (composing, value) = match self.native_form.as_ref() {
            Some(NativeFormInput::Single(state)) => (
                state.update(cx, |state, cx| {
                    EntityInputHandler::marked_text_range(state, window, cx).is_some()
                }),
                state.read(cx).value(),
            ),
            Some(NativeFormInput::Multiline(state)) => (
                state.update(cx, |state, cx| {
                    EntityInputHandler::marked_text_range(state, window, cx).is_some()
                }),
                state.read(cx).value(),
            ),
            None => return !self.native_composing,
        };
        if composing {
            if !self.native_composing {
                self.native_composing = true;
                cx.notify();
            }
            return false;
        }
        let matches_committed = value.as_ref() == self.text.as_str();
        if !matches_committed || self.native_composing {
            self.publish_committed_native_value(value.to_string(), cx);
        }
        matches_committed && !self.native_value_dirty
    }

    /// Expose the actual Kit input only in the isolated interaction fixture.
    #[cfg(feature = "kit-interaction-smoke")]
    #[allow(dead_code)]
    pub(super) fn smoke_single_state(&self) -> Option<Entity<InputState>> {
        match self.native_form.as_ref() {
            Some(NativeFormInput::Single(state)) => Some(state.clone()),
            _ => None,
        }
    }

    /// Result navigation runs before the Kit keymap, only for the actual
    /// focused single-line search widget.
    pub(super) fn navigation_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        matches!(self.native_form.as_ref(), Some(NativeFormInput::Single(_)))
            && self.focus_handle(cx).is_focused(window)
            && self.form_action_ready(window, cx)
    }

    /// In Terminal mode the input handler is a nonvisible IME sink; only
    /// completed text leaves it. Provisional phonetic/marked text never
    /// enters the Host PTY.
    pub fn take_terminal_committed(&mut self) -> Vec<String> {
        self.terminal_committed.drain(..).collect()
    }

    /// Called only after an ordinary printable ASCII KeyDown was actually
    /// forwarded to the Host input queue. It prevents a duplicate Windows
    /// TextInput event for that one key from being echoed twice.
    pub fn note_terminal_ascii_key(&mut self, text: &str) {
        if self.terminal_mode {
            self.terminal_commit_gate
                .note_raw_ascii_key(text, Instant::now());
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.text.clear();
        self.selection = 0..0;
        self.marked = None;
        self.terminal_committed.clear();
        // A new tab/workspace must never consume a stale KeyDown/TextInput
        // duplicate marker from the previous Host session.
        self.terminal_commit_gate = TerminalTextCommitGate::default();
        self.native_composing = false;
        self.native_value_dirty = true;
        cx.notify();
    }

    /// Cancel an uncommitted Windows IME preedit without erasing the user's
    /// previously committed Explorer search query.
    pub fn discard_marked_preedit(&mut self, cx: &mut Context<Self>) {
        if self.native_composing {
            self.native_composing = false;
            self.native_value_dirty = true;
            cx.notify();
        }
        let marked = self.marked.take();
        if let Some(cursor) = remove_marked_preedit(&mut self.text, marked) {
            self.selection = cursor..cursor;
            cx.notify();
        }
    }

    /// Offer a value to edit in a field that is not on screen yet. It starts
    /// out selected, so typing a new name needs no deleting first.
    pub fn set_initial_selected(&mut self, value: &str, cx: &mut Context<Self>) -> bool {
        self.select_initial = true;
        self.set_query(value, cx)
    }

    /// Select a known local branch from the Git Graph without synthesizing
    /// keyboard/IME events. A user edit still follows the ordinary handler.
    pub fn set_query(&mut self, value: &str, cx: &mut Context<Self>) -> bool {
        if value.len() > self.max_input_bytes
            || value.contains('\0')
            || (!self.multiline_mode && value.contains(['\r', '\n']))
        {
            return false;
        }
        self.text = if self.multiline_mode {
            value.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            value.to_owned()
        };
        self.selection = self.text.len()..self.text.len();
        self.marked = None;
        self.native_composing = false;
        self.native_value_dirty = true;
        cx.notify();
        true
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let end = self.text.len();
        self.selection = 0..end;
        self.marked = None;
        self.native_composing = false;
        if let Some(form) = self.native_form.as_ref() {
            let range = 0..byte_to_utf16(&self.text, end);
            match form {
                NativeFormInput::Single(state) => {
                    state.update(cx, |state, cx| state.set_selected_range(range, cx));
                }
                NativeFormInput::Multiline(state) => {
                    state.update(cx, |state, cx| state.set_selected_range(range, cx));
                }
            }
        }
        cx.notify();
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        raw: &str,
        mark: bool,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| {
                utf16_to_byte(&self.text, range.start)..utf16_to_byte(&self.text, range.end)
            })
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return;
        }
        let text = normalize_input_text(raw, self.multiline_mode);
        let max_length = self.max_input_bytes;
        if self.text.len() - (range.end - range.start) + text.len() > max_length {
            return;
        }
        let was_marked = self.marked.is_some();
        self.text.replace_range(range.clone(), &text);
        let end = range.start + text.len();
        self.selection = end..end;
        self.marked = mark.then_some(range.start..end).filter(|r| !r.is_empty());
        if self.terminal_mode && !mark && !self.text.is_empty() {
            let committed = std::mem::take(&mut self.text);
            // KeyDown and TextInput are both valid input sources. Only drop
            // ASCII that the same focused input already sent via KeyDown;
            // pasted / Unicode-injected ASCII with no KeyDown must survive.
            if self
                .terminal_commit_gate
                .should_forward(&committed, was_marked, Instant::now())
            {
                self.terminal_committed.push_back(committed);
            }
            self.selection = 0..0;
            self.marked = None;
        }
        cx.notify();
    }

    fn ensure_native_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = Some(window.window_handle().window_id());
        if self.native_window != here {
            self.native_window = here;
            self.native_form = None;
            self.native_subscriptions.clear();
            self.native_composing = false;
        }
        if self.native_form.is_none() {
            let initial = self.text.clone();
            self.hint_locale = ui_locale(cx);
            let placeholder = tr(self.hint_locale, &self.placeholder);
            let limit = self.max_input_bytes;
            let submit_on_enter = self.composer_mode;
            let frameless = self.frameless;
            let form = if self.multiline_mode {
                let state = cx.new(|cx| {
                    let state = TextareaState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(initial)
                        .submit_on_enter(submit_on_enter);
                    if frameless {
                        state.auto_grow(2, 9)
                    } else {
                        state.rows(4)
                    }
                });
                if frameless {
                    // A message that was begun is continued at its end.
                    let end = self.text.len();
                    state.update(cx, |state, cx| state.set_selected_range(end..end, cx));
                }
                watch_native_form!(self, state, window, cx);
                NativeFormInput::Multiline(state)
            } else {
                let state = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(initial)
                        .validate(move |value, _| value.len() <= limit && !value.contains('\0'))
                });
                // The Kit leaves the caret before a default value.
                let end = self.text.len();
                let start = if self.select_initial { 0 } else { end };
                state.update(cx, |state, cx| state.set_selected_range(start..end, cx));
                watch_native_form!(self, state, window, cx);
                NativeFormInput::Single(state)
            };
            self.native_value_dirty = false;
            self.native_placeholder_dirty = false;
            self.native_form = Some(form);
            // Some dialogs request focus before the input has ever been
            // mounted. Keep that stable proxy only for the initial handoff;
            // thereafter the standard widget owns the real caret and focus.
            self.focus = self.focus.clone().tab_stop(false);
            let proxy = self.focus.clone();
            self.native_subscriptions
                .push(cx.on_focus(&proxy, window, |this, window, cx| {
                    if this.focus.is_focused(window) {
                        if let Some(form) = &this.native_form {
                            window.focus(&form.focus_handle(cx), cx);
                        }
                    }
                }));
            if self.focus.is_focused(window) {
                cx.defer_in(window, |this, window, cx| {
                    if this.focus.is_focused(window) {
                        if let Some(form) = &this.native_form {
                            window.focus(&form.focus_handle(cx), cx);
                        }
                    }
                });
            }
        }
    }

    /// Mount the real Kit input before requesting focus from an action.
    pub(super) fn focus_native_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminal_mode {
            return;
        }
        self.ensure_native_form(window, cx);
        window.focus(&self.focus_handle(cx), cx);
    }

    fn render_native_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        self.ensure_native_form(window, cx);
        let value_dirty = std::mem::take(&mut self.native_value_dirty);
        let locale = ui_locale(cx);
        let placeholder_dirty =
            std::mem::take(&mut self.native_placeholder_dirty) | (self.hint_locale != locale);
        self.hint_locale = locale;
        let form = self.native_form.as_ref().expect("native form initialized");
        let element = match form {
            NativeFormInput::Single(state) => {
                if value_dirty || placeholder_dirty {
                    state.update(cx, |state, cx| {
                        if value_dirty {
                            state.set_value(self.text.clone(), window, cx);
                        }
                        if placeholder_dirty {
                            state.set_placeholder(tr(locale, &self.placeholder), window, cx);
                        }
                    });
                }
                Input::new(state).w_full().into_any_element()
            }
            NativeFormInput::Multiline(state) => {
                if value_dirty || placeholder_dirty {
                    state.update(cx, |state, cx| {
                        if value_dirty {
                            state.set_value(self.text.clone(), window, cx);
                            if self.frameless {
                                // Recalled text is continued at its end.
                                let end = self.text.len();
                                state.set_selected_range(end..end, cx);
                            }
                        }
                        if placeholder_dirty {
                            state.set_placeholder(tr(locale, &self.placeholder), window, cx);
                        }
                    });
                }
                let area = Textarea::new(state).w_full();
                if self.frameless {
                    area.appearance(false).into_any_element()
                } else {
                    area.h(px(108.0)).into_any_element()
                }
            }
        };
        div()
            .id(("native-form-input", cx.entity().entity_id()))
            .track_focus(&self.focus)
            .min_w_0()
            .w_full()
            .child(element)
            .into_any_element()
    }
}

impl Focusable for QuickOpenInput {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.native_form
            .as_ref()
            .map(|form| form.focus_handle(cx))
            .unwrap_or_else(|| self.focus.clone())
    }
}

impl EntityInputHandler for QuickOpenInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let start = utf16_to_byte(&self.text, range.start);
        let end = utf16_to_byte(&self.text, range.end).max(start);
        *actual = Some(byte_to_utf16(&self.text, start)..byte_to_utf16(&self.text, end));
        Some(self.text[start..end].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: byte_to_utf16(&self.text, self.selection.start)
                ..byte_to_utf16(&self.text, self.selection.end),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|r| byte_to_utf16(&self.text, r.start)..byte_to_utf16(&self.text, r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = window.is_window_active() && self.focus.is_focused(window);
        if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_some() {
            // Never print user input, only focus/length metadata.
            if self.terminal_mode && focused {
                crate::win_ime::trace_focused_profile("commit");
                eprintln!(
                    "Alera GPUI TSF: terminal shape event=commit class={}",
                    crate::win_ime::terminal_ime_text_shape(text)
                );
            }
            eprintln!(
                "Alera GPUI TSF: input event=commit terminal={} focused={} chars={}",
                self.terminal_mode,
                focused,
                text.chars().count()
            );
        }
        if !accepts_native_text_event(focused) {
            if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_some() {
                eprintln!("Alera GPUI TSF: drop unfocused Terminal text commit");
            }
            return;
        }
        // KeyDown already inserted this ASCII. A later WM_CHAR for the same
        // key must not append a second copy. IME commits are not ASCII-only
        // duplicates of that KeyDown and still pass the gate.
        if !self.terminal_mode
            && !text.is_empty()
            && !self
                .terminal_commit_gate
                .should_forward(text, false, Instant::now())
        {
            return;
        }
        self.replace(range, text, false, cx);
        if focused {
            window.notify_text_input_changed(&self.focus);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = window.is_window_active() && self.focus.is_focused(window);
        if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_some() {
            if self.terminal_mode && focused {
                crate::win_ime::trace_focused_profile("preedit");
                eprintln!(
                    "Alera GPUI TSF: terminal shape event=preedit class={}",
                    crate::win_ime::terminal_ime_text_shape(text)
                );
            }
            eprintln!(
                "Alera GPUI TSF: input event=preedit terminal={} focused={} chars={}",
                self.terminal_mode,
                focused,
                text.chars().count()
            );
        }
        if !accepts_native_text_event(focused) {
            if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_some() {
                eprintln!("Alera GPUI TSF: drop unfocused Terminal preedit");
            }
            return;
        }
        self.replace(range, text, true, cx);
        // Windows IMM supplies the candidate caret in UTF-16 units
        // relative to the new marked span. Preserve it for the native sink.
        if let (Some(marked), Some(selection)) = (self.marked.clone(), selected_range) {
            let composition = &self.text[marked.clone()];
            let start = utf16_to_byte(composition, selection.start);
            let end = utf16_to_byte(composition, selection.end).max(start);
            self.selection = marked.start + start..marked.start + end;
        }
        if focused {
            window.notify_text_input_changed(&self.focus);
        }
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(byte_to_utf16(&self.text, self.text.len()))
    }
}

struct QuickOpenCapture {
    input: Entity<QuickOpenInput>,
    /// Non-terminal fields register the handler over the visible control.
    /// The Terminal sink stays a 1px caret anchor positioned by its parent.
    cover_field: bool,
}

impl Element for QuickOpenCapture {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        if self.cover_field {
            style.position = gpui::Position::Absolute;
            style.inset = gpui::Edges::all(px(0.0).into());
            style.size.height = relative(1.0).into();
        } else {
            style.size.height = px(1.0).into();
        }
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.input.read(cx).focus.clone();
        if !self.cover_field && focus.is_focused(window) && window.is_window_active() {
            crate::win_ime::install_isolated_message_trace();
        }
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
    }
}

impl IntoElement for QuickOpenCapture {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Render for QuickOpenInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.terminal_mode {
            // Keep a full-width native TextInput capture for Windows IME
            // candidate placement. It remains only 1px tall and paints
            // no visible text or command bar.
            return div()
                .id(("terminal-ime-capture", cx.entity().entity_id()))
                .key_context("AleraGpuiTerminalInput")
                .track_focus(&self.focus)
                .w_full()
                .h(px(1.0))
                .child(QuickOpenCapture {
                    input: cx.entity(),
                    cover_field: false,
                })
                .into_any_element();
        }
        self.render_native_form(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        accepts_native_text_event, normalize_input_text, plain_query_key_insert,
        query_backspace_range, quick_open_enter_accepts_match, quick_open_move_selection,
        quick_open_target_is_active, remove_marked_preedit,
    };

    #[test]
    fn profile_multiline_preserves_newlines_without_changing_search_or_terminal() {
        assert_eq!(
            normalize_input_text("one\r\ntwo\nthree", true),
            "one\ntwo\nthree"
        );
        assert_eq!(
            normalize_input_text("one\r\ntwo\nthree", false),
            "one  two three"
        );
        assert_eq!(normalize_input_text("中\0文\n第二行", true), "中文\n第二行");
    }

    #[test]
    fn result_navigation_reserves_only_unmodified_search_keys() {
        use super::search_navigation_key;
        for key in ["up", "down", "enter", "return", "escape"] {
            let mut stroke = gpui::Keystroke {
                key: key.to_owned(),
                key_char: None,
                modifiers: gpui::Modifiers::none(),
            };
            assert!(search_navigation_key(&stroke).is_some(), "{key}");
            stroke.modifiers.shift = true;
            assert_eq!(search_navigation_key(&stroke), None);
            stroke.modifiers.shift = false;
            stroke.modifiers.control = true;
            assert_eq!(search_navigation_key(&stroke), None);
        }
        for key in ["left", "right", "backspace", "tab", "a"] {
            assert_eq!(
                search_navigation_key(&gpui::Keystroke {
                    key: key.to_owned(),
                    key_char: None,
                    modifiers: gpui::Modifiers::none(),
                }),
                None
            );
        }
    }

    #[test]
    fn quick_open_beside_key_requires_classic_open_beside_chord() {
        use super::quick_open_beside_key;
        let beside_modifiers = gpui::Modifiers {
            control: !cfg!(target_os = "macos"),
            platform: cfg!(target_os = "macos"),
            alt: true,
            ..gpui::Modifiers::none()
        };
        assert!(quick_open_beside_key(&gpui::Keystroke {
            key: "enter".to_owned(),
            key_char: None,
            modifiers: beside_modifiers,
        }));
        assert!(quick_open_beside_key(&gpui::Keystroke {
            key: "return".to_owned(),
            key_char: None,
            modifiers: beside_modifiers,
        }));
        assert!(!quick_open_beside_key(&gpui::Keystroke {
            key: "enter".to_owned(),
            key_char: None,
            modifiers: gpui::Modifiers::none(),
        }));
        let mut shifted = beside_modifiers;
        shifted.shift = true;
        assert!(!quick_open_beside_key(&gpui::Keystroke {
            key: "enter".to_owned(),
            key_char: None,
            modifiers: shifted,
        }));
        assert!(!quick_open_beside_key(&gpui::Keystroke {
            key: "down".to_owned(),
            key_char: None,
            modifiers: beside_modifiers,
        }));
    }

    #[test]
    fn e04_quick_open_arrows_select_bounded_matches_without_stealing_ime_keys() {
        assert_eq!(quick_open_move_selection("down", false, 0, 3), Some(1));
        assert_eq!(quick_open_move_selection("down", false, 1, 3), Some(2));
        assert_eq!(quick_open_move_selection("down", false, 2, 3), Some(2));
        assert_eq!(quick_open_move_selection("up", false, 2, 3), Some(1));
        assert_eq!(quick_open_move_selection("up", false, 0, 3), Some(0));
        assert_eq!(
            quick_open_move_selection("DOWN", false, usize::MAX, 3),
            Some(2)
        );
        assert_eq!(
            quick_open_move_selection("up", false, usize::MAX, 3),
            Some(1)
        );
        assert_eq!(quick_open_move_selection("down", true, 0, 3), None);
        assert_eq!(quick_open_move_selection("up", true, 1, 3), None);
        assert_eq!(quick_open_move_selection("down", false, 0, 0), None);
        assert_eq!(quick_open_move_selection("enter", false, 0, 3), None);
    }

    #[test]
    fn e01_quick_open_dialog_only_closes_for_the_actual_target_editor() {
        let workspace = tempfile::tempdir().unwrap();
        let first = workspace.path().join("first.txt");
        let second = workspace.path().join("second.txt");
        std::fs::write(&first, "first").unwrap();
        std::fs::write(&second, "second").unwrap();
        assert!(!quick_open_target_is_active(&first, None));
        assert!(!quick_open_target_is_active(&first, Some(second.as_path())));
        assert!(quick_open_target_is_active(
            &first,
            Some(dunce::canonicalize(&first).unwrap().as_path()),
        ));
    }

    #[test]
    fn u03_search_backspace_defers_to_ime_during_zhuyin_composition() {
        let committed = "已搜尋";
        let marked = "ㄇ";
        let text = format!("{committed}{marked}");
        let caret = text.len();
        assert_eq!(query_backspace_range(&text, caret..caret, true), None);
        assert_eq!(
            query_backspace_range(&text, committed.len()..caret, true),
            None
        );
        // Once the OS commits text, Backspace removes exactly one grapheme.
        let completed = "已搜尋🌏";
        let caret = completed.len();
        assert_eq!(
            query_backspace_range(completed, caret..caret, false),
            Some("已搜尋".len()..caret)
        );
        assert_eq!(
            query_backspace_range(completed, 0..caret, false),
            Some(0..caret)
        );
        assert_eq!(query_backspace_range(completed, 1..1, false), None);
    }

    #[test]
    fn e01_quick_open_enter_ignores_ime_candidate_confirmation() {
        assert!(!quick_open_enter_accepts_match("enter", true, true));
        assert!(!quick_open_enter_accepts_match("return", true, true));
        assert!(!quick_open_enter_accepts_match("enter", false, false));
        assert!(!quick_open_enter_accepts_match("escape", false, true));
        assert!(quick_open_enter_accepts_match("Enter", false, true));
        assert!(quick_open_enter_accepts_match("return", false, true));
    }

    #[test]
    fn plain_ascii_keydown_inserts_when_ime_is_not_composing() {
        assert_eq!(
            plain_query_key_insert("a", Some("a"), false, false, false, false, false, false)
                .as_deref(),
            Some("a")
        );
        assert_eq!(
            plain_query_key_insert("a", Some("A"), false, false, false, false, false, false)
                .as_deref(),
            Some("A")
        );
        assert_eq!(
            plain_query_key_insert("space", Some(" "), false, false, false, false, false, false)
                .as_deref(),
            Some(" ")
        );
        assert_eq!(
            plain_query_key_insert("a", None, false, false, false, false, false, false).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn plain_keydown_leaves_ime_shortcuts_and_dialog_keys_alone() {
        assert_eq!(
            plain_query_key_insert("a", Some("a"), false, false, false, false, true, false),
            None
        );
        assert_eq!(
            plain_query_key_insert("s", Some("s"), false, false, false, false, false, true),
            None
        );
        assert_eq!(
            plain_query_key_insert("c", Some("c"), true, false, false, false, false, false),
            None
        );
        assert_eq!(
            plain_query_key_insert(
                "enter",
                Some("\r"),
                false,
                false,
                false,
                false,
                false,
                false
            ),
            None
        );
        assert_eq!(
            plain_query_key_insert("tab", Some("\t"), false, false, false, false, false, false),
            None
        );
        assert_eq!(
            plain_query_key_insert("m", Some("中"), false, false, false, false, false, false),
            None
        );
    }

    #[test]
    fn both_terminal_and_explorer_reject_delayed_ime_events_after_blur() {
        assert!(accepts_native_text_event(true));
        assert!(!accepts_native_text_event(false));
    }

    #[test]
    fn blur_discards_only_uncommitted_zhuyin_without_erasing_committed_query() {
        let mut query = "已搜尋ㄇ檔案".to_owned();
        let start = "已搜尋".len();
        assert_eq!(
            remove_marked_preedit(&mut query, Some(start..start + "ㄇ".len())),
            Some(start)
        );
        assert_eq!(query, "已搜尋檔案");
        assert_eq!(remove_marked_preedit(&mut query, None), None);
        assert_eq!(query, "已搜尋檔案");
        assert_eq!(remove_marked_preedit(&mut query, Some(0..1)), None);
        assert_eq!(query, "已搜尋檔案");
    }
}
