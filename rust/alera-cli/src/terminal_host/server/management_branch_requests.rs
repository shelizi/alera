//! Taking a message back, continuing a chat in a new one, and the files and
//! tool results that belong to a chat.
use super::management_session_requests::{fields, id, input, view};
use super::ServerActor;
use crate::management_agent::{attachments, handoff};
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::{management_acp::ManagementProvider, runtime::BotAssignment};
use serde_json::{json, Value};

fn unavailable<E>(_: E) -> HostError {
    HostError::state("Management session unavailable.")
}

fn conflict() -> HostError {
    HostError::conflict(
        "management_session_revision_conflict",
        "Management session changed elsewhere.",
        json!({}),
    )
}

/// The message a request is about, by its place in the conversation.
fn place(payload: &Value) -> HostResult<(&str, i64)> {
    let cursor = payload["cursor"]
        .as_i64()
        .filter(|cursor| *cursor > 0)
        .ok_or_else(|| HostError::format("Invalid cursor."))?;
    Ok((input(payload, "generation")?, cursor))
}

impl ServerActor {
    /// The Bot this chat belongs to.
    pub(super) async fn owner_of(&self, chat: &str) -> HostResult<Option<String>> {
        let all = self.bots().await?;
        let mut bots = all.bots.into_iter();
        Ok(bots
            .find(|bot| bot.session_ids.iter().any(|known| known == chat))
            .map(|bot| bot.id))
    }

    /// Each Agent gets back what was chosen for it before.
    pub(super) async fn keep_agent_choices(
        &self,
        id: &str,
        from: ManagementProvider,
        to: ManagementProvider,
    ) {
        let folder = conversation_folder(&self.runtime_dir, id);
        let session = id.to_owned();
        let kept = tokio::task::spawn_blocking(move || {
            handoff::change_choices(&folder, &session, from, to)
        })
        .await;
        if !matches!(kept, Ok(Ok(()))) {
            tracing::warn!("the choices for the previous Agent were not kept");
        }
    }

    /// Leaves what is saved of a conversation for its next Agent session.
    /// Another Agent also gets a summary with the open `work`, and a new
    /// conversation of the lead the `fresh` one the Host wrote.
    pub(super) async fn hand_over(
        &self,
        id: &str,
        work: Option<Vec<BotAssignment>>,
        fresh: Option<String>,
    ) -> HostResult<()> {
        let mut events = Vec::new();
        let mut after = 0;
        loop {
            let page = self
                .runtime_store
                .management_history_page(id, after, 128)
                .await
                .map_err(unavailable)?;
            let next = page["nextSequence"].as_i64().unwrap_or(after);
            if let Some(items) = page["items"].as_array() {
                events.extend(items.iter().map(|item| item["event"].clone()));
            }
            if next <= after {
                break;
            }
            after = next;
        }
        let folder = conversation_folder(&self.runtime_dir, id);
        let session = id.to_owned();
        let fresh_brief = fresh;
        tokio::task::spawn_blocking(move || {
            // A brief of the Host says something even without a history.
            if events.is_empty() && fresh_brief.is_none() {
                handoff::discard(&folder, &session);
                return Ok(());
            }
            let brief = fresh_brief.or_else(|| work.map(|work| handoff::brief(&events, &work)));
            handoff::prepare(
                &folder,
                &session,
                &handoff::transcript(&events),
                brief.as_deref().unwrap_or_default(),
            )
        })
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| HostError::state("The conversation could not be handed over."))
    }

    pub(super) async fn rewind_session(&mut self, payload: &Value) -> HostResult<Value> {
        fields(
            payload,
            &[
                "managementSessionId",
                "expectedRevision",
                "generation",
                "cursor",
            ],
        )?;
        let id = id(payload)?;
        let (generation, cursor) = place(payload)?;
        let revision = payload["expectedRevision"]
            .as_i64()
            .ok_or_else(|| HostError::format("Expected management session revision."))?;
        self.runtime_store
            .management_session(id)
            .await
            .map_err(unavailable)?
            .filter(|record| !record.archived && record.revision == revision)
            .ok_or_else(conflict)?;
        if !self.management_agent.release(id).await {
            return Err(HostError::state(
                "Wait for the current response, or cancel it, before going back.",
            ));
        }
        let record = self
            .runtime_store
            .rewind_management_session(id, revision, generation, cursor)
            .await
            .map_err(|error| match error.to_string() {
                text if text.contains("revision_conflict") => conflict(),
                _ => HostError::state("The message is no longer saved."),
            })?;
        self.hand_over(id, None, None).await?;
        self.notice_management_session(id).await;
        Ok(view(&record, None, false))
    }

    pub(super) async fn fork_bot_session(&mut self, payload: &Value) -> HostResult<Value> {
        fields(
            payload,
            &[
                "sourceSessionId",
                "managementSessionId",
                "title",
                "generation",
                "cursor",
            ],
        )?;
        let target = id(payload)?;
        let source = input(payload, "sourceSessionId")?;
        let before = match payload.get("cursor") {
            None => None,
            Some(_) => Some(place(payload)?),
        };
        let record = self
            .runtime_store
            .management_session(source)
            .await
            .map_err(unavailable)?
            .filter(|record| record.id != target)
            .ok_or_else(|| unavailable(()))?;
        let running = self
            .management_agent
            .named_status(source)
            .is_some_and(|live| !live["turnId"].is_null());
        if before.is_none() && running {
            return Err(HostError::state("Wait for the current response first."));
        }
        if !running && self.management_agent.flush_named(source).await.is_err() {
            tracing::warn!("a chat was forked without its unsaved end");
        }
        let owner = self.owner_of(source).await?;
        let mut create = json!({"managementSessionId":target,"title":input(payload, "title")?,
            "provider":record.provider});
        let method = match owner {
            Some(bot) => {
                create["botId"] = json!(bot);
                "managementAgent.createBotSession"
            }
            None => {
                create["mcpEnabled"] = json!(record.mcp_enabled);
                "managementAgent.createSession"
            }
        };
        let created = Box::pin(self.dispatch_management_agent(method, &create)).await?;
        self.runtime_store
            .copy_management_history(source, target, before)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.hand_over(target, None, None).await?;
        self.notice_management_session(target).await;
        Ok(created)
    }

    pub(super) async fn tool_detail(&self, payload: &Value) -> HostResult<Value> {
        fields(
            payload,
            &["managementSessionId", "generation", "toolCallId"],
        )?;
        let id = id(payload)?;
        let (generation, call) = (input(payload, "generation")?, input(payload, "toolCallId")?);
        let live = self.management_agent.live_tool_detail(id, generation, call);
        let detail = match live {
            Some(detail) => Some(detail),
            None => self
                .runtime_store
                .management_tool_detail(id, generation, call)
                .await
                .map_err(unavailable)?,
        };
        Ok(json!({"toolCallId":call,"detail":detail.filter(|detail| !detail.is_empty())}))
    }

    pub(super) async fn upload_attachment(&self, payload: &Value) -> HostResult<Value> {
        fields(
            payload,
            &["managementSessionId", "uploadId", "name", "offset", "data"],
        )?;
        let session = id(payload)?.to_owned();
        self.runtime_store
            .management_session(&session)
            .await
            .map_err(unavailable)?
            .filter(|record| !record.archived)
            .ok_or_else(|| unavailable(()))?;
        let folder = conversation_folder(&self.runtime_dir, &session);
        let upload = input(payload, "uploadId")?.to_owned();
        let name = input(payload, "name")?.to_owned();
        let data = input(payload, "data")?.to_owned();
        let offset = payload["offset"]
            .as_u64()
            .ok_or_else(|| HostError::format("Invalid offset."))?;
        tokio::task::spawn_blocking(move || {
            attachments::upload(&folder, &session, &upload, &name, offset, &data)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| HostError::state("The file could not be attached."))
    }

    pub(super) async fn attachments_for(
        &self,
        payload: &Value,
    ) -> HostResult<Vec<attachments::Attachment>> {
        let requested = payload["attachments"].clone();
        if requested.is_null() {
            return Ok(Vec::new());
        }
        let session = id(payload)?.to_owned();
        let folder = conversation_folder(&self.runtime_dir, &session);
        // Looking for a file can be slow, on a network drive for example.
        tokio::task::spawn_blocking(move || {
            attachments::resolve(&folder, &session, &requested, true)
        })
        .await
        .map_err(|_| HostError::state("Attachments could not be read."))?
        .map_err(HostError::format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::{
        client::ClientHandle,
        server::{actor_test_harness::test_actor, ClientState},
    };
    use std::collections::HashMap;

    async fn call(actor: &mut ServerActor, method: &str, payload: Value) -> HostResult<Value> {
        actor
            .handle_management_agent_request(1, &format!("managementAgent.{method}"), &payload)
            .await
    }

    #[tokio::test]
    async fn a_chat_goes_back_and_branches_with_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let clients = HashMap::from([(1, ClientState::local(app, true))]);
        let mut actor = test_actor(&dir, clients, HashMap::new()).await;
        let [bot, chat, fork] = [0; 3].map(|_| uuid::Uuid::new_v4().to_string());
        let bots = json!([{"id":bot,"name":"Scout","purpose":"","sharesPurpose":true,
            "archived":false,"sessionIds":[],"provider":"claude"}]);
        call(
            &mut actor,
            "saveBots",
            json!({"expectedRevision":0,"bots":bots}),
        )
        .await
        .unwrap();
        call(
            &mut actor,
            "createBotSession",
            json!({"botId":bot,"managementSessionId":chat}),
        )
        .await
        .unwrap();
        let generation = uuid::Uuid::new_v4().to_string();
        let store = actor.runtime_store.clone();
        store
            .begin_management_native_open(&chat, &generation, None)
            .await
            .unwrap();
        let events: Vec<_> = ["blue", "green"]
            .iter()
            .enumerate()
            .map(|(i, text)| alera_core::runtime::ManagementStoredEvent {
                cursor: i as i64 + 1,
                event: json!({"kind":"userPrompt","text":text}),
            })
            .collect();
        store
            .append_management_history(&chat, &generation, &events)
            .await
            .unwrap();
        let branch = json!({"sourceSessionId":chat,"managementSessionId":fork,"title":"Fork",
            "generation":generation,"cursor":2});
        for _ in 0..2 {
            call(&mut actor, "forkBotSession", branch.clone())
                .await
                .unwrap();
        }
        let all = actor.bots().await.unwrap();
        assert_eq!(all.bots[0].session_ids, [chat.clone(), fork.clone()]);
        let home = actor.runtime_dir.join("bots").join(&bot);
        let earlier =
            |id: &str| std::fs::read_to_string(home.join(format!("earlier-chat-{id}.md")));
        let text = earlier(&fork).unwrap();
        assert!(text.contains("blue") && !text.contains("green"));

        let back = |revision: i64, cursor: i64| {
            json!({"managementSessionId":chat,
            "expectedRevision":revision,"generation":generation,"cursor":cursor})
        };
        assert!(call(&mut actor, "rewindSession", back(4, 2)).await.is_err());
        let done = call(&mut actor, "rewindSession", back(0, 2)).await.unwrap();
        assert_eq!(done["record"]["historyEpoch"], 1);
        assert_eq!(done["recoveryRequired"], false);
        assert!(!earlier(&chat).unwrap().contains("green"));
        call(&mut actor, "rewindSession", back(1, 1)).await.unwrap();
        assert!(earlier(&chat).is_err());

        let detail =
            json!({"managementSessionId":chat,"generation":generation,"toolCallId":"none"});
        let detail = call(&mut actor, "toolDetail", detail).await.unwrap();
        assert!(detail["detail"].is_null());
        let upload = uuid::Uuid::new_v4().to_string();
        let part = json!({"managementSessionId":chat,"uploadId":upload,"name":"a.txt","offset":0,"data":"YQ=="});
        call(&mut actor, "uploadAttachment", part).await.unwrap();
        let mut adapter = actor.management_agent.test_idle(&chat);
        let live = actor.management_agent.named_status(&chat).unwrap();
        let send = json!({"managementSessionId":chat,"generation":live["generation"],
            "text":"","attachments":[{"id":upload}]});
        call(&mut actor, "prompt", send).await.unwrap();
        assert_eq!(adapter.prompt().as_deref(), Some(""));
        assert!(call(&mut actor, "rewindSession", back(2, 1)).await.is_err());
    }
}
