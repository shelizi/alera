use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{call, prompts, room};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState as State, BotWakeCause, ManagementBot, ManagementStoredEvent,
    RoomDelivery,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};

#[path = "room_several_bots_tests.rs"]
mod several_bots;

/// "Scout" leads. "Helper" answers in a chat of its own.
pub(super) struct Team {
    pub fixture: Fixture,
    pub lead_generation: String,
    pub lead_token: String,
    pub helper: String,
    helper_chat: String,
    helper_generation: String,
    helper_token: String,
    cursor: i64,
}

impl Team {
    pub async fn new() -> Self {
        let mut fixture = room().await;
        let store = fixture.actor.runtime_store.clone();
        store.save_room_lead(&fixture.bot, false).await.unwrap();
        fixture
            .actor
            .management_agent
            .test_begin_action_turn(&fixture.generation);
        let [helper, chat] = [(); 2].map(|_| uuid::Uuid::new_v4().to_string());
        store
            .create_management_session(&chat, ManagementProvider::Claude, "Helper", true)
            .await
            .unwrap();
        let (generation, token) = fixture.actor.management_agent.test_named_capability(&chat);
        store
            .begin_management_native_open(&chat, &generation, None)
            .await
            .unwrap();
        let bot = ManagementBot {
            id: helper.clone(),
            name: "Helper".into(),
            purpose: "Knows the build".into(),
            session_ids: vec![chat.clone()],
            own_session_ids: vec![chat.clone()],
            ..Default::default()
        };
        store
            .edit_management_bots(None, |all| {
                all.bots.push(bot);
                Ok(())
            })
            .await
            .unwrap();
        store.set_room_chat(&helper, &chat).await.unwrap();
        Self {
            lead_generation: fixture.generation.clone(),
            lead_token: fixture.token.clone(),
            fixture,
            helper,
            helper_chat: chat,
            helper_generation: generation,
            helper_token: token,
            cursor: 1,
        }
    }

    async fn tool(&mut self, lead: bool, tool: &str, arguments: Value) -> Result<Value, String> {
        let (generation, token) = match lead {
            true => (&self.lead_generation, &self.lead_token),
            false => (&self.helper_generation, &self.helper_token),
        };
        let request = json!({"generation":generation,"capability":token,"tool":tool,
            "arguments":arguments});
        self.fixture
            .actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .map_err(|error| error.to_string())
    }

    /// Its program began with what it was sent.
    fn helper_works(&self) {
        let agent = &self.fixture.actor.management_agent;
        agent.test_begin_action_turn(&self.helper_generation);
    }

    async fn tick(&mut self) {
        self.fixture.actor.handle_room_tick(Utc::now()).await;
    }

    /// Gives the work out. Returns its ID and that of its message.
    async fn give(&mut self, more: Value) -> (String, String) {
        let mut arguments =
            json!({"botId":self.helper,"title":"CI","text":"/compact is slow, look why"});
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        let given = self
            .tool(true, "alera.assign_bot", arguments)
            .await
            .unwrap();
        self.tick().await;
        let of = |key: &str| given[key].as_str().unwrap().to_owned();
        (of("assignmentId"), of("messageId"))
    }

    fn read_by_helper(&self) -> Vec<Value> {
        let events = self
            .fixture
            .actor
            .management_agent
            .test_events(&self.helper_generation);
        events
            .into_iter()
            .filter(|event| event["kind"] == "userPrompt")
            .collect()
    }

    async fn end(&mut self, message: &str, text: &str, stop: &str) {
        let events = [
            json!({"kind":"userPrompt","origin":"room","message":message,"text":"x"}),
            json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}),
            json!({"kind":"promptFinished","stopReason":stop}),
        ];
        let first = self.cursor;
        self.cursor += events.len() as i64;
        let events: Vec<_> = (first..)
            .zip(events)
            .map(|(cursor, event)| ManagementStoredEvent { cursor, event })
            .collect();
        let store = self.fixture.actor.runtime_store.clone();
        store
            .append_management_history(&self.helper_chat, &self.helper_generation, &events)
            .await
            .unwrap();
        self.fixture
            .actor
            .management_agent
            .test_end_turn(&self.helper_generation);
        self.tick().await;
    }

    async fn work(&self, id: &str) -> BotAssignment {
        let store = &self.fixture.actor.runtime_store;
        store.bot_assignment(id).await.unwrap().unwrap()
    }

    async fn delivery(&self, id: &str) -> Option<RoomDelivery> {
        let store = &self.fixture.actor.runtime_store;
        store.room_message(id).await.unwrap().unwrap().delivery
    }
}

#[tokio::test]
async fn a_bot_does_work_of_the_lead_and_the_lead_checks_it() {
    let mut team = Team::new().await;
    let bots = team.tool(true, "alera.list_bots", json!({})).await.unwrap();
    assert_eq!(bots["items"][0]["isLead"], true);
    let rule = crate::management_lead_rules::OTHER_BOTS;
    assert_eq!(bots["howToAssign"], rule);
    assert!(rule.contains("check the report, then accept it"));
    assert!(rule.contains("It cannot hand the work on"));
    assert!(rule.contains("exact words of the user, unchanged"));
    team.helper_works();
    let other = team.tool(false, "alera.list_bots", json!({})).await;
    let helper = &team.fixture.actor.management_agent;
    helper.test_end_turn(&team.helper_generation);
    assert_eq!(other.unwrap()["howToAssign"], Value::Null);
    assert_eq!(bots["items"][1]["name"], "Helper");
    // The user did not agree to share it.
    assert_eq!(bots["items"][1]["purpose"], "");

    let (work, message) = team.give(json!({"projectId":"project"})).await;
    assert_eq!(team.work(&work).await.state, State::Running);
    assert_eq!(team.delivery(&message).await, Some(RoomDelivery::Answering));
    let read = team.read_by_helper();
    let text = read[0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("[Alera] Scout, the lead of the group chat, gave you work: \"CI\"."),
        "{text}"
    );
    assert!(text.contains("It is about the project Fixture."));
    assert!(text.contains("This does not concern the subagents built into your own program"));
    assert!(text.ends_with("Message from the lead Scout:\n/compact is slow, look why"));
    // What the apps show in the chat of that Bot.
    let shown = alera_core::room_prompt_words::room_prompt_words(&text).unwrap();
    assert_eq!(
        (shown.words, shown.lead),
        ("/compact is slow, look why", Some("Scout"))
    );

    let busy = json!({"botId":team.helper,"text":"More"});
    let busy = team.tool(true, "alera.assign_bot", busy).await.unwrap_err();
    assert!(busy.contains("already works"), "{busy}");
    let shown = team.tool(true, "alera.list_bots", json!({})).await.unwrap();
    assert_eq!(shown["items"][1]["worksOn"]["title"], "CI");

    let page = call(&mut team.fixture, "roomMessages", json!({}))
        .await
        .unwrap();
    let card = &page["assignments"][0];
    assert_eq!(card["workerBotId"], json!(team.helper));
    assert_eq!(card["profileName"], "Helper");
    assert_eq!(card["agentType"], "claude");
    assert_eq!(card["activity"]["state"], "working");
    assert_eq!(
        (&card["canBeTold"], &card["canClose"]),
        (&json!(true), &json!(false))
    );

    team.end(&message, "The cache was cold.", "end_turn").await;
    let done = team.work(&work).await;
    assert_eq!(
        (done.state, done.report.as_deref()),
        (State::Reported, Some("The cache was cold."))
    );
    let page = call(&mut team.fixture, "roomMessages", json!({}))
        .await
        .unwrap();
    let said = page["messages"].as_array().unwrap();
    let reports: Vec<_> = said
        .iter()
        .filter(|m| m["text"] == "The cache was cold.")
        .collect();
    assert_eq!(
        (reports.len(), &reports[0]["author"]),
        (1, &json!("worker"))
    );

    // The lead hears of it once and accepts it.
    team.fixture
        .actor
        .management_agent
        .test_end_turn(&team.lead_generation);
    team.fixture.actor.bot_wakes.enabled = true;
    for later in [11, 14] {
        team.fixture
            .actor
            .handle_bot_wake_tick(Utc::now() + Duration::seconds(later))
            .await;
    }
    let told = prompts(&team.fixture);
    assert_eq!(told.len(), 1);
    let told = told[0]["text"].as_str().unwrap();
    assert!(
        told.contains("Bot: Helper\nProject: Fixture\n") && !told.contains("Worktree:"),
        "{told}"
    );
    let accept = json!({"assignmentId":work,"evidence":"Ran it"});
    team.fixture
        .actor
        .management_agent
        .test_begin_action_turn(&team.lead_generation);
    team.tool(true, "alera.accept_assignment", accept)
        .await
        .unwrap();
    assert_eq!(team.work(&work).await.state, State::Accepted);
}

#[tokio::test]
async fn a_bot_cannot_hand_work_of_the_lead_on_but_all_else_stays_open() {
    let mut team = Team::new().await;
    let start = json!({"workspaceId":"workspace","profileId":"worker","text":"Do it"});
    let id = uuid::Uuid::new_v4().to_string();
    let handing_on = [
        ("alera.propose_worker", start.clone()),
        (
            "alera.assign_bot",
            json!({"botId":team.fixture.bot,"text":"Do it"}),
        ),
        (
            "alera.message_worker",
            json!({"assignmentId":id,"text":"Do it"}),
        ),
        (
            "alera.propose_agent_message",
            json!({"workspaceId":"workspace","tabId":"t","handle":"h","text":"Do it"}),
        ),
        (
            "alera.follow_agent",
            json!({"workspaceId":"workspace","tabId":"t","handle":"h"}),
        ),
        (
            "alera.propose_resume_session",
            json!({"provider":"claude","projectId":"project","workspaceId":"workspace","profileId":"worker","providerSessionId":id}),
        ),
    ];
    let (_, message) = team.give(json!({})).await;
    for (tool, arguments) in &handing_on {
        let refused = team.tool(false, tool, arguments.clone()).await.unwrap_err();
        assert!(
            refused.contains("cannot be handed on through Alera"),
            "{tool}: {refused}"
        );
        assert!(refused.contains("subagents built into your own program"));
    }
    let send = json!({"generation":team.helper_generation,"capability":team.helper_token,
        "workspaceId":"workspace","toHandle":"h","text":"Do it"});
    let sent = team
        .fixture
        .actor
        .handle_mcp_agent_request(2, "agentControl.send", &send)
        .await;
    assert!(sent
        .unwrap_err()
        .to_string()
        .contains("cannot be handed on"));
    team.helper_works();
    // The rest of Alera, and asking the user, is not concerned.
    for (tool, arguments) in [
        ("alera.list_projects", json!({})),
        ("alera.list_agents", json!({})),
        ("alera.list_assignments", json!({})),
        (
            "alera.propose_open_terminal",
            json!({"workspaceId":"workspace"}),
        ),
    ] {
        team.tool(false, tool, arguments).await.unwrap();
    }
    assert!(team
        .fixture
        .actor
        .runtime_store
        .bot_assignments(&team.helper)
        .await
        .unwrap()
        .is_empty());

    // Words of the user that join the turn do not open the way.
    team.fixture
        .actor
        .management_agent
        .test_connect_native(&team.helper_generation);
    let to_helper = json!({"messageId":uuid::Uuid::new_v4().to_string(),"projectId":"",
        "text":"Start one","target":{"kind":"bot","id":team.helper}});
    call(&mut team.fixture, "postRoomMessage", to_helper.clone())
        .await
        .unwrap();
    team.tick().await;
    assert!(team
        .tool(false, "alera.propose_worker", start.clone())
        .await
        .is_err());
    // Its words were read within the same turn.
    let store = team.fixture.actor.runtime_store.clone();
    let joined = to_helper["messageId"].as_str().unwrap();
    let (from, to) = (RoomDelivery::Answering, RoomDelivery::Answered);
    assert!(store
        .move_room_message(joined, from, to, None)
        .await
        .unwrap());
    team.end(&message, "Done.", "end_turn").await;

    // Its subagent comes back after the report, before the lead checked it.
    let agents = &team.fixture.actor.management_agent;
    agents.test_begin_own_turn(&team.helper_generation);
    let start_again = team.tool(false, "alera.propose_worker", start.clone());
    let refused = start_again.await.unwrap_err();
    assert!(refused.contains("cannot be handed on through Alera"));
    team.tool(false, "alera.list_projects", json!({}))
        .await
        .unwrap();
    team.fixture
        .actor
        .management_agent
        .test_end_turn(&team.helper_generation);

    // What the user asks directly may be handed on as before.
    let mut again = to_helper;
    again["messageId"] = json!(uuid::Uuid::new_v4().to_string());
    call(&mut team.fixture, "postRoomMessage", again)
        .await
        .unwrap();
    team.tick().await;
    team.helper_works();
    team.tool(false, "alera.propose_worker", start)
        .await
        .unwrap();
}

#[tokio::test]
async fn new_work_never_joins_another_turn_and_a_further_message_does() {
    let mut team = Team::new().await;
    team.fixture
        .actor
        .management_agent
        .test_connect_native(&team.helper_generation);
    let own = uuid::Uuid::new_v4().to_string();
    let to_helper = json!({"messageId":own,"projectId":"","text":"Hi",
        "target":{"kind":"bot","id":team.helper}});
    call(&mut team.fixture, "postRoomMessage", to_helper)
        .await
        .unwrap();
    team.tick().await;
    let (work, message) = team.give(json!({})).await;
    assert_eq!(team.delivery(&message).await, Some(RoomDelivery::Queued));
    assert_eq!(team.work(&work).await.state, State::Preparing);
    team.end(&own, "Hello.", "end_turn").await;
    team.tick().await;
    assert_eq!(team.work(&work).await.state, State::Running);

    let more = json!({"assignmentId":work,"text":"Also Linux"});
    let more = team.tool(true, "alera.message_worker", more).await.unwrap();
    team.tick().await;
    let more = more["messageId"].as_str().unwrap().to_owned();
    assert_eq!(team.delivery(&more).await, Some(RoomDelivery::Answering));
}

#[tokio::test]
async fn work_can_be_stopped_and_a_broken_turn_is_told() {
    let mut team = Team::new().await;
    let (work, message) = team.give(json!({})).await;
    let stop = json!({"assignmentId":work});
    call(&mut team.fixture, "stopAssignment", stop)
        .await
        .unwrap();
    assert_eq!(team.work(&work).await.state, State::Stopped);
    assert_eq!(
        team.delivery(&message).await,
        Some(RoomDelivery::Interrupted)
    );
    team.end(&message, "I was at", "cancelled").await;
    let store = team.fixture.actor.runtime_store.clone();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());

    let (work, message) = team.give(json!({})).await;
    team.end(&message, "Half", "cancelled").await;
    assert_eq!(team.work(&work).await.state, State::Stopped);
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert_eq!(wakes[0].cause, BotWakeCause::Interrupted);
}

#[tokio::test]
async fn work_that_was_stopped_before_the_bot_read_it_is_not_begun() {
    let mut team = Team::new().await;
    team.fixture
        .actor
        .management_agent
        .test_connect_native(&team.helper_generation);
    let (work, message) = team.give(json!({})).await;
    // The program went on by itself just before it read that.
    let agents = &team.fixture.actor.management_agent;
    agents.test_begin_own_turn(&team.helper_generation);
    let status = agents.named_status(&team.helper_chat).unwrap();
    let own = status["turnId"].clone();
    let stop = json!({"assignmentId":work});
    call(&mut team.fixture, "stopAssignment", stop)
        .await
        .unwrap();
    assert_eq!(team.work(&work).await.state, State::Stopped);
    let agents = &team.fixture.actor.management_agent;
    assert!(agents.is_withdrawn(&team.helper_chat, &message));
    let status = agents.named_status(&team.helper_chat).unwrap();
    assert_eq!(status["turnId"], own);
    assert_eq!(status["phase"], "running");
    agents.test_finish(&team.helper_generation);
    let status = agents.named_status(&team.helper_chat).unwrap();
    assert_eq!(status["phase"], "cancelling");
}

#[tokio::test]
async fn an_answer_to_a_question_goes_on_with_the_same_work() {
    let mut team = Team::new().await;
    let (work, message) = team.give(json!({})).await;
    let ask = json!({"questions":[{"question":"Which?","options":[{"label":"A"},{"label":"B"}]}]});
    let asked = team.tool(false, "alera.ask_user", ask).await.unwrap();
    team.end(&message, "I asked.", "end_turn").await;
    assert_eq!(team.work(&work).await.state, State::NeedsInput);
    let answer = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":asked["questionId"],"choices":[[1]]});
    let answer = call(&mut team.fixture, "answerRoomQuestion", answer)
        .await
        .unwrap();
    team.tick().await;
    assert_eq!(team.work(&work).await.state, State::Running);
    let id = answer["message"]["id"].as_str().unwrap().to_owned();
    team.end(&id, "Used B.", "end_turn").await;
    assert_eq!(team.work(&work).await.report.as_deref(), Some("Used B."));
}

#[tokio::test]
async fn a_new_host_goes_on_with_the_work_of_a_bot() {
    let mut team = Team::new().await;
    let (work, message) = team.give(json!({})).await;
    team.fixture.actor.recover_bot_work().await;
    assert_eq!(team.work(&work).await.state, State::Running);
    team.end(&message, "Done.", "end_turn").await;
    assert_eq!(team.work(&work).await.state, State::Reported);
}

#[tokio::test]
async fn work_for_a_bot_needs_a_lead_that_may_act() {
    let mut team = Team::new().await;
    let give = json!({"botId":team.helper,"text":"x"});
    let with = |key: &str, value: &str| {
        let mut give = give.clone();
        give[key] = json!(value);
        give
    };
    for wrong in [
        with("projectId", "missing"),
        with("workspaceId", "missing"),
        with("botId", &uuid::Uuid::new_v4().to_string()),
        with("botId", &team.fixture.bot.clone()),
    ] {
        assert!(team.tool(true, "alera.assign_bot", wrong).await.is_err());
    }
    team.fixture
        .actor
        .management_agent
        .test_begin_action_turn(&team.helper_generation);
    let other = json!({"botId":team.fixture.bot,"text":"x"});
    let refused = team
        .tool(false, "alera.assign_bot", other)
        .await
        .unwrap_err();
    assert!(refused.contains("Only the lead"), "{refused}");
    let store = team.fixture.actor.runtime_store.clone();
    let mut prefs = store.management_preferences().await.unwrap();
    prefs.preferences.mcp_auto_approve = false;
    store
        .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
        .await
        .unwrap();
    let refused = team.tool(true, "alera.assign_bot", give).await.unwrap_err();
    assert!(refused.contains("reviews every action"), "{refused}");
}
