use anyhow::{anyhow, ensure, Result};
use serde::Serialize;
use std::collections::HashMap;

use super::{UsageProvider, UsageSnapshot};

const MAX_PROFILES: usize = 128;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NativeUsageProfiles {
    version: u8,
    since_day: String,
    until_day: String,
    profiles: Vec<NativeUsageProfile>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeUsageProfile {
    provider: UsageProvider,
    // Zero means the default profile. Other numbers are provider-local and
    // snapshot-local; they are not durable account identifiers.
    slot: usize,
    status: ProfileStatus,
    tokens: u64,
    known_cost_usd: f64,
    unpriced_records: u64,
    sessions: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum ProfileStatus {
    Ok,
    Partial,
    Missing,
    Unavailable,
}

pub(super) fn project(snapshot: UsageSnapshot) -> Result<NativeUsageProfiles> {
    ensure!(
        snapshot.sources.len() <= MAX_PROFILES,
        "Too many usage profiles"
    );
    let mut profiles = Vec::with_capacity(snapshot.sources.len());
    let mut sources = HashMap::with_capacity(snapshot.sources.len());
    let mut ordinals = HashMap::<UsageProvider, usize>::new();
    for source in &snapshot.sources {
        let slot = if source.account_id == "default" {
            0
        } else {
            let number = ordinals.entry(source.provider).or_default();
            *number += 1;
            *number
        };
        ensure!(
            sources
                .insert(
                    (source.provider, source.account_id.as_str()),
                    profiles.len()
                )
                .is_none(),
            "Duplicate usage profile"
        );
        let status = match source.status {
            "ok" => ProfileStatus::Ok,
            "partial" => ProfileStatus::Partial,
            "missing" => ProfileStatus::Missing,
            _ => ProfileStatus::Unavailable,
        };
        profiles.push(NativeUsageProfile {
            provider: source.provider,
            slot,
            status,
            tokens: 0,
            known_cost_usd: 0.0,
            unpriced_records: 0,
            sessions: source.distinct_sessions,
        });
    }
    let sum = |left: u64, right| {
        left.checked_add(right)
            .ok_or_else(|| anyhow!("Usage profile count overflow"))
    };
    for bucket in &snapshot.buckets {
        let index = *sources
            .get(&(bucket.provider, bucket.account_id.as_str()))
            .ok_or_else(|| anyhow!("Usage bucket has no profile"))?;
        let row = &mut profiles[index];
        let totals = &bucket.totals;
        // Reasoning is already represented in output for providers that
        // report it as a subset; its separate metric is not added again.
        for count in [
            totals.uncached_input_tokens,
            totals.cached_input_tokens,
            totals.cache_creation_tokens,
            totals.output_tokens,
        ] {
            row.tokens = sum(row.tokens, count)?;
        }
        row.unpriced_records = sum(row.unpriced_records, bucket.unpriced_records)?;
        ensure!(
            bucket.cost_usd.is_finite() && bucket.cost_usd >= 0.0,
            "Invalid usage cost"
        );
        row.known_cost_usd += bucket.cost_usd;
        ensure!(row.known_cost_usd.is_finite(), "Usage cost overflow");
    }
    profiles.sort_by_key(|row| (row.provider, row.slot));
    Ok(NativeUsageProfiles {
        version: 1,
        since_day: snapshot.since_day,
        until_day: snapshot.until_day,
        profiles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_quota::usage::{
        pricing, UsageBucket, UsageCostSource, UsageSource, UsageTokenTotals,
    };
    use serde_json::{json, Value};

    fn source(
        provider: UsageProvider,
        id: &str,
        status: &'static str,
        sessions: usize,
    ) -> UsageSource {
        UsageSource {
            provider,
            account_id: id.into(),
            display_name: "PRIVATE-LABEL".into(),
            status,
            scanned_files: 2,
            skipped_files: 1,
            distinct_sessions: sessions,
            message: Some("PRIVATE-PATH".into()),
        }
    }

    fn bucket(provider: UsageProvider, id: &str, tokens: u64) -> UsageBucket {
        UsageBucket {
            day: "2026-12-18".into(),
            provider,
            account_id: id.into(),
            display_name: "PRIVATE-LABEL".into(),
            model: "PRIVATE-MODEL".into(),
            totals: UsageTokenTotals {
                uncached_input_tokens: tokens,
                cached_input_tokens: 2,
                cache_creation_tokens: 3,
                output_tokens: 4,
                reasoning_tokens: 1,
            },
            cost_usd: 0.25,
            cache_savings_usd: 0.5,
            cost_source: UsageCostSource::ModelPriced,
            records: 2,
            unpriced_records: 1,
            sessions: 1,
        }
    }

    fn snapshot(sources: Vec<UsageSource>, buckets: Vec<UsageBucket>) -> UsageSnapshot {
        UsageSnapshot {
            read_at: 0,
            since_day: "2026-12-12".into(),
            until_day: "2026-12-18".into(),
            sources,
            buckets,
            pricing: pricing::PricingState {
                status: "unavailable",
                source: "fixture",
                known_models: 0,
            },
            scan_duration_ms: 0,
        }
    }

    #[test]
    fn native_usage_profile_projection_keeps_counts_and_never_serializes_labels() {
        use UsageProvider::{Claude, Codex};
        let mut second_bucket = bucket(Claude, "PRIVATE-ACCOUNT-ID", 11);
        second_bucket.day = "2026-12-17".into();
        let row = project(snapshot(
            vec![
                source(Codex, "default", "ok", 0),
                source(Claude, "default", "missing", 0),
                source(Claude, "PRIVATE-ACCOUNT-ID", "partial", 1),
            ],
            vec![bucket(Claude, "PRIVATE-ACCOUNT-ID", 10), second_bucket],
        ))
        .unwrap();
        let value: Value = serde_json::to_value(row).unwrap();
        assert_eq!(
            value,
            json!({
                "version": 1, "sinceDay": "2026-12-12", "untilDay": "2026-12-18",
                "profiles": [
                    {"provider": "claude", "slot": 0, "status": "missing", "tokens": 0, "knownCostUsd": 0.0, "unpricedRecords": 0, "sessions": 0},
                    {"provider": "claude", "slot": 1, "status": "partial", "tokens": 39, "knownCostUsd": 0.5, "unpricedRecords": 2, "sessions": 1},
                    {"provider": "codex", "slot": 0, "status": "ok", "tokens": 0, "knownCostUsd": 0.0, "unpricedRecords": 0, "sessions": 0}
                ],
            })
        );
        assert!(!value.to_string().contains("PRIVATE"));
    }

    #[test]
    fn native_usage_profile_projection_fails_closed_for_unbounded_or_inconsistent_data() {
        use UsageProvider::Claude;
        assert!(project(snapshot(
            vec![
                source(Claude, "default", "ok", 1),
                source(Claude, "default", "partial", 2)
            ],
            vec![],
        ))
        .is_err());
        assert!(project(snapshot(vec![], vec![bucket(Claude, "unknown", 1)])).is_err());
        assert!(project(snapshot(
            vec![source(Claude, "default", "ok", 1)],
            vec![bucket(Claude, "default", u64::MAX)],
        ))
        .is_err());
        let oversized: Vec<_> = (0..=MAX_PROFILES)
            .map(|i| source(Claude, &i.to_string(), "ok", 0))
            .collect();
        assert!(project(snapshot(oversized, vec![])).is_err());
    }
}
