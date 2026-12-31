//! Hidden-window test of answers in own words in the group chat.
use super::{chat_smoke::*, rooms_smoke::question_page, rooms_tools_smoke::*, *};

fn step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let room = |own: bool| json!({"workers":[],"features":if own { vec!["ownAnswers"] } else { vec![] }});
    page.update(cx, |panel, cx| {
        let mut check = |ok: bool, name| {
            if !ok {
                failures.push(name);
            }
        };
        let own = |panel: &NativeManagementPanel, cx: &gpui::App| {
            let asked = panel.rooms.page.message("ask").unwrap().question.clone().unwrap();
            panel.own_answers("ask", &asked, cx)
        };
        let write = |panel: &NativeManagementPanel, at, text: &str, cx: &mut Context<_>| {
            let field = panel.rooms.own_answers[&("ask".to_owned(), at)].field.clone();
            field.update(cx, |field, cx| field.set_query(text, cx));
        };
        match step {
            0 => {
                show_room(panel, json!({"workers":[]}), cx);
                panel.center = true;
                take(panel, room(false), question_page(json!(null)), cx);
                panel.choose_own_answer("ask", 0, window, cx);
                check(own(panel, cx) == [None, None], "an older Host is sent own words");
                take(panel, room(true), question_page(json!(null)), cx);
            }
            1 => {
                panel.choose_in_room("ask", 0, 1, cx);
                panel.choose_own_answer("ask", 0, window, cx);
                check(
                    own(panel, cx) == [Some(String::new()), None],
                    "Other field is not active",
                );
                check(
                    panel.rooms.choices["ask"][0].contains(&1),
                    "choice was cleared by Other",
                );
            }
            2 => {
                let field = &panel.rooms.own_answers[&("ask".to_owned(), 0)].field;
                check(
                    field.read(cx).focus_handle(cx).is_focused(window),
                    "the user cannot write at once",
                );
                panel.choose_in_room("ask", 1, 0, cx);
                panel.send_room_choices("ask", cx);
                check(!panel.rooms.busy, "nothing written was sent");
                write(panel, 0, "DuckDB, since we only read", cx);
            }
            3 => {
                // Another choice and back, another question, and a new page.
                panel.choose_in_room("ask", 0, 0, cx);
                check(
                    own(panel, cx)[0].as_deref() == Some("DuckDB, since we only read"),
                    "choice cleared the typed answer",
                );
                panel.show_question("ask", 1, cx);
                panel.choose_own_answer("ask", 1, window, cx);
                write(panel, 1, "And a cache", cx);
                take(panel, room(true), question_page(json!(null)), cx);
                panel.open_room(Some("q".into()), cx);
                panel.open_room(Some(String::new()), cx);
                take(panel, room(true), question_page(json!(null)), cx);
                let kept = own(panel, cx);
                check(
                    kept[0].as_deref() == Some("DuckDB, since we only read"),
                    "the words are gone",
                );
                check(panel.rooms.choices["ask"][1].contains(&0), "a choice beside it is gone");
            }
            4 => panel.show_question("ask", 2, cx),
            5 => {
                panel.send_room_choices("ask", cx);
                check(panel.rooms.busy, "the answer was not sent");
            }
            6 => {
                check(!panel.rooms.own_answers.is_empty(), "a refused answer is gone");
                let mut sent = question_page(json!([[0], [0]]));
                let asked = sent.messages[0].question.as_mut().unwrap();
                asked.own = Some(vec![
                    Some("DuckDB, since we only read".into()),
                    Some("And a cache".into()),
                ]);
                take(panel, room(true), sent, cx);
            }
            // A picture shows what the step before it left.
            _ => check(own(panel, cx)[0].is_some(), "the sent words are gone"),
        }
        cx.notify();
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_own_answer_hidden_window() {
    run_steps("room-own-answer", 8, view("ready"), transcript(), step);
}
