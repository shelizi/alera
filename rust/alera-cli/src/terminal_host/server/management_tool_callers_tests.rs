use super::super::room_delivery_tests::room;
use crate::management_tool_access::{catalog_for, Caller};
use alera_core::management_acp::ManagementProvider;
use serde_json::json;

#[tokio::test]
async fn a_chat_gets_the_tools_of_what_it_is_now() {
    let mut fixture = room().await;
    let store = fixture.actor.runtime_store.clone();
    let proof = json!({"generation":fixture.generation,"capability":fixture.token});
    let listed = |caller| catalog_for(caller);

    let given = fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.catalog", &proof)
        .await
        .unwrap();
    let kind = fixture
        .actor
        .tool_caller(&fixture.generation)
        .await
        .unwrap();
    assert_eq!(kind, Caller::RoomBot);
    assert_eq!(given, listed(kind));

    let mut call = proof.clone();
    call["tool"] = json!("alera.assign_bot");
    call["arguments"] = json!({"botId":fixture.bot,"text":"x"});
    let refused = fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.call", &call)
        .await;
    assert!(refused.unwrap_err().to_string().contains("Only the lead"));
    assert!(fixture.actor.check_early_tool_use(&call).await.is_err());

    store.save_room_lead(&fixture.bot, false).await.unwrap();
    let given = fixture
        .actor
        .handle_management_mcp_request(2, "managementMcp.catalog", &proof)
        .await
        .unwrap();
    assert_eq!(given, listed(Caller::RoomLead));
    assert!(fixture.actor.check_early_tool_use(&call).await.is_ok());
    store.set_room_lead(None).await.unwrap();
    let kind = fixture.actor.tool_caller(&fixture.generation).await;
    assert_eq!(kind.unwrap(), Caller::RoomBot);

    let plain = uuid::Uuid::new_v4().to_string();
    store
        .create_management_session(&plain, ManagementProvider::Claude, "Plain", true)
        .await
        .unwrap();
    let (generation, token) = fixture.actor.management_agent.test_named_capability(&plain);
    let kind = fixture.actor.tool_caller(&generation).await.unwrap();
    assert_eq!(kind, Caller::Plain);
    for tool in ["alera.list_todos", "alera.ask_user", "alera.get_health"] {
        let call = json!({"generation":generation,"capability":token,"tool":tool,"arguments":{}});
        let refused = fixture.actor.check_early_tool_use(&call).await;
        assert!(refused.is_err(), "{tool}");
    }
    // Without a valid proof the common way refuses it.
    let forged = json!({"generation":generation,"capability":"x","tool":"alera.get_health"});
    assert!(fixture.actor.check_early_tool_use(&forged).await.is_ok());
}
