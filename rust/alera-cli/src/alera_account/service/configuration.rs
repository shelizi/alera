use super::AleraAccountService;
#[path = "native_configuration.rs"]
mod native_configuration;
#[path = "private_preferences.rs"]
mod private_preferences;
use crate::terminal_host::alera_account::cloud_base_url::{
    private_cloud_allowed, PRIVATE_CLOUD_CONSENT_KEY,
};
use anyhow::{Context as _, Result};

impl AleraAccountService {
    pub(crate) async fn configuration_request(
        &self,
        account_id: &str,
        action: &str,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value> {
        if action == "publish" {
            private_preferences::require_preferences(&payload["document"])?;
        }
        self.configuration_request_at("/v1/configuration", account_id, action, payload)
            .await
    }

    /// The caller checks what it publishes. `root` names one of the documents.
    pub(super) async fn configuration_request_at(
        &self,
        root: &str,
        account_id: &str,
        action: &str,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value> {
        self.require_configuration_consent().await?;
        let account = self
            .local_account()
            .await?
            .context("Sign in to Alera first.")?;
        anyhow::ensure!(
            account.account_id == account_id,
            "The selected Alera account changed."
        );
        let token = self.access_token().await?;
        anyhow::ensure!(
            self.local_account()
                .await?
                .is_some_and(|a| a.account_id == account_id),
            "The selected Alera account changed."
        );
        let (method, path, body) = match action {
            "head" => (reqwest::Method::GET, root.to_string(), None),
            "history" => (reqwest::Method::GET, format!("{root}/history"), None),
            "revision" => (
                reqwest::Method::GET,
                format!(
                    "{root}/revisions/{}",
                    payload["revision"].as_u64().context("Invalid revision.")?
                ),
                None,
            ),
            "publish" => (reqwest::Method::POST, root.to_string(), Some(payload)),
            _ => anyhow::bail!("Unsupported configuration operation."),
        };
        self.require_configuration_consent().await?;
        self.cloud.json(method, &path, Some(&token), body).await
    }
    pub(super) async fn require_configuration_consent(&self) -> Result<()> {
        let consent = self.store.get_metadata(PRIVATE_CLOUD_CONSENT_KEY).await?;
        anyhow::ensure!(private_cloud_allowed(self.base_url(),consent.as_deref()),"Private cloud configuration sync requires an enabled, explicitly selected private server");
        Ok(())
    }
}
