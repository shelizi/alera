//! Runs the comparison of quota estimates with what came, away from the loop of
//! the Host, and puts built-in settings back when the user asks.
use chrono::Utc;
use serde_json::{json, Value};

use alera_core::runtime::QuotaCalibrationRow;

use crate::agent_quota::{calibrate_quotas, QUOTA_HISTORY_MS};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;

use super::host_service_requests::required_non_blank;
use super::{ServerActor, ServerCommand};

/// How often new readings make the Host look whether a run is due.
const CHECK_EVERY_MS: i64 = 60 * 60 * 1000;
/// The newest readings a run loads, some weeks of several accounts.
const MAX_READINGS: i64 = 100_000;

impl ServerActor {
    pub(super) fn start_quota_calibration_if_due(&mut self) {
        let now = Utc::now().timestamp_millis();
        let state = &mut self.agent_quota_pace.calibration;
        if state.running || now - state.checked_at < CHECK_EVERY_MS {
            return;
        }
        state.running = true;
        state.checked_at = now;
        let (generation, previous) = (state.generation, state.rows());
        let store = self.runtime_store.clone();
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let rows = match store
                .quota_readings_recent(now - QUOTA_HISTORY_MS, MAX_READINGS)
                .await
            {
                Ok(readings) => {
                    tokio::task::spawn_blocking(move || calibrate_quotas(readings, &previous, now))
                        .await
                        .unwrap_or_default()
                }
                Err(error) => {
                    tracing::warn!("quota estimates were not compared: {error}");
                    Vec::new()
                }
            };
            let _ = inbox.send(ServerCommand::QuotaCalibrated { generation, rows });
        });
    }

    pub(super) async fn finish_quota_calibration(
        &mut self,
        generation: u64,
        rows: Vec<QuotaCalibrationRow>,
    ) {
        let state = &mut self.agent_quota_pace.calibration;
        state.running = false;
        // The user restored settings while it ran.
        if state.generation != generation {
            state.checked_at = 0;
            return;
        }
        if let Err(error) = self.runtime_store.save_quota_calibrations(&rows).await {
            tracing::warn!("how quota estimates did was not stored: {error}");
            return;
        }
        let changed = !rows.is_empty();
        self.agent_quota_pace.calibration.apply(rows);
        if changed {
            self.broadcast_authenticated(event("agentQuotasChanged", json!({})));
        }
    }

    pub(super) async fn restore_quota_forecast(&mut self, payload: &Value) -> HostResult<Value> {
        let provider = required_non_blank(payload, "provider")?;
        let label = required_non_blank(payload, "periodLabel")?;
        let Some(row) = self.agent_quota_pace.calibration.restore(
            &provider,
            &label,
            Utc::now().timestamp_millis(),
        ) else {
            return Ok(json!({ "restored": false }));
        };
        self.runtime_store
            .save_quota_calibrations(std::slice::from_ref(&row))
            .await
            .map_err(|error| HostError::state(format!("Settings were not stored: {error}")))?;
        self.broadcast_authenticated(event("agentQuotasChanged", json!({})));
        Ok(json!({ "restored": true }))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use alera_core::runtime::QuotaCalibrationRow;

    use crate::terminal_host::server::actor_test_harness::test_actor;

    #[tokio::test]
    async fn restoring_puts_the_built_in_settings_back_and_drops_a_running_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        let adjusted = QuotaCalibrationRow {
            agent: "codex".into(),
            period_kind: "fiveHour".into(),
            ran_at: 1,
            tuned_at: 1,
            half_life_divisor: Some(3.0),
            samples: 12,
            error_percent: Some(6.0),
            change: Some("adjusted".into()),
            changed_at: Some(1),
            ..Default::default()
        };
        actor
            .finish_quota_calibration(0, vec![adjusted.clone()])
            .await;
        let request = json!({"provider": "codex", "periodLabel": "5 Hour"});
        let reply = actor.restore_quota_forecast(&request).await.unwrap();
        assert_eq!(reply["restored"], true);
        let stored = actor
            .runtime_store
            .latest_quota_calibrations()
            .await
            .unwrap();
        assert_eq!(stored[0].half_life_divisor, None);
        assert_eq!(stored[0].change.as_deref(), Some("restored"));

        // A run begun before the restore does not undo it.
        actor.finish_quota_calibration(0, vec![adjusted]).await;
        assert_eq!(
            actor.agent_quota_pace.calibration.rows()[0].half_life_divisor,
            None
        );
        let again = actor.restore_quota_forecast(&request).await.unwrap();
        assert_eq!(again["restored"], false);
    }
}
