use super::*;
use crate::management_permission_review::{management_auto_allow_once, ToolReviewCache};

trait Saved: Translator + serde::Serialize + serde::de::DeserializeOwned {}
impl<T: Translator + serde::Serialize + serde::de::DeserializeOwned> Saved for T {}

/// Every step of every test goes through another Host.
fn hand_over(translator: &mut impl Saved) {
    let saved = serde_json::to_vec(&translator.save()).unwrap();
    *translator = serde_json::from_slice(&saved).unwrap();
}

fn host(translator: &mut impl Saved, message: Value) -> Outbox {
    hand_over(translator);
    let mut out = Outbox::default();
    translator.client(message, &mut out);
    out
}

fn program(translator: &mut impl Saved, message: Value) -> Outbox {
    hand_over(translator);
    let mut out = Outbox::default();
    translator.agent(message, &mut out);
    out
}

fn texts(out: &Outbox) -> String {
    out.to_client
        .iter()
        .filter_map(|m| m["params"]["update"]["content"]["text"].as_str())
        .collect()
}

fn prompt(text: &str) -> Value {
    json!({"id":9,"method":"session/prompt","params":{"prompt":[{"type":"text","text":text}]}})
}

fn choose(option: &str, value: &str) -> Value {
    json!({"id":5,"method":"session/set_config_option",
        "params":{"configId":option,"value":value}})
}

fn servers() -> Value {
    json!([{"name":"alera-management","command":"alera","args":["mcp"],
        "env":[{"name":"TOKEN","value":"secret"}]}])
}

/// What the Host makes of a question after what it was told before.
fn reviewed(told: &[Value], question: &Value) -> (Value, Option<String>) {
    let mut cache = ToolReviewCache::default();
    for message in told {
        cache.observe(&message["params"]["update"]);
    }
    let review = cache.review(&question["params"]);
    let allowed = management_auto_allow_once(&question["params"], &review);
    (review["reason"].clone(), allowed)
}

fn codex() -> codex::Codex {
    codex_of(json!({"type":"chatgpt"}))
}

fn codex_of(account: Value) -> codex::Codex {
    let signed_out = account.is_null();
    let mut codex = codex::Codex::new("1.0");
    let out = host(&mut codex, json!({"id":1,"method":"initialize"}));
    assert_eq!(out.launch, Some(vec!["app-server".to_owned()]));
    assert_eq!(out.to_agent[0]["params"]["clientInfo"]["name"], "alera");
    let out = program(&mut codex, json!({"id":1,"result":{}}));
    assert_eq!(out.to_agent, [json!({"method":"initialized"})]);
    assert_eq!(out.to_client[0]["result"]["protocolVersion"], 1);
    let open =
        json!({"id":2,"method":"session/new","params":{"cwd":"C:/x","mcpServers":servers()}});
    let out = host(&mut codex, open);
    assert_eq!(out.to_agent[0]["method"], "account/read");
    let account = json!({"account":account,"requiresOpenaiAuth":true});
    let out = program(&mut codex, json!({"id":2,"result":account}));
    assert_eq!(out.to_agent[0]["method"], "model/list");
    let model = |id: &str, efforts: &[&str]| {
        let efforts: Vec<Value> = efforts
            .iter()
            .map(|e| json!({"reasoningEffort":e}))
            .collect();
        json!({"model":id,"displayName":id,"defaultReasoningEffort":"low",
            "supportedReasoningEfforts":efforts})
    };
    let list = json!([model("a", &["low", "xhigh"]), model("b", &["low"])]);
    let out = program(&mut codex, json!({"id":3,"result":{"data":list}}));
    let start = &out.to_agent[0];
    assert_eq!(start["method"], "thread/start");
    assert_eq!(start["params"]["sandbox"], "workspace-write");
    assert_eq!(
        start["params"]["config"]["mcp_servers"]["alera-management"]["env"],
        json!({"TOKEN":"secret"})
    );
    let opened = json!({"thread":{"id":"t"},"model":"a","reasoningEffort":"xhigh"});
    let out = program(&mut codex, json!({"id":4,"result":opened}));
    assert_eq!(out.to_client[0]["result"]["sessionId"], "t");
    let told = &out.to_client[0]["result"]["_meta"][SIGNED_OUT];
    assert_eq!(told, &json!(signed_out));
    assert_eq!(
        out.to_client[0]["result"]["configOptions"][1]["options"][1]["name"],
        "Extra High"
    );
    assert_eq!(out.to_agent[0]["params"]["cwds"], json!(["C:/x"]));
    let skills = json!([{"name":"one","enabled":true,"description":"d"},
        {"name":"two","enabled":false}]);
    let skills = json!({"id":5,"result":{"data":[{"skills":skills}]}});
    let out = program(&mut codex, skills);
    let commands = &out.to_client[0]["params"]["update"]["availableCommands"];
    assert_eq!(commands[1]["name"], "$one");
    assert_eq!(commands.as_array().unwrap().len(), 2);
    codex
}

#[test]
fn an_agent_without_an_account_says_so() {
    codex_of(Value::Null);
    let account = |account: Value| claude_tools::signed_out(&account);
    assert!(account(
        json!({"tokenSource":"none","apiProvider":"firstParty"})
    ));
    assert!(!account(json!({"email":"a@b.c","subscriptionType":"max"})));
    assert!(!account(
        json!({"tokenSource":"none","apiProvider":"bedrock"})
    ));
    assert!(!account(Value::Null));
}

/// Request 6 is the turn.
fn codex_turn() -> codex::Codex {
    let mut codex = codex();
    let out = host(&mut codex, prompt("Hello"));
    assert_eq!(out.to_agent[0]["params"]["effort"], "xhigh");
    assert_eq!(out.to_client[0]["params"]["update"]["title"], "Hello");
    program(&mut codex, json!({"id":6,"result":{"turn":{"id":"u"}}}));
    codex
}

fn notice(method: &str, mut params: Value) -> Value {
    params["threadId"] = json!("t");
    json!({"method":method,"params":params})
}

fn done(status: &str, error: Value) -> Value {
    notice(
        "turn/completed",
        json!({"turn":{"id":"u","status":status,"error":error}}),
    )
}

#[test]
fn codex_keeps_choices_for_the_next_turn() {
    let mut codex = codex();
    let out = host(&mut codex, choose("model", "b"));
    assert!(out.to_agent.is_empty());
    let options = &out.to_client[0]["result"]["configOptions"];
    assert_eq!(options[0]["currentValue"], "b");
    // The new model does not know the old effort.
    assert_eq!(options[1]["currentValue"], "low");
    let out = host(&mut codex, choose("effort", "xhigh"));
    assert!(out.to_client[0]["error"].is_object());
    let out = host(&mut codex, prompt("Hello"));
    let turn = &out.to_agent[0]["params"];
    assert_eq!(
        (&turn["model"], &turn["effort"]),
        (&json!("b"), &json!("low"))
    );
}

#[test]
fn codex_speaks_once_and_only_for_its_own_thread() {
    let mut codex = codex_turn();
    let delta = |item: &str, text: &str| {
        notice(
            "item/agentMessage/delta",
            json!({"itemId":item,"delta":text}),
        )
    };
    let item = |id: &str, text: &str| {
        notice(
            "item/completed",
            json!({"item":{"type":"agentMessage","id":id,"text":text}}),
        )
    };
    assert_eq!(texts(&program(&mut codex, delta("m1", "One"))), "One");
    assert_eq!(texts(&program(&mut codex, item("m1", "One"))), "");
    assert_eq!(texts(&program(&mut codex, item("m2", "Two"))), "\n\nTwo");
    let mut other = delta("m3", "Helper");
    other["params"]["threadId"] = json!("other");
    assert!(program(&mut codex, other).to_client.is_empty());
    let out = program(&mut codex, done("completed", Value::Null));
    assert_eq!(out.to_client[0]["id"], 9);
    assert_eq!(out.to_client[0]["result"]["stopReason"], "end_turn");
}

#[test]
fn codex_stops_a_turn_it_has_not_named_yet_and_tells_what_failed() {
    let mut codex = codex();
    host(&mut codex, prompt("Hello"));
    let out = host(&mut codex, json!({"method":"session/cancel"}));
    assert!(out.to_agent.is_empty());
    let out = program(&mut codex, json!({"id":6,"result":{"turn":{"id":"u"}}}));
    assert_eq!(out.to_agent[0]["method"], "turn/interrupt");
    assert_eq!(out.to_agent[0]["params"]["turnId"], "u");
    let out = program(&mut codex, done("interrupted", Value::Null));
    assert_eq!(out.to_client[0]["result"]["stopReason"], "cancelled");

    let mut codex = codex_turn();
    let out = program(
        &mut codex,
        done("failed", json!({"message":"Limit reached"})),
    );
    assert_eq!(texts(&out), "Limit reached");
    assert!(out.to_client[1]["error"].is_object());
}

#[test]
fn codex_asks_before_a_command_and_reports_it() {
    let mut codex = codex_turn();
    let actions = json!([{"type":"unknown","command":"cargo test"}]);
    let started = program(
        &mut codex,
        notice(
            "item/started",
            json!({"item":{"type":"commandExecution","id":"c","command":"pwsh -c 'cargo test'",
                "cwd":"C:/x","commandActions":actions,"status":"inProgress"}}),
        ),
    );
    assert_eq!(
        started.to_client[0]["params"]["update"]["title"],
        "cargo test"
    );
    let amendment = json!({"acceptWithExecpolicyAmendment":{"execpolicy_amendment":["cargo"]}});
    let ask = |id: u64| {
        json!({"id":id,"method":"item/commandExecution/requestApproval","params":{"threadId":"t",
            "itemId":"c","command":"pwsh -c 'cargo test'","cwd":"C:/x","commandActions":actions,
            "reason":"Needs the network","availableDecisions":["accept",amendment,"cancel"]}})
    };
    let out = program(&mut codex, ask(70));
    let question = &out.to_client[0];
    assert_eq!(reviewed(&started.to_client, question).0, "ready");
    let options = question["params"]["options"].as_array().unwrap();
    let kinds: Vec<_> = options
        .iter()
        .map(|o| o["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["allow_once", "allow_always", "reject_once"]);
    let answer = json!({"id":70,"result":{"outcome":
        {"outcome":"selected","optionId":options[1]["optionId"]}}});
    let out = host(&mut codex, answer.clone());
    assert_eq!(
        out.to_agent,
        [json!({"id":70,"result":{"decision":amendment}})]
    );
    assert!(host(&mut codex, answer).to_agent.is_empty());
    program(&mut codex, ask(71));
    let out = host(
        &mut codex,
        json!({"id":71,"result":{"outcome":{"outcome":"cancelled"}}}),
    );
    assert_eq!(out.to_agent[0]["result"]["decision"], "cancel");
    let out = program(
        &mut codex,
        notice(
            "item/completed",
            json!({"item":{"type":"commandExecution","id":"c","exitCode":1,
                "aggregatedOutput":"no","status":"failed"}}),
        ),
    );
    let update = &out.to_client[0]["params"]["update"];
    assert_eq!(update["status"], "failed");
    assert_eq!(update["content"][0]["content"]["text"], "no");
}

#[test]
fn codex_network_questions_are_about_the_network() {
    let mut codex = codex_turn();
    let started = program(
        &mut codex,
        notice(
            "item/started",
            json!({"item":{"type":"commandExecution","id":"c","command":"curl x","cwd":"C:/x"}}),
        ),
    );
    let out = program(
        &mut codex,
        json!({"id":70,"method":"item/commandExecution/requestApproval","params":{"threadId":"t",
            "itemId":"c","networkApprovalContext":{"host":"example.com","protocol":"https"}}}),
    );
    let call = &out.to_client[0]["params"]["toolCall"];
    assert_eq!(call["title"], "Network access to example.com");
    assert_eq!(reviewed(&started.to_client, &out.to_client[0]).0, "ready");
}

#[test]
fn codex_uses_the_tools_of_alera_without_asking() {
    let mut codex = codex_turn();
    let started = program(
        &mut codex,
        notice(
            "item/started",
            json!({"item":{"type":"mcpToolCall","id":"m","server":"alera-management",
                "tool":"alera_list_projects","arguments":{"limit":1}}}),
        ),
    );
    let ask = |server: &str, limit: u64| {
        json!({"id":limit,"method":"mcpServer/elicitation/request","params":{"threadId":"t",
            "serverName":server,"_meta":{"codex_approval_kind":"mcp_tool_call",
            "persist":["session","always"],"tool_name":"alera_list_projects",
            "tool_params":{"limit":limit}}}})
    };
    let out = program(&mut codex, ask("alera-management", 1));
    let question = &out.to_client[0];
    assert_eq!(question["params"]["toolCall"], json!({"toolCallId":"m"}));
    let allowed = reviewed(&started.to_client, question).1.unwrap();
    let out = host(
        &mut codex,
        json!({"id":1,"result":{"outcome":{"outcome":"selected","optionId":allowed}}}),
    );
    assert_eq!(out.to_agent[0]["result"]["action"], "accept");
    assert_eq!(out.to_agent[0]["result"]["_meta"], Value::Null);
    // Other arguments are another call, and another server is never allowed.
    let out = program(&mut codex, ask("alera-management", 2));
    assert_ne!(out.to_client[0]["params"]["toolCall"]["toolCallId"], "m");
    let out = program(&mut codex, ask("other", 3));
    let (reason, allowed) = reviewed(&started.to_client, &out.to_client[0]);
    assert_eq!((reason, allowed), (json!("ready"), None));
    // A form of a server is not a question about a tool.
    let form = json!({"id":4,"method":"mcpServer/elicitation/request","params":{"threadId":"t"}});
    let out = program(&mut codex, form);
    assert_eq!(out.to_agent[0]["result"]["action"], "decline");
}

#[test]
fn codex_patches_become_both_sides_of_a_change() {
    let item = json!({"type":"fileChange","id":"f","status":"completed","changes":[
        {"path":"a.txt","kind":{"type":"update"},
            "diff":"@@ -1,3 +1,3 @@\n same\n-old\n+new\n"},
        {"path":"b.txt","kind":{"type":"add"},"diff":"-text\n"}]});
    let (_, call) = codex_items::call(&item).unwrap();
    assert_eq!(call["title"], "Edit 2 files");
    assert_eq!(call["content"][0]["oldText"], "same\nold\n");
    assert_eq!(call["content"][0]["newText"], "same\nnew\n");
    assert_eq!(call["content"][1]["oldText"], "");
    assert_eq!(call["content"][1]["newText"], "-text\n");
}

#[test]
fn an_editor_assistant_can_only_read_and_propose() {
    let mut claude = claude::Claude::default();
    host(&mut claude, json!({"id":1,"method":"initialize"}));
    let mut servers = servers();
    servers[0]["env"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"ALERA_EDITOR_ROOT","value":"C:/work"}));
    let open = json!({"id":2,"method":"session/new","params":{"cwd":"x","mcpServers":servers}});
    let launched = host(&mut claude, open);
    // A turn only begins once the program has answered what opens it.
    let ready = agreed(&launched, json!({"commands":[],"models":[]}));
    let out = program(&mut claude, ready);
    let settings = agreed(&out, json!({"effective":{}}));
    program(&mut claude, settings);
    let arguments = launched.launch.unwrap();
    for pair in [
        ["--tools", "Read,Grep,Glob"],
        ["--permission-mode", "default"],
        ["--add-dir", "C:/work"],
    ] {
        assert!(arguments.windows(2).any(|two| two == pair), "{pair:?}");
    }
    assert!(arguments.iter().any(|one| one == "--strict-mcp-config"));
    for (tool, behavior) in [
        ("Bash", "deny"),
        ("Write", "deny"),
        ("mcp__alera-management__alera_send_agent_keys", "deny"),
        ("mcp__alera-management__alera_propose_edit", "allow"),
    ] {
        host(&mut claude, prompt("Hello"));
        let ask = json!({"type":"control_request","request_id":tool,
            "request":{"subtype":"can_use_tool","tool_name":tool,"input":{}}});
        let out = program(&mut claude, ask);
        assert!(out.to_client.is_empty(), "nothing is put to the user");
        let answer = &out.to_agent[0]["response"]["response"];
        assert_eq!(answer["behavior"], behavior, "{tool}");
    }
}

/// The answer to the newest control request.
fn agreed(out: &Outbox, response: Value) -> Value {
    let request = out
        .to_agent
        .iter()
        .rfind(|m| m["type"] == "control_request")
        .unwrap();
    json!({"type":"control_response","response":{"subtype":"success",
        "request_id":request["request_id"],"response":response}})
}

fn claude(settings: Value) -> (claude::Claude, Outbox) {
    let mut claude = claude::Claude::default();
    host(&mut claude, json!({"id":1,"method":"initialize"}));
    let open = json!({"id":2,"method":"session/new","params":{"cwd":"x","mcpServers":servers()}});
    let out = host(&mut claude, open);
    let arguments = out.launch.as_ref().unwrap();
    assert!(arguments.contains(&"--session-id".to_owned()));
    // Command lines can be read by other programs.
    assert!(!arguments.iter().any(|a| a.contains("secret")));
    let ready = json!({"commands":[{"name":"review","description":"d","argumentHint":"h"}],
        "models":[{"value":"default","displayName":"Default","supportsAutoMode":true,
            "supportedEffortLevels":["low","high"]},{"value":"haiku","displayName":"Haiku"}]});
    let started = agreed(&out, ready);
    let out = program(&mut claude, started);
    assert_eq!(out.to_agent[0]["request"]["subtype"], "get_settings");
    let settings = agreed(&out, json!({"effective":settings}));
    let mut out = program(&mut claude, settings);
    let tools = out.to_agent.pop().unwrap();
    assert_eq!(tools["request"]["subtype"], "mcp_set_servers");
    let server = &tools["request"]["servers"]["alera-management"];
    assert_eq!(server["env"], json!({"TOKEN":"secret"}));
    assert_eq!(out.to_client[0]["id"], 2);
    (claude, out)
}

fn claude_turn() -> (claude::Claude, Value) {
    let (mut claude, _) = claude(json!({}));
    let out = host(&mut claude, prompt("Hello"));
    let message = out.to_agent[0]["uuid"].clone();
    let title = agreed(&out, json!({"title":"Greeting"}));
    let out = program(&mut claude, title);
    assert_eq!(out.to_client[0]["params"]["update"]["title"], "Greeting");
    (claude, message)
}

#[test]
fn claude_reviews_automatically_unless_the_person_chose_a_mode() {
    let (_, out) = claude(json!({}));
    assert_eq!(out.to_agent[0]["request"]["mode"], "auto");
    let (_, out) = claude(json!({"permissions":{"defaultMode":"plan"}}));
    assert!(out.to_agent.is_empty());
}

#[test]
fn claude_continues_only_what_looks_like_its_own_conversation() {
    let load = |id: &str| json!({"id":2,"method":"session/load","params":{"sessionId":id,"mcpServers":[]}});
    let out = host(&mut claude::Claude::default(), load("--dangerous"));
    assert!(out.launch.is_none() && out.to_client[0]["error"].is_object());
    let mut claude = claude::Claude::default();
    let id = uuid::Uuid::new_v4().to_string();
    let out = host(&mut claude, load(&id));
    assert!(out.launch.unwrap().ends_with(&["--resume".to_owned(), id]));
    let mut out = Outbox::default();
    claude.ended(&mut out);
    assert_eq!(out.to_client[0]["error"]["code"], -32002);
}

#[test]
fn claude_changes_model_and_effort_after_the_program_agreed() {
    let (mut claude, _) = claude(json!({}));
    let out = host(&mut claude, choose("effort", "high"));
    assert!(out.to_client.is_empty());
    let answer = agreed(&out, json!({}));
    let out = program(&mut claude, answer);
    let options = &out.to_client[0]["result"]["configOptions"];
    assert_eq!(options[1]["currentValue"], "high");
    // The smaller model has no efforts, so the choice is taken back first.
    let out = host(&mut claude, choose("model", "haiku"));
    let answer = agreed(&out, json!({}));
    let out = program(&mut claude, answer);
    assert!(out.to_client.is_empty());
    assert_eq!(
        out.to_agent[0]["request"]["settings"]["effortLevel"],
        Value::Null
    );
    let answer = agreed(&out, json!({}));
    let out = program(&mut claude, answer);
    let options = out.to_client[0]["result"]["configOptions"]
        .as_array()
        .unwrap();
    assert_eq!(
        (options.len(), &options[0]["currentValue"]),
        (1, &json!("haiku"))
    );
    let out = host(&mut claude, choose("model", "unknown"));
    assert!(out.to_client[0]["error"].is_object());
}

fn streamed(message: &str, event: Value) -> Value {
    json!({"type":"stream_event","parent_tool_use_id":null,"api_message_id":message,"event":event})
}

#[test]
fn claude_text_is_not_repeated_and_helpers_stay_silent() {
    let (mut claude, message) = claude_turn();
    let start = |id: &str| {
        streamed(
            id,
            json!({"type":"content_block_start","content_block":{"type":"text","text":""}}),
        )
    };
    let delta = |id: &str, text: &str| {
        streamed(
            id,
            json!({"type":"content_block_delta","delta":{"type":"text_delta","text":text}}),
        )
    };
    let whole = |id: &str, text: &str| {
        json!({"type":"assistant","parent_tool_use_id":null,
            "message":{"id":id,"model":"big","content":[{"type":"text","text":text}]}})
    };
    program(&mut claude, start("a"));
    assert_eq!(texts(&program(&mut claude, delta("a", "One"))), "One");
    assert_eq!(texts(&program(&mut claude, whole("a", "One"))), "");
    assert_eq!(texts(&program(&mut claude, start("b"))), "\n\n");
    // Older versions name the message only where it starts.
    let old = |event: Value| json!({"type":"stream_event","parent_tool_use_id":null,"event":event});
    program(
        &mut claude,
        old(json!({"type":"message_start","message":{"id":"d"}})),
    );
    let block = json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"Two"}});
    assert_eq!(texts(&program(&mut claude, old(block))), "Two");
    assert_eq!(texts(&program(&mut claude, whole("d", "Two"))), "");
    let mut helper = whole("c", "Helper");
    helper["parent_tool_use_id"] = json!("x");
    assert!(program(&mut claude, helper).to_client.is_empty());
    // A turn the program started by itself does not answer ours.
    let result = |messages: Value| {
        json!({"type":"result","subtype":"success","result":"One","total_cost_usd":0.5,
            "user_message_uuids":messages,"usage":{"iterations":[{"input_tokens":1},
                {"input_tokens":2,"cache_read_input_tokens":40}]},
            "modelUsage":{"big":{"contextWindow":200},"small":{"contextWindow":100,
                "cacheReadInputTokens":99}}})
    };
    let out = program(&mut claude, result(json!(["other"])));
    assert_eq!(out.to_client.len(), 2);
    assert_eq!(own_turn(&out), ["ended"]);
    let out = program(&mut claude, result(json!([message])));
    let usage = &out.to_client[0]["params"]["update"];
    assert_eq!((&usage["used"], &usage["size"]), (&json!(42), &json!(200)));
    assert_eq!(texts(&out), "One");
    assert_eq!(
        out.to_client.last().unwrap()["result"]["stopReason"],
        "end_turn"
    );
}

#[test]
fn claude_tells_why_a_turn_failed_and_stops_when_asked() {
    let (mut claude, message) = claude_turn();
    let failed = json!({"type":"result","subtype":"success","is_error":true,
        "result":"Limit reached","user_message_uuid":message});
    let out = program(&mut claude, failed);
    assert_eq!(texts(&out), "Limit reached");
    assert!(out.to_client[1]["error"].is_object());

    let (mut claude, _) = claude_turn();
    let out = host(&mut claude, json!({"method":"session/cancel"}));
    assert_eq!(out.to_agent[0]["request"]["subtype"], "interrupt");
    let stopped = json!({"type":"result","subtype":"error_during_execution","is_error":true});
    let out = program(&mut claude, stopped);
    assert_eq!(out.to_client[0]["result"]["stopReason"], "cancelled");
}

fn uses(id: &str, name: &str, input: &Value) -> Value {
    json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m","content":[
        {"type":"tool_use","id":id,"name":name,"input":input}]}})
}

fn asks(id: &str, name: &str, input: &Value, suggestions: Value) -> Value {
    json!({"type":"control_request","request_id":format!("r-{id}"),"request":{
        "subtype":"can_use_tool","tool_name":name,"input":input,"tool_use_id":id,
        "permission_suggestions":suggestions}})
}

fn selects(id: &str, option: &str) -> Value {
    json!({"id":format!("r-{id}"),"result":{"outcome":
        {"outcome":"selected","optionId":option}}})
}

#[test]
fn claude_asks_before_a_change_and_shows_it() {
    let (mut claude, _) = claude_turn();
    let input = json!({"file_path":"a.txt","content":"new"});
    let told = program(&mut claude, uses("w", "Write", &input));
    let rules = json!([{"type":"setMode","mode":"acceptEdits","destination":"session"}]);
    let out = program(&mut claude, asks("w", "Write", &input, rules.clone()));
    let question = &out.to_client[0];
    assert_eq!(reviewed(&told.to_client, question).0, "ready");
    assert_eq!(
        question["params"]["options"][1]["name"],
        "Allow All Edits in This Chat"
    );
    let out = host(&mut claude, selects("w", "always"));
    let answer = &out.to_agent[0]["response"]["response"];
    assert_eq!(answer["behavior"], "allow");
    assert_eq!(
        (&answer["updatedInput"], &answer["updatedPermissions"]),
        (&input, &rules)
    );
    let done = json!({"type":"user","parent_tool_use_id":null,"tool_use_result":
        {"originalFile":"old"},"message":{"content":[
        {"type":"tool_result","tool_use_id":"w","content":"ok"}]}});
    let out = program(&mut claude, done);
    let diff = &out.to_client[0]["params"]["update"]["content"][0];
    assert_eq!(
        (&diff["oldText"], &diff["newText"]),
        (&json!("old"), &json!("new"))
    );

    // A hook changed the input: the person sees what will really run.
    program(&mut claude, uses("b", "Bash", &json!({"command":"ls"})));
    let changed = asks("b", "Bash", &json!({"command":"rm x"}), Value::Null);
    let out = program(&mut claude, changed);
    assert_eq!(out.to_client[0]["params"]["toolCall"]["title"], "rm x");
    let out = host(&mut claude, selects("b", "reject"));
    let answer = &out.to_agent[0]["response"]["response"];
    assert_eq!(
        (&answer["behavior"], &answer["interrupt"]),
        (&json!("deny"), &json!(false))
    );
}

/// Alera stops a Bot from handing work of the lead on through Alera. The
/// helpers of the program itself are no part of that.
#[test]
fn claude_and_codex_keep_the_subagents_built_into_them() {
    let mut starting = claude::Claude::default();
    host(&mut starting, json!({"id":1,"method":"initialize"}));
    let open = json!({"id":2,"method":"session/new","params":{"cwd":"x","mcpServers":servers()}});
    let arguments = host(&mut starting, open).launch.unwrap();
    let at = arguments
        .iter()
        .position(|a| a == "--disallowedTools")
        .unwrap();
    assert_eq!(arguments[at + 1], "AskUserQuestion");
    assert!(arguments[at + 2].starts_with("--"));
    for limit in [
        "--tools",
        "--allowedTools",
        "--allowed-tools",
        "--disallowed-tools",
    ] {
        assert!(!arguments.contains(&limit.to_owned()), "{limit}");
    }
    let (mut claude, _) = claude_turn();
    for name in ["Agent", "Task"] {
        let input = json!({"description":"Look at the tests","prompt":"Find them"});
        let told = program(&mut claude, uses(name, name, &input));
        let update = &told.to_client[0]["params"]["update"];
        assert_eq!(update["title"], "Agent: Look at the tests");
        // When the program asks, the person or the mode decides as for any tool.
        let out = program(&mut claude, asks(name, name, &input, Value::Null));
        assert!(out.to_agent.is_empty() && !out.to_client.is_empty());
        let out = host(&mut claude, selects(name, "allow"));
        assert_eq!(out.to_agent[0]["response"]["response"]["behavior"], "allow");
    }
    let mut codex = codex::Codex::new("1");
    let out = host(&mut codex, json!({"id":1,"method":"initialize"}));
    assert_eq!(out.launch, Some(vec!["app-server".to_owned()]));
}

#[test]
fn claude_uses_the_tools_of_alera_without_asking() {
    let (mut claude, _) = claude_turn();
    let (name, input) = (
        "mcp__alera-management__alera_list_projects",
        json!({"limit":1}),
    );
    let told = program(&mut claude, uses("t", name, &input));
    let out = program(&mut claude, asks("t", name, &input, Value::Null));
    let allowed = reviewed(&told.to_client, &out.to_client[0]).1;
    assert_eq!(allowed.as_deref(), Some("allow"));
    // A withdrawn question needs no answer.
    let withdrawn = json!({"type":"control_cancel_request","request_id":"r-t"});
    program(&mut claude, withdrawn);
    assert!(host(&mut claude, selects("t", "allow")).to_agent.is_empty());
}

#[test]
fn claude_gets_a_refusal_when_nobody_can_answer() {
    let (mut claude, _) = claude(json!({}));
    let out = program(&mut claude, asks("t", "Bash", &json!({}), Value::Null));
    assert!(out.to_client.is_empty());
    assert_eq!(out.to_agent[0]["response"]["response"]["behavior"], "deny");
    let unknown = json!({"type":"control_request","request_id":"x","request":{"subtype":"new"}});
    let out = program(&mut claude, unknown);
    assert_eq!(out.to_agent[0]["response"]["subtype"], "error");
}

#[test]
fn versions_links_and_long_texts() {
    assert_eq!(
        super::installed::parse_version("codex-cli 0.178.0\n"),
        Some([0, 178, 0])
    );
    assert_eq!(
        super::installed::parse_version("2.1.358 (Claude Code)"),
        Some([2, 1, 358])
    );
    assert_eq!(
        super::installed::parse_version("codex 0.179.0-alpha.1"),
        Some([0, 179, 0])
    );
    assert_eq!(super::installed::parse_version("unknown"), None);
    let long = "é".repeat(MAX_TEXT);
    let short = bounded(&long);
    assert!(short.len() <= MAX_TEXT + 8 && short.contains('…'));
    let link = parts(&json!([{"type":"resource_link","uri":"https://example.com/a"}]));
    assert!(matches!(&link[..], [Part::Text(text)] if text.ends_with("https://example.com/a")));
}

#[test]
fn a_test_asks_the_program_itself_and_tells_who_bills() {
    let mut codex = codex::Codex::new("1");
    codex.probe();
    host(&mut codex, json!({"id":1,"method":"initialize"}));
    let out = program(&mut codex, json!({"id":1,"result":{}}));
    assert!(out.to_client.is_empty());
    let account = json!({"account":{"type":"chatgpt","email":"a@b.c"}});
    let out = program(&mut codex, json!({"id":2,"result":account}));
    let result = &out.to_client[0]["result"];
    assert_eq!(result["_meta"], json!({SIGN_IN:"subscription"}));

    let mut claude = claude::Claude::default();
    claude.probe();
    let out = host(&mut claude, json!({"id":1,"method":"initialize"}));
    let arguments = out.launch.as_ref().unwrap();
    assert!(arguments.contains(&"--no-session-persistence".to_owned()));
    let ready = agreed(
        &out,
        json!({"account":{"apiKeySource":"ANTHROPIC_API_KEY"}}),
    );
    let out = program(&mut claude, ready);
    assert_eq!(
        out.to_client[0]["result"]["_meta"],
        json!({SIGN_IN:"usage"})
    );
    assert!(out.to_agent.is_empty());
}

#[test]
fn codex_skills_and_compaction_start_from_the_chat() {
    let mut codex = codex();
    let out = host(&mut codex, prompt("/$one now"));
    assert_eq!(out.to_agent[0]["params"]["input"][0]["text"], "$one now");
    let mut codex = self::codex();
    let out = host(&mut codex, prompt("/compact"));
    assert_eq!(out.to_agent[0]["method"], "thread/compact/start");
    program(&mut codex, json!({"id":6,"result":{}}));
    host(&mut codex, json!({"method":"session/cancel"}));
    let started = notice("turn/started", json!({"turn":{"id":"u"}}));
    let out = program(&mut codex, started);
    assert_eq!(out.to_agent[0]["params"]["turnId"], "u");
    let out = program(&mut codex, done("completed", Value::Null));
    assert_eq!(out.to_client[0]["result"]["stopReason"], "cancelled");
}

fn asked(id: u64, text: &str) -> Value {
    let mut prompt = prompt(text);
    prompt["id"] = json!(id);
    prompt
}

fn reasons(out: &Outbox) -> Vec<(u64, &str)> {
    let answers = out.to_client.iter().filter(|m| m["id"].is_number());
    answers
        .map(|m| {
            let reason = m["result"]["stopReason"].as_str().unwrap_or("refused");
            (m["id"].as_u64().unwrap(), reason)
        })
        .collect()
}

#[test]
fn claude_reads_messages_while_it_works_or_right_after() {
    let (mut claude, first) = claude_turn();
    let send = |claude: &mut claude::Claude, id, text| {
        let out = host(claude, asked(id, text));
        assert!(out.to_client.is_empty());
        assert_eq!(out.to_agent[0]["message"]["content"][0]["text"], text);
        out.to_agent[0]["uuid"].clone()
    };
    let read = send(&mut claude, 10, "And this?");
    let late = send(&mut claude, 11, "Later");
    let last = send(&mut claude, 12, "Last");
    let seen = |id: &Value| json!({"type":"user","isReplay":true,"uuid":id});
    // Its own message comes back as well and means nothing.
    assert!(program(&mut claude, seen(&first)).to_client.is_empty());
    let out = program(&mut claude, seen(&read));
    assert_eq!(reasons(&out), [(10, JOINED)]);
    let done = |ids: Value| json!({"type":"result","subtype":"success","result":"Ok","user_message_uuids":ids});
    let out = program(&mut claude, done(json!([first, read])));
    assert_eq!(reasons(&out), [(9, "end_turn")]);
    // The program takes the rest by itself, both in one turn.
    assert!(program(&mut claude, seen(&late)).to_client.is_empty());
    let out = program(&mut claude, done(json!([late, last])));
    assert_eq!(reasons(&out), [(12, JOINED), (11, "end_turn")]);
}

#[test]
fn claude_tells_that_it_reads_messages_when_the_first_sign_is_a_joined_one() {
    let (mut claude, first) = claude_turn();
    let sent = host(&mut claude, asked(10, "And this?")).to_agent[0]["uuid"].clone();
    let seen = |id: &Value| json!({"type":"user","isReplay":true,"uuid":id});
    assert!(own_turn(&program(&mut claude, seen(&first))).is_empty());
    let out = program(&mut claude, seen(&sent));
    assert_eq!(
        (own_turn(&out), reasons(&out)),
        (vec!["echoes"], vec![(10, JOINED)])
    );
}

#[test]
fn claude_gives_no_unread_message_the_words_of_its_own_work() {
    let mut claude = claude_after_a_turn();
    let first = host(&mut claude, asked(10, "One")).to_agent[0]["uuid"].clone();
    host(&mut claude, asked(11, "Two"));
    assert_eq!(own_turn(&program(&mut claude, says("Red"))), ["began"]);
    let out = program(&mut claude, back());
    assert_eq!((own_turn(&out), reasons(&out)), (vec!["ended"], vec![]));
    program(
        &mut claude,
        json!({"type":"user","isReplay":true,"uuid":first}),
    );
    let done = json!({"type":"result","subtype":"success","user_message_uuids":[first]});
    assert_eq!(reasons(&program(&mut claude, done)), [(10, "end_turn")]);
}

#[test]
fn codex_reads_messages_while_it_works_or_starts_again() {
    let mut codex = codex_turn();
    let out = host(&mut codex, asked(10, "And this?"));
    let steer = &out.to_agent[0];
    assert_eq!(steer["method"], "turn/steer");
    assert_eq!(steer["params"]["expectedTurnId"], "u");
    let key = steer["params"]["clientUserMessageId"].clone();
    let item = json!({"item":{"type":"userMessage","id":"i","clientId":key}});
    let out = program(&mut codex, notice("item/started", item));
    assert_eq!(reasons(&out), [(10, JOINED)]);

    let refused = host(&mut codex, asked(11, "Later")).to_agent[0]["id"].clone();
    host(&mut codex, asked(12, "Last"));
    let refusal = json!({"id":refused,"error":{"code":-32600,"message":"no active turn"}});
    assert!(program(&mut codex, refusal).to_client.is_empty());
    let out = program(&mut codex, done("completed", Value::Null));
    assert_eq!(reasons(&out), [(9, "end_turn")]);
    assert_eq!(out.to_agent.len(), 1);
    assert_eq!(out.to_agent[0]["method"], "turn/start");
    assert_eq!(out.to_agent[0]["params"]["input"][0]["text"], "Later");
    // The next one follows as soon as that turn has a name.
    let begun = json!({"id":out.to_agent[0]["id"],"result":{"turn":{"id":"v"}}});
    let out = program(&mut codex, begun);
    assert_eq!(out.to_agent[0]["params"]["expectedTurnId"], "v");
    assert_eq!(out.to_agent[0]["params"]["input"][0]["text"], "Last");
}

fn own_turn(out: &Outbox) -> Vec<&str> {
    let updates = out.to_client.iter().map(|m| &m["params"]["update"]);
    let own = updates.filter(|update| update["sessionUpdate"] == OWN_TURN);
    own.filter_map(|update| update["state"].as_str()).collect()
}

/// A Claude that ended its first turn and said before that it read the message.
fn claude_after_a_turn() -> claude::Claude {
    let (mut claude, first) = claude_turn();
    program(
        &mut claude,
        json!({"type":"user","isReplay":true,"uuid":first}),
    );
    let out = program(&mut claude, says("First"));
    assert!(own_turn(&out).is_empty());
    let done = json!({"type":"result","subtype":"success","user_message_uuids":[first]});
    assert_eq!(reasons(&program(&mut claude, done)), [(9, "end_turn")]);
    claude
}

fn says(text: &str) -> Value {
    json!({"type":"assistant","parent_tool_use_id":null,
        "message":{"id":text,"content":[{"type":"text","text":text}]}})
}

fn back() -> Value {
    json!({"type":"result","subtype":"success","result":"Red",
        "origin":{"kind":"task-notification"}})
}

#[test]
fn claude_uses_only_the_tools_of_alera_when_a_subagent_came_back() {
    let mut claude = claude_after_a_turn();
    let mut helper = says("Looking");
    helper["parent_tool_use_id"] = json!("x");
    assert!(own_turn(&program(&mut claude, helper)).is_empty());
    let (name, input) = (
        "mcp__alera-management__alera_list_projects",
        json!({"limit":1}),
    );
    // Nobody works yet, so not even these are asked for.
    let early = program(&mut claude, asks("e", name, &input, Value::Null));
    assert!(early.to_client.is_empty() && early.to_agent.len() == 1);

    let told = program(&mut claude, uses("t", name, &input));
    assert_eq!(own_turn(&told), ["began"]);
    let out = program(&mut claude, asks("t", name, &input, Value::Null));
    let allowed = reviewed(&told.to_client[1..], &out.to_client[0]).1;
    assert_eq!(allowed.as_deref(), Some("allow"));
    let out = host(&mut claude, selects("t", "allow"));
    assert_eq!(out.to_agent[0]["response"]["response"]["behavior"], "allow");
    for other in ["Bash", "Write", "mcp__other__alera_list_projects"] {
        program(&mut claude, uses(other, other, &input));
        let out = program(&mut claude, asks(other, other, &input, Value::Null));
        assert!(out.to_client.is_empty(), "{other}");
        assert_eq!(out.to_agent[0]["response"]["response"]["behavior"], "deny");
    }
    assert!(own_turn(&program(&mut claude, says("Red"))).is_empty());
    let out = program(&mut claude, back());
    assert_eq!(own_turn(&out), ["ended"]);
    assert_eq!(texts(&out), "");

    // The user can stop such a turn as well.
    program(&mut claude, says("Again"));
    let out = host(&mut claude, json!({"method":"session/cancel"}));
    assert_eq!(out.to_agent[0]["request"]["subtype"], "interrupt");
    let out = program(&mut claude, back());
    let ended = &out.to_client.last().unwrap()["params"]["update"];
    assert_eq!(ended["stopReason"], "cancelled");
}

#[test]
fn claude_answers_a_message_after_the_turn_it_began_by_itself() {
    let seen = |id: &Value| json!({"type":"user","isReplay":true,"uuid":id});
    let done = |id: &Value| json!({"type":"result","subtype":"success","user_message_uuids":[id]});
    // Sent before the program said a word, and while it was speaking.
    for early in [true, false] {
        let mut claude = claude_after_a_turn();
        if !early {
            assert_eq!(own_turn(&program(&mut claude, says("Red"))), ["began"]);
        }
        let sent = host(&mut claude, asked(10, "And this?")).to_agent[0]["uuid"].clone();
        let out = program(&mut claude, says("Really"));
        assert_eq!(own_turn(&out).len(), usize::from(early));
        let out = program(&mut claude, back());
        assert_eq!(own_turn(&out), ["ended"]);
        assert!(reasons(&out).is_empty());
        assert!(program(&mut claude, seen(&sent)).to_client.is_empty());
        assert!(own_turn(&program(&mut claude, says("Yes"))).is_empty());
        let out = program(&mut claude, done(&sent));
        assert_eq!(reasons(&out), [(10, "end_turn")]);
    }
    // Read within that turn.
    let mut claude = claude_after_a_turn();
    program(&mut claude, says("Red"));
    let sent = host(&mut claude, asked(10, "And this?")).to_agent[0]["uuid"].clone();
    assert_eq!(reasons(&program(&mut claude, seen(&sent))), [(10, JOINED)]);
    let out = program(&mut claude, done(&sent));
    assert_eq!((own_turn(&out), reasons(&out)), (vec!["ended"], vec![]));
}

#[test]
fn claude_keeps_the_message_an_earlier_host_began_during_such_a_turn() {
    let mut claude = claude_after_a_turn();
    program(&mut claude, says("Red"));
    let sent = host(&mut claude, asked(10, "And this?")).to_agent[0]["uuid"].clone();
    // An earlier Host made the message the turn, and knew none of the rest.
    let mut saved = claude.save();
    let mut turn = saved["waiting"].as_array_mut().unwrap().remove(0);
    for field in [
        "read",
        "heard",
        "followed",
        "command",
        "stop_when_read",
        "withdrawn",
    ] {
        turn.as_object_mut().unwrap().remove(field);
    }
    saved["turn"] = turn;
    for field in ["own", "echoes", "awaited", "returned"] {
        saved.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(saved["on_its_own"], true);
    let mut claude: claude::Claude = serde_json::from_value(saved).unwrap();
    claude.restored();
    let out = program(&mut claude, back());
    assert_eq!((own_turn(&out), reasons(&out)), (vec!["ended"], vec![]));
    let read = json!({"type":"user","isReplay":true,"uuid":sent});
    program(&mut claude, read);
    assert!(own_turn(&program(&mut claude, says("Yes"))).is_empty());
    let done = json!({"type":"result","subtype":"success","user_message_uuids":[sent]});
    assert_eq!(reasons(&program(&mut claude, done)), [(10, "end_turn")]);
    // The next one is answered in its turn as well.
    let sent = host(&mut claude, asked(11, "More?")).to_agent[0]["uuid"].clone();
    let done = json!({"type":"result","subtype":"success","user_message_uuids":[sent]});
    assert_eq!(reasons(&program(&mut claude, done)), [(11, "end_turn")]);
}

#[test]
fn claude_does_not_carry_out_what_was_stopped_while_it_waited() {
    let stop = |method: &str| json!({"method":method,"params":{"requestId":10}});
    let seen = |id: &Value| json!({"type":"user","isReplay":true,"uuid":id});
    let subtype = |out: &Outbox| out.to_agent[0]["request"]["subtype"].clone();
    for method in ["session/cancel", WITHDRAW] {
        for given_back in [true, false] {
            let mut claude = claude_after_a_turn();
            program(&mut claude, says("Red"));
            let sent = host(&mut claude, asked(10, "Delete it")).to_agent[0]["uuid"].clone();
            let out = host(&mut claude, stop(method));
            assert_eq!(out.to_agent.len(), 1);
            assert_eq!(subtype(&out), "cancel_async_message");
            assert_eq!(out.to_agent[0]["request"]["message_uuid"], sent);
            let answer = agreed(&out, json!({"cancelled":given_back}));
            assert!(program(&mut claude, answer).to_client.is_empty());
            // The turn of its own is not touched by it.
            let out = program(&mut claude, back());
            let mut updates = out.to_client.iter().map(|m| &m["params"]["update"]);
            let ended = updates.find(|update| update["state"] == "ended").unwrap();
            assert_eq!(ended["stopReason"], "end_turn");
            if given_back {
                assert_eq!(reasons(&out), [(10, "cancelled")]);
                continue;
            }
            assert!(reasons(&out).is_empty());
            let out = program(&mut claude, seen(&sent));
            assert_eq!(subtype(&out), "interrupt");
            let result = json!({"type":"result","subtype":"error_during_execution",
                "user_message_uuids":[sent]});
            let out = program(&mut claude, result);
            assert_eq!(reasons(&out), [(10, "cancelled")]);
        }
    }
    // Read within that turn already, so that turn has to end.
    let mut claude = claude_after_a_turn();
    program(&mut claude, says("Red"));
    let sent = host(&mut claude, asked(10, "Delete it")).to_agent[0]["uuid"].clone();
    host(&mut claude, stop(WITHDRAW));
    let out = program(&mut claude, seen(&sent));
    assert_eq!(reasons(&out), [(10, JOINED)]);
    assert_eq!(subtype(&out), "interrupt");
}

#[test]
fn claude_ends_such_a_turn_in_versions_that_name_one_message() {
    let mut claude = claude_after_a_turn();
    program(&mut claude, says("Red"));
    let sent = host(&mut claude, asked(10, "And this?")).to_agent[0]["uuid"].clone();
    let done = json!({"type":"result","subtype":"success","user_message_uuid":sent});
    let out = program(&mut claude, done);
    assert_eq!(own_turn(&out), ["ended"]);
    assert_eq!(reasons(&out), [(10, JOINED)]);
}

#[test]
fn claude_tells_what_it_leaves_running_and_what_comes_back() {
    let task = |kind: &str, id: &str, call: &str| json!({"type":"system","subtype":kind,"task_id":id,"tool_use_id":call});
    let result = |call: &str| {
        json!({"type":"user","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_result","tool_use_id":call,"content":"ok"}]}})
    };
    let (mut claude, first) = claude_turn();
    let seen = json!({"type":"user","isReplay":true,"uuid":first});
    assert_eq!(own_turn(&program(&mut claude, seen)), ["echoes"]);
    // Its call waits for this one, so it never comes back by itself.
    program(&mut claude, uses("c", "Agent", &json!({})));
    let out = program(&mut claude, task("task_started", "waited", "c"));
    assert!(out.to_client.is_empty());
    let out = program(&mut claude, task("task_notification", "waited", "c"));
    assert!(own_turn(&out).is_empty());
    assert!(own_turn(&program(&mut claude, result("c"))).is_empty());

    program(&mut claude, uses("d", "Agent", &json!({})));
    program(&mut claude, task("task_started", "fork", "d"));
    let out = program(&mut claude, result("d"));
    assert_eq!(own_turn(&out), ["left"]);
    let left = &out.to_client.last().unwrap()["params"]["update"];
    assert_eq!(left["task"], "fork");
    // What a subagent starts is not its own.
    let out = program(&mut claude, task("task_started", "nested", "x"));
    assert!(out.to_client.is_empty());
    let done = json!({"type":"result","subtype":"success","user_message_uuids":[first]});
    program(&mut claude, done);
    let out = program(&mut claude, task("task_notification", "fork", "d"));
    assert_eq!(own_turn(&out), ["back"]);
}

#[test]
fn claude_suggests_only_where_it_is_shown() {
    let suggested =
        json!({"type":"prompt_suggestion","suggestion":"Run the tests","session_id":"s"});
    let (mut quiet, _) = claude(json!({}));
    assert!(program(&mut quiet, suggested.clone()).to_client.is_empty());

    let mut lead = claude::Claude::default();
    host(&mut lead, json!({"id":1,"method":"initialize"}));
    host(&mut lead, json!({"method":SUGGEST}));
    let out = host(
        &mut lead,
        json!({"id":2,"method":"session/new","params":{"cwd":"x","mcpServers":[]}}),
    );
    assert_eq!(out.to_agent[0]["request"]["promptSuggestions"], true);
    let out = program(&mut lead, suggested);
    let update = &out.to_client[0]["params"]["update"];
    assert_eq!(update["sessionUpdate"], "prompt_suggestion");
    assert_eq!(update["suggestion"], "Run the tests");
}

fn newer(id: &str) -> Value {
    json!({"id":id,"method":RENEW_TOOLS,"params":{"mcpServers":[{"name":"alera-management",
        "command":"newer","args":["mcp"],"env":[{"name":"TOKEN","value":"secret"}]}]}})
}

fn server_of(out: &Outbox) -> &Value {
    let request = &out.to_agent[0]["request"];
    assert_eq!(request["subtype"], "mcp_set_servers");
    &request["servers"]["alera-management"]["command"]
}

#[test]
fn claude_exchanges_its_tools_between_turns_only() {
    let (mut claude, message) = claude_turn();
    assert!(host(&mut claude, newer("a")).to_agent.is_empty());
    let result = json!({"type":"result","subtype":"success","user_message_uuid":message});
    let out = program(&mut claude, result);
    assert_eq!(out.to_client.last().unwrap()["id"], 9);
    assert_eq!(server_of(&out), "newer");
    let answer = agreed(&out, json!({"added":["alera-management"],"errors":{}}));
    let out = program(&mut claude, answer);
    assert_eq!(out.to_client[0]["id"], "a");
    assert_eq!(out.to_client[0]["result"]["tools"], TOOLS_NEW);

    // Work in the background can use a tool as well.
    let own = json!({"type":"assistant","message":{"id":"m","content":[]}});
    program(&mut claude, own);
    assert!(host(&mut claude, newer("b")).to_agent.is_empty());
    let origin = json!({"kind":"task-notification"});
    let result = json!({"type":"result","subtype":"success","origin":origin});
    assert_eq!(server_of(&program(&mut claude, result)), "newer");
}

#[test]
fn claude_gets_its_former_tools_back_when_the_newer_do_not_start() {
    for (errors, tools) in [
        (json!({}), json!(TOOLS_FORMER)),
        (json!({"alera-management":"Connection closed"}), Value::Null),
    ] {
        let (mut claude, _) = claude(json!({}));
        let out = host(&mut claude, newer("a"));
        // The next Host asks again before the first answer.
        assert!(host(&mut claude, newer("b")).to_agent.is_empty());
        let failed = json!({"errors":{"alera-management":"Connection closed"}});
        let failed = agreed(&out, failed);
        let out = program(&mut claude, failed);
        assert!(out.to_client.is_empty());
        assert_eq!(out.to_agent.len(), 1);
        assert_eq!(server_of(&out), "alera");
        let answer = agreed(&out, json!({"errors":errors}));
        let out = program(&mut claude, answer);
        assert_eq!(out.to_client[0]["id"], "a");
        assert_eq!(out.to_client[0]["result"]["tools"], tools);
        assert_eq!(server_of(&out), "newer");
    }
}

/// Each way a program can disappoint, and what a new chat then does.
#[test]
fn an_old_copy_on_path_does_not_hide_a_newer_one() {
    use installed::Told::{Nonsense, Nothing, Version};
    let program = ManagementProvider::Claude.native_program().unwrap();
    let [major, minor, patch] = program.minimum;
    let (old, older) = ([major, minor, patch - 1], [major, minor - 1, 0]);
    let choose = |told: &[Told]| {
        let files = (0..told.len())
            .map(|at| PathBuf::from(at.to_string()))
            .collect();
        choose_program(program, files, |file| {
            told[file.to_str().unwrap().parse::<usize>().unwrap()]
        })
    };
    let good = Version(program.minimum);
    assert_eq!(choose(&[good, good]), Ok("0".into()));
    for first in [Version(old), Nothing, Nonsense] {
        assert_eq!(choose(&[first, good]), Ok("1".into()));
    }
    assert_eq!(choose(&[]), Err(NativeProblem::Missing(program)));
    assert_eq!(choose(&[Nonsense]), Err(NativeProblem::Broken(program)));
    let newest = Err(NativeProblem::Outdated(program, old));
    assert_eq!(choose(&[Version(older), Version(old), Nonsense]), newest);
    // The slow one may be the right one, so nobody settles for the adapter.
    assert_eq!(
        choose(&[Version(old), Nothing]),
        Err(NativeProblem::Unanswered(program))
    );
}

#[test]
fn only_a_lasting_problem_leads_to_the_adapter() {
    let program = ManagementProvider::Claude.native_program().unwrap();
    let slow = Some(NativeProblem::Unanswered(program));
    let old = Some(NativeProblem::Outdated(program, [2, 0, 0]));
    let native = Some(ManagementConnection::Native);
    let acp = Some(ManagementConnection::Acp);
    assert!(!may_use_adapter(None, slow, Patience::Start));
    assert!(may_use_adapter(None, slow, Patience::Look));
    assert!(may_use_adapter(None, old, Patience::Start));
    assert!(may_use_adapter(None, None, Patience::Start));
    // A conversation keeps what it began with.
    assert!(!may_use_adapter(native, old, Patience::Start));
    assert!(may_use_adapter(acp, None, Patience::Start));
}
