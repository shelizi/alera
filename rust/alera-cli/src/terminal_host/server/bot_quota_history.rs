//! Keeps the quota readings of the Host in the runtime store. Readings arrive
//! in handlers that cannot wait, so they are stored with the next wake tick.
use super::ServerActor;
use crate::agent_quota::QUOTA_HISTORY_MS;
use chrono::{DateTime, Utc};

/// In the metadata of the runtime store.
const READ_ACCOUNTS: &str = "agentQuota.readAccounts";

impl ServerActor {
    pub(super) async fn load_quota_history(&mut self, now: DateTime<Utc>) {
        let since = now.timestamp_millis() - QUOTA_HISTORY_MS;
        match self.runtime_store.quota_readings_since(since).await {
            Ok(readings) => self.agent_quota_pace.load(readings),
            Err(error) => tracing::warn!("earlier quota readings were not loaded: {error}"),
        }
        match self.runtime_store.get_metadata(READ_ACCOUNTS).await {
            Ok(Some(stored)) => self.agent_quota_pace.load_read_accounts(&stored),
            Ok(None) => {}
            Err(error) => tracing::warn!("accounts read before were not loaded: {error}"),
        }
        match self.runtime_store.latest_quota_calibrations().await {
            Ok(rows) => self.agent_quota_pace.calibration.apply(rows),
            Err(error) => tracing::warn!("quota estimate settings were not loaded: {error}"),
        }
        match self.runtime_store.measured_work_since(since).await {
            Ok(work) => self.agent_quota_pace.add_measured_work(work),
            Err(error) => tracing::warn!("the use of earlier work was not loaded: {error}"),
        }
    }

    pub(super) async fn save_quota_history(&mut self) {
        let changes = self.agent_quota_pace.take_unsaved();
        if let Err(error) = self.runtime_store.save_quota_readings(&changes).await {
            tracing::warn!("quota readings were not stored: {error}");
            self.agent_quota_pace.keep_unsaved(changes);
        }
        if let Some(read) = self.agent_quota_pace.take_unsaved_read_accounts() {
            if let Err(error) = self.runtime_store.set_metadata(READ_ACCOUNTS, &read).await {
                tracing::warn!("accounts read before were not stored: {error}");
                self.agent_quota_pace.keep_read_accounts_unsaved();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use chrono::Utc;
    use serde_json::json;
    use std::collections::HashMap;

    #[tokio::test]
    async fn estimates_go_on_in_the_next_host() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc::now().timestamp_millis();
        let hour = 3_600_000;
        let read = |at: i64, used: f64| {
            json!({"snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": at,
                "windows": [{"label": "Weekly", "usedPercent": used, "resetsAt": now + 90 * hour}]
            }]})
        };
        let mut first = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        first.note_quota_pace(&read(now - 2 * hour, 10.0));
        first.note_quota_pace(&read(now - hour, 10.0));
        first.save_quota_history().await;
        first.save_quota_history().await;
        let stored = first.runtime_store.quota_readings_since(0).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].last_read_at, now - hour);
        drop(first);

        let mut second = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        second.load_quota_history(Utc::now()).await;
        second.agent_quota_cache = Some((std::time::Instant::now(), 0, read(now, 20.0)));
        let view = second.cached_quota_view().await.unwrap();
        let rows = view["agents"].as_array().unwrap();
        let codex = rows.iter().find(|row| row["agent"] == "codex").unwrap();
        assert_eq!(codex["periods"][0]["pace"]["status"], "estimated");
    }
}
