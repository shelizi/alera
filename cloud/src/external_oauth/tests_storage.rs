//! What the flow tests need from each storage engine.
use super::*;
use crate::{
    mobile_relay::Role, private_postgres_store::PrivatePostgresStore, sqlite_store::SqliteStore,
};
use axum::Router;
use url::Url;

#[async_trait::async_trait]
pub(super) trait TestStore: OAuthStore + Clone + 'static {
    fn app(&self, tokens: TokenService, relay: Url, external: Option<ExternalSettings>) -> Router;
    /// Enrolls the computer if needed and sets what it allows.
    async fn device(&self, account: Uuid, id: &str, access: McpAccess);
    async fn remove_device(&self, account: Uuid, id: &str);
}

macro_rules! test_store {
    ($store:ty, $api:ident) => {
        #[async_trait::async_trait]
        impl TestStore for $store {
            fn app(
                &self,
                tokens: TokenService,
                relay: Url,
                external: Option<ExternalSettings>,
            ) -> Router {
                crate::$api::router(
                    self.clone(),
                    tokens,
                    OAuthProviderRegistry::new(vec![]),
                    relay,
                    false,
                    crate::mcp_websocket::RelayMonitor::new(4),
                    external,
                )
                .unwrap()
            }
            async fn device(&self, account: Uuid, id: &str, access: McpAccess) {
                // Fails for a computer that already has a key, which is fine.
                let _ = self
                    .enroll(account, Role::Runtime, id, "PC", &[2; 32], 1)
                    .await;
                self.set_policy(account, Role::Runtime, id, true, access)
                    .await
                    .unwrap();
            }
            async fn remove_device(&self, account: Uuid, id: &str) {
                self.revoke_device(account, Role::Runtime, id)
                    .await
                    .unwrap();
            }
        }
    };
}

test_store!(SqliteStore, sqlite_api);
test_store!(PrivatePostgresStore, private_postgres_api);

pub(super) async fn postgres(database: &str) -> PrivatePostgresStore {
    let mut url = Url::parse(
        &std::env::var("PRIVATE_TEST_DATABASE_URL").expect("isolated private test database URL"),
    )
    .unwrap();
    url.set_path(database);
    PrivatePostgresStore::init(url.as_str()).await.unwrap()
}
