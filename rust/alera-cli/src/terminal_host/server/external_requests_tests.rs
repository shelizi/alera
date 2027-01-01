use std::collections::HashMap;

use super::*;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};

#[tokio::test]
async fn access_starts_off_and_only_the_desktop_app_changes_it() {
    let directory = tempfile::tempdir().unwrap();
    let (local, _local_frames) = ClientHandle::test_channels();
    let (phone, _phone_frames) = ClientHandle::test_channels();
    let mut phone = local_client(phone);
    phone.kind = ClientKind::Mobile;
    let mut actor = test_actor(
        &directory,
        HashMap::from([(1, local_client(local)), (2, phone)]),
        HashMap::new(),
    )
    .await;
    let view = actor.external_view(true).await.unwrap();
    assert_eq!(view["enabled"], false);
    assert_eq!(view["projects"], json!([]));
    let set = json!({"expectedRevision":0,"enabled":true,"projects":[],"denyGlobs":[]});
    assert!(actor
        .handle_external_request(2, 1, "external.setAccess", &set)
        .await
        .is_err());
    assert!(
        !actor
            .runtime_store
            .external_settings()
            .await
            .unwrap()
            .enabled
    );
    let unknown = json!({"expectedRevision":0,"enabled":true,"projects":[],
        "denyGlobs":[],"more":1});
    assert!(actor
        .handle_external_request(1, 2, "external.setAccess", &unknown)
        .await
        .is_err());
}
