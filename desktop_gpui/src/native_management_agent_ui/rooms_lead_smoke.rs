//! Steps of the group chat test about the Agent and the model of its lead.
use super::{
    model_menu_parts::{Choose, Rc},
    rooms_lead_model::*,
    rooms_smoke::*,
    *,
};
use alera_gpui_desktop::management_rooms::RoomTarget;
use gpui::{size, Keystroke};

pub(super) const LEAD_STEPS: usize = 11;

/// What an Agent with many models reports.
fn options(provider: &str) -> LeadOptions {
    let models = (1..=12).map(|n| json!({"value":format!("m{n}"),"name":format!("Model {n}")}));
    let answer = json!([
        {"id":"model","category":"model","name":"Model","currentValue":"m2",
            "options":models.collect::<Vec<_>>()},
        {"id":"mode","category":"mode","name":"Mode","currentValue":"ask",
            "options":[{"value":"ask","name":"Ask"}]},
        {"id":"effort","category":"thought_level","name":"Effort","currentValue":"high",
            "options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]);
    let mut known = LeadOptions::default();
    known.provider = Some(provider.into());
    known.options = answer.as_array().unwrap().clone();
    known.answered = true;
    known.current = true;
    known
}

fn typed(text: &str, window: &mut Window, cx: &mut gpui::App) {
    for key in text.chars() {
        let stroke = Keystroke {
            key: key.to_string(),
            key_char: Some(key.to_string()),
            ..Default::default()
        };
        window.dispatch_keystroke(stroke, cx);
    }
}

pub(super) fn lead_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let mut check = |ok: bool, name: &'static str| {
        if !ok {
            failures.push(name);
        }
    };
    match step {
        // Everything has to fit the narrow dock too.
        0 => {
            window.resize(size(px(360.), px(760.)));
            page.update(cx, |panel, cx| {
                panel.expanded = false;
                panel.open_room(Some(String::new()), cx);
                panel.rooms.loaded = true;
                panel.show_page(sample_page("accepted"));
                panel.clear_recipient();
                panel.rooms.error = None;
                poll(panel, lead("Boss"), cx);
                check(panel.lead_pill(cx).is_some(), "the lead has no pill");
                panel.rooms.target = Some(RoomTarget {
                    bot: true,
                    id: "b".into(),
                    name: "Other".into(),
                });
                check(
                    panel.lead_pill(cx).is_none(),
                    "someone else shows the pill of the lead",
                );
                panel.clear_recipient();
                panel.rooms.reply = Some(("m2".into(), "text".into(), "p".into()));
                check(panel.lead_pill(cx).is_none(), "a reply shows the pill");
                panel.clear_recipient();
                cx.notify();
            });
        }
        1 => page.update(cx, |panel, cx| {
            let draft = panel.room_draft().unwrap().clone();
            draft.update(cx, |input, cx| input.set_query("half", cx));
            panel.set_lead_menu(LeadMenu::Pill, true, cx);
            check(
                panel.rooms.lead_options.loading,
                "the models are not looked for",
            );
        }),
        2 => {
            page.update(cx, |panel, cx| {
                // This Host does not exist.
                check(
                    panel.rooms.lead_options.failed && !panel.rooms.lead_options.loading,
                    "models that cannot be loaded are not reported",
                );
                panel.rooms.lead_options = options("claude");
                panel.rooms.lead_agents = Some(vec!["claude".into(), "codex".into()]);
                cx.notify();
            });
            let search = page.read(cx).model_search.clone();
            window.focus(&search.read(cx).focus_handle(cx), cx);
        }
        3 => typed("1", window, cx),
        4 => {
            window.resize(size(px(960.), px(760.)));
            page.update(cx, |panel, cx| {
                check(
                    panel.model_search.read(cx).query() == "1",
                    "the search takes no text",
                );
                let mut renamed = lead("Chief");
                renamed["modelName"] = json!("Model 3");
                poll(panel, renamed, cx);
                check(
                    panel.rooms.lead_menu == Some(LeadMenu::Pill),
                    "a poll closed the menu",
                );
                check(
                    panel.model_search.read(cx).query() == "1",
                    "a poll dropped the search",
                );
                check(
                    !panel.rooms.lead_options.options.is_empty(),
                    "a poll dropped the models",
                );
                let draft = panel.room_draft().unwrap().read(cx);
                check(draft.query() == "half", "a poll replaced the message");
                let values = ["low".to_owned(), "high".to_owned()];
                let choose: Choose = Rc::new(NativeManagementPanel::set_lead_option);
                for (stop, option, changes) in [
                    (0, "other", false),
                    (1, "effort", false),
                    (0, "effort", true),
                ] {
                    panel.effort_drag = Some(("effort".into(), stop));
                    panel.drop_effort(&choose, option, &values, 1, cx);
                    check(
                        panel.rooms.busy == changes,
                        "the slider changed the wrong thing",
                    );
                }
                panel.rooms.busy = false;
                panel.switch_lead_agent("claude".into(), cx);
                check(!panel.rooms.busy, "the same Agent was chosen again");
                panel.switch_lead_agent("codex".into(), cx);
                check(panel.rooms.busy, "the Agent was not switched");
                check(panel.rooms.lead_menu.is_none(), "the menu stayed open");
            });
        }
        5 => page.update(cx, |panel, cx| {
            check(
                panel.rooms.error == Some(NOT_CHANGED),
                "the refused switch is not shown",
            );
            let provider = panel.known_lead().unwrap().provider.as_deref();
            check(provider == Some("claude"), "a refused switch looks done");
            panel.set_lead_menu(LeadMenu::Pill, true, cx);
            panel.set_lead_option("model".into(), "m1".into(), cx);
            check(panel.rooms.busy, "the model was not changed");
        }),
        6 => page.update(cx, |panel, cx| {
            check(
                panel
                    .rooms
                    .error
                    .is_some_and(|error| error.starts_with("The model could not be changed")),
                "the refused model is not shown",
            );
            let draft = panel.room_draft().unwrap().read(cx);
            check(draft.query() == "half", "a refused change lost the message");
            panel.toggle_lead_form(cx);
            panel.set_lead_menu(LeadMenu::FormAgent, true, cx);
        }),
        7 => page.update(cx, |panel, cx| {
            panel.rooms.lead_agents = Some(vec!["claude".into(), "codex".into(), "pi".into()]);
            check(
                panel.rooms.lead_menu == Some(LeadMenu::FormAgent),
                "the Agent list closed by itself",
            );
            cx.notify();
        }),
        8 => page.update(cx, |panel, cx| {
            panel.choose_form_agent("codex".into(), cx);
            check(
                panel.rooms.lead_menu.is_none(),
                "the Agent list stayed open",
            );
            let form = panel.rooms.lead_form.as_ref().unwrap();
            check(
                form.provider.as_deref() == Some("codex"),
                "the Agent was not chosen",
            );
            // The answer of an Agent the lead does not have yet.
            panel.rooms.lead_options = options("codex");
            panel.set_lead_menu(LeadMenu::FormModel, true, cx);
            check(
                panel.rooms.lead_menu == Some(LeadMenu::FormModel),
                "the model list did not open",
            );
        }),
        9 => page.update(cx, |panel, cx| {
            panel.rooms.lead_form.as_mut().unwrap().model = Some("m5".into());
            panel.set_lead_menu(LeadMenu::FormModel, false, cx);
            let request = panel.lead_request(cx).unwrap();
            check(
                request["model"] == "m5" && request["provider"] == "codex",
                "the chosen model is not saved",
            );
            panel.choose_form_agent("pi".into(), cx);
            let request = panel.lead_request(cx).unwrap();
            check(
                request.get("model").is_none(),
                "a model went to another Agent",
            );
        }),
        _ => page.update(cx, |panel, cx| {
            panel.toggle_lead_form(cx);
            // An older Host switches the Agent and nothing else.
            let mut older = lead("Boss");
            older["choosesModel"] = Value::Null;
            poll(panel, older, cx);
            panel.set_lead_menu(LeadMenu::Pill, true, cx);
            check(panel.lead_pill(cx).is_some(), "an older Host has no pill");
            check(
                panel.no_lead_models(cx).is_none(),
                "an older Host promises models",
            );
            panel.open_room(None, cx);
            check(
                panel.rooms.lead_menu.is_none(),
                "the menu outlived the room",
            );
        }),
    }
    window.draw(cx).clear(cx);
    failures
}
