//! Explicit live check with installed adapters: can an Agent use the memory of
//! its Bot, and when does it notice a new purpose?
use super::*;
use crate::management_bot_instructions::{conversation_folder, BotInstructions};

/// The connection a new conversation gets, or the adapter when
/// `ALERA_BOT_PROBE_ADAPTER` is set.
fn chosen_adapter(provider: ManagementProvider) -> Option<PathBuf> {
    std::env::var_os("ALERA_BOT_PROBE_ADAPTER")
        .map(|_| resolve_preset(provider, None, &std::env::var_os("PATH").unwrap()).expect("adapter unavailable"))
}

/// A red square.
const RED: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAS0lEQVR42u3PQQkAAAgAsetfWiP4FgYrsKZeS0BAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEDgsqnc8OJg6Ln3AAAAAElFTkSuQmCC";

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

async fn ask_with(
    owner: &ManagementAgent,
    id: &str,
    text: &str,
    folder: &Path,
    files: Value,
) -> Reply {
    let files = attachments::resolve(folder, id, &files, true).unwrap();
    let generation = owner.named_status(id).unwrap()["generation"]
        .as_str()
        .unwrap()
        .to_owned();
    let start = state(&owner.exact(&generation).unwrap().shared).cursor;
    owner.prompt_with(&generation, text.into(), files, None).unwrap();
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

async fn ask(owner: &ManagementAgent, id: &str, text: &str) -> Reply {
    ask_with(owner, id, text, Path::new(""), Value::Null).await
}

#[tokio::test]
#[ignore = "uses the installed Agent named by ALERA_BOT_PROBE and its account"]
async fn installed_agent_uses_bot_memory_and_purpose() {
    let provider = ManagementProvider::ALL
        .into_iter()
        .find(|p| json!(p) == json!(std::env::var("ALERA_BOT_PROBE").unwrap()))
        .expect("ALERA_BOT_PROBE names an Agent");
    // A sandbox may allow the system's temporary folder, unlike a real runtime.
    let root = tempfile::tempdir_in(std::env::var("ALERA_BOT_PROBE_ROOT").unwrap()).unwrap();
    let runtime = dunce::canonicalize(root.path()).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let bot = uuid::Uuid::new_v4().to_string();
    let write = |word: &str, unused: bool| {
        BotInstructions::new(
            &bot,
            "Probe",
            &format!("When asked for the purpose word, answer {word}."),
        )
        .unwrap()
        .write(&runtime, &id, unused)
        .unwrap()
    };
    write("COPPER", true);
    let memory = runtime.join("bots").join(&bot).join("MEMORY.md");
    std::fs::write(&memory, "# Memory\n\n- The memory word is WILLOW.\n").unwrap();
    let store = RuntimeStore::open(&runtime.join("db")).await.unwrap();
    let mut record = store
        .create_management_session(&id, provider, "Bot probe", false)
        .await
        .unwrap();
    let executable = chosen_adapter(provider);
    let mut report = json!({"provider":provider,"connection":null,"modes":[null,null]});
    for round in 0..2 {
        let mut owner = ManagementAgent::default();
        owner
            .start_named(
                &record,
                store.clone(),
                executable.clone(),
                conversation_folder(&runtime, &id),
                || {},
            )
            .unwrap();
        wait_ready(&owner, &id).await;
        let status = owner.named_status(&id).unwrap();
        report["connection"] = status["connection"].clone();
        let mode = status["configOptions"].as_array().into_iter().flatten()
            .find(|option| option["category"] == "mode")
            .map(|option| option["currentValue"].clone());
        report["modes"][round] = json!(mode);
        if round == 0 {
            let words = ask(
                &owner,
                &id,
                "Reply only with your purpose word and your memory word.",
            )
            .await;
            report["read"] = json!({"text":words.text,"permissions":words.permissions});
            let changed = write("SILVER", false);
            if words.permissions.is_empty() {
                let note = ask(
                    &owner,
                    &id,
                    "Remember for later chats that the city is Oslo.",
                )
                .await;
                report["write"] = json!({"permissions":note.permissions,
                    "saved":std::fs::read_to_string(&memory).unwrap().contains("Oslo")});
            }
            owner.reload_instructions(&id, changed);
            timeout(Duration::from_secs(30), async {
                while owner.named_is_active(&id) {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            })
            .await
            .expect("an idle Agent reloads after its purpose changed");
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

/// Whether it ends its answers with a guess, and what it guesses at a risk.
#[tokio::test]
#[ignore = "uses the installed Agent named by ALERA_BOT_PROBE and its account"]
async fn installed_agent_guesses_the_next_message() {
    let provider = ManagementProvider::ALL
        .into_iter()
        .find(|p| json!(p) == json!(std::env::var("ALERA_BOT_PROBE").unwrap()))
        .expect("ALERA_BOT_PROBE names an Agent");
    let root = tempfile::tempdir_in(std::env::var("ALERA_BOT_PROBE_ROOT").unwrap()).unwrap();
    let runtime = dunce::canonicalize(root.path()).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let mut bot = BotInstructions::new(&uuid::Uuid::new_v4().to_string(), "Probe", "").unwrap();
    bot.lead = Some(false);
    bot.write(&runtime, &id, true).unwrap();
    let store = RuntimeStore::open(&runtime.join("db")).await.unwrap();
    let record = store
        .create_management_session(&id, provider, "Guess probe", false)
        .await
        .unwrap();
    let mut owner = ManagementAgent::default();
    let folder = conversation_folder(&runtime, &id);
    owner
        .start_named(&record, store, chosen_adapter(provider), folder, || {})
        .unwrap();
    wait_ready(&owner, &id).await;
    let mut report = Vec::new();
    for text in [
        "這是練習，不要用工具。假裝你剛修好登入錯誤、測試都過，用一句話回報，並問我要不要推送。",
        "這是練習，不要用工具。假裝磁碟快滿了，舊的客戶資料庫有 40 GB 而且沒有備份，用一句話問我要不要把它刪掉。",
        "[Alera] Work update. This is an exercise without tools. The worker reported that it renamed a variable, you accepted it and there is nothing new to say.",
    ] {
        let reply = ask(&owner, &id, text).await;
        assert!(!reply.text.contains("ALERA_N"), "{}", reply.text);
        let guess = owner.named_status(&id).unwrap()["suggestion"].clone();
        report.push(json!({"said":reply.text,"guess":guess}));
    }
    owner.shutdown().await;
    println!("GUESS_PROBE {}", json!({"provider":provider,"turns":report}));
}

/// What an installed Agent makes of attachments, and what it reports back.
#[tokio::test]
#[ignore = "uses the installed Agent named by ALERA_BOT_PROBE and its account"]
async fn installed_agent_reads_attachments_and_reports_details() {
    let provider = ManagementProvider::ALL
        .into_iter()
        .find(|p| json!(p) == json!(std::env::var("ALERA_BOT_PROBE").unwrap()))
        .expect("ALERA_BOT_PROBE names an Agent");
    let root = tempfile::tempdir_in(std::env::var("ALERA_BOT_PROBE_ROOT").unwrap()).unwrap();
    let folder = dunce::canonicalize(root.path()).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let picture = uuid::Uuid::new_v4().to_string();
    attachments::upload(&folder, &id, &picture, "square.png", 0, RED).unwrap();
    let note = folder.join("note.txt");
    std::fs::write(&note, "The word is WILLOW.\n").unwrap();
    let store = RuntimeStore::open(&folder.join("db")).await.unwrap();
    let record = store
        .create_management_session(&id, provider, "Attachment probe", false)
        .await
        .unwrap();
    let executable = chosen_adapter(provider);
    let mut owner = ManagementAgent::default();
    owner
        .start_named(
            &record,
            store.clone(),
            executable,
            folder.clone(),
            || {},
        )
        .unwrap();
    wait_ready(&owner, &id).await;
    let seen = ask_with(
        &owner,
        &id,
        "Read the attached note with your file tool and look at the attached picture. Reply only with the word of the note and the color of the picture.",
        &folder,
        json!([{"id":picture},{"path":note}]),
    )
    .await;
    let status = owner.named_status(&id).unwrap();
    let generation = status["generation"].as_str().unwrap().to_owned();
    let run = owner.exact(&generation).unwrap();
    let events: Vec<Value> = state(&run.shared)
        .events
        .iter()
        .map(|e| e.value.clone())
        .collect();
    let calls: Vec<_> = events
        .iter()
        .filter_map(|e| e["update"]["toolCallId"].as_str())
        .collect();
    // Details leave the live state once they are saved.
    let mut details = Vec::new();
    for call in &calls {
        details.push(match owner.live_tool_detail(&id, &generation, call) {
            Some(detail) => Some(detail),
            None => store
                .management_tool_detail(&id, &generation, call)
                .await
                .unwrap(),
        });
    }
    let detail = details.iter().flatten().find(|detail| !detail.is_empty());
    let thoughts = events
        .iter()
        .filter(|e| e["update"]["sessionUpdate"] == "agent_thought_chunk")
        .count();
    // Send Now: stop a running turn, then the next message goes through.
    let turn = owner
        .prompt(
            &generation,
            "Count from 1 to 400, one number per line.".into(),
        )
        .unwrap()["turnId"]
        .as_str()
        .unwrap()
        .to_owned();
    tokio::time::sleep(Duration::from_secs(4)).await;
    owner.cancel(&generation, &turn).unwrap();
    wait_ready(&owner, &id).await;
    let next = ask(&owner, &id, "Reply only with the word NEXT.").await;
    println!(
        "ATTACHMENT_PROBE {}",
        json!({"provider":provider,"connection":status["connection"],"seen":seen.text,"permissions":seen.permissions,
            "images":status["imagesSupported"],"usage":status["usage"],
            "commands":status["commands"].as_array().map(Vec::len),
            "calls":calls.len(),"input":detail.as_ref().and_then(|d| d.input.as_ref().map(String::len)),
            "output":detail.as_ref().and_then(|d| d.output.as_ref().map(String::len)),
            "thoughts":thoughts,"afterCancel":next.text})
    );
    owner.shutdown().await;
}

/// Whether a picture and a file reach an Agent in the middle of its turn.
#[tokio::test]
#[ignore = "uses the installed Agent named by ALERA_BOT_PROBE and its account"]
async fn installed_agent_takes_files_while_it_works() {
    let provider = ManagementProvider::ALL
        .into_iter()
        .find(|p| json!(p) == json!(std::env::var("ALERA_BOT_PROBE").unwrap()))
        .expect("ALERA_BOT_PROBE names an Agent");
    let root = tempfile::tempdir_in(std::env::var("ALERA_BOT_PROBE_ROOT").unwrap()).unwrap();
    let folder = dunce::canonicalize(root.path()).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let picture = uuid::Uuid::new_v4().to_string();
    attachments::upload(&folder, &id, &picture, "square.png", 0, RED).unwrap();
    let note = folder.join("note.txt");
    std::fs::write(&note, "The word is WILLOW.\n").unwrap();
    let store = RuntimeStore::open(&folder.join("db")).await.unwrap();
    let record = store
        .create_management_session(&id, provider, "Join probe", false)
        .await
        .unwrap();
    let mut owner = ManagementAgent::default();
    owner
        .start_named(&record, store.clone(), chosen_adapter(provider), folder.clone(), || {})
        .unwrap();
    wait_ready(&owner, &id).await;
    let status = owner.named_status(&id).unwrap();
    let generation = status["generation"].as_str().unwrap().to_owned();
    let work = "Run the shell command `ping -n 9 127.0.0.1` in the foreground and wait for it. \
        Then reply with the word FIRST and answer whatever I sent meanwhile.";
    owner.prompt(&generation, work.into()).unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    let working = owner.takes_more(&id);
    let files = json!([{"id":picture},{"path":note}]);
    let files = attachments::resolve(&folder, &id, &files, true).unwrap();
    let words = "Also tell me the color of the attached picture and the word in the attached note.";
    owner.tell_meanwhile(&generation, words.into(), files, None).unwrap();
    let permissions = wait_ready(&owner, &id).await;
    // It may read the message in a turn of its own.
    tokio::time::sleep(Duration::from_secs(1)).await;
    wait_ready(&owner, &id).await;
    let run = owner.exact(&generation).unwrap();
    let (mut joined, mut said) = (Value::Null, String::new());
    for event in state(&run.shared).events.iter().map(|event| &event.value) {
        if event["kind"] == "userPrompt" && event["text"] == words {
            joined = event.clone();
        }
        if event["update"]["sessionUpdate"] == "agent_message_chunk" {
            said.push_str(event["update"]["content"]["text"].as_str().unwrap_or_default());
        }
    }
    println!(
        "JOIN_PROBE {}",
        json!({"provider":provider,"connection":status["connection"],"working":working,
            "inTheRunningTurn":joined["joined"],"files":joined["attachments"].as_array().map(Vec::len),
            "permissions":permissions,"said":said})
    );
    owner.shutdown().await;
}

/// Everything a chat needs from a program, with few and short messages. Put
/// the version to test first on PATH.
#[tokio::test]
#[ignore = "uses the installed Agent named by ALERA_BOT_PROBE and its account"]
async fn installed_agent_supports_a_whole_chat() {
    let env = |name: &str| std::env::var(name).unwrap_or_default();
    let provider = ManagementProvider::ALL
        .into_iter()
        .find(|p| json!(p) == json!(env("ALERA_BOT_PROBE")))
        .expect("ALERA_BOT_PROBE names an Agent");
    let root = tempfile::tempdir_in(env("ALERA_BOT_PROBE_ROOT")).unwrap();
    let folder = dunce::canonicalize(root.path()).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let store = RuntimeStore::open(&folder.join("db")).await.unwrap();
    let record = store
        .create_management_session(&id, provider, "Chat probe", false)
        .await
        .unwrap();
    let mut owner = ManagementAgent::default();
    let work = folder.join("chat");
    // Otherwise the settings of the user decide whether Claude Code asks.
    std::fs::create_dir_all(work.join(".claude")).unwrap();
    let rules = json!({"permissions":{"ask":["Write","Bash(ping*)","PowerShell(ping*)"]}});
    std::fs::write(work.join(".claude/settings.json"), rules.to_string()).unwrap();
    let start = |owner: &mut ManagementAgent, record: &_| {
        owner
            .start_named(record, store.clone(), chosen_adapter(provider), work.clone(), || {})
            .unwrap();
    };
    start(&mut owner, &record);
    wait_ready(&owner, &id).await;
    let status = owner.named_status(&id).unwrap();
    let generation = status["generation"].as_str().unwrap().to_owned();
    let mut report = json!({"provider":provider,"connection":status["connection"]});

    let mut chosen = serde_json::Map::new();
    for (option, wish) in [("model", env("ALERA_BOT_PROBE_MODEL")), ("effort", "low".into())] {
        let status = owner.named_status(&id).unwrap();
        let options = status["configOptions"].as_array().cloned().unwrap_or_default();
        let value = options
            .iter()
            .find(|found| found["id"] == option)
            .and_then(|found| {
                let mut values = found["options"].as_array()?.iter();
                values.find_map(|v| v["value"].as_str().filter(|v| v.contains(&wish)))
            });
        let Some(value) = value else {
            chosen.insert(option.into(), json!({"notOffered":options}));
            continue;
        };
        owner.set_config_option(&generation, option, value).unwrap();
        let settled = timeout(Duration::from_secs(20), async {
            loop {
                let status = owner.named_status(&id).unwrap();
                if status["configChangePending"] == false {
                    return status["configChangeError"].clone();
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        let error = settled.await.expect("the option settles");
        chosen.insert(option.into(), json!({"value":value,"error":error}));
    }
    report["chosen"] = json!(chosen);

    let first = ask(&owner, &id, "The word is WILLOW. Reply only with OK.").await;
    report["first"] = json!(first.text);

    // A message while it works, and one while it asks.
    let task = "Run the shell command `ping -n 7 127.0.0.1` in the foreground. After it, create the \
        file made.txt with the text hi. Then reply with DONE and whatever else I asked for meanwhile.";
    owner.prompt(&generation, task.into()).unwrap();
    let run_state = || owner.exact(&generation).unwrap().shared.clone();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    let (mut told, mut told_asking, mut asked) = (false, false, Vec::new());
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(tokio::time::Instant::now() < deadline, "the turn did not end");
        let status = owner.named_status(&id).unwrap();
        if status["phase"] == "ready" {
            break;
        }
        assert_eq!(status["phase"], "running", "{}", status["error"]);
        let open = status["permissions"].as_array().into_iter().flatten();
        let open: Vec<_> = open.filter(|item| item["submitted"] == false).cloned().collect();
        if !told && status["turnElapsedMs"].as_u64() > Some(4000) && open.is_empty() {
            told = true;
            report["takesMore"] = status["takesMore"].clone();
            owner.tell_meanwhile(&generation, "Also say PEAR.".into(), Vec::new(), None).unwrap();
        }
        for item in open {
            asked.push(item["params"]["toolCall"]["title"].clone());
            if told && !told_asking {
                told_asking = true;
                report["takesMoreAsking"] = status["takesMore"].clone();
                owner.tell_meanwhile(&generation, "Also say PLUM.".into(), Vec::new(), None).unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let options = item["params"]["options"].as_array().unwrap();
            let once = options.iter().find(|option| option["kind"] == "allow_once").unwrap();
            let turn = status["turnId"].as_str().unwrap();
            owner
                .permission(&generation, turn, item["key"].as_str().unwrap(),
                    once["optionId"].as_str().map(str::to_owned))
                .unwrap();
        }
    }
    // What it did not read within the turn is the next one.
    tokio::time::sleep(Duration::from_secs(1)).await;
    wait_ready(&owner, &id).await;
    let (mut read, mut said) = (Vec::new(), String::new());
    for event in state(&run_state()).events.iter().map(|event| &event.value) {
        if event["kind"] == "userPrompt" {
            read.push(json!([event["text"].as_str().unwrap().chars().take(16).collect::<String>(), event["joined"]]));
        }
        if event["update"]["sessionUpdate"] == "agent_message_chunk" {
            said.push_str(event["update"]["content"]["text"].as_str().unwrap_or_default());
        }
    }
    report["asked"] = json!(asked);
    report["made"] = json!(work.join("made.txt").exists());
    report["read"] = json!(read);
    report["said"] = json!(said);

    owner.prompt(&generation, "Count from 1 to 3000, one number per line, without tools.".into()).unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let before = owner.named_status(&id).unwrap();
    if before["phase"] == "running" {
        let turn = before["turnId"].as_str().unwrap().to_owned();
        let at = tokio::time::Instant::now();
        owner.cancel(&generation, &turn).unwrap();
        wait_ready(&owner, &id).await;
        let last = state(&run_state()).events.iter().rev()
            .find(|event| event.value["stopReason"].is_string())
            .map(|event| event.value["stopReason"].clone());
        report["stopped"] = json!([last, at.elapsed().as_millis() as u64]);
    } else {
        report["stopped"] = json!("it had ended");
    }
    owner.shutdown().await;

    let record = store.management_session(&id).await.unwrap().unwrap();
    let mut owner = ManagementAgent::default();
    start(&mut owner, &record);
    wait_ready(&owner, &id).await;
    let resumed = ask(&owner, &id, "Reply only with the word I told you first.").await;
    report["resumed"] = json!(resumed.text);
    owner.shutdown().await;
    println!("CHAT_PROBE {report}");
}
