//! The group chat, as the Host reports it. A project only filters it.
use crate::management_agent_renewal::RenewalSettings;
use crate::management_bot_work::{Assignment, AssignmentState};
use crate::management_cache::{Cache, KeepWarm};
use crate::management_center::{ManagementAttachment, ManagementFileChange};
use crate::management_citations::{Citation, CitationState};
use crate::management_fresh_chat::FreshChat;
use crate::management_remote_work::{RemotePeer, RemoteRoom, RemoteRoomStart};
use crate::management_room_accepted::AcceptedOnCards;
use crate::management_room_agents::RoomAgent;
use crate::management_room_question_agent::RoomQuestionAgent;
use crate::management_room_waiting::{RoomQuestionEnd, RoomWaitingBot};
use crate::message_file_links::{read_file_links, FileLinks};
use crate::worktree_review::ReviewTarget;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

/// What the chat holds about one project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub project_id: String,
    pub name: String,
    pub unread: u64,
    pub read_sequence: i64,
    pub last_sequence: i64,
}

/// One ordered todo owned by the lead Bot, persisted on the Host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadTodo {
    pub id: String,
    pub order: i64,
    pub title: String,
    pub details: String,
    pub content: String,
    pub status: String,
    pub wait_for_assignment_id: Option<String>,
    pub assignment_id: Option<String>,
    pub keep_open_on_acceptance: Option<bool>,
    pub wait_title: Option<String>,
    pub wait_state: Option<String>,
    /// As the Host tells it, and None from an older one.
    pub standing: Option<String>,
    pub updated_at: Option<String>,
}

impl LeadTodo {
    pub fn read(value: &Value) -> Option<Self> {
        let content = known(value, "content");
        let raw_details = known(value, "details");
        let raw_title = known(value, "title");
        if content.is_none() && raw_details.is_none() && raw_title.is_none() {
            return None;
        }
        let content = content.or_else(|| raw_details.clone()).unwrap_or_default();
        let details = raw_details.unwrap_or_else(|| content.clone());
        let title = raw_title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| legacy_todo_title(&content));
        Some(Self {
            id: known(value, "id")?,
            order: value["order"].as_i64().unwrap_or(0),
            title,
            details,
            content,
            status: known(value, "status").unwrap_or_else(|| "pending".into()),
            wait_for_assignment_id: known(value, "waitForAssignmentId"),
            assignment_id: known(value, "assignmentId"),
            keep_open_on_acceptance: value["keepOpenOnAcceptance"].as_bool(),
            wait_title: known(value, "waitTitle"),
            wait_state: known(value, "waitState"),
            standing: known(value, "standing"),
            updated_at: known(value, "updatedAt"),
        })
    }

    pub fn tray_status(&self) -> &'static str {
        match self.status.as_str() {
            "inProgress" => "in_progress",
            "completed" => "completed",
            _ => "pending",
        }
    }

    /// Minutes since it was last changed.
    pub fn idle_minutes(&self, now: chrono::DateTime<chrono::Utc>) -> Option<i64> {
        let updated = chrono::DateTime::parse_from_rfc3339(self.updated_at.as_deref()?).ok()?;
        Some(
            (now - updated.with_timezone(&chrono::Utc))
                .num_minutes()
                .max(0),
        )
    }

    pub fn is_waiting(&self) -> bool {
        self.wait_for_assignment_id.is_some()
            && matches!(
                self.wait_state.as_deref(),
                Some("preparing" | "running" | "needsInput")
            )
    }
}

fn legacy_todo_title(content: &str) -> String {
    content
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(80)
        .collect()
}

/// The chat as a whole, with everyone who can be written to in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomState {
    /// Who gets the messages that name nobody. It may be archived.
    pub lead: Option<RoomLead>,
    /// What keeps the Host from setting up a lead, as `nativeProblem` with the
    /// `provider`. None while it still looks, and from an older Host.
    pub lead_missing: Option<Vec<Value>>,
    /// An older Host only names a Bot, whose settings are not known.
    pub can_set_lead: bool,
    pub lead_bot: Option<String>,
    pub unread: u64,
    pub read_sequence: i64,
    pub changes_announced: bool,
    pub workers: Vec<Assignment>,
    /// Other computers available for cross-Host dispatch. Empty on older Hosts.
    pub peers: Vec<RemotePeer>,
    /// Remote projects that already have group-chat work.
    pub remote_rooms: Vec<RemoteRoom>,
    /// Workers that take another instruction.
    pub reachable: Vec<String>,
    pub start: RoomStart,
    /// Whether it can tell which messages belong together.
    pub shows_relations: bool,
    /// Whether everything an Agent says shows while it works, or only its
    /// answers. None from an older Host, which knows only the latter.
    pub shows_live: Option<bool>,
    /// What the Bots are saying right now.
    pub live: Vec<RoomLive>,
    /// What this Host can do that not every one can.
    pub features: Vec<String>,
    pub fuzzy_search: bool,
    /// How long a message waits before it leaves, or 0.
    pub undo_seconds: u64,
    /// How often a Bot may be told about its Agents in one day.
    pub wakes_a_day: Option<u64>,
    /// When the lead is reminded of a report it has not checked.
    pub remind_minutes: Option<u64>,
    /// Whether finished reports wait for each other. None from an older Host.
    pub report_delay: Option<ReportDelay>,
    /// How often the lead was woken today, and for what.
    pub wakes_today: Option<(u64, Vec<(String, u64)>)>,
    /// How many Agents a Bot may have at work at once. 0 is no limit, and an
    /// older Host says nothing.
    pub worker_limit: Option<u64>,
    /// `"outline"` or `"full"`. None from an older Host.
    pub report_format: Option<String>,
    /// Whether quota-paused Agents auto-resume. None from an older Host.
    pub quota_auto_resume: Option<bool>,
    /// `"auto"` (quota-paced) or `"manual"` (strict list order). None from an
    /// older Host.
    pub dispatch_order_mode: Option<String>,
    /// Effective dispatch ranking with structured reason codes from the Host.
    pub dispatch_order_preview: Vec<DispatchOrderPreview>,
    /// `"off"`, `"askLead"`, or `"auto"`. None from an older Host.
    pub quota_handover: Option<String>,
    /// Threshold in minutes before handing over. None from an older Host.
    pub quota_handover_after_minutes: Option<u64>,
    /// Per-drive disk space reminder thresholds in GB. None from an older Host.
    pub disk_space_thresholds: Option<std::collections::BTreeMap<String, u32>>,
    /// An empty list disables lead failover. Older Hosts omit this field.
    pub lead_order: Option<Vec<alera_core::agent_order::AgentOrderEntry>>,
    /// Ordered fallback list when a worker is proposed without profileId.
    /// None from an older Host.
    pub dispatch_order: Option<Vec<alera_core::agent_order::AgentOrderEntry>>,
    pub restrict_dispatch: Option<bool>,
    /// The computer that uploaded lead settings which were not reviewed here.
    pub settings_news: Option<String>,
    pub keep_warm: Option<KeepWarm>,
    /// The newest first, each cut to its beginning.
    pub pins: Vec<RoomMessage>,
    /// What nobody answered yet, the oldest first. Empty for an older Host.
    pub questions: Vec<RoomMessage>,
    /// Bots that wait for an approval in their own chat.
    pub waiting: Vec<RoomWaitingBot>,
    /// Ordered todo items owned by the lead Bot.
    pub todos: Vec<LeadTodo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchOrderPreview {
    pub agent: String,
    pub rank: u64,
    pub list_index: u64,
    pub reason_kind: String,
    pub percent: Option<i64>,
    pub resets_in_hours: Option<i64>,
}

/// The words of a Bot since its last tool, or the tool it uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RoomLive {
    pub bot: String,
    pub name: String,
    pub text: String,
    pub tool: String,
}

impl RoomState {
    pub fn can(&self, feature: &str) -> bool {
        self.features.iter().any(|known| known == feature)
    }

    /// None from an older Host, which has a group for each project instead.
    pub fn read(value: &Value) -> Option<Self> {
        let room = value["room"].as_object().map(|_| &value["room"])?;
        let work = room["workers"].as_array()?;
        Some(Self {
            lead: RoomLead::read(&room["lead"]),
            lead_missing: room["leadMissing"]["problems"]
                .as_array()
                .filter(|_| room["lead"].is_null() && room["leadMissing"]["looking"] != true)
                .cloned(),
            can_set_lead: room.get("lead").is_some(),
            lead_bot: known(room, "leadBotId"),
            unread: room["unread"].as_u64().unwrap_or(0),
            read_sequence: room["readSequence"].as_i64().unwrap_or(0),
            changes_announced: room["changesAnnounced"] == true,
            workers: work.iter().filter_map(Assignment::read).collect(),
            peers: room["peers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|peer| {
                    Some(RemotePeer {
                        runtime_id: known(peer, "runtimeId")?,
                        name: known(peer, "name").unwrap_or_default(),
                    })
                })
                .collect(),
            remote_rooms: room["remoteProjects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|project| {
                    Some(RemoteRoom {
                        project_id: known(project, "projectId")?,
                        runtime_id: known(project, "runtimeId")?,
                        host_name: known(project, "hostName").unwrap_or_default(),
                        name: known(project, "name").unwrap_or_default(),
                    })
                })
                .collect(),
            reachable: reachable(work),
            start: RoomStart::read(&room["start"]),
            shows_relations: room["showsRelations"] == true,
            shows_live: room["liveReplies"].as_bool(),
            undo_seconds: room["undoSeconds"].as_u64().unwrap_or(0),
            wakes_a_day: room["wakesADay"].as_u64(),
            remind_minutes: room["remindMinutes"].as_u64(),
            report_delay: ReportDelay::read(&room["reportDelay"]),
            wakes_today: wakes_today(&room["wakeLog"][0]),
            worker_limit: room
                .get("workerLimit")
                .map(|limit| limit.as_u64().unwrap_or(0)),
            report_format: room
                .get("reportFormat")
                .and_then(Value::as_str)
                .filter(|value| matches!(*value, "outline" | "full"))
                .map(str::to_owned),
            quota_auto_resume: room.get("quotaAutoResume").and_then(Value::as_bool),
            dispatch_order_mode: room
                .get("dispatchOrderMode")
                .and_then(Value::as_str)
                .filter(|value| matches!(*value, "auto" | "manual"))
                .map(str::to_owned),
            dispatch_order_preview: room
                .get("dispatchOrderPreview")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            Some(DispatchOrderPreview {
                                agent: item.get("agent")?.as_str()?.to_owned(),
                                rank: item.get("rank").and_then(Value::as_u64).unwrap_or(1),
                                list_index: item
                                    .get("listIndex")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(1),
                                reason_kind: item
                                    .get("reasonKind")
                                    .and_then(Value::as_str)
                                    .unwrap_or("unknown")
                                    .to_owned(),
                                percent: item.get("percent").and_then(Value::as_i64),
                                resets_in_hours: item.get("resetsInHours").and_then(Value::as_i64),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            quota_handover: room
                .get("quotaHandover")
                .and_then(Value::as_str)
                .filter(|value| matches!(*value, "off" | "askLead" | "auto"))
                .map(str::to_owned),
            quota_handover_after_minutes: room
                .get("quotaHandoverAfterMinutes")
                .and_then(Value::as_u64),
            disk_space_thresholds: room
                .get("diskSpaceThresholds")
                .and_then(Value::as_object)
                .map(|map| {
                    map.iter()
                        .filter_map(|(k, v)| {
                            let gb = u32::try_from(v.as_u64()?).ok()?;
                            (gb > 0).then(|| (k.clone(), gb))
                        })
                        .collect()
                }),
            lead_order: room
                .get("leadOrder")
                .and_then(|value| alera_core::agent_order::parse_agent_order(value).ok()),
            dispatch_order: room
                .get("dispatchOrder")
                .and_then(|value| alera_core::agent_order::parse_agent_order(value).ok()),
            settings_news: known(&room["settingsNews"], "deviceName"),
            restrict_dispatch: room["restrictDispatch"].as_bool(),
            keep_warm: KeepWarm::read(&room["keepWarm"]),
            live: room["live"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let text = |key| known(item, key).unwrap_or_default().trim().to_owned();
                    Some(RoomLive {
                        bot: known(item, "botId")?,
                        name: text("name"),
                        text: text("text"),
                        tool: text("tool"),
                    })
                })
                .collect(),
            pins: room["pins"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(RoomMessage::read)
                .collect(),
            questions: room["questions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(RoomMessage::read)
                .filter(|message| message.question.is_some())
                .collect(),
            waiting: room["waiting"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(RoomWaitingBot::read)
                .collect(),
            todos: room["todos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(LeadTodo::read)
                .collect(),
            features: room["features"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect(),
            fuzzy_search: room["fuzzySearch"] == true,
        })
    }
}

/// The one Bot that answers for the group, whatever Agent is behind it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomLead {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub provider: Option<String>,
    pub asks_first: bool,
    pub archived: bool,
    pub chat: Option<String>,
    /// The model last used with each Agent.
    pub models: HashMap<String, String>,
    /// An older Host does not know its models.
    pub chooses_model: bool,
    /// Its Agent runs without an account, so its models say nothing.
    pub signed_out: bool,
    /// What it uses now, or from its next start on.
    pub model_name: Option<String>,
    pub effort_name: Option<String>,
    /// It answers right now, or is about to.
    pub works: bool,
    /// What its Agent expects the user to write next. Few Agents offer it.
    pub suggestion: Option<String>,
    /// The tokens `used` of the `size` of its context, once its Agent said so.
    pub usage: Value,
    /// The request it waits for, with everything that belongs to it.
    pub approval: Value,
    pub cache: Option<Cache>,
    /// None for an older Host.
    pub fresh_chat: Option<FreshChat>,
    /// None for an older Host.
    pub agent_renewal: Option<RenewalSettings>,
}

impl RoomLead {
    pub fn read(value: &Value) -> Option<Self> {
        let models = value["models"].as_object().into_iter().flatten();
        Some(Self {
            id: known(value, "id")?,
            name: known(value, "name").unwrap_or_default(),
            instructions: known(value, "instructions").unwrap_or_default(),
            provider: known(value, "provider"),
            asks_first: value["asksFirst"] == true,
            archived: value["archived"] == true,
            chat: known(value, "chatId"),
            models: models
                .filter_map(|(agent, model)| Some((agent.clone(), model.as_str()?.to_owned())))
                .collect(),
            chooses_model: value["choosesModel"] == true,
            signed_out: value["signedOut"] == true,
            model_name: known(value, "modelName"),
            effort_name: known(value, "effortName"),
            works: matches!(value["phase"].as_str(), Some("running" | "queued")),
            suggestion: known(value, "suggestion"),
            usage: value["usage"].clone(),
            approval: value["approval"].clone(),
            cache: Cache::read(&value["cache"]),
            fresh_chat: FreshChat::read(&value["freshChat"]),
            agent_renewal: RenewalSettings::read(&value["agentRenewal"]),
        })
    }
}

fn reachable(work: &[Value]) -> Vec<String> {
    work.iter()
        .filter(|item| item["canBeTold"] == true)
        .filter_map(|item| known(item, "id"))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomAuthor {
    User,
    Bot,
    Worker,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomTarget {
    /// Otherwise the ID is the one of an assignment.
    pub bot: bool,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomMessage {
    pub sequence: i64,
    pub id: String,
    /// What it is about, or empty when it is no project.
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub author: RoomAuthor,
    pub author_id: Option<String>,
    pub author_name: String,
    /// The computer that asked this Host to do the work.
    pub from: Option<String>,
    /// When the other computer saw what this tells.
    pub remote_at: Option<String>,
    /// This computer heard of it only later, because it was not connected.
    pub while_away: bool,
    pub text: String,
    pub search_matches: Vec<(usize, usize)>,
    pub reply_to: Option<String>,
    /// What happened to a worker. It may be in another state by now.
    pub event: Option<AssignmentState>,
    pub assignment_id: Option<String>,
    /// What its work was called then, when it has another name by now.
    pub work_title: Option<String>,
    pub target: Option<RoomTarget>,
    /// Every Bot it was for, `target` first. Empty when there is only one, and
    /// for an older Host.
    pub targets: Vec<RoomSent>,
    pub delivery: Option<String>,
    pub problem: Option<String>,
    pub created_at: Option<String>,
    /// The choices it offers. The text says the same.
    pub question: Option<RoomQuestions>,
    /// Who wrote the message it answers, and how that begins.
    pub quote: Option<(String, String)>,
    /// ID, author and beginning of the other messages it answers.
    pub also_answers: Vec<(String, String, String)>,
    pub attachments: Vec<ManagementAttachment>,
    /// Files the words name, which the Host has found.
    pub named_files: Vec<ManagementAttachment>,
    /// Names in the words that lead to a file. More may be found later.
    pub file_links: FileLinks,
    /// What the work behind a report did to its worktree.
    pub changes: Option<RoomChanges>,
    /// Waits a moment before it leaves, so it can still be undone.
    pub held: bool,
    /// Whether the user asked its reader to ignore it.
    pub taken_back: Option<TakenBack>,
    /// What the Host says about sending it. Absent from an older Host, and for
    /// what the Host does not have yet.
    pub outbound: Option<RoomOutbound>,
    /// How many automatic turns its Bot used today, and how many it may.
    pub wakes: Option<(u64, u64)>,
    /// An outside Agent wrote these words, so addresses in them stay text.
    pub external_agent: bool,
    /// The worktree and tab of a Terminal it offers to open.
    pub terminal: Option<(String, String)>,
    /// A worktree it offers to look at.
    pub shows: Option<ReviewTarget>,
    /// The conversation it hands over to the lead.
    pub handoff: Option<RoomHandoff>,
    /// The messages it refers to with links.
    pub citations: Vec<Citation>,
}

/// A conversation the user had handed over to the lead.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomHandoff {
    pub chat_id: String,
    pub title: String,
    pub provider: Option<String>,
    pub project_name: Option<String>,
    pub workspace_name: Option<String>,
    /// What the user wrote there last, oldest first.
    pub user_words: Vec<String>,
    /// What its Agent wrote. Nobody checked it.
    pub summary: String,
}

impl RoomHandoff {
    fn read(value: &Value) -> Option<Self> {
        let words = value["userWords"].as_array().into_iter().flatten();
        Some(Self {
            chat_id: known(value, "managementSessionId")?,
            title: known(value, "title")?,
            provider: known(value, "provider"),
            project_name: known(value, "projectName"),
            workspace_name: known(value, "workspaceName"),
            user_words: words.filter_map(Value::as_str).map(str::to_owned).collect(),
            summary: known(value, "summary")?,
        })
    }
}

/// What became of a message at one of the Bots it was for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomSent {
    pub target: RoomTarget,
    pub delivery: Option<String>,
    pub problem: Option<String>,
    pub taken_back: Option<TakenBack>,
}

/// How far taking back a message came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TakenBack {
    Requested,
    Delivered,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RoomChanges {
    pub files: Vec<ManagementFileChange>,
    /// How many are not listed.
    pub more: u64,
    /// Another Agent worked in the same worktree.
    pub shared: bool,
}

impl RoomChanges {
    fn read(value: &Value) -> Option<Self> {
        let files = value["files"].as_array()?.iter();
        let files = files.filter_map(|file| {
            Some(ManagementFileChange {
                path: known(file, "path")?,
                added: file["added"].as_u64().unwrap_or(0),
                removed: file["removed"].as_u64().unwrap_or(0),
            })
        });
        let files = files.collect::<Vec<_>>();
        (!files.is_empty()).then(|| Self {
            files,
            more: value["more"].as_u64().unwrap_or(0),
            shared: value["shared"] == true,
        })
    }
}

fn files(value: &Value) -> Vec<ManagementAttachment> {
    let rows = value.as_array().into_iter().flatten();
    rows.filter_map(ManagementAttachment::from_value).collect()
}

impl RoomMessage {
    /// Everything to show below the words, each file once.
    pub fn files(&self) -> Vec<ManagementAttachment> {
        let known = |file: &ManagementAttachment| {
            self.attachments
                .iter()
                .any(|sent| sent.path.is_some() && sent.path == file.path)
        };
        let named = self.named_files.iter().filter(|file| !known(file));
        self.attachments.iter().chain(named).cloned().collect()
    }

    pub fn confirmed(&self) -> bool {
        self.sequence != UNCONFIRMED
    }

    /// What a Bot tells an Agent, and nothing to the user.
    pub fn tells_agent(&self) -> bool {
        self.author == RoomAuthor::Bot
            && self.target.is_some()
            && self.event.is_none()
            && self.question.is_none()
    }

    pub fn mine(&self) -> bool {
        self.author == RoomAuthor::User
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomQuestion {
    pub question: String,
    pub multiple: bool,
    /// Label and description.
    pub options: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomBotCreationPreview {
    pub name: String,
    pub purpose: String,
    pub avatar: String,
    pub provider: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomQuestions {
    pub items: Vec<RoomQuestion>,
    /// The chosen positions of each question.
    pub answers: Option<Vec<BTreeSet<usize>>>,
    /// What the user wrote for each question.
    pub own: Option<Vec<Option<String>>>,
    pub open: bool,
    /// What agreeing to it changes, when it only asks for that.
    pub affects: Option<String>,
    /// What the user needs to know to decide, above the question.
    pub details: Option<String>,
    /// Frozen Bot settings rendered by a Host confirmation card.
    pub bot_creation: Option<RoomBotCreationPreview>,
    /// The Agent the card is about.
    pub agent: Option<RoomQuestionAgent>,
    /// Why it was closed without an answer.
    pub ended: Option<RoomQuestionEnd>,
    /// The stored answer message. Card answers have an ID and no text because
    /// their content is already represented by `answers` and `own`.
    /// An older Host does not tell.
    pub answered_by: Option<RoomAnsweredBy>,
    /// Where it stands and whether it only asks to agree, as the Host says.
    /// Absent from an older Host.
    pub host_state: Option<QuestionState>,
    pub host_confirmation: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomAnsweredBy {
    pub id: String,
    /// How a reply typed outside the card begins. None for a card answer or
    /// when the message was deleted.
    pub text: Option<String>,
}

impl RoomQuestions {
    fn read(value: &Value) -> Option<Self> {
        let items = value["items"].as_array()?.iter().map(|item| {
            let options = item["options"].as_array()?.iter().map(|option| {
                Some((
                    known(option, "label")?,
                    known(option, "description").unwrap_or_default(),
                ))
            });
            Some(RoomQuestion {
                question: known(item, "question")?,
                multiple: item["multiple"] == true,
                options: options.collect::<Option<_>>()?,
            })
        });
        Some(Self {
            items: items.collect::<Option<_>>()?,
            answers: serde_json::from_value(value["answers"].clone()).ok()?,
            own: serde_json::from_value(value["own"].clone()).ok()?,
            open: value["open"] == true,
            affects: known(&value["confirm"], "affects"),
            agent: RoomQuestionAgent::read(&value["agent"]),
            details: known(value, "details"),
            bot_creation: if value["confirm"]["botCreation"].is_object() {
                let preview = &value["confirm"]["botCreation"];
                if (!preview["model"].is_null() && !preview["model"].is_string())
                    || (!preview["effort"].is_null() && !preview["effort"].is_string())
                {
                    return None;
                }
                Some(RoomBotCreationPreview {
                    name: known(preview, "name")?,
                    purpose: known(preview, "purpose")?,
                    avatar: known(preview, "avatar")?,
                    provider: known(preview, "provider")?,
                    model: known(preview, "model"),
                    effort: known(preview, "effort"),
                })
            } else {
                None
            },
            ended: RoomQuestionEnd::read(&value["ended"]),
            answered_by: known(&value["answeredBy"], "id").map(|id| RoomAnsweredBy {
                id,
                text: value["answeredBy"]["text"].as_str().map(str::to_owned),
            }),
            host_state: QuestionState::read(&value["state"]),
            host_confirmation: value["confirmation"].as_bool(),
        })
    }

    /// Whether agreeing to it types words into a Terminal.
    pub fn sends_words(&self) -> bool {
        self.is_confirmation()
            && self
                .agent
                .as_ref()
                .is_some_and(|agent| agent.send.is_some())
    }

    /// The press of that button, with exactly what the card shows.
    pub fn send_request(&self, question_id: &str, message_id: &str) -> Option<Value> {
        let agent = self
            .agent
            .as_ref()
            .filter(|_| self.open && self.sends_words())?;
        Some(
            serde_json::json!({"messageId":message_id,"questionId":question_id,
            "tabId":agent.tab_id,"text":agent.send}),
        )
    }

    /// Whether the user answered it, with its card or in words.
    pub fn was_answered(&self) -> bool {
        self.state() == QuestionState::Answered
    }

    /// Whether it waits for the user.
    pub fn waits(&self) -> bool {
        self.state() == QuestionState::Waiting
    }

    /// The exact stored message sent by this card, when it is known.
    pub fn card_answer_id(&self) -> Option<&str> {
        self.answers.as_ref()?;
        self.answered_by.as_ref().map(|answer| answer.id.as_str())
    }

    /// Whether the card sent words the user typed, which can be copied and
    /// replied to like any message.
    pub fn has_typed_words(&self) -> bool {
        let mut own = self.own.iter().flatten().flatten();
        own.any(|words| !words.trim().is_empty())
    }

    /// One question with the two choices of the Host, to agree or not.
    pub fn is_confirmation(&self) -> bool {
        self.host_confirmation.unwrap_or_else(|| {
            let two = matches!(&self.items[..], [only] if only.options.len() == 2);
            two && self.affects.is_some()
        })
    }
}

fn citation(value: &Value) -> Option<Citation> {
    let said = [known(value, "authorName"), known(value, "text")];
    let said = said.into_iter().flatten().collect::<Vec<_>>().join(": ");
    Some(Citation {
        id: known(value, "messageId")?,
        state: match value["state"].as_str() {
            Some("asks") => Some(CitationState::Asks),
            Some("reported") => Some(CitationState::Reported),
            Some("checking") => Some(CitationState::Checking),
            Some("gone") => Some(CitationState::Gone),
            _ => None,
        },
        said: said.lines().next().unwrap_or_default().to_owned(),
    })
}

fn wakes(message: &Value) -> Option<(u64, u64)> {
    let wakes = &message["wakes"];
    Some((wakes["used"].as_u64()?, wakes["limit"].as_u64()?))
}

fn known(value: &Value, key: &str) -> Option<String> {
    let text = value[key].as_str().filter(|text| !text.is_empty());
    text.map(str::to_owned)
}

/// The problem of a message in this app's own sentence for its code, so that a
/// Host that words it differently is still translated.
fn problem_of(value: &Value) -> Option<String> {
    let sent = known(value, "problem")?;
    let notice = &value["problemNotice"];
    let words = notice["code"].as_str().and_then(host_sentence);
    let Some(words) = words else {
        return Some(sent);
    };
    match notice["params"]["name"].as_str() {
        Some(name) => Some(words.replace("{name}", name)),
        None if words.contains("{name}") => Some(sent),
        None => Some(words.to_owned()),
    }
}

fn host_sentence(code: &str) -> Option<&'static str> {
    static CATALOG: std::sync::OnceLock<std::collections::BTreeMap<String, String>> =
        std::sync::OnceLock::new();
    let catalog = CATALOG.get_or_init(|| {
        let text = include_str!("../../rust/alera-cli/src/terminal_host/host_notices.json");
        serde_json::from_str(text).unwrap_or_default()
    });
    catalog.get(code).map(String::as_str)
}

fn target_of(target: &Value) -> Option<RoomTarget> {
    known(target, "id").map(|id| RoomTarget {
        bot: target["kind"] == "bot",
        id,
        name: known(target, "name").unwrap_or_default(),
    })
}

fn taken_back(state: &Value) -> Option<TakenBack> {
    state.as_str().map(|state| match state {
        "delivered" => TakenBack::Delivered,
        "failed" => TakenBack::Failed,
        _ => TakenBack::Requested,
    })
}

fn sent_to(value: &Value) -> Option<RoomSent> {
    Some(RoomSent {
        target: target_of(value)?,
        delivery: known(value, "delivery"),
        problem: problem_of(value),
        taken_back: taken_back(&value["recall"]),
    })
}

impl RoomSent {
    pub fn answers(&self) -> bool {
        self.delivery.as_deref() == Some("answering") && self.problem.is_none()
    }

    pub fn delivery_label(&self) -> &'static str {
        match self.delivery.as_deref() {
            Some("answered") => "Answered",
            state => state.and_then(delivery_label).unwrap_or("State Unknown"),
        }
    }
}

fn delivery_label(state: &str) -> Option<&'static str> {
    Some(match state {
        "answered" => return None,
        "queued" => "Queued",
        "sending" => "Sending…",
        "answering" => "Working",
        "delivered" => "Delivered",
        "failed" => "Not Sent",
        "interrupted" => "Not Finished",
        "cancelled" => "Cancelled",
        _ => "State Unknown",
    })
}

impl RoomMessage {
    /// Everyone it was for, one or several.
    pub fn sent(&self) -> Vec<RoomSent> {
        if !self.targets.is_empty() {
            return self.targets.clone();
        }
        let one = self.target.clone().map(|target| RoomSent {
            target,
            delivery: self.delivery.clone(),
            problem: self.problem.clone(),
            taken_back: self.taken_back,
        });
        one.into_iter().collect()
    }

    /// Whether that is how far it came at any of them.
    pub fn is_any(&self, states: &[&str]) -> bool {
        let own = std::iter::once(&self.delivery);
        let all = own.chain(self.targets.iter().map(|each| &each.delivery));
        all.flatten().any(|state| states.contains(&state.as_str()))
    }

    /// Several Bots get along at their own pace, unless nothing differs yet.
    pub fn is_apart(&self) -> bool {
        !self.held
            && self.targets.iter().any(|each| {
                each.answers()
                    || each.delivery != self.delivery
                    || each.taken_back != self.taken_back
                    || each.problem.is_some()
            })
    }

    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            sequence: value["sequence"].as_i64()?,
            id: known(value, "id")?,
            project_id: known(value, "projectId").unwrap_or_default(),
            workspace_id: known(value, "workspaceId"),
            author: match value["author"].as_str()? {
                "user" => RoomAuthor::User,
                "bot" => RoomAuthor::Bot,
                "worker" => RoomAuthor::Worker,
                _ => return None,
            },
            author_id: known(value, "authorId"),
            author_name: known(value, "authorName").unwrap_or_default(),
            from: known(value, "from"),
            remote_at: known(value, "remoteAt"),
            while_away: value["whileAway"] == true,
            text: known(value, "text").unwrap_or_default(),
            search_matches: value["searchMatches"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|range| {
                    Some((range[0].as_u64()? as usize, range[1].as_u64()? as usize))
                })
                .collect(),
            reply_to: known(value, "replyTo"),
            event: (value["event"].is_string() && wakes(value).is_none())
                .then(|| AssignmentState::read(&value["event"])),
            assignment_id: known(value, "assignmentId"),
            work_title: known(value, "workTitle"),
            target: target_of(&value["target"]),
            targets: value["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(sent_to)
                .collect(),
            delivery: known(value, "delivery"),
            problem: problem_of(value),
            created_at: known(value, "createdAt"),
            question: RoomQuestions::read(&value["question"]),
            quote: known(&value["quote"], "text").map(|text| {
                (
                    known(&value["quote"], "authorName").unwrap_or_default(),
                    text,
                )
            }),
            also_answers: value["alsoAnswers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|each| {
                    Some((
                        known(each, "messageId")?,
                        known(each, "authorName").unwrap_or_default(),
                        known(each, "text").unwrap_or_default(),
                    ))
                })
                .collect(),
            attachments: files(&value["attachments"]),
            named_files: files(&value["namedFiles"]),
            file_links: read_file_links(&value["fileLinks"]),
            changes: RoomChanges::read(&value["changes"]),
            wakes: wakes(value),
            external_agent: value["externalAgent"] == true,
            terminal: known(&value["opensTerminal"], "workspaceId")
                .zip(known(&value["opensTerminal"], "tabId")),
            shows: ReviewTarget::read(&value["showsWorktree"]),
            handoff: RoomHandoff::read(&value["handoff"]),
            held: value["heldUntil"].is_string(),
            citations: value["citations"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(citation)
                .collect(),
            taken_back: taken_back(&value["recall"]),
            outbound: RoomOutbound::read(&value["outbound"]),
        })
    }

    pub fn delivery_label(&self) -> Option<&'static str> {
        let delivery = self.delivery.as_deref()?;
        match self.outbound().state.as_deref() {
            Some("held") => Some("Sending…"),
            Some("arrivalUnknown") => Some("It Is Not Known Whether It Arrived"),
            Some("askingPeer") => Some("Asking the Other Computer…"),
            _ => delivery_label(delivery),
        }
    }

    /// Whether its reader has it and nobody asked yet to ignore it.
    pub fn can_take_back(&self) -> bool {
        self.confirmed() && self.outbound().can_take_back
    }

    /// Whether it can be sent again, as far as the message tells. The Agent it
    /// is for also has to be there.
    pub fn can_retry(&self) -> bool {
        self.outbound().can_retry
    }

    /// The word of the Host, or else what this app can tell by itself.
    pub fn outbound(&self) -> RoomOutbound {
        self.outbound
            .clone()
            .unwrap_or_else(|| RoomOutbound::of(self))
    }

    pub fn event_label(&self) -> Option<&'static str> {
        self.event.map(|state| match state {
            AssignmentState::Running => "Started Working",
            state => state.label(),
        })
    }

    /// Who an answer to this message goes to.
    pub fn answer_target(&self) -> Option<RoomTarget> {
        Some(RoomTarget {
            bot: self.author == RoomAuthor::Bot,
            id: self.author_id.clone()?,
            name: self.author_name.clone(),
        })
    }
}

pub fn read_rooms(value: &Value) -> Option<Vec<Room>> {
    let rooms = value["rooms"].as_array()?;
    let mut rooms = rooms
        .iter()
        .filter_map(|room| {
            Some(Room {
                project_id: known(room, "projectId")?,
                name: known(room, "name").unwrap_or_default(),
                unread: room["unread"].as_u64().unwrap_or(0),
                read_sequence: room["readSequence"].as_i64().unwrap_or(0),
                last_sequence: room["lastMessage"]["sequence"].as_i64().unwrap_or(0),
            })
        })
        .collect::<Vec<_>>();
    // Busiest first. Rooms without messages keep the order of the projects.
    rooms.sort_by_key(|room| std::cmp::Reverse(room.last_sequence));
    Some(rooms)
}

/// Agents that can start, and where. An older Host offers none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomStart {
    pub agents: Vec<StartAgent>,
    pub worktrees: Vec<StartWorktree>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartAgent {
    pub id: String,
    pub name: String,
    pub agent_type: String,
    /// The user made this profile. Otherwise it is the plain Agent.
    pub saved: bool,
    /// An older Host takes neither a model nor a thinking level.
    pub chooses_model: bool,
    pub efforts: Vec<String>,
}

/// What a new Agent starts with instead of what its profile says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentModel {
    pub id: String,
    pub name: String,
    /// None when the Agent does not tell which levels the model takes.
    pub efforts: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentModels {
    pub models: Vec<AgentModel>,
    /// Otherwise the Agent may have more.
    pub complete: bool,
    pub chooses_model: bool,
    pub efforts: Vec<String>,
    pub problem: Option<String>,
}

fn texts(value: &Value) -> Option<Vec<String>> {
    let texts = value.as_array()?.iter();
    Some(
        texts
            .filter_map(|text| text.as_str().map(str::to_owned))
            .collect(),
    )
}

impl AgentModels {
    pub fn read(value: &Value) -> Option<Self> {
        let model = |item: &Value| {
            let id = known(item, "id")?;
            Some(AgentModel {
                name: known(item, "name").unwrap_or_else(|| id.clone()),
                efforts: texts(&item["efforts"]),
                id,
            })
        };
        Some(Self {
            models: value["models"]
                .as_array()?
                .iter()
                .filter_map(model)
                .collect(),
            complete: value["complete"] == true,
            chooses_model: value["choosesModel"] == true,
            efforts: texts(&value["efforts"]).unwrap_or_default(),
            problem: known(value, "problem"),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartWorktree {
    pub id: String,
    pub name: String,
    pub project_id: String,
    /// Another worker is there.
    pub busy: bool,
}

impl RoomStart {
    fn read(value: &Value) -> Self {
        let items = |key: &str| value[key].as_array().into_iter().flatten();
        Self {
            agents: items("agents")
                .filter_map(|item| {
                    Some(StartAgent {
                        id: known(item, "id")?,
                        name: known(item, "name")?,
                        agent_type: known(item, "agentType").unwrap_or_default(),
                        saved: item["saved"] == true,
                        chooses_model: item["choosesModel"] == true,
                        efforts: texts(&item["efforts"]).unwrap_or_default(),
                    })
                })
                .collect(),
            worktrees: items("workspaces")
                .filter_map(|item| {
                    Some(StartWorktree {
                        id: known(item, "id")?,
                        name: known(item, "name")?,
                        project_id: known(item, "projectId").unwrap_or_default(),
                        busy: item["busy"] == true,
                    })
                })
                .collect(),
        }
    }

    pub fn free(&self, id: &str) -> Option<&StartWorktree> {
        let mut free = self.worktrees.iter().filter(|item| !item.busy);
        free.find(|item| item.id == id)
    }

    /// More than one free worktree is a decision, unless the chat is already
    /// filtered. An empty project is all of them.
    pub fn only_choice(&self, project: &str, filter: Option<&str>) -> Option<String> {
        if let Some(chosen) = filter.and_then(|id| self.free(id)) {
            return Some(chosen.id.clone());
        }
        let mut free = self
            .worktrees
            .iter()
            .filter(|item| !item.busy && (project.is_empty() || item.project_id == project));
        let first = free.next()?;
        free.next().is_none().then(|| first.id.clone())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomPage {
    /// Oldest first.
    pub messages: Vec<RoomMessage>,
    pub has_more: bool,
    pub search_snapshot: Option<i64>,
    pub next_search_offset: Option<usize>,
    pub search_limited: bool,
    pub workers: HashMap<String, Assignment>,
    /// Workers that take another instruction.
    pub reachable: Vec<String>,
    /// The chat in which a Bot answers, by project and Bot. Only an older
    /// Host has more than one of a Bot.
    pub chats: HashMap<(String, String), String>,
}

impl RoomPage {
    pub fn read(value: &Value) -> Option<Self> {
        let work = value["assignments"].as_array()?;
        let chats = value["chats"].as_array();
        Some(Self {
            messages: value["messages"]
                .as_array()?
                .iter()
                .filter_map(RoomMessage::read)
                .collect(),
            has_more: value["hasMore"] == true,
            search_snapshot: value["searchSnapshot"].as_i64(),
            next_search_offset: value["nextSearchOffset"]
                .as_u64()
                .map(|offset| offset as usize),
            search_limited: value["searchLimited"] == true,
            workers: work
                .iter()
                .filter_map(Assignment::read)
                .map(|item| (item.id.clone(), item))
                .collect(),
            reachable: reachable(work),
            chats: chats
                .into_iter()
                .flatten()
                .filter_map(|chat| {
                    let project = known(chat, "projectId").unwrap_or_default();
                    let place = (project, known(chat, "botId")?);
                    Some((place, known(chat, "chatId")?))
                })
                .collect(),
        })
    }

    /// Takes the newest page and keeps the older messages already loaded.
    pub fn renew(&mut self, newest: Self) {
        let first = newest.messages.first().map(|message| message.sequence);
        // After a long absence there may be messages in between.
        let gap = newest.has_more
            && first.is_some_and(|first| self.messages.iter().all(|m| m.sequence < first));
        self.messages
            .retain(|message| !gap && first.is_some_and(|first| message.sequence < first));
        if self.messages.is_empty() {
            self.has_more = newest.has_more;
        }
        self.messages.extend(newest.messages);
        self.workers.extend(newest.workers);
        self.reachable = newest.reachable;
        self.chats = newest.chats;
    }

    /// A message the Host has just stored.
    pub fn add_stored(&mut self, stored: RoomMessage) {
        self.messages.retain(|message| message.id != stored.id);
        let at = self
            .messages
            .partition_point(|message| message.sequence < stored.sequence);
        self.messages.insert(at, stored);
    }

    pub fn add_older(&mut self, older: Self) {
        self.has_more = older.has_more;
        self.messages.splice(0..0, older.messages);
        for (id, worker) in older.workers {
            self.workers.entry(id).or_insert(worker);
        }
    }

    pub fn chat_of(&self, project: &str, bot: &str) -> Option<&String> {
        let place = (project.to_owned(), bot.to_owned());
        self.chats.get(&place).or_else(|| {
            let mut chats = self.chats.iter();
            chats.find(|((_, id), _)| id == bot).map(|(_, chat)| chat)
        })
    }

    pub fn message(&self, id: &str) -> Option<&RoomMessage> {
        self.messages.iter().find(|message| message.id == id)
    }

    /// The messages that a worker has right now: the last one each was given.
    pub fn open_messages(&self) -> BTreeSet<&str> {
        let given = self.messages.iter().filter_map(|message| {
            let target = message.target.as_ref().filter(|target| !target.bot)?;
            let given = message.delivery.as_deref() == Some("delivered");
            given.then_some((target.id.as_str(), message.id.as_str()))
        });
        given.collect::<HashMap<_, _>>().into_values().collect()
    }

    /// Only the last entry of a worker offers what can be done with it now.
    /// An acceptance that shows in a card counts as that card. It depends on
    /// what came after, so no Host says it of a message: the page holds
    /// everything from some message on, and it is read from that.
    pub fn is_newest_of_worker(&self, message: &RoomMessage, hidden: &AcceptedOnCards) -> bool {
        message.assignment_id.is_some()
            && self
                .messages
                .iter()
                .rev()
                .find(|other| other.assignment_id == message.assignment_id)
                .is_some_and(|newest| hidden.get(&newest.id).unwrap_or(&newest.id) == &message.id)
    }

    /// Whether this is what its worker reported last. Only this can be
    /// accepted, and only this tells whether it was.
    pub fn is_last_report(&self, message: &RoomMessage) -> bool {
        let Some(id) = &message.assignment_id else {
            return false;
        };
        // The last one may not be on this page.
        let known = self
            .workers
            .get(id)
            .and_then(|worker| worker.report_message.as_deref());
        known.or_else(|| self.last_report(id)) == Some(message.id.as_str())
    }

    fn last_report(&self, worker: &str) -> Option<&str> {
        let mut messages = self.messages.iter().rev();
        let last = messages.find(|message| {
            message.assignment_id.as_deref() == Some(worker)
                && message.event == Some(AssignmentState::Reported)
        });
        last.map(|message| message.id.as_str())
    }

    /// The message with the last report. An older Host does not name it.
    pub fn report_of(&self, worker: &Assignment) -> Option<String> {
        let known = worker.report_message.clone();
        known.or_else(|| self.last_report(&worker.id).map(str::to_owned))
    }

    /// What became of the work a message is about, and how that looks. The
    /// message itself never changes.
    pub fn happened(
        &self,
        message: &RoomMessage,
    ) -> Option<(&'static str, Option<AssignmentState>)> {
        use AssignmentState as State;
        let event = message.event?;
        let known = message
            .assignment_id
            .as_ref()
            .and_then(|id| self.workers.get(id));
        // Only work of an external Agent has a card before it starts.
        if event == State::Preparing {
            if let Some(worker) = known.filter(|worker| worker.external.is_some()) {
                let label = match worker.state {
                    State::Preparing => "Waiting To Be Claimed",
                    _ => "Work Given",
                };
                return Some((label, Some(event)));
            }
        }
        if event == State::Accepted {
            let label = known
                .filter(|worker| worker.state == event)
                .map(Assignment::label);
            return Some((label.or(message.event_label())?, Some(event)));
        }
        if event != State::Reported {
            return Some((message.event_label()?, Some(event)));
        }
        match known.filter(|_| self.is_last_report(message)) {
            Some(worker) if worker.is_checked_by_bot() => Some((worker.label(), None)),
            Some(worker) if matches!(worker.state, State::Reported | State::Accepted) => {
                Some((worker.label(), Some(worker.state)))
            }
            _ => Some(("Reported", None)),
        }
    }

    /// Worktrees of the workers in the project.
    pub fn worktrees(&self, project: &str) -> Vec<(String, String)> {
        let mut found = self
            .workers
            .values()
            .filter(|item| item.project_id == project)
            .map(|item| (item.workspace_name.clone(), item.workspace_id.clone()))
            .collect::<Vec<_>>();
        found.sort();
        found.dedup();
        found.into_iter().map(|(name, id)| (id, name)).collect()
    }
}

/// The place of a message the Host has not confirmed, above all others.
pub const UNCONFIRMED: i64 = i64::MAX;

/// A message whose request failed keeps its ID, so sending it again cannot
/// store it twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomDraft {
    pub id: String,
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub text: String,
    pub reply_to: Option<String>,
    pub target: Option<RoomTarget>,
    /// More Bots that get it, beside the target.
    pub also_to: Vec<RoomTarget>,
    /// The target is an Agent profile that starts in this worktree.
    pub start_in: Option<String>,
    /// A new Agent on another computer. It reuses this message ID on retry.
    pub remote: Option<RemoteRoomStart>,
    pub choice: WorkerChoice,
    /// The target is an Agent that is added to the chat before it is told.
    pub join: Option<RoomAgent>,
    pub attachments: Vec<ManagementAttachment>,
    /// Asks the Host to wait a moment before it leaves.
    pub undo: bool,
}

impl RoomDraft {
    /// How it looks before the Host has it, or why it could not be sent.
    pub fn message(&self, sent_at: &str, problem: Option<&str>) -> RoomMessage {
        let delivery = Some(
            if problem.is_some() {
                "failed"
            } else {
                "sending"
            }
            .to_owned(),
        );
        let all = self.target.iter().chain(&self.also_to);
        let all = all.filter(|_| !self.also_to.is_empty());
        let targets = all.map(|target| RoomSent {
            target: target.clone(),
            delivery: delivery.clone(),
            problem: None,
            taken_back: None,
        });
        let targets = targets.collect();
        RoomMessage {
            sequence: UNCONFIRMED,
            id: self.id.clone(),
            project_id: self.project_id.clone(),
            workspace_id: self
                .remote
                .as_ref()
                .map(|remote| remote.workspace_id.clone())
                .or_else(|| self.workspace_id.clone()),
            author: RoomAuthor::User,
            author_id: None,
            author_name: "You".into(),
            from: None,
            remote_at: None,
            while_away: false,
            text: self.text.clone(),
            search_matches: Vec::new(),
            reply_to: self.reply_to.clone(),
            event: None,
            assignment_id: None,
            work_title: None,
            target: self.target.clone(),
            targets,
            delivery,
            problem: problem.map(str::to_owned),
            created_at: Some(sent_at.into()),
            question: None,
            quote: None,
            also_answers: Vec::new(),
            attachments: self.attachments.clone(),
            named_files: Vec::new(),
            file_links: Vec::new(),
            changes: None,
            held: false,
            taken_back: None,
            outbound: None,
            wakes: None,
            external_agent: false,
            terminal: None,
            shows: None,
            handoff: None,
            citations: Vec::new(),
        }
    }

    pub fn method(&self) -> &'static str {
        if self.remote.is_some() {
            "startRemoteRoomWorker"
        } else if self.start_in.is_some() {
            "startRoomWorker"
        } else {
            "postRoomMessage"
        }
    }

    pub fn request(&self) -> Value {
        let mut request = self.words();
        // An older Host refuses a field it does not know.
        if !self.attachments.is_empty() {
            let files = self.attachments.iter();
            let files = files.filter_map(ManagementAttachment::request);
            request["attachments"] = files.collect();
        }
        if self.undo && self.start_in.is_none() && self.remote.is_none() {
            request["undo"] = json!(true);
        }
        request
    }

    fn add_choice(&self, request: &mut Value) {
        for (key, value) in [
            ("model", &self.choice.model),
            ("effort", &self.choice.effort),
        ] {
            if let Some(value) = value {
                request[key] = json!(value);
            }
        }
    }

    fn words(&self) -> Value {
        if let Some(remote) = &self.remote {
            let mut request = json!({"messageId":self.id,"runtimeId":remote.runtime_id,
                "projectId":remote.project_id,"workspaceId":remote.workspace_id,
                "profileId":remote.profile_id,"text":self.text});
            self.add_choice(&mut request);
            return request;
        }
        if let (Some(worktree), Some(agent)) = (&self.start_in, &self.target) {
            let mut request = json!({"messageId":self.id,"projectId":self.project_id,
                "text":self.text,"workspaceId":worktree,"profileId":agent.id});
            self.add_choice(&mut request);
            return request;
        }
        let mut request = json!({"messageId":self.id,"projectId":self.project_id,"text":self.text});
        if let Some(workspace) = &self.workspace_id {
            request["workspaceId"] = json!(workspace);
        }
        if let Some(reply) = &self.reply_to {
            request["replyTo"] = json!(reply);
        }
        if let Some(target) = &self.target {
            let kind = if target.bot { "bot" } else { "assignment" };
            request["target"] = json!({"kind":kind,"id":target.id});
        }
        if !self.also_to.is_empty() {
            request["alsoTo"] = self.also_to.iter().map(|bot| json!(bot.id)).collect();
        }
        request
    }
}

#[path = "management_room_outbound.rs"]
mod outbound;
pub use outbound::RoomOutbound;
#[path = "management_room_question_state.rs"]
mod question_state;
pub use question_state::QuestionState;

#[cfg(test)]
#[path = "management_rooms_tests.rs"]
mod tests;

/// How finished reports of Agents wait before the lead is woken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportDelay {
    pub combine_reports: bool,
    pub merge_minutes: u64,
    pub report_count: u64,
    pub todo_now: bool,
}

impl ReportDelay {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            combine_reports: value["combineReports"].as_bool()?,
            merge_minutes: value["mergeMinutes"].as_u64()?,
            report_count: value["reportCount"].as_u64()?,
            todo_now: value["todoNow"].as_bool()?,
        })
    }
}

fn wakes_today(day: &Value) -> Option<(u64, Vec<(String, u64)>)> {
    let reasons = day["reasons"].as_object()?.iter();
    let reasons = reasons.filter_map(|(name, count)| Some((name.clone(), count.as_u64()?)));
    Some((day["count"].as_u64()?, reasons.collect()))
}
