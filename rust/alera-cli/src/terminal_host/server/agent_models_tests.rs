use super::*;
use crate::terminal_host::server::ai_assist_requests::AiAssistCommandPlan;

fn ids(models: &[Model]) -> Vec<&str> {
    models.iter().map(|model| model.id.as_str()).collect()
}

#[test]
fn every_way_to_list_models_is_read() {
    let codex = json!({"models":[
        {"slug":"gpt-5.5","display_name":"GPT-5.5","visibility":"list",
            "supported_reasoning_levels":[{"effort":"low"},{"effort":"xhigh"}]},
        {"slug":"internal","display_name":"Internal","visibility":"hide"},
        {"slug":"old","display_name":"Old"}]});
    let codex = parse("codex", &codex.to_string());
    assert_eq!(ids(&codex), ["gpt-5.5", "old"]);
    assert_eq!(codex[0].name, "GPT-5.5");
    assert_eq!(codex[0].efforts.as_deref().unwrap(), ["low", "xhigh"]);
    assert_eq!(codex[1].efforts, None);
    for (agent, output, expected) in [
        ("cursor", "Available models\n\nauto - Auto (default)\ngpt-5 - GPT-5\n", vec!["auto", "gpt-5"]),
        ("grok", "You are logged in.\nModels:\n  * grok-4.6 (default)\n  - grok-code\n", vec!["grok-4.6", "grok-code"]),
        ("agy", "Available models:\n- gemini-3-pro-high\nclaude-opus-4-5\n", vec!["gemini-3-pro-high", "claude-opus-4-5"]),
        ("opencode", "anthropic/claude-x\nopenai/gpt-5.5\n", vec!["anthropic/claude-x", "openai/gpt-5.5"]),
        ("pi", "provider  model  context  max-out  thinking  images\nopenai  gpt-5.5  400K  128K  yes  no\n", vec!["openai/gpt-5.5"]),
        ("devin", "Models:\n  swe-2  SWE 2  [default]\n  note\n", vec!["swe-2"]),
        ("fx", r#"{"models":[{"id":"fast"}]}"#, vec!["fast"]),
        ("codex", "not JSON", vec![]),
    ] {
        assert_eq!(ids(&parse(agent, output)), expected, "{agent}");
    }
    // Since 1.6 agy says the name behind a tab.
    let agy = "Fetching available models...\r\ngemini-4-neon-high\tGemini Neon (High)\r\nclaude-opus-5-5-low\tClaude Opus 5.5 (Low)\r\n";
    let agy = parse("agy", agy);
    assert_eq!(ids(&agy), ["gemini-4-neon-high", "claude-opus-5-5-low"]);
    assert_eq!(agy[0].name, "Gemini Neon (High)");
    assert_eq!(parse("cursor", "auto - Auto (default)")[0].name, "Auto");
    let devin = "Models:\n  swe-2-flash-high  SWE-2 Flash High  [262K context, Free]\n  swe-2  SWE 2  [default]\n";
    let devin = parse("devin", devin);
    assert_eq!(devin[0].name, "SWE-2 Flash High");
    assert_eq!(devin[0].cost.as_deref(), Some("Free"));
    assert_eq!(devin[1].cost, None);
}

#[test]
fn a_model_an_agent_does_not_have_is_named_with_what_it_has() {
    let mut deep = model("gpt-5.5", "GPT-5.5");
    deep.efforts = Some(vec!["low".into(), "high".into()]);
    let mut codex = Offered {
        models: vec![deep, model("mini", "Mini")],
        complete: true,
        problem: None,
    };
    let check = |offered: &Offered, id: &str, effort: Option<&str>| {
        offered.check("codex", "Codex", id, effort)
    };
    assert_eq!(check(&codex, "gpt-5.5", Some("high")), Ok(None));
    assert_eq!(check(&codex, "mini", Some("ultra")), Ok(None));
    let refused = check(&codex, "gpt-5.5", Some("ultra")).unwrap_err();
    assert!(refused.contains("It takes: low, high."), "{refused}");
    let refused = check(&codex, "gpt-9", None).unwrap_err();
    assert!(
        refused.contains("gpt-9") && refused.contains("gpt-5.5, mini"),
        "{refused}"
    );
    codex.models = (0..40).map(|n| model(&format!("m{n}"), "")).collect();
    let refused = check(&codex, "gpt-9", None).unwrap_err();
    assert!(refused.contains("m29 and 10 more"), "{refused}");

    // Nobody could tell, so it starts and the caller hears that.
    codex.complete = false;
    codex.problem = Some("it did not answer".into());
    let note = check(&codex, "gpt-9", None).unwrap().unwrap();
    assert!(note.contains("could not check") && note.contains("it did not answer"));
    let claude = Offered {
        models: generally_known("claude"),
        ..Offered::default()
    };
    let check = |id: &str| claude.check("claude", "Claude Code", id, None);
    assert_eq!(check("opus"), Ok(None));
    for id in ["claude-opus-5-6", "opus[1m]", "us.anthropic.claude-x"] {
        assert!(check(id).unwrap().is_some(), "{id}");
    }
    assert!(check("opsu").unwrap_err().contains("opus, sonnet, haiku"));
}

#[tokio::test]
async fn an_agent_that_does_not_list_its_models_shows_what_chats_offered() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let options = serde_json::from_value::<Vec<_>>(json!([{"id":"model","name":"Model",
        "category":"model","currentValue":"new","options":[{"value":"new","name":"New"},
        {"value":"opus","name":"Opus of today"}]}]))
    .unwrap();
    known_options::write(
        &dir.path().join("chat"),
        ManagementProvider::Claude,
        &options,
    )
    .unwrap();
    let models = AgentModels::default();
    let runtime = dir.path().to_path_buf();
    let claude = models.find(&store, runtime.clone(), "claude").await;
    assert_eq!(ids(&claude.models), ["new", "opus", "sonnet", "haiku"]);
    assert_eq!(claude.models[1].name, "Opus of today");
    assert!(!claude.complete && claude.problem.is_none());
    assert_eq!(models.fresh("claude"), Some(claude));
    assert!(models.find(&store, runtime, "vibe").await.models.is_empty());
}

#[tokio::test]
async fn the_program_of_an_agent_is_asked_without_a_window_or_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let script = if cfg!(windows) { "list.cmd" } else { "list.sh" };
    let script = dir.path().join(script);
    if cfg!(windows) {
        std::fs::write(&script, "@echo vendor/%~1\r\n@cd\r\n").unwrap();
    } else {
        std::fs::write(&script, "#!/bin/sh\necho vendor/$1\npwd\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let plan = AiAssistCommandPlan {
        binary: script.to_string_lossy().into_owned(),
        arguments: vec!["models".into()],
        stdin_payload: None,
        label: "opencode".into(),
        environment: HashMap::new(),
        temporary_directory: None,
    };
    let output = run(plan, dir.path()).await.unwrap();
    assert!(output.contains("agent-models"), "{output}");
    assert_eq!(parse("opencode", &output)[0].id, "vendor/models");
}
