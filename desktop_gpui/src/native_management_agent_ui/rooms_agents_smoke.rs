//! Hidden-window tests of the open Agents in the group chat: the list, naming
//! one that nobody added yet, and what comes after an accepted result.
use super::{chat_smoke::*, rooms_board::RoomPanel, rooms_tools_smoke::*, *};
use alera_gpui_desktop::{management_room_agents::read_room_agents, management_rooms::RoomPage};

fn agent(tab: &str, title: &str, kind: &str, name: &str, more: Value) -> Value {
    let mut agent = json!({"tabId":tab,"workspaceId":"w","workspaceName":"main","projectId":"p",
        "projectName":"App","title":title,"agentType":kind,"agentName":name,"state":"done",
        "link":"none"});
    for (key, value) in more.as_object().unwrap() {
        agent[key] = value.clone();
    }
    agent
}

fn agents() -> Value {
    json!({"agents":[
        agent("a", "Update the docs", "codex", "Codex", json!({"state":"working"})),
        agent("b", "Fix the login", "claude", "Claude Code", json!({"resumed":true})),
        agent("c", "Review the tests", "codex", "Codex",
            json!({"link":"followed","assignmentId":"c1","botName":"Scout"})),
        agent("d", "Old notes", "claude", "Claude Code",
            json!({"state":"closed","link":"followed","assignmentId":"d1"})),
        agent("e", "Try something", "copilot", "Copilot", json!({"problem":"hooksOff"})),
        agent("f", "Given in the chat", "codex", "Codex",
            json!({"link":"work","assignmentId":"f1"}))]})
}

fn agents_step(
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
                show_room(panel, json!({"workers":[]}), cx);
                panel.center = true;
                panel.rooms.agents.items = read_room_agents(&agents());
                check(
                    panel.joining_offers("").is_empty(),
                    "an older Host is offered Agents to add",
                );
                let room = json!({"workers":[],"features":["followAgents"]});
                take(panel, room, RoomPage::default(), cx);
                panel.show_room_panel(RoomPanel::Agents, cx);
            }
            1 => {
                check(
                    panel.room_panel() == RoomPanel::Agents,
                    "the list of Agents does not open",
                );
                let names = |wanted: &str| {
                    let offers = panel.joining_offers(wanted).into_iter();
                    offers.map(|offer| offer.target.name).collect::<Vec<_>>()
                };
                check(
                    names("") == ["Update the docs", "Fix the login"],
                    "not exactly the Agents that can be added are offered",
                );
                check(
                    names("login") == ["Fix the login"],
                    "an Agent is not found by its name",
                );
                let other_running = panel
                    .other_running_agents()
                    .into_iter()
                    .map(|agent| agent.tab_id)
                    .collect::<Vec<_>>();
                check(
                    other_running == ["a"],
                    "other running agents include idle or already-included agents",
                );
                check(
                    panel.working_summary(&[]).is_empty(),
                    "working summary counts agents outside the chat",
                );
                panel.show_room_panel(RoomPanel::Messages, cx);
                let draft = panel.room_draft().unwrap().clone();
                draft.update(cx, |draft, cx| { draft.set_query("@", cx); window.focus(&draft.focus_handle(cx), cx); });
            }
            _ => {
                if step == 2 {
                    let joins = panel.room_completion(cx).and_then(|(_, items, _)| {
                        items.iter().position(|offer| offer.join.is_some())
                    });
                    check(joins.is_some(), "nobody to add is offered after the sign");
                    panel.accept_room_completion(joins, window, cx);
                }
                check(
                    panel.rooms.join.as_ref().is_some_and(|agent| agent.tab_id == "a"),
                    "the chosen Agent will not be added",
                );
                check(
                    panel.project_of_message("") == "p",
                    "the message is not about the project of the Agent",
                );
            }
        }
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_agents_hidden_window() {
    run_steps("room-agents", 4, view("ready"), transcript(), agents_step);
}

fn accepted_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page.update(cx, |panel, cx| {
        if step == 0 {
            show_room(panel, json!({"workers":[]}), cx);
            panel.center = true;
            panel.rooms.page = RoomPage::default();
            let work = |id: &str, state: &str, more: Value| {
                let mut work = json!({"id":id,"title":"Fix the login","state":state,"projectId":"p",
                    "workspaceId":"w","workspaceName":"main","profileName":"Codex","tabId":"t",
                    "canBeTold":true});
                for (key, value) in more.as_object().unwrap() {
                    work[key] = value.clone();
                }
                work
            };
            let entry = |n: i64, id: &str, event: &str, text: &str| {
                json!({"sequence":n,"id":format!("news{n}"),"projectId":"p","author":"worker",
                    "authorId":id,"authorName":"Codex","text":text,"event":event,
                    "assignmentId":id,"createdAt":"2026-12-28T10:00:00Z"})
            };
            panel.show_page(
                RoomPage::read(&json!({"hasMore":false,
                    "assignments":[work("a", "accepted", json!({})),
                        work("b", "reported", json!({"continues":"a"}))],
                    "messages":[entry(1, "a", "reported", "**Fixed.** Tests pass."),
                        entry(2, "a", "accepted", ""),
                        entry(3, "b", "reported", "The other page is fixed as well.")]}))
                .unwrap(),
            );
        } else if panel.rooms.page.workers["b"].label() == panel.rooms.page.workers["a"].label() {
            failures.push("news after an accepted result look like the result");
        }
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_news_after_accept_hidden_window() {
    run_steps("room-accepted-news", 2, view("ready"), transcript(), accepted_step);
}
