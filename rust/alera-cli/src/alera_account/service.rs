mod admin;
mod configuration;
mod devices;
mod lead_settings;
mod relay_proof;
#[cfg(test)]
mod lead_settings_tests;
pub(crate) use admin::AccountAdminChange;
pub(crate) use devices::DeviceChange;
pub(crate) use lead_settings::LeadAgents;

use std::path::PathBuf;
use std::sync::Arc;

use alera_core::runtime::{LocalAleraAccount, RuntimeStore};
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{Duration, Utc};
use tokio::sync::Mutex;

use crate::mobile_access::runtime_id;

use super::cloud_base_url::{
    configured_cloud_origin, is_private_cloud_origin, DEFAULT_ORIGIN, SERVER_ORIGIN_KEY,
};
use super::cloud_client::{
    AuthEnvelope, AuthProvider, AuthTransaction, CloudAccountClient, CloudRequestError,
    MobileEnrollment, PushEventRequest,
};
use super::credential_store::{AccountCredentialStore, StoredAccountCredential};
use crate::terminal_host::relay_crypto::IdentityKeyPair;

const MAX_RELAY_IDENTITY_ROTATIONS: usize = 8;
const MAX_RELAY_KEY_VERSION: i32 = 1_000_000;

#[derive(Debug, Clone)]
struct AccessSession {
    token: String,
    expires_at: chrono::DateTime<Utc>,
}

const SERVER_CHANGED: &str = "The server was changed or turned off meanwhile.";

struct RelayIdentityRegistration {
    account_id: String,
    public_key: String,
    key_version: i32,
    at: std::time::Instant,
}

#[derive(Clone)]
pub(crate) struct AleraAccountService {
    runtime_id: String,
    store: RuntimeStore,
    cloud: CloudAccountClient,
    credentials: AccountCredentialStore,
    session: Arc<Mutex<Option<AccessSession>>>,
    relay_identity_registration: Arc<Mutex<Option<RelayIdentityRegistration>>>,
    pub(crate) relay: super::RelayGeneration,
}

impl AleraAccountService {
    pub(crate) async fn new(runtime_dir: PathBuf, store: RuntimeStore) -> Result<Self> {
        let saved = store.get_metadata(SERVER_ORIGIN_KEY).await?;
        let environment = std::env::var("ALERA_CLOUD_URL").ok();
        let base_url = configured_cloud_origin(
            saved.as_deref().filter(|v| !v.is_empty()),
            environment.as_deref(),
        ).unwrap_or_else(|_| DEFAULT_ORIGIN.to_owned());
        let private_url = if is_private_cloud_origin(&base_url) {
            base_url
        } else {
            String::new()
        };
        Self::with_base_url(runtime_dir, store, private_url).await
    }

    async fn with_base_url(runtime_dir: PathBuf, store: RuntimeStore, base_url: String) -> Result<Self> {
        let runtime_id = runtime_id(&store).await?;
        let cloud = CloudAccountClient::new(base_url)?;
        Ok(Self {
            credentials: AccountCredentialStore::new(runtime_dir, runtime_id.clone(), cloud.base_url().unwrap_or("")),
            runtime_id,
            store,
            cloud,
            session: Arc::new(Mutex::new(None)),
            relay_identity_registration: Arc::new(Mutex::new(None)),
            relay: Default::default(),
        })
    }

    /// Whether a service for the saved `origin` would talk to the same server.
    pub(crate) fn same_server(&self, origin: &str) -> bool {
        let environment = std::env::var("ALERA_CLOUD_URL").ok();
        let next = configured_cloud_origin(
            Some(origin).filter(|origin| !origin.is_empty()),
            environment.as_deref(),
        )
        .unwrap_or_else(|_| DEFAULT_ORIGIN.to_owned());
        let next = Some(next).filter(|next| is_private_cloud_origin(next));
        next.as_deref() == self.cloud.base_url()
    }

    pub(crate) fn base_url(&self) -> &str {
        self.cloud.base_url().unwrap_or(DEFAULT_ORIGIN)
    }

    #[cfg(test)]
    pub(crate) fn with_private_server(&self, runtime_dir: PathBuf) -> Result<Self> {
        let mut next = self.clone();
        let origin = "http://127.0.0.1:9";
        next.cloud = CloudAccountClient::new(origin.to_owned())?;
        next.credentials =
            AccountCredentialStore::new(runtime_dir, self.runtime_id.clone(), origin);
        Ok(next)
    }

    /// Writes a sign-in that stays inside the test runtime directory.
    #[cfg(test)]
    pub(crate) async fn install_isolated_account(&self, account_id: &str) -> Result<()> {
        if !self.credentials.is_isolated_test_file() {
            anyhow::bail!("refusing to write account credentials outside an isolated test file");
        }
        let now = Utc::now();
        let account = LocalAleraAccount {
            account_id: account_id.to_owned(),
            email: "peer@example.test".into(),
            providers: Vec::new(),
            runtime_id: self.runtime_id.clone(),
            cloud_base_url: self.base_url().to_owned(),
            signed_in_at: now,
            access_token_expires_at: now + Duration::hours(1),
            push_subscription_count: 0,
        };
        self.store.set_alera_account(&account).await?;
        self.credentials
            .save(&StoredAccountCredential {
                account_id: Some(account_id.to_owned()),
                refresh_token: "isolated-test-refresh".into(),
                relay_private_key_b64: None,
                relay_key_version: 1,
            })
            .await?;
        Ok(())
    }

    pub(crate) fn self_hosted_cloud_configured(&self) -> bool {
        self.cloud.base_url().is_some()
    }

    pub(crate) async fn self_hosted_account_bound(&self) -> Result<bool> {
        Ok(self.store.alera_account().await?.is_some_and(|account| self.matches_origin(&account)))
    }

    async fn require_bound_cloud_account(&self) -> Result<()> {
        anyhow::ensure!(self.self_hosted_cloud_configured(), "Cloud disabled: configure a self-hosted endpoint");
        anyhow::ensure!(self.self_hosted_account_bound().await?,
            "Saved account belongs to another Cloud endpoint or is signed out; authenticate for the configured self-hosted server");
        Ok(())
    }

    /// The interop fixture must not create entries in the user's OS keyring.
    #[cfg(test)]
    pub(crate) fn isolate_test_credentials(&mut self) {
        self.credentials.isolate_test_credentials();
    }

    pub(crate) fn runtime_id(&self) -> &str {
        &self.runtime_id
    }

    pub(crate) async fn sign_in_local(
        &self,
        login: &str,
        password: &str,
        device_name: &str,
    ) -> Result<LocalAleraAccount> {
        let envelope = self.cloud.local_login(login, password, &self.runtime_id, device_name).await?;
        self.complete_auth(envelope).await
    }

    pub(crate) async fn create_auth_transaction(
        &self,
        provider: AuthProvider,
        redirect_uri: &str,
        code_challenge: &str,
        device_name: &str,
    ) -> Result<AuthTransaction> {
        self.cloud
            .create_transaction(
                provider,
                redirect_uri,
                code_challenge,
                &self.runtime_id,
                device_name,
            )
            .await
    }

    pub(crate) async fn create_link_transaction(
        &self,
        provider: AuthProvider,
        redirect_uri: &str,
        code_challenge: &str,
    ) -> Result<AuthTransaction> {
        let token = self.access_token().await?;
        self.cloud
            .create_link_transaction(&token, provider, redirect_uri, code_challenge)
            .await
    }

    pub(crate) async fn exchange_auth(
        &self,
        transaction_id: &str,
        state: &str,
        code: &str,
        verifier: &str,
    ) -> Result<LocalAleraAccount> {
        let lease = self.relay.lease();
        let envelope = self
            .cloud
            .exchange(transaction_id, state, code, verifier)
            .await?;
        anyhow::ensure!(lease.is_unchanged(), SERVER_CHANGED);
        self.complete_auth(envelope).await
    }

    pub(crate) async fn local_account(&self) -> Result<Option<LocalAleraAccount>> {
        let account = self
            .store
            .alera_account()
            .await?
            .filter(|a| self.matches_origin(a));
        let Some(account) = account else {
            return Ok(None);
        };
        // The new credential namespace never imports legacy unbound tokens.
        if self
            .credentials
            .load()
            .await?
            .is_some_and(|c| c.account_id.as_deref() == Some(account.account_id.as_str()))
        {
            Ok(Some(account))
        } else {
            Ok(None)
        }
    }

    fn matches_origin(&self, account: &LocalAleraAccount) -> bool {
        account.runtime_id == self.runtime_id
            && self.cloud.matches_account_url(&account.cloud_base_url)
    }

    pub(crate) async fn complete_auth(&self, envelope: AuthEnvelope) -> Result<LocalAleraAccount> {
        anyhow::ensure!(self.self_hosted_cloud_configured(), "Cloud disabled");
        if envelope.token_type != "Bearer"
            || envelope.client.kind != "runtime"
            || envelope.client.id != self.runtime_id
        {
            return Err(anyhow!(
                "cloud returned a credential for a different runtime"
            ));
        }
        let lease = self.relay.lease();
        let mut registration = self.relay_identity_registration.lock().await;
        let mut session = self.session.lock().await;
        anyhow::ensure!(lease.is_unchanged(), SERVER_CHANGED);
        let now = Utc::now();
        let expires_at = now + Duration::seconds(envelope.expires_in);
        let existing = self.store.alera_account().await?.filter(|account| {
            self.matches_origin(account) && account.account_id == envelope.account.id
        });
        let previous_credential = if existing.is_some() {
            self.credentials.load().await?.filter(|credential| {
                credential.account_id.as_deref() == Some(envelope.account.id.as_str())
            })
        } else {
            self.store.clear_alera_account().await?;
            *session = None;
            None
        };
        self.credentials
            .save(&StoredAccountCredential {
                account_id: Some(envelope.account.id.clone()),
                refresh_token: envelope.refresh_token,
                relay_private_key_b64: previous_credential
                    .as_ref()
                    .and_then(|credential| credential.relay_private_key_b64.clone()),
                relay_key_version: previous_credential
                    .as_ref()
                    .map(|credential| credential.relay_key_version)
                    .unwrap_or(1),
            })
            .await?;
        *registration = None;
        *session = Some(AccessSession {
            token: envelope.access_token,
            expires_at,
        });
        let account = LocalAleraAccount {
            account_id: envelope.account.id,
            email: envelope.account.email,
            providers: envelope
                .account
                .identities
                .into_iter()
                .map(|identity| identity.provider)
                .collect(),
            runtime_id: self.runtime_id.clone(),
            cloud_base_url: self.base_url().to_owned(),
            signed_in_at: existing
                .as_ref()
                .map(|account| account.signed_in_at)
                .unwrap_or(now),
            access_token_expires_at: expires_at,
            push_subscription_count: existing
                .as_ref()
                .map(|account| account.push_subscription_count)
                .unwrap_or_default(),
        };
        self.store_account(&account, None, &lease).await?;
        Ok(account)
    }

    /// Writes the account only while what it was read under still holds.
    async fn store_account(
        &self,
        account: &LocalAleraAccount,
        expected: Option<&str>,
        lease: &super::RelayLease,
    ) -> Result<()> {
        let written = self
            .store
            .replace_alera_account(account, expected, || lease.is_unchanged())
            .await?;
        anyhow::ensure!(written, SERVER_CHANGED);
        Ok(())
    }

    pub(crate) async fn access_token(&self) -> Result<String> {
        let lease = self.relay.lease();
        self.require_bound_cloud_account().await?;
        let mut session = self.session.lock().await;
        if let Some(current) = session.as_ref() {
            if current.expires_at > Utc::now() + Duration::minutes(2) {
                return Ok(current.token.clone());
            }
        }
        let account = self
            .store
            .alera_account()
            .await?
            .filter(|a| self.matches_origin(a))
            .ok_or_else(|| anyhow!("Sign in to the selected cloud server first"))?;
        let credential = self
            .credentials
            .load()
            .await?
            .filter(|credential| {
                credential.account_id.as_deref() == Some(account.account_id.as_str())
            })
            .ok_or_else(|| anyhow!("Alera account is signed out"))?;
        let envelope = self.cloud.refresh(&credential.refresh_token).await?;
        if envelope.token_type != "Bearer"
            || envelope.client.kind != "runtime"
            || envelope.client.id != self.runtime_id
            || envelope.account.id != account.account_id
        {
            return Err(anyhow!(
                "cloud refreshed a credential for a different runtime"
            ));
        }
        let expires_at = Utc::now() + Duration::seconds(envelope.expires_in);
        self.credentials
            .save(&StoredAccountCredential {
                account_id: Some(envelope.account.id.clone()),
                refresh_token: envelope.refresh_token.clone(),
                relay_private_key_b64: credential.relay_private_key_b64,
                relay_key_version: credential.relay_key_version,
            })
            .await?;
        let local = LocalAleraAccount {
            account_id: envelope.account.id,
            email: envelope.account.email,
            providers: envelope
                .account
                .identities
                .into_iter()
                .map(|identity| identity.provider)
                .collect(),
            runtime_id: self.runtime_id.clone(),
            cloud_base_url: self.base_url().to_owned(),
            signed_in_at: account.signed_in_at,
            access_token_expires_at: expires_at,
            push_subscription_count: account.push_subscription_count,
        };
        self.store_account(&local, Some(&account.account_id), &lease)
            .await?;
        *session = Some(AccessSession {
            token: envelope.access_token.clone(),
            expires_at,
        });
        Ok(envelope.access_token)
    }

    pub(crate) async fn create_mobile_enrollment(
        &self,
        device_id: &str,
        device_name: &str,
    ) -> Result<MobileEnrollment> {
        let token = self.access_token().await?;
        self.cloud
            .create_mobile_enrollment(&token, &self.runtime_id, device_id, device_name)
            .await
    }

    pub(crate) async fn send_event(&self, event: &PushEventRequest) -> Result<usize> {
        let token = self.access_token().await?;
        let response = self.cloud.send_event(&token, event).await?;
        self.persist_subscription_count(response.active_subscriptions)
            .await
    }

    pub(crate) async fn refresh_push_subscriptions(&self) -> Result<usize> {
        let token = self.access_token().await?;
        let response = self.cloud.runtime_subscriptions(&token).await?;
        self.persist_subscription_count(response.active_subscriptions)
            .await
    }

    /// Registers again, which carries the name this computer has now.
    pub(crate) async fn publish_computer_name(&self) -> Result<()> {
        *self.relay_identity_registration.lock().await = None;
        self.relay_identity().await.map(drop)
    }

    pub(crate) async fn relay_identity(&self) -> Result<IdentityKeyPair> {
        self.require_bound_cloud_account().await?;
        let mut registration = self.relay_identity_registration.lock().await;
        // Serialize credential read/modify/write with refresh-token rotation.
        // Release before access_token(), which takes the same session lock.
        let credential_guard = self.session.lock().await;
        let account_id = self
            .local_account()
            .await?
            .ok_or_else(|| anyhow!("Alera account is signed out"))?
            .account_id;
        let mut credential = self
            .credentials
            .load()
            .await?
            .ok_or_else(|| anyhow!("Alera account is signed out"))?;
        let mut key_version = credential.relay_key_version.max(1);
        let (mut identity, encoded) = match credential.relay_private_key_b64.as_deref() {
            Some(encoded) => match URL_SAFE_NO_PAD.decode(encoded) {
                Ok(bytes) if bytes.len() == 32 => {
                    let mut private = [0_u8; 32];
                    private.copy_from_slice(&bytes);
                    let identity = IdentityKeyPair::from_private(private);
                    (identity, encoded.to_owned())
                }
                _ => {
                    let identity = IdentityKeyPair::generate();
                    let encoded = URL_SAFE_NO_PAD.encode(identity.private_bytes());
                    (identity, encoded)
                }
            },
            None => {
                let identity = IdentityKeyPair::generate();
                let encoded = URL_SAFE_NO_PAD.encode(identity.private_bytes());
                (identity, encoded)
            }
        };
        if credential.relay_private_key_b64.as_deref() != Some(encoded.as_str())
            || credential.relay_key_version != key_version
        {
            credential.relay_private_key_b64 = Some(encoded);
            credential.relay_key_version = key_version;
            self.credentials.save(&credential).await?;
        }

        drop(credential_guard);
        for rotation in 0..=MAX_RELAY_IDENTITY_ROTATIONS {
            let public_key = URL_SAFE_NO_PAD.encode(identity.public_bytes());
            if registration.as_ref().is_some_and(|registered| {
                registered.account_id == account_id
                    && registered.public_key == public_key
                    && registered.key_version == key_version
                    && registered.at.elapsed() < std::time::Duration::from_secs(60)
            }) {
                return Ok(identity);
            }
            let token = self.access_token().await?;
            let mut result = self
                .cloud
                .register_relay_identity(&token, &public_key, key_version)
                .await;
            if result
                .as_ref()
                .err()
                .and_then(|error| error.downcast_ref::<CloudRequestError>())
                .is_some_and(CloudRequestError::can_refresh_authorization)
            {
                {
                    let mut current = self.session.lock().await;
                    if current
                        .as_ref()
                        .is_some_and(|session| session.token == token)
                    {
                        *current = None;
                    }
                }
                let refreshed = self.access_token().await?;
                result = self
                    .cloud
                    .register_relay_identity(&refreshed, &public_key, key_version)
                    .await;
            }
            match result {
                Ok(response) => {
                    if response.client_id != self.runtime_id
                        || response.client_kind != "runtime"
                        || response.public_key != public_key
                        || response.key_version != key_version
                    {
                        return Err(anyhow!("cloud returned an invalid relay identity"));
                    }
                    *registration = Some(RelayIdentityRegistration {
                        account_id,
                        public_key,
                        key_version,
                        at: std::time::Instant::now(),
                    });
                    return Ok(identity);
                }
                Err(error)
                    if rotation < MAX_RELAY_IDENTITY_ROTATIONS
                        && error
                            .downcast_ref::<CloudRequestError>()
                            .is_some_and(CloudRequestError::is_relay_key_rotation_conflict) =>
                {
                    let _credential_guard = self.session.lock().await;
                    credential = self
                        .credentials
                        .load()
                        .await?
                        .ok_or_else(|| anyhow!("Alera account is signed out"))?;
                    key_version =
                        next_relay_key_version(credential.relay_key_version.max(key_version))?;
                    identity = IdentityKeyPair::generate();
                    credential.relay_private_key_b64 =
                        Some(URL_SAFE_NO_PAD.encode(identity.private_bytes()));
                    credential.relay_key_version = key_version;
                    self.credentials.save(&credential).await?;
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("relay identity rotation loop always returns")
    }

    pub(crate) async fn relay_grant(&self) -> Result<super::cloud_client::RelayGrant> {
        let _ = self.relay_identity().await?;
        let token = self.access_token().await?;
        match self.proven_grant(&token, &self.runtime_id, None).await {
            Err(error)
                if error
                    .downcast_ref::<CloudRequestError>()
                    .is_some_and(CloudRequestError::can_refresh_authorization) =>
            {
                {
                    let mut current = self.session.lock().await;
                    if current
                        .as_ref()
                        .is_some_and(|session| session.token == token)
                    {
                        *current = None;
                    }
                }
                let refreshed = self.access_token().await?;
                self.proven_grant(&refreshed, &self.runtime_id, None).await
            }
            result => result,
        }
    }

    /// For one connection to another Host of the account.
    pub(crate) async fn peer_grant(
        &self,
        target: &str,
    ) -> Result<super::cloud_client::RelayGrant> {
        let token = self.access_token().await?;
        self.proven_grant(&token, target, Some("peer")).await
    }

    /// The other approved Hosts of the account, connected or not.
    pub(crate) async fn peer_hosts(&self) -> Result<Vec<super::PeerHost>> {
        #[derive(serde::Deserialize)]
        struct Listed {
            hosts: Vec<super::PeerHost>,
        }
        // Without a registered key nobody could approve this computer.
        self.relay_identity().await?;
        let token = self.access_token().await?;
        let listed: Listed = self
            .cloud
            .json(reqwest::Method::GET, "/v1/runtime/peers", Some(&token), None)
            .await?;
        Ok(listed.hosts)
    }

    async fn persist_subscription_count(&self, count: i64) -> Result<usize> {
        let active_subscriptions = count.max(0) as usize;
        let lease = self.relay.lease();
        if let Some(mut account) = self.local_account().await? {
            account.push_subscription_count = active_subscriptions as i64;
            let id = account.account_id.clone();
            self.store_account(&account, Some(&id), &lease).await?;
        }
        Ok(active_subscriptions)
    }

    pub(crate) async fn sign_out(&self) -> Result<()> {
        let mut registration = self.relay_identity_registration.lock().await;
        let mut session = self.session.lock().await;
        *registration = None;
        let account = self.local_account().await?;
        let credential = if account.is_some() {
            self.credentials.load().await?
        } else {
            None
        };
        let revoke_result = match credential {
            Some(credential) if self.self_hosted_account_bound().await? => self.cloud.revoke(&credential.refresh_token).await,
            _ => Ok(()),
        };
        self.credentials.delete().await?;
        *session = None;
        if self
            .store
            .alera_account()
            .await?
            .is_some_and(|a| self.matches_origin(&a))
        {
            self.store.clear_alera_account().await?;
        }
        revoke_result
    }

    pub(crate) async fn delete_account(&self) -> Result<()> {
        let token = self.access_token().await?;
        self.cloud.delete_account(&token).await?;
        self.credentials.delete().await?;
        *self.session.lock().await = None;
        self.store.clear_alera_account().await
    }

    pub(crate) async fn transfer_runtime(&self, target_account_id: &str) -> Result<()> {
        let token = self.access_token().await?;
        self.cloud
            .transfer_runtime(&token, &self.runtime_id, target_account_id)
            .await?;
        self.credentials.delete().await?;
        *self.session.lock().await = None;
        self.store.clear_alera_account().await
    }
}

fn next_relay_key_version(current: i32) -> Result<i32> {
    let next = current
        .checked_add(1)
        .filter(|version| *version <= MAX_RELAY_KEY_VERSION)
        .ok_or_else(|| anyhow!("relay identity key version is exhausted"))?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::{next_relay_key_version, MAX_RELAY_KEY_VERSION};

    #[tokio::test]
    async fn self_hosted_cloud_rejects_old_account_before_reading_or_sending_credentials() {
        use super::AleraAccountService;
        use alera_core::runtime::{LocalAleraAccount, RuntimeStore};
        use chrono::Utc;
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let service = AleraAccountService::with_base_url(dir.path().to_path_buf(), store.clone(), "https://self.example".into()).await.unwrap();
        assert!(service.self_hosted_cloud_configured());
        assert!(!service.self_hosted_account_bound().await.unwrap());
        let mut account = LocalAleraAccount {
            account_id: "old".into(), email: "local@example.test".into(), providers: vec![],
            runtime_id: service.runtime_id().into(), cloud_base_url: "https://api.alera.build".into(),
            signed_in_at: Utc::now(), access_token_expires_at: Utc::now(), push_subscription_count: 0,
        };
        store.set_alera_account(&account).await.unwrap();
        assert!(!service.self_hosted_account_bound().await.unwrap());
        let error = service.access_token().await.unwrap_err().to_string();
        assert!(error.contains("another Cloud endpoint"));
        account.cloud_base_url = "https://self.example:443/".into();
        store.set_alera_account(&account).await.unwrap();
        assert!(service.self_hosted_account_bound().await.unwrap());
        let disabled = AleraAccountService::with_base_url(dir.path().to_path_buf(), store, String::new()).await.unwrap();
        assert!(!disabled.self_hosted_account_bound().await.unwrap());
        assert!(disabled.access_token().await.unwrap_err().to_string().contains("Cloud disabled"));
    }

    #[tokio::test]
    async fn self_hosted_configuration_round_trip_uses_only_bound_loopback_account() {
        use super::{AccessSession, AleraAccountService};
        use super::super::cloud_base_url::PRIVATE_CLOUD_CONSENT_KEY;
        use super::super::credential_store::StoredAccountCredential;
        use alera_core::runtime::{LocalAleraAccount, RuntimeStore};
        use chrono::{Duration, Utc};
        use serde_json::json;
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for method in ["GET", "POST"] {
                let (socket, _) = listener.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                let mut first = String::new();
                socket.read_line(&mut first).await.unwrap();
                assert!(first.starts_with(&format!("{method} /v1/configuration ")));
                let mut length = 0;
                let mut authorized = false;
                loop {
                    let mut header = String::new();
                    assert!(socket.read_line(&mut header).await.unwrap() > 0);
                    if header == "\r\n" { break; }
                    if let Some((name, value)) = header.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse::<usize>().unwrap();
                        }
                        if name.eq_ignore_ascii_case("authorization") {
                            authorized = value.trim() == "Bearer test-local-token";
                        }
                    }
                }
                assert!(authorized);
                let mut body = vec![0; length];
                socket.read_exact(&mut body).await.unwrap();
                if method == "POST" {
                    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                        json!({"document":{"schemaVersion":1,"shared":{},"desktop":{"settings":{"terminal":{"fontSize":16}}},"mobile":{}}}));
                }
                let body = b"{\"revision\":1}";
                let headers = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                socket.get_mut().write_all(headers.as_bytes()).await.unwrap();
                socket.get_mut().write_all(body).await.unwrap();
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let mut service = AleraAccountService::with_base_url(dir.path().to_path_buf(), store.clone(), base.clone()).await.unwrap();
        service.isolate_test_credentials();
        store.set_metadata(PRIVATE_CLOUD_CONSENT_KEY, &base).await.unwrap();
        store.set_alera_account(&LocalAleraAccount {
            account_id: "private".into(), email: "private@example.test".into(), providers: vec![],
            runtime_id: service.runtime_id().into(), cloud_base_url: base,
            signed_in_at: Utc::now(), access_token_expires_at: Utc::now() + Duration::hours(1),
            push_subscription_count: 0,
        }).await.unwrap();
        service.credentials.save(&StoredAccountCredential {
            account_id: Some("private".into()),
            refresh_token: "fixture-only".into(),
            relay_private_key_b64: None,
            relay_key_version: 1,
        }).await.unwrap();
        // Only an isolated fixture credential and synthetic session; no real OS keyring or Cloud.
        *service.session.lock().await = Some(AccessSession {
            token: "test-local-token".into(), expires_at: Utc::now() + Duration::hours(1),
        });
        assert!(service.configuration_request("wrong-account", "head", json!({})).await.is_err());
        assert_eq!(service.configuration_request("private", "head", json!({})).await.unwrap()["revision"], 1);
        assert_eq!(service.configuration_request("private", "publish",
            json!({"document":{"schemaVersion":1,"shared":{},"desktop":{"settings":{"terminal":{"fontSize":16}}},"mobile":{}}})).await.unwrap()["revision"], 1);
        server.await.unwrap();
    }

    #[test]
    fn relay_key_versions_advance_monotonically() {
        assert_eq!(next_relay_key_version(1).unwrap(), 2);
        assert_eq!(
            next_relay_key_version(MAX_RELAY_KEY_VERSION - 1).unwrap(),
            MAX_RELAY_KEY_VERSION
        );
        assert!(next_relay_key_version(MAX_RELAY_KEY_VERSION).is_err());
    }
}
