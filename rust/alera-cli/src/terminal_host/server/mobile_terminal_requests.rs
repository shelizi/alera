//! Mobile terminal tab creation and attachment: the gateway-facing requests
//! that mint terminal tabs for phones, attach them to sessions, and claim the
//! viewport driver seat right after.

use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::int_or;
use alera_core::runtime::{Workspace, WorkspaceTabRecord};
use chrono::Utc;
use uuid::Uuid;

use super::requests::{optional_string_key, require_string_key, terminal_session_id_from_tab};
use super::terminal_launch_defaults::default_terminal_launch;
use super::ServerActor;

impl ServerActor {
    pub(super) fn mobile_workspace_tabs_payload(&self, tabs: Vec<WorkspaceTabRecord>) -> Value {
        Value::Array(
            tabs.into_iter()
                .map(|tab| {
                    let runtime_title = self
                        .sessions
                        .values()
                        .find(|session| session.tab_id == tab.id)
                        .and_then(|session| session.runtime_title())
                        .map(str::to_string);
                    let mut value = json!(tab);
                    if let (Some(title), Some(object)) = (runtime_title, value.as_object_mut()) {
                        object.insert("runtimeTitle".to_string(), Value::String(title));
                    }
                    value
                })
                .collect(),
        )
    }

    /// Initialize only an empty durable Workspace. This check runs inside the
    /// Host actor, so repeated initial requests cannot create extra tabs.
    /// Existing stopped Agent/Terminal and non-terminal records count too.
    pub(super) async fn ensure_initial_workspace_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let workspace_id = require_string_key(payload, "workspaceId")?;
        let terminal = self
            .create_mobile_terminal_inner(
                client_id,
                &json!({"workspaceId": workspace_id, "title": "Terminal 1"}),
                true,
                None,
            )
            .await?;
        Ok(match terminal {
            Some(terminal) => {
                json!({"workspaceId": workspace_id, "created": true, "terminal": terminal})
            }
            None => json!({"workspaceId": workspace_id, "created": false}),
        })
    }

    pub(super) async fn create_mobile_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        self.create_mobile_terminal_inner(client_id, payload, false, None)
            .await?
            .ok_or_else(|| HostError::state("Unconditional terminal create returned no tab"))
    }

    /// Distinct local-only route prevents an old Host from silently
    /// ignoring the requested shell and creating a different PTY.
    pub(super) async fn create_desktop_shell_terminal(&mut self, client_id:u64, payload:&Value)->HostResult<Value> {
        if self.is_mobile_client(client_id) || !cfg!(windows) {
            return Err(HostError::state("Desktop Windows shell selection is local-only"));
        }
        let workspace_id=require_string_key(payload,"workspaceId")?;
        let shell=require_string_key(payload,"desktopShell")?;
        let initial_only=payload.get("ifEmpty").and_then(Value::as_bool)
            .ok_or_else(||HostError::format("ifEmpty must be a boolean"))?;
        if shell!="auto" && !alera_core::windows_terminal_shell::valid_pwsh_shape(&shell) {
            return Err(HostError::format("Invalid PowerShell 7 executable"));
        }
        let terminal=self.create_mobile_terminal_inner(client_id,
            &json!({"workspaceId":workspace_id,"title":if initial_only {"Terminal 1"}else{"Terminal"}}),
            initial_only,Some(&shell)).await?;
        if initial_only {
            Ok(match terminal {
                Some(terminal)=>json!({"workspaceId":workspace_id,"created":true,"terminal":terminal}),
                None=>json!({"workspaceId":workspace_id,"created":false}),
            })
        } else {
            terminal.ok_or_else(||HostError::state("Desktop terminal create returned no tab"))
        }
    }

    async fn create_mobile_terminal_inner(
        &mut self,
        client_id: u64,
        payload: &Value,
        initial_only: bool,
        desktop_shell: Option<&str>,
    ) -> HostResult<Option<Value>> {
        let workspace_id = require_string_key(payload, "workspaceId")?;
        let workspace = self
            .runtime_store
            .find_workspace(&workspace_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| HostError::state(format!("Workspace not found: {workspace_id}")))?;
        // Resolve before reserving a tab: invalid explicit override cannot
        // leave a phantom persisted terminal or silently fall back.
        let desktop_launch=if let Some(shell)=desktop_shell {
            let path=workspace.path.clone();
            let configured=(shell!="auto").then(||shell.to_owned());
            let selected=tokio::task::spawn_blocking(move ||
                alera_core::windows_terminal_shell::resolve_windows_terminal_shell(configured.as_deref(),std::path::Path::new(&path)))
                .await.map_err(|error|HostError::state(error.to_string()))?
                .map_err(|error|HostError::state(error.to_string()))?;
            Some(crate::terminal_host::protocol::TerminalHostLaunch {
                label:"shell".into(),shell:selected.executable.to_string_lossy().into_owned(),
                arguments:selected.arguments,
                environment:super::terminal_launch_defaults::terminal_environment().await,
            })
        }else{None};
        let tab_id = Uuid::new_v4().to_string();
        let session_id = Uuid::new_v4().to_string();
        let title =
            optional_string_key(payload, "title").unwrap_or_else(|| "Mobile Terminal".into());
        let now = Utc::now();
        let auto_close_on_success =
            payload.get("autoCloseOnSuccess").and_then(Value::as_bool) == Some(true);
        let mut tab_payload = json!({
            "terminalSessionId": session_id,
            "source": "mobile",
        });
        if let Some(launch)=desktop_launch.as_ref() {
            // Exact executable only; never persist inherited environment or argv.
            tab_payload[alera_core::windows_terminal_shell::DESKTOP_WINDOWS_SHELL_KEY]=json!(&launch.shell);
        }
        if auto_close_on_success {
            tab_payload["autoCloseOnSuccess"] = Value::Bool(true);
        }
        let mut tab = WorkspaceTabRecord {
            id: tab_id.clone(),
            workspace_id: workspace.id.clone(),
            kind: "terminal".to_string(),
            title,
            created_at: now,
            updated_at: now,
            payload: tab_payload,
        };
        super::agent_title_state::initialize(&mut tab, "");
        let tab = if initial_only {
            if !self
                .runtime_store
                .insert_initial_terminal_if_empty(&tab)
                .await
                .map_err(|error| HostError::state(error.to_string()))?
            {
                return Ok(None);
            }
            tab
        } else {
            self.runtime_store
                .upsert_workspace_tab(tab)
                .await
                .map_err(|error| HostError::state(error.to_string()))?
        };
        let mut attachment_payload = mobile_terminal_attachment_payload(
            &workspace,
            &tab.id,
            &session_id,
            payload,
            self.effective_login_shell().await,
        )
        .await;
        if let Some(launch)=desktop_launch {
            attachment_payload["launch"]=launch.to_json();
        }
        match self.create_or_attach(client_id, &attachment_payload).await {
            Ok(mut attachment) => {
                self.broadcast_workspace_tabs_changed(Some(&workspace.id));
                self.claim_mobile_terminal_viewport(
                    client_id,
                    &session_id,
                    payload,
                    &mut attachment,
                );
                Ok(Some(self.terminal_tab_response_for_client(
                    client_id, tab, attachment,
                )))
            }
            Err(error) => {
                let _ = self.runtime_store.remove_workspace_tab(&tab.id).await;
                Err(error)
            }
        }
    }

    /// Claims the driver seat for the phone right after a mobile attach or
    /// create, and refreshes the attachment's driver field so the response
    /// reflects the post-claim state.
    ///
    /// A phone that has not measured its terminal yet omits `cols`/`rows`, and
    /// that MUST leave the PTY alone rather than fall back to 80x24: defaulting
    /// resized the live session twice per tab open, once to a size nobody was
    /// looking at and again to the real one a layout later, so a full-screen
    /// agent redrew itself into the scrollback at a geometry it never had.
    pub(super) fn claim_mobile_terminal_viewport(
        &mut self,
        client_id: u64,
        session_id: &str,
        payload: &Value,
        attachment: &mut Value,
    ) {
        let viewport = match (payload.get("cols"), payload.get("rows")) {
            (Some(_), Some(_)) => Some((
                int_or(payload, "cols", 80) as u16,
                int_or(payload, "rows", 24) as u16,
            )),
            _ => None,
        };
        self.claim_mobile_driver(client_id, session_id, viewport);
        if let (Some(object), Some(session)) =
            (attachment.as_object_mut(), self.sessions.get(session_id))
        {
            object.insert("driver".to_string(), session.driver.payload());
        }
    }

    pub(super) async fn attach_mobile_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let tab_id = require_string_key(payload, "tabId")?;
        let tab = self
            .runtime_store
            .find_workspace_tab(&tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| HostError::state(format!("Workspace tab not found: {tab_id}")))?;
        if tab.kind != "terminal" {
            return Err(HostError::state(format!(
                "Workspace tab is not a terminal: {}",
                tab.id
            )));
        }
        let workspace = self
            .runtime_store
            .find_workspace(&tab.workspace_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| {
                HostError::state(format!("Workspace not found: {}", tab.workspace_id))
            })?;
        let session_id = optional_string_key(payload, "sessionId")
            .or_else(|| terminal_session_id_from_tab(&tab))
            .unwrap_or_else(|| tab.id.clone());
        let mut attachment_payload = mobile_terminal_attachment_payload(
            &workspace,
            &tab.id,
            &session_id,
            payload,
            self.effective_login_shell().await,
        )
        .await;
        // This optional proof changes only the wire representation of the
        // full snapshot. It never grants attachment ownership or resumes a
        // cursor. Restart/create keep their existing full-snapshot contract.
        if let Some(proof) = payload
            .get("snapshotPrefix")
            .filter(|value| value.is_object())
        {
            attachment_payload["snapshotPrefix"] = proof.clone();
        }
        // Explicit opt-in only. Do not page when a requested viewport
        // resize could invalidate the geometry of the initial window.
        if matches!(payload.get("snapshotMode").and_then(Value::as_str), Some("pagedRawV1" | "linePagedV1" | "portablePagedV1"))
            && payload.get("snapshotPrefix").is_none()
            && payload.get("cols").is_none()
            && payload.get("rows").is_none()
        {
            attachment_payload["snapshotMode"] = payload["snapshotMode"].clone();
        }
        let mut attachment = self
            .create_or_attach(client_id, &attachment_payload)
            .await?;
        self.claim_mobile_terminal_viewport(client_id, &session_id, payload, &mut attachment);
        Ok(self.terminal_tab_response_for_client(client_id, tab, attachment))
    }

    pub(super) async fn restart_mobile_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let tab_id = require_string_key(payload, "tabId")?;
        let tab = self
            .runtime_store
            .find_workspace_tab(&tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| HostError::state(format!("Workspace tab not found: {tab_id}")))?;
        if tab.kind != "terminal" {
            return Err(HostError::state(format!(
                "Workspace tab is not a terminal: {}",
                tab.id
            )));
        }
        let workspace = self
            .runtime_store
            .find_workspace(&tab.workspace_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| {
                HostError::state(format!("Workspace not found: {}", tab.workspace_id))
            })?;
        let session_id = optional_string_key(payload, "sessionId")
            .or_else(|| terminal_session_id_from_tab(&tab))
            .unwrap_or_else(|| tab.id.clone());
        let attachment_payload = mobile_terminal_attachment_payload(
            &workspace,
            &tab.id,
            &session_id,
            payload,
            self.effective_login_shell().await,
        )
        .await;
        let mut attachment = self
            .restart_terminal(client_id, &attachment_payload)
            .await?;
        self.claim_mobile_terminal_viewport(client_id, &session_id, payload, &mut attachment);
        Ok(self.terminal_tab_response_for_client(client_id, tab, attachment))
    }

    pub(super) fn terminal_tab_response_for_client(
        &self,
        client_id: u64,
        tab: WorkspaceTabRecord,
        attachment: Value,
    ) -> Value {
        let tab = self
            .workspace_tab_for_client(client_id, tab)
            .expect("terminal tabs are supported by every client");
        json!({
            "tab": tab,
            "attachment": attachment,
        })
    }
}

async fn mobile_terminal_attachment_payload(
    workspace: &Workspace,
    tab_id: &str,
    session_id: &str,
    payload: &Value,
    login_shell: bool,
) -> Value {
    let mut attachment = json!({
        "sessionId": session_id,
        "workspaceId": workspace.id.clone(),
        "tabId": tab_id,
        "workingDirectory": workspace.path.clone(),
        "launch": default_terminal_launch(&workspace.path, login_shell)
            .await
            .launch
            .to_json(),
        "cols": int_or(payload, "cols", 80),
        "rows": int_or(payload, "rows", 24),
    });
    if let Some(view_id) = payload.get("viewLeaseId").and_then(Value::as_str) {
        // Legacy clients omit the field, not a JSON null. Only moved PTYs
        // demand an explicit, unique mobile view identity.
        attachment["viewLeaseId"] = Value::String(view_id.to_owned());
    }
    attachment
}
