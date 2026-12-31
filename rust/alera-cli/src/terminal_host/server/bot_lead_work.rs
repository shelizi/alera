//! The lead of the group chat gives work to another Bot, which does it in its
//! own chat with its own instructions and memory. The card, the report and the
//! check are those of an Agent. Such a Bot cannot hand the work on: Alera
//! refuses it here, whatever its instructions say. What an Agent program does
//! with helpers of its own never comes past Alera, so it is not concerned.
use super::management_action_requests::action_error;
use super::room_requests::stored;
use super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::management_work_mcp::{hands_work_on, WorkForBot};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    BotAssignment, NewBotAssignment, RoomTargetKind, BOT_ALREADY_WORKS, BOT_ASSIGNMENT_LIMIT,
    BOT_WORKTREE_BUSY, BOT_WORK_PAUSED, NOT_THE_LEAD,
};
use anyhow::Result;
use chrono::Utc;
use serde_json::{json, Value};

pub(super) const NO_HANDING_ON: &str = "The lead gave you this work, and work of the lead cannot be handed on through Alera: not to an Agent, not to another Bot and not into another Terminal. Nothing was sent. Do it yourself. The subagents built into your own program are not concerned and may be used. If someone else has to do a part, say in your report who and what.";

fn refusal(error: &anyhow::Error) -> HostError {
    HostError::state(match error.to_string().as_str() {
        NOT_THE_LEAD => "Only the lead of the group chat can give work to another Bot, and not to itself.".into(),
        BOT_ALREADY_WORKS => "This Bot already works on something of yours. Write to it with alera.message_worker, or wait for its report.".into(),
        BOT_ASSIGNMENT_LIMIT | BOT_WORK_PAUSED | BOT_WORKTREE_BUSY => {
            super::bot_worker_dispatch::refusal(error)
        }
        other => other.to_owned(),
    })
}

impl ServerActor {
    pub(super) async fn list_bots(&self, generation: &str) -> HostResult<Value> {
        let own = self.calling_bot(generation).await?;
        let store = &self.runtime_store;
        let lead = store.room_state().await.map_err(stored)?.lead_bot_id;
        let work = store.bot_work_under_way().await.map_err(stored)?;
        let bots = self.bots().await?;
        let items: Vec<Value> = bots
            .bots
            .iter()
            .filter(|bot| !bot.archived)
            .map(|bot| {
                let work = work
                    .iter()
                    .find(|item| item.worker_bot_id.as_ref() == Some(&bot.id));
                json!({"botId":bot.id,"name":bot.name,"purpose":bot.shared_purpose(),
                    "isLead":Some(&bot.id) == lead.as_ref(),"isYou":bot.id == own,
                    "worksOn":work.map(|item| json!({"title":item.title,"state":item.state}))})
            })
            .collect();
        let mut answer = json!({"kind":"bots","items":items});
        if lead.as_ref() == Some(&own) {
            answer["howToAssign"] = json!(crate::management_lead_rules::OTHER_BOTS);
        }
        Ok(answer)
    }

    /// The Agent of a Bot, for the icon of its card.
    async fn agent_of_bot(&self, bot: &str) -> HostResult<String> {
        let Some(chat) = self.chat_of_room_bot(bot).await? else {
            return Ok(String::new());
        };
        let record = self.runtime_store.management_session(&chat).await;
        let provider = record.map_err(stored)?.map(|record| json!(record.provider));
        Ok(provider
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    pub(super) async fn assign_bot(
        &mut self,
        generation: &str,
        work: WorkForBot,
    ) -> HostResult<Value> {
        let lead = self.calling_bot(generation).await?;
        let store = self.runtime_store.clone();
        let preferences = store.management_preferences().await.map_err(stored)?;
        if !preferences.preferences.mcp_auto_approve {
            return Err(HostError::state(
                "The user reviews every action, and work for a Bot has no review yet, so nothing was given out. Tell the user.",
            ));
        }
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?
            .ok_or_else(|| HostError::state("Only a chat of a Bot can use this tool."))?;
        let place = match &work.workspace_id {
            Some(id) => Some(self.management_workspace_target(id).await?),
            None => None,
        };
        let project = match (&place, work.project_id) {
            (Some(place), Some(project)) if place.project_id != project => {
                return Err(HostError::format("This workspace is not of that project."));
            }
            (Some(place), _) => place.project_id.clone(),
            (None, Some(project)) => {
                let known = store.find_project(&project).await.map_err(stored)?;
                known
                    .map(|known| known.id)
                    .ok_or_else(|| HostError::state("Project not found."))?
            }
            (None, None) => String::new(),
        };
        let agent_type = self.agent_of_bot(&work.bot_id).await?;
        let about = self.message_behind(&chat, None).await.map_err(stored)?;
        let place = place.as_ref();
        let of = |value: Option<&String>| value.cloned().unwrap_or_default();
        let new = NewBotAssignment {
            id: uuid::Uuid::new_v4().to_string(),
            bot_id: lead,
            chat_id: chat,
            title: work.title,
            task: work.text,
            project_id: project,
            workspace_id: of(place.map(|place| &place.workspace_id)),
            workspace_instance_id: of(place.map(|place| &place.instance_id)),
            workspace_name: of(place.map(|place| &place.name)),
            profile_id: String::new(),
            profile_name: String::new(),
            agent_type,
        };
        let (item, message) = store
            .create_bot_work(new, &work.bot_id, about.as_deref(), Utc::now())
            .await
            .map_err(|error| refusal(&error))?;
        self.notice_bot_work(&item.bot_id);
        Ok(
            json!({"kind":"workGivenToBot","assignmentId":item.id,"bot":item.profile_name,
            "state":item.state,"messageId":message.id,"link":message_link(&message.id),
            "reportsAutomatically":true,
            "note":"It gets the work as soon as it is free, and the user sees it in the group chat. Alera sends you a message when it has reported, so end your turn. It cannot hand this work on through Alera."}),
        )
    }

    /// The work of the lead that this message belongs to.
    pub(super) async fn lead_work_of(&self, message: &str) -> Result<Option<BotAssignment>> {
        let message = self.runtime_store.room_message(message).await?;
        let target = message.and_then(|message| message.target);
        let Some(target) = target.filter(|target| target.kind == RoomTargetKind::Assignment) else {
            return Ok(None);
        };
        let item = self.runtime_store.bot_assignment(&target.id).await?;
        Ok(item.filter(BotAssignment::is_of_a_bot))
    }

    /// The work of the lead a chat does in the turn that runs there. The turn
    /// counts as a whole, whatever else its Agent reads meanwhile.
    pub(super) async fn lead_work_in_turn(&self, chat: &str) -> Result<Option<BotAssignment>> {
        match self.management_agent.answers(chat) {
            Some(message) => self.lead_work_of(&message).await,
            None => Ok(None),
        }
    }

    /// A turn the program began by itself does not say what it is about, so it
    /// may belong to work the lead has not accepted yet.
    async fn may_go_on_with_lead_work(&self, chat: &str) -> HostResult<bool> {
        if !self.management_agent.is_on_its_own(chat) {
            return Ok(false);
        }
        let store = &self.runtime_store;
        let bots = store.management_bots().await.map_err(stored)?;
        let mut bots = bots.bots.iter();
        let Some(bot) = bots.find(|bot| bot.own_session_ids.iter().any(|own| own == chat)) else {
            return Ok(false);
        };
        store.has_open_bot_work(&bot.id).await.map_err(stored)
    }

    /// Refuses a tool that would hand work of the lead on. Without certainty
    /// about the turn nothing is handed on either.
    pub(super) async fn check_handing_on(
        &self,
        generation: &str,
        tool: &str,
        arguments: &Value,
    ) -> HostResult<()> {
        // Typing into an Agent is another way of telling it something. An
        // interrupt starts nothing, and a plain shell is like the own one.
        let types_to_agent = tool == "alera.propose_terminal_input"
            && arguments["mode"] != "interrupt"
            && arguments["handle"]
                .as_str()
                .is_some_and(|handle| self.agent_in(handle).is_some());
        if !hands_work_on(tool) && !types_to_agent {
            return Ok(());
        }
        let chat = self.management_agent.chat_of_program(generation);
        let Some(chat) = chat.map_err(action_error)? else {
            return Ok(());
        };
        match self.lead_work_in_turn(&chat).await.map_err(stored)? {
            Some(_) => Err(HostError::state(NO_HANDING_ON)),
            None if self.may_go_on_with_lead_work(&chat).await? => {
                Err(HostError::state(NO_HANDING_ON))
            }
            None => Ok(()),
        }
    }

    /// Call after messages were answered. The lead hears of the end of work.
    pub(super) async fn notice_lead_work(&self, answered: &[String]) -> Result<()> {
        for message in answered {
            if let Some(item) = self.lead_work_of(message).await? {
                self.announce_work(&item);
                self.notice_bot_work(&item.bot_id);
            }
        }
        Ok(())
    }

    pub(super) async fn follow_lead_work(&self) -> Result<()> {
        for item in self.runtime_store.follow_bot_work(Utc::now()).await? {
            self.announce_work(&item);
            self.notice_bot_work(&item.bot_id);
        }
        Ok(())
    }

    /// Ends the turn of the Bot, but never one that is about something else.
    pub(super) async fn stop_lead_work(&self, item: &BotAssignment) -> HostResult<BotAssignment> {
        let worker = item.worker_bot_id.as_deref().unwrap_or_default();
        let chat = self.chat_of_room_bot(worker).await?;
        let mut works = None;
        let mut unread = Vec::new();
        if let Some(chat) = chat {
            for (turn, message) in self.management_agent.waiting_messages(&chat) {
                let about = self.lead_work_of(&message).await.map_err(stored)?;
                if about.is_some_and(|about| about.id == item.id) {
                    unread.push((chat.clone(), turn));
                }
            }
            let now = self.lead_work_in_turn(&chat).await.map_err(stored)?;
            works = now.filter(|now| now.id == item.id).map(|_| chat);
        }
        let stopped = self
            .runtime_store
            .stop_bot_work(&item.id, Utc::now())
            .await
            .map_err(stored)?;
        // The Agent has these already, but must not begin with them.
        for (chat, turn) in unread {
            self.management_agent.withdraw(&chat, &turn);
        }
        if let Some(chat) = works {
            self.management_agent.stop_answer(&chat);
        }
        self.look_at_rooms();
        Ok(stopped)
    }
}

#[cfg(test)]
#[path = "bot_lead_work_tests.rs"]
mod tests;
