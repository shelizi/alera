//! Work the lead gives to an external Agent. It has no Terminal: the Agent
//! claims it through its own tools, and the Host only keeps what is said.
use super::bot_work_requests::stored;
use super::bot_worker_dispatch::refusal;
use super::ServerActor;
use crate::management_actions::{ManagementAction, Outcome, WorkerChoice, WorkerTarget};
use crate::terminal_host::connectors::wake_words;
use crate::terminal_host::external_agent::worktree_lock;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    external_changes, known_external_risks, take_external_work_changes, BotAssignment,
    BotAssignmentState, ExternalMessage, ExternalWork, NewBotAssignment, EXTERNAL_AGENT_TYPE,
    EXTERNAL_PROFILE_PREFIX,
};
use anyhow::Result;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use tokio::sync::OwnedMutexGuard;

pub(super) const NO_TERMINAL: &str = "An external Agent does this work, so there is no Terminal to open or close. Write to it with alera.message_worker.";
/// For the user who writes to it in the group chat. Translated by the apps.
pub(super) const NOT_FROM_THE_CHAT: &str = "An external Agent does this work and cannot be written to from here. Ask the lead of the group chat to pass it on.";
#[cfg(test)]
#[path = "bot_external_work_tests.rs"]
mod tests;

const LEAD_ONLY: &str = "Only the lead of the group chat can give work to an external Agent.";
const UNCLAIMED_AFTER: Duration = Duration::hours(24);
/// Its tools run beside the Host's loop, so open work is looked at this often.
const LOOK_EVERY: Duration = Duration::seconds(15);
const MAX_QUESTION_BYTES: usize = 6 * 1024;

fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// The newest of this kind, if it came after the newest of `after`.
fn latest_after<'a>(
    messages: &'a [ExternalMessage],
    kind: &str,
    after: &str,
) -> Option<&'a ExternalMessage> {
    let at = messages.iter().rposition(|message| message.kind == kind)?;
    let older = messages
        .iter()
        .rposition(|message| message.kind == after)
        .is_some_and(|before| before > at);
    (!older).then(|| &messages[at])
}

/// The first of this kind after the newest of `after`, where a wait began.
fn first_after<'a>(
    messages: &'a [ExternalMessage],
    kind: &str,
    after: &str,
) -> Option<&'a ExternalMessage> {
    let start = messages
        .iter()
        .rposition(|message| message.kind == after)
        .map_or(0, |at| at + 1);
    messages[start..]
        .iter()
        .find(|message| message.kind == kind)
}

/// An assignment and the end of a lease of it.
type Lapse = (String, DateTime<Utc>);

/// Whether the lease of this claim ran out and this was not seen before.
fn first_to_see_lapse(work: &ExternalWork, now: DateTime<Utc>) -> bool {
    static SEEN: LazyLock<Mutex<HashSet<Lapse>>> = LazyLock::new(Default::default);
    let Some(until) = work.lease_expires_at.filter(|until| *until <= now) else {
        return false;
    };
    SEEN.lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert((work.assignment_id.clone(), until))
}

/// Work that waits, and since when, if nobody was told about that yet.
fn overdue(
    item: &BotAssignment,
    work: &ExternalWork,
    messages: &[ExternalMessage],
    silent_for: Duration,
    now: DateTime<Utc>,
) -> Option<(DateTime<Utc>, bool)> {
    use BotAssignmentState as State;
    let (since, limit, silent) = match item.state {
        State::Preparing => (item.created_at, UNCLAIMED_AFTER, false),
        State::NeedsInput => {
            let answer = first_after(messages, "answer", "question")?;
            (answer.created_at, UNCLAIMED_AFTER, false)
        }
        State::Reported => {
            let feedback = first_after(messages, "feedback", "report")?;
            (feedback.created_at, UNCLAIMED_AFTER, false)
        }
        State::Running if work.claimed => (work.last_contact_at?, silent_for, true),
        _ => return None,
    };
    let told = if silent {
        work.notified_stalled_at
    } else {
        work.notified_unclaimed_at
    };
    (now - since >= limit && told.is_none_or(|told| told < since)).then_some((since, silent))
}

impl ServerActor {
    /// What the list of profiles adds for the lead.
    pub(super) async fn external_profiles(&self, generation: &str) -> HostResult<Vec<Value>> {
        if !self.tool_caller(generation).await?.leads() {
            return Ok(Vec::new());
        }
        let agents = self
            .runtime_store
            .available_external_agents()
            .await
            .map_err(stored)?;
        let subagents = self.runtime_store.external_uses_subagents().await;
        let subagents = subagents.map_err(stored)?;
        Ok(agents
            .into_iter()
            .map(|agent| {
                json!({"id":format!("{EXTERNAL_PROFILE_PREFIX}{}", agent.agent_id),
                    "name":agent.display_name,"agentType":EXTERNAL_AGENT_TYPE,
                    "maxConcurrent":if subagents { agent.max_concurrent } else { 1 },
                    "choosesModel":false,"efforts":[],
                    "note":"Not on this computer. It works only in a worktree created with skipSetup, in a project the user shared, and starts when it claims the work."})
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn propose_external_worker(
        &mut self,
        generation: &str,
        workspace_id: &str,
        agent: &str,
        choice: WorkerChoice,
        title: Option<String>,
        text: String,
    ) -> HostResult<Value> {
        if !self.tool_caller(generation).await?.leads() {
            return Err(HostError::state(LEAD_ONLY));
        }
        if choice != WorkerChoice::default() {
            return Err(HostError::state(
                "The model of an external Agent cannot be chosen.",
            ));
        }
        let workspace = self.management_workspace_target(workspace_id).await?;
        let agents = self
            .runtime_store
            .available_external_agents()
            .await
            .map_err(stored)?;
        let record = agents
            .into_iter()
            .find(|record| record.agent_id == agent)
            .ok_or_else(|| {
                HostError::state(refusal(&anyhow::anyhow!(
                    alera_core::runtime::EXTERNAL_UNAVAILABLE
                )))
            })?;
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(super::management_action_requests::action_error)?;
        let bot = self
            .bot_of_chat(chat.as_deref())
            .await?
            .ok_or_else(|| HostError::state(LEAD_ONLY))?;
        let store = &self.runtime_store;
        store
            .check_bot_dispatch(&bot, workspace_id)
            .await
            .map_err(|error| HostError::state(refusal(&error)))?;
        store
            .check_external_dispatch(agent, &workspace.project_id, &workspace.instance_id)
            .await
            .map_err(|error| HostError::state(refusal(&error)))?;
        let target = WorkerTarget {
            dispatch: None,
            workspace,
            provider: EXTERNAL_AGENT_TYPE.to_owned(),
            profile_id: format!("{EXTERNAL_PROFILE_PREFIX}{agent}"),
            profile_revision: 0,
            profile_name: record.display_name,
            choice,
        };
        self.management_agent
            .propose_action(
                generation,
                ManagementAction::StartWorker {
                    target,
                    title,
                    text,
                },
            )
            .map_err(super::management_action_requests::action_error)
    }

    /// Only stores the work. The workspace was checked by the caller.
    pub(super) async fn store_external_worker(
        &mut self,
        chat: Option<&str>,
        id: &str,
        target: &WorkerTarget,
        title: Option<String>,
        text: String,
    ) -> Outcome {
        use super::management_action_requests::failed;
        let leads = match chat {
            Some(chat) => self
                .kind_of_chat(Some(chat))
                .await
                .is_ok_and(|caller| caller.leads()),
            None => false,
        };
        let bot = self.bot_of_chat(chat).await.ok().flatten();
        let (true, Some(bot), Some(chat)) = (leads, bot, chat) else {
            return failed(LEAD_ONLY);
        };
        let workspace = &target.workspace;
        let new = NewBotAssignment {
            id: id.to_owned(),
            bot_id: bot.clone(),
            chat_id: chat.to_owned(),
            title,
            task: text,
            project_id: workspace.project_id.clone(),
            workspace_id: workspace.workspace_id.clone(),
            workspace_instance_id: workspace.instance_id.clone(),
            workspace_name: workspace.name.clone(),
            profile_id: target.profile_id.clone(),
            profile_name: target.profile_name.clone(),
            agent_type: target.provider.clone(),
        };
        if let Err(error) = self
            .runtime_store
            .create_bot_assignment(new, Utc::now())
            .await
        {
            return failed(&refusal(&error));
        }
        let number = match self.runtime_store.external_work(id).await {
            Ok(work) => work.map(|work| work.number),
            Err(error) => {
                tracing::warn!("the number of external work was not read: {error}");
                None
            }
        };
        let mut receipt = json!({"assignmentId":id,"work":number,
            "message":"Stored for the external Agent. Nothing was started on this computer: the work begins when the Agent claims it, and Alera tells you when it asks or reports."});
        match self.link_of_work(id).await {
            Ok(link) => receipt["link"] = json!(link),
            Err(error) => tracing::warn!("external work has no link: {error}"),
        }
        if let Ok(Some(about)) = self.message_behind(chat, None).await {
            if let Err(error) = self.runtime_store.link_room_start(id, &about).await {
                tracing::warn!("external work names no message: {error}");
            }
        }
        self.notice_bot_work(&bot);
        Outcome::Applied(receipt)
    }

    /// The Agent cannot be interrupted, so this only keeps what it is told.
    pub(super) async fn message_external_work(
        &mut self,
        item: &BotAssignment,
        text: &str,
    ) -> HostResult<Value> {
        let kind = self
            .runtime_store
            .post_external_message(&item.id, "lead", text, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        Ok(
            json!({"kind":"messageQueued","assignmentId":item.id,"messageKind":kind,
            "note":"Stored, and the external Agent has not read it yet. It reads it at its next call or when it claims the work again. Alera tells you when it asks or reports, so end your turn."}),
        )
    }

    /// Held while work is ended, so that no write is in the middle of it. The
    /// Host's loop never waits for a write, so a busy worktree is refused.
    pub(super) async fn external_write_lock(
        &self,
        item: &BotAssignment,
    ) -> HostResult<Option<OwnedMutexGuard<()>>> {
        let Some(worktree) = self.external_worktree(item).await else {
            return Ok(None);
        };
        worktree_lock(&worktree)
            .try_lock_owned()
            .map(Some)
            .map_err(|_| {
                HostError::state("The external Agent is writing in this worktree. Try again.")
            })
    }

    /// Written as the tools of the Agent write it, because it is the key.
    async fn external_worktree(&self, item: &BotAssignment) -> Option<PathBuf> {
        let workspace = self
            .runtime_store
            .find_workspace(&item.workspace_id)
            .await
            .ok()
            .flatten()
            .filter(|workspace| workspace.instance_id == item.workspace_instance_id)?;
        dunce::canonicalize(Path::new(&workspace.path)).ok()
    }

    /// The build and script files that external work changed, read now.
    pub(super) async fn external_risk_paths(&self, item: &BotAssignment) -> Vec<String> {
        if !item.is_external() {
            return Vec::new();
        }
        let Ok(Some(work)) = self.runtime_store.external_work(&item.id).await else {
            return Vec::new();
        };
        let Some(worktree) = self.external_worktree(item).await else {
            return Vec::new();
        };
        let base = work.base_commit;
        tokio::task::spawn_blocking(move || external_changes(&worktree, &base))
            .await
            .ok()
            .and_then(Result::ok)
            .map(|changes| changes.risk_paths)
            .unwrap_or_default()
    }

    /// The `external` object of an assignment, for apps and the lead.
    pub(super) async fn external_work_view(&self, item: &BotAssignment) -> Result<Option<Value>> {
        if !item.is_external() {
            return Ok(None);
        }
        let Some(work) = self.runtime_store.external_work(&item.id).await? else {
            return Ok(None);
        };
        let messages = self.runtime_store.external_messages(&item.id).await?;
        let unread = messages
            .iter()
            .filter(|message| !message.read && message.author != "agent")
            .count();
        let claimed = work.claimed
            && work
                .lease_expires_at
                .is_some_and(|until| until > Utc::now());
        let mut risk_paths = Vec::new();
        // Only what still has to be checked is worth reading the worktree for.
        let open = matches!(
            item.state,
            BotAssignmentState::Running
                | BotAssignmentState::NeedsInput
                | BotAssignmentState::Reported
        );
        let mut pending = false;
        if let Some(worktree) = self.external_worktree(item).await.filter(|_| open) {
            // The Host's loop only takes what is known. Reading goes on beside it.
            let base = work.base_commit.clone();
            let (known, read_now) = known_external_risks(&worktree, &base);
            pending = known.is_none();
            risk_paths = known.unwrap_or_default();
            if read_now {
                tokio::task::spawn_blocking(move || {
                    if let Err(error) = external_changes(&worktree, &base) {
                        tracing::warn!("external changes were not read: {error}");
                    }
                });
            }
        }
        let (commands, running) = self.runtime_store.external_command_counts(&item.id).await?;
        let mut view = json!({"number":work.number,"agentName":item.profile_name,
            "claimed":claimed,"unreadMessages":unread,"riskPaths":risk_paths,
            "commands":commands,"runningCommands":running});
        if pending {
            view["riskPathsPending"] = json!(true);
        }
        if let Some(until) = work.lease_expires_at {
            view["leaseExpiresAt"] = json!(timestamp(until));
        }
        if let Some(at) = work.last_contact_at {
            view["lastContactAt"] = json!(timestamp(at));
        }
        if let Some(wake) = self.runtime_store.external_wake(&item.id).await? {
            let state = match wake.state.as_str() {
                "queued" => "sending",
                state => state,
            };
            view["wake"] = json!({ "state": state });
            if let Some(at) = wake.last_contact_at {
                view["wake"]["lastTriedAt"] = json!(timestamp(at));
            }
            if let Some(problem) = wake.problem {
                view["wake"]["problem"] = json!(problem);
            }
        }
        Ok(Some(view))
    }

    /// What a message about external work adds, or None when it has passed.
    pub(super) async fn external_wake_detail(
        &self,
        item: &BotAssignment,
        stalled_since: Option<DateTime<Utc>>,
    ) -> Result<Option<String>> {
        let Some(work) = self.runtime_store.external_work(&item.id).await? else {
            return Ok(None);
        };
        let messages = self.runtime_store.external_messages(&item.id).await?;
        let Some(noticed) = stalled_since else {
            if item.state != BotAssignmentState::NeedsInput {
                return Ok(Some(String::new()));
            }
            let question = latest_after(&messages, "question", "answer");
            let mut text = question.map_or_else(String::new, |message| message.text.clone());
            let mut end = text.len().min(MAX_QUESTION_BYTES);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            return Ok(Some(text));
        };
        Ok(match item.state {
            BotAssignmentState::Preparing => Some(
                "Nobody has claimed this work for a day. Give it to someone else or tell the user."
                    .to_owned(),
            ),
            BotAssignmentState::NeedsInput => latest_after(&messages, "answer", "question").map(
                |_| "Your answer is a day old and the Agent has not claimed the work again. Tell the user.".to_owned(),
            ),
            BotAssignmentState::Reported => latest_after(&messages, "feedback", "report").map(
                |_| "Your feedback on the report is a day old and the Agent has not claimed the work again. Tell the user.".to_owned(),
            ),
            BotAssignmentState::Running => work
                .last_contact_at
                .filter(|last| *last <= noticed)
                .map(|_| "Nothing was heard from the external Agent for a while. It works elsewhere, so there is no Terminal to look at. Alera does not repeat this for the same silence.".to_owned()),
            _ => None,
        })
    }

    /// Tells about changes, notes what waits too long and gives up work that
    /// was not claimed again. Returns when to look next.
    pub(super) async fn look_after_external_work(
        &self,
        silent_for: Duration,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        for bot in take_external_work_changes() {
            self.notice_bot_work(&bot);
        }
        let store = &self.runtime_store;
        let mut next = None;
        for item in store.open_bot_assignments().await? {
            if !item.is_external() || item.state == BotAssignmentState::Stopped {
                continue;
            }
            let Some(work) = store.external_work(&item.id).await? else {
                continue;
            };
            let messages = store.external_messages(&item.id).await?;
            if item.state == BotAssignmentState::Reported
                && latest_after(&messages, "feedback", "report").is_none()
            {
                continue;
            }
            next = Some(now + LOOK_EVERY);
            // A lease that runs out changes nothing that is stored, so the
            // cards are told to read again.
            if item.state == BotAssignmentState::Running && first_to_see_lapse(&work, now) {
                self.notice_bot_work(&item.bot_id);
            }
            // During a write, it is looked at again next time.
            let Ok(_held) = self.external_write_lock(&item).await else {
                continue;
            };
            if store.abandon_external_work(&item.id, now).await? {
                self.notice_bot_work(&item.bot_id);
                continue;
            }
            let Some((since, silent)) = overdue(&item, &work, &messages, silent_for, now) else {
                continue;
            };
            store.note_stalled_bot_worker(&item, since, now).await?;
            if silent {
                store.note_external_stalled(&item.id, now).await?;
            } else {
                store.note_external_unclaimed(&item.id, now).await?;
            }
        }
        Ok(next)
    }

    /// The words the user sends the Agent by hand when it was not woken.
    pub(super) async fn dispatch_external_now(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_auth(client_id)?;
        let id = payload["assignmentId"]
            .as_str()
            .ok_or_else(|| HostError::format("assignmentId is required."))?;
        let item = self
            .runtime_store
            .bot_assignment(id)
            .await
            .map_err(stored)?
            .filter(BotAssignment::is_external)
            .ok_or_else(|| HostError::state("This is no work of an external Agent."))?;
        if !matches!(
            item.state,
            BotAssignmentState::Preparing
                | BotAssignmentState::Running
                | BotAssignmentState::NeedsInput
                | BotAssignmentState::Reported
        ) {
            return Err(HostError::state("This work is closed."));
        }
        let work = self
            .runtime_store
            .external_work(id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("This is no work of an external Agent."))?;
        let subagents = self.runtime_store.external_uses_subagents().await;
        // The words the Agent is told to look for, so they are not translated.
        let command = wake_words(
            work.number,
            work.claimed_at.is_some(),
            subagents.map_err(stored)?,
            None,
        );
        Ok(json!({ "command": command }))
    }
}
