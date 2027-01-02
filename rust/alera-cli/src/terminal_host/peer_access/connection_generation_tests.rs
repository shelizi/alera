use super::*;
use alera_core::runtime::RuntimeStore;

#[tokio::test]
async fn a_connection_ends_when_its_server_is_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let service = AleraAccountService::new(dir.path().into(), store)
        .await
        .unwrap();
    let key = "generation-test-key";
    PeerConnection::fake("account", key, std::sync::Arc::new(|_, _| Ok(json!({}))));
    let mut peer = PeerConnection::open(&service, "there", Some(key))
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(peer.request("peer.hello", json!({})).await.is_ok());

    service.relay.end();
    service.relay.reopen();
    let refused = peer.request("peer.file", json!({})).await;
    assert!(matches!(refused, Err(PeerError::RelayChanged)));

    service.relay.retire();
    let reopened = PeerConnection::open(&service, "there", Some(key)).await;
    assert!(matches!(reopened, Err(PeerError::RelayChanged)));
}
