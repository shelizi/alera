//! Narrow native settings sync. The Runtime owns the full local snapshot;
//! GPUI receives only typed portable preferences, never the catalog or secrets.
use super::{
    private_preferences::{self as prefs, desktop_differences, merge_desktop},
    AleraAccountService,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn review_stamp(
    origin: &str,
    account: &str,
    head: &Value,
    source: &Value,
    snapshot: &Value,
) -> Result<String> {
    let context = json!({"origin":origin,"accountId":account,"headRevision":head["revision"],"head":revision_document(head)?,"sourceRevision":source["revision"],"source":revision_document(source)?,"fingerprint":snapshot["fingerprint"]});
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&context)?)))
}

fn revision(value: &Value) -> Result<Option<u64>> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(
        value
            .as_u64()
            .filter(|n| *n > 0)
            .context("Invalid configuration revision")?,
    ))
}

fn revision_document(value: &Value) -> Result<Value> {
    if value.is_null() {
        return Ok(prefs::empty());
    }
    revision(&value["revision"])?.context("Missing configuration revision")?;
    let document = value["document"].clone();
    prefs::require_preferences(&document)?;
    Ok(document)
}

impl AleraAccountService {
    async fn native_configuration_inputs(
        &self,
        account: &str,
        requested: Option<u64>,
    ) -> Result<(Value, Value, Value)> {
        let head = self
            .configuration_request(account, "head", json!({}))
            .await?
            .get("head")
            .cloned()
            .context("Invalid configuration head")?;
        revision_document(&head)?;
        let source = if let Some(selected) = requested {
            if revision(&head["revision"])? == Some(selected) {
                head.clone()
            } else {
                let value = self
                    .configuration_request(account, "revision", json!({"revision":selected}))
                    .await?;
                ensure!(
                    revision(&value["revision"])? == Some(selected),
                    "Unexpected configuration revision"
                );
                revision_document(&value)?;
                value
            }
        } else {
            head.clone()
        };
        let snapshot = self.store.configuration_snapshot(account).await?;
        Ok((head, source, snapshot))
    }

    pub(crate) async fn native_configuration_request(
        &self,
        account: &str,
        action: &str,
        payload: Value,
    ) -> Result<Value> {
        self.require_configuration_consent().await?;
        match action {
            "nativeReview" => {
                let (head, source, snapshot) = self
                    .native_configuration_inputs(account, revision(&payload["revision"])?)
                    .await?;
                let differences = desktop_differences(
                    &snapshot["document"],
                    &revision_document(&source)?,
                    &snapshot["base"]["document"],
                );
                Ok(json!({
                    "fingerprint":snapshot["fingerprint"],
                    "reviewStamp":review_stamp(self.base_url(),account,&head,&source,&snapshot)?,
                    "headRevision":head["revision"],"sourceRevision":source["revision"],
                    "differences":differences,"pending":!snapshot["pending"].is_null(),
                }))
            }
            "nativeHistory" => {
                let reply = self
                    .configuration_request(account, "history", json!({}))
                    .await?;
                let revisions = reply["revisions"]
                    .as_array()
                    .context("Invalid configuration history")?;
                let values: Vec<u64> = revisions
                    .iter()
                    .take(100)
                    .map(|row| {
                        revision(&row["revision"])
                            .and_then(|n| n.context("Invalid configuration revision"))
                    })
                    .collect::<Result<_>>()?;
                Ok(json!({"revisions":values}))
            }
            "nativeApply" => {
                #[derive(serde::Deserialize)]
                #[serde(rename_all = "camelCase", deny_unknown_fields)]
                struct Apply {
                    fingerprint: String,
                    review_stamp: String,
                    head_revision: Option<u64>,
                    source_revision: Option<u64>,
                    choices: serde_json::Map<String, Value>,
                    upload: bool,
                }
                let input: Apply =
                    serde_json::from_value(payload).context("Invalid preference review")?;
                ensure!(
                    input.fingerprint.len() == 64
                        && input.review_stamp.len() == 64
                        && input.choices.len() <= 64,
                    "Invalid preference review"
                );
                let (head, source, snapshot) = self
                    .native_configuration_inputs(account, input.source_revision)
                    .await?;
                ensure!(
                    revision(&head["revision"])? == input.head_revision
                        && revision(&source["revision"])? == input.source_revision,
                    "Shared configuration changed. Review again."
                );
                ensure!(
                    snapshot["fingerprint"].as_str() == Some(input.fingerprint.as_str()),
                    "Local configuration changed. Review again."
                );
                ensure!(
                    input.review_stamp
                        == review_stamp(self.base_url(), account, &head, &source, &snapshot)?,
                    "The reviewed server or configuration content changed. Review again."
                );
                let head_document = revision_document(&head)?;
                let source_document = revision_document(&source)?;
                let (local, document) = merge_desktop(
                    &snapshot["document"],
                    &head_document,
                    &source_document,
                    &input.choices,
                )?;
                let pending = if input.upload {
                    json!({
                        "operationId":uuid::Uuid::new_v4().to_string(),
                        "expectedRevision":input.head_revision,
                        "document":document,
                        "deviceName":"GPUI desktop",
                        "summary":format!("{} desktop preference differences",input.choices.len()),
                        "_privateOrigin":self.base_url(),
                    })
                } else {
                    Value::Null
                };
                // Account ownership and the full local fingerprint are rechecked
                // in the same transaction as the existing portable apply.
                self.require_configuration_consent().await?;
                self.store
                    .configuration_apply(account, &input.fingerprint, &local, &head, &pending)
                    .await?;
                if !pending.is_null() {
                    if self.native_publish_pending(account, pending).await.is_err() {
                        return Ok(json!({"localApplied":true,"pending":true}));
                    }
                }
                Ok(json!({"localApplied":true,"pending":false}))
            }
            "nativeRetry" => {
                let snapshot = self.store.configuration_snapshot(account).await?;
                let pending = snapshot["pending"].clone();
                ensure!(!pending.is_null(), "No pending configuration upload");
                self.native_publish_pending(account, pending).await?;
                Ok(json!({"pending":false}))
            }
            _ => anyhow::bail!("Unsupported native configuration operation"),
        }
    }

    async fn native_publish_pending(&self, account: &str, mut operation: Value) -> Result<()> {
        ensure!(
            operation["_privateOrigin"].as_str() == Some(self.base_url()),
            "Pending upload belongs to another server or an older format. Review again."
        );
        let id = operation["operationId"]
            .as_str()
            .context("Invalid pending operation")?
            .to_owned();
        prefs::require_preferences(&operation["document"])?;
        operation
            .as_object_mut()
            .context("Invalid pending operation")?
            .remove("_privateOrigin");
        let published = self
            .configuration_request(account, "publish", operation)
            .await?;
        revision_document(&published)?;
        self.store
            .configuration_published(account, &id, &published)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_preference_review_stamp_fences_origin_account_and_same_revision_content() {
        let snapshot = json!({"fingerprint":"a".repeat(64)});
        let head = json!({"revision":1,"document":{"schemaVersion":1,"shared":{},"desktop":{"settings":{"terminal":{"fontSize":16}}},"mobile":{}}});
        let stamp = review_stamp(
            "https://a.example.test",
            "account-a",
            &head,
            &head,
            &snapshot,
        )
        .unwrap();
        assert_eq!(stamp.len(), 64);
        assert_eq!(
            stamp,
            review_stamp(
                "https://a.example.test",
                "account-a",
                &head,
                &head,
                &snapshot
            )
            .unwrap()
        );
        assert_ne!(
            stamp,
            review_stamp(
                "https://b.example.test",
                "account-a",
                &head,
                &head,
                &snapshot
            )
            .unwrap()
        );
        assert_ne!(
            stamp,
            review_stamp(
                "https://a.example.test",
                "account-b",
                &head,
                &head,
                &snapshot
            )
            .unwrap()
        );
        let mut other = head.clone();
        other["document"]["desktop"]["settings"]["terminal"]["fontSize"] = json!(17);
        assert_ne!(
            stamp,
            review_stamp(
                "https://a.example.test",
                "account-a",
                &other,
                &other,
                &snapshot
            )
            .unwrap()
        );
    }
}
