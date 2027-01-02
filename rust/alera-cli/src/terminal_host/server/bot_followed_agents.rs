//! What a Bot can see of all Agents, whoever started them, and how it follows
//! one of them. A followed Agent is an assignment from then on, so the Bot is
//! told when it finishes, asks or stops.
use super::agent_title_state::AgentTitleState;
use super::background_agent_opening::{
    can_open_in_background, is_temporary_bring_back_error, with_next_step,
};
use super::management_action_requests::action_error;
use super::room_requests::{can_be_told, stored};
use super::terminal_startup_commands::terminal_session_id;
use super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::agent_descriptor::agent_descriptor;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, FollowedActivity, FollowedTerminal, NewBotAssignment,
    RoomDelivery, RoomTargetKind, TitledWork, Workspace, FOLLOWED_AGENT,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const MAX_PREVIEW_CHARS: usize = 300;

fn preview(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(MAX_PREVIEW_CHARS).collect()
}

/// What needs the user comes first, then what finished, then what goes on.
fn rank(state: &str) -> u8 {
    match state {
        "waiting" | "blocked" => 0,
        "done" => 1,
        _ => 2,
    }
}

impl ServerActor {
    pub(super) async fn list_all_agents(
        &self,
        generation: &str,
        project: Option<&str>,
        limit: usize,
    ) -> HostResult<Value> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        let bot = self.bot_of_chat(chat.as_deref()).await?;
        let store = &self.runtime_store;
        let workspaces: HashMap<String, Workspace> = store
            .list_all_workspaces()
            .await
            .map_err(stored)?
            .into_iter()
            .map(|workspace| (workspace.id.clone(), workspace))
            .collect();
        let projects: HashMap<String, String> = store
            .list_projects()
            .await
            .map_err(stored)?
            .into_iter()
            .map(|project| (project.id, project.name))
            .collect();
        let work = store.open_bot_assignments().await.map_err(stored)?;
        let mut titles: HashMap<String, String> = HashMap::new();
        for workspace in self
            .sessions
            .iter()
            .filter(|(handle, session)| {
                self.agent_presence.get(handle).is_some()
                    || session.unreported_agent().is_some()
                    || Self::restored_unreported_agent(session).is_some()
            })
            .map(|(_, session)| session.workspace_id.clone())
            .collect::<HashSet<_>>()
        {
            let tabs = store.list_workspace_tabs(&workspace).await;
            titles.extend(
                tabs.map_err(stored)?
                    .into_iter()
                    .map(|tab| (tab.id, tab.title)),
            );
        }
        let place = |workspace: &str| {
            let workspace = workspaces.get(workspace)?;
            project
                .is_none_or(|project| project == workspace.project_id)
                .then(|| {
                    json!({"projectId":workspace.project_id,
                    "projectName":projects.get(&workspace.project_id),
                    "workspaceId":workspace.id,"workspaceName":workspace.name})
                })
        };
        let mut found: Vec<(u8, DateTime<Utc>, Value)> = Vec::new();
        let mut live = HashSet::new();
        for (handle, session) in &self.sessions {
            let presence = self.agent_presence.get(handle);
            let Some(agent) = presence
                .map(|p| p.agent_type.as_str())
                .or_else(|| session.unreported_agent())
                .or_else(|| Self::restored_unreported_agent(session))
            else {
                continue;
            };
            let Some(mut item) = place(&session.workspace_id) else {
                continue;
            };
            live.insert(session.tab_id.clone());
            let restored = session.recovered
                || session.agent_identity.unheard
                || session.agent_identity.resumed.is_some();
            let state = presence.map_or(if restored { "unknown" } else { "notStarted" }, |p| {
                p.state.as_str()
            });
            item["tabId"] = json!(session.tab_id);
            item["handle"] = json!(handle);
            item["title"] = json!(titles.get(&session.tab_id));
            item["agent"] = json!(agent);
            item["state"] = json!(state);
            item["running"] = json!(session.running());
            if let Some(presence) = presence {
                item["interrupted"] = json!(presence.interrupted == Some(true));
                item["since"] = json!(presence.state_started_at);
                item["prompt"] = json!(preview(&presence.prompt));
                item["lastAnswer"] = json!(presence.last_assistant_message.as_deref().map(preview));
                if presence.state != AgentPresenceState::Done {
                    self.show_agents_beside(&mut item, &session.workspace_id, Some(handle));
                }
            }
            // The work of another Bot is only marked as taken.
            if let Some(work) = work.iter().find(|work| {
                work.session_id.as_deref() == Some(handle)
                    && work.session_instance == Some(session.instance_id())
            }) {
                if Some(&work.bot_id) == bot.as_ref() {
                    item["assignmentId"] = json!(work.id);
                } else {
                    item["assignedElsewhere"] = json!(true);
                }
            }
            found.push((
                rank(state),
                presence.map(|p| p.state_started_at).unwrap_or_default(),
                item,
            ));
        }
        for turn in store.agent_activity().await.map_err(stored)? {
            let Some(mut item) = place(&turn.workspace_id).filter(|_| !live.contains(&turn.tab_id))
            else {
                continue;
            };
            let at = DateTime::from_timestamp_micros(turn.finished_at).unwrap_or_default();
            item["tabId"] = json!(turn.tab_id);
            item["title"] = json!(turn.title);
            item["agent"] = json!(turn.agent_type);
            item["state"] = json!("done");
            item["interrupted"] = json!(turn.interrupted);
            item["since"] = json!(at);
            item["running"] = json!(false);
            item["lastAnswer"] = json!(turn.preview);
            // It can still be written to: Alera opens the Terminal by itself.
            let tab = store.find_workspace_tab(&turn.tab_id).await;
            if let Some(tab) = tab.map_err(stored)?.filter(can_open_in_background) {
                let handle = terminal_session_id(&tab);
                let session = self.sessions.get(&handle);
                item["running"] = json!(session.is_some_and(|live| live.running()));
                item["handle"] = json!(handle);
            }
            found.push((rank("done"), at, item));
        }
        let renewals = self.renewals().await.map_err(stored)?;
        for (_, _, item) in &mut found {
            if let (Some(tab), Some(handle)) = (item["tabId"].as_str(), item["handle"].as_str()) {
                let cache = self.rooms.warm.cache(handle);
                let view = self.renewal_view_of(&renewals, tab, &cache).await;
                item["renewal"] = super::agent_renewal::word(&view);
            }
        }
        found.sort_by_key(|(rank, at, _)| (*rank, std::cmp::Reverse(*at)));
        let total = found.len();
        let items: Vec<_> = found
            .into_iter()
            .take(limit)
            .map(|(_, _, item)| item)
            .collect();
        Ok(json!({"kind":"agents","items":items,"total":total,"untrustedText":true}))
    }

    pub(super) async fn follow_agent(
        &self,
        generation: &str,
        workspace_id: &str,
        tab_id: &str,
        handle: &str,
        title: Option<String>,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?
            .ok_or_else(|| HostError::state("Only a chat of a Bot can follow an Agent."))?;
        if self.agent_presence.get(handle).is_none()
            && self
                .sessions
                .get(handle)
                .and_then(|live| live.unreported_agent())
                .is_none()
        {
            return Err(HostError::state(
                "This Terminal has not reported an Agent, so it cannot be followed.",
            ));
        }
        let item = self
            .follow_terminal((bot, chat), workspace_id, tab_id, handle, title)
            .await?;
        Ok(
            json!({"kind":"agentFollowed","assignmentId":item.id,"state":item.state,
            "note":"Alera sends you a message when this Agent finishes a turn, needs an answer or fails. The user keeps using its Terminal."}),
        )
    }

    /// `bot` and `chat` say who is told, see `USER_ASSIGNMENTS`.
    pub(super) async fn follow_terminal(
        &self,
        owner: (String, String),
        workspace_id: &str,
        tab_id: &str,
        handle: &str,
        title: Option<String>,
    ) -> HostResult<BotAssignment> {
        self.follow_terminal_with_activity(owner, workspace_id, tab_id, handle, title, None)
            .await
    }

    pub(super) async fn follow_terminal_with_activity(
        &self,
        (bot, chat): (String, String),
        workspace_id: &str,
        tab_id: &str,
        handle: &str,
        title: Option<String>,
        forced_activity: Option<FollowedActivity>,
    ) -> HostResult<BotAssignment> {
        let workspace = self.management_workspace_target(workspace_id).await?;
        let session = self
            .sessions
            .get(handle)
            .filter(|session| {
                session.running()
                    && session.workspace_id == workspace_id
                    && session.tab_id == tab_id
            })
            .ok_or_else(|| HostError::state("This Terminal is not running there."))?;
        let agent = session
            .unreported_agent()
            .map(str::to_owned)
            .or_else(|| self.agent_in(handle))
            .ok_or_else(|| HostError::state("There is no Agent in this Terminal."))?;
        let presence = self.agent_presence.get(handle);
        if !self.reports_automatically(&agent).await {
            return Err(HostError::state(
                "Status Hooks are off for this Agent, so it cannot be followed. Read its Terminal instead.",
            ));
        }
        let waits = matches!(
            presence.map(|seen| seen.state),
            Some(AgentPresenceState::Waiting | AgentPresenceState::Blocked)
        );
        let name = agent_descriptor(&agent)
            .map_or(agent.as_str(), |agent| agent.display_name)
            .to_owned();
        let task = presence
            .map(|seen| seen.prompt.trim())
            .filter(|prompt| !prompt.is_empty())
            .map_or_else(|| format!("Work of {name}"), preview);
        let tab = self.runtime_store.find_workspace_tab(tab_id).await;
        let known = tab
            .map_err(stored)?
            .and_then(|tab| AgentTitleState::read(&tab))
            .filter(|_| session.unreported_agent().is_none())
            .filter(|state| state.agent.as_deref() == Some(agent.as_str()));
        // What does not follow the program says what the Agent works on.
        let fixed = self.runtime_store.fixed_tab_titles(&[tab_id]).await;
        let mut fixed = fixed.map_err(stored)?;
        let title = title.or_else(|| fixed.remove(tab_id).map(|(title, _)| title));
        let activity = forced_activity.clone().unwrap_or_else(|| match presence {
            None => FollowedActivity::Silent,
            Some(seen) if seen.state == AgentPresenceState::Done => {
                FollowedActivity::Finished(seen.last_assistant_message.clone())
            }
            Some(_) => FollowedActivity::Working,
        });
        let item = self
            .runtime_store
            .follow_agent(
                NewBotAssignment {
                    id: uuid::Uuid::new_v4().to_string(),
                    bot_id: bot.clone(),
                    chat_id: chat,
                    title,
                    task,
                    project_id: workspace.project_id,
                    workspace_id: workspace.workspace_id,
                    workspace_instance_id: workspace.instance_id,
                    workspace_name: workspace.name,
                    profile_id: FOLLOWED_AGENT.into(),
                    profile_name: name,
                    agent_type: agent,
                },
                FollowedTerminal {
                    tab_id: tab_id.to_owned(),
                    session_id: handle.to_owned(),
                    session_instance: session.instance_id(),
                    conversation_id: known.as_ref().map(|state| state.conversation_id.clone()),
                    native_id: known.and_then(|state| state.native_id),
                    activity,
                },
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        if item.state == BotAssignmentState::Running {
            self.remember_work_start(&item).await;
        }
        let needs_watch = waits
            || (forced_activity == Some(FollowedActivity::Working)
                && presence.is_none_or(|seen| seen.state != AgentPresenceState::Working));
        if needs_watch {
            self.expect_bot_worker(&item.id, Utc::now())
                .await
                .map_err(stored)?;
        }
        self.notice_bot_work(&bot);
        self.notice_room(None);
        self.notice_room_agents();
        Ok(item)
    }

    pub(super) async fn unfollow_agent(&self, generation: &str, id: &str) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        if !self
            .runtime_store
            .unfollow_agent(Some(&bot), id)
            .await
            .map_err(stored)?
        {
            return Err(HostError::state("This Bot does not follow such an Agent."));
        }
        self.runtime_store
            .clear_bot_quota_pause(id)
            .await
            .map_err(stored)?;
        self.notice_bot_work(&bot);
        self.notice_room(None);
        self.notice_room_agents();
        Ok(json!({"kind":"agentUnfollowed","assignmentId":id}))
    }

    /// Typed at once, also while the Agent works, and shown in the group chat.
    pub(super) async fn message_worker(
        &mut self,
        generation: &str,
        id: &str,
        title: Option<&str>,
        text: &str,
        dispatch: &crate::management_actions::DispatchRequest,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        self.own_assignment(generation, id).await?;
        // Accepted work may go on under another ID, and handed over work does.
        let forwarded = store
            .quota_handover_of(id)
            .await
            .map_err(stored)?
            .is_some()
            .then_some(id);
        let id = &store.latest_successor(id).await.map_err(stored)?;
        let item = self.own_assignment(generation, id).await?;
        let accepted = item.state == BotAssignmentState::Accepted;
        let idle_followed = item.profile_id == FOLLOWED_AGENT
            && item
                .session_id
                .as_deref()
                .and_then(|handle| self.agent_presence.get(handle))
                .is_none_or(|presence| presence.state == AgentPresenceState::Done);
        // What Alera dispatched was checked then, and what goes on from accepted
        // work is that work. Only an idle Agent of the user gets new work here.
        let continuation = !store
            .continued_assignments(&[id.as_str()])
            .await
            .map_err(stored)?
            .is_empty();
        let new_work = idle_followed && !accepted && !continuation;
        let exception = if new_work && !item.is_of_a_bot() {
            let chat = self
                .management_agent
                .mcp_session_owner(generation)
                .map_err(action_error)?;
            self.enforce_dispatch(
                chat.as_deref(),
                &item.agent_type,
                &mut Default::default(),
                dispatch,
            )
            .await?
        } else {
            None
        };
        let preferences = store.management_preferences().await.map_err(stored)?;
        if !preferences.preferences.mcp_auto_approve {
            return Err(HostError::state(
                "The user reviews every action. Use alera.propose_agent_message.",
            ));
        }
        let state = store
            .bot_dispatch_state(&item.bot_id)
            .await
            .map_err(stored)?;
        if state.paused_reason.is_some() {
            return Err(HostError::state(
                "This Bot is paused. Only the user can resume it.",
            ));
        }
        if item.is_external() {
            return self.message_external_work(&item, text).await;
        }
        let item = match item.is_of_a_bot() {
            true if can_be_told(&item) => item,
            true => {
                return Err(HostError::state(
                    "This work of the Bot has ended. Give it new work with alera.assign_bot.",
                ))
            }
            false => match self.bring_back_worker(item.clone()).await {
                Ok(item) => item,
                Err(error) if is_temporary_bring_back_error(&error) => item,
                Err(error) => return Err(with_next_step(error)),
            },
        };
        let chat = self.management_agent.mcp_session_owner(generation);
        let about = match chat.map_err(action_error)? {
            Some(chat) => self.message_behind(&chat, Some(id)).await.map_err(stored)?,
            None => None,
        };
        let bots = self.bots().await?;
        let name = bots
            .bot(&item.bot_id)
            .map_or_else(String::new, |bot| bot.name.clone());
        let instructions = if !item.is_of_a_bot()
            && (accepted || (item.profile_id == FOLLOWED_AGENT && title.is_some()))
        {
            self.dispatch_instructions(&item.project_id).await
        } else {
            None
        };
        let message = store
            .post_bot_instruction_with_dispatch_note(
                &name,
                &item,
                text,
                about.as_deref(),
                instructions.as_deref(),
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        self.notice_room(message.project_id.as_deref());
        if let Some(title) = title {
            match (&item.tab_id, &item.session_id) {
                (Some(tab), Some(session)) if !item.is_of_a_bot() => {
                    self.await_title((tab, session), Some(&message.id), text, title)
                        .await;
                }
                _ => {
                    let work = TitledWork::OfBot(&item.id);
                    let waits = store
                        .await_work_title(work, Some(&message.id), text, title, Utc::now())
                        .await;
                    waits.map_err(stored)?;
                }
            }
        }
        // Later messages keep their place behind earlier ones.
        let first = store
            .open_room_messages()
            .await
            .map_err(stored)?
            .into_iter()
            .find(|open| {
                let target = open.target.as_ref();
                target.is_some_and(|target| {
                    target.kind == RoomTargetKind::Assignment && target.id == *id
                })
            });
        if first.is_some_and(|first| first.id == message.id) && !item.is_of_a_bot() {
            if let Err(error) = self.tell_room_worker(&message, id).await {
                tracing::warn!("a message of a Bot waits for the next look: {error}");
            }
        }
        self.look_at_rooms();
        let now = store.room_message(&message.id).await.map_err(stored)?;
        let delivery = now.as_ref().and_then(|msg| msg.delivery);
        let reason = now.as_ref().and_then(|msg| msg.problem.clone());
        let (kind, note) = match delivery {
            Some(RoomDelivery::Queued) if item.is_of_a_bot() => (
                "messageQueued",
                "Queued. The Bot gets it in a moment, or when it has finished what it does now."
                    .to_owned(),
            ),
            Some(RoomDelivery::Queued) => (
                "messageQueued",
                format!(
                    "Queued; it was not sent yet and is sent automatically in order once ready. {}",
                    reason
                        .as_deref()
                        .unwrap_or("An earlier message goes first.")
                ),
            ),
            Some(RoomDelivery::Failed) => (
                "messageFailed",
                format!(
                    "Not sent: {}",
                    reason
                        .as_deref()
                        .unwrap_or("The worker is no longer reachable.")
                ),
            ),
            Some(RoomDelivery::Uncertain) => (
                "messageUncertain",
                format!(
                    "Outcome unknown: {}",
                    reason
                        .as_deref()
                        .unwrap_or("The worker changed while it was being sent. Inspect before retrying.")
                ),
            ),
            _ => (
                "messageSent",
                "It was handed to the Agent, which reads it as soon as it can, also while it works."
                    .to_owned(),
            ),
        };
        let next = match accepted {
            true => " This work stays accepted. What the Agent does now is new work with an ID of its own, which alera.list_assignments shows as soon as the Agent begins.",
            false => "",
        };
        let mut receipt = json!({"kind":kind,"assignmentId":id,"messageId":message.id,"link":message_link(&message.id),
            "deliveryStatus":delivery,"note":format!("{note}{next} Alera sends you a message when the Agent has answered, also while its own work still runs in the background, and when it has finished. So end your turn.")});
        // Named by the user, also when nothing limits the Agents: a handover
        // must leave this work with that one.
        if dispatch.user_message_id.is_some() {
            let (_, work_type) = store
                .bot_assignment_dispatch_meta(id)
                .await
                .map_err(stored)?;
            store
                .set_bot_assignment_dispatch_meta(id, true, work_type.as_deref())
                .await
                .map_err(stored)?;
        }
        if let Some(renewal) = self.renewal_note(&message.id, item.tab_id.as_deref()).await {
            receipt["newConversation"] = json!(renewal);
            receipt["note"] = json!(format!(
                "{renewal} {}",
                receipt["note"].as_str().unwrap_or_default()
            ));
        }
        if let Some(id) = exception {
            receipt["userNamedAgentMessageId"] = json!(id);
        }
        if let Some(reason) = reason {
            receipt["reason"] = json!(reason);
        } else if delivery == Some(RoomDelivery::Queued) && !item.is_of_a_bot() {
            receipt["reason"] = json!("An earlier message goes first.");
        }
        if let Some(old) = forwarded {
            receipt["forwardedFrom"] = json!(old);
            receipt["note"] = json!(format!(
                "The work of {old} was handed over, so this went to assignment {id}, which continues it. {}",
                receipt["note"].as_str().unwrap_or_default()
            ));
        }
        Ok(receipt)
    }

    /// Whether the Terminal the assignment names is still the same process.
    pub(super) fn can_reach(&self, item: &BotAssignment) -> bool {
        can_be_told(item) && (item.is_of_a_bot() || self.runs_in_its_terminal(item))
    }

    pub(super) fn runs_in_its_terminal(&self, item: &BotAssignment) -> bool {
        let live = item.session_id.as_deref();
        live.and_then(|id| self.sessions.get(id))
            .is_some_and(|live| live.running() && Some(live.instance_id()) == item.session_instance)
    }
}
