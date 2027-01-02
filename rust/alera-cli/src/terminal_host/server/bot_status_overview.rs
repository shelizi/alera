//! One short answer to "how far is everything": what a Bot otherwise puts
//! together from its assignments, the Agents, each report and the quotas.
//! It reads only what the Host already has.
use super::bot_quota_pacing::overview_quota_pacing_line;
use super::bot_work_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use alera_core::runtime::{filter_assignments_by_completion, BotAssignment, BotAssignmentState};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

const MAX_WORDS_CHARS: usize = 200;

fn start_of(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_WORDS_CHARS) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

fn time(at: DateTime<Utc>) -> Value {
    json!(at.to_rfc3339_opts(SecondsFormat::Secs, true))
}

fn time_of_ms(at: &Value) -> Option<Value> {
    at.as_i64()
        .and_then(DateTime::from_timestamp_millis)
        .map(time)
}

/// One row for each account with figures. The tightest period of the whole
/// Agent counts, or that of its models when there is no other.
pub(super) fn quotas_left(view: &Value) -> Vec<Value> {
    let rows = view["agents"].as_array().into_iter().flatten();
    rows.filter_map(|row| {
        let periods = row["periods"].as_array()?;
        let tightest = |scope: &str| {
            let periods = periods.iter().filter(|period| period["scope"] == scope);
            let known =
                periods.filter_map(|period| Some((period["remainingPercent"].as_f64()?, period)));
            known.min_by(|one, other| one.0.total_cmp(&other.0))
        };
        let mut left = json!({"agent":row["agent"]});
        for name in ["account", "accountIndex", "estimated"] {
            if let Some(value) = row.get(name) {
                left[name] = value.clone();
            }
        }
        let mut resets = None;
        if let Some((percent, period)) = tightest("blocking").or_else(|| tightest("model")) {
            left["leftPercent"] = json!(percent.round());
            left["period"] = period["label"].clone();
            resets = time_of_ms(&period["resetsAt"]);
        }
        if row["verdict"] == "exhausted" {
            left["exhausted"] = json!(true);
            // Several periods can be used up, and the last one counts.
            resets = time_of_ms(&row["resetsAt"]).or(resets);
        } else if row["verdict"] == "unknown" && row["status"] == "ok" {
            left["reason"] = row["reason"].clone();
        }
        if let Some(resets) = resets {
            left["resetsAt"] = resets;
        }
        if let Some(ends) = time_of_ms(&row["soonestRunsOutAt"]) {
            left["runsOutAt"] = ends;
        }
        Some(left)
    })
    .collect()
}

impl ServerActor {
    /// What the exact Terminal process of this work reports.
    fn presence_of_work(&self, item: &BotAssignment) -> Option<&AgentPresence> {
        // The Terminal of ended work can already do something else.
        if item.ended_at.is_some() {
            return None;
        }
        let handle = item.session_id.as_deref()?;
        let live = self.sessions.get(handle)?;
        (item.session_instance == Some(live.instance_id()))
            .then(|| self.agent_presence.get(handle))
            .flatten()
    }

    pub(super) async fn own_status_overview(
        &self,
        generation: &str,
        include_completed: bool,
        limit: usize,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        let store = &self.runtime_store;
        let all = store.bot_assignments(&bot).await.map_err(stored)?;
        let pauses = store.bot_quota_pauses(&bot).await.map_err(stored)?;
        let reasons = store.open_reasons(&bot).await.map_err(stored)?;
        let filtered = filter_assignments_by_completion(&all, include_completed, limit);
        let ids: Vec<&str> = filtered.items.iter().map(|item| &*item.id).collect();
        let links = self.links_of_work(&ids).await?;
        let owned: Vec<BotAssignment> = filtered.items.iter().map(|item| (*item).clone()).collect();
        let titles = self.shown_titles(&owned).await?;
        let renewals = self.renewal_words(&owned).await?;

        // Where each text was given first. A question is often also the last
        // thing its Agent said.
        let mut given: HashMap<String, Value> = HashMap::new();
        let mut questions = Vec::new();
        for question in self.asked_by(&bot).await? {
            let words = start_of(question["question"].as_str().unwrap_or_default());
            given
                .entry(words)
                .or_insert_with(|| question["link"].clone());
            questions.push(
                json!({"link":question["link"],"question":question["question"],
                "askedBy":question["askedBy"]}),
            );
        }
        let mut items = Vec::new();
        for item in &owned {
            let presence = self.presence_of_work(item);
            let last =
                presence.map_or(item.updated_at, |seen| seen.updated_at.max(item.updated_at));
            let mut row = json!({"assignmentId":item.id,
                "title":titles.get(&item.id).unwrap_or(&item.title),"state":item.state,
                "agent":item.profile_name,"workspace":item.workspace_name,"lastActionAt":time(last)});
            if let Some(word) = renewals.get(&item.id) {
                row["renewal"] = word.clone();
            }
            // Reading its Terminal or writing to it usually comes next.
            if item.ended_at.is_none() {
                if !item.workspace_id.is_empty() {
                    row["workspaceId"] = json!(item.workspace_id);
                }
                if let Some(tab) = &item.tab_id {
                    row["tabId"] = json!(tab);
                }
                if let Some(handle) = item.session_id.as_ref() {
                    if item.tab_id.as_ref() != Some(handle) {
                        row["handle"] = json!(handle);
                    }
                }
            }
            let waits = item.state == BotAssignmentState::NeedsInput
                || presence.is_some_and(|seen| {
                    matches!(
                        seen.state,
                        AgentPresenceState::Waiting | AgentPresenceState::Blocked
                    )
                });
            if waits {
                row["waitsForUser"] = json!(true);
            }
            if item.background_until.is_some() {
                row["waitsForBackgroundWork"] = json!(true);
            }
            if item.ended_at.is_none() {
                row["currentUsage"] = self
                    .agent_quota_pace
                    .assignment_cumulative_usage_json(&item.id, &item.agent_type);
            }
            if let Some(pause) = pauses.get(&item.id).filter(|p| p.resumed_at.is_none()) {
                row["quotaPause"] = json!({"kind":pause.kind,"reason":pause.reason,
                    "resetsAt":pause.resets_at.map(time),"menuOpen":pause.menu_open,
                    "waitingForQuota":true});
            }
            if let Some(reason) = reasons.get(&item.id) {
                row["openReason"] = json!(reason);
            }
            if let Some(error) = &item.last_error {
                row["lastError"] = json!(error);
            }
            // The user is only pointed to what they have to look at.
            if let Some(link) = links
                .get(&item.id)
                .filter(|_| waits || item.state != BotAssignmentState::Running)
            {
                row["link"] = json!(link);
            }
            // The report is what the Bot has to check, whatever came after it.
            let said = presence.and_then(|seen| seen.last_assistant_message.as_deref());
            let words = match item.state {
                BotAssignmentState::Reported => item.report.as_deref().or(said),
                _ => said.or(item.report.as_deref()),
            };
            let words = words.map(start_of).filter(|words| !words.is_empty());
            if let Some(words) = words {
                match given.get(&words) {
                    Some(first) => row["lastWordsSameAs"] = first.clone(),
                    None => {
                        row["lastWords"] = json!(words);
                        given.insert(words, json!(item.id));
                    }
                }
            }
            items.push(row);
        }

        let mut response = json!({"kind":"assignmentOverview","items":items,
            "openQuestions":questions,"untrustedText":true});
        if !filtered.omitted_by_state.is_empty() {
            response["omittedByState"] = json!(filtered.omitted_by_state);
        }
        if filtered.truncated_by_limit > 0 {
            response["truncatedByLimit"] = json!(filtered.truncated_by_limit);
        }
        let state = store.room_state().await.map_err(stored)?;
        let leads = state.lead_bot_id.as_deref() == Some(&bot);
        let mut approvals = self.waiting_bots().await?;
        approvals.retain(|waits| leads || waits["botId"] == json!(bot));
        if !approvals.is_empty() {
            let approvals = approvals.iter().map(
                |waits| json!({"kind":waits["kind"],"bot":waits["botName"],"title":waits["title"]}),
            );
            response["waitingApprovals"] = approvals.collect();
        }
        // A failed look at the quotas must not hide the work.
        let view = self.cached_quota_view().await.unwrap_or_default();
        let quotas = quotas_left(&view);
        if quotas.is_empty() || view["stale"] == true {
            response["quotaNote"] = json!(match quotas.is_empty() {
                true => "No figures yet. alera.list_agent_quotas reads them.",
                false => "Old figures. alera.list_agent_quotas reads new ones.",
            });
        }
        let read = view["agents"].as_array().into_iter().flatten();
        let read = read.filter(|row| row["periods"].is_array());
        if let Some(oldest) = read.filter_map(|row| row["fetchedAt"].as_i64()).min() {
            response["quotasReadAt"] = json!(time_of_ms(&json!(oldest)));
        }
        response["quotas"] = json!(quotas);
        if let Some(line) = overview_quota_pacing_line(&view, Utc::now().timestamp_millis()) {
            response["quotaPacingLine"] = json!(line);
        }
        Ok(response)
    }
}

#[cfg(test)]
#[path = "bot_status_overview_tests.rs"]
mod bot_status_overview_tests;
