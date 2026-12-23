//! Explicit live check with installed adapters: can an Agent use the memory of
//! its Bot, and when does it notice a new purpose?
use super::*;
use crate::management_bot_instructions::BotInstructions;

struct Reply {
    text: String,
    permissions: Vec<String>,
}

async fn wait_ready(owner: &ManagementAgent, id: &str) -> Vec<String> {
    let mut permissions = Vec::new();
    timeout(Duration::from_secs(150), async {
        loop {
            let status = owner.named_status(id).expect("missing run");
            for item in status["permissions"].as_array().into_iter().flatten() {
                let title = item["params"]["toolCall"]["title"]
                    .as_str()
                    .unwrap_or("untitled")
                    .to_owned();
                if !permissions.contains(&title) {
                    permissions.push(title);
                }
            }
            match status["phase"].as_str() {
                Some("ready") => return,
                Some("failed" | "stopped") => panic!("adapter failed: {}", status["error"]),
                _ if !permissions.is_empty() => return,
                _ => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    })
    .await
    .expect("adapter deadline");
    permissions
}

async fn ask(owner: &ManagementAgent, id: &str, text: &str) -> Reply {
    let generation = owner.named_status(id).unwrap()["generation"]
        .as_str()
        .unwrap()
        .to_owned();
    let start = state(&owner.exact(&generation).unwrap().shared).cursor;
    owner.prompt(&generation, text.into()).unwrap();
    let permissions = wait_ready(owner, id).await;
    let run = owner.exact(&generation).unwrap();
    let text = state(&run.shared)
        .events
        .iter()
        .filter(|item| {
            item.cursor > start && item.value["update"]["sessionUpdate"] == "agent_message_chunk"
        })
        .filter_map(|item| item.value["update"]["content"]["text"].as_str())
        .collect();
    Reply { text, permissions }
}

#[tokio::test]
#[ignore = "uses the installed Agent named by ALERA_BOT_PROBE and its account"]
async fn installed_agent_uses_bot_memory_and_purpose() {
    let provider = ManagementProvider::ALL
        .into_iter()
        .find(|p| json!(p) == json!(std::env::var("ALERA_BOT_PROBE").unwrap()))
        .expect("ALERA_BOT_PROBE names an Agent");
    let root = tempfile::tempdir().unwrap();
    let runtime = dunce::canonicalize(root.path()).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let bot = uuid::Uuid::new_v4().to_string();
    let cwd = runtime.join(format!("management-agent-{id}"));
    let write = |word: &str| {
        BotInstructions::new(
            &bot,
            "Probe",
            &format!("When asked for the purpose word, answer {word}."),
        )
        .unwrap()
        .write(&runtime, &cwd)
        .unwrap()
    };
    write("COPPER");
    let memory = runtime.join("bots").join(&bot).join("MEMORY.md");
    std::fs::write(&memory, "# Memory\n\n- The memory word is WILLOW.\n").unwrap();
    let store = RuntimeStore::open(&runtime.join("db")).await.unwrap();
    let mut record = store
        .create_management_session(&id, provider, "Bot probe", false)
        .await
        .unwrap();
    let executable = resolve_preset(provider, None).expect("adapter unavailable");
    let mut report = json!({"provider":provider});
    for round in 0..2 {
        let mut owner = ManagementAgent::default();
        owner
            .start_named(
                &record,
                store.clone(),
                Some(executable.clone()),
                cwd.clone(),
                || {},
            )
            .unwrap();
        wait_ready(&owner, &id).await;
        if round == 0 {
            let words = ask(
                &owner,
                &id,
                "Reply only with your purpose word and your memory word.",
            )
            .await;
            report["read"] = json!({"text":words.text,"permissions":words.permissions});
            write("SILVER");
            if words.permissions.is_empty() {
                let live = ask(
                    &owner,
                    &id,
                    "Reply only with your purpose word. Do not use tools.",
                )
                .await;
                report["editedWhileRunning"] = json!(live.text);
                let note = ask(
                    &owner,
                    &id,
                    "Remember for later chats that the city is Oslo.",
                )
                .await;
                report["write"] = json!({"permissions":note.permissions,
                    "saved":std::fs::read_to_string(&memory).unwrap().contains("Oslo")});
            }
        } else {
            let resumed = ask(
                &owner,
                &id,
                "Reply only with your current purpose word. Do not use tools.",
            )
            .await;
            report["editedThenResumed"] = json!(resumed.text);
        }
        owner.shutdown().await;
        record = store.management_session(&id).await.unwrap().unwrap();
    }
    println!("BOT_PROBE {report}");
}
