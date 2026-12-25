//! One Classic-style row for every Settings page: title and help text on the
//! left, a fixed-width control on the right. All strings arrive translated.
use super::*;
use gpui::SharedString;
use gpui_kit::component::{
    input::{Input, InputEvent, InputState, NumberInput, NumberInputEvent, StepAction},
    switch::Switch,
};
use std::rc::Rc;

/// Classic's standard setting control column.
pub(super) const CONTROL_WIDTH: f32 = 220.0;
/// Classic's wider column for skills, MCP diagnostics and Whisper models.
pub(super) const WIDE_CONTROL_WIDTH: f32 = 360.0;

/// Handler for controls that pass their new value on, bound to the workbench.
pub(super) fn owned_listener<T, F>(
    cx: &Context<Workbench>,
    handler: F,
) -> impl Fn(T, &mut Window, &mut App) + 'static
where
    T: 'static,
    F: Fn(&mut Workbench, T, &mut Window, &mut Context<Workbench>) + 'static,
{
    let owner = cx.entity().downgrade();
    move |value, window, cx| {
        let _ = owner.update(cx, |view, cx| handler(view, value, window, cx));
    }
}

/// Title and help text shared by horizontal and full-width rows.
pub(super) fn setting_text(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> gpui::Div {
    let detail = detail.into();
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(TEXT))
                .child(title.into()),
        )
        .when(!detail.is_empty(), |text| {
            text.child(div().text_xs().text_color(rgb(MUTED)).child(detail))
        })
}

/// A column container holding the row, so callers can append status text or
/// expanded content below it with `.child(..)`.
pub(super) fn setting_row(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    width: f32,
    control: impl IntoElement,
) -> gpui::Div {
    div().p_4().flex().flex_col().gap_2().child(
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(setting_text(title, detail))
            .child(
                div()
                    .w(px(width))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .child(control),
            ),
    )
}

/// Rows with a one-pixel divider between them.
pub(super) fn divided_rows(rows: Vec<gpui::AnyElement>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            div()
                .when(index > 0, |line| line.border_t_1().border_color(rgb(BORDER)))
                .child(row)
        }))
}

/// Classic's settings group: heading and help text above one bordered panel.
pub(super) fn setting_group(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    rows: Vec<gpui::AnyElement>,
) -> gpui::Div {
    let (title, description) = (title.into(), description.into());
    div()
        .flex()
        .flex_col()
        .when(!title.is_empty(), |group| {
            group.child(
                div()
                    .pl_1()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child(title),
                    )
                    .when(!description.is_empty(), |heading| {
                        heading.child(setting_note(description))
                    }),
            )
        })
        .child(
            divided_rows(rows)
                .rounded(px(10.0))
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(PANEL))
                .overflow_hidden(),
        )
}

/// Status or validation text below a row.
pub(super) fn setting_note(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_xs()
        .text_color(rgb(MUTED))
        .child(text.into())
}

/// Translate a stored English status. Text after the first colon is a detail
/// reported by the system and stays as it is.
pub(super) fn setting_status(
    locale: alera_gpui_desktop::native_i18n::UiLocale,
    message: &str,
) -> String {
    let translated = tr(locale, message);
    if translated != message {
        return translated;
    }
    match message.split_once(": ") {
        Some((fixed, detail)) => format!("{}: {detail}", tr(locale, fixed)),
        None => translated,
    }
}

pub(super) fn setting_switch_row(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> gpui::Div {
    let title = title.into();
    let id = id.into();
    setting_row(
        title.clone(),
        detail,
        CONTROL_WIDTH,
        native_components::settings_control(
            &id,
            enabled,
            Switch::new(id.clone())
                .accessibility_label(title)
                .checked(checked)
                .disabled(!enabled)
                .on_change(on_change),
        ),
    )
}

pub(super) fn setting_button_row(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    button: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Div {
    setting_row(
        title,
        detail,
        CONTROL_WIDTH,
        native_components::action_button(id, button, false, false)
            .disabled(!enabled)
            .on_click(on_click),
    )
}

/// Compact dropdown for a small fixed choice list. `on_select` receives the
/// stored value, never the translated label. An unknown saved value is shown
/// as it is, and is not offered as a choice.
pub(super) fn setting_dropdown(
    id: impl Into<gpui::ElementId>,
    selected: &str,
    choices: impl IntoIterator<Item = (String, SharedString)>,
    enabled: bool,
    on_select: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    let choices = choices.into_iter().collect::<Vec<_>>();
    let selected = selected.to_owned();
    let caption = choices
        .iter()
        .find(|(value, _)| *value == selected)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| selected.clone().into());
    let on_select = Rc::new(on_select);
    let id = id.into();
    let trigger = native_components::select_trigger(id.clone(), caption, false)
        .w_full()
        .disabled(!enabled)
        .dropdown_menu(move |mut menu, _, _| {
            for (value, label) in &choices {
                let on_select = on_select.clone();
                let next = value.clone();
                let current = *value == selected;
                menu = menu.item(
                    PopupMenuItem::new(label.clone()).checked(current).on_click(
                        move |_, window, cx| {
                            if !current {
                                on_select(&next, window, cx);
                            }
                        },
                    ),
                );
            }
            menu.scrollable(true).max_h(px(320.0))
        });
    native_components::settings_control(&id, enabled, trigger)
}

type CommitText = Rc<dyn Fn(String, &mut Window, &mut App)>;

struct TextDraft {
    input: Entity<InputState>,
    saved: String,
    on_commit: CommitText,
    _subscription: gpui::Subscription,
}

/// Single-line text setting. Like Classic it is saved with Enter; the caller
/// owns validation and passes the confirmed value back on the next render.
#[derive(IntoElement)]
pub(super) struct SettingTextField {
    key: SharedString,
    saved: String,
    hint: SharedString,
    enabled: bool,
    trim: bool,
    on_commit: CommitText,
}

impl SettingTextField {
    pub(super) fn new(
        key: impl Into<SharedString>,
        saved: impl Into<String>,
        hint: impl Into<SharedString>,
        enabled: bool,
        on_commit: impl Fn(String, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            saved: saved.into(),
            hint: hint.into(),
            enabled,
            trim: true,
            on_commit: Rc::new(on_commit),
        }
    }

    /// Keep leading and trailing spaces, for values where they matter.
    pub(super) fn keep_spaces(mut self) -> Self {
        self.trim = false;
        self
    }
}

impl gpui::RenderOnce for SettingTextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (saved, hint, trim) = (self.saved.clone(), self.hint.clone(), self.trim);
        let on_commit = self.on_commit.clone();
        let draft = window.use_keyed_state(
            format!("setting-text-{}", self.key),
            cx,
            move |window, cx| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(hint)
                        .default_value(saved.clone())
                });
                let subscription = cx.subscribe_in(
                    &input,
                    window,
                    move |this: &mut TextDraft, input, event: &InputEvent, window, cx| {
                        if !matches!(event, InputEvent::PressEnter { .. })
                            || input.update(cx, |input, cx| {
                                gpui::EntityInputHandler::marked_text_range(input, window, cx)
                                    .is_some()
                            })
                        {
                            return;
                        }
                        let raw = input.read(cx).value().to_string();
                        let next = if trim { raw.trim().to_owned() } else { raw };
                        if next != this.saved {
                            (this.on_commit.clone())(next, window, cx);
                        }
                    },
                );
                TextDraft { input, saved, on_commit, _subscription: subscription }
            },
        );
        draft.update(cx, |draft, cx| {
            draft.on_commit = self.on_commit;
            if draft.saved != self.saved {
                draft.saved = self.saved.clone();
                let saved = self.saved;
                draft
                    .input
                    .update(cx, |input, cx| input.set_value(saved, window, cx));
            }
        });
        let input = draft.read(cx).input.clone();
        Input::new(&input).w_full().disabled(!self.enabled)
    }
}

type CommitNumber = Rc<dyn Fn(u64, &mut Window, &mut App)>;

struct IntegerDraft {
    input: Entity<InputState>,
    saved: u64,
    on_commit: CommitNumber,
    _subscriptions: Vec<gpui::Subscription>,
}

impl IntegerDraft {
    fn commit(&mut self, next: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(next.to_string(), window, cx));
        if next != self.saved {
            (self.on_commit.clone())(next, window, cx);
        }
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.saved.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(saved, window, cx));
    }
}

/// Whole-number setting outside the shared numeric contract. Typed values are
/// limited to the range when saved, as in Classic.
#[derive(IntoElement)]
pub(super) struct SettingIntegerField {
    key: SharedString,
    saved: u64,
    min: u64,
    max: u64,
    step: u64,
    unit: SharedString,
    enabled: bool,
    on_commit: CommitNumber,
}

/// Parse a typed whole number and limit it to the setting's range.
pub(super) fn clamped_integer(text: &str, min: u64, max: u64) -> Option<u64> {
    let value = text.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some(value.clamp(min as f64, max as f64).round() as u64)
}

impl SettingIntegerField {
    pub(super) fn new(
        key: impl Into<SharedString>,
        saved: u64,
        (min, max, step): (u64, u64, u64),
        unit: impl Into<SharedString>,
        enabled: bool,
        on_commit: impl Fn(u64, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            saved,
            min,
            max,
            step,
            unit: unit.into(),
            enabled,
            on_commit: Rc::new(on_commit),
        }
    }
}

impl gpui::RenderOnce for SettingIntegerField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (saved, min, max, step) = (self.saved, self.min, self.max, self.step);
        let on_commit = self.on_commit.clone();
        let draft = window.use_keyed_state(
            format!("setting-integer-{}", self.key),
            cx,
            move |window, cx| {
                let input =
                    cx.new(|cx| InputState::new(window, cx).default_value(saved.to_string()));
                let edit = cx.subscribe_in(
                    &input,
                    window,
                    move |this: &mut IntegerDraft, input, event: &InputEvent, window, cx| {
                        match event {
                            InputEvent::PressEnter { .. } => {
                                match clamped_integer(&input.read(cx).value(), min, max) {
                                    Some(next) => this.commit(next, window, cx),
                                    None => this.restore(window, cx),
                                }
                            }
                            InputEvent::Blur => this.restore(window, cx),
                            _ => {}
                        }
                    },
                );
                let steps = cx.subscribe_in(
                    &input,
                    window,
                    move |this: &mut IntegerDraft, _, event: &NumberInputEvent, window, cx| {
                        let NumberInputEvent::Step(action) = event;
                        let next = match action {
                            StepAction::Increment => this.saved.saturating_add(step),
                            StepAction::Decrement => this.saved.saturating_sub(step),
                        };
                        this.commit(next.clamp(min, max), window, cx);
                    },
                );
                IntegerDraft { input, saved, on_commit, _subscriptions: vec![edit, steps] }
            },
        );
        draft.update(cx, |draft, cx| {
            draft.on_commit = self.on_commit;
            if draft.saved != saved {
                draft.saved = saved;
                draft.restore(window, cx);
            }
        });
        let input = draft.read(cx).input.clone();
        NumberInput::new(&input)
            .w_full()
            .disabled(!self.enabled)
            .when(!self.unit.is_empty(), |field| {
                field.suffix(div().text_xs().text_color(rgb(MUTED)).child(self.unit))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::clamped_integer;

    #[test]
    fn typed_whole_numbers_are_limited_to_the_range() {
        assert_eq!(clamped_integer(" 30 ", 1, 3650), Some(30));
        assert_eq!(clamped_integer("0", 1, 3650), Some(1));
        assert_eq!(clamped_integer("-4", 1, 3650), Some(1));
        assert_eq!(clamped_integer("99999", 1, 3650), Some(3650));
        assert_eq!(clamped_integer("abc", 1, 3650), None);
        assert_eq!(clamped_integer("inf", 1, 3650), None);
    }
}
