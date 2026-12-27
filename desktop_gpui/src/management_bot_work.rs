//! Work a Bot handed to Agents in Terminals, as the Host reports it.
use serde_json::{json, Value};
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AssignmentState {
    Preparing,
    Running,
    NeedsInput,
    Reported,
    Accepted,
    Failed,
    Stopped,
    Lost,
    Uncertain,
    /// Reported by a newer Host.
    #[default]
    Unknown,
}

impl AssignmentState {
    pub(crate) fn read(value: &Value) -> Self {
        match value.as_str().unwrap_or_default() {
            "preparing" => Self::Preparing,
            "running" => Self::Running,
            "needsInput" => Self::NeedsInput,
            "reported" => Self::Reported,
            "accepted" => Self::Accepted,
            "failed" => Self::Failed,
            "stopped" => Self::Stopped,
            "lost" => Self::Lost,
            "uncertain" => Self::Uncertain,
            _ => Self::Unknown,
        }
    }

    /// Still counts as a worker of its Bot.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Running | Self::NeedsInput | Self::Uncertain
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Preparing => "Starting",
            Self::Running => "Working",
            Self::NeedsInput => "Needs an Answer",
            Self::Reported => "Reported, Not Checked",
            Self::Accepted => "Accepted",
            Self::Failed => "Did Not Start",
            Self::Stopped => "Stopped",
            Self::Lost => "Terminal Closed",
            Self::Uncertain | Self::Unknown => "State Unknown",
        }
    }
}

/// What an Agent does right now, as its own status says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WorkerActivity {
    Working,
    /// Shows an approval or a question.
    Waiting,
    Done,
    /// It does not say, or the Host is older.
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Assignment {
    /// Also the ID of the action that started it.
    pub id: String,
    pub title: String,
    pub state: AssignmentState,
    pub chat_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub workspace_name: String,
    pub profile_name: String,
    pub tab_id: Option<String>,
    /// The last words of the worker, which are not proof of anything.
    pub report: String,
    pub report_truncated: bool,
    pub error: Option<String>,
    pub activity: WorkerActivity,
    pub active_since: Option<String>,
    /// The Host knows no status of this Agent.
    pub silent: bool,
}

impl Assignment {
    /// Has something to do, or waits for an answer in its Terminal.
    pub fn is_busy(&self) -> bool {
        matches!(
            self.activity,
            WorkerActivity::Working | WorkerActivity::Waiting
        )
    }

    pub(crate) fn read(value: &Value) -> Option<Self> {
        let known = |key: &str| {
            let text = value[key].as_str().filter(|text| !text.is_empty());
            text.map(str::to_owned)
        };
        let text = |key: &str| known(key).unwrap_or_default();
        Some(Self {
            id: known("id")?,
            title: text("title"),
            state: AssignmentState::read(&value["state"]),
            chat_id: text("chatId"),
            project_id: text("projectId"),
            workspace_id: text("workspaceId"),
            workspace_name: text("workspaceName"),
            profile_name: text("profileName"),
            tab_id: known("tabId"),
            report: text("report").trim().to_owned(),
            report_truncated: value["reportTruncated"] == true,
            error: known("lastError"),
            activity: match value["activity"]["state"].as_str() {
                Some("working") => WorkerActivity::Working,
                Some("waiting" | "blocked") => WorkerActivity::Waiting,
                Some("done") => WorkerActivity::Done,
                _ => WorkerActivity::Unknown,
            },
            active_since: value["activity"]["since"].as_str().map(str::to_owned),
            silent: value.get("activity").is_some_and(Value::is_null),
        })
    }
}

/// The workers of one Bot and what holds it back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BotWork {
    pub bot_id: String,
    /// Newest first.
    pub assignments: Vec<Assignment>,
    /// Set while the Bot starts no workers and gets no notices.
    pub paused: Option<String>,
    /// Assignment and why its Bot was not told about it yet.
    pub waiting: Vec<(String, String)>,
}

impl BotWork {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            bot_id: value["botId"].as_str()?.to_owned(),
            assignments: value["assignments"]
                .as_array()?
                .iter()
                .filter_map(Assignment::read)
                .collect(),
            paused: value["dispatch"]["pausedReason"]
                .as_str()
                .map(str::to_owned),
            waiting: value["waitingNotices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|notice| {
                    let text = |key: &str| notice[key].as_str().map(str::to_owned);
                    Some((text("assignmentId")?, text("blockedReason")?))
                })
                .collect(),
        })
    }

    pub fn active(&self) -> usize {
        let active = |item: &&Assignment| item.state.is_active();
        self.assignments.iter().filter(active).count()
    }

    pub fn paused_note(&self) -> Option<&'static str> {
        Some(match self.paused.as_deref()? {
            "user" => "The user paused this Bot.",
            _ => "This Bot is paused after several workers failed in a row.",
        })
    }

    pub fn waiting_reason(&self, assignment: &str) -> Option<&str> {
        let notice = self.waiting.iter().find(|(id, _)| id == assignment)?;
        Some(&notice.1)
    }

    /// The assignment an action of `chat` started.
    pub fn of_action(&self, chat: &str, action: &str) -> Option<&Assignment> {
        self.assignments
            .iter()
            .find(|item| item.id == action && item.chat_id == chat)
    }
}

/// Reads every Bot or none, because an older Host answers for no Bot.
pub fn read_bots_work<'a>(
    request: &dyn Fn(&str, Value) -> io::Result<Value>,
    bots: impl IntoIterator<Item = &'a str>,
) -> io::Result<Vec<BotWork>> {
    bots.into_iter()
        .map(|bot| {
            BotWork::read(&request("botWork", json!({"botId":bot}))?)
                .filter(|work| work.bot_id == bot)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not the asked Bot"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(state: &str) -> Value {
        json!({"botId":"b","dispatch":{"pausedReason":"user"},
            "assignments":[{"id":"a","title":"Fix it","state":state,"chatId":"c",
                "workspaceId":"w","tabId":null,"report":" Done. \n","reportTruncated":true},
                {"title":"no ID"}],
            "waitingNotices":[{"assignmentId":"a","blockedReason":"Later."},
                {"assignmentId":"x","blockedReason":null}]})
    }

    #[test]
    fn management_bot_work_reads_workers_and_what_holds_them_back() {
        let work = BotWork::read(&reply("needsInput")).unwrap();
        assert_eq!(work.assignments.len(), 1);
        let item = work.of_action("c", "a").unwrap();
        assert_eq!(item.state, AssignmentState::NeedsInput);
        assert_eq!(item.report, "Done.");
        assert!(item.tab_id.is_none() && item.report_truncated);
        assert!(work.of_action("another chat", "a").is_none());
        assert_eq!(work.active(), 1);
        assert_eq!(work.paused_note(), Some("The user paused this Bot."));
        assert_eq!(work.waiting_reason("a"), Some("Later."));
        assert_eq!(work.waiting_reason("x"), None);
    }

    #[test]
    fn management_bot_work_never_takes_an_unknown_state_for_a_running_worker() {
        let work = BotWork::read(&reply("somethingNew")).unwrap();
        assert_eq!(work.assignments[0].state, AssignmentState::Unknown);
        assert_eq!(work.active(), 0);
        assert!(BotWork::read(&json!({"assignments":[]})).is_none());
    }

    #[test]
    fn management_bot_work_is_not_mixed_up_between_bots() {
        let answer = |_: &str, _: Value| Ok(reply("running"));
        assert_eq!(read_bots_work(&answer, ["b"]).unwrap().len(), 1);
        assert!(read_bots_work(&answer, ["b", "other"]).is_err());
    }
}
