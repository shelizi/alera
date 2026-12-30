use super::ServerActor;
use crate::terminal_host::peer_access::{scope::Catalog, PeerIdentity, Standing};
use alera_core::runtime::PeerSourceState;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Task {
    command_id: String,
    project_id: String,
    workspace_id: String,
    profile_id: String,
    text: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cursor {
    command_id: String,
    after: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stop {
    command_id: String,
    version: i64,
}

pub(super) fn task(body: Value) -> Result<Task, &'static str> {
    if body.get("attachments").is_some() {
        return Err("attachments_not_supported");
    }
    let t: Task = serde_json::from_value(body).map_err(|_| "invalid_request")?;
    if [&t.project_id, &t.workspace_id, &t.profile_id]
        .iter()
        .any(|id| id.is_empty() || id.len() > 256 || id.trim() != id.as_str())
        || t.text.len() > 4096
        || super::room_requests::check_peer_task_text(&t.command_id, &t.text).is_err()
    {
        return Err("invalid_request");
    }
    Ok(t)
}
fn authorize(c: &Catalog, t: &Task) -> Result<(), &'static str> {
    let project = c
        .projects
        .iter()
        .find(|p| p.id == t.project_id)
        .ok_or("project_denied")?;
    if !project.worktrees.iter().any(|w| w.id == t.workspace_id) {
        return Err("workspace_denied");
    }
    if !c.profiles.iter().any(|p| p.id == t.profile_id) {
        return Err("profile_denied");
    }
    Ok(())
}
fn capacity(c: &Catalog, (active, today): (i64, i64)) -> Result<(), &'static str> {
    if active >= i64::from(c.max_concurrent) {
        return Err("busy");
    }
    if today >= i64::from(c.daily_limit) {
        return Err("daily_limit");
    }
    Ok(())
}

/// The computer whose task may not be given to an Agent any more.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct RefusedSource {
    pub runtime_id: String,
    pub name: String,
}

impl ServerActor {
    /// Asked again right before the Agent gets the task, because everything can
    /// change while it starts. What cannot be read is refused.
    pub(super) async fn check_peer_task(&self, assignment: &str) -> Result<(), RefusedSource> {
        let mut about = RefusedSource::default();
        match self.peer_task_allowed(assignment, &mut about).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(about),
            Err(error) => {
                tracing::warn!("the permission of a peer task was not read: {error}");
                Err(about)
            }
        }
    }

    async fn peer_task_allowed(
        &self,
        assignment: &str,
        about: &mut RefusedSource,
    ) -> anyhow::Result<bool> {
        let store = &self.runtime_store;
        let Some((source, body)) = store.peer_command_of(assignment).await? else {
            return Ok(false);
        };
        let (account, runtime, key): (String, String, String) = serde_json::from_str(&source)?;
        about.runtime_id = runtime;
        // `standing` would take the old key of this work for a changed one and
        // turn a newer approval off, so the approval is only read here.
        let sources = store.peer_sources(&account).await?;
        let source = sources
            .into_iter()
            .find(|source| source.runtime_id == about.runtime_id);
        let Some(source) = source else {
            return Ok(false);
        };
        about.name.clone_from(&source.name);
        let signed_in = store.alera_account().await?;
        if !self.account_push.private_cloud_enabled
            || signed_in.is_none_or(|own| own.account_id != account)
            || source.public_key != key
            || source.state != PeerSourceState::Allowed
        {
            return Ok(false);
        }
        let asked = task(serde_json::from_str(&body)?).map_err(anyhow::Error::msg)?;
        // Also fails while the whole list is closed.
        let catalog = self.account_push.peer_access.catalog(&source).await?;
        Ok(authorize(&catalog, &asked).is_ok())
    }

    pub(super) async fn peer_work(
        &mut self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
    ) -> Result<Value, &'static str> {
        if !self.account_push.private_cloud_enabled
            || self.peer_account().await.as_deref().ok() != Some(peer.account_id.as_str())
        {
            return Err("not_approved");
        }
        Box::pin(self.authorized_peer_work(peer, kind, payload)).await
    }
    async fn authorized_peer_work(
        &mut self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
    ) -> Result<Value, &'static str> {
        let access = &self.account_push.peer_access;
        let source = match access.standing(&peer).await {
            Standing::Allowed(source) => source,
            Standing::Closed if kind == "peer.stop" => match access.approved_source(&peer).await {
                Some(source) => source,
                None => return Err("not_approved"),
            },
            _ => return Err("not_approved"),
        };
        let catalog = if kind == "peer.stop" {
            None
        } else {
            Some(access.catalog(&source).await.map_err(|_| "unavailable")?)
        };
        let owner = json!([peer.account_id, peer.runtime_id, peer.public_key]).to_string();
        let store = self.runtime_store.clone();
        let (id, after, stop) = match kind {
            "peer.dispatch" => {
                let t = task(payload.clone())?;
                let catalog = catalog.as_ref().ok_or("unavailable")?;
                authorize(catalog, &t)?;
                (t.command_id, 0, None)
            }
            "peer.events" => {
                let c: Cursor =
                    serde_json::from_value(payload.clone()).map_err(|_| "invalid_request")?;
                if c.after < 0 {
                    return Err("invalid_request");
                }
                (c.command_id, c.after, None)
            }
            "peer.stop" => {
                let s: Stop =
                    serde_json::from_value(payload.clone()).map_err(|_| "invalid_request")?;
                if s.version < 1 {
                    return Err("invalid_request");
                }
                (s.command_id, s.version, Some(s.version))
            }
            _ => return Err("unknown_request"),
        };
        let lookup = || store.peer_command(&owner, &id);
        let existing = lookup().await.map_err(|_| "unavailable")?;
        let assignment = if let Some((assignment, body)) = existing {
            if kind != "peer.stop" {
                let saved: Value = serde_json::from_str(&body).map_err(|_| "unavailable")?;
                let catalog = catalog.as_ref().ok_or("unavailable")?;
                authorize(catalog, &task(saved.clone())?)?;
                if kind == "peer.dispatch" && saved != payload {
                    return Err("command_conflict");
                }
            }
            assignment
        } else {
            let rekeyed = store
                .peer_command_rekeyed(&peer.account_id, &peer.runtime_id, &peer.public_key, &id)
                .await
                .map_err(|_| "unavailable")?;
            // "not_found" allows the source to send it again, so it is said
            // only of work that never came.
            match (kind, rekeyed) {
                ("peer.dispatch", false) => {}
                ("peer.dispatch", true) => return Err("command_conflict"),
                (_, true) => return Err("source_changed"),
                (_, false) => return Err("not_found"),
            }
            let catalog = catalog.as_ref().ok_or("unavailable")?;
            let (account, runtime) = (&peer.account_id, &peer.runtime_id);
            let counts = store.peer_counts(account, runtime).await;
            capacity(catalog, counts.map_err(|_| "unavailable")?)?;
            let t = task(payload.clone())?;
            // Work that is stored never comes here, so this is always a start.
            // One that fails counts too, or it could be tried without end.
            store
                .note_peer_start(account, runtime)
                .await
                .map_err(|_| "unavailable")?;
            let request = serde_json::from_value(json!({
                "messageId":uuid::Uuid::new_v4().to_string(),
                "projectId":t.project_id,
                "workspaceId":t.workspace_id,
                "profileId":t.profile_id,
                "text":t.text
            }))
            .map_err(|_| "invalid_request")?;
            self.start_scoped_worker(request, Some((&owner, &id, &payload.to_string())))
                .await
                .map_err(|error| {
                    if error.error_code()
                        == Some(super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE)
                    {
                        super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE
                    } else {
                        "start_refused"
                    }
                })?;
            lookup()
                .await
                .map_err(|_| "unavailable")?
                .ok_or("unavailable")?
                .0
        };
        let page = store
            .peer_events(&assignment, after)
            .await
            .map_err(|_| "unavailable")?;
        if stop == page["version"].as_i64() && stop.is_some() {
            self.stop_worker(&assignment)
                .await
                .map_err(|_| "stop_refused")?;
            return store
                .peer_events(&assignment, after)
                .await
                .map_err(|_| "unavailable");
        }
        Ok(page)
    }
}

#[cfg(test)]
#[path = "peer_work_security_tests.rs"]
pub(super) mod security_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::peer_access::scope::*;
    #[cfg(feature = "isolated-host-conformance")]
    #[tokio::test]
    async fn peer_dispatch_checks_scope_replay_and_version_before_effects() {
        Box::pin(exercise_dispatch()).await;
    }

    #[cfg(feature = "isolated-host-conformance")]
    async fn exercise_dispatch() {
        use crate::terminal_host::peer_access::scope::profile_risks;
        std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
        let mut fixture = super::super::bot_worker_dispatch_tests::Fixture::new(true).await;
        let actor = &mut fixture.actor;
        let store = actor.runtime_store.clone();
        let p = PeerIdentity {
            account_id: "account".into(),
            runtime_id: "source".into(),
            public_key: "key".into(),
        };
        let id = uuid::Uuid::new_v4().to_string();
        let body = json!({"commandId":id,"projectId":"project","workspaceId":"workspace","profileId":"worker","text":"hello"});
        assert_eq!(
            actor
                .peer_work(p.clone(), "peer.dispatch", body.clone())
                .await,
            Err("not_approved")
        );
        let mut settings = store.peer_access_settings().await.unwrap();
        settings.enabled = true;
        settings.project_ids.insert("project".into());
        let profile = store.find_agent_profile("worker").await.unwrap().unwrap();
        settings
            .profiles
            .insert("worker".into(), profile_risks(&profile));
        store.set_peer_access_settings(&settings).await.unwrap();
        for source in ["source", "other"] {
            store
                .approve_peer_source("account", source, "Name", "key")
                .await
                .unwrap();
        }
        let start = actor
            .authorized_peer_work(p.clone(), "peer.dispatch", body.clone())
            .await
            .unwrap();
        assert_eq!(start["events"][0]["state"], "preparing");
        assert_eq!(start["version"], 1, "{start}");
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.dispatch", body.clone())
                .await
                .unwrap(),
            start
        );
        let mut changed = body.clone();
        changed["text"] = json!("other");
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.dispatch", changed)
                .await,
            Err("command_conflict")
        );
        let other = PeerIdentity {
            runtime_id: "other".into(),
            ..p.clone()
        };
        let read = json!({"commandId":id,"after":0});
        let stop = json!({"commandId":id,"version":1});
        assert_eq!(
            actor
                .authorized_peer_work(other.clone(), "peer.events", read.clone())
                .await,
            Err("not_found")
        );
        assert_eq!(
            actor
                .authorized_peer_work(other, "peer.stop", stop.clone())
                .await,
            Err("not_found")
        );
        let stale = actor
            .authorized_peer_work(p.clone(), "peer.stop", json!({"commandId":id,"version":2}))
            .await
            .unwrap();
        assert_eq!(stale["version"], 1);
        let stopped = actor
            .authorized_peer_work(p.clone(), "peer.stop", stop.clone())
            .await
            .unwrap();
        assert_eq!(stopped["events"][0]["state"], "stopped");
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.stop", stop)
                .await
                .unwrap(),
            stopped
        );
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.dispatch", body)
                .await
                .unwrap()["version"],
            2
        );
        assert_eq!(actor.sessions.len(), 1);
        for (_, mut session) in actor.sessions.drain() {
            let _ = session.terminate(true, &actor.history, 1024).await;
        }
        store
            .limit_peer_source("account", "source", Some(&Default::default()), None)
            .await
            .unwrap();
        assert_eq!(
            actor.authorized_peer_work(p, "peer.events", read).await,
            Err("project_denied")
        );
    }
    fn request() -> Value {
        json!({"commandId":uuid::Uuid::new_v4().to_string(),"projectId":"p","workspaceId":"w","profileId":"a","text":"task"})
    }
    #[test]
    fn peer_rejects_extra_authority_and_attachments() {
        for field in ["projectId", "workspaceId", "profileId"] {
            let mut body = request();
            body[field] = json!(" id ");
            assert!(task(body).is_err());
        }
        for field in [
            "accountId",
            "source",
            "runtimeId",
            "publicKey",
            "model",
            "effort",
            "command",
            "path",
            "profileRevision",
            "approved",
            "attachments",
        ] {
            let mut body = request();
            body[field] = json!(true);
            assert!(task(body).is_err());
        }
        for text in ["".to_string(), "x".repeat(4097)] {
            let mut body = request();
            body["text"] = json!(text);
            assert!(task(body).is_err());
        }
        assert!(serde_json::from_value::<Stop>(
            json!({"commandId":"x","version":1,"assignmentId":"other"})
        )
        .is_err());
        assert!(serde_json::from_value::<Cursor>(
            json!({"commandId":"x","after":0,"source":"other"})
        )
        .is_err());
    }
    #[test]
    fn peer_requires_all_three_grants_and_both_limits() {
        let mut c = Catalog {
            max_concurrent: 2,
            daily_limit: 20,
            ..Default::default()
        };
        let t = task(request()).unwrap();
        assert_eq!(authorize(&c, &t), Err("project_denied"));
        c.projects.push(CatalogProject {
            id: "p".into(),
            name: String::new(),
            worktrees: vec![],
        });
        assert_eq!(authorize(&c, &t), Err("workspace_denied"));
        c.projects[0].worktrees.push(CatalogWorktree {
            id: "w".into(),
            name: String::new(),
        });
        assert_eq!(authorize(&c, &t), Err("profile_denied"));
        c.profiles.push(CatalogProfile {
            id: "a".into(),
            name: String::new(),
            agent_type: "codex".into(),
        });
        assert!(authorize(&c, &t).is_ok());
        assert_eq!(capacity(&c, (2, 3)), Err("busy"));
        assert_eq!(capacity(&c, (1, 20)), Err("daily_limit"));
        assert!(capacity(&c, (1, 19)).is_ok());
    }
}
