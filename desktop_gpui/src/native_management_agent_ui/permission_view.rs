//! A question of the Agent, in the place where the answer is expected: it
//! replaces the composer until a person decides. The draft stays.
use super::*;
use gpui_kit::component::button::Button;

/// The command a person is asked about, exactly as it will run.
fn exact_command<'a>(tool_call: &'a Value, title: &str) -> Option<&'a str> {
    tool_call["rawInput"]["command"]
        .as_str()
        .filter(|command| !command.trim().is_empty() && command.trim() != title.trim())
}

/// Whether one answer may be given. The Host decides which options it could
/// verify; everything else stays disabled.
pub(super) fn selectable(review: &Value, option: &Value) -> bool {
    matches!(
        option["kind"].as_str(),
        Some("allow_once" | "reject_once" | "allow_always" | "reject_always")
    ) && review["selectableOptionIds"].as_array().is_some_and(|ids| {
        option["optionId"].is_string() && ids.iter().any(|id| *id == option["optionId"])
    })
}

/// Why an answer is off and what to do about it, if one is.
pub(super) fn problem(review: &Value, options: &[Value]) -> Option<&'static str> {
    let once = options
        .iter()
        .any(|option| option["kind"] == "allow_once" && selectable(review, option));
    let long = "The request is too long to show, so allowing is off. Reject or cancel it, then ask the Agent for a smaller step.";
    match review["reason"].as_str() {
        Some("ready") if review_text(&review["toolCall"]).is_none() => Some(long),
        Some("ready") => None,
        Some("tooLarge") => Some(long),
        Some("invalidOptions") => Some(
            "Alera does not know some of these answers, so they are off. Pick another one or cancel.",
        ),
        Some("incompleteToolDetails") if once => Some(
            "The Agent sent only part of the details. Read them before allowing once. Allowing for good is off.",
        ),
        Some("incompleteToolDetails") => Some(
            "The details are incomplete, so allowing is off. Reject or cancel, then ask the Agent to try again.",
        ),
        _ => Some(
            "The details changed or do not match, so allowing is off. Reject or cancel, then ask the Agent to try again.",
        ),
    }
}

/// The narrowest permission leads; the order stays the one of the Agent.
fn preferred_option(options: &[Value]) -> Option<usize> {
    ["allow_once", "allow_always"]
        .iter()
        .find_map(|kind| options.iter().position(|option| option["kind"] == *kind))
}

/// A lasting answer says so, even when the Agent named it otherwise.
pub(super) fn option_name(locale: UiLocale, option: &Value) -> String {
    let (name, kind) = (field(option, "name"), field(option, "kind"));
    if kind.ends_with("_always") && !name.to_lowercase().contains("always") {
        format!("{name} ({})", management_tr(locale, &kind))
    } else {
        management_tr(locale, &name)
    }
}

/// What an Agent asks for, whole and exactly as it is.
pub(super) fn exact_text(
    id: &'static str,
    text: String,
    height: f32,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .max_h(px(height))
        .overflow_y_scroll()
        .p_2()
        .rounded_md()
        .bg(rgb(TOOLBAR))
        .font_family("JetBrains Mono")
        .text_xs()
        .child(text)
}

impl NativeManagementPanel {
    fn open_permissions(&self) -> Vec<&Value> {
        let live = &self.view["live"];
        if live["turnId"].as_str().is_none() {
            return Vec::new();
        }
        live["permissions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["submitted"] != true)
            .collect()
    }

    fn answer_permission(
        &self,
        scope: &ManagementScope,
        key: &str,
        option: Option<String>,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static + use<> {
        let (scope, key) = (scope.clone(), key.to_owned());
        let turn = field(&self.view["live"], "turnId");
        let owner = cx.entity().downgrade();
        move |_, _, cx| {
            let answer = json!({"turnId":turn,"permissionKey":key,"optionId":option});
            let _ = owner.update(cx, |panel, cx| {
                panel.scoped(scope.clone(), "permission", answer, cx);
            });
        }
    }

    pub(super) fn permission_card(
        &self,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let open = self.open_permissions();
        let item = *open.first()?;
        let scope = self.view_scope()?;
        let key = field(item, "key");
        let review = &item["review"];
        let tool_call = &review["toolCall"];
        let details = review_text(tool_call);
        let fits = details.is_some();
        let offered = item["params"]["options"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let problem = problem(review, offered);
        let enabled = !self.busy && self.scope().as_ref() == Some(&scope);
        let title = tool_call["title"]
            .as_str()
            .filter(|title| !title.trim().is_empty())
            .map_or_else(|| self.t("Agent permission"), str::to_owned);
        let command = exact_command(tool_call, &title).map(str::to_owned);
        let shown = review["reason"] != "ready" || local.chat.open_reviews.contains(&key);
        let more = (open.len() > 1).then(|| format!("1/{}", open.len()));
        let muted = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let mut card = div()
            .w_full()
            .min_w_0()
            .p_3()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(icon(UiIcon::ShieldQuestion, 16., AGENT_WAITING).mt(px(2.)))
                    .child(
                        div()
                            .id("management-permission-title")
                            .flex_1()
                            .min_w_0()
                            .max_h(px(80.))
                            .overflow_y_scroll()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(title),
                    )
                    .children(more.map(muted))
                    .child(
                        icon_button(
                            "management-permission-cancel",
                            UiIcon::Close,
                            self.t("Cancel permission"),
                            false,
                        )
                        .w(px(24.))
                        .h(px(24.))
                        .disabled(!enabled)
                        .on_click(self.answer_permission(&scope, &key, None, cx)),
                    ),
            )
            .children(command.map(|command| exact_text("management-permission-command", command, 120.)));
        if let Some(problem) = problem {
            card = card.child(div().text_xs().child(self.t(problem)));
        }
        let target = key.clone();
        let chevron = if shown {
            UiIcon::ChevronDown
        } else {
            UiIcon::ChevronRight
        };
        card = card.child(
            div()
                .id("management-permission-details")
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(rgb(MUTED))
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .child(chat_text(self.locale, "Details"))
                .child(icon(chevron, 14., MUTED).flex_shrink_0())
                .on_click(cx.listener(move |panel, _, _, cx| {
                    let id = panel.selected.clone();
                    if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                        if !local.chat.open_reviews.remove(&target) {
                            // Only the current requests matter.
                            local.chat.open_reviews.clear();
                            local.chat.open_reviews.insert(target.clone());
                        }
                    }
                    cx.notify();
                })),
        );
        if shown {
            if review["source"] == "sameTurnToolUpdate" {
                card = card.child(muted(self.t("Details matched to this turn's tool call.")));
            }
            let text =
                details
                .unwrap_or_else(|| self.t("Request details truncated; cancel this request"));
            card = card.child(exact_text("management-permission-review", text, 200.));
        }
        let options = item["params"]["options"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let preferred = preferred_option(options);
        let mut buttons = div().flex().flex_wrap().gap_2();
        for (index, option) in options.iter().enumerate() {
            let id = field(option, "optionId");
            // Rejecting needs no details.
            let readable = fits || field(option, "kind").starts_with("reject");
            let usable = enabled && readable && selectable(review, option);
            buttons = buttons.child(
                Button::new(gpui::SharedString::from(format!(
                    "management-permission-{key}-{id}"
                )))
                .small()
                .tooltip(self.t(&field(option, "kind")))
                .disabled(!usable)
                .map(|button| {
                    let name = option_name(self.locale, option);
                    if preferred == Some(index) && usable {
                        button
                            .primary()
                            .bg(rgb(TEXT))
                            .child(div().text_color(rgb(BG)).child(name))
                    } else {
                        button.outline().label(name)
                    }
                })
                .on_click(self.answer_permission(&scope, &key, Some(id), cx)),
            );
        }
        Some(card.child(buttons))
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_permissions_only_offer_verified_answers() {
    let review = json!({"selectableOptionIds":["yes","odd"]});
    let option = |id: &str, kind: &str| json!({"optionId":id,"kind":kind});
    assert!(selectable(&review, &option("yes", "allow_once")));
    assert!(!selectable(&review, &option("no", "reject_once")));
    assert!(!selectable(&review, &option("odd", "something_new")));
    assert!(!selectable(&json!({}), &option("yes", "allow_once")));
    assert!(!selectable(
        &json!({"selectableOptionIds":[null]}),
        &json!({"kind":"allow_once"})
    ));
    assert_eq!(
        option_name(
            UiLocale::TraditionalChinese,
            &json!({"name":"Reject","kind":"reject_once"})
        ),
        "拒絕",
    );
    assert_eq!(
        option_name(
            UiLocale::TraditionalChinese,
            &json!({"name":"Allow Once","kind":"allow_once"})
        ),
        "允許一次",
    );
    let options = [
        option("a", "allow_always"),
        option("b", "reject_once"),
        option("c", "allow_once"),
    ];
    assert_eq!(preferred_option(&options), Some(2));
    assert_eq!(preferred_option(&options[..2]), Some(0));
    assert_eq!(preferred_option(&options[1..2]), None);
    let named = |name: &str, kind: &str| {
        let option = json!({"name":name,"kind":kind});
        option_name(UiLocale::TraditionalChinese, &option)
    };
    assert_eq!(named("Yes", "allow_always"), "Yes (永久允許)");
    assert_eq!(named("Always Allow", "allow_always"), "Always Allow");
    assert_eq!(named("Yes", "allow_once"), "Yes");
    let call = json!({"rawInput":{"command":"rm -rf build"}});
    assert_eq!(exact_command(&call, "Clean up"), Some("rm -rf build"));
    assert_eq!(exact_command(&call, "rm -rf build "), None);
    assert_eq!(exact_command(&json!({}), "x"), None);
    let partial = json!({"reason":"incompleteToolDetails","selectableOptionIds":["a"]});
    let once = [option("a", "allow_once")];
    assert!(problem(&partial, &once).is_some_and(|line| line.contains("before allowing once")));
    assert!(problem(&partial, &[]).is_some_and(|line| line.contains("allowing is off")));
    assert_eq!(problem(&json!({"reason":"ready","toolCall":{}}), &once), None);
}
