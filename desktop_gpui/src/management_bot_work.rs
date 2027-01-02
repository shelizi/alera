//! Work a Bot handed to Agents in Terminals, as the Host reports it.
use crate::management_cache::Cache;
use crate::management_external_work::ExternalWork;
use crate::management_remote_work::{PeerControl, RemoteWork};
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

    /// Where its card is on the board, by the place in [BOARD_COLUMNS].
    pub fn column(self) -> usize {
        match self {
            Self::Preparing => 0,
            Self::Running | Self::NeedsInput | Self::Uncertain | Self::Unknown => 1,
            Self::Reported => 2,
            Self::Accepted | Self::Failed | Self::Stopped | Self::Lost => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Preparing => "Starting",
            Self::Running => "Working",
            Self::NeedsInput => "Needs an Answer",
            Self::Reported => "Reported",
            Self::Accepted => "Accepted",
            Self::Failed => "Did Not Start",
            Self::Stopped => "Stopped",
            Self::Lost => "Terminal Closed",
            Self::Uncertain | Self::Unknown => "State Unknown",
        }
    }
}

/// The evidence of work the user ends, which tells it from what was accepted
/// before the button had this name.
pub const MARKED_DONE: &str = "Marked as done by the user in Alera.";

pub const BOARD_COLUMNS: [&str; 4] = ["Queued", "In Progress", "To Check", "Done"];

/// The answer to `roomBoard`, the newest change first.
pub fn read_board(value: &Value) -> Option<Vec<Assignment>> {
    let items = value["assignments"].as_array()?;
    Some(items.iter().filter_map(Assignment::read).collect())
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

/// How far the check of a report is by the Bot that is responsible for it, or
/// by the lead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LeadCheck {
    /// Nobody checks it right now, so the user can ask for it.
    Open,
    /// The Bot will hear of it in a moment.
    Asked,
    Checking,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Assignment {
    /// Also the ID of the action that started it.
    pub id: String,
    pub title: String,
    pub state: AssignmentState,
    /// The Bot that is responsible for it, and checks the result.
    pub bot_id: String,
    /// The Bot that does it in its own chat, without a Terminal.
    pub worker_bot_id: Option<String>,
    pub accepted_by_bot: bool,
    /// What was checked.
    pub evidence: String,
    pub chat_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub workspace_instance_id: String,
    pub workspace_name: String,
    pub profile_name: String,
    pub agent_type: String,
    pub tab_id: Option<String>,
    /// The last words of the worker, which are not proof of anything.
    pub report: String,
    pub report_truncated: bool,
    pub error: Option<String>,
    pub activity: WorkerActivity,
    pub active_since: Option<String>,
    /// The Host knows no status of this Agent.
    pub silent: bool,
    pub updated_at: Option<String>,
    pub reported_at: Option<String>,
    /// The accepted work this is new progress of.
    pub continues: Option<String>,
    /// The message of the group chat with its last report.
    pub report_message: Option<String>,
    pub ended_at: Option<String>,
    /// Whether its Agent can be ended together with its tab, or opened again.
    pub can_close: bool,
    pub can_reopen: bool,
    pub approval: Option<WorkerApproval>,
    pub cache: Option<Cache>,
    /// None when it is no report, when there is no lead, and from an older
    /// Host. Then the user marks work of the user as done.
    pub lead_check: Option<LeadCheck>,
    /// Why the Bot does not hear of it now.
    pub lead_check_problem: Option<String>,
    /// Its report waits for others. The lead gets it by then at the latest.
    pub merge_until: Option<String>,
    /// Work on another computer, with its last known contact state.
    pub remote: Option<RemoteWork>,
    /// The computer that sent this assignment to the current Host.
    pub from: Option<String>,
    /// Set on the computer that does work another one asked for.
    pub peer_control: Option<PeerControl>,
    /// Set for work of an external Agent, which has no Terminal.
    pub external: Option<ExternalWork>,
    /// Set while the Agent is paused for quota or rate limit and waiting to resume.
    pub quota_pause: Option<QuotaPause>,
    /// None for an older Host.
    pub renewal: Option<crate::management_agent_renewal::Renewal>,
    /// Set when this quota-paused assignment was handed over to a replacement Agent.
    pub handed_over_to: Option<QuotaHandover>,
    /// The earlier assignment ID if this work took over after a quota pause.
    pub handed_over_from: Option<String>,
    /// Cumulative measured usage so far for an active assignment.
    pub current_usage: Option<CurrentUsage>,
}

/// Cumulative measured usage so far for an active assignment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurrentUsage {
    pub status: String,
    pub week_percent: Option<f64>,
    pub tokens: Option<i64>,
}

impl Eq for CurrentUsage {}

impl std::hash::Hash for CurrentUsage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.status.hash(state);
        self.week_percent
            .map(|v| if v == 0.0 { 0.0_f64.to_bits() } else { v.to_bits() })
            .hash(state);
        self.tokens.hash(state);
    }
}

impl CurrentUsage {
    pub fn read(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let status = obj
            .get("status")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())?
            .to_owned();
        Some(Self {
            status,
            week_percent: obj
                .get("weekPercent")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite()),
            tokens: obj.get("tokens").and_then(Value::as_i64),
        })
    }
}

/// Handover link from a quota-paused assignment to its replacement worker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct QuotaHandover {
    pub assignment_id: String,
    pub profile_name: String,
    pub agent_type: String,
    pub state: String,
}

impl QuotaHandover {
    pub fn read(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let assignment_id = obj
            .get("assignmentId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())?
            .to_owned();
        Some(Self {
            assignment_id,
            profile_name: obj
                .get("profileName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            agent_type: obj
                .get("agentType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            state: obj
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("done")
                .to_owned(),
        })
    }
}

/// Quota or rate-limit pause metadata attached to an assignment or room Agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct QuotaPause {
    pub kind: String,
    pub reason: String,
    pub resets_at: Option<String>,
    pub menu_open: bool,
}

impl QuotaPause {
    pub fn read(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        Some(Self {
            kind: obj
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("quotaExhausted")
                .to_owned(),
            reason: obj
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            resets_at: obj
                .get("resetsAt")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            menu_open: obj
                .get("menuOpen")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// Local `HH:MM` estimate when the Host knows the reset time.
    pub fn estimated_time_hh_mm(&self) -> Option<String> {
        let raw = self.resets_at.as_deref()?;
        let parsed = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
        Some(
            parsed
                .with_timezone(&chrono::Local)
                .format("%H:%M")
                .to_string(),
        )
    }
}

/// Exactly one request of an Agent that the Host can answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct WorkerApproval {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub since: Option<String>,
}

impl WorkerApproval {
    pub fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        Some(Self {
            id: Some(text("id")).filter(|id| !id.is_empty())?,
            title: text("title"),
            detail: text("detail"),
            since: value["since"].as_str().map(str::to_owned),
        })
    }
}

impl Assignment {
    /// Has something to do, or waits for an answer.
    pub fn is_busy(&self) -> bool {
        self.activity == WorkerActivity::Working || self.waits()
    }

    pub fn label(&self) -> &'static str {
        if self.state == AssignmentState::Reported {
            match (self.lead_check, self.continues.is_some()) {
                (Some(LeadCheck::Open), true) => return "New Progress, Not Checked Yet",
                (Some(LeadCheck::Open), false) => return "Not Checked Yet",
                (Some(LeadCheck::Checking), _) => return "The Lead Is Checking",
                _ => {}
            }
        }
        let by_user = self.of_user() && self.lead_check.is_none();
        match (self.state, by_user, self.continues.is_some()) {
            // Nothing starts for a Bot. It ends what it does before.
            (AssignmentState::Preparing, ..) if self.worker_bot_id.is_some() => {
                "Waiting for Its Turn"
            }
            (AssignmentState::Reported, true, true) => "New Progress After Acceptance",
            (AssignmentState::Reported, true, false) => "Not Marked as Done",
            (AssignmentState::Reported, false, true) => {
                "New Progress, Waiting for the Lead to Check"
            }
            (AssignmentState::Reported, false, false) => "Waiting for the Lead to Check",
            (AssignmentState::Accepted, ..) if self.accepted_by_bot => "Accepted by the Lead",
            (AssignmentState::Accepted, ..) if self.evidence == MARKED_DONE => "Marked as Done",
            _ => self.state.label(),
        }
    }

    /// Whether the user started or added it without a Bot, so nobody else ends
    /// it.
    pub fn of_user(&self) -> bool {
        self.bot_id == "user"
    }

    /// A report that waits for the user to press a button.
    pub fn waits_for_user(&self) -> bool {
        self.state == AssignmentState::Reported
            && match self.lead_check {
                Some(check) => check == LeadCheck::Open,
                None => self.of_user(),
            }
    }

    /// Its Bot looks at the report in the turn that runs.
    pub fn is_being_checked(&self) -> bool {
        self.state == AssignmentState::Reported && self.lead_check == Some(LeadCheck::Checking)
    }

    /// Its Bot has it now, so the user has nothing to do.
    pub fn is_checked_by_bot(&self) -> bool {
        self.state == AssignmentState::Reported && !self.waits_for_user()
    }

    /// What the lead checked before it accepted this.
    pub fn checked(&self) -> Option<&str> {
        let checked = self.state == AssignmentState::Accepted && self.accepted_by_bot;
        Some(self.evidence.as_str()).filter(|text| checked && !text.is_empty())
    }

    pub fn waits(&self) -> bool {
        let asks = self.state == AssignmentState::NeedsInput;
        self.approval.is_some()
            || self.activity == WorkerActivity::Waiting
            || asks && self.activity != WorkerActivity::Working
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
            bot_id: text("botId"),
            worker_bot_id: known("workerBotId"),
            accepted_by_bot: value["acceptedBy"] == "bot",
            evidence: text("acceptedEvidence").trim().to_owned(),
            chat_id: text("chatId"),
            project_id: text("projectId"),
            workspace_id: text("workspaceId"),
            workspace_instance_id: text("workspaceInstanceId"),
            workspace_name: text("workspaceName"),
            profile_name: text("profileName"),
            agent_type: text("agentType"),
            tab_id: known("tabId"),
            report: text("report").trim().to_owned(),
            report_truncated: value["reportTruncated"] == true,
            error: known("lastError"),
            updated_at: known("updatedAt"),
            reported_at: known("reportedAt"),
            continues: known("continues"),
            report_message: known("reportMessageId"),
            ended_at: known("endedAt"),
            can_close: value["canClose"] == true,
            can_reopen: value["canReopen"] == true,
            approval: WorkerApproval::read(&value["approval"]),
            cache: Cache::read(&value["cache"]),
            lead_check: match value["leadCheck"].as_str() {
                Some("open") => Some(LeadCheck::Open),
                Some("asked") => Some(LeadCheck::Asked),
                Some("checking") => Some(LeadCheck::Checking),
                _ => None,
            },
            lead_check_problem: known("leadCheckProblem"),
            merge_until: known("mergeUntil"),
            remote: RemoteWork::read(&value["remote"]),
            peer_control: PeerControl::read(&value["peerControl"]),
            external: ExternalWork::read(&value["external"]),
            quota_pause: QuotaPause::read(&value["quotaPause"]),
            renewal: crate::management_agent_renewal::Renewal::read(&value["renewal"]),
            handed_over_to: QuotaHandover::read(&value["handedOverTo"]),
            handed_over_from: known("handedOverFrom"),
            current_usage: CurrentUsage::read(&value["currentUsage"]),
            from: known("from"),
            activity: match value["activity"]["state"].as_str() {
                Some("working") => WorkerActivity::Working,
                Some("waiting" | "blocked") => WorkerActivity::Waiting,
                Some("done") => WorkerActivity::Done,
                _ => WorkerActivity::Unknown,
            },
            active_since: value["activity"]["since"].as_str().map(str::to_owned),
            // The state of its work says enough about a Bot.
            silent: value.get("activity").is_some_and(Value::is_null)
                && known("workerBotId").is_none(),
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

#[cfg(test)]
#[test]
fn management_room_work_has_a_place_on_the_board() {
    let item = |state: &str, more: Value| {
        let mut item = json!({"id":"a","state":state,"title":"Fix"});
        for (key, value) in more.as_object().unwrap() {
            item[key] = value.clone();
        }
        item
    };
    let columns = |states: &[&str]| {
        let items = states.iter().map(|state| item(state, json!({})));
        let board = read_board(&json!({"assignments":items.collect::<Vec<_>>()})).unwrap();
        board
            .iter()
            .map(|item| item.state.column())
            .collect::<Vec<_>>()
    };
    assert_eq!(columns(&["preparing"]), [0]);
    assert_eq!(columns(&["running", "needsInput", "uncertain"]), [1, 1, 1]);
    assert_eq!(columns(&["reported"]), [2]);
    assert_eq!(columns(&["accepted", "failed", "stopped", "lost"]), [3; 4]);
    assert!(read_board(&json!({})).is_none());

    let read = |state, more| Assignment::read(&item(state, more)).unwrap();
    // An older Host says nothing about it.
    let old = read("running", json!({}));
    assert!(!old.can_close && !old.can_reopen && old.approval.is_none() && !old.waits());
    let asked = json!({"canClose":true,"approval":{"id":"1","title":"Run tests",
        "detail":"cargo test","since":"2026-12-27T10:00:00Z"}});
    let asked = read("running", asked);
    assert!(asked.can_close && asked.waits() && asked.is_busy());
    assert_eq!(asked.approval.unwrap().detail, "cargo test");
    assert!(read("needsInput", json!({})).waits());
    let later = json!({"continues":"b"});
    assert_eq!(
        read("reported", later.clone()).label(),
        "New Progress, Waiting for the Lead to Check"
    );
    let of = |state: &str, bot: &str, by: Value, evidence: &str| {
        Assignment::read(&json!({"id":"a","state":state,"botId":bot,"acceptedBy":by,
            "acceptedEvidence":evidence}))
        .unwrap()
    };
    let label = |item: Assignment| (item.label(), item.checked().map(str::to_owned));
    assert_eq!(
        label(of("reported", "bot", Value::Null, "")),
        ("Waiting for the Lead to Check", None)
    );
    assert_eq!(
        label(of("reported", "user", Value::Null, "")),
        ("Not Marked as Done", None)
    );
    assert_eq!(
        label(of("accepted", "bot", json!("bot"), "Ran the tests")),
        ("Accepted by the Lead", Some("Ran the tests".into()))
    );
    for (bot, check, words, waits) in [
        ("user", "open", "Not Checked Yet", true),
        ("bot", "open", "Not Checked Yet", true),
        ("bot", "asked", "Waiting for the Lead to Check", false),
        ("bot", "checking", "The Lead Is Checking", false),
    ] {
        let item = Assignment::read(&json!({"id":"a","state":"reported","botId":bot,
            "leadCheck":check}))
        .unwrap();
        assert_eq!(
            (item.label(), item.waits_for_user()),
            (words, waits),
            "{bot} {check}"
        );
        assert_eq!(item.is_checked_by_bot(), !waits);
    }
    // What the user accepted before the button had another name stays.
    let before = "Accepted by the user in Alera.";
    assert_eq!(
        label(of("accepted", "bot", json!("user"), before)),
        ("Accepted", None)
    );
    assert_eq!(
        label(of("accepted", "user", json!("user"), before)),
        ("Accepted", None)
    );
    assert_eq!(
        label(of("accepted", "user", json!("user"), MARKED_DONE)),
        ("Marked as Done", None)
    );
    assert_eq!(read("accepted", later).label(), "Accepted");
    let of_bot = json!({"workerBotId":"b","activity":null});
    let of_bot = read("preparing", of_bot);
    assert_eq!(
        (of_bot.label(), of_bot.silent),
        ("Waiting for Its Turn", false)
    );
    let working = json!({"activity":{"state":"working"}});
    assert!(!read("needsInput", working).waits());
}

#[test]
fn management_bot_work_reads_remote_host_state_and_inbound_source() {
    let item = Assignment::read(&json!({
        "id":"assignment-1","state":"running","projectId":"peer:studio:app",
        "from":"Laptop","remote":{"runtimeId":"studio","hostName":"Studio",
            "projectName":"Website","title":"Fix the app","contact":"offline",
            "stopping":true,"stopProblem":"Could not stop"}
    }))
    .unwrap();
    let remote = item.remote.unwrap();
    assert_eq!(remote.host_name, "Studio");
    assert_eq!(remote.project_name, "Website");
    assert_eq!(remote.contact.as_deref(), Some("offline"));
    assert!(remote.stopping);
    assert_eq!(remote.stop_problem.as_deref(), Some("Could not stop"));
    assert_eq!(item.from.as_deref(), Some("Laptop"));
}

#[test]
fn quota_pause_parses_and_formats_local_hh_mm() {
    let parsed = QuotaPause::read(&json!({
        "kind": "quotaExhausted",
        "reason": "limit",
        "resetsAt": "2027-01-02T09:30:00Z",
        "menuOpen": true
    }))
    .unwrap();
    assert_eq!(parsed.kind, "quotaExhausted");
    assert!(parsed.menu_open);
    let hh_mm = parsed.estimated_time_hh_mm().unwrap();
    assert_eq!(hh_mm.len(), 5);
    assert_eq!(&hh_mm[2..3], ":");
    assert!(QuotaPause::read(&Value::Null).is_none());
}

#[test]
fn quota_handover_parses_on_assignment() {
    let item = Assignment::read(&json!({
        "id": "old",
        "state": "stopped",
        "handedOverTo": {
            "assignmentId": "new",
            "profileName": "Claude",
            "agentType": "claude",
            "state": "done"
        }
    }))
    .unwrap();
    let handover = item.handed_over_to.unwrap();
    assert_eq!(handover.assignment_id, "new");
    assert_eq!(handover.profile_name, "Claude");
    assert_eq!(handover.agent_type, "claude");
    assert_eq!(handover.state, "done");

    let replacement = Assignment::read(&json!({
        "id": "new",
        "state": "running",
        "handedOverFrom": "old"
    }))
    .unwrap();
    assert_eq!(replacement.handed_over_from.as_deref(), Some("old"));
    assert!(QuotaHandover::read(&json!({"assignmentId": ""})).is_none());
}
