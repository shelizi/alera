//! A peer assignment stays in preparation until the PTY acknowledges Enter.
use super::{peer_dispatch_shell::PROMPT_NOT_DELIVERABLE, ServerActor, ServerCommand};
use crate::terminal_host::{
    orchestration::{
        agent_presence::ManagementInputPermit,
        agent_prompt_injection::{
            build_agent_prompt_paste_bytes, build_plain_startup_command_bytes, AGENT_PROMPT_SUBMIT,
        },
    },
    session::PtyWriteCompletion,
};
use alera_core::runtime::{BotAssignmentEvent, RoomDelivery, RoomDeliveryEvent};
use chrono::Utc;
use serde_json::Value;
use std::time::{Duration, Instant};

type Key = (String, u64);
// Allow slower CLI Agents to render their composer on busy machines.
const LIMIT: Duration = Duration::from_secs(30);

pub(super) struct Pending {
    assignment: String,
    message: String,
    tab: String,
    deadline: Instant,
    /// The user ended the access and let this work go on.
    kept: bool,
    stage: Stage,
}
enum Stage {
    Launch,
    Waiting(String),
    Writing(ManagementInputPermit),
}

impl ServerActor {
    pub(super) async fn await_peer_start(
        &mut self,
        assignment: &str,
        message: &str,
        receipt: &Value,
    ) {
        let id = receipt["sessionId"].as_str().unwrap_or_default().to_owned();
        let session = self.sessions.get(&id);
        let key = (id, session.map_or(0, |s| s.instance_id()));
        let pending = Pending {
            assignment: assignment.into(),
            message: message.into(),
            tab: session.map_or_else(String::new, |s| s.tab_id.clone()),
            deadline: Instant::now() + LIMIT,
            kept: false,
            stage: Stage::Launch,
        };
        if session.is_none() || self.agent_identity_probe.peer_starts.contains_key(&key) {
            self.settle_peer_start(key, pending, false).await;
            return;
        }
        self.agent_identity_probe
            .peer_starts
            .insert(key.clone(), pending);
        self.schedule_peer_check(key);
    }

    fn schedule_peer_check(&self, (session_id, instance): Key) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let _ = inbox.send(ServerCommand::PeerStartupCheck {
                session_id,
                instance,
            });
        });
    }

    pub(super) fn send_peer_command(
        &mut self,
        id: String,
        instance: u64,
        command: String,
        prompt: String,
    ) {
        let key = (id, instance);
        let Some(start) = self.agent_identity_probe.peer_starts.get_mut(&key) else {
            return;
        };
        let Some(session) = self.sessions.get_mut(&key.0) else {
            return;
        };
        if !matches!(start.stage, Stage::Launch)
            || session.instance_id() != instance
            || !session.running()
            || session.initial_agent_prompt_delivered
            || Instant::now() >= start.deadline
        {
            return;
        }
        let bytes = build_plain_startup_command_bytes(&command);
        if session
            .queue_write(
                PtyWriteCompletion::StartupPlain {
                    session_instance_id: instance,
                },
                &bytes,
            )
            .is_err()
        {
            start.deadline = Instant::now();
            return;
        }
        start.stage = Stage::Waiting(prompt);
        self.look_for_resumed_agent();
    }

    pub(super) async fn check_peer_startup(&mut self, id: String, instance: u64) {
        let key = (id, instance);
        let Some(start) = self.agent_identity_probe.peer_starts.get(&key) else {
            return;
        };
        let session = self.sessions.get(&key.0);
        if Instant::now() >= start.deadline
            || session.is_none_or(|s| {
                !s.running() || s.instance_id() != instance || s.tab_id != start.tab
            })
        {
            self.finish_peer_start(key, false).await;
            return;
        }
        let Stage::Waiting(prompt) = &start.stage else {
            self.schedule_peer_check(key);
            return;
        };
        let live = session.unwrap();
        if live.agent_identity.first_message_start.is_none()
            || self.agent_presence.asks_the_user(&key.0)
            || self.phone_is_writing(&key.0)
            || live.portable_prepare.is_some()
            || !live.moved_workspace_fence.is_empty()
            || matches!(
                live.driver,
                crate::terminal_host::session::SessionDriver::Mobile { .. }
            )
        {
            self.finish_peer_start(key, false).await;
            return;
        }
        let (Ok(agent), Some(shell)) = (live.first_message_provider(), live.shell()) else {
            self.look_for_resumed_agent();
            self.schedule_peer_check(key);
            return;
        };
        if self
            .agent_presence
            .get(&key.0)
            .is_some_and(|p| p.agent_type != agent || !p.state.accepts_injection())
        {
            self.finish_peer_start(key, false).await;
            return;
        }
        let Some(permit) = self.agent_presence.terminal_management_input_permit(&key.0) else {
            self.finish_peer_start(key, false).await;
            return;
        };
        let bytes = build_agent_prompt_paste_bytes(prompt);
        if !self.may_give_peer_task(&key).await {
            return;
        }
        let live = self.sessions.get_mut(&key.0).unwrap();
        live.agent_identity.first_message_sent = true;
        live.agent_identity.first_message_start = Some(live.output_stream_range().1);
        self.agent_identity_probe
            .peer_starts
            .get_mut(&key)
            .unwrap()
            .stage = Stage::Writing(permit.clone());
        if live
            .queue_write_deferred(
                PtyWriteCompletion::PeerPrompt {
                    session_instance_id: instance,
                    session_id: key.0.clone(),
                    inbox: self.inbox.downgrade(),
                    agent,
                    shell,
                    permit,
                },
                &bytes,
                Duration::from_millis(500),
                AGENT_PROMPT_SUBMIT,
            )
            .is_err()
        {
            self.finish_peer_start(key, false).await;
        } else {
            self.schedule_peer_check(key);
        }
    }

    /// The last look before Enter, after which the Agent has the task.
    pub(super) async fn peer_submit_allowed(
        &mut self,
        id: String,
        instance: u64,
        agent: &str,
    ) -> bool {
        self.peer_submit_ready(id.clone(), instance, agent)
            && self.may_give_peer_task(&(id, instance)).await
    }

    /// Stops the work when its source may not start it any more.
    pub(super) async fn may_give_peer_task(&mut self, key: &Key) -> bool {
        let Some(start) = self.agent_identity_probe.peer_starts.get(key) else {
            return false;
        };
        if start.kept {
            return true;
        }
        let assignment = start.assignment.clone();
        let Err(source) = self.check_peer_task(&assignment).await else {
            return true;
        };
        let assignments = [assignment];
        let stop = self.stop_peer_work_ids(&assignments, &source.runtime_id, &source.name);
        Box::pin(stop).await;
        self.notice_room(None);
        false
    }

    pub(super) fn keep_peer_start(&mut self, assignment: &str) {
        let starts = self.agent_identity_probe.peer_starts.values_mut();
        for start in starts.filter(|start| start.assignment == assignment) {
            start.kept = true;
        }
    }

    fn peer_submit_ready(&self, id: String, instance: u64, agent: &str) -> bool {
        let key = (id, instance);
        let Some(start) = self.agent_identity_probe.peer_starts.get(&key) else {
            return false;
        };
        let Stage::Writing(permit) = &start.stage else {
            return false;
        };
        let Some(live) = self.sessions.get(&key.0) else {
            return false;
        };
        permit.is_valid()
            && Instant::now() < start.deadline
            && live.instance_id() == instance
            && live.tab_id == start.tab
            && live.unreported_agent() == Some(agent)
            && live.agent_identity.detected == Some(agent)
            // A silent terminal has not confirmed that it consumed the paste.
            && live.agent_identity.first_message_start.is_some_and(|at| live.output_stream_range().1 > at)
            && !live.first_message_blocked()
            && !self.phone_is_writing(&key.0)
            && live.portable_prepare.is_none()
            && live.moved_workspace_fence.is_empty()
            && !matches!(
                live.driver,
                crate::terminal_host::session::SessionDriver::Mobile { .. }
            )
            && self
                .agent_presence
                .get(&key.0)
                .is_none_or(|p| p.agent_type == agent && p.state.accepts_injection())
    }

    /// The Agent of this work was not given its task yet.
    pub(super) fn waits_for_peer_task(&self, assignment: &str) -> bool {
        let starts = &self.agent_identity_probe.peer_starts;
        starts.values().any(|start| start.assignment == assignment)
    }

    pub(super) async fn cancel_peer_start(&mut self, assignment: &str) {
        let key = self
            .agent_identity_probe
            .peer_starts
            .iter()
            .find(|(_, p)| p.assignment == assignment)
            .map(|(key, _)| key.clone());
        if let Some(p) = key.and_then(|k| self.agent_identity_probe.peer_starts.remove(&k)) {
            if let Stage::Writing(permit) = p.stage {
                permit.revoke();
            }
            let _ = self
                .runtime_store
                .change_room_delivery(
                    &p.message,
                    RoomDeliveryEvent::SendFailed
                        .change()
                        .problem(Some("stopped")),
                )
                .await;
        }
    }

    pub(super) async fn finish_peer_start(&mut self, key: Key, success: bool) {
        let Some(start) = self.agent_identity_probe.peer_starts.remove(&key) else {
            return;
        };
        if let Stage::Writing(permit) = &start.stage {
            permit.revoke();
        }
        self.settle_peer_start(key, start, success).await;
    }

    async fn settle_peer_start(&mut self, (id, instance): Key, start: Pending, success: bool) {
        let event = if success {
            BotAssignmentEvent::Started {
                tab_id: start.tab,
                session_id: id.clone(),
                session_instance: instance,
            }
        } else {
            BotAssignmentEvent::Failed {
                error: PROMPT_NOT_DELIVERABLE.into(),
            }
        };
        let result = self
            .runtime_store
            .advance_bot_assignment(&start.assignment, event, Utc::now())
            .await;
        let Ok((item, true)) = result else {
            tracing::warn!("peer startup state was not recorded");
            return;
        };
        let (delivery, problem) = if success {
            if let Some(session) = self
                .sessions
                .get_mut(&id)
                .filter(|s| s.instance_id() == instance)
            {
                session.initial_agent_prompt_delivered = true;
            }
            if self.reports_automatically(&item.agent_type).await {
                let _ = self.expect_bot_worker(&item.id, Utc::now()).await;
            }
            self.note_shared_start(&item.id).await;
            (RoomDeliveryEvent::Written, None)
        } else {
            (RoomDeliveryEvent::SendFailed, Some(PROMPT_NOT_DELIVERABLE))
        };
        if let Err(error) = self
            .runtime_store
            .change_room_delivery(&start.message, delivery.change().problem(problem))
            .await
        {
            tracing::warn!(%error,"peer message delivery was not recorded");
        }
        self.announce_work(&item);
        self.notice_room(Some(&item.project_id));
    }
}
