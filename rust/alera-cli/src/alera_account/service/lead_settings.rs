//! Manual synchronization of the lead and group chat settings. The comparison
//! runs here for every app. An app gets only what it has to show.
use super::{AleraAccountService, CloudRequestError};
use crate::lead_settings_sync::{
    document::{self, AGENT, PURPOSE},
    merge::{self, Decision, Readiness, Side},
    text_check,
};
use alera_core::runtime::{LeadAgent, LeadAgentPreference, LeadSettings};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const PATH: &str = "/v1/configuration/bots";

/// What only the Host knows about the Agents of this computer.
#[derive(Clone, Debug, Default)]
pub(crate) struct LeadAgents {
    /// What the conversation of the lead uses, or None without one.
    pub in_use: Option<LeadAgent>,
    pub installed: Vec<String>,
    /// What each Agent offers. It is missing when the Agent never ran here.
    pub models: BTreeMap<String, BTreeMap<String, String>>,
}

impl LeadAgents {
    pub(crate) fn readiness(&self, agent: &LeadAgent) -> Readiness {
        if !self.installed.contains(&agent.provider) {
            return Readiness::AgentMissing;
        }
        let known = self.models.get(&agent.provider);
        match (known, &agent.model) {
            (Some(known), Some(model)) if !known.contains_key(model) => Readiness::ModelMissing,
            _ => Readiness::Ready,
        }
    }

    fn wanted(&self, settings: &LeadSettings) -> Option<LeadAgent> {
        let known = settings.preference.as_ref();
        let ready = |agent: &LeadAgent| self.readiness(agent);
        let wanted = merge::wanted_agent(known, self.in_use.as_ref(), ready);
        // Without a conversation there is only the Agent it would start with.
        wanted.or_else(|| {
            let provider = settings.lead.as_ref()?.provider.clone()?;
            Some(LeadAgent {
                provider,
                model: None,
                effort: None,
            })
        })
    }

    /// For the user. The model keeps its ID when this computer has no name.
    fn show(&self, agent: &Value) -> Value {
        let Ok(agent) = LeadAgent::deserialize(agent) else {
            return Value::Null;
        };
        let models = self.models.get(&agent.provider);
        let model = agent.model.as_ref();
        let name = model.map(|model| models.and_then(|known| known.get(model)).unwrap_or(model));
        json!({"provider":agent.provider,"model":name,
            "effort":agent.effort,"readiness":self.readiness(&agent)})
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Review {
    revision: Option<u64>,
    /// The purpose as the user edits it in the review. It is not saved yet.
    purpose_draft: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Apply {
    review_stamp: String,
    revision: Option<u64>,
    purpose_draft: Option<String>,
    choices: BTreeMap<String, Side>,
    #[serde(default)]
    share_purpose: bool,
    #[serde(default)]
    confirmed: std::collections::BTreeSet<String>,
    upload: bool,
}

struct Inputs {
    settings: LeadSettings,
    local: Value,
    head: Value,
    /// The version under review, which is the head unless the user goes back.
    shared: Value,
    stamp: String,
}

fn number(revision: &Value) -> Result<Option<u64>> {
    if revision.is_null() {
        return Ok(None);
    }
    let number = revision["revision"].as_u64().filter(|number| *number > 0);
    number
        .map(Some)
        .context("The server sent an invalid version.")
}

/// Null when nothing was shared yet.
fn checked_document(revision: &Value) -> Result<Value> {
    if number(revision)?.is_none() {
        return Ok(Value::Null);
    }
    let shared = revision["document"].clone();
    document::check(&shared)?;
    Ok(shared)
}

fn code(error: &anyhow::Error) -> Option<&CloudRequestError> {
    error.downcast_ref()
}

impl AleraAccountService {
    async fn bots_request(&self, account: &str, action: &str, payload: Value) -> Result<Value> {
        self.configuration_request_at(PATH, account, action, payload)
            .await
    }

    async fn lead_inputs(
        &self,
        account: &str,
        agents: &LeadAgents,
        revision: Option<u64>,
        purpose_draft: Option<&String>,
    ) -> Result<Inputs> {
        let reply = self.bots_request(account, "head", json!({})).await?;
        let head = reply.get("head").cloned();
        let head = head.context("The server sent an invalid version.")?;
        checked_document(&head)?;
        let shared = match revision {
            Some(revision) if number(&head)? != Some(revision) => {
                let old = json!({"revision":revision});
                let old = self.bots_request(account, "revision", old).await?;
                ensure!(
                    number(&old)? == Some(revision),
                    "The server sent another version."
                );
                checked_document(&old)?;
                old
            }
            _ => head.clone(),
        };
        let settings = self.store.lead_settings(account).await?;
        let wanted = agents.wanted(&settings);
        let mut local = document::of_this_computer(&settings, wanted.as_ref());
        if let (Some(draft), true) = (purpose_draft, local["lead"].is_object()) {
            ensure!(
                draft.encode_utf16().count() <= 500,
                "The instructions are too long."
            );
            local["lead"][PURPOSE] = json!(draft.trim());
        }
        let stamp = json!([
            self.base_url(),
            account,
            head,
            shared,
            local,
            settings.fingerprint
        ]);
        let stamp = hex::encode(Sha256::digest(serde_json::to_vec(&stamp)?));
        Ok(Inputs {
            settings,
            local,
            head,
            shared,
            stamp,
        })
    }

    pub(crate) async fn review_lead_settings(
        &self,
        account: &str,
        payload: Value,
        agents: &LeadAgents,
    ) -> Result<Value> {
        let request: Review = serde_json::from_value(payload).context("Invalid review.")?;
        let inputs = self
            .lead_inputs(
                account,
                agents,
                request.revision,
                request.purpose_draft.as_ref(),
            )
            .await;
        let inputs = match inputs {
            Err(error) if is_too_old(&error) => {
                return Ok(json!({"supported":false}));
            }
            inputs => inputs?,
        };
        let Inputs {
            settings,
            local,
            head,
            shared,
            stamp,
        } = &inputs;
        let base = &settings.base["document"];
        let items = merge::differences(local, &checked_document(shared)?, base);
        let mut items = json!(items);
        for item in items.as_array_mut().into_iter().flatten() {
            if item["id"] == AGENT {
                item["localAgent"] = agents.show(&item["local"]);
                item["sharedAgent"] = agents.show(&item["shared"]);
            }
        }
        let purpose = settings.lead.as_ref().map(|lead| {
            let text = local["lead"][PURPOSE].as_str().unwrap_or_default();
            let findings = text_check::check(text);
            json!({"text":text,"shared":lead.shares_purpose,
                "share":lead.shares_purpose && findings.is_empty(),"findings":findings})
        });
        Ok(json!({
            "supported":true,
            "reviewStamp":stamp,
            "headRevision":number(head)?,
            "revision":number(shared)?,
            "deviceName":shared["deviceName"],
            "createdAt":shared["createdAt"],
            "firstSync":settings.base.is_null(),
            "pending":!settings.pending.is_null(),
            "hasLead":settings.lead.is_some(),
            "items":items,
            "purpose":purpose,
            "agent":{"wanted":agents.show(&local["lead"][AGENT]),
                "inUse":agents.show(&json!(agents.in_use))},
        }))
    }

    pub(crate) async fn lead_settings_history(&self, account: &str) -> Result<Value> {
        let reply = self.bots_request(account, "history", json!({})).await?;
        let known = reply["revisions"].as_array();
        let known = known.context("The server sent an invalid history.")?;
        // Only what the list shows. The text of a version is never a part.
        let known: Vec<Value> = known
            .iter()
            .take(100)
            .map(|row| {
                json!({"revision":row["revision"],"deviceName":row["deviceName"],
                    "createdAt":row["createdAt"]})
            })
            .collect();
        Ok(json!({"revisions":known}))
    }

    /// Saves the choices on this computer first and uploads them afterwards.
    pub(crate) async fn apply_lead_settings(
        &self,
        account: &str,
        payload: Value,
        agents: &LeadAgents,
    ) -> Result<Value> {
        let request: Apply = serde_json::from_value(payload).context("Invalid review.")?;
        let draft = request.purpose_draft.as_ref();
        let inputs = self
            .lead_inputs(account, agents, request.revision, draft)
            .await?;
        ensure!(
            inputs.stamp == request.review_stamp,
            "The settings changed in the meantime. Review them again."
        );
        let settings = inputs.settings;
        let head = checked_document(&inputs.head)?;
        let decision = Decision {
            choices: request.choices,
            share_purpose: request.share_purpose,
            confirmed: request.confirmed,
        };
        let shared = checked_document(&inputs.shared)?;
        let base = &settings.base["document"];
        let outcome = merge::decide(&inputs.local, &head, &shared, base, &decision)?;
        let mut change = outcome.change;
        let keeps_own = decision.choices.get(PURPOSE) != Some(&Side::Shared);
        let agreed = request.upload
            && request.share_purpose
            && decision.choices.get(PURPOSE) == Some(&Side::Local);
        if let Some(lead) = settings.lead.as_ref().filter(|_| keeps_own) {
            let own = inputs.local["lead"][PURPOSE].as_str().unwrap_or_default();
            let newly_shared = agreed && !lead.shares_purpose;
            if own != lead.purpose.trim() || newly_shared {
                change.purpose = Some(own.to_owned());
            }
        }
        if let (Some(wanted), Some(lead)) = (outcome.agent, &settings.lead) {
            change.agent = Some(LeadAgentPreference {
                bot_id: lead.bot_id.clone(),
                wanted,
                seen: agents.in_use.clone(),
            });
        }
        let document = outcome.document;
        document::check(&document)?;
        change.base = inputs.head.clone();
        let upload = request.upload && document != head;
        if upload {
            change.pending = json!({
                "operationId":uuid::Uuid::new_v4().to_string(),
                "expectedRevision":number(&inputs.head)?,
                "document":document,
                "deviceName":crate::mobile_access::host_name(),
                // Shown in the history, so nothing of the content is in it.
                "summary":format!("{} settings", decision.choices.len()),
                "_privateOrigin":self.base_url(),
            });
        }
        self.require_configuration_consent().await?;
        let pending = change.pending.clone();
        let bot_changed = self
            .store
            .apply_lead_settings(account, &settings.fingerprint, change)
            .await?;
        let mut done = json!({"applied":true,"uploaded":false,"pending":false,
            "botChanged":bot_changed});
        if upload {
            // The computer has its settings either way, so this is no error.
            match self.publish_lead_settings(account, pending).await {
                Ok(()) => done["uploaded"] = json!(true),
                Err(error) => {
                    tracing::warn!("the lead settings were not uploaded: {error}");
                    done["pending"] = json!(!is_outdated(&error));
                    done["outdated"] = json!(is_outdated(&error));
                }
            }
        }
        Ok(done)
    }

    pub(crate) async fn retry_lead_settings(&self, account: &str) -> Result<Value> {
        let pending = self.store.lead_settings(account).await?.pending;
        ensure!(!pending.is_null(), "No upload is waiting.");
        self.publish_lead_settings(account, pending).await?;
        Ok(json!({"uploaded":true}))
    }

    async fn publish_lead_settings(&self, account: &str, mut operation: Value) -> Result<()> {
        ensure!(
            operation["_privateOrigin"].as_str() == Some(self.base_url()),
            "The waiting upload belongs to another server. Review it again."
        );
        let id = operation["operationId"].as_str().map(str::to_owned);
        let id = id.context("The waiting upload is invalid.")?;
        document::check(&operation["document"])?;
        if let Some(fields) = operation.as_object_mut() {
            fields.remove("_privateOrigin");
        }
        let published = self.bots_request(account, "publish", operation).await;
        let outdated = matches!(&published, Err(error) if is_outdated(error));
        if outdated {
            self.store.drop_lead_settings_upload(account, &id).await?;
        }
        let published = published?;
        checked_document(&published)?;
        self.store
            .lead_settings_published(account, &id, &published)
            .await
    }

    /// Only whether there is something new. Nothing changes by it.
    pub(crate) async fn lead_settings_news(&self) -> Result<Value> {
        let account = self.local_account().await?;
        let Some(account) = account.map(|account| account.account_id) else {
            return Ok(Value::Null);
        };
        let reply = self.bots_request(&account, "head", json!({})).await?;
        let head = &reply["head"];
        let settings = self.store.lead_settings(&account).await?;
        let known = number(&settings.base).unwrap_or_default();
        if number(head)?.is_none() || number(head)? == known {
            return Ok(Value::Null);
        }
        Ok(
            json!({"revision":head["revision"],"deviceName":head["deviceName"],
            "createdAt":head["createdAt"]}),
        )
    }
}

fn is_too_old(error: &anyhow::Error) -> bool {
    code(error).is_some_and(CloudRequestError::is_unknown_endpoint)
}

fn is_outdated(error: &anyhow::Error) -> bool {
    code(error).is_some_and(CloudRequestError::is_revision_conflict)
}
