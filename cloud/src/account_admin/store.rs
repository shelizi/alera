//! One SQL text for both private engines, which differ only in how they open
//! the transaction that serializes writers.
use super::{
    admin_required, check, AccountAdminRepository, AdminAccount, AdminAction, AdminDevice,
    Situation,
};
use crate::{
    auth::AuthContext, error::ApiError, private_postgres_store::PrivatePostgresStore,
    sqlite_store::SqliteStore,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

const LIVE_ADMIN: &str =
    "SELECT EXISTS(SELECT 1 FROM accounts WHERE id=$1 AND is_admin AND revoked_at IS NULL)";
const ACCOUNTS: &str = "SELECT a.id,a.primary_email,a.created_at,\
    (SELECT MAX(f.authenticated_at) FROM refresh_token_families f WHERE f.account_id=a.id),\
    a.is_admin,\
    (SELECT COUNT(*) FROM configuration_revisions c WHERE c.account_id=a.id),\
    (SELECT COUNT(*) FROM bots_configuration_revisions b WHERE b.account_id=a.id) \
    FROM accounts a WHERE a.revoked_at IS NULL ORDER BY a.created_at,a.id";
const DEVICES: &str = "SELECT account_id,kind,name FROM relay_devices \
    WHERE revoked_at IS NULL ORDER BY account_id,kind,name,id";

type AccountColumns = (String, String, i64, Option<i64>, bool, i64, i64);

fn time(value: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(value, 0)
}

fn assemble(
    rows: Vec<AccountColumns>,
    devices: Vec<(String, String, String)>,
    caller: &str,
) -> Vec<AdminAccount> {
    rows.into_iter()
        .map(
            |(id, email, created, signed_in, admin, settings, bots)| AdminAccount {
                devices: devices
                    .iter()
                    .filter(|device| device.0 == id)
                    .map(|device| AdminDevice {
                        kind: device.1.clone(),
                        name: device.2.clone(),
                    })
                    .collect(),
                current: id == caller,
                account_id: id,
                email,
                created_at: time(created),
                last_sign_in_at: signed_in.and_then(time),
                admin,
                settings_revisions: settings,
                bots_revisions: bots,
            },
        )
        .collect()
}

macro_rules! account_admin_repository {
    ($store:ty, $read:expr, $write:expr, $require_live:expr) => {
        #[async_trait]
        impl AccountAdminRepository for $store {
            async fn admin_accounts(
                &self,
                auth: &AuthContext,
            ) -> Result<Vec<AdminAccount>, ApiError> {
                let mut tx = ($read)(self).await?;
                ($require_live)(&mut tx, auth).await?;
                let caller = auth.account_id.to_string();
                let admin: bool = sqlx::query_scalar(LIVE_ADMIN)
                    .bind(&caller)
                    .fetch_one(&mut *tx)
                    .await?;
                if !admin {
                    return Err(admin_required());
                }
                let rows = sqlx::query_as(ACCOUNTS).fetch_all(&mut *tx).await?;
                let devices = sqlx::query_as(DEVICES).fetch_all(&mut *tx).await?;
                Ok(assemble(rows, devices, &caller))
            }

            async fn change_account(
                &self,
                actor: Option<&AuthContext>,
                target: Uuid,
                action: AdminAction,
            ) -> Result<(), ApiError> {
                // Writers queue here, so two changes cannot both see another
                // administrator that the other one is about to take away.
                let mut tx = ($write)(self).await?;
                let now = Utc::now().timestamp();
                let mut acting = None;
                if let Some(auth) = actor {
                    ($require_live)(&mut tx, auth).await?;
                    let admin: bool = sqlx::query_scalar(LIVE_ADMIN)
                        .bind(auth.account_id.to_string())
                        .fetch_one(&mut *tx)
                        .await?;
                    acting = Some((auth.account_id, admin));
                }
                let id = target.to_string();
                let found: Option<(String, Option<i64>, bool)> = sqlx::query_as(
                    "SELECT primary_email,revoked_at,is_admin FROM accounts WHERE id=$1",
                )
                .bind(&id)
                .fetch_optional(&mut *tx)
                .await?;
                let live_admins: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM accounts WHERE is_admin AND revoked_at IS NULL",
                )
                .fetch_one(&mut *tx)
                .await?;
                let situation = Situation {
                    actor: acting,
                    target,
                    target_exists: found.is_some(),
                    target_removed: found.as_ref().is_some_and(|row| row.1.is_some()),
                    target_admin: found.as_ref().is_some_and(|row| row.2),
                    live_admins,
                };
                if !check(&situation, action)? {
                    return Ok(());
                }
                if action == AdminAction::Remove {
                    sqlx::query(
                        "UPDATE accounts SET revoked_at=$1,is_admin=$2 WHERE id=$3",
                    )
                    .bind(now)
                    .bind(false)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query(
                        "UPDATE relay_devices SET revoked_at=COALESCE(revoked_at,$1),\
                         relay_enabled=$2,mcp_access='off',updated_at=$3 WHERE account_id=$4",
                    )
                    .bind(now)
                    .bind(false)
                    .bind(now)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
                } else {
                    sqlx::query("UPDATE accounts SET is_admin=$1 WHERE id=$2")
                        .bind(action == AdminAction::GrantAdmin)
                        .bind(&id)
                        .execute(&mut *tx)
                        .await?;
                }
                sqlx::query(
                    "INSERT INTO account_admin_audit\
                     (id,at,actor_account_id,action,target_account_id,target_email) \
                     VALUES($1,$2,$3,$4,$5,$6)",
                )
                .bind(Uuid::now_v7().to_string())
                .bind(now)
                .bind(actor.map(|auth| auth.account_id.to_string()))
                .bind(action.audit_name())
                .bind(&id)
                .bind(found.map(|row| row.0).unwrap_or_default())
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
                Ok(())
            }

            async fn is_live_admin(&self, account: Uuid) -> Result<bool, ApiError> {
                Ok(sqlx::query_scalar(LIVE_ADMIN)
                    .bind(account.to_string())
                    .fetch_one(self.pool())
                    .await?)
            }

            async fn password_login(&self, account: Uuid) -> Result<Option<String>, ApiError> {
                Ok(
                    sqlx::query_scalar("SELECT login FROM local_credentials WHERE account_id=$1")
                        .bind(account.to_string())
                        .fetch_optional(self.pool())
                        .await?,
                )
            }

            async fn admin_ids(&self) -> Result<Vec<String>, ApiError> {
                Ok(sqlx::query_scalar(
                    "SELECT id FROM accounts WHERE is_admin AND revoked_at IS NULL",
                )
                .fetch_all(self.pool())
                .await?)
            }
        }
    };
}

async fn sqlite_read(
    store: &SqliteStore,
) -> Result<sqlx::Transaction<'_, sqlx::Sqlite>, sqlx::Error> {
    store.pool().begin().await
}
async fn sqlite_write(
    store: &SqliteStore,
) -> Result<sqlx::Transaction<'_, sqlx::Sqlite>, sqlx::Error> {
    store.pool().begin_with("BEGIN IMMEDIATE").await
}

account_admin_repository!(
    SqliteStore,
    sqlite_read,
    sqlite_write,
    crate::auth::sqlite::require_live
);
account_admin_repository!(
    PrivatePostgresStore,
    PrivatePostgresStore::read,
    PrivatePostgresStore::write,
    crate::auth::private_postgres::require_live
);
