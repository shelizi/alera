//! What an Agent still has running when it ends a turn. Only Claude Code and
//! Grok say it in the Hook of that end. Antigravity counts as working until
//! everything is done, see `normalize_dispatch`. All others say nothing, so
//! their turn counts as finished.
use serde_json::Value;

use super::AgentHookEvent;

const MAX_TASKS: usize = 50;

/// Commands that run until someone ends them. A wrong guess only means that
/// the turn is reported at once, as without this knowledge.
fn is_service(command: &str) -> bool {
    let words: Vec<_> = command
        .split_whitespace()
        .map(|word| word.trim_matches(|c| matches!(c, '"' | '\'' | ';' | '&')))
        .collect();
    words.iter().any(|word| {
        matches!(
            word.split(':').next().unwrap_or_default(),
            "dev" | "serve" | "start" | "preview" | "watch" | "--watch" | "runserver" | "http.server"
        )
    }) || words.contains(&"tail") && words.iter().any(|word| matches!(*word, "-f" | "-F" | "--follow"))
        || words.contains(&"compose") && words.contains(&"up")
}

fn has_ended(status: Option<&str>) -> bool {
    matches!(
        status,
        Some("completed" | "failed" | "killed" | "stopped" | "cancelled" | "exited" | "done")
    )
}

/// The ID and the kind of each task that will let the Agent go on by itself.
/// Empty when nothing is left, or when nobody can know.
pub fn hook_event_background_work(event: &AgentHookEvent) -> Vec<(String, String)> {
    let (tasks, wakeups) = match event.agent_type.as_str() {
        "claude" => ("background_tasks", "session_crons"),
        "grok" => ("backgroundTasks", "sessionCrons"),
        _ => return Vec::new(),
    };
    let payload = &event.payload;
    let name = event
        .event_name
        .as_deref()
        .or_else(|| payload["hook_event_name"].as_str())
        .or_else(|| payload["hookEventName"].as_str());
    // Grok also sends this event when the whole session ends.
    let closes = payload["reason"]
        .as_str()
        .is_some_and(|reason| event.agent_type == "grok" && reason != "end_turn");
    if !name.is_some_and(|name| name.eq_ignore_ascii_case("stop")) || closes {
        return Vec::new();
    }
    let list = |key: &str| payload[key].as_array().into_iter().flatten();
    let named = |item: &Value, kind: &str| {
        let id = item["id"].as_str().unwrap_or(kind);
        (id.chars().take(200).collect(), kind.chars().take(40).collect())
    };
    let running = list(tasks)
        .filter(|task| !has_ended(task["status"].as_str()))
        .filter(|task| !task["command"].as_str().is_some_and(is_service))
        .map(|task| named(task, task["type"].as_str().unwrap_or("task")));
    // One that comes again and again never means that the work is not done.
    let planned = list(wakeups)
        .filter(|wakeup| wakeup["recurring"] == false)
        .map(|wakeup| named(wakeup, "scheduled wakeup"));
    running.chain(planned).take(MAX_TASKS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn work(agent: &str, name: &str, payload: Value) -> Vec<String> {
        let event = AgentHookEvent {
            terminal_session_id: "s".into(),
            workspace_id: "w".into(),
            tab_id: "t".into(),
            agent_type: agent.into(),
            event_name: Some(name.into()),
            payload,
        };
        hook_event_background_work(&event)
            .into_iter()
            .map(|(id, kind)| format!("{id} {kind}"))
            .collect()
    }

    #[test]
    fn only_what_brings_the_agent_back_counts() {
        let shell = |id: &str, command: &str| json!({"id":id,"type":"shell","status":"running","command":command});
        let payload = json!({"background_tasks":[
            shell("a", "cargo test --workspace"),
            shell("b", "npm run dev"),
            shell("c", "pnpm dev:web --port 3000"),
            shell("d", "tail -f /var/log/syslog"),
            shell("e", "docker compose up"),
            {"id":"f","type":"subagent","status":"running","agent_type":"Explore"},
            {"id":"g","type":"shell","status":"completed","command":"make"},
            {"type":"new kind"}],
            "session_crons":[{"id":"h","schedule":"0 9 * * 1-5","recurring":true},
                {"id":"i","schedule":"30 9 28 12 *","recurring":false}]});
        assert_eq!(
            work("claude", "Stop", payload.clone()),
            ["a shell", "f subagent", "new kind new kind", "i scheduled wakeup"]
        );
        assert!(work("claude", "SubagentStop", payload.clone()).is_empty());
        assert!(work("codex", "Stop", payload).is_empty());
        assert!(work("claude", "Stop", json!({"background_tasks":null})).is_empty());
        let grok = |reason| json!({"reason":reason,
            "backgroundTasks":[shell("a", "cargo test")],"sessionCrons":[]});
        assert_eq!(work("grok", "Stop", grok("end_turn")), ["a shell"]);
        assert!(work("grok", "Stop", grok("session_end")).is_empty());
    }
}
