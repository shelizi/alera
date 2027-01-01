//! Sorts what an Agent reports: messages and tool summaries join the
//! conversation, details wait to be opened, and the rest describes its state.
use super::*;
use alera_core::management_tool_detail::ManagementToolDetail;
use alera_core::management_tool_summary::project_tool_update;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_COMMANDS: usize = 200;
const MAX_TASKS: usize = 100;
const MAX_SUGGESTION: usize = 500;
/// Most take two or three seconds.
pub(super) const SUGGESTION_WAIT: Duration = Duration::from_secs(12);
const MAX_CALL_ID: usize = 512;
const MAX_STARTUP_CALLS: usize = 64;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Reported {
    commands: Value,
    plan: Value,
    pub(super) usage: Value,
    /// What the Agent expects the user to write next.
    suggestion: Option<String>,
    #[serde(default)]
    pub(super) reply: next_words::ReplyEnd,
    details: BTreeMap<String, Detail>,
    /// Whether the person has written since this Agent process started.
    prompted: bool,
    /// Calls the Agent made for itself while starting, such as its own hooks.
    startup_calls: BTreeSet<String>,
    #[serde(default)]
    compaction: Compaction,
}

/// What tells when the lead is better off in a new conversation. It counts for
/// this Agent process only, the Host adds it up.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Compaction {
    count: u32,
    /// The context after the first request this process saw.
    first_used: Option<u64>,
    /// The context before the latest compactions the program did by itself.
    autos: Vec<u64>,
    /// The context after the latest compaction.
    after: Option<u64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Detail {
    detail: ManagementToolDetail,
    unsaved: bool,
    finished: bool,
}

const KEPT_AUTOS: usize = 3;

fn short(value: &Value, limit: usize) -> String {
    let text = value.as_str().unwrap_or_default();
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

impl State {
    /// Returns what belongs in the conversation, if anything does.
    pub(super) fn digest(&mut self, update: Value, replay: bool) -> Option<Value> {
        let update = match update["sessionUpdate"].as_str() {
            Some("available_commands_update") => {
                self.reported.commands = update["availableCommands"]
                    .as_array()?
                    .iter()
                    .take(MAX_COMMANDS)
                    .map(|item| {
                        json!({"name":short(&item["name"], 128),
                            "description":short(&item["description"], 300),
                            "hint":short(&item["input"]["hint"], 128)})
                    })
                    .filter(|item| item["name"] != "")
                    .collect();
                return None;
            }
            Some("plan") => {
                self.reported.plan = update["entries"]
                    .as_array()?
                    .iter()
                    .take(MAX_TASKS)
                    .map(|item| {
                        json!({"content":short(&item["content"], 500),
                            "status":short(&item["status"], 32)})
                    })
                    .collect();
                return None;
            }
            Some("usage_update") => {
                let (used, size) = (update["used"].as_u64()?, update["size"].as_u64()?);
                self.reported.usage = json!({"used":used,"size":size});
                if !replay && used > 0 {
                    let seen = &mut self.reported.compaction;
                    seen.first_used.get_or_insert(used);
                    if seen.count > 0 {
                        seen.after.get_or_insert(used);
                    }
                }
                if let (Some(amount), Some(currency)) = (
                    update["cost"]["amount"].as_f64(),
                    update["cost"]["currency"].as_str().filter(|c| c.len() <= 8),
                ) {
                    self.reported.usage["cost"] = json!({"amount":amount,"currency":currency});
                }
                // Work in the background can start a turn nobody asked for.
                // This is all that tells its end.
                if !replay && self.turn.is_none() {
                    self.end_reply(false, false);
                    let guess = self.take_guess();
                    self.suggest(guess);
                }
                return None;
            }
            Some(crate::management_native::COMPACTED) => {
                if !replay {
                    let used = self.reported.usage["used"].as_u64();
                    let pre = update["preTokens"].as_u64().or(used);
                    let seen = &mut self.reported.compaction;
                    seen.count = seen.count.saturating_add(1);
                    seen.after = None;
                    // One the user asked for says nothing of when it happens.
                    if let Some(pre) = pre.filter(|_| update["manual"] != true) {
                        seen.autos.push(pre);
                        if seen.autos.len() > KEPT_AUTOS {
                            seen.autos.remove(0);
                        }
                    }
                }
                return None;
            }
            Some("prompt_suggestion") => {
                // One that comes late belongs to what is over by now.
                let text = update["suggestion"].as_str().unwrap_or_default().trim();
                let fits = !text.is_empty() && text.chars().count() <= MAX_SUGGESTION;
                // What the Bot wrote itself comes first.
                let written = self.reported.reply.on && !self.suggests_nothing();
                if fits && !replay && !written {
                    self.suggest(Some(text.to_owned()));
                }
                return None;
            }
            // The transport took those that matter.
            Some(crate::management_native::OWN_TURN) => return None,
            Some("agent_message_chunk") => self.hear_reply(update)?,
            Some("user_message_chunk") => {
                self.end_reply(replay, false);
                update
            }
            Some("tool_call" | "tool_call_update") => {
                if !replay {
                    if self.is_startup_call(&update) {
                        return None;
                    }
                    self.observe_detail(&update);
                }
                if update["sessionUpdate"] == "tool_call" {
                    self.end_reply(replay, false);
                }
                project_tool_update(&update)
            }
            _ => update,
        };
        Some(if replay {
            json!({"kind":"update","replay":true,"update":update})
        } else {
            json!({"kind":"update","update":update})
        })
    }

    pub(super) fn prompted(&mut self) {
        self.reported.prompted = true;
        self.take_guess();
        self.forget_suggestion();
    }

    pub(super) fn suggest(&mut self, text: Option<String>) {
        if let Some(text) = text.filter(|_| self.phase == Phase::Ready) {
            self.reported.suggestion = Some(short(&json!(text), MAX_SUGGESTION));
        }
    }

    pub(super) fn suggests_nothing(&self) -> bool {
        self.reported.suggestion.is_none()
    }

    pub(super) fn forget_suggestion(&mut self) {
        self.reported.suggestion = None;
    }

    /// Nobody asked for these, so they are no part of the conversation. One
    /// may still end after the first message.
    fn is_startup_call(&mut self, update: &Value) -> bool {
        let Some(call) = update["toolCallId"].as_str() else {
            return !self.reported.prompted;
        };
        if !self.reported.prompted
            && self.reported.startup_calls.len() < MAX_STARTUP_CALLS
            && call.len() <= MAX_CALL_ID
        {
            self.reported.startup_calls.insert(call.to_owned());
        }
        !self.reported.prompted || self.reported.startup_calls.contains(call)
    }

    fn observe_detail(&mut self, update: &Value) {
        let Some(call) = update["toolCallId"]
            .as_str()
            .filter(|call| !call.is_empty() && call.len() <= MAX_CALL_ID)
        else {
            return;
        };
        let known = self.reported.details.entry(call.to_owned()).or_default();
        known.unsaved |= known.detail.observe(update) && !known.detail.is_empty();
        known.finished |= matches!(update["status"].as_str(), Some("completed" | "failed"));
    }

    pub(super) fn offered(&self) -> Option<Vec<Value>> {
        self.reported.commands.as_array().cloned()
    }

    pub(super) fn report(&self, status: &mut Value) {
        status["commands"] = self.reported.commands.clone();
        status["plan"] = self.reported.plan.clone();
        status["usage"] = self.reported.usage.clone();
        let seen = &self.reported.compaction;
        status["compaction"] = json!({"count":seen.count,"firstUsed":seen.first_used,
            "autos":seen.autos,"after":seen.after});
        status["backgroundTasks"] = json!(self.background.running());
        status["suggestion"] = json!(self.reported.suggestion);
        status["imagesSupported"] = json!(self.images);
    }
}

/// Runs with the message checkpoints. Finished calls then live on disk only.
pub(super) async fn save_details(shared: &Shared, p: &SessionPersistence) {
    let (generation, details) = {
        let mut s = state(shared);
        if !s.native_bound {
            return;
        }
        let mut details = Vec::new();
        for (call, known) in &mut s.reported.details {
            if std::mem::take(&mut known.unsaved) {
                details.push((call.clone(), known.detail.clone()));
            }
        }
        (s.generation.clone(), details)
    };
    let saved = timeout(
        Duration::from_secs(5),
        p.store
            .save_management_tool_details(&p.id, &generation, &details),
    )
    .await;
    let failed = !matches!(saved, Ok(Ok(())));
    let mut s = state(shared);
    if failed {
        // Details are a convenience; losing them must not stop a conversation.
        for (call, _) in &details {
            if let Some(known) = s.reported.details.get_mut(call) {
                known.unsaved = true;
            }
        }
        tracing::warn!("management tool details were not saved");
        while s.reported.details.len() > 64 {
            s.reported.details.pop_first();
        }
    } else {
        s.reported
            .details
            .retain(|_, known| known.unsaved || !known.finished);
    }
}

impl ManagementAgent {
    /// Whether the lead just finished and may still suggest a message.
    pub(crate) fn awaits_suggestion(&self) -> bool {
        let lead = self.kept.as_ref().and_then(|id| self.named.get(id));
        lead.is_some_and(|run| {
            let s = state(&run.shared);
            s.phase == Phase::Ready
                && s.reported.suggestion.is_none()
                && s.suggests_until
                    .is_some_and(|until| tokio::time::Instant::now() < until)
        })
    }

    /// Newer than what is saved, while the call still runs.
    pub(crate) fn live_tool_detail(
        &self,
        id: &str,
        generation: &str,
        call: &str,
    ) -> Option<ManagementToolDetail> {
        let s = state(&self.named.get(id)?.shared);
        (s.generation == generation)
            .then(|| s.reported.details.get(call).map(|d| d.detail.clone()))
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_lasts_until_the_next_message() {
        let mut s = State::new(ManagementProvider::Claude);
        let update = json!({"sessionUpdate":"prompt_suggestion","suggestion":" Run the tests\n"});
        s.phase = Phase::Running;
        assert!(s.digest(update.clone(), false).is_none());
        assert!(s.status()["suggestion"].is_null());
        s.phase = Phase::Ready;
        assert!(s.digest(update, false).is_none());
        assert_eq!(s.status()["suggestion"], "Run the tests");
        s.prompted();
        assert!(s.status()["suggestion"].is_null());
    }

    #[test]
    fn reports_are_sorted_into_conversation_details_and_state() {
        let mut s = State::new(ManagementProvider::Claude);
        assert!(s
            .digest(json!({"sessionUpdate":"available_commands_update","availableCommands":[
                {"name":"review","description":"Review\nchanges","input":{"hint":"scope"}},{"name":""}]}), true)
            .is_none());
        s.digest(json!({"sessionUpdate":"plan","entries":[{"content":"Build","status":"in_progress","priority":"high"}]}), false);
        s.digest(json!({"sessionUpdate":"usage_update","used":5,"size":10,"cost":{"amount":0.5,"currency":"USD"}}), false);
        let status = s.status();
        assert_eq!(
            status["commands"],
            json!([{"name":"review","description":"Review changes","hint":"scope"}])
        );
        assert_eq!(status["plan"][0]["status"], "in_progress");
        assert_eq!(status["usage"]["cost"]["amount"], 0.5);
        let hook = json!({"sessionUpdate":"tool_call_update","toolCallId":"hook","title":"Ran hook","status":"completed"});
        assert!(s.digest(hook.clone(), false).is_none());
        s.prompted();
        assert!(s.digest(hook, false).is_none(), "ends after the message");
        let event = s
            .digest(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Run","kind":"execute","status":"completed",
                "rawInput":{"command":"ls"},"content":[{"type":"content","content":{"type":"text","text":"long output"}}]}), false)
            .unwrap();
        assert!(!event.to_string().contains("long output"));
        assert_eq!(event["update"]["toolKind"], "execute");
        assert_eq!(
            s.reported.details["a"].detail.output.as_deref(),
            Some("long output")
        );
        s.digest(
            json!({"sessionUpdate":"tool_call","toolCallId":"old","rawInput":{"command":"x"}}),
            true,
        );
        assert!(!s.reported.details.contains_key("old"));
    }
}
