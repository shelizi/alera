use std::collections::{HashMap, VecDeque};

use crate::terminal_host::host_error::HostError;
use crate::terminal_host::protocol::error_response;
use crate::terminal_host::session::workspace_shutdown::WorkspaceShutdown;
use crate::terminal_host::session::Session;

use super::runtime_mutations::{
    preflight_runtime_mutation, run_runtime_mutation, RuntimeMutationFinished,
    RuntimeMutationOutcome, RuntimeMutationRequest,
};
use super::{ServerActor, ServerCommand};

const MAX_MUTATIONS: usize = 256;

struct QueuedMutation {
    client_id: u64,
    request_id: i64,
    mutation: RuntimeMutationRequest,
}

#[derive(Default)]
pub(super) struct RuntimeMutationQueue {
    active: bool,
    active_tab_removal: Option<String>,
    active_managed_workspace_removal: Option<String>,
    #[cfg(test)]
    parked: bool,
    pending: VecDeque<QueuedMutation>,
    in_flight: usize,
    pub(super) pending_workspace_shutdowns: HashMap<String, WorkspaceShutdown>,
}

impl RuntimeMutationQueue {
    pub(super) fn outstanding(&self) -> usize {
        usize::from(self.active) + self.pending.len()
    }

    pub(super) fn has_runtime_mutations(&self) -> bool {
        self.in_flight > 0
    }

    /// A scope is provable only when every admitted mutation is a managed
    /// checkout removal. Keep all other mutation kinds globally serialized.
    pub(super) fn managed_removal_targets(&self) -> Option<Vec<String>> {
        let mut targets = Vec::new();
        if self.active {
            targets.push(self.active_managed_workspace_removal.clone()?);
        }
        for queued in &self.pending {
            match &queued.mutation {
                RuntimeMutationRequest::RemoveManagedWorkspace { request } => {
                    targets.push(request.id.clone());
                }
                _ => return None,
            }
        }
        targets.extend(self.pending_workspace_shutdowns.keys().cloned());
        targets.sort();
        targets.dedup();
        Some(targets)
    }

    /// Check the durable workspace owner and the actual launch directory,
    /// not just a caller-supplied Workspace ID. A legacy terminal can start
    /// in a different checkout, so a path alias must not bypass the fence.
    pub(super) async fn permits_workspace_execution(
        &self,
        store: &alera_core::runtime::RuntimeStore,
        workspace_id: &str,
        working_directory: Option<&str>,
    ) -> bool {
        if !self.has_runtime_mutations() {
            return true;
        }
        let Some(targets) = self.managed_removal_targets() else {
            return false;
        };
        if workspace_id.is_empty() || targets.iter().any(|id| id == workspace_id) {
            return false;
        }
        let Ok(Some(workspace)) = store.find_workspace(workspace_id).await else {
            return false;
        };
        if workspace.status != alera_core::runtime::WorkspaceStatus::Active
            || workspace.host_id != alera_core::runtime::LOCAL_HOST_ID
        {
            return false;
        }
        let mut paths = Vec::with_capacity(targets.len());
        for id in targets {
            let Ok(Some(target)) = store.find_workspace(&id).await else {
                // During the final Store/actor handoff, wait for completion
                // rather than guess which checkout was deleted.
                return false;
            };
            paths.push(target.path);
        }
        let root = workspace.path;
        let cwd = working_directory.unwrap_or(&root).to_owned();
        tokio::task::spawn_blocking(move || {
            let Ok(root) = dunce::canonicalize(root) else { return false };
            let Ok(cwd) = dunce::canonicalize(cwd) else { return false };
            if !cwd.is_dir() || !cwd.starts_with(&root) {
                return false;
            }
            paths.into_iter().all(|path| {
                dunce::canonicalize(path).is_ok_and(|target| {
                    !root.starts_with(&target) && !cwd.starts_with(&target)
                })
            })
        }).await.unwrap_or(false)
    }

    /// Existing PTYs in unrelated workspaces may continue accepting input
    /// and views while managed worktree deletion waits for process exit or
    /// filesystem cleanup. Other mutation kinds keep the global fence.
    /// Include queued removals and original execution scopes of moved PTYs.
    pub(super) fn allows_existing_terminal_io(&self, session: &Session) -> bool {
        if !session.running() || session.workspace_id.is_empty() {
            return false;
        }
        let unrelated = |workspace_id: &str| {
            session.workspace_id != workspace_id
                && !session.moved_workspace_fence.contains(workspace_id)
        };
        if self
            .pending_workspace_shutdowns
            .contains_key(&session.workspace_id)
            || session
                .moved_workspace_fence
                .iter()
                .any(|id| self.pending_workspace_shutdowns.contains_key(id))
        {
            return false;
        }
        if self.active
            && !self
                .active_managed_workspace_removal
                .as_deref()
                .is_some_and(|id| unrelated(id))
        {
            return false;
        }
        self.pending.iter().all(|queued| match &queued.mutation {
            RuntimeMutationRequest::RemoveManagedWorkspace { request } => unrelated(&request.id),
            _ => false,
        })
    }

    /// The actor must reject new viewers while a transferred tab is being
    /// removed. The removal runs on a background task after the actor's
    /// attached-view preflight; without this fence another process can attach
    /// between the preflight and the SQLite commit.
    pub(super) fn is_removing_tab(&self, tab_id: &str) -> bool {
        self.active_tab_removal.as_deref() == Some(tab_id)
            || self.pending.iter().any(|queued| {
                matches!(
                    &queued.mutation,
                    RuntimeMutationRequest::RemoveTab {
                        tab_id: queued_id, ..
                    } if queued_id.as_str() == tab_id
                )
            })
    }
}

impl ServerActor {
    pub(super) fn start_runtime_mutation(
        &mut self,
        client_id: u64,
        request_id: i64,
        mutation: RuntimeMutationRequest,
    ) {
        if self.mutation_queue.outstanding() >= MAX_MUTATIONS {
            let error = HostError::state(
                "A runtime mutation is already in progress. Wait for it to finish and retry.",
            );
            self.client_write(client_id, error_response(request_id, &error));
            return;
        }
        self.cancel_shutdown_timer();
        self.mutation_queue.in_flight += 1;
        self.mutation_queue.pending.push_back(QueuedMutation {
            client_id,
            request_id,
            mutation,
        });
        self.start_next_runtime_mutation();
    }

    pub(super) fn complete_runtime_mutation(&mut self) {
        self.mutation_queue.in_flight = self.mutation_queue.in_flight.saturating_sub(1);
        self.mutation_queue.active = false;
        self.mutation_queue.active_tab_removal = None;
        self.mutation_queue.active_managed_workspace_removal = None;
        self.start_next_runtime_mutation();
        self.schedule_shutdown_if_idle();
    }

    pub(super) fn cancel_queued_runtime_mutations(&mut self, client_id: u64) {
        let before = self.mutation_queue.pending.len();
        self.mutation_queue
            .pending
            .retain(|queued| queued.client_id != client_id);
        let removed = before - self.mutation_queue.pending.len();
        self.mutation_queue.in_flight = self.mutation_queue.in_flight.saturating_sub(removed);
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(super) fn park_runtime_mutations(&mut self) {
        self.mutation_queue.parked = true;
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(super) fn unpark_runtime_mutations(&mut self) {
        self.mutation_queue.parked = false;
        self.start_next_runtime_mutation();
    }

    fn start_next_runtime_mutation(&mut self) {
        if self.mutation_queue.active {
            return;
        }
        #[cfg(test)]
        if self.mutation_queue.parked {
            return;
        }
        loop {
            let Some(request) = self.mutation_queue.pending.pop_front() else {
                return;
            };
            if !self.clients.contains_key(&request.client_id) {
                self.mutation_queue.in_flight = self.mutation_queue.in_flight.saturating_sub(1);
                continue;
            }
            self.mutation_queue.active_tab_removal = match &request.mutation {
                RuntimeMutationRequest::RemoveTab { tab_id, .. } => Some(tab_id.clone()),
                _ => None,
            };
            self.mutation_queue.active_managed_workspace_removal = match &request.mutation {
                RuntimeMutationRequest::RemoveManagedWorkspace { request } => {
                    Some(request.id.clone())
                }
                _ => None,
            };
            self.mutation_queue.active = true;
            self.spawn_runtime_mutation(request);
            return;
        }
    }

    fn spawn_runtime_mutation(&self, request: QueuedMutation) {
        let runtime_store = self.runtime_store.clone();
        let inbox = self.inbox.clone();
        // Additive event: a client that does not know it ignores it, and an
        // older host sends none, so no step may be assumed without one.
        let removal = match &request.mutation {
            RuntimeMutationRequest::RemoveManagedWorkspace { request } => Some(request.id.clone()),
            _ => None,
        };
        let client_id = request.client_id;
        let progress = inbox.clone();
        let report = move |step: &'static str| {
            if let Some(workspace_id) = removal.clone() {
                let _ = progress.send(ServerCommand::WorkspaceRemovalProgress {
                    client_id,
                    workspace_id,
                    step,
                });
            }
        };
        tokio::spawn(async move {
            report("checking");
            let prepared = match preflight_runtime_mutation(&runtime_store, &request.mutation).await
            {
                Ok(()) => match &request.mutation {
                    RuntimeMutationRequest::RemoveManagedWorkspace { .. }
                    | RuntimeMutationRequest::RemoveWorkspace { .. }
                    | RuntimeMutationRequest::RemoveProject { .. }
                    | RuntimeMutationRequest::RemoveProjectWorkspaces { .. }
                    | RuntimeMutationRequest::RemoveTab { .. }
                    | RuntimeMutationRequest::RemoveWorkspaceTabs { .. }
                    | RuntimeMutationRequest::SleepWorkspace { .. }
                    | RuntimeMutationRequest::ArchiveWorkspace { .. } => {
                        report("closingSessions");
                        let (completion, receiver) = tokio::sync::oneshot::channel();
                        let _ = inbox.send(ServerCommand::PrepareRuntimeMutation {
                            client_id: request.client_id,
                            request: request.mutation.clone(),
                            completion,
                        });
                        receiver.await.unwrap_or_else(|_| {
                            Err(HostError::state("Runtime stopped before workspace cleanup"))
                        })
                    }
                    _ => Ok(WorkspaceShutdown::default()),
                },
                Err(error) => Err(error),
            };
            let mut stopped_workspace_tab_ids = Vec::new();
            let mut pending_workspace_shutdown = None;
            let prepared = match prepared {
                Ok(mut shutdown) => {
                    stopped_workspace_tab_ids = std::mem::take(&mut shutdown.closed_tab_ids);
                    let result = shutdown.wait().await;
                    if result.is_err() {
                        if let RuntimeMutationRequest::RemoveManagedWorkspace { request } =
                            &request.mutation
                        {
                            pending_workspace_shutdown =
                                Some(Box::new((request.id.clone(), shutdown)));
                        }
                    }
                    result
                }
                Err(error) => Err(error),
            };
            let mut outcome = match prepared {
                Ok(()) => {
                    report("removingFolder");
                    let outcome = run_runtime_mutation(runtime_store, request.mutation).await;
                    if outcome.result.is_ok() {
                        report("updatingList");
                    }
                    outcome
                }
                Err(error) => RuntimeMutationOutcome {
                    result: Err(error),
                    ended_pointer_tab_ids: Vec::new(),
                    closed_session_tab_ids: Vec::new(),
                    committed_tab_ids: Vec::new(),
                    effect_on_error: None,
                    stopped_workspace_tab_ids: Vec::new(),
                    pending_workspace_shutdown: None,
                },
            };
            outcome.stopped_workspace_tab_ids = stopped_workspace_tab_ids;
            outcome.pending_workspace_shutdown = pending_workspace_shutdown;
            let _ = inbox.send(ServerCommand::RuntimeMutationFinished(
                RuntimeMutationFinished {
                    client_id: request.client_id,
                    request_id: request.request_id,
                    outcome,
                },
            ));
        });
    }
}
