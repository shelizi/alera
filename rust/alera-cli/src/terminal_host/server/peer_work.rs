use super::peer_files::{
    cleanup_orphan_peer_dirs, delete_peer_assignment_dir, PEER_FILES_RETENTION_DAYS,
};
use super::peer_task::{authorize, capacity, has_attachments, task};
use super::ServerActor;
use crate::terminal_host::peer_access::{PeerIdentity, Standing};
use alera_core::runtime::{PeerActor, PeerSourceState};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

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
    /// Missing from an older Alera, where only the user could stop it.
    #[serde(default)]
    by: Option<PeerActor>,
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

    /// Periodically runs `cleanup_peer_files` without touching disk on every 15s poll.
    pub(super) async fn cleanup_peer_files_if_due(&self) {
        use std::sync::atomic::{AtomicI64, Ordering};
        static LAST_CLEANUP_SECS: AtomicI64 = AtomicI64::new(0);
        let now = Utc::now().timestamp();
        let last = LAST_CLEANUP_SECS.load(Ordering::Relaxed);
        if now.saturating_sub(last) < 600 {
            return;
        }
        if LAST_CLEANUP_SECS
            .compare_exchange(last, now, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        {
            self.cleanup_peer_files().await;
        }
    }

    /// Removes expired pending uploads, retained files older than 7 days
    /// (keeping filenames with `deleted: true`), and orphaned folders.
    pub(super) async fn cleanup_peer_files(&self) {
        let now = Utc::now();
        let store = self.runtime_store.clone();
        let runtime_dir = self.runtime_dir.clone();
        let expired = store
            .expire_peer_pending_dispatches(now)
            .await
            .unwrap_or_default();
        let mut to_remove: Vec<String> = expired.into_iter().map(|(id, _)| id).collect();
        let pruned = store
            .prune_expired_peer_incoming_files(now - Duration::days(PEER_FILES_RETENTION_DAYS), now)
            .await
            .unwrap_or_default();
        to_remove.extend(pruned);
        // Without this list every folder would look like a leftover.
        let live = match store.active_peer_file_assignment_ids().await {
            Ok(live) => Some(live),
            Err(error) => {
                tracing::warn!("folders of received files were not looked at: {error}");
                None
            }
        };
        let changed = !to_remove.is_empty();
        let _ = tokio::task::spawn_blocking(move || {
            super::remote_result_files::cleanup_received(&runtime_dir);
            for assignment_id in to_remove {
                delete_peer_assignment_dir(&runtime_dir, &assignment_id);
            }
            if let Some(live) = live {
                cleanup_orphan_peer_dirs(&runtime_dir, &live);
            }
        })
        .await;
        if changed {
            self.notice_room(None);
        }
    }

    pub(super) async fn peer_work(
        &mut self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
    ) -> Result<Value, &'static str> {
        self.peer_account_matches(&peer).await?;
        Box::pin(self.authorized_peer_work(peer, kind, payload)).await
    }

    pub(super) async fn peer_account_matches(
        &self,
        peer: &PeerIdentity,
    ) -> Result<(), &'static str> {
        let account = self.peer_account().await;
        if !self.account_push.private_cloud_enabled
            || account.as_deref().ok() != Some(peer.account_id.as_str())
        {
            return Err("not_approved");
        }
        Ok(())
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
        if super::peer_lead_work::is_lead_request(kind) {
            let catalog = catalog.as_ref().ok_or("unavailable")?;
            return self
                .peer_lead_request(&peer, &owner, catalog, kind, payload)
                .await;
        }
        let mut by = PeerActor::User;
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
                if s.version < 0 {
                    return Err("invalid_request");
                }
                by = s.by.unwrap_or(by);
                (s.command_id, s.version, Some(s.version))
            }
            _ => return Err("unknown_request"),
        };
        let lookup = || store.peer_command(&owner, &id);
        let existing = lookup().await.map_err(|_| "unavailable")?;
        if existing.is_none() {
            if let Some(pending) = store
                .peer_pending_dispatch(&owner, &id)
                .await
                .map_err(|_| "unavailable")?
            {
                // Sent again by a computer that is approved again: nothing of
                // it ever began here, so it starts like a new one.
                let again = kind == "peer.dispatch"
                    && pending.problem.as_deref() == Some("access_closed")
                    && serde_json::from_str::<Value>(&pending.body).is_ok_and(|it| it == payload);
                if !again {
                    return self
                        .handle_pending_peer_request(
                            kind,
                            &owner,
                            &id,
                            catalog.as_ref(),
                            payload,
                            pending,
                        )
                        .await;
                }
                store
                    .reopen_peer_pending_dispatch(&owner, &id)
                    .await
                    .map_err(|_| "unavailable")?;
            }
        }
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
            if let Some(why) = self.peer_choice_refusal(&t).await? {
                return Ok(json!({"modelRefused":why}));
            }
            if has_attachments(&t) {
                return self
                    .begin_pending_peer_dispatch(&peer, &owner, &t, &payload.to_string())
                    .await;
            }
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
                "text":t.text,
                "model":t.model,
                "effort":t.effort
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
            let control = store.peer_control(&assignment).await;
            let control = control.map_err(|_| "unavailable")?;
            if control.is_some_and(|control| !super::peer_lead_work::may_order(&control, by)) {
                return Err("not_in_charge");
            }
            self.stop_worker(&assignment)
                .await
                .map_err(|_| "stop_refused")?;
            self.end_peer_messages(&assignment).await;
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
    #[cfg(feature = "isolated-host-conformance")]
    #[tokio::test]
    async fn peer_dispatch_checks_scope_replay_and_version_before_effects() {
        Box::pin(exercise_dispatch()).await;
    }

    #[cfg(feature = "isolated-host-conformance")]
    async fn exercise_dispatch() {
        use crate::terminal_host::peer_access::scope::profile_risks;
        let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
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

    #[test]
    fn peer_requests_take_no_extra_fields() {
        assert!(serde_json::from_value::<Stop>(
            json!({"commandId":"x","version":1,"assignmentId":"other"})
        )
        .is_err());
        assert!(serde_json::from_value::<Cursor>(
            json!({"commandId":"x","after":0,"source":"other"})
        )
        .is_err());
    }
}
