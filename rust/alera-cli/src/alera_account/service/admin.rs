//! Accounts of the private server, for a signed-in administrator. The server
//! decides who that is and checks the password again for every change.
use anyhow::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{AleraAccountService, CloudRequestError};

// Carries a password; deliberately no Debug.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AccountAdminChange {
    account_id: String,
    action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password: Option<String>,
}

impl AleraAccountService {
    /// `manages` is false when this account is no administrator, or the server
    /// is older than account management.
    pub(crate) async fn admin_accounts(&self) -> Result<Value> {
        let token = self.access_token().await?;
        let listed: Result<Value> = self
            .cloud
            .json(
                Method::GET,
                "/v1/account/admin/accounts",
                Some(&token),
                None,
            )
            .await;
        match listed {
            Ok(mut listed) => {
                listed["manages"] = json!(true);
                Ok(listed)
            }
            Err(error)
                if error
                    .downcast_ref::<CloudRequestError>()
                    .is_some_and(CloudRequestError::refuses_account_management) =>
            {
                Ok(json!({"manages":false,"accounts":[],"passwordRequired":false}))
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn change_admin_account(&self, change: AccountAdminChange) -> Result<Value> {
        let token = self.access_token().await?;
        let body = serde_json::to_value(change)?;
        self.cloud
            .empty(
                Method::POST,
                "/v1/account/admin/change",
                Some(&token),
                Some(body),
            )
            .await?;
        Ok(json!({}))
    }
}
