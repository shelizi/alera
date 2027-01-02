//! Measures what each piece of work used, after its Agent reported. Nothing
//! waits for this, and a failure only leaves the work without data.
use super::agent_model_switch::read_terminal_transcript_model;
use super::deferred_admission::DeferredRequestClass;
use super::{ServerActor, ServerCommand};
use crate::agent_quota::{
    quota_can_be_read, read_session_delta, read_session_use, AccountRise, SessionDeltaUse,
    SessionUse,
};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::{
    EndedWork, MeasuredWork, RuntimeStore, WorkTokens, WorkUse, LEAD_USAGE_PREFIX,
};
use chrono::{DateTime, Duration, Utc};

/// After this the work is measured without a reading that came after it.
const READING_TAKES: Duration = Duration::minutes(40);
/// When to look again for a reading.
const LOOK_AGAIN: Duration = Duration::minutes(5);
/// Minimum interval between incremental reads of a running worker's open turn.
const RUNNING_SAMPLE_INTERVAL: Duration = Duration::minutes(5);

pub(super) struct WorkUseRead {
    pub(super) work: EndedWork,
    pub(super) used: Option<SessionUse>,
    pub(super) effort: Option<String>,
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

fn work_use(read: Option<SessionUse>, effort: Option<String>) -> WorkUse {
    let Some(used) = read else {
        return WorkUse {
            effort,
            algorithm_version: WorkUse::CURRENT_ALGORITHM_VERSION,
            ..WorkUse::default()
        };
    };
    WorkUse {
        algorithm_version: WorkUse::CURRENT_ALGORITHM_VERSION,
        account_key: Some(used.account_key),
        model: Some(used.model),
        effort,
        tokens: Some(WorkTokens {
            input: count(used.input),
            cached_input: count(used.cached_input),
            cache_creation: count(used.cache_creation),
            output: count(used.output),
        }),
        week_percent: used.week_percent,
        session_percent: used.session_percent,
        shared: used.shared,
    }
}

impl ServerActor {
    /// The next work that can be measured, or when to look again.
    pub(super) async fn next_work_to_measure(
        &self,
        now: DateTime<Utc>,
    ) -> anyhow::Result<Result<EndedWork, Option<DateTime<Utc>>>> {
        let waiting = self.runtime_store.ended_work_to_measure().await?;
        if waiting.is_empty() {
            return Ok(Err(None));
        }
        let settings = self.runtime_store.agent_quota_settings().await?;
        let given_up = (now - READING_TAKES).timestamp_millis();
        let ready = waiting.into_iter().find(|work| {
            work.ended_at <= given_up
                || !quota_can_be_read(&work.agent, &settings.enabled_providers)
                || self
                    .agent_quota_pace
                    .was_read_after(&work.agent, work.ended_at)
        });
        Ok(ready.ok_or(Some(now + LOOK_AGAIN)))
    }

    /// Reads the use of one piece of work at a time, away from the actor.
    pub(super) async fn measure_work_usage(&mut self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if self.bot_wakes.measures_work {
            return None;
        }
        let work = match self.next_work_to_measure(now).await {
            Ok(Ok(work)) => work,
            Ok(Err(next)) => return next,
            Err(error) => {
                tracing::warn!("the use of finished work could not be looked up: {error}");
                return Some(now + LOOK_AGAIN);
            }
        };
        // A test must not read the transcripts of this computer.
        if cfg!(test) {
            return None;
        }
        let store = self.runtime_store.clone();
        let inbox = self.inbox.clone();
        let rises = self
            .agent_quota_pace
            .rises_around(&work.agent, work.started_at, work.ended_at);
        let scheduled = self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "botWorkUsage.read",
            None,
            async move {
                let (used, effort) = read(&store, &work, rises).await;
                let _ = inbox.send(ServerCommand::WorkUseRead(Box::new(WorkUseRead {
                    work,
                    used,
                    effort,
                })));
            },
        );
        if scheduled.is_err() {
            return Some(now + LOOK_AGAIN);
        }
        self.bot_wakes.measures_work = true;
        None
    }

    pub(super) async fn finish_work_usage(&mut self, read: WorkUseRead, now: DateTime<Utc>) {
        self.bot_wakes.measures_work = false;
        let WorkUseRead { work, used, effort } = read;
        self.agent_quota_pace
            .clear_running_work(&work.assignment_id);
        let ran_build_or_test = used.as_ref().is_some_and(|u| u.ran_build_or_test);
        let used = work_use(used, effort);
        if let Err(error) = self.runtime_store.save_work_use(work.id, &used, now).await {
            // The next tick of the queue tries again.
            tracing::warn!("the use of finished work was not stored: {error}");
            return;
        }
        let changed_files = self
            .runtime_store
            .changed_file_count_for_assignment(&work.assignment_id)
            .await
            .ok()
            .flatten();
        let refined_type = alera_core::runtime::refine_work_type_from_behavior(
            work.work_type.as_deref(),
            ran_build_or_test,
            changed_files,
        );
        if refined_type.as_deref() != work.work_type.as_deref() {
            if let Some(ref wt) = refined_type {
                let _ = self.runtime_store.update_work_usage_type(work.id, wt).await;
            }
        }
        if used.tokens.is_some() {
            if let (Some(est), Some(actual)) = (work.estimated_week_percent, used.week_percent) {
                self.agent_quota_pace.calibration.note_work_estimate_result(
                    &work.agent,
                    est,
                    work.estimated_p80_week_percent,
                    actual,
                );
            }
            self.agent_quota_pace.add_measured_work([MeasuredWork {
                assignment_id: work.assignment_id,
                agent: work.agent,
                started_at: work.started_at,
                ended_at: work.ended_at,
                work_type: refined_type,
                estimated_week_percent: work.estimated_week_percent,
                estimated_p80_week_percent: work.estimated_p80_week_percent,
                used,
            }]);
        }
        // More work may be waiting to be measured.
        self.schedule_quota_threshold_check();
    }

    /// Samples only newly appended bytes of running workers' open turns at most
    /// once every 5 minutes so single-turn jobs show live cumulative usage.
    pub(super) async fn sample_running_work_usage(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        if cfg!(test) {
            return None;
        }
        let Ok(running) = self.runtime_store.running_assignments_for_usage().await else {
            return Some(now + RUNNING_SAMPLE_INTERVAL);
        };
        if running.is_empty() {
            return None;
        }
        let Ok(settings) = self.runtime_store.agent_quota_settings().await else {
            return Some(now + RUNNING_SAMPLE_INTERVAL);
        };
        let now_ms = now.timestamp_millis();
        let interval_ms = RUNNING_SAMPLE_INTERVAL.num_milliseconds();
        for (assignment_id, agent, native_id) in running {
            if !matches!(agent.as_str(), "claude" | "codex" | "grok")
                || !self
                    .agent_quota_pace
                    .running_sample_due(&assignment_id, now_ms, interval_ms)
            {
                continue;
            }
            let cursor = self.agent_quota_pace.running_cursor(&assignment_id);
            let profiles = serde_json::json!(settings.claude_profiles);
            let inbox = self.inbox.clone();
            let _ = self.deferred_admission.schedule(
                DeferredRequestClass::Bulk,
                "botWorkUsage.sampleRunning",
                None,
                async move {
                    if let Some(delta) =
                        read_session_delta(&agent, profiles, native_id, cursor).await
                    {
                        let _ = inbox.send(ServerCommand::RunningWorkSampled {
                            assignment_id,
                            agent,
                            delta: Box::new(delta),
                            sampled_at: now_ms,
                        });
                    }
                },
            );
        }
        Some(now + RUNNING_SAMPLE_INTERVAL)
    }

    pub(super) fn finish_running_work_sample(
        &mut self,
        assignment_id: String,
        agent: String,
        delta: SessionDeltaUse,
        sampled_at: i64,
    ) {
        self.agent_quota_pace
            .record_running_delta(&assignment_id, &agent, &delta, sampled_at);
    }

    /// Records the lead Bot's own turn usage under `lead:{chat_id}` using an
    /// incremental byte-offset read. Non-lead Bots are skipped so they count
    /// as "other".
    pub(super) async fn record_lead_turn_usage(
        &mut self,
        chat_id: &str,
        bot_id: &str,
        ended_at: DateTime<Utc>,
    ) {
        let Ok(state) = self.runtime_store.room_state().await else {
            return;
        };
        if state.lead_bot_id.as_deref() != Some(bot_id) {
            return;
        }
        if cfg!(test) {
            return;
        }
        let Ok(Some(record)) = self.runtime_store.management_session(chat_id).await else {
            return;
        };
        let agent = match record.provider {
            ManagementProvider::Claude => "claude",
            ManagementProvider::Codex => "codex",
            ManagementProvider::Grok => "grok",
            _ => return,
        };
        let Some(native_id) = record.native_session_id else {
            return;
        };
        let Ok(settings) = self.runtime_store.agent_quota_settings().await else {
            return;
        };
        let cursor = self.agent_quota_pace.lead_cursor(chat_id);
        let profiles = serde_json::json!(settings.claude_profiles);
        let inbox = self.inbox.clone();
        let chat_id = chat_id.to_string();
        let agent_owned = agent.to_string();
        let ended_ms = ended_at.timestamp_millis();
        let _ = self.deferred_admission.schedule(
            DeferredRequestClass::Bulk,
            "botWorkUsage.leadTurn",
            None,
            async move {
                if let Some(delta) =
                    read_session_delta(&agent_owned, profiles, native_id, cursor).await
                {
                    let _ = inbox.send(ServerCommand::LeadTurnUsageRead {
                        chat_id,
                        agent: agent_owned,
                        ended_at: ended_ms,
                        delta: Box::new(delta),
                    });
                }
            },
        );
    }

    pub(super) async fn finish_lead_turn_usage(
        &mut self,
        chat_id: String,
        agent: String,
        ended_at: i64,
        delta: SessionDeltaUse,
        now: DateTime<Utc>,
    ) {
        self.agent_quota_pace
            .set_lead_cursor(chat_id.clone(), delta.cursor.clone());
        let total_tokens = delta
            .input
            .saturating_add(delta.cached_input)
            .saturating_add(delta.cache_creation)
            .saturating_add(delta.output);
        if total_tokens == 0 {
            return;
        }
        let fallback_w = delta.input as f64
            + delta.cache_creation as f64
            + delta.cached_input as f64 * 0.1
            + delta.output as f64 * 5.0;
        let week_percent = self
            .agent_quota_pace
            .week_percent_per_token(&agent, Some(&delta.account_key))
            .map(|rate| fallback_w * rate);
        let used = WorkUse {
            algorithm_version: WorkUse::CURRENT_ALGORITHM_VERSION,
            account_key: Some(delta.account_key),
            model: (!delta.model.is_empty()).then_some(delta.model),
            effort: None,
            tokens: Some(WorkTokens {
                input: count(delta.input),
                cached_input: count(delta.cached_input),
                cache_creation: count(delta.cache_creation),
                output: count(delta.output),
            }),
            week_percent,
            session_percent: None,
            shared: false,
        };
        let assignment_id = format!("{LEAD_USAGE_PREFIX}{chat_id}");
        if let Err(error) = self
            .runtime_store
            .insert_lead_work_use(&assignment_id, &agent, ended_at, ended_at, &used, now)
            .await
        {
            tracing::warn!("lead turn usage was not stored: {error}");
            return;
        }
        self.agent_quota_pace.add_measured_work([MeasuredWork {
            assignment_id,
            agent,
            started_at: ended_at,
            ended_at,
            work_type: None,
            estimated_week_percent: None,
            estimated_p80_week_percent: None,
            used,
        }]);
    }
}

async fn read(
    store: &RuntimeStore,
    work: &EndedWork,
    rises: Vec<AccountRise>,
) -> (Option<SessionUse>, Option<String>) {
    let (Some(native), Ok(settings)) = (&work.native_id, store.agent_quota_settings().await) else {
        return (None, work.dispatched_effort.clone());
    };
    let used = read_session_use(
        &work.agent,
        serde_json::json!(settings.claude_profiles),
        native.clone(),
        work.started_at,
        work.ended_at,
        rises,
    )
    .await;
    let effort = match &work.workspace_id {
        Some(workspace) => {
            read_terminal_transcript_model(store, &work.agent, workspace, native)
                .await
                .1
        }
        _ => None,
    };
    (used, effort.or_else(|| work.dispatched_effort.clone()))
}

#[cfg(test)]
mod tests {
    use super::super::bot_quota_thresholds_tests::setup_lead;
    use super::super::bot_wake_queue_tests::report;
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn work_waits_for_a_reading_and_is_measured_once() {
        let mut fixture = setup_lead(&["codex"]).await;
        let start = Utc::now();
        report(&fixture, 1, "Done", start).await;
        let actor = &mut fixture.actor;
        let next = actor.next_work_to_measure(start).await.unwrap();
        assert_eq!(next, Err(Some(start + LOOK_AGAIN)));
        // Without any reading it is measured later all the same.
        let late = start + READING_TAKES;
        assert!(actor.next_work_to_measure(late).await.unwrap().is_ok());

        actor.note_quota_pace(&json!({"snapshots": [{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": (start + Duration::minutes(1)).timestamp_millis(),
            "windows": [{"label": "Weekly", "usedPercent": 10.0}]
        }]}));
        let work = actor.next_work_to_measure(start).await.unwrap().unwrap();
        assert_eq!(work.assignment_id, "work-1");
        let read = WorkUseRead {
            work,
            used: Some(SessionUse {
                account_key: "default".into(),
                model: "gpt-6".into(),
                input: 1,
                cached_input: 2,
                cache_creation: 3,
                output: 4,
                week_percent: Some(1.5),
                session_percent: None,
                shared: false,
                ran_build_or_test: false,
            }),
            effort: Some("high".into()),
        };
        actor.finish_work_usage(read, start).await;
        assert_eq!(actor.next_work_to_measure(late).await.unwrap(), Err(None));
        let stored = actor.runtime_store.measured_work_since(0).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].used.week_percent, Some(1.5));
        assert_eq!(stored[0].used.tokens.unwrap().output, 4);
    }

    #[test]
    fn effort_is_kept_even_without_readable_transcript_usage() {
        let used = work_use(None, Some("high".into()));
        assert_eq!(used.effort.as_deref(), Some("high"));
        assert_eq!(used.algorithm_version, WorkUse::CURRENT_ALGORITHM_VERSION);
        assert!(used.tokens.is_none());
    }

    #[tokio::test]
    async fn work_that_cannot_be_read_is_stored_without_data() {
        let mut fixture = setup_lead(&[]).await;
        let start = Utc::now();
        report(&fixture, 1, "Done", start).await;
        let actor = &mut fixture.actor;
        // Its quota is never read, so there is nothing to wait for.
        let work = actor.next_work_to_measure(start).await.unwrap().unwrap();
        let read = WorkUseRead {
            work,
            used: None,
            effort: None,
        };
        actor.finish_work_usage(read, start).await;
        assert_eq!(actor.next_work_to_measure(start).await.unwrap(), Err(None));
        let stored = actor.runtime_store.measured_work_since(0).await.unwrap();
        assert!(stored.is_empty());
    }

    #[tokio::test]
    async fn finish_lead_turn_usage_records_under_lead_prefix_and_updates_cursor() {
        let mut fixture = setup_lead(&["claude"]).await;
        let now = Utc::now();
        let chat_id = fixture.chat.clone();
        let delta = SessionDeltaUse {
            account_key: "default".into(),
            model: "claude-opus-5".into(),
            input: 200,
            cached_input: 1000,
            cache_creation: 0,
            output: 50,
            weight: 550.0,
            cursor: crate::agent_quota::TranscriptCursor {
                path: std::path::PathBuf::from("lead.jsonl"),
                account_key: "default".into(),
                offset: 512,
                model: "claude-opus-5".into(),
            },
        };
        fixture
            .actor
            .finish_lead_turn_usage(
                chat_id.clone(),
                "claude".into(),
                now.timestamp_millis(),
                delta,
                now,
            )
            .await;
        assert_eq!(
            fixture
                .actor
                .agent_quota_pace
                .lead_cursor(&chat_id)
                .unwrap()
                .offset,
            512
        );
        let stored = fixture
            .actor
            .runtime_store
            .measured_work_since(0)
            .await
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(
            stored[0].assignment_id,
            format!("{LEAD_USAGE_PREFIX}{chat_id}")
        );
        assert_eq!(stored[0].used.tokens.unwrap().input, 200);
    }
}
