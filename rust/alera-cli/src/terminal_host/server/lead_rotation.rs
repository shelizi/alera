//! Quota failover belongs to the lead's durable chat. A worker's dispatch
//! preferences and any other Bot's conversation are independent.
use super::bot_chat_delivery::waits_for_user;
use super::room_lead::agent_name;
use super::{ServerActor, ServerCommand};
use crate::agent_quota::{agent_quota_verdict, QuotaVerdict};
use crate::management_agent::known_options;
use crate::management_bot_instructions::conversation_folder;
use alera_core::agent_order::{validate_agent_order, AgentOrderEntry};
use alera_core::management_acp::ManagementProvider as Provider;
use alera_core::runtime::{RoomChat, RoomDelivery, RoomMessage};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

const KEY: &str = "management.leadRotation.v1";
pub(super) const CONTINUATION: &str = "leadQuotaContinuation";
const EXHAUSTED: &str = "The lead switched because its quota ran out.";
const RESTORED: &str = "The lead returned to its first choice after quota recovery.";
const PAUSED: &str = "No lead Agent is available. Messages are queued until quota recovers.";
const RETRY_MS: i64 = 300_000;
const SETTLE_MS: i64 = 60_000;

struct LeadChange<'a> {
    bot: &'a str,
    chat: &'a str,
    revision: i64,
    from: Provider,
    to: Provider,
    entry: AgentOrderEntry,
    recovery: bool,
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Rotation {
    pub order: Vec<AgentOrderEntry>,
    chat: String,
    /// Provider-wide verdict, not a separate allowance for each model.
    exhausted: BTreeMap<Provider, Option<i64>>,
    skipped: BTreeMap<Provider, i64>,
    automatic: bool,
    paused: bool,
    manual_until: i64,
    switched_at: i64,
    /// Only an Agent that has not yet been given a turn may be skipped.
    checking: bool,
}

#[derive(Default)]
pub(super) struct Watch {
    pub held: Option<String>,
    pub next: Option<Duration>,
    pub checking_chat: Option<String>,
    pub fetch: Option<tokio::sync::oneshot::Receiver<Value>>,
    pub reading: Option<(tokio::time::Instant, Value)>,
}

fn provider(entry: &AgentOrderEntry) -> Option<Provider> {
    serde_json::from_value(json!(entry.agent)).ok()
}

pub(super) fn validate(order: &[AgentOrderEntry]) -> Result<(), String> {
    validate_agent_order(order)?;
    if order.iter().any(|row| provider(row).is_none()) {
        return Err("This Agent cannot lead the group chat.".into());
    }
    Ok(())
}

fn verdict(view: &Value, agent: Provider) -> QuotaVerdict {
    agent_quota_verdict(view, json!(agent).as_str().unwrap_or_default())
}

impl Rotation {
    fn bind(&mut self, chat: &str) {
        if self.chat != chat {
            *self = Self {
                order: std::mem::take(&mut self.order),
                chat: chat.into(),
                ..Self::default()
            };
        }
    }

    fn observe(&mut self, view: &Value, active: Provider, now: i64) {
        self.skipped.retain(|_, until| *until > now);
        for agent in self.order.iter().filter_map(provider).chain([active]) {
            match verdict(view, agent) {
                QuotaVerdict::Exhausted { resets_at } => {
                    if resets_at.is_none_or(|at| at > now) {
                        self.exhausted.insert(agent, resets_at);
                    }
                }
                QuotaVerdict::Available { .. } if now >= self.switched_at + SETTLE_MS => {
                    self.exhausted.remove(&agent);
                }
                _ => {}
            }
        }
        self.exhausted
            .retain(|_, until| until.is_none_or(|at| at > now));
    }

    fn candidate(
        &self,
        installed: &[Provider],
        view: &Value,
    ) -> Option<(Provider, AgentOrderEntry)> {
        self.order.iter().find_map(|entry| {
            let agent = provider(entry)?;
            if !installed.contains(&agent)
                || self.exhausted.contains_key(&agent)
                || self.skipped.contains_key(&agent)
                || signed_out(view, &entry.agent)
            {
                return None;
            }
            Some((agent, entry.clone()))
        })
    }

    fn wait(&self, now: i64) -> Duration {
        let next = self
            .exhausted
            .values()
            .flatten()
            .chain(self.skipped.values())
            .min()
            .copied();
        Duration::from_millis(
            next.map_or(RETRY_MS, |at| at.saturating_sub(now))
                .clamp(1000, RETRY_MS) as u64,
        )
    }
}

fn signed_out(view: &Value, agent: &str) -> bool {
    let mut rows = view["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["agent"] == agent)
        .peekable();
    rows.peek().is_some()
        && rows.all(|r| {
            let reason = r["reason"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            [
                "not logged in",
                "not signed in",
                "sign in required",
                "login required",
                "not authenticated",
            ]
            .iter()
            .any(|s| reason.contains(s))
        })
}

impl ServerActor {
    pub(super) async fn lead_rotation(&self) -> Result<Rotation> {
        let saved = self.runtime_store.get_metadata(KEY).await?;
        Ok(saved
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default())
    }

    async fn save_rotation(&self, state: &Rotation) -> Result<()> {
        self.runtime_store
            .set_metadata(KEY, &serde_json::to_string(state)?)
            .await
    }

    pub(super) async fn set_lead_order(&mut self, order: Vec<AgentOrderEntry>) -> Result<()> {
        self.save_rotation(&Rotation {
            order,
            ..Default::default()
        })
        .await?;
        self.rooms.rotation.held = None;
        self.rooms.rotation.checking_chat = None;
        let _ = self.inbox.send(ServerCommand::BotWakeTick);
        self.look_at_rooms();
        Ok(())
    }

    pub(super) async fn manual_lead_choice(&mut self, chat: &str) -> Result<()> {
        let mut state = self.lead_rotation().await?;
        if state.order.is_empty() {
            return Ok(());
        }
        let Some(bot) = self.runtime_store.room_state().await?.lead_bot_id else {
            return Ok(());
        };
        if !self
            .runtime_store
            .room_chats()
            .await?
            .iter()
            .any(|c| c.bot_id == bot && c.chat_id == chat && c.project_id.is_none())
        {
            return Ok(());
        }
        state.bind(chat);
        state.automatic = false;
        state.paused = false;
        state.checking = false;
        state.manual_until = Utc::now().timestamp_millis() + SETTLE_MS;
        state.skipped.clear();
        self.save_rotation(&state).await?;
        self.rooms.rotation.held = None;
        self.look_at_rooms();
        Ok(())
    }

    /// Commit the history cursor and the failed turn's unanswered messages
    /// together. Early answers, withdrawn messages and uncertain sends stay put.
    pub(super) async fn requeue_lead_turn(
        &self,
        chat: &RoomChat,
        until: i64,
        ids: &[String],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut state = self.lead_rotation().await?;
        let store = &self.runtime_store;
        if state.order.is_empty()
            || chat.project_id.is_some()
            || store.room_state().await?.lead_bot_id.as_ref() != Some(&chat.bot_id)
        {
            return Ok(false);
        }
        let Some(record) = store.management_session(&chat.chat_id).await? else {
            return Ok(false);
        };
        state.bind(&chat.chat_id);
        state.exhausted.insert(record.provider, None);
        state.manual_until = 0;
        state.switched_at = now.timestamp_millis();
        state.automatic = true;
        state.checking = false;
        let mut tx = store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let moved = sqlx::query(
            "UPDATE roomChats SET postedSequence=? WHERE chatId=? AND postedSequence=?",
        )
        .bind(until)
        .bind(&chat.chat_id)
        .bind(chat.posted_sequence)
        .execute(&mut *tx)
        .await?;
        if moved.rows_affected() != 1 {
            return Ok(true);
        }
        for id in ids {
            sqlx::query("UPDATE roomMessages SET delivery='queued',problem=? WHERE id=? AND chatId=? AND delivery='answering'")
                .bind(CONTINUATION)
                .bind(id)
                .bind(&chat.chat_id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("INSERT INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
            .bind(KEY)
            .bind(serde_json::to_string(&state)?)
            .bind(now.to_rfc3339())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.notice_room(None);
        Ok(true)
    }

    pub(super) async fn rotate_lead(
        &mut self,
        open: &[RoomMessage],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut state = self.lead_rotation().await?;
        let formerly_held = self.rooms.rotation.held.take();
        self.rooms.rotation.next = None;
        self.rooms.rotation.checking_chat = None;
        if state.order.is_empty() {
            return Ok(false);
        }
        let store = self.runtime_store.clone();
        let Some(bot) = store.room_state().await?.lead_bot_id else {
            return Ok(false);
        };
        let Some((chat, revision, active)) = self
            .lead_chat(&bot)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?
        else {
            return Ok(false);
        };
        let mut switched = false;
        let mut retry_soon = false;
        let original = state.clone();
        state.bind(&chat);
        let now = now.timestamp_millis();
        let queued = open.iter().any(|m| {
            m.target.as_ref().is_some_and(|t| t.id == bot)
                && m.delivery == Some(RoomDelivery::Queued)
        });
        let live = self.management_agent.named_status(&chat);
        let busy = live.as_ref().is_some_and(|l| {
            matches!(
                l["phase"].as_str(),
                Some("running" | "cancelling" | "starting" | "stopping")
            ) || l["turnId"].is_string()
                || l["configChangePending"] == true
        }) || open.iter().any(|m| {
            m.chat_id.as_ref() == Some(&chat)
                && matches!(
                    m.delivery,
                    Some(RoomDelivery::Answering | RoomDelivery::Sending)
                )
        });
        let view = self
            .rotation_quotas(
                &state.order,
                active,
                queued || busy || state.automatic || state.paused,
            )
            .await?;
        state.observe(&view, active, now);
        let gated = live
            .as_ref()
            .is_some_and(|l| waits_for_user(l) || l["signedOut"] == true);
        let unavailable = live.as_ref().is_some_and(|l| {
            l["phase"] == "failed"
                && l["error"].as_str().is_some_and(|s| {
                    let text = s.to_ascii_lowercase();
                    [
                        "not signed in",
                        "not logged in",
                        "login required",
                        "authentication required",
                        "not installed",
                    ]
                    .iter()
                    .any(|p| text.contains(p))
                })
        });
        if state.checking && !busy && (gated || unavailable) {
            state.skipped.insert(active, now + RETRY_MS);
        } else if state.checking
            && (busy && live.as_ref().is_some_and(|l| l["phase"] == "running")
                || live
                    .as_ref()
                    .is_some_and(|l| l["phase"] == "ready" && !gated))
        {
            state.checking = false;
        }
        let out = state.exhausted.contains_key(&active) || state.skipped.contains_key(&active);
        let first = state.order.first().and_then(provider);
        let recovery = state.automatic
            && first != Some(active)
            && !queued
            && !busy
            && !gated
            && now >= state.switched_at + SETTLE_MS
            && first.is_some_and(|p| matches!(verdict(&view, p), QuotaVerdict::Available { .. }));
        if out && now >= state.manual_until {
            self.rooms.rotation.held = Some(bot.clone());
        }
        if !busy && now >= state.manual_until && (out || recovery) && (!gated || state.checking) {
            let prefs = store.management_preferences().await?;
            let mut installed = self
                .installed_providers(prefs.revision, &prefs.preferences)
                .await;
            for session in store.list_management_sessions(false).await? {
                if self
                    .management_agent
                    .named_status(&session.id)
                    .is_some_and(|l| l["signedOut"] == true || waits_for_user(&l))
                {
                    installed.retain(|p| *p != session.provider);
                }
            }
            if let Some((next, entry)) = state
                .candidate(&installed, &view)
                .filter(|(p, _)| out || Some(*p) == first)
            {
                match self
                    .change_lead(LeadChange {
                        bot: &bot,
                        chat: &chat,
                        revision,
                        from: active,
                        to: next,
                        entry,
                        recovery: !out,
                    })
                    .await
                {
                    Ok(()) => {
                        state.automatic = Some(next) != first;
                        state.checking = true;
                        state.paused = false;
                        state.switched_at = now;
                        self.rooms.rotation.held = None;
                        switched = true;
                    }
                    Err(error) => {
                        tracing::warn!(%error, chat = %chat, provider = ?next, "lead rotation could not switch Agent");
                        state.skipped.insert(next, now + RETRY_MS);
                        if out {
                            self.rooms.rotation.held = Some(bot.clone());
                            retry_soon = state.candidate(&installed, &view).is_some();
                        }
                    }
                }
            } else if out && !state.paused {
                let all = store.management_bots().await?;
                if let Some(lead) = all.bot(&bot) {
                    store
                        .post_room_bot_note(&bot, &lead.name, PAUSED, Utc::now())
                        .await?;
                }
                state.paused = true;
                state.automatic = true;
                self.notice_room(None);
            }
        } else if !out && state.paused {
            state.paused = false;
        }
        if !out && first == Some(active) {
            state.automatic = false;
        }
        if state.checking {
            self.rooms.rotation.checking_chat = Some(chat);
        }
        if state.automatic || state.paused || out || state.checking {
            self.rooms.rotation.next = Some(state.wait(now));
        }
        if retry_soon
            || (state.checking && (queued || live.is_some()) && !state.paused && !unavailable)
        {
            self.rooms.rotation.next = Some(Duration::from_secs(1));
        }
        if formerly_held.is_some() && self.rooms.rotation.held.is_none() {
            let _ = self.inbox.send(ServerCommand::BotWakeTick);
        }
        if original != state {
            self.save_rotation(&state).await?;
        }
        Ok(switched)
    }

    async fn change_lead(&mut self, change: LeadChange<'_>) -> Result<()> {
        let LeadChange {
            bot,
            chat,
            revision,
            from,
            to,
            entry,
            recovery,
        } = change;
        let switch = json!({"managementSessionId":chat,"expectedRevision":revision,"provider":to});
        Box::pin(self.handle_management_session_request("managementAgent.switchAgent", &switch))
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        self.rooms.opening.remove(chat);
        let folder = conversation_folder(&self.runtime_dir, chat);
        let id = chat.to_owned();
        tokio::task::spawn_blocking(move || {
            known_options::prefer(&folder, &id, to, entry.model, entry.effort)
        })
        .await??;
        let all = self
            .edit_bots(None, |all| {
                let lead = all
                    .bots
                    .iter_mut()
                    .find(|b| b.id == bot)
                    .ok_or_else(|| anyhow::anyhow!("Lead unavailable"))?;
                lead.provider = json!(to).as_str().map(str::to_owned);
                Ok(())
            })
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if let Some(lead) = all.bot(bot) {
            let why = if recovery { RESTORED } else { EXHAUSTED };
            let text = format!("{why}\n{} → {}", agent_name(from), agent_name(to));
            self.runtime_store
                .post_room_bot_note(bot, &lead.name, &text, Utc::now())
                .await?;
        }
        self.rooms.lead.forget_failures();
        self.look_at_lead_in(Duration::ZERO);
        self.notice_room(None);
        self.look_at_rooms();
        let _ = self.inbox.send(ServerCommand::BotWakeTick);
        Ok(())
    }
}

#[cfg(test)]
#[path = "lead_rotation_tests.rs"]
mod tests;
