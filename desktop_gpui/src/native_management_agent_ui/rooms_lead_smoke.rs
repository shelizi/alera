//! Steps of the group chat test about the Agent and the model of its lead.
use super::{
    model_menu_parts::{Choose, Rc},
    rooms_lead_model::*,
    rooms_smoke::*,
    *,
};
use alera_gpui_desktop::management_rooms::RoomTarget;
use gpui::{size, Keystroke};

pub(super) const LEAD_STEPS: usize = 9;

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
                check(
                    panel.lead_context_ring().is_some(),
                    "the lead does not show how full its context is",
                );
                panel.rooms.target = Some(RoomTarget {
                    bot: true,
                    id: "b".into(),
                    name: "Other".into(),
                });
                check(
                    panel.lead_pill(cx).is_none(),
                    "someone else shows the pill of the lead",
                );
                check(
                    panel.lead_context_ring().is_none(),
                    "someone else shows the context of the lead",
                );
                panel.clear_recipient();
                panel.reply_to("m3", cx);
                check(
                    panel.rooms.reply.is_some() && panel.lead_pill(cx).is_none(),
                    "a reply to a worker shows the pill of the lead",
                );
                panel.reply_to("m1", cx);
                check(
                    panel.rooms.target.as_ref().is_some_and(|to| to.bot),
                    "a reply to an own message forgot whom it was for",
                );
                panel.reply_to("m2", cx);
                check(
                    panel.lead_pill(cx).is_some(),
                    "a reply to the lead hides the pill",
                );
                // Whoever is gone cannot be told anything.
                let mut gone = panel.rooms.page.clone();
                gone.reachable.clear();
                panel.show_page(gone);
                panel.reply_to("m4", cx);
                check(
                    panel.rooms.reply.is_some() && panel.lead_answers(),
                    "the lead does not take over for a worker that is gone",
                );
                panel.clear_recipient();
                cx.notify();
            });
        }
        1 => page.update(cx, |panel, cx| {
            let draft = panel.room_draft().unwrap().clone();
            draft.update(cx, |input, cx| input.set_query("half", cx));
            panel.set_lead_menu(true, cx);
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
                check(panel.rooms.lead_menu, "a poll closed the menu");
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
                for (stop, option) in [(0, "other"), (1, "effort")] {
                    panel.effort_drag = Some(("effort".into(), stop));
                    panel.drop_effort(&choose, option, &values, 1, cx);
                    check(!panel.rooms.busy, "the slider changed the wrong thing");
                }
                panel.switch_lead_agent("claude".into(), cx);
                check(!panel.rooms.busy, "the same Agent was chosen again");
                panel.switch_lead_agent("codex".into(), cx);
                check(panel.rooms.busy, "the Agent was not switched");
                check(!panel.rooms.lead_menu, "the menu stayed open");
            });
        }
        5 => page.update(cx, |panel, cx| {
            check(
                panel.rooms.error == Some(NOT_CHANGED),
                "the refused switch is not shown",
            );
            let provider = panel.known_lead().unwrap().provider.as_deref();
            check(provider == Some("claude"), "a refused switch looks done");
            panel.set_lead_menu(true, cx);
            // One change at a time: two answers could come in any order.
            let values = ["low".to_owned(), "high".to_owned()];
            let choose: Choose = Rc::new(NativeManagementPanel::set_lead_option);
            panel.effort_drag = Some(("effort".into(), 0));
            panel.drop_effort(&choose, "effort", &values, 1, cx);
            check(panel.rooms.busy, "the slider changed nothing");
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
            // The group chat sets up a lead by itself.
            poll(panel, Value::Null, cx);
            check(
                panel.rooms.lead_missing && panel.lead_pill(cx).is_some(),
                "a missing lead is not set up",
            );
            let state = panel.rooms.state.as_mut().unwrap();
            state.lead_missing = Some(vec![
                json!({"provider":"claude","problem":"broken","program":"claude","command":"npm install -g claude"}),
                json!({"provider":"codex","problem":"missing","program":"codex","command":"npm install -g codex"}),
            ]);
            check(
                panel.lead_missing_lines().len() == 4 && panel.lead_missing_note(cx).is_some(),
                "nothing says why there is no lead",
            );
            // A look by hand: it says so, ends, and leaves the reasons.
            panel.rooms.state.as_mut().unwrap().features.push("ensureLead".into());
            panel.check_lead_again(cx);
            check(panel.checks_lead(), "nothing says that it is checked");
            panel.rooms.state.as_mut().unwrap().lead_missing = None;
            check(
                panel.lead_missing_lines().len() == 4,
                "the reasons vanish while it is checked",
            );
            let old = json!({"provider":"claude","problem":"outdated","program":"claude",
                "found":"1.0.0","needed":"2.0.0","command":"claude update"});
            let answer = |looking: bool| json!({"lead":null,"missing":{"looking":looking,"problems":[old]}});
            panel.take_lead_check(&answer(true), false);
            check(panel.checks_lead(), "it gives up while the Host looks");
            panel.take_lead_check(&answer(false), true);
            check(
                !panel.checks_lead() && panel.lead_missing_lines().len() == 3,
                "the check does not end with what it found",
            );
            panel.rooms.state.as_mut().unwrap().features.pop();
            panel.take_lead_agents(vec!["pi".into(), "codex".into()], cx);
            check(panel.rooms.busy, "the lead was not created");
        }),
        7 => page.update(cx, |panel, cx| {
            check(
                panel.rooms.error == Some(NOT_CHANGED),
                "the refused lead is not shown",
            );
            poll(panel, Value::Null, cx);
            check(!panel.rooms.lead_missing, "the lead is created in a loop");
            let request = panel.lead_with("codex");
            check(
                request["name"] == "Lead" && request["instructions"] != "",
                "a new lead lacks its defaults",
            );
            let mut archived = lead("Boss");
            archived["archived"] = json!(true);
            poll(panel, archived, cx);
            check(!panel.rooms.busy, "an archived lead came back by itself");
            check(
                panel.lead_pill(cx).is_some(),
                "an archived lead has no pill",
            );
            panel.switch_lead_agent("claude".into(), cx);
            check(panel.rooms.busy, "an archived lead cannot come back");
        }),
        _ => page.update(cx, |panel, cx| {
            // An older Host switches the Agent and nothing else.
            let mut older = lead("Boss");
            older["choosesModel"] = Value::Null;
            poll(panel, older, cx);
            panel.set_lead_menu(true, cx);
            check(panel.lead_pill(cx).is_some(), "an older Host has no pill");
            check(
                panel.no_lead_models(cx).is_none(),
                "an older Host promises models",
            );
            panel.open_room(None, cx);
            check(!panel.rooms.lead_menu, "the menu outlived the room");
        }),
    }
    window.draw(cx).clear(cx);
    failures
}
