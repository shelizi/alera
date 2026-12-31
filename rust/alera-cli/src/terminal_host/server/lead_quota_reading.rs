use super::{ServerActor, ServerCommand};
use alera_core::agent_order::AgentOrderEntry;
use alera_core::management_acp::ManagementProvider as Provider;
use anyhow::Result;
use serde_json::{json, Value};
use std::time::Duration;

impl ServerActor {
    /// A desktop may already have populated the Host cache. Otherwise refresh
    /// only the enabled providers of this lead, off the server actor.
    pub(super) async fn rotation_quotas(
        &mut self,
        order: &[AgentOrderEntry],
        active: Provider,
        needed: bool,
    ) -> Result<Value> {
        let cached = self
            .cached_quota_view()
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if let Some(receiver) = self.rooms.rotation.fetch.as_mut() {
            match receiver.try_recv() {
                Ok(view) => {
                    self.rooms.rotation.reading = Some((tokio::time::Instant::now(), view));
                    self.rooms.rotation.fetch = None;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.rooms.rotation.fetch = None;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
            }
        }
        if self
            .agent_quota_cache
            .as_ref()
            .is_some_and(|(at, _, _)| at.elapsed() < Duration::from_secs(60))
        {
            return Ok(cached);
        }
        if let Some((at, view)) = &self.rooms.rotation.reading {
            if at.elapsed() < Duration::from_secs(60) {
                return Ok(view.clone());
            }
        }
        if !cfg!(test) && needed && self.rooms.rotation.fetch.is_none() {
            let store = self.runtime_store.clone();
            let mut settings = store.agent_quota_settings().await?;
            settings.enabled_providers.retain(|id| {
                json!(active) == id.as_str() || order.iter().any(|entry| entry.agent == *id)
            });
            let inbox = self.inbox.clone();
            let coalescer = self.agent_quota_fetch_coalescer.clone();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            self.rooms.rotation.fetch = Some(receiver);
            tokio::spawn(async move {
                use crate::agent_quota::{project_dispatch_quotas, QuotaReading};
                let payload = super::host_service_agent_quota_partial::quota_fetch_payload(
                    &settings,
                    &json!({}),
                    None,
                    None,
                );
                let mut view = Value::Null;
                let enabled = settings.enabled_providers.clone();
                if let Ok(reply) = super::host_service_agent_quota::fetch_coalesced_agent_quotas(
                    coalescer, store, settings, payload, None, None,
                )
                .await
                {
                    view = project_dispatch_quotas(
                        &reply,
                        &enabled,
                        QuotaReading::Current { from_cache: false },
                        &Default::default(),
                    );
                }
                let _ = sender.send(view);
                let _ = inbox.send(ServerCommand::RoomTick);
            });
        }
        Ok(Value::Null)
    }
}
