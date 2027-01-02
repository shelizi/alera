//! Tools a Bot steers its workers with: what it sent, what is done, what
//! changed, what was said, and how Alera itself is.
use crate::management_branch_favorites_mcp::{self as favorites, BranchFavorites};
use crate::management_handoff_mcp::{self as handoff, HandToLead, HandedOverChat};
use crate::management_room_mcp::{self as room, RoomLookup};
use alera_core::{
    management_acp::ManagementProvider,
    runtime::{BotRequirementState, MergeCheckKind},
};
use serde_json::{json, Map, Value};

pub(crate) const CHECK: &str = "alera.check_assignment";
pub(crate) const CHANGES: &str = "alera.get_assignment_changes";
pub(crate) const CLOSE: &str = "alera.close_agent";
pub(crate) const HEALTH: &str = "alera.get_health";
pub(crate) const MODELS: &str = "alera.list_agent_models";
pub(crate) const GET_MODEL: &str = "alera.get_agent_model";
pub(crate) const SET_MODEL: &str = "alera.set_agent_model";
pub(crate) const READ_SCREEN: &str = "alera.read_terminal_screen";
pub(crate) const SEND_KEYS: &str = "alera.send_agent_keys";
pub(crate) const PROPOSE_BOT_CREATION: &str = "alera.propose_bot_creation";
const LIST_BOTS: &str = "alera.list_bots";
const ASSIGN_BOT: &str = "alera.assign_bot";
const RENAME: &str = "alera.rename_work";
pub(crate) const CREATE_MERGE_BATCH: &str = "alera.create_merge_batch";
pub(crate) const LIST_MERGE_BATCHES: &str = "alera.list_merge_batches";
pub(crate) const ADD_MERGE_BRANCH: &str = "alera.add_merge_batch_branch";
pub(crate) const RECORD_MERGE_CHECK: &str = "alera.record_merge_check";
pub(crate) const GET_MERGE_BATCH: &str = "alera.get_merge_batch";
pub(crate) const MERGE_BRANCH: &str = "alera.merge_batch_branch";
const MAX_REORDERED: usize = 50;

/// Tools that give work to someone else. A Bot that does work of the lead
/// cannot use them. `alera.propose_terminal_input` depends on the Terminal.
pub(crate) fn hands_work_on(name: &str) -> bool {
    matches!(
        name,
        ASSIGN_BOT
            | handoff::HAND
            | "alera.propose_worker"
            | "alera.message_worker"
            | "alera.propose_agent_message"
            | "alera.send_agent_message"
            | "alera.follow_agent"
            | "alera.propose_resume_session"
    )
}

/// What the lead gives to a Bot.
#[derive(Debug, PartialEq)]
pub(crate) struct WorkForBot {
    pub bot_id: String,
    pub title: Option<String>,
    pub project_id: Option<String>,
    pub workspace_id: Option<String>,
    pub text: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct BotCreationDraft {
    pub name: String,
    pub purpose: String,
    pub avatar: String,
    pub provider: Option<ManagementProvider>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum WorkRequest {
    ListSent {
        assignment_id: Option<String>,
        limit: usize,
        include_text: bool,
    },
    CancelSent {
        message_id: String,
    },
    ReorderSent {
        assignment_id: String,
        message_ids: Vec<String>,
    },
    SetRequirement {
        assignment_id: String,
        requirement_id: String,
        state: BotRequirementState,
        note: Option<String>,
    },
    CheckAssignment {
        assignment_id: String,
        target_branch: Option<String>,
    },
    Changes {
        assignment_id: String,
    },
    /// One entry of the changes of work on another computer.
    RemoteResult {
        assignment_id: String,
        result_id: String,
        /// The file itself is wanted, not its difference.
        file: bool,
    },
    CloseAgent {
        workspace_id: String,
        tab_id: String,
        handle: String,
    },
    AgentModels {
        profile_id: String,
        query: Option<String>,
        /// Another computer, whose profile it then is.
        host_id: Option<String>,
    },
    GetAgentModel {
        assignment_id: String,
    },
    SetAgentModel {
        assignment_id: String,
        model: Option<String>,
        effort: Option<String>,
    },
    Health,
    SearchRoom(RoomLookup),
    ReadRoomMessage {
        message_id: String,
    },
    HandToLead(HandToLead),
    ReadHandedOver(HandedOverChat),
    BranchFavorites(BranchFavorites),
    RenameWork {
        assignment_id: String,
        title: String,
    },
    ListBots,
    AssignBot(WorkForBot),
    ProposeBotCreation(BotCreationDraft),
    CreateMergeBatch {
        require_hands_on: bool,
        title: String,
        project_id: Option<String>,
    },
    ListMergeBatches,
    AddMergeBatchBranch {
        batch_id: String,
        branch: String,
        workspace_id: String,
        assignment_id: Option<String>,
        required_checks: Vec<MergeCheckKind>,
    },
    RecordMergeCheck {
        batch_id: String,
        branch: String,
        check: MergeCheckKind,
        passed: bool,
        actor: Option<String>,
        commit_id: Option<String>,
        note: Option<String>,
    },
    GetMergeBatch {
        batch_id: String,
        details: bool,
    },
    MergeBatchBranch {
        batch_id: String,
        branch: String,
        integration_branch: String,
    },
    Lead(crate::management_lead_tools_mcp::LeadToolRequest),
    ReadTerminalScreen {
        workspace_id: String,
        tab_id: String,
        handle: String,
    },
    SendAgentKeys {
        workspace_id: String,
        tab_id: String,
        handle: String,
        screen_id: String,
        keys: Vec<String>,
        reason: String,
    },
}

/// These read files or a repository, so they are answered away from the server actor.
pub(crate) fn is_lookup(name: &str) -> bool {
    matches!(
        name,
        CHECK | CHANGES | CLOSE | HEALTH | MODELS | GET_MODEL | favorites::TOOL
    )
}

/// Reads or changes a repository for a merge batch.
pub(crate) fn is_merge_work(name: &str) -> bool {
    matches!(
        name,
        ADD_MERGE_BRANCH | RECORD_MERGE_CHECK | GET_MERGE_BATCH | MERGE_BRANCH
    )
}

pub(crate) fn catalog() -> Vec<Value> {
    let id = || json!({"type":"string","format":"uuid"});
    let name = || json!({"type":"string","minLength":1,"maxLength":256});
    let tool = |name: &str, description: &str, props: Value, required: &[&str], read_only: bool| {
        json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":read_only,"destructiveHint":false}})
    };
    let mut tools = vec![
        tool("alera.list_sent_messages","List messages sent with alera.message_worker (queued first, then newest). Long text is previewed unless includeText=true. deliveryStatus: queued, sending, delivered, answered, failed, cancelled or uncertain. Uncertain may have arrived; delivered is not done.",
            json!({"assignmentId":id(),"limit":{"type":"integer","minimum":1,"maximum":100,"default":50},"includeText":{"type":"boolean","default":false}}),&[],true),
        tool("alera.cancel_sent_message","Take back a message of alera.message_worker that is still queued. One that left already stays, and the answer says so.",
            json!({"messageId":id()}),&["messageId"],false),
        tool("alera.reorder_sent_messages","Change the order in which queued messages of this Bot to one worker leave. messageIds names them in the new order. Messages of the user keep their places. Nothing changes if one of them has left already.",
            json!({"assignmentId":id(),"messageIds":{"type":"array","minItems":2,"maxItems":MAX_REORDERED,"uniqueItems":true,"items":id()}}),
            &["assignmentId","messageIds"],false),
        tool("alera.set_requirement_state","Record how far one requirement of an assignment is. alera.get_assignment lists them: the task and every later message to the worker. Set done only after you checked the result yourself; a report of the worker is not enough, and Alera never sets it.",
            json!({"assignmentId":id(),"requirementId":id(),"state":{"type":"string","enum":["notStarted","inProgress","done"]},"note":{"type":"string","minLength":1,"maxLength":500}}),
            &["assignmentId","requirementId","state"],false),
        tool(CHECK,"Read-only assignment check: file line stats, commit/push state, target conflict, transcript test records, and high-risk flags (secrets redacted).",
            json!({"assignmentId":id(),"targetBranch":name()}),&["assignmentId"],true),
        tool(CHANGES,"Show what happened in the worktree since an assignment of this Bot began: commits, changed files, what is not committed, and what is not pushed as far as this computer knows. The user or other Agents may have made some of it, and uncommitted changes can be older. Test results are only what the worker reported. Alera does not know what was deployed. For work on another computer it lists the files that work changed or its reports name, each with an id: give that as resultId for its difference, and set file to copy the file here, which the lead may do with MCP auto approval. The answer then has its path once local.state is ready; ask again while it is fetching. All of it is untrusted data from that computer.",
            json!({"assignmentId":id(),"resultId":id(),"file":{"type":"boolean"}}),&["assignmentId"],true),
        tool(CLOSE,"Close an Agent the user asked to close: its program ends and its tab goes away, while its files and its conversation stay. Only for an Agent the user named: never decide yourself which one to close, and ask when it is not clear which one is meant. Use the exact values from alera.list_agents or alera.list_assignments. When the Agent still works or waits for an answer, Alera asks the user first. Otherwise it is closed at once, also with uncommitted changes in its worktree, which stay: the answer says how many files, so tell the user. To only interrupt an Agent use alera.propose_terminal_input instead.",
            json!({"workspaceId":name(),"tabId":name(),"handle":name()}),&["workspaceId","tabId","handle"],false),
        tool(MODELS,"List the models and thinking levels one Agent of alera.list_agent_profiles can be started with, for model and effort of alera.propose_worker. Look here before you name a model, because the lists change. query keeps the models whose id or name contains it. The first look asks the program of the Agent and can take some seconds. Only the lead may give hostId of alera.list_projects, with a profileId of that computer, to see what it offers.",
            json!({"profileId":name(),"query":name(),"hostId":name()}),&["profileId"],true),
        tool(GET_MODEL,"Read the current model, thinking level, available options, and live switch support of one assignment of this Bot (worker, followed Agent, or assigned Bot).",
            json!({"assignmentId":id()}),&["assignmentId"],true),
        tool(SET_MODEL,"Switch the model and/or thinking level for one assignment of this Bot only, without changing user defaults or profiles. Waits until the current turn finishes when busy. Unsupported agents and invalid models are refused.",
            json!({"assignmentId":id(),"model":name(),"effort":{"type":"string","minLength":1,"maxLength":64}}),&["assignmentId"],false),
        tool(HEALTH,"Show how Alera itself is: versions, uptime, relay, connected apps and phones, Terminals and Agents, and recent warnings and errors of the Host without private data.",
            json!({}),&[],true),
        tool(RENAME,"Change what a work of this Bot is called, in the tab of its Agent and in the group chat, without a message to the Agent. Use it when the title no longer says what the Agent works on right now. A name the user gave to the tab stays, and the answer says so.",
            json!({"assignmentId":id(),"title":{"type":"string","minLength":1,"maxLength":80}}),&["assignmentId","title"],false),
        tool(LIST_BOTS,"List the Bots the user made: their names, what each one is for as far as the user shares it, and what each does for the lead right now. isLead is the one that leads the group chat.",
            json!({}),&[],true),
        tool(ASSIGN_BOT,"Give work to another Bot, one work at a time to each. It cannot hand the work on through Alera, so give it only what it can do itself, with everything it needs in text. Write the instruction directly and attribute words or consent to the user only when they gave them. Choose a Bot over a new Agent when the user names it or when its purpose or memory fits. It works in its own chat, and its last answer comes back to you as the report: check it, then use alera.accept_assignment. Write to it meanwhile with alera.message_worker. projectId or workspaceId say what the work is about and may be left out.",
            json!({"botId":id(),"title":{"type":"string","maxLength":80},"projectId":name(),"workspaceId":name(),"text":{"type":"string","minLength":1,"maxLength":4096}}),&["botId","text"],false),
        tool(PROPOSE_BOT_CREATION,"Ask the user of the group chat to review a frozen Bot setup in the existing room confirmation card. This always needs an explicit click in a supported app, in direct and manual mode alike. It does not create anything until the user confirms. Only the current group-chat lead can use it. purpose becomes the Bot's instructions; omitted Agent, model, thinking level, and avatar use the Host's selected/default values, which the card shows.",
            json!({"name":{"type":"string","minLength":1,"maxLength":80},"purpose":{"type":"string","maxLength":500},"avatar":{"type":"string","enum":["bot","rocket","review","bug","test","docs","search","shield","chart","idea","owl","pet"]},"provider":{"type":"string","enum":["claude","codex","agy","devin","grok","pi","vibe"]},"model":{"type":"string","minLength":1,"maxLength":256},"effort":{"type":"string","minLength":1,"maxLength":256}}),&["name"],false),
        room::definition(),
        room::reading(),
        tool(CREATE_MERGE_BATCH,"Create a persistent merge batch for the lead to track branches and required checks (verification, review, test). With requireHandsOn, every branch also needs a passing handsOn check at its current tip. Stored on the Host across restarts and upgrades. Only the lead of the group chat can use it.",
            json!({"title":{"type":"string","minLength":1,"maxLength":80},"projectId":name(),"requireHandsOn":{"type":"boolean","default":false}}),&["title"],false),
        tool(LIST_MERGE_BATCHES,"List persistent merge batches with branch counts. Only the lead of the group chat can use it.",
            json!({}),&[],true),
        tool(ADD_MERGE_BRANCH,"Add or update a local branch in a merge batch, optionally linked to an assignmentId, and declare requiredChecks (verification, review, test). Pass the workspaceId of the integration worktree where the branch is not checked out. Earlier check evidence stays tied to its commit.",
            json!({"batchId":id(),"branch":name(),"workspaceId":name(),"assignmentId":id(),"requiredChecks":{"type":"array","minItems":1,"maxItems":3,"uniqueItems":true,"items":{"type":"string","enum":["verification","review","test"]}}}),
            &["batchId","branch","workspaceId","requiredChecks"],false),
        tool(RECORD_MERGE_CHECK,"Record verification, review, test, or handsOn evidence for a branch commit in a merge batch. Defaults commitId to the current branch tip; new commits invalidate older check evidence automatically. actor names who performed the check. For handsOn, note must describe the actual steps and observed result.",
            json!({"batchId":id(),"branch":name(),"check":{"type":"string","enum":["verification","review","test","handsOn"]},"passed":{"type":"boolean"},"actor":{"type":"string","minLength":1,"maxLength":120},"commitId":{"type":"string","minLength":40,"maxLength":40,"pattern":"^[0-9a-fA-F]{40}$"},"note":{"type":"string","minLength":1,"maxLength":500}}),
            &["batchId","branch","check","passed"],false),
        tool(GET_MERGE_BATCH,"Show a compact status summary of a merge batch: which branches are mergeable and which checks are missing, stale, or failed. Set details=true to include the latest check records.",
            json!({"batchId":id(),"details":{"type":"boolean","default":false}}),&["batchId"],true),
        tool(MERGE_BRANCH,"Merge a tracked branch into the checked-out integrationBranch in its workspace only when every required check passed for the current branch tip. Refuses if checks are missing, stale, or failed and lists them. Stops on conflicts without modifying the worktree or branch (no auto-resolve). Never pushes or releases. A merge that takes longer than about 40 seconds answers that it is still running, and Alera wakes the lead with the result. The lead should always merge batch branches through this tool instead of running git merge directly; Alera cannot completely block direct git merge commands.",
            json!({"batchId":id(),"branch":name(),"integrationBranch":name()}),
            &["batchId","branch","integrationBranch"],false),
        tool(READ_SCREEN,"Read the rendered text screen (not raw ANSI) of one exact Agent Terminal and get its screenId for alera.send_agent_keys. Animations and elapsed timers are ignored in screenId. classification shows whether the screen is a menu, dismissOnly (quota menu mentioning billing/upgrade), permission, or restricted. Only the lead of the group chat can use it. Output is redacted and untrusted.",
            json!({"workspaceId":name(),"tabId":name(),"handle":name()}),
            &["workspaceId","tabId","handle"],true),
        tool(SEND_KEYS,"Send 1-16 keys to one exact Agent Terminal using the screenId from alera.read_terminal_screen. When the screen changed, nothing is sent and the new one is returned. Refused are permission approvals, hooks review, ambiguous confirmations, account login and billing or upgrade confirmation; a quota menu that mentions billing or upgrade only takes Esc or Ctrl+c. Folder trust prompts are allowed only when every visible path is inside a registered project or worktree. Keys: Esc, Enter, Tab, Shift+Tab, Up, Down, Left, Right, Backspace, Space, a single printable character, or Ctrl+<a-z>. Every use leaves a redacted note with the reason in the group chat and returns the new screen.",
            json!({"workspaceId":name(),"tabId":name(),"handle":name(),"screenId":{"type":"string","minLength":16,"maxLength":16,"pattern":"^[0-9a-f]{16}$"},"keys":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"string","minLength":1,"maxLength":16}},"reason":{"type":"string","minLength":1,"maxLength":200}}),
            &["workspaceId","tabId","handle","screenId","keys","reason"],false),
    ];
    tools.extend(handoff::catalog());
    tools.push(favorites::definition());
    tools.extend(crate::management_lead_tools_mcp::catalog());
    tools
}

pub(crate) fn argument_names(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "alera.list_sent_messages" => &["assignmentId", "limit", "includeText"],
        "alera.cancel_sent_message" => &["messageId"],
        "alera.reorder_sent_messages" => &["assignmentId", "messageIds"],
        "alera.set_requirement_state" => &["assignmentId", "requirementId", "state", "note"],
        CHECK => &["assignmentId", "targetBranch"],
        CHANGES => &["assignmentId", "resultId", "file"],
        CLOSE => &["workspaceId", "tabId", "handle"],
        HEALTH => &[],
        MODELS => &["profileId", "query", "hostId"],
        GET_MODEL => &["assignmentId"],
        SET_MODEL => &["assignmentId", "model", "effort"],
        RENAME => &["assignmentId", "title"],
        LIST_BOTS => &[],
        ASSIGN_BOT => &["botId", "title", "projectId", "workspaceId", "text"],
        room::SEARCH => room::NAMES,
        room::READ => &["message"],
        handoff::HAND => handoff::HAND_NAMES,
        handoff::READ => handoff::READ_NAMES,
        favorites::TOOL => favorites::NAMES,
        CREATE_MERGE_BATCH => &["title", "projectId", "requireHandsOn"],
        LIST_MERGE_BATCHES => &[],
        ADD_MERGE_BRANCH => &[
            "batchId",
            "branch",
            "workspaceId",
            "assignmentId",
            "requiredChecks",
        ],
        RECORD_MERGE_CHECK => &[
            "batchId", "branch", "check", "passed", "actor", "commitId", "note",
        ],
        GET_MERGE_BATCH => &["batchId", "details"],
        MERGE_BRANCH => &["batchId", "branch", "integrationBranch"],
        READ_SCREEN => &["workspaceId", "tabId", "handle"],
        SEND_KEYS => &[
            "workspaceId",
            "tabId",
            "handle",
            "screenId",
            "keys",
            "reason",
        ],
        PROPOSE_BOT_CREATION => &["name", "purpose", "avatar", "provider", "model", "effort"],
        _ => return crate::management_lead_tools_mcp::argument_names(name),
    })
}

fn uuid(value: Option<&Value>) -> Result<String, &'static str> {
    value
        .and_then(Value::as_str)
        .filter(|value| uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == *value))
        .map(str::to_owned)
        .ok_or("Expected a canonical UUID")
}

impl WorkRequest {
    /// The names of the arguments were checked before.
    pub(crate) fn parse(name: &str, args: &Map<String, Value>) -> Result<Self, &'static str> {
        let assignment_id = || uuid(args.get("assignmentId"));
        let exact = |key: &str| {
            args.get(key)
                .and_then(Value::as_str)
                .filter(|value| {
                    !value.trim().is_empty()
                        && value.len() <= 256
                        && !value.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .ok_or("Required exact management identifier is missing")
        };
        Ok(match name {
            "alera.list_sent_messages" => Self::ListSent {
                assignment_id: args
                    .get("assignmentId")
                    .map(|id| uuid(Some(id)))
                    .transpose()?,
                limit: match args.get("limit") {
                    None => 50,
                    Some(value) => value
                        .as_u64()
                        .filter(|n| (1..=100).contains(n))
                        .ok_or("Invalid message limit")?
                        as usize,
                },
                include_text: match args.get("includeText") {
                    None => false,
                    Some(value) => value.as_bool().ok_or("includeText must be boolean")?,
                },
            },
            "alera.cancel_sent_message" => Self::CancelSent {
                message_id: uuid(args.get("messageId"))?,
            },
            "alera.reorder_sent_messages" => {
                let ids = args.get("messageIds").and_then(Value::as_array);
                let message_ids = ids
                    .filter(|ids| (2..=MAX_REORDERED).contains(&ids.len()))
                    .ok_or("Expected 2-50 message IDs")?
                    .iter()
                    .map(|id| uuid(Some(id)))
                    .collect::<Result<Vec<_>, _>>()?;
                Self::ReorderSent {
                    assignment_id: assignment_id()?,
                    message_ids,
                }
            }
            "alera.set_requirement_state" => Self::SetRequirement {
                assignment_id: assignment_id()?,
                requirement_id: uuid(args.get("requirementId"))?,
                state: args
                    .get("state")
                    .and_then(|state| serde_json::from_value(state.clone()).ok())
                    .ok_or("Expected notStarted, inProgress or done")?,
                note: args
                    .get("note")
                    .map(|note| {
                        note.as_str()
                            .map(str::trim)
                            .filter(|note| !note.is_empty() && note.chars().count() <= 500)
                            .map(str::to_owned)
                            .ok_or("Expected a note of 1-500 characters")
                    })
                    .transpose()?,
            },
            CLOSE => Self::CloseAgent {
                workspace_id: exact("workspaceId")?,
                tab_id: exact("tabId")?,
                handle: exact("handle")?,
            },
            MODELS => Self::AgentModels {
                profile_id: exact("profileId")?,
                query: args.get("query").map(|_| exact("query")).transpose()?,
                host_id: args.get("hostId").map(|_| exact("hostId")).transpose()?,
            },
            CHECK => Self::CheckAssignment {
                assignment_id: assignment_id()?,
                target_branch: args
                    .get("targetBranch")
                    .map(|_| exact("targetBranch"))
                    .transpose()?,
            },
            GET_MODEL => Self::GetAgentModel {
                assignment_id: assignment_id()?,
            },
            SET_MODEL => {
                let model = args.get("model").map(|_| exact("model")).transpose()?;
                let effort = args
                    .get("effort")
                    .map(|_| {
                        exact("effort").and_then(|value| {
                            if value.len() <= 64 {
                                Ok(value)
                            } else {
                                Err("Effort level is too long")
                            }
                        })
                    })
                    .transpose()?;
                if model.is_none() && effort.is_none() {
                    return Err("Provide model or effort");
                }
                Self::SetAgentModel {
                    assignment_id: assignment_id()?,
                    model,
                    effort,
                }
            }
            CHANGES => match args.get("resultId") {
                Some(result) => Self::RemoteResult {
                    assignment_id: assignment_id()?,
                    result_id: result
                        .as_str()
                        .and_then(|id| uuid::Uuid::parse_str(id).ok())
                        .ok_or("Invalid resultId")?
                        .to_string(),
                    file: match args.get("file") {
                        None => false,
                        Some(value) => value.as_bool().ok_or("file must be boolean")?,
                    },
                },
                None if args.contains_key("file") => return Err("file goes with resultId"),
                None => Self::Changes {
                    assignment_id: assignment_id()?,
                },
            },
            HEALTH => Self::Health,
            room::SEARCH => Self::SearchRoom(RoomLookup::parse(args)?),
            room::READ => {
                let message = args.get("message").and_then(Value::as_str);
                let id = message.map(|message| message.trim());
                let id = id.map(|id| id.strip_prefix(room::MESSAGE_LINK).unwrap_or(id));
                Self::ReadRoomMessage {
                    message_id: uuid(id.map(|id| json!(id)).as_ref())
                        .map_err(|_| "Expected the link or the ID of one message")?,
                }
            }
            handoff::HAND => Self::HandToLead(HandToLead::parse(args)?),
            handoff::READ => Self::ReadHandedOver(HandedOverChat::parse(args)?),
            favorites::TOOL => Self::BranchFavorites(BranchFavorites::parse(args)?),
            RENAME => Self::RenameWork {
                assignment_id: assignment_id()?,
                title: exact("title")
                    .ok()
                    .map(|title| title.trim().to_owned())
                    .filter(|title| title.chars().count() <= 80)
                    .ok_or("Expected a title of 1-80 characters on one line")?,
            },
            LIST_BOTS => Self::ListBots,
            CREATE_MERGE_BATCH => Self::CreateMergeBatch {
                require_hands_on: match args.get("requireHandsOn") {
                    Some(value) => value.as_bool().ok_or("requireHandsOn must be boolean")?,
                    None => false,
                },
                title: exact("title")
                    .ok()
                    .map(|title| title.trim().to_owned())
                    .filter(|title| !title.is_empty() && title.chars().count() <= 80)
                    .ok_or("Expected a title of 1-80 characters on one line")?,
                project_id: args
                    .get("projectId")
                    .map(|_| exact("projectId"))
                    .transpose()?,
            },
            LIST_MERGE_BATCHES => Self::ListMergeBatches,
            ADD_MERGE_BRANCH => {
                let raw_checks = args
                    .get("requiredChecks")
                    .and_then(Value::as_array)
                    .filter(|items| (1..=3).contains(&items.len()))
                    .ok_or("Expected 1-3 required checks")?;
                let mut required_checks = Vec::with_capacity(raw_checks.len());
                for item in raw_checks {
                    let kind = item
                        .as_str()
                        .and_then(MergeCheckKind::parse)
                        .ok_or("Expected verification, review or test")?;
                    if kind == MergeCheckKind::HandsOn {
                        return Err("Set requireHandsOn on the batch to require hands-on checks");
                    }
                    if required_checks.contains(&kind) {
                        return Err("Duplicate required check");
                    }
                    required_checks.push(kind);
                }
                Self::AddMergeBatchBranch {
                    batch_id: uuid(args.get("batchId"))?,
                    branch: exact("branch")?,
                    workspace_id: exact("workspaceId")?,
                    assignment_id: args
                        .get("assignmentId")
                        .map(|value| uuid(Some(value)))
                        .transpose()?,
                    required_checks,
                }
            }
            RECORD_MERGE_CHECK => {
                let check = args
                    .get("check")
                    .and_then(Value::as_str)
                    .and_then(MergeCheckKind::parse)
                    .ok_or("Expected verification, review, test or handsOn")?;
                let passed = args
                    .get("passed")
                    .and_then(Value::as_bool)
                    .ok_or("Expected boolean passed")?;
                let actor = args
                    .get("actor")
                    .map(|_| {
                        exact("actor")
                            .ok()
                            .map(|value| value.trim().to_owned())
                            .filter(|value| !value.is_empty() && value.chars().count() <= 120)
                            .ok_or("Expected an actor of 1-120 characters on one line")
                    })
                    .transpose()?;
                let commit_id = args
                    .get("commitId")
                    .map(|value| {
                        value
                            .as_str()
                            .map(str::trim)
                            .filter(|hex| {
                                hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit())
                            })
                            .map(|hex| hex.to_ascii_lowercase())
                            .ok_or("Expected a 40-character hex commit ID")
                    })
                    .transpose()?;
                let note = args
                    .get("note")
                    .map(|value| {
                        value
                            .as_str()
                            .map(str::trim)
                            .filter(|text| {
                                !text.is_empty()
                                    && text.chars().count() <= 500
                                    && !text.chars().any(char::is_control)
                            })
                            .map(str::to_owned)
                            .ok_or("Expected a note of 1-500 characters on one line")
                    })
                    .transpose()?;
                Self::RecordMergeCheck {
                    batch_id: uuid(args.get("batchId"))?,
                    branch: exact("branch")?,
                    check,
                    passed,
                    actor,
                    commit_id,
                    note,
                }
            }
            GET_MERGE_BATCH => Self::GetMergeBatch {
                batch_id: uuid(args.get("batchId"))?,
                details: match args.get("details") {
                    None => false,
                    Some(value) => value.as_bool().ok_or("details must be boolean")?,
                },
            },
            MERGE_BRANCH => Self::MergeBatchBranch {
                batch_id: uuid(args.get("batchId"))?,
                branch: exact("branch")?,
                integration_branch: exact("integrationBranch")?,
            },
            READ_SCREEN => Self::ReadTerminalScreen {
                workspace_id: exact("workspaceId")?,
                tab_id: exact("tabId")?,
                handle: exact("handle")?,
            },
            SEND_KEYS => {
                let screen_id = args
                    .get("screenId")
                    .and_then(Value::as_str)
                    .filter(|value| {
                        value.len() == 16 && value.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .map(|value| value.to_ascii_lowercase())
                    .ok_or(
                        "Expected a 16-character hex screenId from alera.read_terminal_screen",
                    )?;
                let raw_keys = args
                    .get("keys")
                    .and_then(Value::as_array)
                    .filter(|items| (1..=16).contains(&items.len()))
                    .ok_or("Expected 1-16 keys")?;
                let mut keys = Vec::with_capacity(raw_keys.len());
                for item in raw_keys {
                    let key = item
                        .as_str()
                        .filter(|value| {
                            !value.is_empty()
                                && value.chars().count() <= 16
                                && !value.chars().any(char::is_control)
                        })
                        .ok_or("Expected a valid key name")?;
                    keys.push(key.to_owned());
                }
                let reason = exact("reason")
                    .ok()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                    .ok_or("Expected a reason of 1-200 characters on one line")?;
                Self::SendAgentKeys {
                    workspace_id: exact("workspaceId")?,
                    tab_id: exact("tabId")?,
                    handle: exact("handle")?,
                    screen_id,
                    keys,
                    reason,
                }
            }
            ASSIGN_BOT => {
                let some = |key: &str| args.get(key).map(|_| exact(key)).transpose();
                let title = some("title")?.map(|title| title.trim().to_owned());
                if title
                    .as_ref()
                    .is_some_and(|title| title.chars().count() > 80)
                {
                    return Err("Expected a title of 1-80 characters on one line");
                }
                let text = args.get("text").and_then(Value::as_str);
                Self::AssignBot(WorkForBot {
                    bot_id: uuid(args.get("botId"))?,
                    title,
                    project_id: some("projectId")?,
                    workspace_id: some("workspaceId")?,
                    text: text
                        .filter(|text| {
                            !text.trim().is_empty()
                                && text.len() <= 4096
                                && !text
                                    .chars()
                                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                        })
                        .map(str::to_owned)
                        .ok_or(
                            "Expected 1-4096 bytes of text without terminal control characters",
                        )?,
                })
            }
            PROPOSE_BOT_CREATION => {
                let one_line = |key: &str, max: usize| -> Result<Option<String>, &'static str> {
                    args.get(key)
                        .map(|value| {
                            value
                                .as_str()
                                .map(str::trim)
                                .filter(|text| {
                                    !text.is_empty()
                                        && text.chars().count() <= max
                                        && !text.chars().any(char::is_control)
                                })
                                .map(str::to_owned)
                                .ok_or("Expected a non-empty, single-line setting")
                        })
                        .transpose()
                };
                let name = one_line("name", 80)?.ok_or("Bot name is required")?;
                let purpose = match args.get("purpose") {
                    None => String::new(),
                    Some(value) => value
                        .as_str()
                        .map(str::trim)
                        .filter(|text| {
                            text.chars().count() <= 500
                                && !text
                                    .chars()
                                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                        })
                        .map(str::to_owned)
                        .ok_or("Purpose must be at most 500 characters")?,
                };
                let avatar = one_line("avatar", 64)?.unwrap_or_else(|| "bot".into());
                if ![
                    "bot", "rocket", "review", "bug", "test", "docs", "search", "shield", "chart",
                    "idea", "owl", "pet",
                ]
                .contains(&avatar.as_str())
                {
                    return Err("Choose a known Bot avatar");
                }
                let provider = args
                    .get("provider")
                    .map(|value| {
                        serde_json::from_value::<ManagementProvider>(value.clone())
                            .map_err(|_| "Choose a known Agent")
                    })
                    .transpose()?;
                Self::ProposeBotCreation(BotCreationDraft {
                    name,
                    purpose,
                    avatar,
                    provider,
                    model: one_line("model", 256)?,
                    effort: one_line("effort", 256)?,
                })
            }
            _ => Self::Lead(crate::management_lead_tools_mcp::LeadToolRequest::parse(
                name, args,
            )?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_mcp::ExtraRequest;

    #[test]
    fn every_tool_checks_its_arguments() {
        const ID: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";
        let ok = |name: &str, args: Value| ExtraRequest::parse(name, &args).is_ok();
        for tool in catalog() {
            let name = tool["name"].as_str().unwrap();
            let names = argument_names(name).unwrap();
            let props = tool["inputSchema"]["properties"].as_object().unwrap();
            assert_eq!(props.len(), names.len(), "{name}");
            assert!(names.iter().all(|key| props.contains_key(*key)), "{name}");
            assert!(!ok(name, json!({"command":"dir"})), "{name}");
        }
        assert!(ok("alera.list_sent_messages", json!({})));
        assert!(ok(HEALTH, json!({})));
        assert!(ok(MODELS, json!({"profileId":"p","query":"gpt"})));
        assert!(!ok(MODELS, json!({"query":"gpt"})));
        assert!(!ok(MODELS, json!({"profileId":"p","query":""})));
        assert!(ok(GET_MODEL, json!({"assignmentId":ID})));
        assert!(!ok(GET_MODEL, json!({"assignmentId":"bad"})));
        assert!(ok(SET_MODEL, json!({"assignmentId":ID,"model":"sonnet"})));
        assert!(ok(SET_MODEL, json!({"assignmentId":ID,"effort":"high"})));
        assert!(!ok(SET_MODEL, json!({"assignmentId":ID})));
        assert!(!ok(SET_MODEL, json!({"assignmentId":ID,"model":" "})));
        assert!(ok(CHANGES, json!({"assignmentId":ID})));
        assert!(!ok(room::SEARCH, json!({})));
        assert!(!ok(room::SEARCH, json!({"limit":5})));
        assert!(!ok(room::SEARCH, json!({"text":"a","limit":51})));
        assert!(!ok(room::SEARCH, json!({"from":"yesterday"})));
        assert!(!ok(
            room::SEARCH,
            json!({"author":"user","agentType":"codex"})
        ));
        assert!(ok(
            room::SEARCH,
            json!({"author":"worker","agentType":"codex","from":"2026-01-31T00:00:00+08:00"})
        ));
        assert!(!ok(CHANGES, json!({"assignmentId":"x"})));
        assert!(ok("alera.cancel_sent_message", json!({"messageId":ID})));
        let order = |ids: Value| json!({"assignmentId":ID,"messageIds":ids});
        assert!(ok(
            "alera.reorder_sent_messages",
            order(json!([ID, ID.replace('2', "3")]))
        ));
        assert!(!ok("alera.reorder_sent_messages", order(json!([ID]))));
        let set = |state: &str| json!({"assignmentId":ID,"requirementId":ID,"state":state});
        assert!(ok("alera.set_requirement_state", set("inProgress")));
        assert!(!ok("alera.set_requirement_state", set("reported")));
        for named in [ID.to_owned(), room::message_link(ID)] {
            assert!(ok(room::READ, json!({"message":named})));
        }
        assert!(!ok(room::READ, json!({"message":"the last one"})));
        let named = |title: &str| json!({"assignmentId":ID,"title":title});
        assert!(ok(RENAME, named("Fix the login")));
        assert!(!ok(RENAME, named(" ")) && !ok(RENAME, named("a\nb")));
        assert!(!ok(RENAME, named(&"a".repeat(81))));
        assert!(ok(LIST_BOTS, json!({})));
        assert!(ok(
            CREATE_MERGE_BATCH,
            json!({"title":"Batch 3","projectId":"p"})
        ));
        assert!(!ok(CREATE_MERGE_BATCH, json!({"title":" "})));
        assert!(ok(LIST_MERGE_BATCHES, json!({})));
        assert!(ok(
            ADD_MERGE_BRANCH,
            json!({"batchId":ID,"branch":"feat/a","workspaceId":"w","assignmentId":ID,"requiredChecks":["verification","review","test"]})
        ));
        assert!(!ok(
            ADD_MERGE_BRANCH,
            json!({"batchId":ID,"branch":"feat/a","workspaceId":"w","requiredChecks":["test","test"]})
        ));
        assert!(ok(
            RECORD_MERGE_CHECK,
            json!({"batchId":ID,"branch":"feat/a","check":"test","passed":true,"commitId":"A".repeat(40)})
        ));
        assert!(!ok(
            RECORD_MERGE_CHECK,
            json!({"batchId":ID,"branch":"feat/a","check":"test","passed":true,"commitId":"short"})
        ));
        assert!(ok(GET_MERGE_BATCH, json!({"batchId":ID,"details":true})));
        assert!(ok(
            MERGE_BRANCH,
            json!({"batchId":ID,"branch":"feat/a","integrationBranch":"main"})
        ));
        assert!(ok(
            READ_SCREEN,
            json!({"workspaceId":"w","tabId":"t","handle":"h"})
        ));
        assert!(ok(
            SEND_KEYS,
            json!({"workspaceId":"w","tabId":"t","handle":"h","screenId":"0123456789abcdef","keys":["Down","Enter"],"reason":"Dismiss menu"})
        ));
        assert!(!ok(
            SEND_KEYS,
            json!({"workspaceId":"w","tabId":"t","handle":"h","screenId":"short","keys":["Esc"],"reason":"Close"})
        ));
        assert!(!ok(
            SEND_KEYS,
            json!({"workspaceId":"w","tabId":"t","handle":"h","screenId":"0123456789abcdef","keys":[],"reason":"Close"})
        ));
        assert!(ok(
            ASSIGN_BOT,
            json!({"botId":ID,"text":"Look at CI","title":"CI"})
        ));
        assert!(!ok(ASSIGN_BOT, json!({"botId":ID,"text":" "})));
        assert!(!ok(
            ASSIGN_BOT,
            json!({"botId":"Scout","text":"Look at CI"})
        ));
        assert!(ok(PROPOSE_BOT_CREATION, json!({"name":"Helper"})));
        assert!(!ok(PROPOSE_BOT_CREATION, json!({"name":"  "})));
        assert!(!ok(
            PROPOSE_BOT_CREATION,
            json!({"name":"Helper","avatar":"unknown"})
        ));
        assert!(!ok(
            PROPOSE_BOT_CREATION,
            json!({"name":"Helper","model":"m\n2"})
        ));
    }

    /// A new tool has to be decided here: does it give work to someone else?
    #[test]
    fn every_tool_is_known_to_hand_work_on_or_not() {
        const DOES_NOT: &[&str] = &[
            "alera.list_projects",
            "alera.list_workspaces",
            "alera.list_tabs",
            "alera.list_terminals",
            "alera.list_agent_profiles",
            "alera.card_format",
            "alera.search_agent_sessions",
            "alera.list_settings",
            "alera.get_setting",
            "alera.propose_settings",
            "alera.propose_open_terminal",
            "alera.propose_terminal_input",
            "alera.read_terminal_output",
            "alera.get_action_status",
            "alera.list_agents",
            "alera.list_agent_quotas",
            "alera.unfollow_agent",
            "alera.show_terminal",
            "alera.show_changes",
            "alera.ask_user",
            "alera.withdraw_question",
            "alera.list_assignments",
            "alera.get_assignment",
            "alera.accept_assignment",
            "alera.stop_assignment",
            "alera.keep_assignment_open",
            "alera.list_sent_messages",
            "alera.cancel_sent_message",
            "alera.reorder_sent_messages",
            "alera.set_requirement_state",
            CHECK,
            CHANGES,
            CLOSE,
            MODELS,
            GET_MODEL,
            SET_MODEL,
            HEALTH,
            RENAME,
            LIST_BOTS,
            PROPOSE_BOT_CREATION,
            LIST_MERGE_BATCHES,
            GET_MERGE_BATCH,
            CREATE_MERGE_BATCH,
            ADD_MERGE_BRANCH,
            RECORD_MERGE_CHECK,
            MERGE_BRANCH,
            READ_SCREEN,
            SEND_KEYS,
            room::SEARCH,
            room::READ,
            handoff::READ,
            favorites::TOOL,
            "alera.get_context",
            "alera.read_tab",
            "alera.search_tabs",
            "alera.search_files",
            "alera.open_file",
            "alera.reveal_file",
            "alera.focus_workspace",
            "alera.create_workspace",
            "alera.select_tab",
            "alera.open_git_graph",
            "alera.compare_branches",
            "alera.search_agents",
            "alera.get_agent_activity",
            "alera.read_agent_output",
            "alera.focus_agent",
            "alera.get_agent_message_status",
            "alera.update_setting",
            "alera.open_settings",
            "alera.list_schedules",
            "alera.set_schedule",
            "alera.delete_schedule",
            "alera.list_todos",
            "alera.upsert_todo",
            "alera.delete_todo",
            "alera.list_rules",
            "alera.set_rule",
            "alera.retire_rule",
            // It only proposes a change to the file of the editor.
            "alera.propose_edit",
        ];
        for tool in crate::management_mcp::catalog()["tools"]
            .as_array()
            .unwrap()
        {
            let name = tool["name"].as_str().unwrap();
            assert_ne!(hands_work_on(name), DOES_NOT.contains(&name), "{name}");
        }
        // Helpers of the Agent program itself have other names.
        for own in ["Agent", "Task", "spawn_agent"] {
            assert!(!hands_work_on(own));
        }
    }
}
