//! The Agent a question card of the group chat is about, the words a press of
//! the user types there, and what became of them.
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomQuestionAgent {
    pub project_name: String,
    pub workspace_id: String,
    pub workspace_name: String,
    pub tab_id: String,
    pub title: String,
    /// Shown completely and sent exactly as it is.
    pub send: Option<String>,
    pub sent: Option<RoomSentWords>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomSentWords {
    pub state: RoomSentState,
    /// A sentence of the Host.
    pub problem: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomSentState {
    Sending,
    Sent,
    Pasted,
    Failed,
    Unknown,
}

impl RoomSentState {
    /// Only says that the words left, never that they had any effect.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Sending => "Card Words Sending",
            Self::Sent => "Card Words Sent",
            Self::Pasted => "Pasted, not sent yet.",
            Self::Failed => "The words were not sent.",
            Self::Unknown => {
                "It is not known whether the words arrived. Open the Terminal to look."
            }
        }
    }
}

impl RoomQuestionAgent {
    /// None without a Terminal, which an older Host does not name.
    pub fn read(value: &Value) -> Option<Self> {
        let text = |value: &Value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let sent = &value["sent"];
        Some(Self {
            project_name: text(&value["projectName"]).unwrap_or_default(),
            workspace_id: text(&value["workspaceId"])?,
            workspace_name: text(&value["workspaceName"]).unwrap_or_default(),
            tab_id: text(&value["tabId"])?,
            title: text(&value["title"]).unwrap_or_default(),
            send: text(&value["send"]),
            sent: sent.is_object().then(|| RoomSentWords {
                state: match sent["state"].as_str() {
                    Some("sending") => RoomSentState::Sending,
                    Some("sent") => RoomSentState::Sent,
                    Some("pasted") => RoomSentState::Pasted,
                    Some("failed") => RoomSentState::Failed,
                    _ => RoomSentState::Unknown,
                },
                problem: text(&sent["problem"]),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_send_button_of_an_open_card_makes_a_press() {
        let message = json!({"sequence":1,"id":"q","author":"bot","authorName":"Lead","projectId":"p",
            "text":"Push?","question":{"open":true,"answers":null,"own":null,
            "confirm":{"affects":"main"},
            "items":[{"question":"Push?","options":[{"label":"Agree"},{"label":"Don't"}]}],
            "agent":{"workspaceId":"w","tabId":"t","send":"Yes."}}});
        let asked = crate::management_rooms::RoomMessage::read(&message)
            .and_then(|message| message.question)
            .unwrap();
        let press = json!({"messageId":"m","questionId":"q","tabId":"t","text":"Yes."});
        assert_eq!(asked.send_request("q", "m"), Some(press));
        let mut closed = asked.clone();
        closed.open = false;
        assert_eq!(closed.send_request("q", "m"), None);
    }

    #[test]
    fn a_card_names_its_agent_and_keeps_the_words_exactly() {
        let mut value = json!({"workspaceId":"w","tabId":"t","title":"Codex",
            "send":"Yes, push it.\nThen stop."});
        let agent = RoomQuestionAgent::read(&value).unwrap();
        assert_eq!(agent.send.as_deref(), Some("Yes, push it.\nThen stop."));
        assert_eq!(agent.sent, None);
        value["sent"] = json!({"state":"failed","problem":"This Terminal was closed."});
        let sent = RoomQuestionAgent::read(&value).unwrap().sent.unwrap();
        assert_eq!(sent.state, RoomSentState::Failed);
        value["sent"] = json!({"state":"something new"});
        let sent = RoomQuestionAgent::read(&value).unwrap().sent.unwrap();
        assert_eq!(sent.state, RoomSentState::Unknown);
        value["sent"] = json!({"state":"pasted"});
        let sent = RoomQuestionAgent::read(&value).unwrap().sent.unwrap();
        assert_eq!(sent.state, RoomSentState::Pasted);
        assert_eq!(RoomQuestionAgent::read(&Value::Null), None);
    }
}
