//! Account selection policy is independent of the database engine.
//! A private deployment requires a verified, pre-linked provider subject;
//! hosted deployments preserve their existing verified-email linking policy.
use crate::{api_models::ProviderKind, error::ApiError, oauth::ProviderIdentity};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(crate) enum IdentityPolicy {
    Private,
    Hosted,
}

fn private_denied() -> ApiError {
    ApiError::forbidden(
        "private_account_required",
        "This account or device is not authorized on this server.",
    )
}

pub(crate) fn validate_identity(
    policy: IdentityPolicy,
    expected: ProviderKind,
    identity: &ProviderIdentity,
) -> Result<(), ApiError> {
    let valid = identity.provider == expected
        && !identity.email.trim().is_empty()
        && identity.email.len() <= 320
        && !identity.email.chars().any(char::is_control)
        && !identity.provider_user_id.trim().is_empty()
        && identity.provider_user_id.len() <= 512
        && !identity.provider_user_id.chars().any(char::is_control);
    match policy {
        IdentityPolicy::Private if !valid || !identity.email_verified => Err(private_denied()),
        IdentityPolicy::Hosted if !valid => Err(ApiError::forbidden(
            "invalid_provider_identity",
            "The provider returned an invalid identity.",
        )),
        _ => Ok(()),
    }
}

/// Call with the immutable provider subject's account and (hosted only)
/// the unique verified-email candidate, resolved under adapter policy.
/// Never consider a local-password login as a verified OAuth identity.
pub(crate) fn choose_account(
    policy: IdentityPolicy,
    identity: &ProviderIdentity,
    existing: Option<Uuid>,
    link_target: Option<Uuid>,
    email_candidate: Option<Uuid>,
) -> Result<Uuid, ApiError> {
    match policy {
        IdentityPolicy::Private => {
            if !identity.email_verified || link_target.is_some() {
                return Err(private_denied());
            }
            existing
                .filter(|id| !id.is_nil())
                .ok_or_else(private_denied)
        }
        IdentityPolicy::Hosted => {
            if let Some(target) = link_target {
                if existing.is_some_and(|id| id != target) {
                    return Err(ApiError::conflict(
                        "identity_already_linked",
                        "That provider identity belongs to another Alera account.",
                    ));
                }
                return Ok(target);
            }
            Ok(existing
                .or_else(|| identity.email_verified.then_some(email_candidate).flatten())
                .unwrap_or_else(Uuid::now_v7))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_admission_keeps_private_prelink_separate_from_hosted_autoprovision() {
        let known = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut identity = ProviderIdentity {
            provider: ProviderKind::Google,
            provider_user_id: "fixture-subject".into(),
            email: "owner@example.test".into(),
            email_verified: true,
        };
        assert!(
            validate_identity(IdentityPolicy::Private, ProviderKind::Google, &identity).is_ok()
        );
        assert!(
            validate_identity(IdentityPolicy::Hosted, ProviderKind::Github, &identity).is_err()
        );
        assert_eq!(
            choose_account(
                IdentityPolicy::Private,
                &identity,
                Some(known),
                None,
                Some(other)
            )
            .unwrap(),
            known
        );
        assert!(
            choose_account(IdentityPolicy::Private, &identity, None, None, Some(known)).is_err()
        );
        assert!(
            choose_account(IdentityPolicy::Private, &identity, None, Some(known), None).is_err()
        );
        assert_eq!(
            choose_account(IdentityPolicy::Hosted, &identity, None, None, Some(known)).unwrap(),
            known
        );
        assert!(choose_account(
            IdentityPolicy::Hosted,
            &identity,
            Some(known),
            Some(other),
            None
        )
        .is_err());
        identity.email_verified = false;
        assert!(
            validate_identity(IdentityPolicy::Private, ProviderKind::Google, &identity).is_err()
        );
        assert!(validate_identity(IdentityPolicy::Hosted, ProviderKind::Google, &identity).is_ok());
        assert!(
            choose_account(IdentityPolicy::Private, &identity, Some(known), None, None).is_err()
        );
        assert_ne!(
            choose_account(IdentityPolicy::Hosted, &identity, None, None, Some(known)).unwrap(),
            known
        );
    }
}
