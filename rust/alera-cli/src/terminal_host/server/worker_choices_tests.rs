use super::super::agent_models::{Model, Offered};
use super::super::bot_worker_dispatch_tests::Fixture;
#[cfg(feature = "isolated-host-conformance")]
use super::super::room_delivery_tests::call;
use super::super::room_delivery_tests::{add_phone, from_phone, let_phone, page};
use super::*;
use alera_core::runtime::ManagementMobileAccess;
use chrono::Utc;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn offered(models: &[(&str, Option<&[&str]>)]) -> Offered {
    let of = |(id, efforts): &(&str, Option<&[&str]>)| Model {
        id: (*id).into(),
        name: (*id).into(),
        efforts: efforts.map(|all| all.iter().map(|level| (*level).into()).collect()),
        cost: None,
    };
    Offered {
        models: models.iter().map(of).collect(),
        complete: true,
        problem: None,
    }
}

/// With a saved profile of Codex and one that runs a fixed command.
async fn fixture(auto_approve: bool) -> Fixture {
    let fixture = Fixture::new(auto_approve).await;
    let now = Utc::now();
    let saved = serde_json::from_value(json!({"id":"mine","name":"Mine","agentType":"codex",
        "command":"codex","launchMode":"managed","managedConfig":{"model":"small","effort":"low",
        "sandbox":"read-only"},"createdAt":now,"updatedAt":now}))
    .unwrap();
    let store = &fixture.actor.runtime_store;
    store.upsert_agent_profile(saved, None).await.unwrap();
    let codex = offered(&[("big", Some(&["low", "high"])), ("small", None)]);
    fixture.actor.rooms.models.remember("codex", codex);
    fixture
}

async fn propose(fixture: &mut Fixture, more: Value) -> Result<Value, String> {
    let mut arguments = json!({"workspaceId":"workspace","profileId":"mine","text":"Fix CI"});
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    let request = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":"alera.propose_worker","arguments":arguments});
    let actor = &mut fixture.actor;
    let answer = actor.handle_management_mcp_request(2, "managementMcp.call", &request);
    answer.await.map_err(|error| error.to_string())
}

#[tokio::test]
async fn the_lead_hears_why_a_choice_is_refused_before_anything_starts() {
    let mut fixture = fixture(false).await;
    for (choice, reason) in [
        (json!({"model":"huge"}), "It offers: big, small."),
        (
            json!({"model":"big","effort":"ultra"}),
            "It takes: low, high.",
        ),
        (json!({"effort":"enormous"}), "minimal, low, medium"),
        (json!({"profileId":"worker","model":"big"}), "fixed command"),
        (
            json!({"profileId":"worker","effort":"high"}),
            "fixed command",
        ),
    ] {
        let refused = propose(&mut fixture, choice.clone()).await.unwrap_err();
        assert!(refused.contains(reason), "{choice}: {refused}");
    }
    let shown = propose(&mut fixture, json!({"model":"big","effort":"high"}))
        .await
        .unwrap();
    let target = &shown["action"]["target"];
    assert_eq!(
        (&target["model"], &target["effort"]),
        (&json!("big"), &json!("high"))
    );
    assert!(shown.get("modelNote").is_none());
    let plain = propose(&mut fixture, json!({})).await.unwrap();
    let target = plain["action"]["target"].as_object().unwrap();
    assert!(!target.contains_key("model") && !target.contains_key("effort"));

    let mut unknown = offered(&[]);
    unknown.complete = false;
    fixture.actor.rooms.models.remember("codex", unknown);
    let shown = propose(&mut fixture, json!({"model":"huge"}))
        .await
        .unwrap();
    assert!(shown["modelNote"].as_str().unwrap().contains("not checked"));
}

#[tokio::test]
async fn a_missing_model_is_named_before_a_fixed_command() {
    let fixture = fixture(false).await;
    let claude = Offered {
        complete: false,
        ..offered(&[("opus", None), ("sonnet", None)])
    };
    fixture.actor.rooms.models.remember("claude", claude);
    let profile = |agent: &str| -> AgentProfile {
        serde_json::from_value(json!({"id":"fixed","name":"Fixed","agentType":agent,
            "command":"run","launchMode":"command","createdAt":Utc::now(),"updatedAt":Utc::now()}))
        .unwrap()
    };
    let refused = |agent: &str, model: Option<&str>, effort: Option<&str>| {
        let choice = WorkerChoice {
            model: model.map(str::to_owned),
            effort: effort.map(str::to_owned),
        };
        let answer = fixture.actor.check_worker_choice(&profile(agent), &choice);
        answer.unwrap_err().to_string()
    };
    for (agent, model) in [("codex", "huge"), ("claude", "gpt-5")] {
        let reason = refused(agent, Some(model), None);
        let missing = format!("does not offer the model {model}");
        assert!(reason.contains(&missing), "{reason}");
        assert!(!reason.contains("fixed command"), "{reason}");
    }
    // A model that exists leaves the profile as why, one that nobody can check
    // is named too.
    let known = refused("claude", Some("opus"), None);
    assert!(known.contains("fixed command"), "{known}");
    assert!(!known.contains("opus"), "{known}");
    let unsure = refused("claude", Some("claude-opus-9"), None);
    assert!(unsure.contains("claude-opus-9 was not checked"), "{unsure}");
    assert!(unsure.contains("fixed command"), "{unsure}");
    assert!(refused("claude", None, Some("high")).contains("fixed command"));
}

#[tokio::test]
async fn the_apps_and_the_lead_see_what_each_agent_takes() {
    let mut fixture = fixture(true).await;
    let agents = page(&mut fixture).await["start"]["agents"].clone();
    let of = |id: &str| {
        let mut all = agents.as_array().unwrap().iter();
        all.find(|agent| agent["id"] == id).unwrap().clone()
    };
    let mine = of("mine");
    assert_eq!(
        (&mine["saved"], &mine["choosesModel"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(mine["efforts"][0], "minimal");
    let fixed = of("worker");
    assert_eq!(
        (&fixed["choosesModel"], &fixed["efforts"]),
        (&json!(false), &json!([]))
    );

    let ask = json!({"profileId":"mine"});
    let method = "managementAgent.roomAgentModels";
    let look = fixture.actor.room_agent_models(1, method, &ask).await;
    let view = look.unwrap().await.unwrap();
    assert_eq!(
        view["models"][0],
        json!({"id":"big","name":"big","efforts":["low","high"]})
    );
    assert_eq!(
        (&view["complete"], &view["choosesModel"]),
        (&json!(true), &json!(true))
    );
    let read = for_reading(view, Some("SMA"));
    assert_eq!(
        (&read["models"][0]["id"], &read["modelCount"]),
        (&json!("small"), &json!(1))
    );
    for (client, payload) in [
        (2, ask.clone()),
        (1, json!({})),
        (1, json!({"profileId":"mine","x":1})),
    ] {
        let refused = fixture
            .actor
            .room_agent_models(client, method, &payload)
            .await;
        assert!(refused.is_err(), "{client} {payload}");
    }

    add_phone(&mut fixture).await;
    let method = "mobile.management.roomAgentModels";
    for (access, allowed) in [
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
    ] {
        let_phone(&fixture, access).await;
        let look = fixture.actor.room_agent_models(3, method, &ask).await;
        assert_eq!(look.is_ok(), allowed, "{access:?}");
    }
    let wrong = json!({"messageId":id(),"projectId":"project","workspaceId":"workspace",
        "profileId":"mine","text":"Fix CI","model":"huge"});
    let refused = from_phone(&mut fixture, "startRoomWorker", wrong).await;
    assert!(refused
        .unwrap_err()
        .contains("does not offer the model huge"));
}

/// The first start that names a model waits beside the Host, so a slow program
/// holds up no Terminal.
#[tokio::test]
async fn a_start_waits_until_the_models_are_known() {
    let mut fixture = fixture(false).await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    let claude = json!({"id":"cc","name":"CC","agentType":"claude","command":"claude",
        "launchMode":"managed","managedConfig":{},"createdAt":Utc::now(),"updatedAt":Utc::now()});
    let store = fixture.actor.runtime_store.clone();
    let claude = serde_json::from_value(claude).unwrap();
    store.upsert_agent_profile(claude, None).await.unwrap();
    let mut request = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":"alera.propose_worker","arguments":{"workspaceId":"workspace","profileId":"cc",
        "text":"Fix CI"}});
    let actor = &mut fixture.actor;
    let kind = "managementMcp.call";
    assert!(!actor.hold_worker_start(2, 1, kind, &request).await.unwrap());
    request["arguments"]["model"] = json!("sonnet");
    let mut stranger = request.clone();
    stranger["capability"] = json!("wrong");
    assert!(!actor
        .hold_worker_start(2, 1, kind, &stranger)
        .await
        .unwrap());
    assert!(actor.hold_worker_start(2, 1, kind, &request).await.unwrap());
    assert!(actor.rooms.models.last("claude").is_none());
    let held = loop {
        if let ServerCommand::HeldWorkerStart(held) = commands.recv().await.unwrap() {
            break held;
        }
    };
    assert!(actor.rooms.models.fresh("claude").is_some());
    assert_eq!(held.payload, request);
    actor.finish_held_worker_start(held).await;
    // Known now, so the next one goes straight on.
    assert!(!actor.hold_worker_start(2, 2, kind, &request).await.unwrap());
}

/// Opens real Terminals, but only looks at what would be typed into them.
#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_choice_counts_for_one_worker_and_stays_with_its_tab() {
    use super::super::agent_title_state::AgentTitleState;
    const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = fixture(true).await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    let store = fixture.actor.runtime_store.clone();
    let mut typed = async |fixture: &mut Fixture| loop {
        let _ = &fixture;
        match commands.recv().await.unwrap() {
            ServerCommand::TerminalStartupInput { command, .. } => break command,
            _ => continue,
        }
    };

    let receipt = propose(&mut fixture, json!({"model":"big","effort":"high"}))
        .await
        .unwrap();
    assert_eq!(receipt["status"], "applied", "{receipt}");
    assert_eq!(receipt["action"]["target"]["model"], "big");
    let first = typed(&mut fixture).await;
    assert!(
        first.contains("big") && first.contains("model_reasoning_effort=high"),
        "{first}"
    );
    assert!(
        first.contains("read-only") && first.contains("Fix CI"),
        "{first}"
    );
    // The text of the task says "small" too, so only what comes before it.
    // cmd quotes the terminator with double quotes, sh and PowerShell with single ones.
    let (options, _) = first
        .split_once("\"--\"")
        .or_else(|| first.split_once("'--'"))
        .unwrap_or_else(|| panic!("no option terminator: {first}"));
    assert!(!options.contains("small"), "{first}");
    let profile = store.find_agent_profile("mine").await.unwrap().unwrap();
    assert_eq!(profile.managed_config.unwrap()["model"], "small");
    assert_eq!(profile.revision, 0);

    // The tab goes on in its own conversation, with what it was started with.
    let work = receipt["result"]["assignmentId"]
        .as_str()
        .unwrap()
        .to_owned();
    let tab = receipt["result"]["tabId"].as_str().unwrap();
    let mut tab = store.find_workspace_tab(tab).await.unwrap().unwrap();
    let mut state = AgentTitleState::new(false);
    state.observe("codex", Some(NATIVE), "", 0);
    state.write(&mut tab);
    store.upsert_workspace_tab(tab).await.unwrap();
    let request = json!({"assignmentId":work,"confirmed":true});
    call(&mut fixture, "closeRoomWorker", request)
        .await
        .unwrap();
    let request = json!({"assignmentId":work});
    call(&mut fixture, "reopenRoomWorker", request)
        .await
        .unwrap();
    let again = typed(&mut fixture).await;
    assert!(
        again.contains("resume") && again.contains(NATIVE),
        "{again}"
    );
    assert!(
        again.contains("big") && again.contains("model_reasoning_effort=high"),
        "{again}"
    );
    assert!(!again.contains("Fix CI"), "{again}");
    for (_, mut session) in fixture.actor.sessions.drain() {
        let _ = session.terminate(true, &fixture.actor.history, 1024).await;
    }

    // Without a choice everything is as the profile says.
    let event = alera_core::runtime::BotAssignmentEvent::Stopped;
    let _ = store.advance_bot_assignment(&work, event, Utc::now()).await;
    let start = json!({"messageId":id(),"projectId":"project","workspaceId":"workspace",
        "profileId":"mine","text":"Another task"});
    let started = call(&mut fixture, "startRoomWorker", start).await.unwrap();
    assert_eq!(started["message"]["delivery"], "delivered", "{started}");
    let plain = typed(&mut fixture).await;
    assert!(
        plain.contains("small") && plain.contains("model_reasoning_effort=low"),
        "{plain}"
    );
    for (_, mut session) in fixture.actor.sessions.drain() {
        let _ = session.terminate(true, &fixture.actor.history, 1024).await;
    }
}

#[test]
fn a_choice_changes_only_the_copy_it_is_given() {
    assert!(WorkerChoice::of(&json!({"model":"","effort":null})).is_err());
    assert!(WorkerChoice::of(&json!({"effort":3})).is_err());
    let choice = WorkerChoice::of(&json!({"model":"big","other":1})).unwrap();
    let mut request = json!({"profileId":"p"});
    choice.add_to(&mut request);
    assert_eq!(request, json!({"profileId":"p","model":"big"}));
    assert!(WorkerChoice::of(&json!({})).unwrap().is_empty());
}
