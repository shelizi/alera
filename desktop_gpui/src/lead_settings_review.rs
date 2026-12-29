//! What the Host compared, what the user chose, and the words for both. The
//! Host decides what may be applied; this only keeps the page honest.
use crate::native_i18n::{tr, UiLocale};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Local,
    Shared,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Local => "local",
            Side::Shared => "shared",
        }
    }
    fn read(value: &Value) -> Option<Self> {
        match value.as_str() {
            Some("local") => Some(Side::Local),
            Some("shared") => Some(Side::Shared),
            _ => None,
        }
    }
}

#[derive(Clone, Default)]
pub struct LeadSettingsReviewState {
    review: Option<Value>,
    choices: BTreeMap<String, Side>,
    confirmed: BTreeSet<String>,
    share: bool,
    /// The version and the computer it came from.
    pub history: Vec<(u64, String)>,
    /// English, as the catalog and the Host write it.
    pub message: String,
}

impl LeadSettingsReviewState {
    pub fn review(&self) -> Option<&Value> {
        self.review.as_ref()
    }

    pub fn items(&self) -> &[Value] {
        let items = self.review.as_ref().and_then(|v| v["items"].as_array());
        items.map_or(&[], Vec::as_slice)
    }

    fn purpose(&self) -> Option<&Value> {
        self.review
            .as_ref()
            .map(|review| &review["purpose"])
            .filter(|purpose| purpose.is_object())
    }

    pub fn text(&self) -> Option<&str> {
        self.purpose()?["text"].as_str()
    }

    pub fn pending(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|review| review["pending"] == true)
    }

    /// The older version that is looked at, if it is one.
    pub fn older_revision(&self) -> Option<u64> {
        let review = self.review.as_ref()?;
        let revision = review["revision"].as_u64()?;
        (review["headRevision"].as_u64() != Some(revision)).then_some(revision)
    }

    /// Takes the answer to one request, which may be a problem.
    pub fn take(&mut self, verb: &str, answer: &Value) {
        if answer["hostTooOld"] == true {
            *self = Self::default();
            self.message = "Update the Runtime Host to synchronize the lead settings. Everything else is still synchronized.".into();
            return;
        }
        if let Some(error) = answer["error"].as_str() {
            self.message = error.to_owned();
            return;
        }
        let reply = &answer["reply"];
        match verb {
            "bots-review" => {
                self.choices.clear();
                self.confirmed.clear();
                self.message.clear();
                if reply["supported"] != true {
                    self.review = None;
                    self.message = "Your server is too old for the lead settings. Update it to synchronize them. Everything else is still synchronized.".into();
                    return;
                }
                self.review = Some(reply.clone());
                let suggested = self.items().iter().filter_map(|item| {
                    let id = item["id"].as_str()?.to_owned();
                    Some((id, Side::read(&item["suggested"])?))
                });
                self.choices = suggested.collect();
                self.share = reply["purpose"]["share"] == true;
            }
            "bots-history" => {
                let rows = reply["revisions"].as_array().into_iter().flatten();
                self.history = rows
                    .filter_map(|row| {
                        let device = row["deviceName"].as_str()?.to_owned();
                        Some((row["revision"].as_u64()?, device))
                    })
                    .take(100)
                    .collect();
                self.message = if self.history.is_empty() {
                    "Nothing is on the server yet.".into()
                } else {
                    "Choose a revision to review before restoring.".into()
                };
            }
            _ => {
                self.history.clear();
                self.message = if verb == "bots-retry" || reply["uploaded"] == true {
                    "Saved on this computer and on your server."
                } else if reply["pending"] == true {
                    "Saved on this computer. The upload did not finish, so retry it."
                } else if reply["outdated"] == true {
                    "Saved on this computer, but another computer uploaded first. Review the changes again."
                } else {
                    "Saved on this computer."
                }
                .into();
            }
        }
    }

    /// Checking the text again leaves everything else as the user chose it.
    pub fn keep_choices(&mut self, before: &Self) {
        let known: BTreeSet<&str> = self
            .items()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        let mut kept: BTreeMap<String, Side> = before
            .choices
            .iter()
            .filter(|(id, _)| known.contains(id.as_str()))
            .map(|(id, side)| (id.clone(), *side))
            .collect();
        if known.contains("purpose") {
            kept.insert("purpose".into(), Side::Local);
        }
        self.choices.extend(kept);
        self.confirmed = before.confirmed.clone();
        self.history = before.history.clone();
    }

    pub fn choice(&self, id: &str) -> Option<Side> {
        self.choices.get(id).copied()
    }

    /// Another choice needs another confirmation.
    pub fn choose(&mut self, id: &str, side: Side) {
        self.choices.insert(id.to_owned(), side);
        self.confirmed.remove(id);
    }

    pub fn needs_confirmation(&self, item: &Value) -> bool {
        item["confirm"] == true
            && item["id"].as_str().and_then(|id| self.choice(id)) == Some(Side::Shared)
    }

    pub fn confirmed(&self, id: &str) -> bool {
        self.confirmed.contains(id)
    }

    pub fn confirm(&mut self, id: &str, on: bool) {
        if on {
            self.confirmed.insert(id.to_owned());
        } else {
            self.confirmed.remove(id);
        }
    }

    pub fn shares_text(&self) -> bool {
        self.share
    }

    pub fn share_text(&mut self, on: bool) {
        self.share = on;
    }

    /// Only a text of this computer can be uploaded.
    pub fn shows_text(&self) -> bool {
        self.text().is_some() && self.choice("purpose") == Some(Side::Local)
    }

    pub fn was_checked(&self, text: &str) -> bool {
        self.text().is_some_and(|known| known.trim() == text.trim())
    }

    /// The Agent did not get such a text so far.
    pub fn was_only_a_note(&self) -> bool {
        self.purpose()
            .is_some_and(|purpose| purpose["shared"] != true)
    }

    pub fn ready(&self) -> bool {
        self.review.is_some()
            && self.items().iter().all(|item| {
                let id = item["id"].as_str().unwrap_or_default();
                self.choice(id).is_some() && (!self.needs_confirmation(item) || self.confirmed(id))
            })
    }

    pub fn request(&self, text: Option<&str>, upload: bool) -> Value {
        let review = self.review.as_ref().unwrap_or(&Value::Null);
        let choices: Map<String, Value> = self
            .choices
            .iter()
            .map(|(id, side)| (id.clone(), json!(side.name())))
            .collect();
        let mut request = json!({
            "reviewStamp":review["reviewStamp"], "revision":review["revision"],
            "choices":choices, "sharePurpose":self.share,
            "confirmed":self.confirmed, "upload":upload,
        });
        if let Some(text) = text {
            request["purposeDraft"] = json!(text);
        }
        request
    }

    pub fn version(&self, locale: UiLocale) -> String {
        let review = self.review.as_ref().unwrap_or(&Value::Null);
        let Some(revision) = review["revision"].as_u64() else {
            return tr(locale, "Nothing is on the server yet.");
        };
        let text = tr(locale, "Version {revision} from {device}")
            .replace("{revision}", &revision.to_string())
            .replace("{device}", review["deviceName"].as_str().unwrap_or_default());
        if self.older_revision().is_none() {
            return text;
        }
        format!("{text} · {}", tr(locale, "This is an older version."))
    }

    pub fn findings(&self, locale: UiLocale) -> Vec<String> {
        let found = self
            .purpose()
            .and_then(|purpose| purpose["findings"].as_array());
        let found = found.into_iter().flatten();
        found
            .map(|finding| {
                let text = match finding["kind"].as_str() {
                    Some("urlPassword") => {
                        tr(locale, "Line {line} has an address with a password: {text}")
                    }
                    Some("path") => {
                        tr(locale, "Line {line} names a folder of this computer: {text}")
                    }
                    _ => tr(locale, "Line {line} may hold a key or a password: {text}"),
                };
                text.replace("{line}", &finding["line"].as_u64().unwrap_or(1).to_string())
                    .replace("{text}", finding["excerpt"].as_str().unwrap_or_default())
            })
            .collect()
    }
}

pub fn label(locale: UiLocale, id: &str) -> String {
    match id {
        "name" => tr(locale, "Lead Name"),
        "purpose" => tr(locale, "Lead Instructions"),
        "avatar" => tr(locale, "Picture"),
        "pinned" => tr(locale, "Pinned"),
        "agent" => tr(locale, "Agent, Model And Effort"),
        "asksFirst" => tr(locale, "Ask Before Starting Workers"),
        "undo" => tr(locale, "Undo Send"),
        "liveReplies" => tr(locale, "Live Replies"),
        "wakesADay" => tr(locale, "Automatic Turns A Day"),
        "automaticChecks" => tr(locale, "Automatic Checks"),
        _ => id.to_owned(),
    }
}

/// Product names are the same in every language.
fn provider(id: &str) -> &str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "Antigravity",
        "devin" => "Devin",
        "grok" => "Grok",
        "pi" => "Pi Agent",
        "vibe" => "Mistral Vibe",
        _ => id,
    }
}

fn on_or_off(locale: UiLocale, on: bool) -> String {
    if on {
        tr(locale, "On")
    } else {
        tr(locale, "Off")
    }
}

pub fn agent_text(locale: UiLocale, agent: &Value) -> String {
    let Some(id) = agent["provider"].as_str() else {
        return tr(locale, "None");
    };
    let model = agent["model"].as_str().map(str::to_owned);
    let mut parts = vec![
        provider(id).to_owned(),
        model.unwrap_or_else(|| tr(locale, "Default Model")),
    ];
    parts.extend(agent["effort"].as_str().map(str::to_owned));
    parts.join(" · ")
}

/// Long instructions are never cut.
pub fn value_text(locale: UiLocale, item: &Value, side: Side) -> String {
    let (agent, value) = match side {
        Side::Local => (&item["localAgent"], &item["local"]),
        Side::Shared => (&item["sharedAgent"], &item["shared"]),
    };
    if item["id"] == "agent" {
        return agent_text(locale, agent);
    }
    match value {
        Value::Null => tr(locale, "Automatic"),
        Value::Bool(on) => on_or_off(locale, *on),
        Value::String(text) if text.is_empty() => tr(locale, "Default Instructions"),
        Value::String(text) => text.clone(),
        Value::Object(checks) => checks_text(locale, checks),
        value => value.to_string(),
    }
}

fn checks_text(locale: UiLocale, checks: &Map<String, Value>) -> String {
    let number = |key: &str| checks.get(key).and_then(Value::as_u64).unwrap_or(0).to_string();
    let on = checks.get("enabled") == Some(&json!(true));
    let mut lines = vec![
        format!(
            "{}: {}",
            tr(locale, "Keep The Cache Alive"),
            on_or_off(locale, on)
        ),
        tr(locale, "Stop after {hours} hours without you").replace("{hours}", &number("idleHours")),
        tr(locale, "Check silent Agents after {minutes} minutes")
            .replace("{minutes}", &number("silentMinutes")),
    ];
    let agents = checks.get("agents").and_then(Value::as_object);
    for (id, rule) in agents.into_iter().flatten() {
        let mut parts = vec![provider(id).to_owned()];
        parts.extend(rule["enabled"].as_bool().map(|on| on_or_off(locale, on)));
        parts.extend(rule["minutes"].as_u64().map(|minutes| {
            tr(locale, "{minutes} minutes").replace("{minutes}", &minutes.to_string())
        }));
        lines.push(parts.join(" · "));
    }
    lines.join("\n")
}

/// What the user has to know before choosing.
pub fn note(locale: UiLocale, item: &Value, in_use: &str) -> Option<String> {
    match item["id"].as_str()? {
        "wakesADay" | "automaticChecks" => Some(tr(
            locale,
            "Each computer counts on its own, so two computers use twice as much.",
        )),
        "agent" => {
            let shared = &item["sharedAgent"];
            let text = match shared["readiness"].as_str() {
                Some("agentMissing") => tr(
                    locale,
                    "{agent} is not installed on this computer. The choice is kept, and the lead goes on with {current}.",
                ),
                Some("modelMissing") => tr(
                    locale,
                    "{agent} does not offer {model} on this computer and uses its default model.",
                ),
                _ => tr(
                    locale,
                    "Used for the next new conversation. Now in use: {current}. Change it beside Send.",
                ),
            };
            Some(
                text.replace("{agent}", provider(shared["provider"].as_str().unwrap_or_default()))
                    .replace("{model}", shared["model"].as_str().unwrap_or_default())
                    .replace("{current}", in_use),
            )
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "lead_settings_review_tests.rs"]
mod tests;
