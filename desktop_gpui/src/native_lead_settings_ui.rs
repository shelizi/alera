//! The lead and group chat settings of the account beside the ones of this
//! computer. The Host compares and applies them; nothing leaves or changes
//! before one of the last buttons.
use super::*;
use alera_gpui_desktop::lead_settings_review::{
    agent_text, label, note, value_text, LeadSettingsReviewState, Side,
};
use gpui_kit::component::checkbox::Checkbox;
use serde_json::{json, Value};

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_lead_settings_smoke.rs"]
pub(crate) mod smoke;

/// The isolated smoke clicks what was really painted.
fn painted(id: String, enabled: bool, control: impl IntoElement) -> gpui::AnyElement {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref() == Ok("1") {
        return native_components::probe_review_action(id, enabled, control);
    }
    let _ = (id, enabled);
    control.into_any_element()
}

#[derive(Default)]
pub(super) struct LeadSettingsPanel {
    state: LeadSettingsReviewState,
    text: Option<Entity<QuickOpenInput>>,
}

enum LeadSettingsAction {
    Review(Option<u64>),
    /// Has the Host look at the edited instructions.
    Check,
    History,
    Apply(bool),
    Retry,
}

impl Workbench {
    pub(super) fn forget_lead_settings(&mut self) {
        self.lead_settings = LeadSettingsPanel::default();
    }

    fn lead_text(&self, cx: &gpui::App) -> Option<String> {
        let input = self.lead_settings.text.as_ref()?.read(cx);
        (!input.composing()).then(|| input.query().to_owned())
    }

    fn lead_settings_ready(&self, cx: &gpui::App) -> bool {
        let state = &self.lead_settings.state;
        !self.private_cloud_busy
            && state.ready()
            && (!state.shows_text()
                || self
                    .lead_text(cx)
                    .is_some_and(|text| state.was_checked(&text)))
    }

    fn run_lead_settings(&mut self, action: LeadSettingsAction, cx: &mut Context<Self>) {
        if self.private_cloud_busy {
            return;
        }
        let Some(snapshot) = self.private_cloud_snapshot.as_ref() else {
            return;
        };
        let (Some(origin), Some(account), Some(bridge)) = (
            snapshot["activeOrigin"].as_str().map(str::to_owned),
            snapshot["account"]["accountId"].as_str().map(str::to_owned),
            self.runtime_bridge.clone(),
        ) else {
            return;
        };
        let state = &self.lead_settings.state;
        let mut kept = None;
        let (verb, operation) = match action {
            LeadSettingsAction::Review(revision) => {
                ("bots-review", json!({"revision":revision}))
            }
            LeadSettingsAction::Check => {
                let Some(text) = self.lead_text(cx) else {
                    return;
                };
                kept = Some(state.clone());
                let operation =
                    json!({"revision":state.older_revision(),"purposeDraft":text});
                ("bots-review", operation)
            }
            LeadSettingsAction::History => ("bots-history", json!({})),
            LeadSettingsAction::Retry => ("bots-retry", json!({})),
            LeadSettingsAction::Apply(upload) if self.lead_settings_ready(cx) => {
                let text = self.lead_text(cx).filter(|_| state.shows_text());
                ("bots-apply", state.request(text.as_deref(), upload))
            }
            LeadSettingsAction::Apply(_) => return,
        };
        self.private_cloud_busy = true;
        self.private_cloud_request = self.private_cloud_request.wrapping_add(1);
        let request = self.private_cloud_request;
        self.lead_settings.state.message = "Contacting your private server…".into();
        cx.spawn(async move |view, cx| {
            let (reply, review) = cx
                .background_spawn(async move {
                    let ask = |verb: &str, operation: &Value| {
                        bridge
                            .private_cloud_preferences(verb, &origin, &account, operation)
                            .unwrap_or_else(|error| json!({"error":error.to_string()}))
                    };
                    let reply = ask(verb, &operation);
                    // Both sides changed, so the page shows them as they are now.
                    let again = matches!(verb, "bots-apply" | "bots-retry")
                        && reply["error"].is_null();
                    (reply, again.then(|| ask("bots-review", &json!({}))))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.private_cloud_request != request {
                    return;
                }
                view.private_cloud_busy = false;
                view.lead_settings.state.take(verb, &reply);
                if let Some(review) = review {
                    let message = std::mem::take(&mut view.lead_settings.state.message);
                    view.lead_settings.state.take("bots-review", &review);
                    // What was saved stays, whatever the look after it says.
                    view.lead_settings.state.message = message;
                }
                if let Some(before) = kept.filter(|_| reply["error"].is_null()) {
                    view.lead_settings.state.keep_choices(&before);
                } else if verb != "bots-history" && reply["error"].is_null() {
                    view.show_lead_text(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_lead_text(&mut self, cx: &mut Context<Self>) {
        let text = self.lead_settings.state.text().map(str::to_owned);
        self.lead_settings.text = text.map(|text| {
            let hint = tr(self.settings_menu_locale, "Lead Instructions");
            let input = cx.new(|cx| {
                let mut field = QuickOpenInput::automation_input(hint, true, cx);
                field.set_query(&text, cx);
                field
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        });
    }

    fn lead_action(
        &self,
        id: &'static str,
        label: &str,
        enabled: bool,
        action: impl Fn() -> LeadSettingsAction + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let button = native_components::compact_action(id, label.to_owned(), enabled)
            .on_click(cx.listener(move |view, _, _, cx| view.run_lead_settings(action(), cx)));
        painted(id.to_owned(), enabled, button)
    }

    pub(super) fn render_lead_settings(&self, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.lead_settings.state;
        let idle = !self.private_cloud_busy;
        let muted = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let mut actions = div().flex().flex_wrap().gap_2()
            .child(self.lead_action("lead-settings-review", &tr(locale, "Review Changes"), idle, || LeadSettingsAction::Review(None), cx))
            .child(self.lead_action("lead-settings-history", &tr(locale, "History"), idle, || LeadSettingsAction::History, cx));
        if state.pending() {
            actions = actions.child(self.lead_action("lead-settings-retry", &tr(locale, "Retry Pending Upload"), idle, || LeadSettingsAction::Retry, cx));
        }
        let mut panel = div().flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(locale, "Lead And Group Chat")))
            .child(muted(tr(locale, "The name, instructions, picture, pin and Agent of the lead and the settings of the group chat. Conversations, memory, folders and sign-ins stay on this computer.")))
            .child(actions);
        if !state.message.is_empty() {
            panel = panel.child(div().text_xs().child(tr_message(locale, &state.message)));
        }
        if !state.history.is_empty() {
            let mut history = div().flex().flex_wrap().gap_1();
            for (revision, device) in state.history.iter().cloned() {
                history = history.child(
                    native_components::compact_action(
                        format!("lead-settings-revision-{revision}"),
                        format!("v{revision} · {device}"),
                        idle,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.run_lead_settings(LeadSettingsAction::Review(Some(revision)), cx)
                    })),
                );
            }
            panel = panel.child(history);
        }
        let Some(review) = state.review() else {
            return panel;
        };
        panel = panel.child(muted(state.version(locale)));
        if review["hasLead"] != true {
            panel = panel.child(muted(tr(locale, "This computer has no lead yet, so only the settings of the group chat are compared.")));
        }
        let items = state.items();
        if items.is_empty() {
            return panel.child(muted(tr(locale, "Everything is the same on both sides.")));
        }
        for item in items {
            panel = panel.child(self.lead_setting(item, idle, cx));
        }
        if state.shows_text() {
            panel = panel.child(self.lead_text_review(idle, cx));
        }
        let ready = self.lead_settings_ready(cx);
        panel
            .child(muted(tr(locale, "Only these settings change. A running answer ends first, and the lead reads new instructions with your next message.")))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.lead_action("lead-settings-apply", &tr(locale, "Apply Locally"), ready, || LeadSettingsAction::Apply(false), cx))
                .child(self.lead_action("lead-settings-publish", &tr(locale, "Apply and Upload"), ready, || LeadSettingsAction::Apply(true), cx)))
    }

    fn lead_setting(&self, item: &Value, idle: bool, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.lead_settings.state;
        let id = item["id"].as_str().unwrap_or_default().to_owned();
        let not_shared = item["change"] == "notShared";
        let changed = match item["change"].as_str() {
            Some("notShared") => tr(locale, "It was not uploaded yet."),
            Some("here") => tr(locale, "Changed on this computer."),
            Some("elsewhere") => tr(locale, "Changed on another computer."),
            _ => tr(locale, "Both sides differ. Choose what to keep."),
        };
        let side = |side: Side, title: String, value: String, cx: &mut Context<Self>| {
            let chosen = state.choice(&id) == Some(side);
            let key = id.clone();
            let name = format!("lead-settings-{id}-{}", side.name());
            let button = native_components::choice_button(name.clone(), title, chosen, idle)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.lead_settings.state.choose(&key, side);
                    cx.notify();
                }));
            div().flex_1().min_w_0().flex().flex_col().gap_1()
                .child(div().flex().child(painted(name, idle, button)))
                .child(div().text_xs().child(value))
        };
        let there = if not_shared {
            (tr(locale, "Do Not Upload"), tr(locale, "Not On The Server"))
        } else {
            (tr(locale, "Use The Server"), value_text(locale, item, Side::Shared))
        };
        let mut row = div().w_full().flex().flex_col().gap_1().p_2()
            .rounded_md().border_1().border_color(rgb(BORDER))
            .child(div().text_sm().child(label(locale, &id)))
            .child(div().text_xs().text_color(rgb(MUTED)).child(changed))
            .child(div().flex().gap_3()
                .child(side(Side::Local, tr(locale, "Keep This Computer"), value_text(locale, item, Side::Local), cx))
                .child(side(Side::Shared, there.0, there.1, cx)));
        let in_use = agent_text(locale, &state.review().map_or(Value::Null, |review| review["agent"]["inUse"].clone()));
        if let Some(note) = note(locale, item, &in_use) {
            row = row.child(div().text_xs().text_color(rgb(MUTED)).child(note));
        }
        if state.needs_confirmation(item) {
            let text = if id == "purpose" {
                tr(locale, "Replace The Instructions On This Computer")
            } else {
                tr(locale, "Let The Lead Start Workers Without Asking")
            };
            let name = format!("lead-settings-confirm-{id}");
            let checked = state.confirmed(&id);
            let confirm = Checkbox::new(name.clone())
                .label(text)
                .checked(checked)
                .disabled(!idle)
                .on_change(cx.listener(move |view, on: &bool, _, cx| {
                    view.lead_settings.state.confirm(&id, *on);
                    cx.notify();
                }));
            row = row.child(div().flex().child(painted(name, idle, confirm)));
        }
        row
    }

    /// The whole text that would be uploaded, with what may not belong there.
    fn lead_text_review(&self, idle: bool, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.lead_settings.state;
        let checked = self
            .lead_text(cx)
            .is_some_and(|text| state.was_checked(&text));
        let mut panel = div().w_full().flex().flex_col().gap_1().p_2()
            .rounded_md().border_1().border_color(rgb(BORDER))
            .child(div().text_sm().child(tr(locale, "Text To Upload")))
            .child(div().text_xs().child(tr(locale, "Your server and its backups can read this text.")))
            .children(self.lead_settings.text.clone());
        if checked {
            for finding in state.findings(locale) {
                panel = panel.child(div().text_xs().text_color(rgb(AGENT_WAITING)).child(finding));
            }
        } else {
            panel = panel
                .child(div().text_xs().child(tr(locale, "The text changed. Check it before you go on.")))
                .child(div().flex().child(self.lead_action("lead-settings-check", &tr(locale, "Check The Text"), idle, || LeadSettingsAction::Check, cx)));
        }
        if state.was_only_a_note() {
            panel = panel.child(div().text_xs().child(tr(locale, "These instructions were only a note on this computer so far. Uploading them also gives them to the Agent.")));
        }
        panel.child(
            Checkbox::new("lead-settings-share")
                .label(tr(locale, "Upload These Instructions"))
                .checked(state.shares_text())
                .disabled(!idle || !checked)
                .on_change(cx.listener(|view, on: &bool, _, cx| {
                    view.lead_settings.state.share_text(*on);
                    cx.notify();
                })),
        )
    }
}
