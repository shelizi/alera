//! Accepting and taking back work on another computer. What was asked is kept
//! until its answer is noted, so that a restart does not lose it silently. It is
//! never sent again by itself. Looking it up stays in the background: the card
//! does not say that it is being asked about, and a new order does not wait for
//! more than one look.
use super::remote_files::ask_turn;
use super::remote_lead_courier::refused_words;
use super::remote_lead_work::Ordered;
use super::remote_room_work::{remote_work_followed, words, OTHER_KEY};
use super::remote_work::{exchange, follow, key};
use super::room_requests::stored;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{PeerActor, PeerOwner, RemoteOrder, RemoteRoomWork, RuntimeStore};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

const BUSY: &str =
    "The other computer is being asked about this work right now. Try again in a moment.";
const CHANGED: &str = "The work changed meanwhile. Look at it again.";
const ON_THEIR_WAY: &str = "Files are on their way to that computer. Try again in a moment.";

const ACCEPT: &str = "peer.accept";

const FIRST_WAIT: Duration = Duration::from_secs(15);
const LONGEST_WAIT: Duration = Duration::from_secs(600);
/// Shorter than a new order waits for its turn.
const LOOK_WITHIN: Duration = Duration::from_secs(20);

/// When each lost order is looked up again. A computer that stays away is
/// asked less and less often. Gone with this Host, which then looks at once.
#[derive(Clone, Default)]
pub(super) struct LostOrders(Arc<Mutex<HashMap<String, Look>>>);

struct Look {
    stamp: String,
    asking: bool,
    wait: Duration,
    due: Instant,
    /// The card said why the computer was not reached.
    unreached: bool,
    /// When it last told what it offers.
    heard: Option<DateTime<Utc>>,
}

impl LostOrders {
    fn looks(&self) -> MutexGuard<'_, HashMap<String, Look>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// True when it is time, and it is noted as being asked. `reached` says
    /// that something else got through to the computer meanwhile.
    fn begin(&self, order: &RemoteOrder, reached: bool, heard: Option<DateTime<Utc>>) -> bool {
        let mut looks = self.looks();
        let same = looks.get_mut(&order.command);
        if let Some(look) = same.filter(|look| look.stamp == order.stamp) {
            let back = look.unreached && reached || look.heard != heard;
            if look.asking || (!back && Instant::now() < look.due) {
                return false;
            }
            look.asking = true;
            look.heard = heard;
            return true;
        }
        let look = Look {
            stamp: order.stamp.clone(),
            asking: true,
            wait: Duration::ZERO,
            due: Instant::now(),
            unreached: false,
            heard,
        };
        looks.insert(order.command.clone(), look);
        true
    }

    /// How long it is until the next look, when this one brought no answer.
    fn failed(&self, order: &RemoteOrder, unreached: bool) -> Option<Duration> {
        let mut looks = self.looks();
        let look = looks.get_mut(&order.command)?;
        if look.stamp != order.stamp {
            return None;
        }
        look.wait = (look.wait * 2).clamp(FIRST_WAIT, LONGEST_WAIT);
        look.due = Instant::now() + look.wait;
        look.asking = false;
        look.unreached = unreached;
        Some(look.wait)
    }

    fn done(&self, order: &RemoteOrder) {
        let mut looks = self.looks();
        if looks
            .get(&order.command)
            .is_some_and(|look| look.stamp == order.stamp)
        {
            looks.remove(&order.command);
        }
    }

    #[cfg(test)]
    pub(super) fn asking(&self) -> bool {
        self.looks().values().any(|look| look.asking)
    }
}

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
            stamp: uuid::Uuid::new_v4().to_string(),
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
            if self.rooms.remote_checks.all().contains(&order.command) {
                continue;
            }
            let store = self.runtime_store.clone();
            let Ok(Some(work)) = store.remote_room_work(&order.command).await else {
                settle(&store, &order, None).await;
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
            let looks = self.rooms.lost_orders.clone();
            if !looks.begin(&order, work.contact_problem.is_none(), target.catalog_at) {
                continue;
            }
            let service = self.account_push.service.clone();
            let inbox = self.inbox.downgrade();
            tokio::spawn(async move {
                let (id, seen, attempt) = (&order.command, work.version, work.attempt);
                let told = match ask_turn(&work.target).await {
                    Some(turn) => {
                        let ask = follow(&service, &store, &account, &target, id, seen, attempt);
                        let told = tokio::time::timeout(LOOK_WITHIN, ask).await;
                        drop(turn);
                        told.ok()
                    }
                    None => None,
                };
                // Files on their way there, or no answer in time.
                let Some(told) = told else {
                    looks.failed(&order, false);
                    return;
                };
                let mut changed =
                    remote_work_followed(&store, id, seen, Some(attempt), &told).await;
                let unanswered = told.is_err_and(|error| error.error_code() != Some("not_found"));
                if unanswered {
                    looks.failed(&order, true);
                } else if let Ok(Some(now)) = store.remote_room_work(id).await {
                    let problem = (!done(&order.kind, &now)).then(|| unsure(&order.kind));
                    changed |= settle(&store, &order, problem).await;
                    looks.done(&order);
                }
                if let Some(inbox) = inbox.upgrade().filter(|_| changed) {
                    let _ = inbox.send(ServerCommand::RemoteWorkChanged);
                }
            });
        }
    }
}

/// Puts what became of it on the card, tells a lead of a failure and forgets
/// the order. Does nothing when the user asked for something else meanwhile.
async fn settle(store: &RuntimeStore, order: &RemoteOrder, problem: Option<String>) -> bool {
    let noted = async {
        let id = &order.command;
        let kept = store.settle_remote_order(id, &order.stamp, problem.as_deref());
        if !kept.await? {
            return Ok(false);
        }
        if let Some(problem) = problem.filter(|_| order.by_lead) {
            let stamp = Utc::now().timestamp();
            let key = format!("order:{}:{}:{stamp}", order.kind, order.version);
            let news = format!("The other computer did not confirm it: {problem}");
            store
                .tell_remote_problem(id, &key, &news, Utc::now())
                .await?;
        }
        anyhow::Ok(true)
    };
    noted.await.unwrap_or_else(|error| {
        tracing::warn!("an order for another computer was not settled: {error}");
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(stamp: &str) -> RemoteOrder {
        RemoteOrder {
            command: "work".into(),
            kind: ACCEPT.into(),
            by_lead: false,
            version: 1,
            stamp: stamp.into(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_computer_that_stays_away_is_asked_less_and_less_often() {
        let looks = LostOrders::default();
        let first = order("a");
        let mut waits = Vec::new();
        for _ in 0..8 {
            assert!(looks.begin(&first, false, None));
            let wait = looks.failed(&first, true).unwrap();
            assert!(!looks.begin(&first, false, None));
            waits.push(wait.as_secs());
            tokio::time::advance(wait).await;
        }
        assert_eq!(waits, [15, 30, 60, 120, 240, 480, 600, 600]);
        // Something else got through, so it is asked at once.
        assert!(looks.begin(&first, false, None));
        looks.failed(&first, true);
        assert!(looks.begin(&first, true, None));
        // A newer order starts over, and the older look says nothing about it.
        assert!(looks.begin(&order("b"), false, None));
        assert_eq!(looks.failed(&first, true), None);
        looks.done(&first);
        assert!(looks.asking());
    }
}
