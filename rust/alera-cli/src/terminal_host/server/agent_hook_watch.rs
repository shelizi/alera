//! Without its hooks an Agent goes on, but nobody hears when it finishes.
//! While Claude runs in a Terminal, hooks that something removed come back.
use super::{ServerActor, ServerCommand};
use crate::agent_status::claude_hooks_are_missing;
use chrono::{DateTime, Duration, Utc};

const LOOK_EVERY: Duration = Duration::minutes(1);

impl ServerActor {
    /// Starts the watch, which goes on by itself while Claude runs.
    pub(super) fn begin_hook_watch(&self, agent: &str) {
        let waits = self.bot_wakes.hooks_looked_at;
        let watched = waits.is_some_and(|at| Utc::now() - at < LOOK_EVERY * 2);
        if agent == "claude" && self.bot_wakes.enabled && !watched {
            let _ = self.inbox.send(ServerCommand::BotWakeTick);
        }
    }

    /// Returns when to look again.
    pub(super) async fn restore_missing_hooks(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        let runs = self.sessions.iter().any(|(id, session)| {
            let agent = self.agent_presence.get(id);
            session.running() && agent.is_some_and(|agent| agent.agent_type == "claude")
        });
        if !runs {
            return None;
        }
        if let Some(at) = self.bot_wakes.hooks_looked_at {
            if now - at < LOOK_EVERY {
                return Some(at + LOOK_EVERY);
            }
        }
        self.bot_wakes.hooks_looked_at = Some(now);
        match self.runtime_store.agent_status_hook_settings().await {
            Ok(settings) if settings.is_enabled("claude") => {
                let missing = tokio::task::spawn_blocking(claude_hooks_are_missing).await;
                if missing.unwrap_or(false) {
                    tracing::warn!("the hooks of Claude were removed by another program and are installed again");
                    self.schedule_agent_integration_reconcile(settings);
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!("the hooks of Claude were not looked for: {error}"),
        }
        Some(now + LOOK_EVERY)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_worker_tracking_tests::{hook, working};
    use super::*;

    const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440078";

    #[tokio::test]
    async fn hooks_are_looked_for_each_minute_while_claude_runs() {
        let mut fixture = working("claude").await;
        let now = Utc::now();
        assert_eq!(fixture.actor.restore_missing_hooks(now).await, None);
        hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
        let actor = &mut fixture.actor;
        actor.bot_wakes.hooks_looked_at = None;
        let next = Some(now + LOOK_EVERY);
        assert_eq!(actor.restore_missing_hooks(now).await, next);
        assert_eq!(actor.restore_missing_hooks(now + Duration::seconds(5)).await, next);
        let later = now + LOOK_EVERY;
        assert_eq!(actor.restore_missing_hooks(later).await, Some(later + LOOK_EVERY));

        let mut fixture = working("codex").await;
        hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
        assert_eq!(fixture.actor.restore_missing_hooks(now).await, None);
    }
}
