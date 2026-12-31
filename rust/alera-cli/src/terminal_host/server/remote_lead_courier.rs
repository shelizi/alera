//! Takes later messages and answers to the computer that runs the work, in the
//! order they were written, and takes back those that were given up. That
//! computer decides what becomes of each one.
use super::peer_access_requests::peer_failure;
use super::remote_files::{ask_turn, InFlightGuard, Upload};
use super::remote_room_work::words;
use super::remote_work::key;
use super::{ServerActor, ServerCommand};
use crate::mobile_access::host_name;
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::host_error::HostError;
use crate::terminal_host::peer_access::connection::{PeerConnection, PeerError};
use alera_core::runtime::{PeerTarget, RemoteMessage, RemoteWithdrawal, RuntimeStore};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use tokio::sync::mpsc::WeakUnboundedSender;

pub(super) const UPDATE_THERE: &str = "Update Alera on the other computer first.";
const CANNOT_DROP: &str = "The other computer could not drop the unfinished message, so later ones may wait there for up to 24 hours. Update Alera there.";

/// Computers something is being taken to right now.
fn carrying() -> &'static Mutex<HashSet<String>> {
    static ALL: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default)
}

struct Carrying(String);

impl Carrying {
    fn begin(target: &str) -> Option<Self> {
        let mut all = carrying().lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(target.to_owned())
            .then(|| Self(target.to_owned()))
    }
}

impl Drop for Carrying {
    fn drop(&mut self) {
        let mut all = carrying().lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.0);
    }
}

/// Why the other computer refused a message or an order, for the user.
pub(super) fn refused_words(code: &str) -> Option<&'static str> {
    Some(match code {
        "not_in_charge" => "Someone on the other computer is in charge of this work now.",
        "work_ended" => "The work had ended already.",
        "too_many_messages" => "Too many messages already wait for this Agent.",
        "task_too_large" => "The message and the paths of its files exceed 4096 bytes.",
        "question_closed" => "The question was already closed there.",
        "storage_full" => "The other computer does not have enough storage space for the files.",
        "not_supported" => "The other computer cannot do this for this work.",
        "accept_refused" => "The other computer could not accept this work as it stands.",
        "command_conflict" => "The other computer already has another message with this ID.",
        _ => return None,
    })
}

enum Sent {
    Done,
    /// It and the later ones of its work wait for another look.
    Later,
    Unreachable,
}

struct Courier {
    service: Arc<AleraAccountService>,
    store: RuntimeStore,
    runtime_dir: PathBuf,
    account: String,
    target: PeerTarget,
    target_key: String,
    inbox: WeakUnboundedSender<ServerCommand>,
}

impl Courier {
    async fn open(&self) -> Result<PeerConnection, PeerError> {
        let mut peer = PeerConnection::open(
            &self.service,
            &self.target.runtime_id,
            Some(&self.target.public_key),
        )
        .await?;
        if peer.account_id != self.account || peer.hello(&host_name()).await? != "allowed" {
            peer.close().await;
            return Err(PeerError::Refused);
        }
        // The user may have removed it while the connection was made.
        let paired = self.store.peer_targets(&self.account).await;
        if !paired.ok().is_some_and(|targets| {
            targets
                .iter()
                .any(|current| key(&self.account, current) == self.target_key)
        }) {
            peer.close().await;
            return Err(PeerError::Refused);
        }
        Ok(peer)
    }

    fn changed(&self) {
        if let Some(inbox) = self.inbox.upgrade() {
            let _ = inbox.send(ServerCommand::RemoteWorkChanged);
        }
    }

    async fn run(&self) {
        let Some(_carrying) = Carrying::begin(&self.target_key) else {
            return;
        };
        self.withdraw().await;
        let mut tried = HashSet::new();
        let mut held = HashSet::new();
        loop {
            let waiting = self.store.remote_messages_waiting(&self.target_key).await;
            let next = waiting
                .unwrap_or_default()
                .into_iter()
                .find(|next| !tried.contains(&next.id) && !held.contains(&next.command));
            let Some(next) = next else {
                break;
            };
            tried.insert(next.id.clone());
            let sent = self.send(&next).await;
            // Before the next one, which would wait there behind a message
            // that was just given up.
            self.withdraw().await;
            self.changed();
            match sent {
                Sent::Done => {}
                Sent::Later => {
                    held.insert(next.command);
                }
                Sent::Unreachable => break,
            }
        }
    }

    /// It surely did nothing with it, so it can be sent again.
    async fn refuse(&self, message: &RemoteMessage, attempt: i64, problem: &str) {
        let refused = async {
            self.store
                .refuse_remote_message(&message.id, problem)
                .await?;
            if self.store.remote_message_of_lead(&message.id).await? {
                let news = format!("A message to its Agent did not arrive: {problem}");
                let key = format!("message:{}:{attempt}", message.id);
                self.store
                    .tell_remote_problem(&message.command, &key, &news, Utc::now())
                    .await?;
            }
            anyhow::Ok(())
        };
        if let Err(error) = refused.await {
            tracing::warn!("a refused message was not noted: {error}");
        }
    }

    async fn send(&self, message: &RemoteMessage) -> Sent {
        let id = message.id.as_str();
        // None while files are on their way there.
        let Some(turn) = ask_turn(&self.target_key).await else {
            return Sent::Unreachable;
        };
        let files = self.store.remote_outgoing_files(id).await;
        let Ok(files) = files else {
            return Sent::Later;
        };
        // Files keep other requests away until they arrived.
        let (guard, turn) = if files.is_empty() {
            (None, Some(turn))
        } else {
            let Some(guard) = InFlightGuard::try_acquire(id, &self.target_key) else {
                return Sent::Later;
            };
            drop(turn);
            (Some(guard), None)
        };
        let mut peer = match self.open().await {
            Ok(peer) => peer,
            Err(PeerError::Offline | PeerError::Busy | PeerError::ServerUnavailable) => {
                return Sent::Unreachable;
            }
            Err(error) => {
                let problem = words(&peer_failure(&error));
                self.refuse(message, message.attempt, &problem).await;
                return Sent::Done;
            }
        };
        if !peer.supports_lead_work() || (!files.is_empty() && !peer.supports_files()) {
            peer.close().await;
            self.refuse(message, message.attempt, UPDATE_THERE).await;
            return Sent::Done;
        }
        let Ok(Some(attempt)) = self.store.begin_remote_message(id).await else {
            peer.close().await;
            return Sent::Done;
        };
        let kind = match message.body["questionId"].is_string() {
            true => "peer.answer",
            false => "peer.message",
        };
        let mut body = message.body.clone();
        body["commandId"] = json!(message.command);
        body["messageId"] = json!(id);
        body["attempt"] = json!(attempt);
        let sent = match peer.request(kind, body).await {
            Ok(reply) => self.arrived(message, attempt, &reply, &mut peer).await,
            Err(PeerError::Told(code)) => self.told(message, attempt, &code).await,
            // It may have arrived. The same ID asks again.
            Err(_) => Sent::Unreachable,
        };
        peer.close().await;
        drop((guard, turn));
        sent
    }

    async fn told(&self, message: &RemoteMessage, attempt: i64, code: &str) -> Sent {
        let unstarted = match code {
            "not_started" => true,
            // The task itself is not confirmed yet.
            "not_found" => self
                .store
                .remote_room_work(&message.command)
                .await
                .ok()
                .flatten()
                .is_some_and(|work| work.version == 0 && work.open),
            _ => false,
        };
        if unstarted {
            if let Err(error) = self.store.wait_remote_message(&message.id).await {
                tracing::warn!("a message does not wait again: {error}");
            }
            return Sent::Later;
        }
        match code {
            "unavailable" => Sent::Later,
            code => {
                if code == "source_changed" {
                    let _ = self
                        .store
                        .remote_out_of_reach(&self.target_key, &message.command)
                        .await;
                }
                let problem = refused_words(code).map_or_else(
                    || words(&peer_failure(&PeerError::Told(code.to_owned()))),
                    str::to_owned,
                );
                self.refuse(message, attempt, &problem).await;
                Sent::Done
            }
        }
    }

    async fn arrived(
        &self,
        message: &RemoteMessage,
        attempt: i64,
        reply: &Value,
        peer: &mut PeerConnection,
    ) -> Sent {
        let id = message.id.as_str();
        let upload = Upload {
            service: &self.service,
            store: &self.store,
            runtime_dir: &self.runtime_dir,
            account: &self.account,
            target: &self.target,
            target_key: &self.target_key,
            message: (id, attempt),
            work: &message.command,
            inbox: &self.inbox,
        };
        let through = upload.all(reply, peer).await;
        let files = self
            .store
            .remote_outgoing_files(id)
            .await
            .unwrap_or_default();
        if through && files.iter().all(|file| file.state == "sent") {
            if let Err(error) = self.store.remote_message_arrived(id).await {
                tracing::warn!("an arrived message was not noted: {error}");
            }
            return Sent::Done;
        }
        let failed = files.iter().find(|file| file.state == "failed");
        let Some(failed) = failed else {
            return Sent::Later;
        };
        let problem = failed.problem.clone();
        let problem = problem.unwrap_or_else(|| format!("{} could not be sent.", failed.name));
        // All or nothing: without a picture the words may mislead.
        if let Err(error) = self.store.withdraw_remote_message(id).await {
            tracing::warn!("an unfinished message is not taken back: {error}");
        }
        self.refuse(message, attempt, &problem).await;
        Sent::Done
    }

    async fn withdraw(&self) {
        let waiting = self.store.remote_withdrawals(&self.target_key).await;
        for gone in waiting.unwrap_or_default() {
            if !self.withdraw_one(&gone).await {
                break;
            }
        }
    }

    /// False when the other computer cannot be asked now.
    async fn withdraw_one(&self, gone: &RemoteWithdrawal) -> bool {
        let Some(_turn) = ask_turn(&self.target_key).await else {
            return false;
        };
        let Ok(mut peer) = self.open().await else {
            return false;
        };
        let problem = if !peer.supports_lead_work() {
            Some(CANNOT_DROP)
        } else {
            let body = json!({"commandId":gone.command,"messageId":gone.id,
                "by":gone.body["by"],"action":"cancelMessage"});
            match peer.request("peer.control", body).await {
                Ok(_) => None,
                Err(PeerError::Told(code)) => match code.as_str() {
                    "unavailable" => {
                        peer.close().await;
                        return false;
                    }
                    "invalid_request" | "unknown_request" | "not_supported" => Some(CANNOT_DROP),
                    // It refuses the work altogether, so nothing is typed there.
                    _ => None,
                },
                Err(_) => {
                    peer.close().await;
                    return false;
                }
            }
        };
        peer.close().await;
        if let Err(error) = self.store.remote_message_withdrawn(&gone.id, problem).await {
            tracing::warn!("a taken back message was not noted: {error}");
        }
        true
    }
}

impl ServerActor {
    /// Beside the actor, because the other computer may take a while.
    pub(super) fn carry_remote_messages(&self) {
        if !self.account_push.private_cloud_enabled {
            return;
        }
        let service = self.account_push.service.clone();
        let store = self.runtime_store.clone();
        let runtime_dir = self.runtime_dir.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            let Ok(Some(account)) = service.local_account().await else {
                return;
            };
            let account = account.account_id;
            let wanted = store.remote_message_targets().await.unwrap_or_default();
            for target in store.peer_targets(&account).await.unwrap_or_default() {
                let target_key = key(&account, &target);
                if !wanted.contains(&target_key) {
                    continue;
                }
                let courier = Courier {
                    service: service.clone(),
                    store: store.clone(),
                    runtime_dir: runtime_dir.clone(),
                    account: account.clone(),
                    target,
                    target_key,
                    inbox: inbox.clone(),
                };
                // One computer that is slow holds up no other.
                tokio::spawn(async move { courier.run().await });
            }
        });
    }

    /// Messages that waited ten minutes are given up, also while this computer
    /// is signed out.
    pub(super) async fn expire_remote_messages(&self) {
        let now = Utc::now();
        let store = &self.runtime_store;
        let expired = async {
            let expired = store.expire_remote_messages(now).await?;
            for (message, work) in &expired {
                if store.remote_message_of_lead(message).await? {
                    let key = format!("expired:{message}:{}", now.timestamp());
                    let news = "A message to its Agent did not arrive within 10 minutes. Read the assignment before you send another.";
                    store.tell_remote_problem(work, &key, news, now).await?;
                }
            }
            anyhow::Ok(!expired.is_empty())
        };
        match expired.await {
            Ok(true) => self.notice_room(None),
            Ok(false) => {}
            Err(error) => tracing::warn!("old messages were not given up: {error}"),
        }
    }

    /// However much happened on the other computer, the Bot hears once how its
    /// work stands.
    pub(super) async fn tell_remote_leads(&self) {
        let store = &self.runtime_store;
        let told = async {
            for work in store.untold_remote_work().await? {
                store.tell_remote_lead(&work, Utc::now()).await?;
            }
            anyhow::Ok(())
        };
        if let Err(error) = told.await {
            tracing::warn!("a lead was not told about work elsewhere: {error}");
        }
        // Also delivers what tasks beside the actor queued.
        if self.bot_wakes.enabled {
            let _ = self.inbox.send(ServerCommand::BotWakeTick);
        }
    }

    /// Takes up a message again under its ID.
    pub(super) async fn retry_remote_message(&mut self, id: &str) -> Result<(), HostError> {
        let store = &self.runtime_store;
        let now = Utc::now();
        let failed = |error: anyhow::Error| HostError::state(error.to_string());
        if !store.retry_remote_message(id, now).await.map_err(failed)? {
            return Err(HostError::state("The message is no longer in that state."));
        }
        store
            .reset_remote_outgoing_files_for_retry(id, now)
            .await
            .map_err(failed)?;
        self.notice_room(None);
        self.carry_remote_messages();
        Ok(())
    }
}

#[cfg(test)]
#[path = "remote_lead_courier_tests.rs"]
mod tests;
