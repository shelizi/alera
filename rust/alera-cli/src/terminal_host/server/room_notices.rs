//! Tells the user about what no status of an Agent says: work that failed or
//! was lost, and a choice a Bot put into the group chat.
use super::{ServerActor, ServerCommand};
use crate::terminal_host::protocol::event;
use crate::terminal_host::push_notifications::{PushEvent, PushLocation};
use alera_core::runtime::{
    without_question_details, BotAssignment, BotAssignmentState, RoomMessage,
};
use chrono::Utc;
use serde_json::json;

const MAX_TITLE: usize = 120;

pub(crate) struct RoomNotice {
    pub(super) kind: &'static str,
    /// The assignment, or the message with the question.
    pub(super) id: String,
    title: String,
    agent_name: String,
    /// None for a Bot.
    agent_type: Option<String>,
    project_id: Option<String>,
    workspace_id: Option<String>,
    tab_id: Option<String>,
    session_id: Option<String>,
}

fn one_line(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(MAX_TITLE).collect()
}

impl ServerActor {
    /// Call when the state of a work was stored for the first time.
    pub(super) fn announce_work(&self, item: &BotAssignment) {
        let kind = match item.state {
            BotAssignmentState::Failed => "failed",
            BotAssignmentState::Lost | BotAssignmentState::Uncertain => "lost",
            _ => return,
        };
        self.announce(RoomNotice {
            kind,
            id: item.id.clone(),
            title: one_line(&item.title),
            agent_name: item.profile_name.clone(),
            agent_type: Some(item.agent_type.clone()),
            project_id: Some(item.project_id.clone()),
            workspace_id: Some(item.workspace_id.clone()),
            tab_id: item.tab_id.clone(),
            session_id: item.session_id.clone(),
        });
    }

    pub(super) async fn announce_question(&self, id: &str) {
        let asked: Option<RoomMessage> = match self.runtime_store.room_message(id).await {
            Ok(asked) => asked,
            Err(error) => {
                tracing::warn!("a question was not announced: {error}");
                None
            }
        };
        if let Some(asked) = asked {
            let known = self.runtime_store.room_questions(id).await;
            let details = known.ok().flatten().and_then(|known| known.details);
            let words = without_question_details(&asked.text, details.as_deref());
            let said = alera_core::chat_card::words(words);
            let title = one_line(said.lines().next().unwrap_or_default());
            self.announce(RoomNotice {
                kind: "question",
                id: asked.id,
                title,
                agent_name: asked.author_name,
                agent_type: None,
                project_id: asked.project_id,
                workspace_id: asked.workspace_id,
                tab_id: None,
                session_id: None,
            });
        }
    }

    /// An external Agent did not answer a wake, so it may be waiting for the
    /// user to approve the call where it runs. Told once for each wake.
    pub(super) async fn announce_unclaimed_wake(&self, assignment: &str, attempt: i64) {
        let item = match self.runtime_store.bot_assignment(assignment).await {
            Ok(Some(item)) => item,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!("an unanswered wake was not announced: {error}");
                return;
            }
        };
        self.announce(RoomNotice {
            kind: "externalWaiting",
            id: format!("{}:{attempt}", item.id),
            title: one_line(&item.title),
            agent_name: item.profile_name,
            agent_type: Some(item.agent_type),
            project_id: Some(item.project_id),
            workspace_id: Some(item.workspace_id),
            tab_id: None,
            session_id: None,
        });
    }

    /// Nothing here is about one project or Agent.
    pub(super) fn announce_wake_limit(&self, kind: &'static str, id: String, title: &str, bot: &str) {
        self.announce(RoomNotice {
            kind,
            id,
            title: one_line(title),
            agent_name: bot.to_owned(),
            agent_type: None,
            project_id: None,
            workspace_id: None,
            tab_id: None,
            session_id: None,
        });
    }

    fn announce(&self, notice: RoomNotice) {
        let _ = self.inbox.send(ServerCommand::RoomNotice(Box::new(notice)));
    }

    pub(super) async fn handle_room_notice(&mut self, notice: RoomNotice) {
        let store = &self.runtime_store;
        let project = match &notice.project_id {
            Some(id) => store.find_project(id).await.ok().flatten(),
            None => None,
        };
        let project = project.map(|project| project.name);
        self.broadcast_authenticated_local(event(
            "roomNotice",
            json!({"kind":notice.kind,"id":notice.id,"title":notice.title,
                "agentName":notice.agent_name,"projectId":notice.project_id,
                "projectName":project,"workspaceId":notice.workspace_id,
                "tabId":notice.tab_id,"sessionId":notice.session_id}),
        ));
        self.push_room_notice(notice, project).await;
    }

    /// A phone gets the kind and the place, never the words.
    async fn push_room_notice(&mut self, notice: RoomNotice, project_name: Option<String>) {
        let enabled = self.runtime_store.mobile_push_settings().await;
        if !enabled.is_ok_and(|settings| settings.enabled && settings.attention) {
            return;
        }
        let now = Utc::now();
        let key = format!("room:{}", notice.id);
        let damper = &mut self.account_push.damper;
        if !damper.should_deliver(&key, notice.kind, now, true, now) {
            return;
        }
        let workspace = match &notice.workspace_id {
            Some(id) => self.runtime_store.find_workspace(id).await.ok().flatten(),
            None => None,
        };
        let location = PushLocation {
            terminal_session_id: notice.session_id,
            workspace_id: notice.workspace_id,
            tab_id: notice.tab_id,
            project_name,
            workspace_name: workspace.map(|workspace| workspace.name),
            // A title can repeat what the Agent was told.
            tab_title: None,
        };
        let agent = notice.agent_type.as_deref();
        self.enqueue_push_event(PushEvent::room_notice(notice.kind, agent, location));
    }
}

#[cfg(test)]
#[path = "room_notices_tests.rs"]
mod room_notices_tests;
