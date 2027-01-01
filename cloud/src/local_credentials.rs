//! Common operator-provisioned password service. Never store or log plaintext.
use crate::error::ApiError;
use async_trait::async_trait;
mod postgres;
mod private_postgres;
mod sqlite;
use anyhow::ensure;
use aws_lc_rs::pbkdf2::{derive, verify, PBKDF2_HMAC_SHA256};
use rand::{rand_core::UnwrapErr, rngs::SysRng, Rng};
use std::num::NonZeroU32;
use tokio::sync::Semaphore;
use uuid::Uuid;

const ITERATIONS: u32 = 600_000;
const MAX_PASSWORD_BYTES: usize = 1024;
// Keep CPU work bounded even if the HTTP handler is cancelled. The permit
// lives in the blocking task, not in the request future.
static KDF_SLOTS: Semaphore = Semaphore::const_new(2);
// Independent test servers share this process-wide production CPU budget.
// Serialize ordinary login fixtures; never raise the real admission limit.
#[cfg(test)]
pub(crate) static LOGIN_FIXTURE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) fn normalize_login(value: &str) -> Option<String> {
    if !(3..=320).contains(&value.len())
        || !value.is_ascii()
        || value
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return None;
    }
    let (name, domain) = value.split_once('@')?;
    if name.is_empty() || domain.is_empty() || domain.contains('@') {
        return None;
    }
    Some(value.to_ascii_lowercase())
}

pub(crate) fn valid_password(password: &str) -> bool {
    password.len() <= MAX_PASSWORD_BYTES
        && password.chars().count() >= 12
        && !password.chars().any(char::is_control)
}

fn iterations() -> NonZeroU32 {
    // The constant is nonzero by construction.
    NonZeroU32::MIN.saturating_add(ITERATIONS - 1)
}

#[async_trait]
pub(crate) trait CredentialRepository: Send + Sync {
    /// Create the account and its credential in one transaction.
    async fn insert(
        &self,
        account: Uuid,
        login: &str,
        salt: &[u8],
        hash: &[u8],
    ) -> anyhow::Result<()>;
    async fn find_live(&self, login: &str) -> Result<Option<VerifiedCredential>, ApiError>;
    async fn has_live(&self) -> anyhow::Result<bool>;
}
pub(crate) async fn add<R: CredentialRepository>(
    store: &R,
    login: &str,
    password: String,
) -> anyhow::Result<Uuid> {
    let login =
        normalize_login(login).ok_or_else(|| anyhow::anyhow!("invalid local login email"))?;
    let (salt, hash) = derive_new(password).await?;
    let account = Uuid::new_v4();
    store.insert(account, &login, &salt, &hash).await?;
    Ok(account)
}

pub(crate) async fn derive_new(password: String) -> anyhow::Result<([u8; 32], [u8; 32])> {
    ensure!(valid_password(&password), "password must have at least 12 characters and at most 1024 UTF-8 bytes; no control characters");
    let permit = KDF_SLOTS
        .try_acquire()
        .map_err(|_| anyhow::anyhow!("credential service busy"))?;
    Ok(tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let mut salt = [0u8; 32];
        UnwrapErr(SysRng).fill_bytes(&mut salt);
        let mut hash = [0u8; 32];
        derive(
            PBKDF2_HMAC_SHA256,
            iterations(),
            &salt,
            password.as_bytes(),
            &mut hash,
        );
        (salt, hash)
    })
    .await?)
}

pub(crate) async fn has_live_accounts<R: CredentialRepository>(store: &R) -> anyhow::Result<bool> {
    store.has_live().await
}

pub(crate) fn invalid_login() -> ApiError {
    ApiError::unauthorized("invalid_credentials", "The login or password is invalid.")
}

#[derive(sqlx::FromRow)]
pub(crate) struct VerifiedCredential {
    pub account: String,
    pub salt: Vec<u8>,
    pub hash: Vec<u8>,
}

pub(crate) async fn authenticate<R: CredentialRepository + ?Sized>(
    store: &R,
    login: &str,
    password: String,
) -> Result<VerifiedCredential, ApiError> {
    if !valid_password(&password) {
        return Err(invalid_login());
    }
    let normalized = normalize_login(login).unwrap_or_default();
    let row = store.find_live(&normalized).await?;
    // Unknown and revoked accounts also execute a full KDF.
    let VerifiedCredential {
        account,
        salt,
        hash,
    } = row.unwrap_or_else(|| VerifiedCredential {
        account: String::new(),
        salt: vec![0; 32],
        hash: vec![0; 32],
    });
    let permit = KDF_SLOTS.try_acquire().map_err(|_| {
        ApiError::unavailable(
            "private_service_busy",
            "The private service is busy. Try again later.",
        )
    })?;
    let (salt, hash, valid) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let valid = verify(
            PBKDF2_HMAC_SHA256,
            iterations(),
            &salt,
            password.as_bytes(),
            &hash,
        )
        .is_ok();
        (salt, hash, valid)
    })
    .await
    .map_err(ApiError::internal)?;
    if !valid || account.is_empty() {
        return Err(invalid_login());
    }
    Ok(VerifiedCredential {
        account,
        salt,
        hash,
    })
}
