//! Sends one message to a Bot's own chat on behalf of the Host: a scheduled
//! run, or a wake about its workers. It starts the Agent when needed, waits
//! for a free moment and follows the turn until it ends.
use super::ServerActor;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

/// How long a message waits for a busy chat or a free Agent slot.
const OPEN_WITHIN: chrono::Duration = chrono::Duration::minutes(10);

pub(super) struct ChatDelivery {
    pub bot: String,
    pub session: String,
    /// A notice is only written once the chat is free, see `Ready`.
    prompt: Option<String>,
    until: Option<DateTime<Utc>>,
    /// Set once this message asked the Agent to start.
    started: bool,
    pub(super) problem: Option<String>,
    /// The generation and turn, once the message was sent.
    turn: Option<(String, String)>,
    needs_you: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DeliveryProgress {
    /// The chat is free and this message has no text yet.
    Ready {
        generation: String,
    },
    /// Not sent yet, or the turn goes on as before.
    Unchanged,
    /// The turn started or stopped waiting for the user.
    NeedsYou(bool),
    Done,
    /// The Agent never received the message, so it may be sent again.
    NotSent(String),
    /// The turn began but did not finish. Never send the message again.
    Broken(String),
}

/// Whether a chat waits for the user to allow something.
pub(super) fn waits_for_user(live: &Value) -> bool {
    let any = |key: &str, test: fn(&Value) -> bool| {
        live[key]
            .as_array()
            .is_some_and(|rows| rows.iter().any(test))
    };
    any("permissions", |row| row["submitted"] != true)
        || any("actions", |row| row["status"] == "pendingApproval")
}

impl ChatDelivery {
    pub(super) fn new(bot: String, session: String, prompt: String, now: DateTime<Utc>) -> Self {
        Self {
            bot,
            session,
            prompt: Some(prompt),
            until: Some(now + OPEN_WITHIN),
            started: false,
            problem: None,
            turn: None,
            needs_you: false,
        }
    }

    /// Follows a turn that a former Host began.
    pub(super) fn under_way(
        bot: String,
        session: String,
        turn: (String, String),
        needs_you: bool,
    ) -> Self {
        Self {
            turn: Some(turn),
            needs_you,
            ..Self::opening(bot, session)
        }
    }

    /// Opens a chat for a notice, however long that takes.
    pub(super) fn opening(bot: String, session: String) -> Self {
        Self {
            bot,
            session,
            prompt: None,
            until: None,
            started: false,
            problem: None,
            turn: None,
            needs_you: false,
        }
    }
}

impl ServerActor {
    pub(super) async fn continue_chat_delivery(
        &mut self,
        delivery: &mut ChatDelivery,
        now: DateTime<Utc>,
    ) -> DeliveryProgress {
        use DeliveryProgress::{Broken, Done, NeedsYou, NotSent, Ready, Unchanged};
        let live = self.management_agent.named_status(&delivery.session);
        let field = |key: &str| {
            live.as_ref()
                .and_then(|live| live[key].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        let (phase, generation) = (field("phase"), field("generation"));
        if let Some((expected, turn)) = &delivery.turn {
            if *expected != generation
                || matches!(phase.as_str(), "stopped" | "failed" | "stopping")
            {
                return Broken("The Agent stopped before it finished.".into());
            }
            let waits = self.management_agent.is_postponed(&delivery.session, turn);
            if phase == "ready" || field("turnId") != *turn && !waits {
                return Done;
            }
            let waiting = live.as_ref().is_some_and(waits_for_user);
            if waiting == delivery.needs_you {
                return Unchanged;
            }
            delivery.needs_you = waiting;
            return NeedsYou(waiting);
        }
        if delivery.until.is_some_and(|until| now > until) {
            let problem = delivery.problem.take();
            return NotSent(problem.unwrap_or_else(|| "The chat stayed busy.".into()));
        }
        match phase.as_str() {
            "ready" => {
                let Some(mut prompt) = delivery.prompt.clone() else {
                    return Ready { generation };
                };
                let quiet = if prompt.trim_start().starts_with('/') {
                    None
                } else {
                    self.append_pending_wakes(
                        &mut prompt,
                        &delivery.session,
                        Some(&delivery.bot),
                        now,
                    )
                    .await
                };
                let sent = self.management_agent.prompt(&generation, prompt);
                if let Some(claim) = quiet {
                    if let Err(error) = self.finish_wake_batch(claim, sent.is_ok()).await {
                        tracing::warn!(
                            "Quiet notices in the scheduled run could not be settled: {error}"
                        );
                    }
                }
                match sent {
                    Ok(sent) => {
                        let turn = sent["turnId"].as_str().unwrap_or_default().to_owned();
                        delivery.turn = Some((generation, turn));
                    }
                    Err(error) => delivery.problem = Some(error.to_string()),
                }
            }
            "failed" if delivery.started => {
                return NotSent("The Agent could not start.".into());
            }
            "" | "stopped" | "failed" => {
                let still_owned = self.bots().await.is_ok_and(|all| {
                    all.bot(&delivery.bot).is_some_and(|bot| {
                        !bot.archived && bot.own_session_ids.contains(&delivery.session)
                    })
                });
                if !still_owned {
                    return NotSent("The Bot or its chat was removed.".into());
                }
                let start = Box::pin(self.dispatch_management_agent(
                    "managementAgent.startSession",
                    &json!({"managementSessionId":delivery.session}),
                ))
                .await;
                match start {
                    Ok(_) => delivery.started = true,
                    Err(error) => delivery.problem = Some(error.to_string()),
                }
            }
            _ => {}
        }
        Unchanged
    }
}
