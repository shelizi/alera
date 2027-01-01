//! Keeps the Agent of the group lead running, so it answers at once and its
//! models are always known. Starting it sends nothing to it.
use super::room_lead_changes::CONFIRM;
use super::{ServerActor, ServerCommand};
use anyhow::Result;
use serde_json::Value;
use std::time::Duration;
use tokio::time::Instant;

/// A command that connects for a moment does not start the lead.
const SETTLE: Duration = Duration::from_millis(1500);
const WATCH_EVERY: Duration = Duration::from_secs(1);
/// Keeps an Agent that ends right after its start from starting in a loop.
const START_SPACING: Duration = Duration::from_secs(5);
const WAIT_FOR_SLOT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct LeadPresence {
    timer: Option<tokio::task::JoinHandle<()>>,
    starting: bool,
    failures: u32,
    /// Its conversation was given up, and the new one has not opened yet.
    renewed: bool,
    not_before: Option<Instant>,
    /// How often the Agent was started again to look for an account.
    account_looks: u32,
    look_for_account: Option<Instant>,
    /// Since when a lead is wanted and Claude Code is not there.
    pub(super) without_claude: Option<Instant>,
    /// Why there is no lead yet, for the apps.
    pub(super) missing: Value,
    /// The Agent and model the apps were told about last.
    pub(super) shown: Option<Value>,
}

impl Drop for LeadPresence {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

fn wait_after(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0 => START_SPACING.as_secs(),
        1 => 60,
        2 => 5 * 60,
        _ => 30 * 60,
    })
}

/// Until the user has signed in. Every look starts the Agent again.
fn next_account_look(looks: u32) -> Duration {
    Duration::from_secs(60 * [1, 2, 5, 10][looks.min(3) as usize])
}

impl LeadPresence {
    /// A change by the user is worth another try right away.
    pub(super) fn forget_failures(&mut self) {
        self.failures = 0;
        self.renewed = false;
        self.not_before = None;
    }

    /// Somebody opened the choice of models. Another click changes nothing.
    pub(super) fn look_for_account_now(&mut self) {
        let last = self.not_before;
        if last.is_none_or(|last| last + START_SPACING < Instant::now()) {
            self.look_for_account = Some(Instant::now());
        }
    }

    fn started(&mut self, now: Instant) {
        self.starting = true;
        self.not_before = Some(now + START_SPACING);
    }

    fn failed(&mut self, now: Instant) {
        self.starting = false;
        self.failures += 1;
        self.not_before = Some(now + wait_after(self.failures));
    }
}

impl ServerActor {
    pub(super) fn look_at_lead_in(&mut self, wait: Duration) {
        let inbox = self.inbox.clone();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = inbox.send(ServerCommand::LeadTick);
        });
        if let Some(old) = self.rooms.lead.timer.replace(timer) {
            old.abort();
        }
    }

    pub(super) fn notice_client_for_lead(&mut self) {
        let waits = self.rooms.lead.timer.as_ref();
        if self.rooms.enabled && waits.is_none_or(|timer| timer.is_finished()) {
            self.look_at_lead_in(SETTLE);
        }
    }

    /// It comes a moment after the answer.
    pub(super) fn look_for_suggestion(&mut self) {
        if self.management_agent.awaits_suggestion() {
            self.look_at_lead_in(CONFIRM);
        }
    }

    /// Without an app or a phone the Host may still end by itself.
    fn lead_is_wanted(&self) -> bool {
        self.has_authenticated_clients()
            || self.config.persistent
            || self.mobile_gateway.is_some()
            || self.account_push.relay_task.is_some()
    }

    pub(super) async fn keep_lead_online(&mut self) {
        if self.disposed || !self.rooms.enabled {
            return;
        }
        let told = self.show_lead_changes().await;
        if !self.lead_is_wanted() {
            return self.management_agent.keep_online(None);
        }
        if let Err(error) = self.look_at_lead().await {
            tracing::warn!("the lead could not be kept online: {error}");
            self.rooms.lead.failed(Instant::now());
            self.look_at_lead_in(wait_after(self.rooms.lead.failures));
        }
        self.look_for_fresh_chat(told).await;
    }

    async fn look_at_lead(&mut self) -> Result<()> {
        let state = self.runtime_store.room_state().await?;
        let bots = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let lead = state.lead_bot_id.as_deref().and_then(|id| bots.bot(id));
        // It is always there. An earlier version could archive it.
        if let Some(id) = lead.filter(|bot| bot.archived).map(|bot| bot.id.clone()) {
            let saved = self
                .runtime_store
                .edit_management_bots(None, |all| {
                    for bot in all.bots.iter_mut().filter(|bot| bot.id == id) {
                        bot.archived = false;
                    }
                    Ok(())
                })
                .await?;
            self.notice_bots(saved.revision).await;
            self.look_at_lead_in(Duration::ZERO);
            return Ok(());
        }
        let Some(lead) = lead else {
            self.management_agent.keep_online(None);
            return Ok(());
        };
        // A conversation that broke is replaced once, not with every try.
        let chat = if self.rooms.lead.failures == 0 {
            self.room_chat(&lead.id, &lead.name).await?
        } else {
            let known = self.lead_chat(&lead.id).await;
            let known = known.map_err(|error| anyhow::anyhow!("{error}"))?;
            match known {
                Some((chat, _, _)) => chat,
                None => return Ok(()),
            }
        };
        self.management_agent.keep_online(Some(&chat));
        let live = self.management_agent.named_status(&chat);
        let phase = live.as_ref().and_then(|live| live["phase"].as_str());
        let now = Instant::now();
        if self.management_agent.named_is_active(&chat) {
            match phase {
                // Also one whose end is not complete yet.
                Some("starting" | "stopping" | "stopped" | "failed") => {
                    self.look_at_lead_in(WATCH_EVERY)
                }
                _ => {
                    self.rooms.lead.failures = 0;
                    self.rooms.lead.renewed = false;
                    if std::mem::take(&mut self.rooms.lead.starting) {
                        self.notice_room(None);
                    }
                    let live = live.as_ref();
                    if live.is_some_and(|live| live["signedOut"] == true) {
                        let idle = live.is_some_and(is_idle);
                        self.look_for_lead_account(&chat, now, idle).await?;
                        return Ok(());
                    }
                    self.rooms.lead.account_looks = 0;
                    self.rooms.lead.look_for_account = None;
                    if live.is_some_and(|live| live["configChangePending"] == true) {
                        self.look_at_lead_in(CONFIRM);
                    } else {
                        self.look_for_suggestion();
                    }
                }
            }
            return Ok(());
        }
        if self.rooms.lead.starting {
            let error = live.as_ref().and_then(|live| live["error"].as_str());
            if !self.rooms.lead.renewed && error.is_some_and(is_refusal) {
                self.renew_lead_conversation(&chat).await?;
                self.rooms.lead.starting = false;
                self.rooms.lead.renewed = true;
                self.look_at_lead_in(WATCH_EVERY);
                return Ok(());
            }
            self.rooms.lead.failed(now);
            self.notice_room(None);
        }
        if let Some(due) = self.rooms.lead.not_before.filter(|due| *due > now) {
            self.look_at_lead_in(due - now);
            return Ok(());
        }
        // Another conversation is not closed for this.
        if !self.management_agent.has_free_slot() {
            self.look_at_lead_in(WAIT_FOR_SLOT);
            return Ok(());
        }
        self.open_lead(&chat)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        self.rooms.lead.started(now);
        self.notice_room(None);
        self.look_at_lead_in(WATCH_EVERY);
        Ok(())
    }
}

impl ServerActor {
    /// An Agent that runs does not notice that the user signed in, so it is
    /// started again now and then. What the user chose is kept with the chat.
    async fn look_for_lead_account(&mut self, chat: &str, now: Instant, idle: bool) -> Result<()> {
        let lead = &mut self.rooms.lead;
        let wait = next_account_look(lead.account_looks);
        let due = *lead.look_for_account.get_or_insert(now + wait);
        if due > now {
            self.look_at_lead_in(due - now);
            return Ok(());
        }
        if !idle {
            self.look_at_lead_in(WAIT_FOR_SLOT);
            return Ok(());
        }
        lead.account_looks += 1;
        lead.look_for_account = None;
        lead.not_before = None;
        let live = self.management_agent.named_status(chat).unwrap_or_default();
        let stop = serde_json::json!({"managementSessionId":chat,"generation":live["generation"]});
        Box::pin(self.dispatch_management_agent("managementAgent.stop", &stop))
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        self.look_at_lead_in(WATCH_EVERY);
        Ok(())
    }

    /// The Agent no longer has the conversation. It would never open again, so
    /// the lead goes on in a new one that knows what was said.
    async fn renew_lead_conversation(&mut self, chat: &str) -> Result<()> {
        let record = self.runtime_store.management_session(chat).await?;
        if let Some(record) = record.filter(|record| record.native_session_id.is_some()) {
            tracing::warn!("the lead starts a new conversation, its last one was refused");
            self.continue_with(chat, record.revision, record.provider)
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?;
        }
        Ok(())
    }
}

fn is_idle(live: &Value) -> bool {
    live["phase"] == "ready"
        && live["turnId"].is_null()
        && live["permissions"].as_array().is_none_or(Vec::is_empty)
}

/// The Agent runs and answered, unlike one that is missing or hangs.
fn is_refusal(error: &str) -> bool {
    error.starts_with("ACP adapter rejected a request")
}

#[cfg(test)]
#[path = "room_lead_presence_tests.rs"]
mod tests;
