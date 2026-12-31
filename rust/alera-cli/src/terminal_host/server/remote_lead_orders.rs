//! Accepting and taking back work on another computer. What was asked is kept
//! until its answer is noted, so that a restart does not lose it silently. It is
//! never sent again by itself.
use super::remote_files::ask_turn;
use super::remote_lead_courier::refused_words;
use super::remote_lead_work::Ordered;
use super::remote_room_work::{remote_work_followed, words, OTHER_KEY};
use super::remote_work::{exchange, follow, key};
use super::room_requests::stored;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{PeerActor, PeerOwner, RemoteOrder, RemoteRoomWork, RuntimeStore};
use chrono::Utc;
use serde_json::{json, Value};

const BUSY: &str =
    "The other computer is being asked about this work right now. Try again in a moment.";
const CHANGED: &str = "The work changed meanwhile. Look at it again.";
const ON_THEIR_WAY: &str = "Files are on their way to that computer. Try again in a moment.";

const ACCEPT: &str = "peer.accept";

fn done(kind: &str, work: &RemoteRoomWork) -> bool {
    match kind {
        ACCEPT => work.state == "accepted",
        _ => !work.owner.is_some_and(PeerOwner::is_here),
    }
}

/// What nobody can say after Alera closed before the answer was noted.
fn unsure(kind: &str) -> String {
    let what = match kind {
        ACCEPT => "accepted",
        _ => "taken back",
    };
    format!("Alera closed before it was finished, so it is not certain whether this work will be {what}. Check it and ask again.")
}

impl ServerActor {
    /// The other computer does it only when nothing happened that this one did
    /// not see.
    pub(super) async fn send_order(
        &mut self,
        ordered: Ordered,
        by: PeerActor,
        kind: &'static str,
        mut body: Value,
    ) -> HostResult<()> {
        let Ordered {
            work,
            account,
            target,
        } = ordered;
        // Shown as being asked about, and asked once at a time. Saying nothing
        // here would look as if it had been sent.
        let Some(check) = self.rooms.remote_checks.begin(&work.command) else {
            return Err(HostError::conflict("order_busy", BUSY, Value::Null));
        };
        let order = RemoteOrder {
            command: work.command.clone(),
            kind: kind.to_owned(),
            by_lead: by == PeerActor::Lead,
            version: work.version,
        };
        let kept = self.runtime_store.begin_remote_order(&order).await;
        kept.map_err(stored)?;
        body["commandId"] = json!(work.command);
        body["version"] = json!(work.version);
        let service = self.account_push.service.clone();
        let store = self.runtime_store.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            let id = work.command.clone();
            let problem = match ask_turn(&work.target).await {
                None => Some(ON_THEIR_WAY.to_owned()),
                Some(turn) => {
                    let told =
                        exchange(&service, &store, &account, &target, kind, body, None).await;
                    drop(turn);
                    remote_work_followed(&store, &id, work.version, Some(work.attempt), &told)
                        .await;
                    match &told {
                        Err(error) => Some(
                            error
                                .error_code()
                                .and_then(refused_words)
                                .map_or_else(|| words(error), str::to_owned),
                        ),
                        Ok(_) => match store.remote_room_work(&id).await {
                            Ok(Some(now)) if !done(kind, &now) => Some(CHANGED.to_owned()),
                            _ => None,
                        },
                    }
                }
            };
            settle(&store, &order, problem).await;
            drop(check);
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(ServerCommand::RemoteWorkChanged);
            }
        });
        self.notice_room(None);
        Ok(())
    }

    /// Orders whose answer was never noted: Alera closed in between. The other
    /// computer is asked how the work stands before anything is said.
    pub(super) async fn settle_lost_orders(&mut self) {
        let orders = match self.runtime_store.remote_orders().await {
            Ok(orders) => orders,
            Err(error) => {
                tracing::warn!("orders for other computers were not read: {error}");
                return;
            }
        };
        for order in orders {
            // One that is being sent holds this until it is settled.
            let Some(check) = self.rooms.remote_checks.begin(&order.command) else {
                continue;
            };
            let store = self.runtime_store.clone();
            let Ok(Some(work)) = store.remote_room_work(&order.command).await else {
                let _ = store.end_remote_order(&order.command).await;
                continue;
            };
            // Signed out or forgotten: asked at a later look.
            let Ok((account, target, _)) = self.remote_target(&work.runtime_id).await else {
                continue;
            };
            if key(&account, &target) != work.target {
                settle(&store, &order, Some(OTHER_KEY.to_owned())).await;
                continue;
            }
            let service = self.account_push.service.clone();
            let inbox = self.inbox.downgrade();
            tokio::spawn(async move {
                let Some(turn) = ask_turn(&work.target).await else {
                    return;
                };
                let (id, seen, attempt) = (&order.command, work.version, work.attempt);
                let told = follow(&service, &store, &account, &target, id, seen, attempt).await;
                drop(turn);
                remote_work_followed(&store, id, seen, Some(attempt), &told).await;
                // Without an answer it stays for a later look.
                if told.is_err_and(|error| error.error_code() != Some("not_found")) {
                    return;
                }
                if let Ok(Some(now)) = store.remote_room_work(id).await {
                    let problem = (!done(&order.kind, &now)).then(|| unsure(&order.kind));
                    settle(&store, &order, problem).await;
                }
                drop(check);
                if let Some(inbox) = inbox.upgrade() {
                    let _ = inbox.send(ServerCommand::RemoteWorkChanged);
                }
            });
        }
    }
}

/// Puts what became of it on the card, tells a lead of a failure and forgets
/// the order.
async fn settle(store: &RuntimeStore, order: &RemoteOrder, problem: Option<String>) {
    let noted = async {
        let id = &order.command;
        store.end_remote_room_stop(id, problem.as_deref()).await?;
        if let Some(problem) = problem.filter(|_| order.by_lead) {
            let stamp = Utc::now().timestamp();
            let key = format!("order:{}:{}:{stamp}", order.kind, order.version);
            let news = format!("The other computer did not confirm it: {problem}");
            store
                .tell_remote_problem(id, &key, &news, Utc::now())
                .await?;
        }
        store.end_remote_order(id).await
    };
    if let Err(error) = noted.await {
        tracing::warn!("an order for another computer was not settled: {error}");
    }
}
