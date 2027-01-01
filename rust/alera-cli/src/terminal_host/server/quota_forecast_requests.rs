//! What the apps show about how long a quota lasts. It is read from what the
//! Host already holds, and no request here asks a provider.
use serde_json::Value;

use crate::agent_quota::{attach_quota_forecasts, quota_history_view};
use crate::terminal_host::host_error::HostResult;

use super::host_service_requests::required_non_blank;
use super::ServerActor;

impl ServerActor {
    /// A quota reply as an app gets it. The cache stays without forecasts,
    /// because they change with every reading.
    pub(super) fn with_quota_forecasts(&self, mut reply: Value) -> Value {
        attach_quota_forecasts(
            &mut reply,
            &self.agent_quota_pace,
            chrono::Utc::now().timestamp_millis(),
        );
        reply
    }

    pub(super) fn quota_history(&self, payload: &Value) -> HostResult<Value> {
        Ok(quota_history_view(
            &self.agent_quota_pace,
            &required_non_blank(payload, "provider")?,
            &required_non_blank(payload, "accountId")?,
            &required_non_blank(payload, "periodLabel")?,
            chrono::Utc::now().timestamp_millis(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use crate::terminal_host::server::actor_test_harness::test_actor;

    #[tokio::test]
    async fn a_reply_carries_the_forecast_and_the_history_is_read_apart() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        let now = chrono::Utc::now().timestamp_millis();
        let day = 86_400_000;
        let read = json!({"snapshots": [{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": now,
            "windows": [{"label": "Weekly", "usedPercent": 40.0, "resetsAt": now + day}]
        }]});
        actor.note_quota_pace(&read);

        let reply = actor.with_quota_forecasts(read);
        assert_eq!(reply["snapshots"][0]["forecast"]["conclusion"], "enough");
        let history = actor
            .quota_history(&json!({
                "provider": "codex",
                "accountId": "default",
                "periodLabel": "Weekly",
            }))
            .unwrap();
        assert_eq!(history["points"][0]["remainingPercent"], 60.0);
        assert!(actor.quota_history(&json!({"provider": "codex"})).is_err());
    }
}
