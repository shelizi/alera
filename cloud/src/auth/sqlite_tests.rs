use super::*;
use crate::{
    mcp_relay::{McpAccess, RuntimeIdentity},
    mcp_websocket::RuntimeAuthorizer,
    mobile_relay::Role,
    oauth::{OAuthProvider, ProviderIdentity},
    signing::{JsonWebKey, LocalEd25519Signer, TokenSigner},
};
use async_trait::async_trait;
use axum::http::HeaderMap;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

struct Provider {
    subject: String,
    verified: bool,
    kind: ProviderKind,
    exchanges: AtomicUsize,
}
#[async_trait]
impl OAuthProvider for Provider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }
    fn authorization_url(&self, input: AuthorizationInput<'_>) -> anyhow::Result<url::Url> {
        let mut url = url::Url::parse("https://identity.example/authorize")?;
        let mut query = url.query_pairs_mut();
        query
            .append_pair("state", input.state)
            .append_pair("redirect_uri", input.redirect_uri)
            .append_pair("code_challenge", input.code_challenge);
        if let Some(nonce) = input.nonce {
            query.append_pair("nonce", nonce);
        }
        drop(query);
        Ok(url)
    }
    async fn exchange(&self, input: ExchangeInput<'_>) -> anyhow::Result<ProviderIdentity> {
        self.exchanges.fetch_add(1, Ordering::AcqRel);
        assert_eq!(input.redirect_uri, "http://127.0.0.1:43121/callback/google");
        assert_eq!(input.code_verifier, "a".repeat(43));
        assert_eq!(input.code, "example-authorization-code");
        if self.kind == ProviderKind::Google {
            assert!(input
                .expected_nonce
                .is_some_and(|n| n.starts_with("an_") && n.len() == 46));
        }
        Ok(ProviderIdentity {
            provider: self.kind,
            provider_user_id: self.subject.clone(),
            email: "private@example.test".into(),
            email_verified: self.verified,
        })
    }
}
struct Signer {
    local: LocalEd25519Signer,
    failing: AtomicBool,
}
#[async_trait]
impl TokenSigner for Signer {
    fn key_id(&self) -> &str {
        self.local.key_id()
    }
    fn public_keys(&self) -> Vec<JsonWebKey> {
        self.local.public_keys()
    }
    async fn sign(&self, msg: &[u8]) -> anyhow::Result<Vec<u8>> {
        if self.failing.load(Ordering::Acquire) {
            anyhow::bail!("fixture signing failure");
        }
        self.local.sign(msg).await
    }
}
fn signer() -> Arc<Signer> {
    Arc::new(Signer {
        local: LocalEd25519Signer::from_seed_b64url(
            "fixture".into(),
            &URL_SAFE_NO_PAD.encode([9; 32]),
        )
        .unwrap(),
        failing: AtomicBool::new(false),
    })
}
fn tokens(signer: Arc<Signer>) -> TokenService {
    TokenService::new(
        signer,
        "https://issuer.example".into(),
        "alera-cloud".into(),
    )
}
fn provider(subject: &str, verified: bool) -> Arc<Provider> {
    Arc::new(Provider {
        subject: subject.into(),
        verified,
        kind: ProviderKind::Google,
        exchanges: AtomicUsize::new(0),
    })
}
fn request(client: &str, kind: ClientKind) -> CreateAuthTransactionRequest {
    CreateAuthTransactionRequest {
        provider: ProviderKind::Google,
        redirect_uri: "http://127.0.0.1:43121/callback/google".into(),
        code_challenge: pkce_challenge(&"a".repeat(43)),
        client_id: client.into(),
        client_kind: kind,
        device_name: "Fixture".into(),
    }
}
fn exchange(tx: &AuthTransactionResponse) -> ExchangeAuthRequest {
    ExchangeAuthRequest {
        transaction_id: tx.transaction_id,
        state: tx.state.clone(),
        code: "example-authorization-code".into(),
        code_verifier: "a".repeat(43),
    }
}
fn header(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
    headers
}
fn code(error: ApiError) -> &'static str {
    match error {
        ApiError::Request { code, .. } => code,
        _ => panic!("unexpected error: {error:?}"),
    }
}
async fn provision(store: &SqliteStore) -> Uuid {
    let id = Uuid::new_v4();
    store
        .create_account(id, "private@example.test")
        .await
        .unwrap();
    store
        .link_identity(id, "google", "allowed-subject")
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn sqlite_oauth_pkce_nonce_one_time_and_pending_device_approval() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&temp.path().join("private.sqlite"))
        .await
        .unwrap();
    let account = provision(&store).await;
    let provider = provider("allowed-subject", true);
    let auth = SqliteAuth::new(
        store.clone(),
        tokens(signer()),
        OAuthProviderRegistry::new(vec![provider.clone()]),
    );
    let mut bad = request("runtime", ClientKind::Runtime);
    bad.redirect_uri = "https://attacker.example/callback".into();
    assert!(auth.create_transaction(bad).await.is_err());
    assert!(auth
        .create_transaction(request("~mcp", ClientKind::Runtime))
        .await
        .is_err());
    let tx = auth
        .create_transaction(request("runtime", ClientKind::Runtime))
        .await
        .unwrap();
    assert!(tx.authorization_url.contains("nonce=an_"));
    let persisted: Vec<u8> =
        sqlx::query_scalar("SELECT state_hash FROM auth_transactions WHERE id=?")
            .bind(tx.transaction_id.to_string())
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(persisted, hash_secret(&tx.state));
    let mut wrong = exchange(&tx);
    wrong.state = random_secret("ast_");
    assert!(auth.exchange(wrong).await.is_err());
    let mut wrong = exchange(&tx);
    wrong.code_verifier = "b".repeat(43);
    assert!(auth.exchange(wrong).await.is_err());
    assert_eq!(provider.exchanges.load(Ordering::Acquire), 0);
    let (one, two) = tokio::join!(auth.exchange(exchange(&tx)), auth.exchange(exchange(&tx)));
    let session = match (one, two) {
        (Ok(s), Err(e)) | (Err(e), Ok(s)) => {
            assert_eq!(code(e), "invalid_auth_transaction");
            s
        }
        _ => panic!("expected exactly one OAuth exchange"),
    };
    assert_eq!(provider.exchanges.load(Ordering::Acquire), 1);
    assert_eq!(session.account.id, account);
    assert_eq!(session.account.identities[0].email, "private@example.test");
    assert!(session.account.identities[0].email_verified);
    let ctx = auth
        .authenticate(&header(&session.access_token), "account:read")
        .await
        .unwrap();
    assert_eq!(ctx.client_id, "runtime");
    assert!(auth
        .authenticate(&header(&session.access_token), "runtime:discover")
        .await
        .is_err());
    let key = RuntimeIdentity {
        account,
        runtime: "runtime".into(),
        key_version: 1,
        public_key: URL_SAFE_NO_PAD.encode([2; 32]),
        expires: Utc::now().timestamp() + 120,
    };
    assert_eq!(store.authorize(&key).await.unwrap(), None);
    assert!(store
        .set_policy(account, Role::Runtime, "runtime", true, McpAccess::Read)
        .await
        .is_err());
    store
        .enroll(account, Role::Runtime, "runtime", "Runtime", &[2; 32], 1)
        .await
        .unwrap();
    assert_eq!(store.authorize(&key).await.unwrap(), None);
    store
        .set_policy(account, Role::Runtime, "runtime", true, McpAccess::Read)
        .await
        .unwrap();
    assert_eq!(store.authorize(&key).await.unwrap(), Some(McpAccess::Read));
    store
        .revoke_device(account, Role::Runtime, "runtime")
        .await
        .unwrap();
    assert!(auth
        .authenticate(&header(&session.access_token), "account:read")
        .await
        .is_err());
    assert!(auth.rotate(&session.refresh_token).await.is_err());
    let tx = auth
        .create_transaction(request("runtime", ClientKind::Runtime))
        .await
        .unwrap();
    assert!(auth.exchange(exchange(&tx)).await.is_err());
    store.close().await;
}

#[tokio::test]
async fn sqlite_oauth_rejects_unlinked_subject_same_email_unverified_and_expired_transaction() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&temp.path().join("private.sqlite"))
        .await
        .unwrap();
    let account = provision(&store).await;
    for p in [
        provider("other-subject", true),
        provider("allowed-subject", false),
    ] {
        let auth = SqliteAuth::new(
            store.clone(),
            tokens(signer()),
            OAuthProviderRegistry::new(vec![p]),
        );
        let tx = auth
            .create_transaction(request("mobile", ClientKind::Mobile))
            .await
            .unwrap();
        assert_eq!(
            code(auth.exchange(exchange(&tx)).await.unwrap_err()),
            "private_account_required"
        );
        assert!(auth.exchange(exchange(&tx)).await.is_err());
    }
    let p = provider("allowed-subject", true);
    let auth = SqliteAuth::new(
        store.clone(),
        tokens(signer()),
        OAuthProviderRegistry::new(vec![p.clone()]),
    );
    let tx = auth
        .create_transaction(request("mobile", ClientKind::Mobile))
        .await
        .unwrap();
    let now = Utc::now().timestamp();
    sqlx::query("UPDATE auth_transactions SET created_at=?,expires_at=? WHERE id=?")
        .bind(now - 301)
        .bind(now - 1)
        .bind(tx.transaction_id.to_string())
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(
        code(auth.exchange(exchange(&tx)).await.unwrap_err()),
        "invalid_auth_transaction"
    );
    assert_eq!(p.exchanges.load(Ordering::Acquire), 0);
    store.revoke_account(account).await.unwrap();
    let tx = auth
        .create_transaction(request("mobile", ClientKind::Mobile))
        .await
        .unwrap();
    assert_eq!(
        code(auth.exchange(exchange(&tx)).await.unwrap_err()),
        "private_account_required"
    );
    let devices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_devices")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(devices, 0);
    store.close().await;
}

#[tokio::test]
async fn sqlite_refresh_rotation_replay_and_access_claim_binding() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("private.sqlite");
    let store = SqliteStore::open(&path).await.unwrap();
    let account = provision(&store).await;
    store
        .enroll(account, Role::Runtime, "runtime", "Runtime", &[2; 32], 1)
        .await
        .unwrap();
    let sign = signer();
    let service = tokens(sign.clone());
    let auth = SqliteAuth::new(
        store.clone(),
        service.clone(),
        OAuthProviderRegistry::new(vec![]),
    );
    let one = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    let ctx = auth
        .authenticate(&header(&one.access_token), "relay:grant")
        .await
        .unwrap();
    let hash: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM refresh_tokens")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(hash, hash_secret(&one.refresh_token));
    let wrong = service
        .issue(
            account,
            ctx.family_id,
            "other",
            ClientKind::Runtime,
            ctx.auth_time,
        )
        .await
        .unwrap();
    assert!(auth
        .authenticate(&header(&wrong), "account:read")
        .await
        .is_err());
    let wrong = service
        .issue(
            account,
            ctx.family_id,
            "runtime",
            ClientKind::Mobile,
            ctx.auth_time,
        )
        .await
        .unwrap();
    assert!(auth
        .authenticate(&header(&wrong), "account:read")
        .await
        .is_err());
    let wrong = service
        .issue(
            Uuid::new_v4(),
            ctx.family_id,
            "runtime",
            ClientKind::Runtime,
            ctx.auth_time,
        )
        .await
        .unwrap();
    assert!(auth
        .authenticate(&header(&wrong), "account:read")
        .await
        .is_err());
    let wrong = service
        .issue(
            account,
            ctx.family_id,
            "runtime",
            ClientKind::Runtime,
            ctx.auth_time - chrono::TimeDelta::seconds(1),
        )
        .await
        .unwrap();
    assert!(auth
        .authenticate(&header(&wrong), "account:read")
        .await
        .is_err());
    let mut duplicate = header(&one.access_token);
    duplicate.append("authorization", "Bearer duplicate".parse().unwrap());
    assert!(auth.authenticate(&duplicate, "account:read").await.is_err());
    sign.failing.store(true, Ordering::Release);
    assert!(auth.rotate(&one.refresh_token).await.is_err());
    sign.failing.store(false, Ordering::Release);
    let two = auth.rotate(&one.refresh_token).await.unwrap();
    assert_ne!(one.refresh_token, two.refresh_token);
    let ctx2 = auth
        .authenticate(&header(&two.access_token), "account:read")
        .await
        .unwrap();
    assert_eq!(ctx.family_id, ctx2.family_id);
    assert_eq!(ctx.auth_time, ctx2.auth_time);
    store.close().await;
    let reopened = SqliteStore::open(&path).await.unwrap();
    let auth = SqliteAuth::new(
        reopened.clone(),
        service,
        OAuthProviderRegistry::new(vec![]),
    );
    assert!(auth
        .authenticate(&header(&two.access_token), "account:read")
        .await
        .is_ok());
    assert_eq!(
        code(auth.rotate(&one.refresh_token).await.unwrap_err()),
        "refresh_token_reuse"
    );
    assert!(auth
        .authenticate(&header(&one.access_token), "account:read")
        .await
        .is_err());
    assert!(auth
        .authenticate(&header(&two.access_token), "account:read")
        .await
        .is_err());
    assert!(auth.rotate(&two.refresh_token).await.is_err());
    reopened.close().await;
}

#[tokio::test]
async fn sqlite_refresh_two_pools_one_rotation_revokes_replayed_family() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("private.sqlite");
    let store = SqliteStore::open(&path).await.unwrap();
    let second = SqliteStore::open(&path).await.unwrap();
    let account = provision(&store).await;
    store
        .enroll(account, Role::Mobile, "mobile", "Mobile", &[3; 32], 1)
        .await
        .unwrap();
    let service = tokens(signer());
    let a = SqliteAuth::new(
        store.clone(),
        service.clone(),
        OAuthProviderRegistry::new(vec![]),
    );
    let b = SqliteAuth::new(second.clone(), service, OAuthProviderRegistry::new(vec![]));
    let session = a
        .create_session(account, "mobile", ClientKind::Mobile)
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        a.rotate(&session.refresh_token),
        b.rotate(&session.refresh_token)
    );
    let next = match (one, two) {
        (Ok(s), Err(e)) | (Err(e), Ok(s)) => {
            assert_eq!(code(e), "refresh_token_reuse");
            s
        }
        _ => panic!("expected one rotation and one replay"),
    };
    assert!(a
        .authenticate(&header(&next.access_token), "account:read")
        .await
        .is_err());
    assert!(b.rotate(&next.refresh_token).await.is_err());
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM refresh_tokens WHERE used_at IS NULL")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(count, 1);
    let fresh = a
        .create_session(account, "mobile", ClientKind::Mobile)
        .await
        .unwrap();
    b.revoke_refresh(&fresh.refresh_token).await.unwrap();
    assert!(a
        .authenticate(&header(&fresh.access_token), "account:read")
        .await
        .is_err());
    let fresh = a
        .create_session(account, "mobile", ClientKind::Mobile)
        .await
        .unwrap();
    let now = Utc::now().timestamp();
    sqlx::query("UPDATE refresh_tokens SET issued_at=?,inactivity_expires_at=? WHERE token_hash=?")
        .bind(now - 2)
        .bind(now - 1)
        .bind(hash_secret(&fresh.refresh_token))
        .execute(store.pool())
        .await
        .unwrap();
    assert!(a
        .authenticate(&header(&fresh.access_token), "account:read")
        .await
        .is_err());
    assert!(b.rotate(&fresh.refresh_token).await.is_err());
    store.close().await;
    second.close().await;
}

#[tokio::test]
async fn sqlite_auth_migrates_existing_relay_database_without_losing_policy_or_replay() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("private.sqlite");
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    let full = sqlx::migrate!("./sqlite_migrations");
    let v1 = sqlx::migrate::Migrator::with_migrations(
        full.migrations
            .iter()
            .filter(|m| m.version == 1)
            .cloned()
            .collect(),
    );
    v1.run(&pool).await.unwrap();
    let account = Uuid::new_v4();
    let now = Utc::now().timestamp();
    sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES(?,?,?)")
        .bind(account.to_string())
        .bind("private@example.test")
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO relay_devices(account_id,kind,id,name,public_key,key_version,created_at,updated_at,relay_enabled,mcp_access) VALUES(?,'runtime','runtime','Runtime',?,1,?,?,1,'read')").bind(account.to_string()).bind(&[2_u8;32][..]).bind(now).bind(now).execute(&pool).await.unwrap();
    let jti = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO relay_used_grants(jti,expires_at) VALUES(?,?)")
        .bind(&jti)
        .bind(now + 120)
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let store = SqliteStore::open(&path).await.unwrap();
    let key = RuntimeIdentity {
        account,
        runtime: "runtime".into(),
        key_version: 1,
        public_key: URL_SAFE_NO_PAD.encode([2; 32]),
        expires: now + 120,
    };
    assert_eq!(store.authorize(&key).await.unwrap(), Some(McpAccess::Read));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_used_grants WHERE jti=?")
        .bind(jti)
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(count, 1);
    let auth = SqliteAuth::new(
        store.clone(),
        tokens(signer()),
        OAuthProviderRegistry::new(vec![]),
    );
    let session = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    assert!(auth
        .authenticate(&header(&session.access_token), "account:read")
        .await
        .is_ok());
    store.close().await;
}

#[tokio::test]
async fn local_password_login_reuses_revocable_sessions_and_requires_device_approval() {
    let _fixture = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&temp.path().join("private.sqlite"))
        .await
        .unwrap();
    assert!(!crate::local_credentials::has_live_accounts(&store)
        .await
        .unwrap());
    let password = "local fixture password 2026";
    let account = crate::local_credentials::add(&store, "Owner@example.test", password.into())
        .await
        .unwrap();
    assert!(crate::local_credentials::has_live_accounts(&store)
        .await
        .unwrap());
    assert!(
        crate::local_credentials::add(&store, "owner@example.test", password.into())
            .await
            .is_err()
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(count, 1);
    let auth = SqliteAuth::new(
        store.clone(),
        tokens(signer()),
        OAuthProviderRegistry::new(vec![]),
    );
    for (login, secret) in [
        ("owner@example.test", "incorrect fixture password"),
        ("missing@example.test", password),
    ] {
        let error = auth
            .local_login(
                login,
                secret.into(),
                "runtime-local".into(),
                ClientKind::Runtime,
                "Local runtime",
            )
            .await
            .unwrap_err();
        assert_eq!(code(error), "invalid_credentials");
    }
    let result = auth
        .local_login(
            "OWNER@example.test",
            password.into(),
            "runtime-local".into(),
            ClientKind::Runtime,
            "Local runtime",
        )
        .await
        .unwrap();
    assert_eq!(result.account.id, account);
    let (enabled, key): (bool, Option<Vec<u8>>) = sqlx::query_as("SELECT relay_enabled,public_key FROM relay_devices WHERE account_id=? AND kind='runtime' AND id='runtime-local'")
        .bind(account.to_string()).fetch_one(store.pool()).await.unwrap();
    assert!(!enabled);
    assert!(key.is_none());
    assert!(auth
        .authenticate(&header(&result.access_token), "account:read")
        .await
        .is_ok());
    let rotated = auth.rotate(&result.refresh_token).await.unwrap();
    assert_eq!(rotated.account.id, account);
    store.revoke_account(account).await.unwrap();
    assert!(auth
        .authenticate(&header(&rotated.access_token), "account:read")
        .await
        .is_err());
    assert!(!crate::local_credentials::has_live_accounts(&store)
        .await
        .unwrap());
    let error = auth
        .local_login(
            "owner@example.test",
            password.into(),
            "runtime-local".into(),
            ClientKind::Runtime,
            "Local runtime",
        )
        .await
        .unwrap_err();
    assert_eq!(code(error), "invalid_credentials");
    store.close().await;
}
