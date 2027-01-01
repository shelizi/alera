use super::*;
use crate::runtime::{is_secret_file_name, ExternalRequestKey, RuntimeStore};

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    (dir, store)
}

fn new_agent(id: &str) -> ExternalAgentChoice {
    ExternalAgentChoice::New {
        agent_id: id.into(),
        display_name: "Dot".into(),
    }
}

#[tokio::test]
async fn everything_is_off_and_a_revision_guards_changes() {
    let (_dir, store) = store().await;
    assert_eq!(
        store.external_settings().await.unwrap(),
        ExternalSettings::default()
    );
    assert!(store.external_projects().await.unwrap().is_empty());
    let project = ExternalProject {
        project_id: "p".into(),
        allow_write: false,
        allow_commands: false,
    };
    let now = Utc::now();
    assert!(store
        .set_external_access(1, true, &[], &[], now)
        .await
        .unwrap()
        .is_none());
    let stored = store
        .set_external_access(0, true, std::slice::from_ref(&project), &[], now)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.revision, 1);
    assert_eq!(store.external_project("p").await.unwrap(), Some(project));
    store.disable_external_access().await.unwrap();
    assert!(!store.external_settings().await.unwrap().enabled);
    // Building the tables again changes nothing.
    store.migrate_external_access().await.unwrap();
    assert_eq!(store.external_projects().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_grant_waits_until_it_is_confirmed_and_joining_replaces_the_old_one() {
    let (_dir, store) = store().await;
    let now = Utc::now();
    let see = |grant: &'static str| store.see_external_grant(grant, "Dot", false, now);
    assert_eq!(
        see("one").await.unwrap(),
        ExternalStanding::Pending { new: true }
    );
    assert_eq!(
        see("one").await.unwrap(),
        ExternalStanding::Pending { new: false }
    );
    let agent = store
        .confirm_external_grant("one", new_agent("a"), true, now)
        .await
        .unwrap();
    assert_eq!(
        see("one").await.unwrap(),
        ExternalStanding::Active(agent.clone())
    );
    see("two").await.unwrap();
    store
        .confirm_external_grant("two", ExternalAgentChoice::Existing("a".into()), true, now)
        .await
        .unwrap();
    assert_eq!(see("one").await.unwrap(), ExternalStanding::Refused);
    assert_eq!(see("two").await.unwrap(), ExternalStanding::Active(agent));
    store.revoke_external_agent("a", now).await.unwrap();
    assert_eq!(see("two").await.unwrap(), ExternalStanding::Refused);
}

#[tokio::test]
async fn waiting_grants_are_limited_expire_and_can_be_revoked_unseen() {
    let (_dir, store) = store().await;
    let now = Utc::now();
    for index in 0..MAX_PENDING_EXTERNAL_GRANTS {
        store
            .see_external_grant(&format!("g{index}"), "Dot", false, now)
            .await
            .unwrap();
    }
    let sixth = store.see_external_grant("g9", "Dot", false, now).await;
    assert_eq!(sixth.unwrap(), ExternalStanding::Refused);
    let later = now + Duration::hours(PENDING_HOURS + 1);
    assert!(store.external_grants(later).await.unwrap().is_empty());
    store.revoke_external_grant("unseen", now).await.unwrap();
    let unseen = store.see_external_grant("unseen", "Dot", false, now).await;
    assert_eq!(unseen.unwrap(), ExternalStanding::Refused);
}

#[tokio::test]
async fn a_request_key_is_taken_once() {
    let (_dir, store) = store().await;
    let key = ExternalRequestKey {
        assignment_id: "a".into(),
        tool: "commit".into(),
        request_id: "request-1".into(),
    };
    let now = Utc::now();
    assert!(store
        .begin_external_request(&key, "c", "s", now)
        .await
        .unwrap());
    assert!(!store
        .begin_external_request(&key, "c", "s", now)
        .await
        .unwrap());
    store
        .finish_external_request(&key, "done", Some("{}"))
        .await
        .unwrap();
    let record = store
        .external_request_by_claim("c", "commit", "request-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (record.state.as_str(), record.result.as_deref()),
        ("done", Some("{}"))
    );
}

#[test]
fn key_and_credential_names_are_recognised() {
    for name in [
        "server.PEM",
        "a.key",
        "id_rsa.pub",
        "Credentials.json",
        "secrets.yaml",
    ] {
        assert!(is_secret_file_name(name), "{name}");
    }
    for name in ["keyboard.dart", "monkey", "my_secrets.rs", "pem"] {
        assert!(!is_secret_file_name(name), "{name}");
    }
}

#[tokio::test]
async fn access_follows_what_the_user_chose() {
    let (_dir, store) = store().await;
    let now = Utc::now();
    store
        .see_external_grant("one", "Dot", true, now)
        .await
        .unwrap();
    let agent = store
        .confirm_external_grant("one", new_agent("a"), false, now)
        .await
        .unwrap();
    assert!(!agent.can_write);
    let raised = store
        .update_external_agent("a", None, Some(true), None)
        .await
        .unwrap()
        .unwrap();
    assert!(raised.can_write);
    assert_eq!(raised.display_name, "Dot");
}

#[test]
fn a_changed_index_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let repository = git2::Repository::init(dir.path()).unwrap();
    let add = |name: &str| {
        std::fs::write(dir.path().join(name), "x").unwrap();
        let mut index = repository.index().unwrap();
        index.add_path(std::path::Path::new(name)).unwrap();
        index.write().unwrap();
    };
    add("main.rs");
    assert!(crate::runtime::tracked_secret_files(dir.path())
        .unwrap()
        .is_empty());
    add("server.pem");
    assert_eq!(
        crate::runtime::tracked_secret_files(dir.path()).unwrap(),
        ["server.pem"]
    );
    assert_eq!(
        crate::runtime::last_secret_files(dir.path()),
        Some(vec!["server.pem".to_owned()])
    );
}

#[tokio::test]
async fn many_failures_are_counted_and_never_push_out_a_write() {
    let (_dir, store) = store().await;
    let entry = |tool: &str, code: &str, path: &str| crate::runtime::ExternalAuditEntry {
        agent_id: "a".into(),
        grant_id: "g".into(),
        tool: tool.into(),
        path: Some(path.into()),
        code: code.into(),
        ..Default::default()
    };
    let now = Utc::now();
    store
        .add_external_audit(&entry("apply_patch", "ok", "a.txt"), now)
        .await
        .unwrap();
    for path in 0..20 {
        store
            .add_external_audit(&entry("read_file", "path_denied", &path.to_string()), now)
            .await
            .unwrap();
    }
    let rows = store.external_audit(None, 100).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].repeats, rows[0].path.as_deref()), (20, Some("0")));
    assert_eq!((rows[1].repeats, rows[1].tool.as_str()), (1, "apply_patch"));
}

#[tokio::test]
async fn taking_writing_away_takes_commands_away_until_they_are_allowed_again() {
    let (_dir, store) = store().await;
    let now = Utc::now();
    store
        .see_external_grant("g1", "Dot", true, now)
        .await
        .unwrap();
    store
        .confirm_external_grant("g1", new_agent("dot"), true, now)
        .await
        .unwrap();
    let allowed =
        |store: RuntimeStore| async move { store.external_agent("dot").await.unwrap().unwrap() };
    store
        .set_external_agent_commands("dot", true)
        .await
        .unwrap();
    assert!(allowed(store.clone()).await.allow_commands);
    for write in [false, true] {
        store
            .update_external_agent("dot", None, Some(write), None)
            .await
            .unwrap();
        assert!(!allowed(store.clone()).await.allow_commands);
    }
    // A read-only Agent cannot be allowed at all.
    store
        .update_external_agent("dot", None, Some(false), None)
        .await
        .unwrap();
    store
        .set_external_agent_commands("dot", true)
        .await
        .unwrap();
    assert!(!allowed(store.clone()).await.allow_commands);

    let mut project = ExternalProject {
        project_id: "p".into(),
        allow_write: true,
        allow_commands: true,
    };
    for (write, commands) in [(true, true), (false, true), (true, false)] {
        project.allow_write = write;
        // What an app sends back after it read the stored row.
        if let Some(stored) = store.external_project("p").await.unwrap() {
            project.allow_commands = stored.allow_commands;
        }
        let revision = store.external_settings().await.unwrap().revision;
        store
            .set_external_access(revision, true, std::slice::from_ref(&project), &[], now)
            .await
            .unwrap()
            .unwrap();
        let stored = store.external_project("p").await.unwrap().unwrap();
        assert_eq!(stored.allow_commands, write && commands);
    }
}
