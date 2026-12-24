//! Classic's color setting control: a color swatch that opens a picker, next
//! to a hexadecimal field where blank means the selected theme color.
use super::*;
use alera_core::desktop_settings_contract::normalize_terminal_hex_color;
use gpui::SharedString;
use gpui_kit::component::{
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
    input::{Input, InputEvent, InputState},
    Sizable as _,
};
use std::rc::Rc;

type CommitColor = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

/// Dragging a picker slider reports every step; wait until it settles so one
/// choice is one saved change.
const PICKER_SETTLE: Duration = Duration::from_millis(400);

fn packed_rgb(hex: &str) -> Option<u32> {
    u32::from_str_radix(normalize_terminal_hex_color(hex)?.trim_start_matches('#'), 16).ok()
}

fn hex_from_color(color: gpui::Hsla) -> String {
    let color = gpui::Rgba::from(color);
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(color.r), channel(color.g), channel(color.b))
}

struct ColorDraft {
    input: Entity<InputState>,
    picker: Entity<ColorPickerState>,
    saved: Option<String>,
    shown: u32,
    ticket: u64,
    on_commit: CommitColor,
    _subscriptions: Vec<gpui::Subscription>,
}

impl ColorDraft {
    fn commit_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.input.read(cx).value().to_string();
        let next = if raw.trim().is_empty() {
            None
        } else if let Some(hex) = normalize_terminal_hex_color(&raw) {
            Some(hex)
        } else {
            self.restore(window, cx);
            return;
        };
        self.commit(next, window, cx);
    }

    fn commit(&mut self, next: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.ticket = self.ticket.wrapping_add(1);
        let text = next.clone().unwrap_or_default();
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        if next != self.saved {
            (self.on_commit.clone())(next, window, cx);
        }
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.saved.clone().unwrap_or_default();
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

#[derive(IntoElement)]
pub(super) struct SettingColorField {
    key: &'static str,
    label: SharedString,
    saved: Option<String>,
    /// Theme color shown while there is no override.
    fallback: u32,
    enabled: bool,
    on_commit: CommitColor,
}

impl SettingColorField {
    pub(super) fn new(
        key: &'static str,
        label: impl Into<SharedString>,
        saved: Option<String>,
        fallback: u32,
        enabled: bool,
        on_commit: impl Fn(Option<String>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            key,
            label: label.into(),
            saved,
            fallback,
            enabled,
            on_commit: Rc::new(on_commit),
        }
    }
}

impl gpui::RenderOnce for SettingColorField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = self
            .saved
            .as_deref()
            .and_then(packed_rgb)
            .unwrap_or(self.fallback);
        let hint = format!("#{:06x}", self.fallback);
        let (saved, on_commit) = (self.saved.clone(), self.on_commit.clone());
        let draft = window.use_keyed_state(
            format!("setting-color-{}", self.key),
            cx,
            move |window, cx| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(hint)
                        .default_value(saved.clone().unwrap_or_default())
                });
                let picker =
                    cx.new(|cx| ColorPickerState::new(window, cx).default_value(rgb(shown)));
                let typed = cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut ColorDraft, _, event: &InputEvent, window, cx| match event {
                        InputEvent::PressEnter { .. } => this.commit_text(window, cx),
                        InputEvent::Blur => this.restore(window, cx),
                        _ => {}
                    },
                );
                let picked = cx.subscribe_in(
                    &picker,
                    window,
                    |this: &mut ColorDraft, _, event: &ColorPickerEvent, window, cx| {
                        let ColorPickerEvent::Change(Some(color)) = event else {
                            return;
                        };
                        let next = hex_from_color(*color);
                        this.ticket = this.ticket.wrapping_add(1);
                        let ticket = this.ticket;
                        cx.spawn_in(window, async move |this, cx| {
                            cx.background_executor().timer(PICKER_SETTLE).await;
                            let _ = this.update_in(cx, |this, window, cx| {
                                if this.ticket == ticket {
                                    this.commit(Some(next), window, cx);
                                }
                            });
                        })
                        .detach();
                    },
                );
                ColorDraft {
                    input,
                    picker,
                    saved,
                    shown,
                    ticket: 0,
                    on_commit,
                    _subscriptions: vec![typed, picked],
                }
            },
        );
        draft.update(cx, |draft, cx| {
            draft.on_commit = self.on_commit;
            if draft.saved != self.saved {
                draft.saved = self.saved;
                draft.restore(window, cx);
            }
            if draft.shown != shown {
                draft.shown = shown;
                draft
                    .picker
                    .update(cx, |picker, cx| picker.set_value(rgb(shown), window, cx));
            }
        });
        let (input, picker) = {
            let draft = draft.read(cx);
            (draft.input.clone(), draft.picker.clone())
        };
        let swatch = if self.enabled {
            ColorPicker::new(&picker)
                .small()
                .accessibility_label(self.label)
                .into_any_element()
        } else {
            div()
                .size(px(22.0))
                .rounded_sm()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(shown))
                .into_any_element()
        };
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .child(swatch)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&input).w_full().disabled(!self.enabled)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{hex_from_color, packed_rgb};

    #[test]
    fn picker_colors_round_trip_through_the_saved_hex_form() {
        for color in [0x000000, 0xffffff, 0x58a6ff, 0x1e1e1e] {
            let hex = hex_from_color(gpui::rgb(color).into());
            assert_eq!(packed_rgb(&hex), Some(color), "{hex}");
        }
        assert_eq!(packed_rgb("58A6FF"), Some(0x58a6ff));
        assert_eq!(packed_rgb("#58a"), None);
    }
}
