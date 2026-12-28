//! Hidden-window test of the model and the thinking level of a new Agent.
use super::{chat_smoke::*, rooms_smoke::sample_page, rooms_tools_smoke::*, *};
use alera_gpui_desktop::management_rooms::RoomTarget;

fn room() -> Value {
    json!({"workers":[],"start":{"workspaces":[{"id":"w","name":"main","projectId":"p","busy":false}],
        "agents":[{"id":"mine","name":"Careful Codex","agentType":"codex","saved":true,
            "choosesModel":true,"efforts":["low","medium","high","xhigh"]},
            {"id":"installed:claude","name":"Claude Code","agentType":"claude","choosesModel":true,
                "efforts":["low","medium","high","xhigh","max"]},
            {"id":"old","name":"Old","agentType":"codex"}]}})
}

fn start(panel: &mut NativeManagementPanel, id: &str, name: &str) {
    panel.clear_recipient();
    panel.rooms.target = Some(RoomTarget {
        bot: false,
        id: id.into(),
        name: name.into(),
    });
    panel.rooms.starts = true;
    panel.settle_start_place();
}

fn step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page.update(cx, |panel, cx| {
        let mut check = |ok: bool, name| {
            if !ok {
                failures.push(name);
            }
        };
        match step {
            0 => {
                show_room(panel, room(), cx);
                panel.center = true;
                start(panel, "old", "Old");
                check(
                    panel.worker_pill(cx).is_none(),
                    "an older Host is offered a choice",
                );
                start(panel, "mine", "Careful Codex");
                check(panel.worker_pill(cx).is_some(), "nothing can be chosen");
            }
            1 => {
                panel.set_worker_menu(true, cx);
                check(panel.rooms.worker.menu, "the menu did not open");
            }
            2 => {
                let models = json!({"complete":true,"models":[
                    {"id":"gpt-5.5","name":"GPT-5.5","efforts":["low","medium","high","xhigh"]},
                    {"id":"gpt-5.4-mini","name":"GPT-5.4 Mini","efforts":["low","medium"]}]});
                panel.take_worker_models(Some(&models), cx);
                panel.choose_worker_option("effort".into(), "high".into(), cx);
                check(panel.rooms.worker.menu, "a level closed the menu");
                take(panel, room(), sample_page("running"), cx);
                check(panel.rooms.worker.menu, "a poll closed the menu");
            }
            3 => {
                panel.choose_worker_option("model".into(), "gpt-5.5".into(), cx);
                check(!panel.rooms.worker.menu, "the menu stayed open");
                let choice = &panel.rooms.worker.choice;
                check(
                    choice.model.as_deref() == Some("gpt-5.5"),
                    "the model is not chosen",
                );
                check(
                    choice.effort.as_deref() == Some("high"),
                    "the level is gone",
                );
            }
            4 => {
                start(panel, "installed:claude", "Claude Code");
                check(
                    panel.rooms.worker.choice == Default::default(),
                    "another Agent keeps the choice",
                );
                panel.set_worker_menu(true, cx);
                check(
                    panel.rooms.worker.known.is_none(),
                    "it shows the models of another Agent",
                );
                let models = json!({"complete":false,"models":[{"id":"opus","name":"Opus"},
                    {"id":"sonnet","name":"Sonnet"},{"id":"haiku","name":"Haiku"}]});
                panel.take_worker_models(Some(&models), cx);
                panel.model_search.update(cx, |input, cx| {
                    input.set_query("claude-opus-5-6", cx);
                });
            }
            5 => {
                panel.choose_worker_option("model".into(), "claude-opus-5-6".into(), cx);
                let draft = panel.room_draft().cloned().unwrap();
                draft.update(cx, |input, cx| input.set_query("Fix the failing build", cx));
            }
            6 => {
                panel.send_room_message(cx);
                check(
                    panel.rooms.worker.choice == Default::default(),
                    "the next Agent gets the same choice",
                );
            }
            // A picture shows what the step before it left.
            _ => {}
        }
        cx.notify();
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_worker_model_hidden_window() {
    run_steps("room-worker-model", 8, view("ready"), transcript(), step);
}
