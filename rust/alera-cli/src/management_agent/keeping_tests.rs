use super::*;
use crate::bot_worker::tests::abandon;

/// An ACP adapter that writes down every message it gets.
const ADAPTER: &str = r#"
const fs = require('fs'), path = require('path');
const log = path.join(__dirname, 'seen.txt');
const say = m => process.stdout.write(JSON.stringify({jsonrpc:'2.0', ...m}) + '\n');
const words = text => say({method:'session/update', params:{sessionId:'s',
  update:{sessionUpdate:'agent_message_chunk', content:{type:'text', text}}}});
let asking = null;
require('readline').createInterface({input: process.stdin}).on('line', line => {
  const m = JSON.parse(line);
  if (m.method === 'initialize') return say({id:m.id, result:{protocolVersion:1, agentCapabilities:{loadSession:true}}});
  if (m.method === 'session/new') return say({id:m.id, result:{sessionId:'s'}});
  if (m.method === 'session/load') { fs.appendFileSync(log, 'load\n'); return say({id:m.id, result:{}}); }
  if (m.method === 'session/prompt') {
    const text = m.params.prompt[0].text;
    fs.appendFileSync(log, text + '\n');
    if (text.startsWith('count')) {
      let n = 0;
      const timer = setInterval(() => {
        words(++n + ' ');
        if (n === 40) { clearInterval(timer); say({id:m.id, result:{stopReason:'end_turn'}}); }
      }, 40);
      return;
    }
    if (text.startsWith('ask')) {
      asking = m.id;
      const toolCall = {toolCallId:'call', title:'Run it', kind:'execute', rawInput:{command:'ls'}};
      say({method:'session/update', params:{sessionId:'s', update:{sessionUpdate:'tool_call', status:'pending', ...toolCall}}});
      return say({id:'question', method:'session/request_permission', params:{sessionId:'s', toolCall,
        options:[{optionId:'yes', name:'Allow', kind:'allow_once'}, {optionId:'no', name:'Reject', kind:'reject_once'}]}});
    }
    if (text.startsWith('next')) {
      words('All done.\n\nALERA_NE');
      setTimeout(() => { words('XT: Show me\n'); say({id:m.id, result:{stopReason:'end_turn'}}); }, 900);
      return;
    }
    words('done: ' + text);
    return say({id:m.id, result:{stopReason:'end_turn'}});
  }
  if (m.method === '_x.ai/suggestPrompt') {
    fs.appendFileSync(log, 'suggest\n');
    return say({id:m.id, result:{suggestion:'From the program'}});
  }
  if (m.id === 'question') {
    fs.appendFileSync(log, 'answer ' + m.result.outcome.optionId + '\n');
    words('answered');
    return say({id:asking, result:{stopReason:'end_turn'}});
  }
  if (m.id !== undefined) say({id:m.id, error:{code:-32601, message:'no'}});
});
"#;

struct Fixture {
    root: tempfile::TempDir,
    store: RuntimeStore,
    id: String,
    executable: PathBuf,
    folder: PathBuf,
}

impl Fixture {
    async fn new() -> Option<Self> {
        Self::of(ManagementProvider::Claude).await
    }

    async fn of(provider: ManagementProvider) -> Option<Self> {
        let node = find_installed_program("node", &std::env::var_os("PATH")?)?;
        let root = tempfile::tempdir().unwrap();
        let tools = root.path().join("tools");
        std::fs::create_dir(&tools).unwrap();
        std::fs::write(tools.join("adapter.cjs"), ADAPTER).unwrap();
        let name = provider.launch_preset().executable;
        #[cfg(windows)]
        let (name, script) = (
            format!("{name}.cmd"),
            format!("@\"{}\" \"%~dp0adapter.cjs\"\r\n", node.display()),
        );
        #[cfg(not(windows))]
        let script = format!(
            "#!/bin/sh\nexec \"{}\" \"$(dirname \"$0\")/adapter.cjs\"\n",
            node.display()
        );
        let executable = tools.join(name);
        std::fs::write(&executable, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let store = RuntimeStore::open_for_test(root.path()).await.unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        store
            .create_management_session(&id, provider, "Test", true)
            .await
            .unwrap();
        let folder = crate::management_bot_instructions::conversation_folder(root.path(), &id);
        Some(Self {
            root,
            store,
            id,
            executable,
            folder,
        })
    }

    async fn record(&self) -> ManagementSessionRecord {
        self.store
            .management_session(&self.id)
            .await
            .unwrap()
            .unwrap()
    }

    async fn start(&self) -> ManagementAgent {
        let mut agent = ManagementAgent::default();
        let store = self.store.clone();
        let executable = Some(self.executable.clone());
        let folder = self.folder.clone();
        let record = self.record().await;
        agent
            .start_named(&record, store, executable, folder, || {})
            .unwrap();
        self.until(&agent, |status| status["phase"] == "ready")
            .await;
        agent
    }

    async fn until(&self, agent: &ManagementAgent, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..600 {
            let status = agent.named_status(&self.id).unwrap();
            assert_ne!(status["phase"], "failed", "{status}");
            if done(&status) {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{}", agent.named_status(&self.id).unwrap());
    }

    /// Ends one Host without a word and lets the next one take over.
    async fn replace_host(&self, agent: ManagementAgent, pause: Duration) -> ManagementAgent {
        abandon(&self.id);
        drop(agent);
        tokio::time::sleep(pause).await;
        let attached = bot_worker::attach(self.root.path(), &self.id)
            .await
            .unwrap()
            .expect("the Bot went on");
        let record = self.record().await;
        let survivor = survivor(&record, &self.store, attached).await.unwrap();
        let mut agent = ManagementAgent::default();
        let (store, folder) = (self.store.clone(), self.folder.clone());
        agent.take_over(&record, store, folder, survivor, || {});
        agent
    }

    fn seen(&self) -> Vec<String> {
        let log = self.root.path().join("tools").join("seen.txt");
        let text = std::fs::read_to_string(log).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The conversation as it is saved.
    async fn history(&self) -> Vec<Value> {
        let page = self.store.management_history_tail(&self.id, None, 128);
        let page = page.await.unwrap();
        let items = page["items"].as_array().unwrap();
        let mut cursors: Vec<_> = items.iter().map(|i| i["cursor"].as_u64()).collect();
        cursors.dedup();
        assert_eq!(cursors.len(), items.len());
        items.iter().map(|item| item["event"].clone()).collect()
    }
}

fn said(events: &[Value]) -> String {
    let words = events
        .iter()
        .filter(|e| e["update"]["sessionUpdate"] == "agent_message_chunk");
    words
        .filter_map(|e| e["update"]["content"]["text"].as_str())
        .collect()
}

fn generation(status: &Value) -> &str {
    status["generation"].as_str().unwrap()
}

#[tokio::test]
async fn an_answer_goes_on_through_several_hosts_without_a_gap_or_a_repetition() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let mut agent = fixture.start().await;
    let before = agent.named_status(&fixture.id).unwrap();
    let token = state(&agent.named[&fixture.id].shared).mcp_token.clone();
    let token = token.unwrap();
    let turn = agent.prompt(generation(&before), "count".into()).unwrap()["turnId"].clone();
    for pause in [200, 0, 350] {
        tokio::time::sleep(Duration::from_millis(300)).await;
        agent = fixture
            .replace_host(agent, Duration::from_millis(pause))
            .await;
        let status = agent.named_status(&fixture.id).unwrap();
        assert_eq!(status["generation"], before["generation"]);
        assert_eq!(
            (&status["phase"], &status["turnId"]),
            (&json!("running"), &turn)
        );
        // The Agent keeps its way to the tools of Alera.
        assert!(agent.authorize_mcp(generation(&before), &token, true));
    }
    fixture.until(&agent, |s| s["phase"] == "ready").await;
    // The next message works as if nothing had happened.
    agent.prompt(generation(&before), "again".into()).unwrap();
    fixture
        .until(&agent, |s| {
            s["phase"] == "ready" && s["historySavedThroughCursor"] == s["latestCursor"]
        })
        .await;
    let count: String = (1..=40).map(|n| format!("{n} ")).collect();
    let events = fixture.history().await;
    assert_eq!(said(&events), format!("{count}done: again"));
    let ends = events.iter().filter(|e| e["kind"] == "promptFinished");
    assert_eq!(ends.count(), 2);
    assert_eq!(fixture.seen(), ["count", "again"]);
    agent.shutdown().await;
    // The Worker removes its record just after the Host heard the last word.
    let ended = async {
        while !bot_worker::surviving(fixture.root.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
    ended.expect("the Worker ends with its conversation");
}

#[tokio::test]
async fn queued_prompts_for_unsupported_acp_survive_host_restart_and_run_in_order() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let mut agent = fixture.start().await;
    let before = agent.named_status(&fixture.id).unwrap();
    let gen = generation(&before).to_owned();
    let first = agent.prompt(&gen, "count".into()).unwrap();
    assert_eq!(first["accepted"], true);
    assert!(first["queued"].is_null());
    let second = agent.prompt(&gen, "second".into()).unwrap();
    let third = agent.prompt(&gen, "third".into()).unwrap();
    for queued in [&second, &third] {
        assert_eq!(queued["accepted"], true);
        assert_eq!(queued["queued"], true);
        assert!(queued["reason"].is_string());
    }
    let unread = agent.named_status(&fixture.id).unwrap()["unread"].clone();
    assert_eq!(unread[0]["text"], "second");
    assert_eq!(unread[1]["text"], "third");

    tokio::time::sleep(Duration::from_millis(300)).await;
    agent = fixture
        .replace_host(agent, Duration::from_millis(200))
        .await;
    let status = agent.named_status(&fixture.id).unwrap();
    assert_eq!(status["unread"][0]["text"], "second");
    assert_eq!(status["unread"][1]["text"], "third");
    fixture
        .until(&agent, |s| {
            s["phase"] == "ready"
                && s["unread"] == json!([])
                && s["historySavedThroughCursor"] == s["latestCursor"]
        })
        .await;
    assert_eq!(fixture.seen(), ["count", "second", "third"]);
    let events = fixture.history().await;
    assert_eq!(
        events
            .iter()
            .filter(|e| e["kind"] == "promptFinished")
            .count(),
        3
    );
    agent.shutdown().await;
}

#[tokio::test]
async fn an_open_question_waits_for_the_next_host_and_is_answered_once() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let agent = fixture.start().await;
    // Nothing may be approved by itself.
    let mut preferences = fixture.store.management_preferences().await.unwrap();
    preferences.preferences.mcp_auto_approve = false;
    fixture
        .store
        .compare_and_set_management_preferences(preferences.revision, preferences.preferences)
        .await
        .unwrap();
    let before = agent.named_status(&fixture.id).unwrap();
    agent.prompt(generation(&before), "ask".into()).unwrap();
    let asked = fixture
        .until(&agent, |s| s["permissions"][0].is_object())
        .await;
    // Until it is kept, a question comes again with another key.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let agent = fixture
        .replace_host(agent, Duration::from_millis(300))
        .await;
    let status = agent.named_status(&fixture.id).unwrap();
    assert_eq!(status["permissions"], asked["permissions"]);
    assert_eq!(fixture.seen(), ["ask"]);
    let key = status["permissions"][0]["key"].as_str().unwrap();
    let turn = status["turnId"].as_str().unwrap();
    agent
        .permission(generation(&before), turn, key, Some("no".into()))
        .unwrap();
    fixture.until(&agent, |s| s["phase"] == "ready").await;
    assert_eq!(fixture.seen(), ["ask", "answer no"]);
    // Also right after it, the next Host knows that it was answered.
    let mut agent = fixture.replace_host(agent, Duration::ZERO).await;
    assert_eq!(
        agent.named_status(&fixture.id).unwrap()["permissions"],
        json!([])
    );
    agent.shutdown().await;
    assert_eq!(fixture.seen(), ["ask", "answer no"]);
}

#[tokio::test]
async fn a_bot_that_cannot_go_on_is_closed_and_opens_again() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let agent = fixture.start().await;
    let status = agent.named_status(&fixture.id).unwrap();
    agent.prompt(generation(&status), "one".into()).unwrap();
    fixture.until(&agent, |s| s["phase"] == "ready").await;
    abandon(&fixture.id);
    drop(agent);
    let mut attached = bot_worker::attach(fixture.root.path(), &fixture.id)
        .await
        .unwrap()
        .unwrap();
    let mut other: Value = serde_json::from_slice(&attached.snapshot).unwrap();
    other["format"] = json!(999);
    attached.snapshot = other.to_string().into_bytes();
    let record = fixture.record().await;
    assert!(survivor(&record, &fixture.store, attached).await.is_none());
    // Nothing of it is left that could write to the same conversation.
    let mut agent = fixture.start().await;
    let status = agent.named_status(&fixture.id).unwrap();
    assert_eq!(status["sessionId"], "s");
    agent.prompt(generation(&status), "two".into()).unwrap();
    fixture
        .until(&agent, |s| {
            s["phase"] == "ready" && s["latestCursor"].as_u64() >= Some(3)
        })
        .await;
    assert_eq!(fixture.seen(), ["one", "load", "two"]);
    agent.shutdown().await;
}

#[tokio::test]
async fn the_next_host_knows_which_messages_arrived() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let mut agent = fixture.start().await;
    for (n, pause) in [0, 1, 2, 4, 8, 200].into_iter().enumerate() {
        let status = fixture.until(&agent, |s| s["phase"] == "ready").await;
        let (text, id) = (format!("message {n}"), format!("room {n}"));
        agent
            .tell_from_room(generation(&status), text.clone(), Vec::new(), false, &id)
            .unwrap();
        // The last Host ends at any moment of the sending.
        tokio::time::sleep(Duration::from_millis(pause)).await;
        abandon(&fixture.id);
        drop(agent);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let attached = bot_worker::attach(fixture.root.path(), &fixture.id);
        let attached = attached.await.unwrap().unwrap();
        let record = fixture.record().await;
        let survivor = survivor(&record, &fixture.store, attached).await.unwrap();
        let heard = survivor.heard().messages.contains(&id);
        // Otherwise it would be sent a second time.
        assert!(heard || !fixture.seen().contains(&text), "after {pause} ms");
        assert!(heard || pause < 200);
        agent = ManagementAgent::default();
        let (store, folder) = (fixture.store.clone(), fixture.folder.clone());
        agent.take_over(&record, store, folder, survivor, || {});
    }
    agent.shutdown().await;
}

/// Ends the Host and makes its Bot look like one of an earlier version.
async fn outlive_an_update(fixture: &Fixture, agent: ManagementAgent) -> ManagementAgent {
    abandon(&fixture.id);
    drop(agent);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let attached = bot_worker::attach(fixture.root.path(), &fixture.id);
    let mut attached = attached.await.unwrap().unwrap();
    let mut saved: Value = serde_json::from_slice(&attached.snapshot).unwrap();
    let owner = saved["above"]["owner"].as_object_mut().unwrap();
    assert!(owner.remove("tools").unwrap().is_string());
    attached.snapshot = saved.to_string().into_bytes();
    let record = fixture.record().await;
    let survivor = survivor(&record, &fixture.store, attached).await.unwrap();
    let mut agent = ManagementAgent::default();
    agent.keep_online(Some(&fixture.id));
    let (store, folder) = (fixture.store.clone(), fixture.folder.clone());
    agent.take_over(&record, store, folder, survivor, || {});
    agent
}

async fn use_adapter(fixture: &Fixture, path: &Path) {
    let mut stored = fixture.store.management_preferences().await.unwrap();
    let path = path.to_str().unwrap().to_owned();
    let paths = &mut stored.preferences.adapter_paths;
    paths.insert(ManagementProvider::Claude, path);
    let changed = fixture
        .store
        .compare_and_set_management_preferences(stored.revision, stored.preferences);
    changed.await.unwrap();
}

#[tokio::test]
async fn an_adapter_with_older_tools_opens_its_conversation_again_when_it_is_quiet() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    use_adapter(&fixture, &fixture.executable).await;
    let agent = fixture.start().await;
    ask(&fixture, &agent, "count").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let agent = outlive_an_update(&fixture, agent).await;
    let status = agent.named_status(&fixture.id).unwrap();
    assert_eq!(status["phase"], "running");
    // Also the one that stays online, but not before its turn has ended.
    fixture.until(&agent, |s| s["phase"] == "stopped").await;
    assert!(told(&agent, &fixture.id).ends_with("40 "));
    assert!(agent.take_tools_note(&fixture.id).is_none());
    drop(agent);
    let mut agent = fixture.start().await;
    let status = agent.named_status(&fixture.id).unwrap();
    assert_eq!(status["sessionId"], "s");
    assert_eq!(fixture.seen(), ["count", "load"]);
    agent.shutdown().await;
}

#[tokio::test]
async fn an_adapter_that_could_not_start_again_goes_on_with_its_older_tools() {
    let Some(fixture) = Fixture::new().await else {
        return;
    };
    let name = fixture.executable.file_name().unwrap();
    use_adapter(&fixture, &fixture.root.path().join("missing").join(name)).await;
    let agent = fixture.start().await;
    ask(&fixture, &agent, "one").await;
    fixture.until(&agent, |s| s["phase"] == "ready").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut agent = outlive_an_update(&fixture, agent).await;
    let mut note = None;
    for _ in 0..400 {
        note = agent.take_tools_note(&fixture.id);
        if note.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(note.unwrap().contains("earlier ones"));
    tokio::time::sleep(Duration::from_millis(600)).await;
    ask(&fixture, &agent, "two").await;
    fixture.until(&agent, |s| s["phase"] == "ready").await;
    assert_eq!(fixture.seen(), ["one", "two"]);
    agent.shutdown().await;
}

/// Everything the Agent said, as it is told to the apps.
fn told(agent: &ManagementAgent, id: &str) -> String {
    let events = &state(&agent.named[id].shared).events;
    let events: Vec<_> = events.iter().map(|event| event.value.clone()).collect();
    said(&events)
}

async fn ask(fixture: &Fixture, agent: &ManagementAgent, text: &str) {
    let status = agent.named_status(&fixture.id).unwrap();
    let generation = status["generation"].as_str().unwrap();
    agent.prompt(generation, text.into()).unwrap();
}

#[tokio::test]
async fn a_bot_says_the_next_message_in_its_answer_across_hosts() {
    let Some(fixture) = Fixture::of(ManagementProvider::Grok).await else {
        return;
    };
    std::fs::create_dir_all(&fixture.folder).unwrap();
    let rules = "End with ALERA_NEXT: the guess";
    std::fs::write(fixture.folder.join("AGENTS.md"), rules).unwrap();
    let agent = fixture.start().await;
    ask(&fixture, &agent, "next").await;
    fixture
        .until(&agent, |_| told(&agent, &fixture.id).contains("All done."))
        .await;
    assert_eq!(told(&agent, &fixture.id), "All done.");
    // The next Host gets the half of the mark that was held back.
    let mut agent = fixture.replace_host(agent, Duration::from_millis(50)).await;
    let status = fixture
        .until(&agent, |status| status["phase"] == "ready")
        .await;
    assert_eq!(status["suggestion"], "Show me");
    assert_eq!(told(&agent, &fixture.id), "All done.");
    let seen = std::fs::read_to_string(fixture.root.path().join("tools/seen.txt")).unwrap();
    assert!(!seen.contains("suggest"), "{seen}");
    agent.shutdown().await;
}

#[tokio::test]
async fn a_chat_without_a_bot_still_asks_the_program() {
    let Some(fixture) = Fixture::of(ManagementProvider::Grok).await else {
        return;
    };
    let mut agent = fixture.start().await;
    ask(&fixture, &agent, "hello").await;
    fixture
        .until(&agent, |status| status["suggestion"] == "From the program")
        .await;
    agent.shutdown().await;
}

#[tokio::test]
async fn a_private_talk_is_still_known_when_its_message_is_no_longer_in_memory() {
    let root = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(root.path()).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let provider = ManagementProvider::Claude;
    store
        .create_management_session(&id, provider, "Test", true)
        .await
        .unwrap();
    let record = store.management_session(&id).await.unwrap().unwrap();

    let mut s = State::new(provider);
    s.push(json!({"kind":"userPrompt","turnId":"a","text":"Between us"}));
    s.heard_about_own_turns(&json!({"state":"left","task":"own"}));
    let word = json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"a"}});
    for _ in 0..MAX_EVENTS {
        s.push(json!({"kind":"update","update":word}));
    }
    s.push(json!({"kind":"promptFinished","turnId":"a","stopReason":"end_turn"}));
    s.finish_turn();
    s.push(json!({"kind":"userPrompt","turnId":"b","text":"Report","origin":"wake"}));
    s.finish_turn();
    let mut events = s.events.iter().map(|event| &event.value);
    assert!(!events.any(|event| event["text"] == "Between us"));

    let saved = json!(s.save());
    let restore = |saved: Value| {
        let saved = serde_json::from_value(saved).unwrap();
        State::restore(saved, &record, Vec::new(), (false, 0), &[])
    };
    let private = |mut s: State, task: &str| {
        s.phase = Phase::Ready;
        s.heard_about_own_turns(&json!({"state":"back","task":task}));
        s.begin_own_turn();
        s.began.unwrap()["private"] == true
    };
    assert!(private(restore(saved.clone()), "own"));
    // What a Host from before this did not know is posted.
    let mut older = saved.clone();
    older.as_object_mut().unwrap().remove("background");
    assert!(!private(restore(older), "own"));

    // Private work that still runs keeps nothing of the group chat back.
    let mut s = restore(saved);
    s.push(json!({"kind":"userPrompt","turnId":"c","text":"Look","origin":"room"}));
    s.heard_about_own_turns(&json!({"state":"left","task":"group"}));
    s.finish_turn();
    assert!(!private(s, "group"));
}
