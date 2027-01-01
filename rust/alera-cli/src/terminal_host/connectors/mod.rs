//! Wakes external Agents and tells the user about their work. It runs beside
//! the Host's loop and reads what is stored, so no tool and no request decides
//! what is sent or where to.

mod events;
mod secrets;
mod slack;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alera_core::runtime::{
    BotAssignment, BotAssignmentState, Connector, ConnectorSend, ConnectorSendKey, ExternalWork,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use tokio::sync::mpsc::UnboundedSender;

use crate::terminal_host::server::ServerCommand;

pub(crate) use events::wake_words;
use events::{events, notice_words, Event, Kind};
pub(crate) use secrets::{SecretStore, SystemSecrets};
pub(crate) use slack::{is_slack_webhook, Outcome, SlackClient, SlackEndpoints};
use slack::{retry_delay, Disable};

pub(crate) const SLACK: &str = "slack";
pub(crate) const TEST_WORDS: &str = "Alera 連線測試";
const LOOK_EVERY: Duration = Duration::from_secs(5);
const BETWEEN_MESSAGES: Duration = Duration::from_secs(1);
const HINT_AFTER: chrono::Duration = chrono::Duration::minutes(10);
/// Work that ended longer ago is not looked at any more.
const ENDED_FOR: chrono::Duration = chrono::Duration::days(1);

pub(crate) struct ConnectorWorker {
    pub(crate) store: RuntimeStore,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) slack: SlackClient,
    pub(crate) inbox: UnboundedSender<ServerCommand>,
    pub(crate) pause: Duration,
    pub(crate) seen: Mutex<Seen>,
}

/// What was already looked at, so that a quiet tick only reads and never takes
/// the write lock of the store.
#[derive(Default)]
pub(crate) struct Seen {
    connectors: String,
    works: HashMap<String, String>,
}

pub(crate) fn spawn(
    store: RuntimeStore,
    secrets: Arc<dyn SecretStore>,
    inbox: UnboundedSender<ServerCommand>,
) {
    let Some(slack) = SlackClient::new(SlackEndpoints::default()) else {
        tracing::warn!("connectors are off: no HTTP client could be built");
        return;
    };
    let worker = ConnectorWorker {
        store,
        secrets,
        slack,
        inbox,
        pause: BETWEEN_MESSAGES,
        seen: Mutex::default(),
    };
    tokio::spawn(async move {
        if let Err(error) = worker.store.interrupt_connector_sends().await {
            tracing::warn!(%error, "interrupted connector sends were not marked");
        }
        while !worker.inbox.is_closed() {
            if let Err(error) = worker.tick(Utc::now()).await {
                tracing::warn!(%error, "connectors could not be looked after");
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}

/// A secret without blocking an async task. An error means that the store
/// could not be read now, not that there is none.
pub(crate) async fn load_secret(
    secrets: &Arc<dyn SecretStore>,
    name: Option<&str>,
) -> Result<Option<String>, ()> {
    let Some(name) = name.map(str::to_owned) else {
        return Ok(None);
    };
    let secrets = secrets.clone();
    tokio::task::spawn_blocking(move || secrets.load(&name))
        .await
        .map_err(|_| ())?
}

/// What happened before a connector was on, or before it served a project, is
/// never sent afterwards.
pub(crate) async fn skip_past_events(
    store: &RuntimeStore,
    connector: &str,
    projects: &[String],
    now: DateTime<Utc>,
) -> Result<()> {
    for (item, _, events) in works(store, now).await? {
        if !projects.contains(&item.project_id) {
            continue;
        }
        for event in events {
            store
                .add_connector_send(&key(&item, connector, event), false)
                .await?;
        }
    }
    Ok(())
}

async fn works(
    store: &RuntimeStore,
    now: DateTime<Utc>,
) -> Result<Vec<(BotAssignment, ExternalWork, Vec<Event>)>> {
    let mut works = Vec::new();
    for (id, _) in store.connector_works(now - ENDED_FOR).await? {
        if let Some(found) = work(store, &id).await? {
            works.push(found);
        }
    }
    Ok(works)
}

async fn work(
    store: &RuntimeStore,
    id: &str,
) -> Result<Option<(BotAssignment, ExternalWork, Vec<Event>)>> {
    let (Some(item), Some(work)) = (
        store.bot_assignment(id).await?,
        store.external_work(id).await?,
    ) else {
        return Ok(None);
    };
    let messages = store.external_messages(id).await?;
    let events = events(item.state, work.claimed_at.is_some(), &messages);
    Ok(Some((item, work, events)))
}

fn key(item: &BotAssignment, connector: &str, event: Event) -> ConnectorSendKey {
    ConnectorSendKey {
        assignment_id: item.id.clone(),
        connector_id: connector.to_owned(),
        kind: event.kind.as_str().to_owned(),
        attempt: event.attempt,
    }
}

/// Whether the settings of this connector let this kind be sent.
fn configured(connector: &Connector, kind: Kind) -> bool {
    let notify = &connector.config.notify;
    let notice =
        |on: bool| on && connector.webhook_ref.is_some() && connector.notify_problem.is_none();
    match kind {
        Kind::Wake => connector.token_ref.is_some(),
        Kind::Claimed => notice(notify.claimed),
        Kind::Question => notice(notify.question),
        Kind::Reported => notice(notify.reported),
        Kind::Accepted => notice(notify.accepted),
    }
}

impl ConnectorWorker {
    pub(crate) async fn tick(&self, now: DateTime<Utc>) -> Result<()> {
        self.note_new_events(now).await?;
        let mut sent = false;
        for send in self.store.due_connector_sends(now).await? {
            if sent {
                tokio::time::sleep(self.pause).await;
            }
            sent = self.send(send, now).await?;
        }
        self.hint_unclaimed(now).await
    }

    async fn note_new_events(&self, now: DateTime<Utc>) -> Result<()> {
        let mut connectors = self.store.connectors().await?;
        connectors.retain(|connector| connector.enabled && connector.kind == SLACK);
        if connectors.is_empty() {
            return Ok(());
        }
        let external = self.store.external_settings().await?.enabled;
        let settings = format!("{external}{connectors:?}");
        for (id, stamp) in self.store.connector_works(now - ENDED_FOR).await? {
            {
                let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
                if seen.connectors != settings {
                    seen.connectors.clone_from(&settings);
                    seen.works.clear();
                }
                if seen.works.get(&id) == Some(&stamp) {
                    continue;
                }
            }
            if let Some((item, work, events)) = work(&self.store, &id).await? {
                let known = self.store.connector_sends_of(&id).await?;
                for connector in &connectors {
                    if !connector.projects.contains(&item.project_id) {
                        continue;
                    }
                    // One who was woken and has not claimed yet reads what was
                    // added since when claiming, so is not woken a second time.
                    let woken = work.claimed_at.is_none()
                        && known.iter().any(|send| {
                            send.key.connector_id == connector.id
                                && send.key.kind == Kind::Wake.as_str()
                                && matches!(
                                    send.state.as_str(),
                                    "queued" | "sending" | "sent" | "uncertain"
                                )
                        });
                    for event in &events {
                        let key = key(&item, &connector.id, *event);
                        if known.iter().any(|send| send.key == key) {
                            continue;
                        }
                        let send = external
                            && event.wanted
                            && configured(connector, event.kind)
                            && !(woken && event.kind == Kind::Wake);
                        self.store.add_connector_send(&key, send).await?;
                    }
                }
            }
            let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
            seen.works.insert(id, stamp);
        }
        Ok(())
    }

    /// True when a request was made.
    async fn send(&self, send: ConnectorSend, now: DateTime<Utc>) -> Result<bool> {
        let key = &send.key;
        let connector = self.store.connector(&key.connector_id).await?;
        let found = work(&self.store, &key.assignment_id).await?;
        let external = self.store.external_settings().await?.enabled;
        let (Some(kind), Some(connector), Some((item, work, events))) =
            (Kind::parse(&key.kind), connector, found)
        else {
            return self.skip(key, now).await;
        };
        let wanted = events
            .iter()
            .any(|event| event.kind == kind && event.attempt == key.attempt && event.wanted);
        // A notification stays true after a later one of its kind, and so does
        // the first wake while nobody has claimed the work.
        let unclaimed = work.claimed_at.is_none() && item.state == BotAssignmentState::Preparing;
        let still = kind != Kind::Wake || wanted || unclaimed;
        if !external || !connector.enabled || !still || !configured(&connector, kind) {
            return self.skip(key, now).await;
        }
        let name = match kind {
            Kind::Wake => connector.token_ref.as_deref(),
            _ => connector.webhook_ref.as_deref(),
        };
        if !self.store.start_connector_send(key).await? {
            return Ok(false);
        }
        let secret = match load_secret(&self.secrets, name).await {
            Ok(Some(secret)) => secret,
            Ok(None) => {
                self.store
                    .finish_connector_send(key, "failed", None, Some("secret_missing"), None, now)
                    .await?;
                self.woke(&item, kind);
                return Ok(false);
            }
            // A keyring can be locked for a while, as a connection can be down.
            Err(()) => {
                self.record(key, &connector, send.tries + 1, Outcome::Retry(None), now)
                    .await?;
                if retry_delay(send.tries + 1, None).is_none() {
                    let code = "secret_unavailable";
                    self.store
                        .finish_connector_send(key, "failed", None, Some(code), None, now)
                        .await?;
                    match kind {
                        Kind::Wake => self.store.disable_connector(&connector.id, code).await?,
                        _ => {
                            self.store
                                .stop_connector_notices(&connector.id, code)
                                .await?
                        }
                    }
                    let _ = self.inbox.send(ServerCommand::ConnectorsChanged);
                }
                self.woke(&item, kind);
                return Ok(false);
            }
        };
        let outcome =
            match notice_words(kind, work.number, item.state == BotAssignmentState::Failed) {
                Some(words) => self.slack.post_webhook(&secret, &words).await,
                None => {
                    let words = wake_words(
                        work.number,
                        work.claimed_at.is_some(),
                        connector.config.use_subagents,
                        Some(&connector.config.dot_member_id),
                    );
                    self.slack
                        .post_message(&secret, &connector.config.channel_id, &words)
                        .await
                }
            };
        self.record(key, &connector, send.tries + 1, outcome, now)
            .await?;
        self.woke(&item, kind);
        Ok(true)
    }

    /// The card of the work shows how its wake went.
    fn woke(&self, item: &BotAssignment, kind: Kind) {
        if kind == Kind::Wake {
            let _ = self.inbox.send(ServerCommand::ExternalWakeChanged {
                bot_id: item.bot_id.clone(),
            });
        }
    }

    async fn skip(&self, key: &ConnectorSendKey, now: DateTime<Utc>) -> Result<bool> {
        self.store
            .finish_connector_send(key, "skipped", None, None, None, now)
            .await?;
        Ok(false)
    }

    async fn record(
        &self,
        key: &ConnectorSendKey,
        connector: &Connector,
        tries: i64,
        outcome: Outcome,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let store = &self.store;
        match outcome {
            Outcome::Sent(id) => {
                store
                    .finish_connector_send(key, "sent", id.as_deref(), None, None, now)
                    .await
            }
            Outcome::Uncertain => {
                store
                    .finish_connector_send(key, "uncertain", None, None, None, now)
                    .await
            }
            Outcome::Retry(asked) => {
                let next = retry_delay(tries, asked)
                    .and_then(|delay| chrono::Duration::from_std(delay).ok())
                    .map(|delay| now + delay);
                let (state, problem) = match next {
                    Some(_) => ("queued", None),
                    None => ("failed", Some("unreachable")),
                };
                store
                    .finish_connector_send(key, state, None, problem, next, now)
                    .await
            }
            Outcome::Failed(code, disable) => {
                store
                    .finish_connector_send(key, "failed", None, Some(code), None, now)
                    .await?;
                match disable {
                    Disable::Nothing => return Ok(()),
                    Disable::Connector => store.disable_connector(&connector.id, code).await?,
                    Disable::Notices => store.stop_connector_notices(&connector.id, code).await?,
                }
                let _ = self.inbox.send(ServerCommand::ConnectorsChanged);
                Ok(())
            }
        }
    }

    /// A wake that nothing followed may be waiting for the user to approve it
    /// where the Agent runs.
    async fn hint_unclaimed(&self, now: DateTime<Utc>) -> Result<()> {
        for send in self
            .store
            .unhinted_connector_wakes(now - HINT_AFTER)
            .await?
        {
            self.store.note_connector_hint(&send.key, now).await?;
            let Some((item, work, _)) = work(&self.store, &send.key.assignment_id).await? else {
                continue;
            };
            let open = matches!(
                item.state,
                BotAssignmentState::Preparing
                    | BotAssignmentState::NeedsInput
                    | BotAssignmentState::Reported
                    | BotAssignmentState::Running
            );
            // Claiming and every call with the claim count as an answer.
            let heard = work.last_contact_at.max(work.claimed_at);
            if open && heard < send.last_contact_at {
                let _ = self.inbox.send(ServerCommand::ExternalWakeUnclaimed {
                    assignment_id: send.key.assignment_id,
                    attempt: send.key.attempt,
                });
            }
        }
        Ok(())
    }
}
