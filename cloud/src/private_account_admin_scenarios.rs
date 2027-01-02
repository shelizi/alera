//! Account administration over the real HTTP surface and the store both private
//! engines implement. Both engines include this file.
use super::*;
use crate::account_admin::{AccountAdminRepository, AdminAction};

const PASSWORD: &str = "member password 123";

impl Fixture {
    async fn member(&self, email: &str) -> Uuid {
        let _serialized = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
        crate::local_credentials::add(&self.store, email, PASSWORD.into())
            .await
            .unwrap()
    }
    async fn admin_list(&self, token: &str) -> (u16, Value) {
        self.read(token, "/v1/account/admin/accounts").await
    }
    async fn admin_change(&self, token: &str, account: Uuid, action: &str) -> (u16, String) {
        let response = self
            .post(
                "/v1/account/admin/change",
                json!({"accountId":account,"action":action}),
                Some(token),
            )
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap_or_default();
        (status, body["error"]["code"].as_str().unwrap_or("").into())
    }
    async fn admin_count(&self) -> usize {
        self.store.admin_ids().await.unwrap().len()
    }
}

pub(super) async fn administrators_are_named_by_the_operator_and_lose_it_at_once(f: Fixture) {
    let owner = f.approved("web-browser", "mobile", Role::Mobile, 1).await;
    let (status, body) = f.admin_list(&owner.token).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "admin_required");
    assert_eq!(f.admin_count().await, 0);
    let member = f.member("member@example.test").await;
    assert_eq!(
        f.admin_change(&owner.token, member, "remove").await,
        (403, "admin_required".into())
    );

    f.store
        .change_account(None, f.account, AdminAction::GrantAdmin)
        .await
        .unwrap();
    // The token was issued before: the server reads the database, not it.
    let (status, body) = f.admin_list(&owner.token).await;
    assert_eq!(status, 200);
    assert_eq!(body["passwordRequired"], false);
    assert_eq!(body["accounts"].as_array().unwrap().len(), 2);
    let own = body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["accountId"] == f.account.to_string())
        .unwrap();
    assert_eq!(own["current"], true);
    assert_eq!(own["admin"], true);
    assert_eq!(own["devices"][0]["name"], "web-browser");
    assert!(own.get("document").is_none());

    assert_eq!(
        f.admin_change(&owner.token, f.account, "remove").await,
        (409, "cannot_remove_own_account".into())
    );
    assert_eq!(
        f.admin_change(&owner.token, f.account, "revokeAdmin").await,
        (409, "last_administrator".into())
    );
    assert_eq!(
        f.admin_change(&owner.token, member, "grantAdmin").await,
        (204, String::new())
    );
    f.store
        .change_account(None, f.account, AdminAction::RevokeAdmin)
        .await
        .unwrap();
    assert_eq!(f.admin_list(&owner.token).await.0, 403);
}

pub(super) async fn an_administrator_removes_another_account(f: Fixture) {
    let owner = f.approved("web-browser", "mobile", Role::Mobile, 1).await;
    f.store
        .change_account(None, f.account, AdminAction::GrantAdmin)
        .await
        .unwrap();
    let member = f.member("member@example.test").await;
    assert_eq!(
        f.admin_change(&owner.token, member, "remove").await,
        (204, String::new())
    );
    let (_, body) = f.admin_list(&owner.token).await;
    assert_eq!(body["accounts"].as_array().unwrap().len(), 1);
}

pub(super) async fn two_changes_cannot_leave_no_administrator(f: Fixture) {
    let member = f.member("member@example.test").await;
    for account in [f.account, member] {
        f.store
            .change_account(None, account, AdminAction::GrantAdmin)
            .await
            .unwrap();
    }
    let (first, second) = tokio::join!(
        f.store
            .change_account(None, f.account, AdminAction::RevokeAdmin),
        f.store.change_account(None, member, AdminAction::Remove),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert_eq!(f.admin_count().await, 1);
}

/// An account with a password of this server proves it again for each change.
pub(super) async fn a_password_account_repeats_its_password(f: Fixture) {
    let admin = f.member("admin@example.test").await;
    let member = f.member("member@example.test").await;
    let serialized = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let response = f
        .post(
            "/v1/auth/local/login",
            json!({"login":"admin@example.test","password":PASSWORD,"clientId":"admin-web",
                "clientKind":"mobile","deviceName":"admin-web"}),
            None,
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let session: Value = response.json().await.unwrap();
    let token = session["accessToken"].as_str().unwrap();
    assert_eq!(
        f.key(token, devices::public(&devices::private(5)), 1)
            .await
            .status(),
        200
    );
    f.store
        .set_policy(admin, Role::Mobile, "admin-web", true, McpAccess::Off)
        .await
        .unwrap();
    f.store
        .change_account(None, admin, AdminAction::GrantAdmin)
        .await
        .unwrap();
    assert_eq!(f.admin_list(token).await.1["passwordRequired"], true);
    for (password, expected) in [
        (None, 403),
        (Some("not the password 1"), 403),
        (Some(PASSWORD), 204),
    ] {
        let mut body = json!({"accountId":member,"action":"grantAdmin"});
        if let Some(password) = password {
            body["password"] = json!(password);
        }
        let response = f
            .post("/v1/account/admin/change", body, Some(token))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
    drop(serialized);
    assert_eq!(f.admin_count().await, 2);
}
