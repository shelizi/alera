//! The title of an Agent says what it does right now, in its tab and in the
//! group chat. A title that came with a message counts once the Agent reads
//! that message, and a name the user gave to the tab stays above all.
//! A failure here is only logged: it must never affect work or Agent status.
use super::agent_title_state::{is_manual, AgentTitleState};
use super::room_requests::stored;
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ServerActor;
use crate::agent_status::{holds_message, AgentHookEvent};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::agent_descriptor::agent_descriptor;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, PendingWorkTitle, TitleGiven, TitledWork, WorkspaceTabRecord,
};
use anyhow::Result;
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

/// What a Hook says about the messages its Agent was given.
#[derive(Clone, Copy)]
pub(super) struct TitleMoment<'a> {
    pub prompt: &'a str,
    pub state: AgentPresenceState,
    pub was_busy: bool,
    pub interrupted: bool,
}

/// Whether the title of a tab came with the work, so it can still make way
/// for one from AI Assist.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TitleOrigin {
    Given,
    /// Alera took it from the task, because none was given.
    Derived,
}

impl TitleOrigin {
    pub(super) fn of(given: Option<&str>) -> Self {
        given.map_or(Self::Derived, |_| Self::Given)
    }
}

fn log(error: impl std::fmt::Display) {
    tracing::warn!("the title of a work was not kept: {error}");
}

impl ServerActor {
    pub(super) async fn remember_agent_model(&self, tab_id: &str, model: &str) -> HostResult<()> {
        if model.trim().is_empty() {
            return Ok(());
        }
        let handler = WorkspaceTabStoreHandler::new(&self.runtime_store);
        let Some(mut tab) = handler.find(tab_id).await? else {
            return Ok(());
        };
        let mut state = AgentTitleState::read(&tab).unwrap_or_else(|| AgentTitleState::new(false));
        state.known_model = Some(model.to_owned());
        state.write(&mut tab);
        handler.upsert(tab).await?;
        Ok(())
    }

    pub(super) async fn mark_agent_opened_by_lead(&self, tab_id: &str) -> HostResult<()> {
        let handler = WorkspaceTabStoreHandler::new(&self.runtime_store);
        let Some(mut tab) = handler.find(tab_id).await? else {
            return Ok(());
        };
        let mut state = AgentTitleState::read(&tab).unwrap_or_else(|| AgentTitleState::new(false));
        state.opened_by_lead = true;
        state.write(&mut tab);
        handler.upsert(tab).await?;
        Ok(())
    }

    pub(super) async fn mark_agent_opened_by_lead_bot(
        &self,
        bot_id: &str,
        tab_id: &str,
    ) -> HostResult<()> {
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        if state.lead_bot_id.as_deref() == Some(bot_id) {
            self.mark_agent_opened_by_lead(tab_id).await?;
        }
        Ok(())
    }

    /// Call when a message with other work was handed to an Agent, before the
    /// Agent can have read it.
    pub(super) async fn await_title(
        &mut self,
        (tab, session): (&str, &str),
        message: Option<&str>,
        text: &str,
        title: &str,
    ) {
        let result: Result<()> = async {
            let store = self.runtime_store.clone();
            let agent = self.agent_in(session);
            let reports = match &agent {
                Some(agent) => self.reports_automatically(agent).await,
                None => false,
            };
            if !reports {
                // Nothing would say when it reads the message.
                self.name_work(tab, session, title, true).await;
                return Ok(());
            }
            let now = Utc::now();
            store
                .await_work_title(TitledWork::Tab(tab), message, text, title, now)
                .await?;
            if let Some(tab) = store.find_workspace_tab(tab).await? {
                if !is_manual(&tab) {
                    let before = automatic_title(&tab);
                    self.session_names
                        .expect(session, before.as_deref(), text, title);
                }
            }
            Ok(())
        }
        .await;
        result.unwrap_or_else(log);
    }

    /// The title of what the Agent just began or read, or None.
    pub(super) async fn title_of_moment(
        &mut self,
        event: &AgentHookEvent,
        moment: TitleMoment<'_>,
    ) -> Option<String> {
        let store = self.runtime_store.clone();
        let pending = store.pending_work_titles(&event.tab_id).await;
        let pending = pending.map_err(log).ok().filter(|all| !all.is_empty())?;
        let (never, rest): (Vec<_>, Vec<_>) = pending
            .into_iter()
            .partition(|title| title.given == TitleGiven::Never);
        let read = self.last_read(event, moment, &rest).await;
        let mut settled: Vec<i64> = never.iter().map(|title| title.id).collect();
        settled.extend(
            rest.iter()
                .take(read.map_or(0, |at| at + 1))
                .map(|title| title.id),
        );
        if !settled.is_empty() {
            store.settle_work_titles(&settled).await.unwrap_or_else(log);
        }
        Some(rest.into_iter().nth(read?)?.title)
    }

    /// The newest of these messages that the Agent has read.
    async fn last_read(
        &self,
        event: &AgentHookEvent,
        moment: TitleMoment<'_>,
        given: &[PendingWorkTitle],
    ) -> Option<usize> {
        if !moment.prompt.trim().is_empty() {
            let named = given
                .iter()
                .rposition(|title| holds_message(moment.prompt, &title.text));
            if named.is_some() {
                return named;
            }
        }
        let ended =
            moment.state == AgentPresenceState::Done && moment.was_busy && !moment.interrupted;
        let waits_here = given
            .iter()
            .position(|title| title.given == TitleGiven::NotYet);
        let handed = &given[..waits_here.unwrap_or(given.len())];
        let last = handed.len().checked_sub(1)?;
        if event.agent_type == "claude" {
            // It writes down what it took from its queue.
            let queue =
                super::agent_context_transcript::prompt_queue(&self.runtime_store, event).await;
            if let Some(queue) = queue {
                let holds = |all: &[String], title: &PendingWorkTitle| {
                    all.iter().any(|text| holds_message(text, &title.text))
                };
                return handed.iter().rposition(|title| {
                    let waits = holds(&queue.waiting, title);
                    !waits
                        && (ended
                            || title.given == TitleGiven::Answered
                            || holds(&queue.taken, title))
                });
            }
        }
        match moment.state {
            // Nothing says which message it is, so it is the one it was given.
            AgentPresenceState::Working if !moment.was_busy && moment.prompt.trim().is_empty() => {
                Some(last)
            }
            AgentPresenceState::Done if ended => Some(last),
            _ => None,
        }
    }

    pub(super) async fn work_before(&self, session: &str) -> Option<String> {
        let work = self.bot_worker(session).await;
        work.map_err(log).ok().flatten().map(|work| work.id)
    }

    /// Accepted work goes on as work of its own, which is there only now.
    pub(super) async fn name_work_after(
        &mut self,
        event: &AgentHookEvent,
        before: Option<&str>,
        title: Option<&str>,
        state: AgentPresenceState,
    ) {
        let (tab, session) = (&event.tab_id, &event.terminal_session_id);
        match title {
            Some(title) if state == AgentPresenceState::Done => {
                self.name_current(session, title, false).await;
            }
            Some(title) => self.name_work(tab, session, title, true).await,
            None => {
                let work = self.bot_worker(session).await.map_err(log).ok().flatten();
                let new = work.filter(|work| before.is_some_and(|before| before != work.id));
                if let Some(work) = new {
                    self.name_tab(tab, session, &work.title, TitleOrigin::Derived)
                        .await;
                }
            }
        }
    }

    /// Names the tab and the work in it. `other_work` leaves what was said
    /// before under its earlier name.
    pub(super) async fn name_work(
        &mut self,
        tab: &str,
        session: &str,
        title: &str,
        other_work: bool,
    ) {
        self.name_tab(tab, session, title, TitleOrigin::Given).await;
        self.name_current(session, title, other_work).await;
    }

    async fn name_current(&self, session: &str, title: &str, other_work: bool) {
        let result: Result<()> = async {
            let Some(item) = self.bot_worker(session).await? else {
                return Ok(());
            };
            // What was accepted keeps its name. A further turn is new work.
            if item.state != BotAssignmentState::Accepted {
                self.name_assignment(&item.id, title, other_work).await?;
            }
            Ok(())
        }
        .await;
        result.unwrap_or_else(log);
    }

    pub(super) async fn name_assignment(
        &self,
        id: &str,
        title: &str,
        other_work: bool,
    ) -> Result<()> {
        let named = self
            .runtime_store
            .name_assignment(id, title, other_work, Utc::now())
            .await?;
        if let Some(item) = named {
            self.notice_bot_work(&item.bot_id);
            self.notice_room(item.project());
            self.notice_room_agents();
        }
        Ok(())
    }

    pub(super) async fn name_tab(
        &mut self,
        id: &str,
        session: &str,
        title: &str,
        origin: TitleOrigin,
    ) {
        let result: HostResult<()> = async {
            let store = self.runtime_store.clone();
            let handler = WorkspaceTabStoreHandler::new(&store);
            let Some(mut tab) = handler.find(id).await? else {
                return Ok(());
            };
            let mut state =
                AgentTitleState::read(&tab).unwrap_or_else(|| AgentTitleState::new(false));
            let before = automatic_title(&tab);
            state.automatic = Some(title.to_owned());
            if origin == TitleOrigin::Given {
                // A title for this work must not be made up any more.
                state.attempted = true;
            }
            state.write(&mut tab);
            if !is_manual(&tab) {
                self.cancel_agent_title_job(id);
                set_automatic(&mut tab, title);
                self.session_names.settle(session, before.as_deref(), title);
            }
            let workspace = tab.workspace_id.clone();
            handler.upsert(tab).await?;
            self.broadcast_workspace_tabs_changed(Some(&workspace));
            Ok(())
        }
        .await;
        result.unwrap_or_else(log);
    }

    /// The user named this tab, so its Agent hears of no other name.
    pub(super) fn keep_name_of_user(&self, tab: &WorkspaceTabRecord) {
        let session = super::terminal_startup_commands::terminal_session_id(tab);
        self.session_names.forget(&session);
        // Its work is shown under the same name.
        self.notice_room(None);
    }

    /// The user does not want an own name for this tab any more.
    pub(super) async fn use_automatic_title(&mut self, id: &str) -> HostResult<WorkspaceTabRecord> {
        let store = self.runtime_store.clone();
        let handler = WorkspaceTabStoreHandler::new(&store);
        let mut tab = handler
            .find(id)
            .await?
            .filter(|tab| matches!(tab.kind.as_str(), "terminal" | "codex"))
            .ok_or_else(|| HostError::state("Workspace tab not found."))?;
        if !is_manual(&tab) {
            return Ok(tab);
        }
        self.cancel_agent_title_job(id);
        let session = super::terminal_startup_commands::terminal_session_id(&tab);
        let work = self.bot_worker(&session).await.map_err(stored)?;
        let work = work.filter(|work| work.state != BotAssignmentState::Accepted);
        let known = automatic_title(&tab).or_else(|| work.map(|work| work.title));
        if let Some(title) = known {
            set_automatic(&mut tab, &title);
            self.session_names.settle(&session, None, &title);
            let tab = handler.upsert(tab).await?;
            self.broadcast_workspace_tabs_changed(Some(&tab.workspace_id));
            self.notice_room(None);
            return Ok(tab);
        }
        // The program says what it is from now on, or AI Assist does.
        let agent = self.agent_in(&session);
        tab.title = agent
            .as_deref()
            .map_or("Terminal", |agent| {
                agent_descriptor(agent).map_or(agent, |known| known.display_name)
            })
            .to_owned();
        tab.payload["manualTitle"] = json!(false);
        tab.payload["agentTitleSource"] = Value::Null;
        tab.payload["agentTitleStatus"] = json!("idle");
        tab.payload["agentTitleRevision"] = json!(Uuid::new_v4().to_string());
        let mut state = AgentTitleState::read(&tab).unwrap_or_else(|| AgentTitleState::new(false));
        state.eligible = true;
        state.attempted = false;
        state.write(&mut tab);
        let tab = handler.upsert(tab).await?;
        self.broadcast_workspace_tabs_changed(Some(&tab.workspace_id));
        self.notice_room(None);
        if agent.is_some() && !state.initial_prompt.is_empty() {
            self.queue_agent_title(tab.clone(), state, None).await?;
        }
        Ok(handler.find(id).await?.unwrap_or(tab))
    }

    /// The lead changes only the name. Its Agent is told nothing.
    pub(super) async fn rename_work(
        &mut self,
        generation: &str,
        id: &str,
        title: &str,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        self.own_assignment(generation, id).await?;
        let id = store.newest_continuation(id).await.map_err(stored)?;
        let item = self.own_assignment(generation, &id).await?;
        self.name_assignment(&id, title, false)
            .await
            .map_err(stored)?;
        let mut note = "The new name shows in the group chat.";
        if let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) {
            // The tab may show other work by now.
            let current = self.bot_worker(session).await.map_err(stored)?;
            if current.is_some_and(|current| current.id == id) {
                self.name_tab(tab, session, title, TitleOrigin::Given).await;
                let tab = store.find_workspace_tab(tab).await.map_err(stored)?;
                note = match tab.is_some_and(|tab| is_manual(&tab)) {
                    true => "The user gave the tab a name of its own, which stays. This name shows when the user goes back to the automatic title.",
                    false => "The new name shows in the tab and in the group chat.",
                };
            }
        }
        Ok(json!({"kind":"workRenamed","assignmentId":id,"title":title,"note":note}))
    }

    /// Work of a Bot has no tab. It has the name of a message once the Bot
    /// reads that message in its chat.
    pub(super) async fn look_at_titles_of_bots(&self) -> Result<()> {
        let store = &self.runtime_store;
        for pending in store.pending_titles_of_bots().await? {
            let Some(work) = pending.assignment_id.as_deref() else {
                continue;
            };
            let read = match pending.given {
                TitleGiven::NotYet => continue,
                TitleGiven::Never => false,
                TitleGiven::Answered => true,
                TitleGiven::Handed => {
                    let chat = match &pending.message_id {
                        Some(message) => store.room_message(message).await?,
                        None => None,
                    };
                    let chat = chat.and_then(|message| message.chat_id);
                    let reads = chat.and_then(|chat| self.management_agent.reads(&chat));
                    if !reads.is_some_and(|read| {
                        read["message"].as_str() == pending.message_id.as_deref()
                    }) {
                        continue;
                    }
                    true
                }
            };
            store.settle_work_titles(&[pending.id]).await?;
            if read {
                let begins = pending.given == TitleGiven::Handed;
                self.name_assignment(work, &pending.title, begins).await?;
            }
        }
        Ok(())
    }

    /// What each work is called where the user sees it: as its tab while that
    /// tab has a fixed name and still belongs to the work.
    pub(super) async fn shown_titles(
        &self,
        items: &[BotAssignment],
    ) -> HostResult<HashMap<String, String>> {
        let current: Vec<_> = items
            .iter()
            .filter(|item| {
                item.state != BotAssignmentState::Accepted && self.runs_in_its_terminal(item)
            })
            .filter_map(|item| Some((item, item.tab_id.as_deref()?)))
            .collect();
        let tabs: Vec<&str> = current.iter().map(|(_, tab)| *tab).collect();
        let titles = self.runtime_store.fixed_tab_titles(&tabs).await;
        let titles = titles.map_err(stored)?;
        Ok(current
            .into_iter()
            .filter_map(|(item, tab)| {
                let (title, talk) = titles.get(tab)?;
                // Another conversation in the same Terminal is not this work.
                let same = item.conversation_id.is_none()
                    || talk.is_none()
                    || item.conversation_id == *talk;
                same.then(|| (item.id.clone(), title.clone()))
            })
            .collect())
    }
}

/// The last name that Alera gave this tab.
fn automatic_title(tab: &WorkspaceTabRecord) -> Option<String> {
    AgentTitleState::read(tab)?.automatic
}

fn set_automatic(tab: &mut WorkspaceTabRecord, title: &str) {
    tab.title = title.to_owned();
    // Older clients already honor manualTitle over OSC titles.
    tab.payload["manualTitle"] = json!(true);
    tab.payload["agentTitleSource"] = json!("assigned");
    tab.payload["agentTitleStatus"] = json!("idle");
    tab.payload["agentTitleRevision"] = json!(Uuid::new_v4().to_string());
}

#[cfg(test)]
#[path = "work_titles_tests.rs"]
mod tests;
