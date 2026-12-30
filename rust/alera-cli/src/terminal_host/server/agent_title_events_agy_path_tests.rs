use super::*;
use std::collections::{BTreeMap, HashMap};

use crate::terminal_host::server::actor_test_harness::test_actor;

#[tokio::test]
async fn legacy_active_and_retired_agy_paths_bind_new_hooks_without_accepting_another_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let current =
        r"C:\Users\fixture\.agy\brain\conversation\.system_generated\logs\transcript.jsonl";
    let legacy = format!(r"\\?\{current}");
    let other_account =
        r"C:\Users\other\.agy\brain\conversation\.system_generated\logs\transcript.jsonl";
    let mut state = AgentTitleState::new(false);
    state.agent = Some("agy".into());
    state.native_id = Some("active".into());
    state.agy_transcript_path = Some(legacy.clone());
    state.retired.push("agy:retired".into());
    state.retired_contexts.insert(
        "agy:retired".into(),
        super::super::agent_title_state::RetiredAgentContext {
            overview: AgentContextOverview::default(),
            report_sources: BTreeMap::new(),
            codex_transcript_path: None,
            agy_transcript_path: Some(legacy),
        },
    );
    let now = chrono::Utc::now();
    let mut tab = WorkspaceTabRecord {
        id: "tab".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Worker".into(),
        created_at: now,
        updated_at: now,
        payload: serde_json::json!({}),
    };
    state.write(&mut tab);
    actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();

    let active = actor
        .observe_agent_title_event(
            "tab",
            "agy",
            Some("active"),
            "",
            TitleActivity {
                agy_transcript_path: Some(current.into()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(active, HookContextBinding::Active { .. }));

    let retired = actor
        .observe_agent_title_event(
            "tab",
            "agy",
            Some("retired"),
            "",
            TitleActivity {
                session_started: true,
                agy_transcript_path: Some(current.into()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(retired, HookContextBinding::Active { .. }));
    let resumed = actor
        .runtime_store
        .find_workspace_tab("tab")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        AgentTitleState::read(&resumed)
            .unwrap()
            .agy_transcript_path
            .as_deref(),
        Some(current)
    );

    let foreign = actor
        .observe_agent_title_event(
            "tab",
            "agy",
            Some("retired"),
            "",
            TitleActivity {
                agy_transcript_path: Some(other_account.into()),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(foreign, HookContextBinding::Ignore));
}
