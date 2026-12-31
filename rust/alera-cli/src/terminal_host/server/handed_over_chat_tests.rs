use super::super::room_handoff::tests::Handing;
use super::*;

fn said(text: &str) -> Value {
    json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}})
}

async fn read(handing: &mut Handing, arguments: Value) -> Result<Value, String> {
    let actor = &mut handing.fixture.actor;
    actor
        .management_agent
        .test_begin_action_turn(&handing.fixture.generation);
    let request = json!({"generation":handing.fixture.generation,
        "capability":handing.fixture.token,"tool":"alera.read_handed_over_chat",
        "arguments":arguments});
    let answer = actor
        .handle_management_mcp_request(2, "managementMcp.call", &request)
        .await;
    answer.map_err(|error| error.to_string())
}

#[tokio::test]
async fn the_lead_reads_that_conversation_also_what_is_added_later() {
    let mut handing = Handing::new().await;
    handing
        .save(
            1,
            vec![
                json!({"kind":"userPrompt","text":"Why is it slow?"}),
                said("My key is sk-abcd"),
                said("efgh12345678."),
                json!({"kind":"update","update":{"sessionUpdate":"tool_call","title":"Read a.txt","rawOutput":"private"}}),
                said("The disk."),
                json!({"kind":"promptFinished","stopReason":"end_turn"}),
            ],
        )
        .await;
    handing.write("Give it to the lead");
    let given = handing.hand("x").await.unwrap();
    let link = given["link"].clone();

    let first = read(&mut handing, json!({"message":link})).await.unwrap();
    let who = first["entries"].as_array().unwrap().iter();
    let who: Vec<_> = who.map(|entry| entry["who"].as_str().unwrap()).collect();
    assert_eq!(who, ["user", "agent", "tool", "agent"]);
    assert_eq!(first["entries"][1]["text"], "My key is [redacted].");
    assert!(!first.to_string().contains("private"));
    assert_eq!(first["olderCursor"], Value::Null);

    handing
        .save(7, vec![json!({"kind":"userPrompt","text":"And also this"})])
        .await;
    let more = json!({"message":link,"after":first["newerCursor"]});
    let more = read(&mut handing, more).await.unwrap();
    assert_eq!(more["entries"].as_array().unwrap().len(), 1);
    assert_eq!(more["entries"][0]["text"], "And also this");
}

#[tokio::test]
async fn nothing_else_can_be_read() {
    let mut handing = Handing::new().await;
    let unknown = uuid::Uuid::new_v4().to_string();
    let refused = read(&mut handing, json!({"message":unknown})).await;
    assert!(refused.unwrap_err().contains("handed no conversation over"));
    handing.write("Give it to the lead");
    let given = handing.hand("x").await.unwrap();
    let own = json!({"message":given["link"]});
    let refused = handing.use_tool("alera.read_handed_over_chat", own).await;
    assert!(refused.unwrap_err().contains("Only the lead"));
}

#[test]
fn secrets_are_hidden_and_the_rest_stays_as_written() {
    let text = "a\n  commit 2807512df4404f4da575f5763d2e0bfc12345678\nend";
    assert_eq!(without_secrets(text), text);
    let proof = "0123456789abcdef".repeat(4);
    for secret in [
        "ghp_abcdefghijkl",
        "github_pat_abcdefghijkl",
        &proof,
        "-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----",
    ] {
        let hidden = without_secrets(&format!("x {secret}\ny"));
        assert_eq!(hidden, "x [redacted]\ny");
    }
    let url = without_secrets("https://me:pass1234@host/x");
    assert_eq!(url, "https://[redacted]@host/x");
}
