//! What the computer that gave out a piece of work may read of it: the files it
//! changed with their differences, and the files its reports name. The other
//! computer never names a path. It gets a list and asks for one entry of it,
//! and the list is made again for every request, so nothing outside the work
//! can be asked for.
use super::peer_files::PEER_FILES_DIR_NAME;
use super::peer_result_list::{listing, part, told, Guard, Listing, Sources};
use super::peer_work::{authorize, task};
use super::secret_content::Prints;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::peer_access::{PeerIdentity, Standing};
use alera_core::runtime::RuntimeStore;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use tokio::sync::oneshot::Sender;

const MAX_REPORTS: i64 = 20;

type Reply = Sender<Result<Value, &'static str>>;

pub(super) fn is_result_request(kind: &str) -> bool {
    matches!(kind, "peer.results" | "peer.diff" | "peer.fetch")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfWork {
    command_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfResult {
    command_id: String,
    result_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fetch {
    command_id: String,
    result_id: String,
    offset: u64,
    /// Asked for with the first part, to check the whole file at the end.
    hash: bool,
}

enum Asked {
    List,
    Diff(String),
    Fetch { id: String, offset: u64, hash: bool },
}

async fn answer(
    store: RuntimeStore,
    sources: Sources,
    asked: Asked,
) -> Result<Value, &'static str> {
    let (stored, worktree) = (sources.stored.clone(), sources.worktree.clone());
    let done = tokio::task::spawn_blocking(move || -> Result<_, &'static str> {
        let listing = listing(&sources);
        match asked {
            Asked::List => Ok((told(&listing), None)),
            Asked::Diff(id) => {
                let entry = listing.files.into_iter().find(|entry| entry.id == id);
                let entry = entry.ok_or("file_changed")?;
                let kept = entry.diff.ok_or(entry.problem.unwrap_or("not_found"))?;
                Ok((Value::Null, Some(kept)))
            }
            Asked::Fetch { id, offset, hash } => {
                let entry = listing.files.iter().find(|entry| entry.id == id);
                let entry = entry.ok_or("file_changed")?;
                Ok((part(entry, offset, hash)?, None))
            }
        }
    });
    let (told, kept) = done.await.map_err(|_| "unavailable")??;
    let Some((message, path)) = kept else {
        return Ok(told);
    };
    let (diff, truncated) = store
        .room_change_diff(&message, &path)
        .await
        .map_err(|_| "unavailable")?
        .ok_or("not_found")?;
    // It can hold what the file no longer does.
    let checked = tokio::task::spawn_blocking(move || {
        match Guard::new(&stored, &worktree).refuses_difference(&diff) {
            true => Err("secret_file"),
            false => Ok(json!({"diff":diff,"truncated":truncated})),
        }
    });
    checked.await.map_err(|_| "unavailable")?
}

impl ServerActor {
    /// The work of this command, as far as the computer may still see it.
    /// None while it waits for its files and has nothing yet.
    async fn peer_result_work(
        &self,
        peer: &PeerIdentity,
        command: &str,
    ) -> Result<Option<(String, String)>, &'static str> {
        self.peer_account_matches(peer).await?;
        let access = &self.account_push.peer_access;
        let Standing::Allowed(source) = access.standing(peer).await else {
            return Err("not_approved");
        };
        let catalog = access.catalog(&source).await.map_err(|_| "unavailable")?;
        let owner = json!([peer.account_id, peer.runtime_id, peer.public_key]).to_string();
        let store = &self.runtime_store;
        let known = store.peer_command(&owner, command).await;
        let Some((assignment, body)) = known.map_err(|_| "unavailable")? else {
            let waiting = store.peer_pending_dispatch(&owner, command).await;
            return match waiting.map_err(|_| "unavailable")? {
                Some(_) => Ok(None),
                None => Err("not_found"),
            };
        };
        let asked = task(serde_json::from_str(&body).map_err(|_| "unavailable")?)?;
        authorize(&catalog, &asked)?;
        Ok(Some((assignment, asked.workspace_id)))
    }

    async fn peer_result_sources(
        &self,
        assignment: String,
        workspace: &str,
    ) -> Result<Sources, &'static str> {
        let store = &self.runtime_store;
        let unavailable = |_| "unavailable";
        let item = store
            .bot_assignment(&assignment)
            .await
            .map_err(unavailable)?;
        if item.is_none_or(|item| item.workspace_id != workspace) {
            return Err("workspace_denied");
        }
        let workspace = store.find_workspace(workspace).await.map_err(unavailable)?;
        let workspace = workspace.ok_or("workspace_denied")?;
        let reports = store.work_reports(&assignment, MAX_REPORTS).await;
        let reports = reports.map_err(unavailable)?;
        let ids: Vec<&str> = reports.iter().map(|(id, _)| id.as_str()).collect();
        let changes = store.room_changes(&ids).await.map_err(unavailable)?;
        let stored = store.secret_prints(&assignment).await;
        let stored = stored.map_err(unavailable)?;
        let stored: Prints = stored
            .map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(|_| "unavailable")?
            .unwrap_or_default();
        Ok(Sources {
            worktree: PathBuf::from(workspace.path),
            received: self.runtime_dir.join(PEER_FILES_DIR_NAME).join(&assignment),
            assignment,
            reports,
            changes,
            stored,
        })
    }

    /// Looks at the permission here and reads beside the server actor.
    pub(super) async fn answer_peer_results(
        &self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
        reply: Reply,
    ) {
        let asked = match kind {
            "peer.results" => {
                serde_json::from_value::<OfWork>(payload).map(|it| (it.command_id, Asked::List))
            }
            "peer.diff" => serde_json::from_value::<OfResult>(payload)
                .map(|it| (it.command_id, Asked::Diff(it.result_id))),
            _ => serde_json::from_value::<Fetch>(payload).map(|it| {
                let asked = Asked::Fetch {
                    id: it.result_id,
                    offset: it.offset,
                    hash: it.hash,
                };
                (it.command_id, asked)
            }),
        };
        let Ok((command, asked)) = asked else {
            let _ = reply.send(Err("invalid_request"));
            return;
        };
        let sources = match self.peer_result_work(&peer, &command).await {
            Ok(Some((assignment, workspace))) => {
                self.peer_result_sources(assignment, &workspace).await
            }
            Ok(None) => {
                let empty = match asked {
                    Asked::List => Ok(told(&Listing::default())),
                    _ => Err("not_found"),
                };
                let _ = reply.send(empty);
                return;
            }
            Err(code) => Err(code),
        };
        let sources = match sources {
            Ok(sources) => sources,
            Err(code) => {
                let _ = reply.send(Err(code));
                return;
            }
        };
        let (store, inbox) = (self.runtime_store.clone(), self.inbox.clone());
        tokio::spawn(async move {
            let outcome = answer(store, sources, asked).await;
            let _ = inbox.send(ServerCommand::PeerResultRead {
                peer,
                command,
                outcome,
                reply,
            });
        });
    }

    /// The permission may have gone while the disk was read.
    pub(super) async fn end_peer_result(
        &self,
        peer: PeerIdentity,
        command: &str,
        outcome: Result<Value, &'static str>,
        reply: Reply,
    ) {
        let allowed = self.peer_result_work(&peer, command).await;
        let _ = reply.send(allowed.and(outcome));
    }
}
