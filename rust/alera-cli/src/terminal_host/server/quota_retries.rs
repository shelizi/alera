//! Reads a quota again after a lookup failed, with a longer wait each time it
//! fails again. The last good reading stays in the cache meanwhile.
use std::collections::HashMap;
use std::time::Instant;

use serde_json::{json, Value};

use crate::agent_quota::quota_retry_delay;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;

use super::deferred_admission::DeferredRequestClass;
use super::host_service_agent_quota::fetch_coalesced_agent_quotas;
use super::host_service_agent_quota_partial::{apply_partial_quota_update, quota_fetch_payload};
use super::{ServerActor, ServerCommand};

/// Callers rarely send more than one set of values.
const KEPT_ENVIRONMENTS: usize = 8;

/// Provider and account.
pub(super) type QuotaRow = (String, String);

struct PendingRetry {
    failures: u32,
    attempt: u64,
    due: Instant,
    signature: u64,
}

#[derive(Default)]
pub(super) struct QuotaRetries {
    pending: HashMap<QuotaRow, PendingRetry>,
    /// What callers sent along, which may hold API keys. Memory only.
    environments: HashMap<u64, Value>,
    attempts: u64,
}

impl QuotaRetries {
    pub(super) fn remember_environment(&mut self, signature: u64, values: &Value) {
        if self.environments.len() >= KEPT_ENVIRONMENTS {
            self.environments.clear();
        }
        self.environments.insert(signature, values.clone());
    }

    /// Takes in what a lookup just returned. Returns the waits to start.
    fn note(
        &mut self,
        fresh: &Value,
        signature: u64,
        now: Instant,
    ) -> Vec<(QuotaRow, u64, std::time::Duration)> {
        let mut waits = Vec::new();
        for snapshot in fresh["snapshots"].as_array().into_iter().flatten() {
            let Some(provider) = snapshot["provider"].as_str() else {
                continue;
            };
            let row = (
                provider.to_owned(),
                snapshot["accountId"]
                    .as_str()
                    .unwrap_or("default")
                    .to_owned(),
            );
            if snapshot["status"] != "error" {
                self.pending.remove(&row);
                continue;
            }
            let known = self.pending.get(&row);
            // A retry that is still waited for keeps its time.
            if known.is_some_and(|known| now < known.due) {
                continue;
            }
            let failures = known.map_or(0, |known| known.failures).saturating_add(1);
            let wait = quota_retry_delay(failures);
            self.attempts += 1;
            self.pending.insert(
                row.clone(),
                PendingRetry {
                    failures,
                    attempt: self.attempts,
                    due: now + wait,
                    signature,
                },
            );
            waits.push((row, self.attempts, wait));
        }
        waits
    }

    /// The signature and values of a wait that has not been replaced.
    fn due(&self, row: &QuotaRow, attempt: u64) -> Option<(u64, Value)> {
        let pending = self.pending.get(row)?;
        (pending.attempt == attempt).then(|| {
            let values = self.environments.get(&pending.signature).cloned();
            (pending.signature, values.unwrap_or_else(|| json!({})))
        })
    }
}

impl ServerActor {
    pub(super) fn note_quota_retries(&mut self, fresh: &Value, signature: u64) {
        for (row, attempt, wait) in self.quota_retries.note(fresh, signature, Instant::now()) {
            let inbox = self.inbox.clone();
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                let _ = inbox.send(ServerCommand::QuotaRetryDue { row, attempt });
            });
        }
    }

    pub(super) fn start_quota_retry(&mut self, row: QuotaRow, attempt: u64) {
        let Some((signature, values)) = self.quota_retries.due(&row, attempt) else {
            return;
        };
        let store = self.runtime_store.clone();
        let coalescer = self.agent_quota_fetch_coalescer.clone();
        let inbox = self.inbox.clone();
        let _ = self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "agentQuota.retry",
            None,
            async move {
                let result = async {
                    let settings = store
                        .agent_quota_settings()
                        .await
                        .map_err(|_| HostError::state("Quota settings could not be read."))?;
                    let (provider, account) = (row.0.clone(), row.1.clone());
                    // Both OpenCode plans are rows of one provider.
                    let provider = provider.strip_suffix("-go").unwrap_or(&provider);
                    // It may have been turned off since it failed.
                    if !settings.enabled_providers.iter().any(|id| id == provider) {
                        return Ok(json!({ "snapshots": [] }));
                    }
                    let payload =
                        quota_fetch_payload(&settings, &values, Some(provider), Some(&account));
                    fetch_coalesced_agent_quotas(
                        coalescer,
                        store.clone(),
                        settings,
                        payload,
                        Some(provider.to_owned()),
                        Some(account),
                    )
                    .await
                    .map_err(HostError::state)
                }
                .await;
                let _ = inbox.send(ServerCommand::QuotaRetried {
                    row,
                    signature,
                    result,
                });
            },
        );
    }

    pub(super) fn finish_quota_retry(
        &mut self,
        row: QuotaRow,
        signature: u64,
        result: HostResult<Value>,
    ) {
        let mut fresh = result.unwrap_or_else(|_| {
            json!({ "snapshots": [
                { "provider": row.0, "accountId": row.1, "status": "error" }
            ] })
        });
        let Some((fetched_at, cached_signature, cached)) = self.agent_quota_cache.clone() else {
            return;
        };
        // The cache has since been filled for other values; leave it alone.
        if cached_signature != signature {
            return;
        }
        self.agent_quota_pace.stabilize_payload(&mut fresh);
        let recovered = fresh["snapshots"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["status"] == "ok"));
        if let (Some(updated), _) = apply_partial_quota_update(Some(&cached), fresh.clone()) {
            // A failed retry has nothing newer than what is cached.
            if recovered {
                self.agent_quota_cache = Some((fetched_at, signature, updated));
            }
        }
        self.note_quota_retries(&fresh, signature);
        if recovered {
            self.note_quota_pace(&fresh);
            self.schedule_quota_threshold_check();
            self.broadcast_authenticated(event("agentQuotasChanged", json!({ "retried": true })));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn reading(status: &str) -> Value {
        json!({ "snapshots": [{"provider": "agy", "accountId": "default", "status": status}] })
    }

    #[test]
    fn a_failing_quota_waits_longer_each_time_until_it_is_read() {
        let mut retries = QuotaRetries::default();
        retries.remember_environment(7, &json!({"KEY": "value"}));
        let mut now = Instant::now();
        let mut waits = Vec::new();
        for _ in 0..7 {
            let started = retries.note(&reading("error"), 7, now);
            let (row, attempt, wait) = started[0].clone();
            assert_eq!(retries.due(&row, attempt).unwrap().1["KEY"], "value");
            // Failing again before the wait is over changes nothing.
            assert!(retries.note(&reading("error"), 7, now).is_empty());
            waits.push(wait.as_secs() / 60);
            now += wait;
        }
        assert_eq!(waits, vec![2, 4, 8, 16, 32, 60, 60]);

        assert!(retries.note(&reading("ok"), 7, now).is_empty());
        let again = retries.note(&reading("error"), 7, now);
        assert_eq!(again[0].2, Duration::from_secs(120));
    }

    #[test]
    fn a_replaced_wait_does_nothing() {
        let mut retries = QuotaRetries::default();
        let now = Instant::now();
        let (row, first, wait) = retries.note(&reading("error"), 0, now)[0].clone();
        retries.note(&reading("error"), 0, now + wait);
        assert!(retries.due(&row, first).is_none());
        assert!(retries.note(&reading("unavailable"), 0, now).is_empty());
        assert!(retries.due(&row, first + 1).is_none());
    }
}
