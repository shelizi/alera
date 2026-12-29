//! What an Agent calls its own conversation. Some take a name as the answer of
//! a Hook, so that it says the same there as in Alera. The receiver answers
//! from here at once, because an Agent waits for its Hook.
use super::{normalize_hook_event, AgentHookEvent};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Enough to tell two messages apart, and short enough for a Hook that cuts a
/// long prompt.
const COMPARED: usize = 300;

fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a prompt holds a message Alera typed. Paths of files may follow it.
pub fn holds_message(prompt: &str, message: &str) -> bool {
    let message: String = plain(message).chars().take(COMPARED).collect();
    !message.is_empty() && plain(prompt).contains(&message)
}

#[derive(Default)]
struct Names {
    /// Work it was given and may not have read, oldest first.
    next: Vec<(String, String)>,
    untold: Option<String>,
    /// Every name Alera gave. Another one was chosen by the user.
    ours: Vec<String>,
}

#[derive(Clone, Default)]
pub struct SessionNames(Arc<Mutex<HashMap<String, Names>>>);

impl SessionNames {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Names>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `before` is the name Alera gave last, which a new Host does not know.
    pub fn expect(&self, session: &str, before: Option<&str>, text: &str, title: &str) {
        let mut all = self.all();
        let names = all.entry(session.to_owned()).or_default();
        names.ours.extend(before.map(str::to_owned));
        names.next.push((text.to_owned(), title.to_owned()));
    }

    /// The work has this name now. The Agent hears it with its next prompt,
    /// unless it was told already.
    pub fn settle(&self, session: &str, before: Option<&str>, title: &str) {
        let mut all = self.all();
        let names = all.entry(session.to_owned()).or_default();
        if let Some(at) = names.next.iter().position(|(_, next)| next == title) {
            names.next.drain(..=at);
        }
        if names.ours.last().is_some_and(|last| last == title) {
            return;
        }
        names.ours.extend(before.map(str::to_owned));
        names.untold = Some(title.to_owned());
    }

    pub fn forget(&self, session: &str) {
        self.all().remove(session);
    }

    /// The body that answers this Hook, when there is a name to tell.
    pub(super) fn answer(&self, event: &AgentHookEvent) -> Option<String> {
        let name = event.event_name.as_deref().unwrap_or_default();
        let direct = event.agent_type == "claude";
        match event.agent_type.as_str() {
            "claude" if name == "UserPromptSubmit" => {}
            "opencode" | "opencode2" | "pi" => {
                let main = event.payload["agentTitleIgnore"] != true
                    && event.payload["parent_session_id"].is_null()
                    && event.payload["sessionId"].is_string();
                if !main {
                    return None;
                }
            }
            _ => return None,
        }
        let mut all = self.all();
        let names = all.get_mut(&event.terminal_session_id)?;
        // Set with /rename or at the start by the user.
        let theirs = event.payload["session_title"]
            .as_str()
            .is_some_and(|title| !title.is_empty() && !names.ours.iter().any(|ours| ours == title));
        if theirs {
            return None;
        }
        let prompt = normalize_hook_event(event, None).map(|status| status.prompt);
        let prompt = prompt.unwrap_or_default();
        let read = names
            .next
            .iter()
            .rposition(|(text, _)| holds_message(&prompt, text));
        let title = match read {
            Some(at) => {
                names.untold = None;
                names.next.drain(..=at).next_back().map(|(_, title)| title)
            }
            None => names.untold.take(),
        }?;
        names.ours.push(title.clone());
        let body = match direct {
            true => {
                json!({"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","sessionTitle":title}})
            }
            false => json!({"sessionTitle":title}),
        };
        Some(body.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn hook(agent: &str, name: &str, payload: Value) -> AgentHookEvent {
        AgentHookEvent {
            terminal_session_id: "pty".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab".into(),
            agent_type: agent.into(),
            event_name: Some(name.into()),
            payload,
        }
    }

    fn asks(prompt: &str) -> AgentHookEvent {
        let payload =
            json!({"hook_event_name":"UserPromptSubmit","session_id":"a","prompt":prompt});
        hook("claude", "UserPromptSubmit", payload)
    }

    fn told(answer: Option<String>) -> Option<String> {
        let answer: Value = serde_json::from_str(&answer?).unwrap();
        let direct = &answer["hookSpecificOutput"];
        assert!(direct.is_null() || direct["hookEventName"] == "UserPromptSubmit");
        let title = direct["sessionTitle"]
            .as_str()
            .or(answer["sessionTitle"].as_str());
        title.map(str::to_owned)
    }

    #[test]
    fn a_name_comes_with_the_message_it_belongs_to() {
        let names = SessionNames::default();
        assert_eq!(names.answer(&asks("Hi")), None);
        names.expect("pty", None, "Fix the\nlogin", "Login");
        names.expect("pty", None, "Write the notes", "Notes");
        assert_eq!(names.answer(&asks("Something else")), None);
        let stop = hook("claude", "Stop", json!({"session_id":"a"}));
        assert_eq!(names.answer(&stop), None);
        let login = asks("Fix the login\n\nC:/a.png");
        assert_eq!(told(names.answer(&login)).as_deref(), Some("Login"));
        names.settle("pty", None, "Login");
        assert_eq!(names.answer(&asks("Go on")), None, "it is told once");
        // Read in the middle of a turn, for which there is no Hook.
        names.settle("pty", Some("Login"), "Notes");
        assert_eq!(told(names.answer(&asks("Go on"))).as_deref(), Some("Notes"));
        names.settle("pty", None, "Later");
        names.forget("pty");
        assert_eq!(names.answer(&asks("Go on")), None);
    }

    #[test]
    fn a_name_of_the_user_stays() {
        let names = SessionNames::default();
        names.settle("pty", Some("Before"), "Now");
        let mut event = asks("Hi");
        event.payload["session_title"] = json!("Mine");
        assert_eq!(names.answer(&event), None);
        event.payload["session_title"] = json!("Before");
        assert_eq!(told(names.answer(&event)).as_deref(), Some("Now"));
    }

    #[test]
    fn only_the_main_conversation_of_a_plugin_is_named() {
        let names = SessionNames::default();
        for agent in ["opencode", "opencode2", "pi"] {
            names.settle("pty", None, agent);
            for payload in [
                json!({}),
                json!({"sessionId":"a","agentTitleIgnore":true}),
                json!({"sessionId":"a","parent_session_id":"b"}),
            ] {
                assert_eq!(names.answer(&hook(agent, "SessionBusy", payload)), None);
            }
            let main = hook(agent, "SessionBusy", json!({"sessionId":"a"}));
            assert_eq!(told(names.answer(&main)).as_deref(), Some(agent));
        }
        names.settle("pty", None, "Now");
        assert_eq!(
            names.answer(&hook("codex", "UserPromptSubmit", json!({"prompt":"Hi"}))),
            None
        );
    }
}
