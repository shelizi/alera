use anyhow::{anyhow, ensure, Result};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

use super::{UsageProvider, UsageSnapshot};

const MAX_PROFILES: usize = 128;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NativeUsageProfiles {
    version: u8,
    since_day: String,
    until_day: String,
    profiles: Vec<NativeUsageProfile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<Vec<NativeUsageModel>>,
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

// Exact public aliases only: arbitrary configured model IDs, arbitrary suffixes,
// paths and transcript strings are never emitted or used as grouping keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
enum ModelFamily {
    ClaudeHaiku,
    ClaudeOpus,
    ClaudeSonnet,
    Gpt5,
    Gpt5Codex,
    Grok4,
    Other,
}

fn public_family(provider: UsageProvider, model: &str) -> ModelFamily {
    use ModelFamily::*;
    match (provider, model) {
        (UsageProvider::Claude, "claude-haiku-4-5" | "claude-haiku-4-5-20251001") => ClaudeHaiku,
        (
            UsageProvider::Claude,
            "claude-opus-4"
            | "claude-opus-4-20250514"
            | "claude-opus-4-1"
            | "claude-opus-4-1-20250805"
            | "claude-opus-4-5"
            | "claude-opus-4-5-20251101"
            | "claude-opus-4-6",
        ) => ClaudeOpus,
        (
            UsageProvider::Claude,
            "claude-sonnet-4"
            | "claude-sonnet-4-20250514"
            | "claude-sonnet-4-5"
            | "claude-sonnet-4-5-20250929"
            | "claude-sonnet-4-6",
        ) => ClaudeSonnet,
        (
            UsageProvider::Codex,
            "gpt-5" | "gpt-5-mini" | "gpt-5-nano" | "gpt-5.1" | "gpt-5.2" | "gpt-5.3" | "gpt-5.4",
        ) => Gpt5,
        (
            UsageProvider::Codex,
            "gpt-5-codex" | "gpt-5.1-codex" | "gpt-5.1-codex-max" | "gpt-5.1-codex-mini"
            | "gpt-5.2-codex" | "gpt-5.3-codex",
        ) => Gpt5Codex,
        (
            UsageProvider::Grok,
            "grok-4" | "grok-4-0709" | "grok-4-fast" | "grok-4.1-fast" | "grok-4.3"
            | "grok-4.5-build",
        ) => Grok4,
        _ => Other,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeUsageModel {
    provider: UsageProvider,
    family: ModelFamily,
    tokens: u64,
    known_cost_usd: f64,
    unpriced_records: u64,
}

pub(super) fn project(
    snapshot: UsageSnapshot,
    include_models: bool,
) -> Result<NativeUsageProfiles> {
    ensure!(
        snapshot.sources.len() <= MAX_PROFILES,
        "Too many usage profiles"
    );
    let mut profiles = Vec::with_capacity(snapshot.sources.len());
    let mut models = BTreeMap::new();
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
        let mut bucket_tokens = 0;
        for count in [
            totals.uncached_input_tokens,
            totals.cached_input_tokens,
            totals.cache_creation_tokens,
            totals.output_tokens,
        ] {
            bucket_tokens = sum(bucket_tokens, count)?;
        }
        row.tokens = sum(row.tokens, bucket_tokens)?;
        row.unpriced_records = sum(row.unpriced_records, bucket.unpriced_records)?;
        ensure!(
            bucket.cost_usd.is_finite() && bucket.cost_usd >= 0.0,
            "Invalid usage cost"
        );
        row.known_cost_usd += bucket.cost_usd;
        ensure!(row.known_cost_usd.is_finite(), "Usage cost overflow");
        if include_models {
            let family = public_family(bucket.provider, &bucket.model);
            let model = models
                .entry((bucket.provider, family))
                .or_insert(NativeUsageModel {
                    provider: bucket.provider,
                    family,
                    tokens: 0,
                    known_cost_usd: 0.0,
                    unpriced_records: 0,
                });
            model.tokens = sum(model.tokens, bucket_tokens)?;
            model.unpriced_records = sum(model.unpriced_records, bucket.unpriced_records)?;
            model.known_cost_usd += bucket.cost_usd;
            ensure!(
                model.known_cost_usd.is_finite(),
                "Usage model cost overflow"
            );
        }
    }
    profiles.sort_by_key(|row| (row.provider, row.slot));
    Ok(NativeUsageProfiles {
        version: if include_models { 2 } else { 1 },
        since_day: snapshot.since_day,
        until_day: snapshot.until_day,
        profiles,
        models: include_models.then(|| models.into_values().collect()),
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

    fn project(snapshot: UsageSnapshot) -> Result<NativeUsageProfiles> {
        super::project(snapshot, false)
    }

    #[test]
    fn native_usage_models_merge_only_public_families_without_exporting_raw_model_or_sessions() {
        use UsageProvider::{Claude, Codex};
        let mut labeled = bucket(Claude, "PRIVATE-ACCOUNT-ID", 10);
        labeled.model = "claude-sonnet-4-5-20250929".into();
        let mut same_family = bucket(Claude, "default", 20);
        same_family.model = "claude-sonnet-4-6".into();
        let mut custom = bucket(Claude, "default", 8);
        custom.model = "claude-sonnet-4-6-PRIVATE-MODEL".into();
        let mut wrong_provider = bucket(Codex, "default", 9);
        wrong_provider.model = "claude-sonnet-4-6".into();
        let value = serde_json::to_value(
            super::project(
                snapshot(
                    vec![
                        source(Claude, "default", "ok", 1),
                        source(Claude, "PRIVATE-ACCOUNT-ID", "partial", 1),
                        source(Codex, "default", "ok", 1),
                    ],
                    vec![labeled, same_family, custom, wrong_provider],
                ),
                true,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(value["version"], 2);
        assert_eq!(
            value["models"],
            json!([
                {"provider": "claude", "family": "claudeSonnet", "tokens": 48, "knownCostUsd": 0.5, "unpricedRecords": 2},
                {"provider": "claude", "family": "other", "tokens": 17, "knownCostUsd": 0.25, "unpricedRecords": 1},
                {"provider": "codex", "family": "other", "tokens": 18, "knownCostUsd": 0.25, "unpricedRecords": 1},
            ])
        );
        assert!(!value.to_string().contains("PRIVATE"));
        assert!(!value.to_string().contains("claude-sonnet"));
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
