use std::collections::BTreeSet;

use alera_core::runtime::{
    BotAssignmentState, ExternalAgentChoice, ExternalProject, ManagementBot, NewBotAssignment,
    Project, ProjectKind, RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus,
    EXTERNAL_AGENT_TYPE,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Map, Value};

use super::super::ExternalAccess;
use super::updates::report_text;
use super::*;

const BOT: &str = "00000001-0000-4000-8000-000000000001";
const CHAT: &str = "00000011-0000-4000-8000-000000000001";
const WORK: &str = "00001001-0000-4000-8000-000000000001";

struct Fixture {
    tools: WorkTools,
    repo: tempfile::TempDir,
    _dir: tempfile::TempDir,
}

fn start() -> DateTime<Utc> {
    "2026-12-25T00:00:00Z".parse().unwrap()
}

fn context(agent: &str, minutes: i64) -> CallContext {
    CallContext {
        agent_id: agent.into(),
        grant_id: format!("grant-{agent}"),
        access: ExternalAccess::Write,
        now: start() + Duration::minutes(minutes),
    }
}

fn arguments(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn commit(repo: &std::path::Path, file: &str, message: &str) -> String {
    let repository = git2::Repository::open(repo).unwrap();
    std::fs::write(repo.join(file), message).unwrap();
    let mut index = repository.index().unwrap();
    index.add_path(std::path::Path::new(file)).unwrap();
    index.write().unwrap();
    let tree = repository.find_tree(index.write_tree().unwrap()).unwrap();
    let author = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let parent = repository
        .head()
        .ok()
        .map(|head| head.peel_to_commit().unwrap());
    let parents: Vec<_> = parent.iter().collect();
    repository
        .commit(Some("HEAD"), &author, &author, message, &tree, &parents)
        .unwrap()
        .to_string()
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    git2::Repository::init(repo.path()).unwrap();
    let base = commit(repo.path(), "a.txt", "base");
    let path = repo.path().to_string_lossy().into_owned();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots = vec![ManagementBot {
                id: BOT.into(),
                name: "Lead".into(),
                session_ids: vec![CHAT.into()],
                ..Default::default()
            }];
            Ok(())
        })
        .await
        .unwrap();
    store
        .upsert_project(Project {
            id: "project".into(),
            name: "Fixture".into(),
            repo_path: path.clone(),
            created_at: start(),
            updated_at: start(),
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
        .upsert_workspace(Workspace {
            id: "workspace".into(),
            instance_id: "instance".into(),
            host_id: "local".into(),
            project_id: "project".into(),
            name: "Work".into(),
            branch: Some("feature".into()),
            path,
            created_at: start(),
            updated_at: start(),
            kind: WorkspaceKind::Linked,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: Vec::new(),
            tag_names: Vec::new(),
            parent_workspace_id: None,
            section_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();
    let shared = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
        allow_commands: false,
    };
    store
        .set_external_access(0, true, &[shared], &[], start())
        .await
        .unwrap()
        .unwrap();
    for name in ["dot", "other"] {
        let grant = format!("grant-{name}");
        store
            .see_external_grant(&grant, name, true, start())
            .await
            .unwrap();
        let agent = ExternalAgentChoice::New {
            agent_id: name.into(),
            display_name: name.into(),
        };
        store
            .confirm_external_grant(&grant, agent, true, start())
            .await
            .unwrap();
    }
    store
        .record_external_worktree("instance", &base, start())
        .await
        .unwrap();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: WORK.into(),
                bot_id: BOT.into(),
                chat_id: CHAT.into(),
                title: None,
                task: "Add a file".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "instance".into(),
                workspace_name: "Work".into(),
                profile_id: "external:dot".into(),
                profile_name: "Dot".into(),
                agent_type: EXTERNAL_AGENT_TYPE.into(),
            },
            start(),
        )
        .await
        .unwrap();
    Fixture {
        tools: WorkTools { store },
        repo,
        _dir: dir,
    }
}

impl Fixture {
    async fn call(&self, agent: &str, minutes: i64, tool: &str, value: Value) -> Value {
        let context = context(agent, minutes);
        match self.tools.call(&context, tool, &arguments(value)).await {
            Ok(value) => value,
            Err(error) => json!({"refused":error.code.as_str()}),
        }
    }

    async fn claimed(&self, minutes: i64) -> String {
        let claim = self
            .call("dot", minutes, "work_claim", json!({"work":1}))
            .await;
        claim["claimId"]
            .as_str()
            .unwrap_or_else(|| panic!("{claim}"))
            .to_owned()
    }
}

#[tokio::test]
async fn only_the_agent_of_the_work_sees_it_and_the_last_claim_counts() {
    let fixture = fixture().await;
    let list = fixture.call("dot", 0, "work_list", json!({})).await;
    assert_eq!(list["work"][0]["work"], 1);
    assert_eq!(list["work"][0]["state"], "preparing");
    assert_eq!(list["work"][0]["claimedByYou"], false);
    let other = fixture.call("other", 0, "work_list", json!({})).await;
    assert_eq!(other["work"], json!([]));
    let refused = fixture
        .call("other", 0, "work_claim", json!({"work":1}))
        .await;
    assert_eq!(refused["refused"], "no_such_work");
    let first = fixture.claimed(0).await;
    let second = fixture.claimed(1).await;
    assert_eq!(BTreeSet::from([&first, &second]).len(), 2);
    assert_eq!(first.len(), 47);
    let note = |claim: &str| json!({"claimId":claim,"requestId":"request-1","note":"Reading"});
    let stale = fixture.call("dot", 2, "work_progress", note(&first)).await;
    assert_eq!(stale["refused"], "claim_invalid");
    let kept = fixture.call("dot", 2, "work_progress", note(&second)).await;
    assert_eq!(kept["leaseExpiresAt"], "2026-12-25T00:32:00Z");
    let claim = fixture
        .tools
        .claim(&context("dot", 3), &second)
        .await
        .unwrap();
    assert!(claim.writable);
    assert_eq!(claim.branch, "feature");
    assert_eq!(
        claim.worktree,
        dunce::canonicalize(fixture.repo.path()).unwrap()
    );
    let work = fixture.tools.store.external_work(WORK).await.unwrap();
    assert!(!format!("{work:?}").contains(&second));
}

#[tokio::test]
async fn a_question_is_answered_and_a_report_carries_the_commits() {
    let fixture = fixture().await;
    let claim = fixture.claimed(0).await;
    let asked = fixture
        .call(
            "dot",
            1,
            "work_ask",
            json!({"claimId":claim,"requestId":"request-1","question":"Which?","choices":["a","b"]}),
        )
        .await;
    assert_eq!(asked["state"], "needsInput");
    fixture
        .tools
        .store
        .post_external_message(WORK, "lead", "a", start() + Duration::minutes(2))
        .await
        .unwrap();
    let list = fixture.call("dot", 2, "work_list", json!({})).await;
    assert_eq!(list["work"][0]["pending"], "answer");
    let claim = fixture.claimed(3).await;
    commit(fixture.repo.path(), "build.sh", "add a script");
    let report = fixture
        .call(
            "dot",
            4,
            "work_report",
            json!({"claimId":claim,"requestId":"request-2","outcome":"done","summary":"Added it"}),
        )
        .await;
    assert_eq!(report["state"], "reported");
    assert_eq!(report["commits"][0]["subject"], "add a script");
    assert_eq!(report["uncommittedFiles"], 0);
    let item = fixture.tools.store.bot_assignment(WORK).await.unwrap();
    let item = item.unwrap();
    assert_eq!(item.state, BotAssignmentState::Reported);
    assert!(item.report.unwrap().starts_with("Added it"));
    let after = fixture
        .call("dot", 5, "work_claim", json!({"work":1}))
        .await;
    assert_eq!(after["refused"], "work_closed");
}

#[tokio::test]
async fn limits_are_counted_in_bytes() {
    let fixture = fixture().await;
    let claim = fixture.claimed(0).await;
    let summary = "字".repeat(1001);
    let report = fixture
        .call(
            "dot",
            1,
            "work_report",
            json!({"claimId":claim,"requestId":"request-1","outcome":"done","summary":summary}),
        )
        .await;
    assert_eq!(report["refused"], "too_large");
    let long = report_text(
        &"a".repeat(3000),
        Some(&"字".repeat(800)),
        &Default::default(),
    );
    assert!(long.len() <= 4096);
}

mod command_tools;
