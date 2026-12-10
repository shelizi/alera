//! Shared account read model. The adapter owns the consistent database
//! snapshot, including session liveness and deployment-specific quotas.
use crate::{
    api_models::{
        AccountDetail, AccountSummary, ClientKind, IdentitySummary, MobileDeviceSummary,
        QuotaSummary, RuntimeSummary,
    },
    auth::AuthContext,
    error::ApiError,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(crate) struct IdentityRecord {
    pub provider: String,
    pub email: String,
    pub email_verified: bool,
}

pub(crate) fn summary(id: Uuid, email: String, identities: Vec<IdentityRecord>) -> AccountSummary {
    AccountSummary {
        id,
        email,
        identities: identities
            .into_iter()
            .map(|i| IdentitySummary {
                provider: i.provider,
                email: i.email,
                email_verified: i.email_verified,
            })
            .collect(),
    }
}

pub(crate) struct DeviceRecord {
    pub kind: ClientKind,
    pub id: String,
    pub name: String,
    pub last_seen_at: DateTime<Utc>,
}

pub(crate) struct AccountSnapshot {
    pub account: AccountSummary,
    pub devices: Vec<DeviceRecord>,
    pub quota: QuotaSummary,
}

#[async_trait]
pub(crate) trait AccountRepository: Send + Sync {
    async fn snapshot(&self, auth: &AuthContext) -> Result<AccountSnapshot, ApiError>;
}

pub(crate) struct AccountService<R>(pub R);
impl<R: AccountRepository> AccountService<R> {
    pub(crate) async fn detail(&self, auth: &AuthContext) -> Result<AccountDetail, ApiError> {
        auth.require_scope("account:read")?;
        let snapshot = self.0.snapshot(auth).await?;
        if snapshot.account.id != auth.account_id {
            return Err(ApiError::internal(anyhow::anyhow!(
                "account repository returned another account"
            )));
        }
        let mut runtimes = Vec::new();
        let mut mobile_devices = Vec::new();
        for d in snapshot.devices {
            match d.kind {
                ClientKind::Runtime => runtimes.push(RuntimeSummary {
                    id: d.id,
                    name: d.name,
                    last_seen_at: d.last_seen_at,
                }),
                ClientKind::Mobile => mobile_devices.push(MobileDeviceSummary {
                    id: d.id,
                    name: d.name,
                    last_seen_at: d.last_seen_at,
                }),
            }
        }
        Ok(AccountDetail {
            account: snapshot.account,
            runtimes,
            mobile_devices,
            quota: snapshot.quota,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Fixture {
        account: Uuid,
        calls: AtomicUsize,
    }
    #[async_trait]
    impl AccountRepository for Fixture {
        async fn snapshot(&self, _auth: &AuthContext) -> Result<AccountSnapshot, ApiError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let now = Utc::now();
            Ok(AccountSnapshot {
                account: summary(self.account, "owner@example.test".into(), vec![]),
                devices: vec![
                    DeviceRecord {
                        kind: ClientKind::Runtime,
                        id: "pc".into(),
                        name: "PC".into(),
                        last_seen_at: now,
                    },
                    DeviceRecord {
                        kind: ClientKind::Mobile,
                        id: "phone".into(),
                        name: "Phone".into(),
                        last_seen_at: now,
                    },
                ],
                quota: QuotaSummary {
                    daily_used: 0,
                    daily_limit: 0,
                    hourly_limit: 0,
                    burst_limit: 0,
                },
            })
        }
    }
    #[tokio::test]
    async fn account_service_checks_scope_and_repository_ownership() {
        let account = Uuid::new_v4();
        let mut auth = AuthContext {
            account_id: account,
            client_id: "pc".into(),
            client_kind: ClientKind::Runtime,
            family_id: Uuid::new_v4(),
            auth_time: Utc::now(),
            scopes: vec![],
        };
        let service = AccountService(Fixture {
            account,
            calls: AtomicUsize::new(0),
        });
        assert!(service.detail(&auth).await.is_err());
        assert_eq!(service.0.calls.load(Ordering::SeqCst), 0);
        auth.scopes.push("account:read".into());
        let detail = service.detail(&auth).await.unwrap();
        assert_eq!(detail.account.id, account);
        assert_eq!(detail.runtimes[0].id, "pc");
        assert_eq!(detail.mobile_devices[0].id, "phone");
        assert_eq!(detail.quota.daily_limit, 0);
        auth.account_id = Uuid::new_v4();
        assert!(service.detail(&auth).await.is_err());
    }
}
