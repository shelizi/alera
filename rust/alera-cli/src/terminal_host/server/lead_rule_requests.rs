//! The lead's tools for the standing rules of the user.
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::diagnostics::redaction::redact;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{
    LeadRule, NewLeadRule, LEAD_RULES_FULL, LEAD_RULE_SOURCE_UNKNOWN, MAX_LEAD_RULES_CHARS,
};
use chrono::Utc;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;

/// A rule reaches every later conversation, so a secret must never become one.
pub(super) fn looks_secret(text: &str) -> bool {
    static SHAPES: OnceLock<Regex> = OnceLock::new();
    let shapes = SHAPES.get_or_init(|| {
        Regex::new(concat!(
            r"\b(sk-|ghp_|gho_|ghs_|github_pat_|glpat-|xox[abprs]-|AKIA|AIza|eyJ)[A-Za-z0-9_\-.]{10,}",
            r"|(?i)(password|passcode|token|secret|api[ _-]?key|密碼|密码|パスワード)\s*(is|是|:|：|=)\s*\S{4,}",
        ))
        .expect("secret shapes are valid")
    });
    // A long word that mixes cases and digits is hardly a word.
    let random = text
        .split(|c: char| !c.is_ascii_alphanumeric() && !"+/_-=".contains(c))
        .any(|word| {
            word.len() >= 32
                && word.bytes().any(|b| b.is_ascii_digit())
                && word.bytes().any(|b| b.is_ascii_uppercase())
                && word.bytes().any(|b| b.is_ascii_lowercase())
        });
    random || shapes.is_match(text) || redact(text) != text
}

fn shown(rule: &LeadRule) -> Value {
    json!({"id":rule.id,"topic":rule.topic,"rule":rule.text,"active":rule.active,
        "source":format!("alera-message:{}",rule.source_message_id),"createdAt":rule.created_at})
}

impl ServerActor {
    pub(super) async fn mcp_list_rules(
        &self,
        generation: &str,
        with_inactive: bool,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        let rules = self
            .runtime_store
            .lead_rules(&bot, with_inactive)
            .await
            .map_err(stored)?;
        Ok(json!({"kind":"rules","items":rules.iter().map(shown).collect::<Vec<_>>()}))
    }

    pub(super) async fn mcp_set_rule(
        &mut self,
        generation: &str,
        rule: NewLeadRule,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        if looks_secret(&rule.text) || looks_secret(&rule.topic) {
            return Err(HostError::state(
                "This looks like a password or token. A rule is repeated in every later conversation, so leave secrets out.",
            ));
        }
        let added = self
            .runtime_store
            .add_lead_rule(&bot, rule, Utc::now())
            .await;
        let (id, replaced) = added.map_err(|error| match error.to_string().as_str() {
            LEAD_RULES_FULL => HostError::state(format!(
                "The rules may take {MAX_LEAD_RULES_CHARS} characters together. Merge rules that belong together with replaces, or retire one, then try again."
            )),
            LEAD_RULE_SOURCE_UNKNOWN => HostError::state(
                "sourceMessageId must be a message of the user in the group chat. Find it with alera.search_room_messages.",
            ),
            _ => HostError::state(error.to_string()),
        })?;
        self.rules_changed(&bot).await;
        Ok(json!({"kind":"rule","id":id,"replaced":replaced}))
    }

    pub(super) async fn mcp_retire_rule(
        &mut self,
        generation: &str,
        rule: &str,
    ) -> HostResult<Value> {
        let bot = self.calling_bot(generation).await?;
        let done = self.runtime_store.retire_lead_rule(&bot, rule).await;
        if !done.map_err(stored)? {
            return Err(HostError::state("There is no active rule with this id."));
        }
        self.rules_changed(&bot).await;
        Ok(json!({"kind":"rule","id":rule,"retired":true}))
    }

    /// Writes them into the instruction files of the lead's chats.
    pub(super) async fn rules_changed(&mut self, bot: &str) {
        match self.bots().await {
            Ok(all) => {
                if let Some(bot) = all.bot(bot) {
                    self.instruct_chats(bot).await;
                }
            }
            Err(error) => tracing::warn!("the rules were not written down: {error}"),
        }
        self.notice_room(None);
    }
}

#[cfg(test)]
mod tests {
    use super::looks_secret;

    #[test]
    fn secrets_do_not_become_rules() {
        for text in [
            "Use sk-abcdefghijklmnop1234 for the API",
            "密碼是 hunter22",
            "password: hunter22",
            "Bearer abcdefghijklmnop",
        ] {
            assert!(looks_secret(text), "{text}");
        }
        for text in [
            "Never push without asking.",
            "回報時用繁體中文，不要寫太長。",
        ] {
            assert!(!looks_secret(text), "{text}");
        }
    }
}
