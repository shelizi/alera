//! Number input presentation and draft validation for Host-owned settings.
use super::*;
use crate::native_settings_row::{setting_row, CONTROL_WIDTH};
use gpui_kit::component::input::{NumberInput, NumberInputEvent, StepAction};

/// Keep Classic's visible min/max without rewriting older Host values
/// that may lie outside the current UI range.
fn classic_numeric_neighbors(value: f64, step: f64, min: f64, max: f64) -> (f64, f64) {
    let previous = if value > max {
        (value - step).max(max)
    } else if value <= min {
        value
    } else {
        (value - step).max(min)
    };
    let next = if value < min {
        min
    } else if value >= max {
        value
    } else {
        (value + step).min(max)
    };
    (
        (previous * 100.0).round() / 100.0,
        (next * 100.0).round() / 100.0,
    )
}

/// NumberInput edits remain drafts until Enter or a deliberate step. The
/// Host owns the value; neither a partial keystroke nor losing focus writes it.
#[derive(Clone, Copy)]
struct NumberSettingSpec {
    path: &'static str,
    step: f64,
    min: f64,
    max: f64,
    integer: bool,
}

impl NumberSettingSpec {
    /// Like Classic, a typed number is limited to the range and rounded to
    /// the precision the setting stores. Only non-numbers are refused.
    fn parse_draft(self, text: &str) -> Option<f64> {
        let value = text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())?;
        let value = value.clamp(self.min, self.max);
        Some(if self.integer {
            value.round()
        } else {
            (value * 100.0).round() / 100.0
        })
    }

    fn step_from(self, value: f64, action: StepAction) -> f64 {
        let (previous, next) = classic_numeric_neighbors(value, self.step, self.min, self.max);
        match action {
            StepAction::Decrement => previous,
            StepAction::Increment => next,
        }
    }

    fn display_value(self, value: f64) -> f64 {
        if self.path == "terminal.hostScrollbackBytes" {
            value / 1_000_000.0
        } else {
            value
        }
    }

    fn json(self, value: f64) -> serde_json::Value {
        if self.path == "terminal.hostScrollbackBytes" {
            return serde_json::json!((value * 1_000_000.0).round() as u64);
        }
        if self.integer {
            serde_json::json!(value as u64)
        } else {
            serde_json::json!(value)
        }
    }
}

#[derive(IntoElement)]
struct NativeNumberControl {
    owner: gpui::WeakEntity<Workbench>,
    spec: NumberSettingSpec,
    label: gpui::SharedString,
    unit: gpui::SharedString,
    confirmed: f64,
    busy: bool,
    disabled: bool,
}

struct NativeNumberDraft {
    owner: gpui::WeakEntity<Workbench>,
    input: Entity<InputState>,
    spec: NumberSettingSpec,
    confirmed: f64,
    pending: bool,
    _subscriptions: Vec<gpui::Subscription>,
}

impl NativeNumberDraft {
    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.confirmed.to_string();
        if self.input.read(cx).value().as_ref() != value.as_str() {
            self.input
                .update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    fn submit(&mut self, candidate: Option<f64>, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let spec = self.spec;
        let confirmed = self.confirmed;
        let Some(candidate) = candidate else {
            self.restore(window, cx);
            return;
        };
        if candidate == confirmed {
            self.restore(window, cx);
            return;
        }
        // Recheck the current owner and authoritative snapshot, so an old
        // draft cannot overwrite a value changed in Classic or by MCP.
        let accepted = self
            .owner
            .update(cx, |view, cx| {
                let current = view
                    .native_settings
                    .get(spec.path)
                    .or_else(|| view.settings_extra_values.get(spec.path).cloned())
                    .and_then(|value| value.as_f64())
                    .map(|value| spec.display_value(value));
                if view.settings_section.is_none()
                    || view.settings_shared_busy
                    || view.settings_shared_error.is_some()
                    || !view.settings_native_profile_migrated
                    || current != Some(confirmed)
                {
                    return false;
                }
                view.change_native_setting(spec.path, spec.json(candidate), cx);
                view.settings_shared_busy
            })
            .unwrap_or(false);
        self.pending = accepted;
        if accepted {
            self.input.update(cx, |input, cx| {
                input.set_value(candidate.to_string(), window, cx)
            });
        } else {
            self.restore(window, cx);
        }
        cx.notify();
    }
}

impl gpui::RenderOnce for NativeNumberControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let spec = self.spec;
        let confirmed = self.confirmed;
        let owner = self.owner;
        let draft = window.use_keyed_state(
            format!("native-number-draft-{}", spec.path),
            cx,
            |window, cx| {
                let input =
                    cx.new(|cx| InputState::new(window, cx).default_value(confirmed.to_string()));
                let edit = cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut NativeNumberDraft, input, event: &InputEvent, window, cx| {
                        match event {
                            InputEvent::PressEnter { .. } => {
                                if input.update(cx, |input, cx| {
                                    gpui::EntityInputHandler::marked_text_range(input, window, cx)
                                        .is_some()
                                }) {
                                    return;
                                }
                                let candidate = this.spec.parse_draft(&input.read(cx).value());
                                this.submit(candidate, window, cx);
                            }
                            InputEvent::Blur if !this.pending => this.restore(window, cx),
                            _ => {}
                        }
                    },
                );
                // No kit step/min/max is configured: the Kit emits Step instead
                // of silently modifying a number. Preserve Classic's directional
                // stepping for old out-of-range values and use the same Host CAS.
                let step = cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut NativeNumberDraft, input, event: &NumberInputEvent, window, cx| {
                        let NumberInputEvent::Step(action) = event;
                        if input.update(cx, |input, cx| {
                            gpui::EntityInputHandler::marked_text_range(input, window, cx).is_some()
                        }) {
                            return;
                        }
                        let base = this
                            .spec
                            .parse_draft(&input.read(cx).value())
                            .unwrap_or(this.confirmed);
                        let candidate = this.spec.step_from(base, *action);
                        this.submit(Some(candidate), window, cx);
                    },
                );
                NativeNumberDraft {
                    owner,
                    input,
                    spec,
                    confirmed,
                    pending: false,
                    _subscriptions: vec![edit, step],
                }
            },
        );
        if draft.read(cx).confirmed != confirmed || (draft.read(cx).pending && !self.busy) {
            draft.update(cx, |draft, cx| {
                draft.confirmed = confirmed;
                draft.pending = false;
                draft.restore(window, cx);
            });
        }
        NumberInput::new(&draft.read(cx).input)
            .w_full()
            .accessibility_label(self.label)
            .when(!self.unit.is_empty(), |field| {
                field.suffix(div().text_xs().text_color(rgb(MUTED)).child(self.unit))
            })
            .disabled(self.disabled || self.busy || draft.read(cx).pending)
    }
}

#[cfg(test)]
mod settings_number_tests {
    use super::{classic_numeric_neighbors, NumberSettingSpec, StepAction};

    #[test]
    fn gpui_refactor_numeric_protocol_keeps_units_and_legacy_step_direction() {
        let spec = NumberSettingSpec {
            path: "terminal.hostScrollbackBytes",
            step: 1.0,
            min: 1.0,
            max: 256.0,
            integer: true,
        };
        let saved = spec.display_value(256_000_000.0);
        assert_eq!(saved, 256.0);
        assert_eq!(spec.json(saved).as_u64(), Some(256_000_000));
        assert_eq!(spec.step_from(258.0, StepAction::Decrement), 257.0);
        assert_eq!(spec.step_from(258.0, StepAction::Increment), 258.0);
        assert_eq!(spec.step_from(0.0, StepAction::Decrement), 0.0);
        assert_eq!(spec.step_from(0.0, StepAction::Increment), 1.0);
    }

    #[test]
    fn typed_numeric_settings_refuse_text_and_limit_numbers_to_the_range() {
        let spec = NumberSettingSpec {
            path: "editor.tabSize",
            step: 1.0,
            min: 1.0,
            max: 8.0,
            integer: true,
        };
        for invalid in ["", "-", "NaN", "inf"] {
            assert_eq!(spec.parse_draft(invalid), None, "{invalid}");
        }
        assert_eq!(spec.parse_draft("0"), Some(1.0));
        assert_eq!(spec.parse_draft("9"), Some(8.0));
        assert_eq!(spec.parse_draft("2.6"), Some(3.0));
        assert_eq!(spec.parse_draft(" 4 "), Some(4.0));
        assert_eq!(spec.json(4.0), serde_json::json!(4));
        assert_eq!(spec.step_from(8.0, StepAction::Increment), 8.0);
        let decimal = NumberSettingSpec {
            path: "terminal.backgroundOpacity",
            step: 0.05,
            min: 0.0,
            max: 1.0,
            integer: false,
        };
        assert_eq!(decimal.parse_draft("0.75"), Some(0.75));
        assert_eq!(decimal.parse_draft("0.123"), Some(0.12));
        assert_eq!(decimal.step_from(0.7, StepAction::Increment), 0.75);
        assert_eq!(decimal.json(0.75), serde_json::json!(0.75));
        let retention = NumberSettingSpec {
            path: "terminal.hostScrollbackBytes",
            step: 1.0,
            min: 1.0,
            max: 256.0,
            integer: true,
        };
        assert_eq!(retention.display_value(30_000_000.0), 30.0);
        assert_eq!(retention.json(30.0), serde_json::json!(30_000_000));
        assert_eq!(retention.parse_draft("257"), Some(256.0));
    }

    #[test]
    fn numeric_controls_respect_classic_bounds_and_never_invert_legacy_values() {
        assert_eq!(
            classic_numeric_neighbors(13.0, 1.0, 8.0, 32.0),
            (12.0, 14.0)
        );
        assert_eq!(
            classic_numeric_neighbors(32.0, 1.0, 8.0, 32.0),
            (31.0, 32.0)
        );
        assert_eq!(
            classic_numeric_neighbors(40.0, 1.0, 8.0, 32.0),
            (39.0, 40.0)
        );
        assert_eq!(classic_numeric_neighbors(0.0, 1.0, 8.0, 32.0), (0.0, 8.0));
        assert_eq!(classic_numeric_neighbors(8.0, 1.0, 1.0, 8.0), (7.0, 8.0));
        let (previous, next) = classic_numeric_neighbors(0.7, 0.05, 0.0, 1.0);
        assert!((previous - 0.65).abs() < 0.0001);
        assert!((next - 0.75).abs() < 0.0001);
    }
}

/// Unit shown inside the field, as in Classic.
fn setting_unit(path: &str) -> &'static str {
    match path {
        "general.autoGitFetchIntervalMinutes" => "min",
        "terminal.fontSize" | "terminal.paddingX" | "terminal.paddingY" => "px",
        "terminal.hostScrollbackBytes" | "terminal.bufferBudgetMegabytes" => "MB",
        "terminal.outputRefreshFps" => "FPS",
        "terminal.hostEmptyShutdownDelaySeconds"
        | "terminal.hostDetachedSessionShutdownDelaySeconds"
        | "aiDictation.timeoutSeconds" => "s",
        "editor.autosaveDelaySeconds" => "seconds",
        "editor.tabSize" => "spaces",
        _ => "",
    }
}

impl Workbench {
    /// The settings of combined reports that mean nothing while it is off.
    pub(super) fn report_setting_is_off(&self, path: &str) -> bool {
        use alera_core::desktop_settings_contract as contract;
        path != contract::COMBINE_REPORTS_PATH
            && contract::lead_wake_preference(path)
            && self
                .settings_extra_values
                .get(contract::COMBINE_REPORTS_PATH)
                .and_then(serde_json::Value::as_bool)
                == Some(false)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn native_settings_number_row(
        &self,
        label: &'static str,
        detail: &'static str,
        path: &'static str,
        value: f64,
        step: f64,
        min: f64,
        max: f64,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let integer = !matches!(
            path,
            "terminal.fontSize"
                | "terminal.lineHeight"
                | "terminal.backgroundOpacity"
                | "terminal.cursorOpacity"
                | "terminal.paddingX"
                | "terminal.paddingY"
        );
        let locale = self.settings_menu_locale;
        let spec = NumberSettingSpec {
            path,
            step,
            min,
            max,
            integer,
        };
        let label = gpui::SharedString::from(tr(locale, label));
        let unit = match setting_unit(path) {
            "" => String::new(),
            unit => tr(locale, unit),
        };
        setting_row(
            label.clone(),
            tr(locale, detail),
            CONTROL_WIDTH,
            NativeNumberControl {
                owner: cx.entity().downgrade(),
                spec,
                label,
                unit: unit.into(),
                confirmed: spec.display_value(value),
                busy: self.settings_shared_busy,
                disabled: self.settings_shared_error.is_some()
                    || !self.settings_native_profile_migrated
                    || self.report_setting_is_off(path),
            },
        )
        .into_any_element()
    }
}
