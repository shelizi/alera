use alera_core::runtime::AutomationDefinition;

use super::super::ClientKind;
use super::*;

#[tokio::test]
async fn managed_workspace_preflight_does_not_block_status_or_stop_sessions() {
    let mut fixture = Fixture::new_with_workspace_id("blocked-preflight-workspace").await;
    let gate = crate::managed_workspace::managed_workspace_removal_test_gate::install(
        "blocked-preflight-workspace",
    );
    tokio::time::timeout(
        Duration::from_secs(1),
        fixture.actor.handle_line(
            1,
            json!({"id": 1, "type": "workspace.removeManaged", "payload": {"id": "blocked-preflight-workspace", "closeSessions": true}}).to_string(),
        ),
    )
    .await
    .expect("router must not await the removal preflight");
    tokio::time::timeout(Duration::from_secs(5), gate.wait_until_entered())
        .await
        .expect("the mutation worker should reach the removal preflight");
    assert!(fixture.actor.mutation_queue.has_runtime_mutations());
    assert!(fixture.actor.sessions["terminal"].running());
    // Only the check was announced; nothing asks to close sessions yet.
    assert!(matches!(
        fixture.commands.try_recv(),
        Ok(ServerCommand::WorkspaceRemovalProgress {
            step: "checking",
            ..
        })
    ));
    assert!(fixture.commands.try_recv().is_err());

    fixture
        .actor
        .handle_line(
            1,
            json!({"id": 2, "type": "status.get", "payload": {}}).to_string(),
        )
        .await;
    let status = fixture.wait_for_response(2).await;
    assert_eq!(status["ok"], true, "{status}");

    // A pending Git preflight must not stall unrelated terminal input.
    // Empty input is an acknowledged no-op, so the driver stub does not
    // need a real PTY writer for this routing test.
    fixture
        .actor
        .handle_line(
            1,
            json!({"id": 3, "type": "write", "payload": {"sessionId": "other", "dataBase64": ""}}).to_string(),
        )
        .await;
    let other_write = fixture.wait_for_response(3).await;
    assert_eq!(other_write["ok"], true, "{other_write}");

    // Native viewport operations on an already attached, unrelated PTY
    // keep working and actually apply the requested dimensions.
    let other = fixture.actor.sessions.get_mut("other").unwrap();
    other.tab_id = "other-tab".into();
    other.attach(1);
    assert!(other.register_view_lease(1, "other-view"));
    fixture.actor.handle_line(1, json!({
        "id": 4, "type": "terminal.resizeObserved", "payload": {
            "sessionId": "other", "workspaceId": "another-workspace",
            "tabId": "other-tab", "viewLeaseId": "other-view", "cols": 100, "rows": 30
        }
    }).to_string()).await;
    let resize = fixture.wait_for_response(4).await;
    assert_eq!(resize["ok"], true, "{resize}");
    assert_eq!(fixture.actor.sessions["other"].current_dims, (100, 30));

    // The actual deletion target remains fenced even before shutdown.
    fixture.actor.handle_line(1, json!({
        "id": 5, "type": "write", "payload": {"sessionId": "terminal", "dataBase64": ""}
    }).to_string()).await;
    let target_write = fixture.wait_for_response(5).await;
    assert_eq!(target_write["ok"], false, "{target_write}");
    assert!(target_write["error"].as_str().unwrap().contains("runtime mutation"));

    // A moved PTY may display in another workspace while retaining the
    // deletion target as an original execution scope; never bypass it.
    fixture.actor.sessions.get_mut("other").unwrap().moved_workspace_fence
        .insert("blocked-preflight-workspace".into());
    fixture.actor.handle_line(1, json!({
        "id": 6, "type": "write", "payload": {"sessionId": "other", "dataBase64": ""}
    }).to_string()).await;
    let moved_write = fixture.wait_for_response(6).await;
    assert_eq!(moved_write["ok"], false, "{moved_write}");
    assert!(moved_write["error"].as_str().unwrap().contains("runtime mutation"));
    fixture.actor.sessions.get_mut("other").unwrap().moved_workspace_fence.clear();

    // Unscoped writers must still respect the catalog-wide mutation fence.
    fixture.actor.handle_line(1, json!({
        "id": 7, "type": "tab.upsert", "payload": {}
    }).to_string()).await;
    let catalog_write = fixture.wait_for_response(7).await;
    assert_eq!(catalog_write["ok"], false, "{catalog_write}");
    assert!(catalog_write["error"].as_str().unwrap().contains("runtime mutation"));

    gate.release();
    let response = fixture.wait_for_response(1).await;
    assert_eq!(response["ok"], true, "{response}");
    assert!(!std::path::Path::new(&fixture.workspace.path).exists());
    assert!(fixture
        .actor
        .runtime_store
        .find_workspace("blocked-preflight-workspace")
        .await
        .unwrap()
        .is_none());
    assert!(!fixture.actor.mutation_queue.has_runtime_mutations());
}

#[tokio::test]
async fn unrelated_workspace_can_register_and_admit_terminal_launch_during_removal() {
    let mut fixture = Fixture::new_with_workspace_id("scoped-delete-workspace").await;
    let keep = create_managed_workspace(
        &fixture.actor.runtime_store,
        serde_json::from_value::<ManagedWorkspaceCreateRequest>(json!({
            "id": "scoped-keep-workspace", "projectId": "project",
            "branch": "feature/keep", "sourceBranch": "main", "skipSetup": true
        })).unwrap(),
    ).await.unwrap().workspace;
    let gate = crate::managed_workspace::managed_workspace_removal_test_gate::install(
        "scoped-delete-workspace",
    );
    fixture.actor.handle_line(1, json!({
        "id": 1, "type": "workspace.removeManaged",
        "payload": {"id": "scoped-delete-workspace", "closeSessions": true}
    }).to_string()).await;
    tokio::time::timeout(Duration::from_secs(5), gate.wait_until_entered()).await.unwrap();
    let now = Utc::now();
    let tab = WorkspaceTabRecord {
        id: "keep-tab".into(),
        workspace_id: keep.id.clone(),
        kind: "terminal".into(),
        title: "Independent Terminal".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId": "keep-session"}),
    };
    fixture.actor.handle_line(1, json!({
        "id": 2, "type": "tab.upsert", "payload": tab
    }).to_string()).await;
    let registered = fixture.wait_for_response(2).await;
    assert_eq!(registered["ok"], true, "{registered}");
    assert!(fixture.actor.permits_scoped_terminal_launch(
        &keep.id, "keep-tab", "keep-session", &keep.path,
    ).await);
    assert!(!fixture.actor.permits_scoped_terminal_launch(
        &keep.id, "keep-tab", "keep-session", &fixture.workspace.path,
    ).await);
    assert!(!fixture.actor.permits_scoped_terminal_launch(
        &keep.id, "keep-tab", "wrong-session", &keep.path,
    ).await);
    let mut forbidden = tab.clone();
    forbidden.workspace_id = fixture.workspace.id.clone();
    fixture.actor.handle_line(1, json!({
        "id": 3, "type": "tab.upsert", "payload": forbidden
    }).to_string()).await;
    assert_eq!(fixture.wait_for_response(3).await["ok"], false);
    let fresh_automation: AutomationDefinition = serde_json::from_value(json!({
        "id": "unrelated-scheduler", "slug": "unrelated-scheduler", "name": "Independent run",
        "promptTemplate": "Run", "schedule": {"recurring": {"cron": "0 0 * * *", "timezone": "UTC"}},
        "target": {"freshTab": {"workspace_id": keep.id, "agent_profile_id": "profile"}},
        "state": "draft", "revision": 1,
        "createdBy": {"kind": "localCli"}, "modifiedBy": {"kind": "localCli"},
        "createdAt": now.to_rfc3339(), "updatedAt": now.to_rfc3339()
    })).unwrap();
    assert!(fixture.actor.permits_automation_during_mutation(&fresh_automation).await);
    let mut target_automation = fresh_automation.clone();
    target_automation.target = alera_core::runtime::AutomationTarget::FreshTab {
        workspace_id: fixture.workspace.id.clone(),
        agent_profile_id: "profile".into(),
    };
    assert!(!fixture.actor.permits_automation_during_mutation(&target_automation).await);
    gate.release();
    assert_eq!(fixture.wait_for_response(1).await["ok"], true);
    assert!(std::path::Path::new(&keep.path).exists());
    assert!(fixture.actor.runtime_store.find_workspace_tab("keep-tab").await.unwrap().is_some());
}

#[tokio::test]
async fn foreign_terminal_launch_path_prevents_removal_without_stopping_either_owner() {
    let mut fixture = Fixture::new().await;
    fixture.actor.sessions.get_mut("other").unwrap().working_directory =
        fixture.workspace.path.clone();
    let response = fixture.request("workspace.removeManaged", json!({
        "id": "workspace", "closeSessions": true
    })).await;
    assert_eq!(response["ok"], false, "{response}");
    assert!(response["error"].as_str().unwrap().contains("unrelated Terminal"));
    assert!(fixture.actor.sessions["other"].running());
    assert!(fixture.actor.sessions["terminal"].running());
    assert!(std::path::Path::new(&fixture.workspace.path).exists());
}

#[tokio::test]
async fn invalid_managed_storage_preflight_keeps_sessions_running() {
    let mut fixture = Fixture::new().await;
    let outside = fixture._root.path().join("outside-managed-root");
    std::fs::create_dir_all(&outside).unwrap();
    let mut workspace = fixture.workspace.clone();
    workspace.path = outside.to_string_lossy().into_owned();
    fixture
        .actor
        .runtime_store
        .upsert_workspace(workspace)
        .await
        .unwrap();

    let response = fixture
        .request(
            "workspace.removeManaged",
            json!({"id": "workspace", "closeSessions": true}),
        )
        .await;

    assert_eq!(response["ok"], false, "{response}");
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("Workspace path is outside Alera-managed storage"),
        "{response}"
    );
    assert!(fixture.actor.sessions["terminal"].running());
    assert!(outside.exists());
    assert!(!fixture.actor.mutation_queue.has_runtime_mutations());
}

#[tokio::test]
async fn active_automation_preflight_keeps_sessions_running() {
    let mut fixture = Fixture::new().await;
    let now = Utc::now();
    let actor = json!({"kind": "localCli"});
    let definition: AutomationDefinition = serde_json::from_value(json!({
        "id": "cleanup-owner",
        "slug": "cleanup-owner",
        "name": "Cleanup Owner",
        "promptTemplate": "Run",
        "schedule": {"recurring": {"cron": "0 0 * * *", "timezone": "UTC"}},
        "target": {"existingTab": {"workspace_id": fixture.workspace.id, "tab_id": "tab-terminal"}},
        "state": "draft",
        "revision": 1,
        "createdBy": actor,
        "modifiedBy": actor,
        "createdAt": now.to_rfc3339(),
        "updatedAt": now.to_rfc3339(),
    }))
    .unwrap();
    let automation_actor = definition.created_by.clone();
    let stored = fixture
        .actor
        .runtime_store
        .upsert_automation(definition, automation_actor.clone())
        .await
        .unwrap();
    fixture
        .actor
        .runtime_store
        .approve_automation(&stored.id, stored.revision, automation_actor)
        .await
        .unwrap();

    let response = fixture
        .request(
            "workspace.removeManaged",
            json!({"id": "workspace", "closeSessions": true}),
        )
        .await;

    assert_eq!(response["ok"], false, "{response}");
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("Workspace is owned by an active automation"),
        "{response}"
    );
    assert!(fixture.actor.sessions["terminal"].running());
    assert!(std::path::Path::new(&fixture.workspace.path).exists());
    assert!(!fixture.actor.mutation_queue.has_runtime_mutations());
}

/// Older phones, browsers and desktops still ask to delete the branch and know
/// nothing about uncommitted changes. The Host decides for all of them.
#[tokio::test]
async fn an_older_app_can_neither_delete_the_branch_nor_unsaved_work() {
    // Newer apps learn from this that they need no check of their own.
    assert!(crate::terminal_host::server::mobile_gateway_surface::MOBILE_HELLO_CAPABILITIES
        .contains(&"workspaceRemovalRequiresCleanV1"));
    for (kind, payload) in [
        (ClientKind::Mobile, json!({"id": "workspace", "deleteBranch": true})),
        (
            ClientKind::Mobile,
            json!({"id": "workspace", "deleteBranch": true, "forceDeleteBranch": true}),
        ),
        (
            ClientKind::Local,
            json!({"id": "workspace", "deleteBranch": true, "closeSessions": true}),
        ),
        (ClientKind::Local, json!({"id": "workspace", "closeSessions": true})),
    ] {
        let mut fixture = Fixture::new().await;
        // An older phone never asks to close sessions, so none may be open.
        if payload.get("closeSessions").is_none() {
            fixture.actor.sessions.remove("terminal");
        }
        fixture.actor.clients.get_mut(&1).unwrap().kind = kind;
        let unsaved = std::path::Path::new(&fixture.workspace.path).join("unsaved.txt");
        std::fs::write(&unsaved, "keep").unwrap();
        let response = fixture.request("workspace.removeManaged", payload.clone()).await;
        assert_eq!(response["ok"], false, "{payload}: {response}");
        assert_eq!(
            response["error"],
            "Worktree has uncommitted or untracked files (1). Commit or discard them, then remove it again."
        );
        assert!(unsaved.exists());
        assert!(fixture.actor.sessions.values().all(|session| session.running()));

        std::fs::remove_file(unsaved).unwrap();
        let response = fixture.request("workspace.removeManaged", payload.clone()).await;
        assert_eq!(response["ok"], true, "{payload}: {response}");
        assert!(!std::path::Path::new(&fixture.workspace.path).exists());
        let repo = git2::Repository::open(fixture._root.path().join("repo")).unwrap();
        assert!(repo.find_branch("feature/remove", git2::BranchType::Local).is_ok());
    }
}

/// The question about unmerged commits comes before anything is touched.
#[tokio::test]
async fn an_unmerged_branch_is_deleted_only_after_a_second_confirmation() {
    assert!(crate::terminal_host::server::mobile_gateway_surface::MOBILE_HELLO_CAPABILITIES
        .contains(&"workspaceRemovalBranchChoiceV1"));
    let mut fixture = Fixture::new().await;
    let checkout = std::path::PathBuf::from(&fixture.workspace.path);
    let commit = |name: &str| {
        std::fs::write(checkout.join(name), name).unwrap();
        for args in [
            &["add", "."][..],
            &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", name][..],
        ] {
            let done = alera_core::child_process::windowless_command("git")
                .arg("-C").arg(&checkout).args(args).status().unwrap();
            assert!(done.success());
        }
    };
    commit("one");
    commit("two");
    let tip = |fixture: &Fixture| {
        git2::Repository::open(fixture._root.path().join("repo")).unwrap()
            .find_branch("feature/remove", git2::BranchType::Local).ok()
            .map(|branch| branch.get().target().unwrap().to_string())
    };
    let first = tip(&fixture).unwrap();
    let ask = |confirmed: Option<&str>| json!({
        "id": "workspace", "closeSessions": true, "removeBranch": true, "confirmedUnmergedTip": confirmed,
    });

    let response = fixture.request("workspace.removeManaged", ask(None)).await;
    assert_eq!(response["ok"], false, "{response}");
    assert_eq!(response["errorCode"], "workspaceBranchNotMerged");
    assert_eq!(response["errorDetails"], json!({"branch": "feature/remove", "tip": first, "commits": 2}));
    // Cancelling here leaves everything as it was.
    assert!(fixture.actor.sessions["terminal"].running());
    assert!(checkout.join("two").exists() && tip(&fixture).is_some());

    // A confirmation is only good for the commits that were shown.
    commit("three");
    let response = fixture.request("workspace.removeManaged", ask(Some(&first))).await;
    assert_eq!(response["errorDetails"]["commits"], 3, "{response}");
    assert!(fixture.actor.sessions["terminal"].running());

    let now = tip(&fixture).unwrap();
    let response = fixture.request("workspace.removeManaged", ask(Some(&now))).await;
    assert_eq!(response["ok"], true, "{response}");
    assert!(!checkout.exists() && tip(&fixture).is_none());
}

/// `alera workspace remove --delete-branch` keeps doing what it says.
#[tokio::test]
async fn an_explicit_cli_request_still_deletes_the_branch() {
    let mut fixture = Fixture::new().await;
    std::fs::write(std::path::Path::new(&fixture.workspace.path).join("unsaved.txt"), "").unwrap();
    let response = fixture
        .request(
            "workspace.removeManaged",
            json!({"id": "workspace", "closeSessions": true, "deleteBranch": true, "forceDeleteBranch": true}),
        )
        .await;
    assert_eq!(response["ok"], true, "{response}");
    let repo = git2::Repository::open(fixture._root.path().join("repo")).unwrap();
    assert!(repo.find_branch("feature/remove", git2::BranchType::Local).is_err());
}

/// Work saved by an Agent while its session closes must survive the removal.
#[tokio::test]
async fn work_that_appears_while_sessions_close_is_kept() {
    let mut fixture = Fixture::new().await;
    fixture.actor.handle_line(1, json!({"id": 1, "type": "workspace.removeManaged", "payload": {"id": "workspace", "closeSessions": true}}).to_string()).await;
    let late = std::path::Path::new(&fixture.workspace.path).join("late.txt");
    loop {
        let command = fixture.commands.recv().await.unwrap();
        let prepares = matches!(command, ServerCommand::PrepareRuntimeMutation { .. });
        if prepares {
            std::fs::write(&late, "late").unwrap();
        }
        fixture.actor.handle(command).await;
        if prepares {
            break;
        }
    }
    let response = fixture.wait_for_response(1).await;
    assert_eq!(response["ok"], false, "{response}");
    assert!(response["error"].as_str().unwrap().contains("untracked files (1)"));
    assert!(late.exists());
}
