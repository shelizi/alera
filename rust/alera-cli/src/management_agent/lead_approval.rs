//! The approval the lead waits for, so it can be given in the group chat. It
//! is the same request its own chat shows and is answered the same way, by a
//! person only.
use super::{json, state, ManagementAgent, Phase, State};
use serde_json::Value;

const MAX_TITLE: usize = 300;

impl State {
    /// Also a request whose details are incomplete, so that it can be rejected
    /// from here. The review says which answers can be given.
    fn approval(&self) -> Option<Value> {
        let turn = self
            .turn
            .as_deref()
            .filter(|_| self.phase == Phase::Running)?;
        let waiting = self.pending.iter().find(|pending| !pending.claimed)?;
        let call = waiting.review["toolCall"].as_object();
        let text = |key: &str| call.and_then(|call| call.get(key)?.as_str());
        let title = text("title")
            .or_else(|| text("kind"))
            .unwrap_or("Agent permission request");
        // What the title says already, and what only programs need. A title
        // that is cut below is shown whole with the rest.
        let cut = title.chars().count() > MAX_TITLE;
        let detail: serde_json::Map<_, _> = call
            .into_iter()
            .flatten()
            .filter(|(key, _)| !matches!(key.as_str(), "toolCallId" | "status"))
            .filter(|(key, _)| cut || key.as_str() != "title")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        Some(
            json!({"id":waiting.key,"title":title.chars().take(MAX_TITLE).collect::<String>(),
            "detail":serde_json::to_string_pretty(&detail).ok()?,"since":waiting.since,
            "managementSessionId":self.management_session_id,"generation":self.generation,
            "turnId":turn,"permission":{"key":waiting.key,"params":waiting.params,
                "review":waiting.review,"submitted":false}}),
        )
    }
}

impl ManagementAgent {
    pub(crate) fn approval(&self, id: &str) -> Option<Value> {
        state(&self.named.get(id)?.shared).approval()
    }

    #[cfg(test)]
    pub(crate) fn test_ask_permission(&self, generation: &str, options: Value) {
        let run = self.exact(generation).unwrap();
        let mut s = state(&run.shared);
        s.phase = Phase::Running;
        let call = json!({"sessionUpdate":"tool_call","toolCallId":"call","title":"Run tests",
            "kind":"execute","rawInput":{"command":"cargo test"},"status":"pending"});
        s.observe_tool_review(&call);
        let params = json!({"toolCall":{"toolCallId":"call"},"options":options});
        let review = s.tool_reviews.review(&params);
        s.pending.push(super::Permission {
            key: "key".into(),
            id: json!(1),
            params,
            review,
            claimed: false,
            since: chrono::Utc::now(),
        });
    }
}
