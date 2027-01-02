//! Account administrators of a private server. An administrator manages
//! accounts and never reads what an account holds: only names, dates, device
//! names and how many saved settings there are leave this module.
//!
//! Who may do what is read from the database inside the transaction that acts,
//! never from a token, so taking the right away takes effect at once.
use crate::{
    auth::AuthContext,
    error::ApiError,
    local_credentials::{self, CredentialRepository},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

mod store;

/// How long an interactive sign-in counts as proof for an account without a
/// password of this server.
const RECENT_SIGN_IN_SECONDS: i64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AdminAction {
    GrantAdmin,
    RevokeAdmin,
    Remove,
}

impl AdminAction {
    fn audit_name(self) -> &'static str {
        match self {
            Self::GrantAdmin => "grant_admin",
            Self::RevokeAdmin => "revoke_admin",
            Self::Remove => "remove_account",
        }
    }
}

// The password is an ephemeral request value; deliberately no Debug.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChangeAccountRequest {
    pub account_id: Uuid,
    pub action: AdminAction,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdminDevice {
    pub kind: String,
    pub name: String,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdminAccount {
    pub account_id: String,
    pub email: String,
    pub created_at: Option<DateTime<Utc>>,
    pub last_sign_in_at: Option<DateTime<Utc>>,
    pub admin: bool,
    /// The account of the caller, which it cannot remove.
    pub current: bool,
    pub devices: Vec<AdminDevice>,
    pub settings_revisions: i64,
    pub bots_revisions: i64,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdminAccountList {
    pub accounts: Vec<AdminAccount>,
    /// False for an account that signs in with a provider only.
    pub password_required: bool,
}

#[async_trait]
pub(crate) trait AccountAdminRepository: CredentialRepository {
    /// Refuses a caller that is not a live administrator.
    async fn admin_accounts(&self, auth: &AuthContext) -> Result<Vec<AdminAccount>, ApiError>;
    /// `actor` is `None` for the operator of the server, who needs no account.
    async fn change_account(
        &self,
        actor: Option<&AuthContext>,
        target: Uuid,
        action: AdminAction,
    ) -> Result<(), ApiError>;
    async fn is_live_admin(&self, account: Uuid) -> Result<bool, ApiError>;
    /// The sign-in name of the password of an account, when it has one.
    async fn password_login(&self, account: Uuid) -> Result<Option<String>, ApiError>;
    async fn admin_ids(&self) -> Result<Vec<String>, ApiError>;
}

fn admin_required() -> ApiError {
    ApiError::forbidden(
        "admin_required",
        "Only an administrator of this server can manage accounts.",
    )
}

/// What the transaction found out before it may write.
pub(crate) struct Situation {
    pub actor: Option<(Uuid, bool)>,
    pub target: Uuid,
    pub target_exists: bool,
    pub target_removed: bool,
    pub target_admin: bool,
    pub live_admins: i64,
}

/// The rules of a change, apart from the storage that applies it. `Ok(false)`
/// means that there is nothing left to do.
pub(crate) fn check(situation: &Situation, action: AdminAction) -> Result<bool, ApiError> {
    if let Some((actor, admin)) = situation.actor {
        if !admin {
            return Err(admin_required());
        }
        if actor == situation.target && action == AdminAction::Remove {
            return Err(ApiError::conflict(
                "cannot_remove_own_account",
                "You cannot remove your own account.",
            ));
        }
    }
    if !situation.target_exists {
        return Err(ApiError::not_found(
            "account_not_found",
            "The account was not found.",
        ));
    }
    if situation.target_removed {
        return match action {
            AdminAction::Remove => Ok(false),
            _ => Err(ApiError::conflict(
                "account_removed",
                "The account has been removed.",
            )),
        };
    }
    let takes_an_admin = situation.target_admin && action != AdminAction::GrantAdmin;
    if takes_an_admin && situation.live_admins <= 1 {
        return Err(ApiError::conflict(
            "last_administrator",
            "This is the last administrator. Make another account an administrator first.",
        ));
    }
    Ok(match action {
        AdminAction::GrantAdmin => !situation.target_admin,
        AdminAction::RevokeAdmin => situation.target_admin,
        AdminAction::Remove => true,
    })
}

/// The list, which only a live administrator gets.
pub(crate) async fn list<S: AccountAdminRepository>(
    store: &S,
    auth: &AuthContext,
) -> Result<AdminAccountList, ApiError> {
    Ok(AdminAccountList {
        accounts: store.admin_accounts(auth).await?,
        password_required: store.password_login(auth.account_id).await?.is_some(),
    })
}

/// A change by a signed-in administrator, who proves again who they are.
pub(crate) async fn change<S: AccountAdminRepository>(
    store: &S,
    auth: &AuthContext,
    request: ChangeAccountRequest,
) -> Result<(), ApiError> {
    // Refuse others before any password work.
    if !store.is_live_admin(auth.account_id).await? {
        return Err(admin_required());
    }
    step_up(store, auth, request.password).await?;
    store
        .change_account(Some(auth), request.account_id, request.action)
        .await
}

/// A wrong password answers 403, because 401 would make a client drop its
/// still valid session.
async fn step_up<S: AccountAdminRepository>(
    store: &S,
    auth: &AuthContext,
    password: Option<String>,
) -> Result<(), ApiError> {
    let Some(login) = store.password_login(auth.account_id).await? else {
        let age = Utc::now().timestamp() - auth.auth_time.timestamp();
        return if age <= RECENT_SIGN_IN_SECONDS {
            Ok(())
        } else {
            Err(ApiError::forbidden(
                "recent_sign_in_required",
                "Sign out, sign in again and repeat this within ten minutes.",
            ))
        };
    };
    let wrong = || ApiError::forbidden("admin_password_invalid", "The password is wrong.");
    let password = password.ok_or_else(wrong)?;
    let verified = local_credentials::authenticate(store, &login, password)
        .await
        .map_err(|error| match &error {
            ApiError::Request { code, .. } if *code == "invalid_credentials" => wrong(),
            _ => error,
        })?;
    if verified.account != auth.account_id.to_string() {
        return Err(wrong());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn situation(actor_admin: bool, own: bool, target_admin: bool, admins: i64) -> Situation {
        let actor = Uuid::from_u128(1);
        Situation {
            actor: Some((actor, actor_admin)),
            target: if own { actor } else { Uuid::from_u128(2) },
            target_exists: true,
            target_removed: false,
            target_admin,
            live_admins: admins,
        }
    }

    fn code(result: Result<bool, ApiError>) -> &'static str {
        match result {
            Err(ApiError::Request { code, .. }) => code,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn only_an_administrator_changes_accounts() {
        for action in [
            AdminAction::GrantAdmin,
            AdminAction::RevokeAdmin,
            AdminAction::Remove,
        ] {
            let found = situation(false, false, false, 1);
            assert_eq!(code(check(&found, action)), "admin_required");
        }
    }

    #[test]
    fn nobody_removes_their_own_account() {
        let found = situation(true, true, true, 2);
        assert_eq!(
            code(check(&found, AdminAction::Remove)),
            "cannot_remove_own_account"
        );
        // Stepping down is allowed while another administrator stays.
        assert!(check(&found, AdminAction::RevokeAdmin).unwrap());
    }

    #[test]
    fn the_last_administrator_stays() {
        let mut found = situation(true, true, true, 1);
        assert_eq!(
            code(check(&found, AdminAction::RevokeAdmin)),
            "last_administrator"
        );
        // The operator is held to the same rule.
        found.actor = None;
        for action in [AdminAction::RevokeAdmin, AdminAction::Remove] {
            assert_eq!(code(check(&found, action)), "last_administrator");
        }
    }

    #[test]
    fn a_change_that_is_already_true_writes_nothing() {
        let found = situation(true, false, true, 2);
        assert!(!check(&found, AdminAction::GrantAdmin).unwrap());
        let found = situation(true, false, false, 1);
        assert!(!check(&found, AdminAction::RevokeAdmin).unwrap());
    }
}
