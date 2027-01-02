//! Agents that are open somewhere, and whether the group chat hears of them.
use crate::management_bot_work::{QuotaPause, WorkerActivity};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoomAgentLink {
    #[default]
    None,
    /// The user or a Bot added it, and the user can take it out again.
    Followed,
    /// It works on something that was given to it in the chat.
    Work,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomAgent {
    pub tab_id: String,
    pub workspace_id: String,
    pub workspace: String,
    pub project_id: String,
    pub project: String,
    title: String,
    pub agent_type: String,
    pub agent: String,
    pub state: WorkerActivity,
    /// Its tab is closed. It still reports once it is resumed.
    pub closed: bool,
    /// It went on with an earlier conversation.
    resumed: bool,
    /// Why it cannot be added.
    problem: Option<String>,
    pub link: RoomAgentLink,
    pub assignment_id: Option<String>,
    /// The Bot that is told. None when only the user is.
    pub bot: Option<String>,
    /// Set while the Agent is paused for quota or rate limit and waiting to resume.
    pub quota_pause: Option<QuotaPause>,
}

/// None for an answer that is no list of Agents.
pub fn read_room_agents(value: &Value) -> Option<Vec<RoomAgent>> {
    let items = value["agents"].as_array()?;
    Some(items.iter().filter_map(RoomAgent::read).collect())
}

impl RoomAgent {
    fn read(value: &Value) -> Option<Self> {
        let known = |key: &str| {
            let text = value[key].as_str().filter(|text| !text.is_empty());
            text.map(str::to_owned)
        };
        let text = |key: &str| known(key).unwrap_or_default();
        let state = value["state"].as_str();
        Some(Self {
            tab_id: known("tabId")?,
            workspace_id: known("workspaceId")?,
            workspace: text("workspaceName"),
            project_id: text("projectId"),
            project: text("projectName"),
            title: text("title"),
            agent_type: text("agentType"),
            agent: text("agentName"),
            state: match state {
                Some("working") => WorkerActivity::Working,
                Some("waiting" | "blocked") => WorkerActivity::Waiting,
                Some("done") => WorkerActivity::Done,
                _ => WorkerActivity::Unknown,
            },
            closed: state == Some("closed"),
            resumed: value["resumed"] == true,
            problem: known("problem"),
            link: match value["link"].as_str() {
                Some("followed") => RoomAgentLink::Followed,
                Some("work") => RoomAgentLink::Work,
                _ => RoomAgentLink::None,
            },
            assignment_id: known("assignmentId"),
            bot: known("botName"),
            quota_pause: QuotaPause::read(&value["quotaPause"]),
        })
    }

    pub fn name(&self) -> &str {
        if self.title.is_empty() {
            &self.agent
        } else {
            &self.title
        }
    }

    /// What an Agent is called that neither works nor asks anything.
    pub fn quiet_label(&self) -> &'static str {
        if self.state == WorkerActivity::Done {
            "Idle"
        } else {
            "State Unknown"
        }
    }

    pub fn place(&self) -> String {
        let parts = [&self.project, &self.workspace].into_iter();
        let parts = parts.filter(|part| !part.is_empty()).cloned();
        parts.collect::<Vec<_>>().join(" / ")
    }

    pub fn in_chat(&self) -> bool {
        self.link != RoomAgentLink::None
    }

    pub fn can_join(&self) -> bool {
        !self.in_chat() && self.problem.is_none() && !self.closed
    }

    /// It went on without the work it had before, which the user should know.
    pub fn lost(&self) -> bool {
        self.resumed && !self.in_chat()
    }

    /// What it says instead of a button.
    pub fn problem_note(&self) -> Option<&'static str> {
        let problem = self.problem.as_deref().filter(|_| !self.in_chat())?;
        Some(match problem {
            "hooksOff" => {
                "Status Hooks are off for this Agent. Turn them on in Settings to add it."
            }
            _ => "This Agent reports no status, so it cannot be added.",
        })
    }

    /// Adding it twice changes nothing.
    pub fn follow_request(&self) -> Value {
        json!({"workspaceId":self.workspace_id,"tabId":self.tab_id})
    }

    /// The label of the button that adds it or takes it out, and its request.
    pub fn change(&self) -> Option<(&'static str, &'static str, Value)> {
        if self.link == RoomAgentLink::Followed {
            let id = self.assignment_id.as_ref()?;
            let request = json!({"assignmentId":id});
            return Some(("Remove from Chat", "unfollowRoomAgent", request));
        }
        self.can_join()
            .then(|| ("Add to Chat", "followRoomAgent", self.follow_request()))
    }

    pub fn failure(&self) -> &'static str {
        if self.in_chat() {
            "The Agent could not be taken out. Try again."
        } else {
            "The Agent could not be added. It may be closed."
        }
    }
}

#[cfg(test)]
#[test]
fn management_room_agents_offer_only_what_the_host_accepts() {
    let agent = |more: Value| {
        let mut agent = json!({"tabId":"t","workspaceId":"w","title":"Docs","agentName":"Codex",
            "projectName":"App","workspaceName":"main","state":"done","link":"none"});
        for (key, value) in more.as_object().unwrap() {
            agent[key] = value.clone();
        }
        read_room_agents(&json!({"agents":[agent]}))
            .unwrap()
            .remove(0)
    };
    let open = agent(json!({}));
    assert_eq!(open.quiet_label(), "Idle");
    for silent in [json!({"state":null}), json!({"state":"unknown"})] {
        assert_eq!(agent(silent).quiet_label(), "State Unknown");
    }
    assert_eq!((open.name(), open.place().as_str()), ("Docs", "App / main"));
    let (label, method, request) = open.change().unwrap();
    assert_eq!((label, method), ("Add to Chat", "followRoomAgent"));
    assert_eq!(request, json!({"workspaceId":"w","tabId":"t"}));
    assert!(!open.lost() && agent(json!({"resumed":true})).lost());

    let added = agent(json!({"resumed":true,"link":"followed","assignmentId":"a"}));
    assert_eq!(added.change().unwrap().2, json!({"assignmentId":"a"}));
    assert!(!added.lost());
    // Its tab is closed, and it can still be taken out.
    let closed = json!({"state":"closed","link":"followed","assignmentId":"a"});
    assert!(agent(closed).change().is_some());

    for more in [
        json!({"link":"work","assignmentId":"a"}),
        json!({"state":"closed"}),
        json!({"problem":"noStatus"}),
    ] {
        assert!(agent(more.clone()).change().is_none(), "{more}");
    }
    assert!(agent(json!({"problem":"hooksOff"}))
        .problem_note()
        .is_some());
    assert!(read_room_agents(&json!({})).is_none());
}
