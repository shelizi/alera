//! Scope-limited management MCP authorization and inventory. Do not delegate
//! to the generic Runtime Host dispatcher or impersonate a Terminal.
use super::{client_delivery::LocalClientRole, ClientKind, ServerActor};
use crate::management_mcp::{ExtraRequest, InventoryKind, InventoryQuery};
use crate::terminal_host::host_error::{HostError, HostResult};
use serde_json::{json, Value};

fn denied() -> HostError {
    HostError::unauthorized("A live management MCP capability is required.")
}

impl ServerActor {
    /// Management has its own live Host-minted origin, not a synthetic PTY.
    pub(super) async fn verified_management_mcp_origin(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<(String, String)> {
        self.require_auth(client_id)?;
        if !self.clients.get(&client_id).is_some_and(|c|
            c.kind == ClientKind::Local && c.local_role == LocalClientRole::Cli)
            || payload.get("sessionId").is_some()
        {
            return Err(denied());
        }
        let generation = payload["generation"].as_str().ok_or_else(denied)?;
        let capability = payload["capability"].as_str().ok_or_else(denied)?;
        if !self.management_agent.authorize_mcp(generation, capability, false) {
            return Err(denied());
        }
        let workspace = match payload.get("workspaceId") {
            None => String::new(),
            Some(value) => {
                let id = value.as_str().filter(|s| !s.is_empty() && s.len() <= 128)
                    .ok_or_else(denied)?;
                let active = self.runtime_store.find_workspace(id).await
                    .map_err(|_| denied())?
                    .is_some_and(|w| w.status == alera_core::runtime::WorkspaceStatus::Active
                        && w.archived_at.is_none());
                if !active { return Err(denied()); }
                id.to_owned()
            }
        };
        if !self.management_agent.authorize_mcp(generation, capability, true) {
            return Err(denied());
        }
        Ok((generation.to_owned(), workspace))
    }

    pub(super) async fn handle_management_mcp_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        if request_type == "managementMcp.scope" {
            let (generation, workspace) = self.verified_management_mcp_origin(client_id, payload).await?;
            return Ok(json!({"authorized":true,"generation":generation,"workspaceId":workspace}));
        }
        self.require_auth(client_id)?;
        if !self
            .clients
            .get(&client_id)
            .is_some_and(|c| c.kind == ClientKind::Local && c.local_role == LocalClientRole::Cli)
        {
            return Err(denied());
        }
        let generation = payload["generation"].as_str().ok_or_else(denied)?;
        let token = payload["capability"].as_str().ok_or_else(denied)?;
        if !self
            .management_agent
            .authorize_mcp(generation, token, false)
        {
            return Err(denied());
        }
        if request_type == "managementMcp.catalog" {
            if !self.management_agent.authorize_mcp(generation, token, true) {
                return Err(denied());
            }
            let caller = self.tool_caller(generation).await?;
            return Ok(crate::management_tool_access::catalog_for(caller));
        }
        if request_type != "managementMcp.call" {
            return Err(HostError::format("Unknown management MCP request."));
        }
        let name = payload["tool"]
            .as_str()
            .ok_or_else(|| HostError::format("Unknown management MCP tool."))?;
        self.check_tool_use(generation, name, &payload["arguments"])
            .await?;
        let Some(kind) = InventoryKind::from_name(name) else {
            let extra =
                ExtraRequest::parse(name, &payload["arguments"]).map_err(HostError::format)?;
            return self
                .handle_management_extra_request(client_id, generation, token, extra)
                .await;
        };
        let query =
            InventoryQuery::parse(kind, &payload["arguments"]).map_err(HostError::format)?;
        if let Some(host) = &query.host_id {
            let catalog = self.lead_host_projects(generation, host).await?;
            if !self.management_agent.authorize_mcp(generation, token, true) {
                return Err(denied());
            }
            return Ok(catalog);
        }
        let items=match kind{
            InventoryKind::Projects=>self.runtime_store.list_projects().await
                .map_err(|_|HostError::state("Project inventory unavailable."))?
                .into_iter().filter_map(|v|serde_json::to_value(v).ok()).collect(),
            InventoryKind::Workspaces=>self.runtime_store.list_all_workspaces().await
                .map_err(|_|HostError::state("Workspace inventory unavailable."))?
                .into_iter().filter_map(|v|serde_json::to_value(v).ok()).collect(),
            InventoryKind::Tabs=>{
                let workspace=query.workspace_id.as_deref().ok_or_else(||HostError::format("An exact workspace ID is required."))?;
                let active=self.runtime_store.list_all_workspaces().await.map_err(|_|HostError::state("Workspace inventory unavailable."))?
                    .into_iter().filter_map(|w|serde_json::to_value(w).ok())
                    .any(|w|w["id"].as_str()==Some(workspace)&&w["status"]=="active"&&w["archivedAt"].is_null());
                if !active{return Err(HostError::state("Active workspace not found."));}
                self.runtime_store.list_workspace_tabs(workspace).await.map_err(|_|HostError::state("Tab inventory unavailable."))?
                    .into_iter().filter_map(|v|serde_json::to_value(v).ok()).collect()
            }
            InventoryKind::AgentProfiles=>{
                let external=self.external_profiles(generation).await?;
                super::dispatch_profiles::dispatch_profiles_now(&self.runtime_store).await?
                .into_iter().map(|p|{
                    let (model,efforts)=super::worker_choices::launch_choices(&p);
                    json!({"id":p.id,"name":p.name,"agentType":p.agent_type,"launchMode":p.launch_mode,"revision":p.revision,
                        "saved":super::dispatch_profiles::is_saved(&p),"choosesModel":model,"efforts":efforts})
                }).chain(external).collect()
            }
            InventoryKind::Terminals=>{
                self.sessions.iter().map(|(handle,session)|{
                    let presence=self.agent_presence.get(handle);
                    json!({"handle":handle,"workspaceId":session.workspace_id,"tabId":session.tab_id,
                        "running":session.running(),"agentType":presence.map(|p|p.agent_type.as_str()).or(session.verified_history_provider.as_deref()),
                        "agentState":presence.map(|p|p.state.as_str())})
                }).collect()
            }
        };
        // The ACP task can exit while SQLite is awaited. Never deliver an
        // inventory result under a revoked capability.
        if !self.management_agent.authorize_mcp(generation, token, true) {
            return Err(denied());
        }
        let mut page = query.page(kind, items);
        if kind == InventoryKind::Projects {
            self.add_lead_hosts(generation, &mut page).await?;
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal_host::{
        client::ClientHandle,
        server::actor_test_harness::{local_client, mobile_client, test_actor},
    };
    use serde_json::json;
    use std::collections::HashMap;

    #[tokio::test]
    async fn valid_management_capability_can_only_query_its_catalog_and_inventory() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(cli))]),
            HashMap::new(),
        )
        .await;
        let (generation, token) = actor.management_agent.test_capability();
        let proof = json!({"generation":generation,"capability":token});
        let catalog = actor
            .handle_management_mcp_request(1, "managementMcp.catalog", &proof)
            .await
            .unwrap();
        // This program has no saved conversation, so it is like a plain one.
        let plain = crate::management_tool_access::Caller::Plain;
        assert_eq!(catalog, crate::management_tool_access::catalog_for(plain));
        let mut call = proof.clone();
        call["tool"] = json!("alera.list_projects");
        call["arguments"] = json!({});
        let page = actor
            .handle_management_mcp_request(1, "managementMcp.call", &call)
            .await
            .unwrap();
        assert_eq!(page["kind"], "projects");
        call["tool"] = json!("alera.execute_command");
        assert!(actor
            .handle_management_mcp_request(1, "managementMcp.call", &call)
            .await
            .is_err());
        actor
            .management_agent
            .stop(proof["generation"].as_str().unwrap())
            .unwrap();
        assert!(actor
            .handle_management_mcp_request(1, "managementMcp.catalog", &proof)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn arbitrary_local_cli_and_mobile_cannot_invoke_management_tools() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, _) = ClientHandle::test_channels();
        let (mobile, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(cli)), (2, mobile_client(mobile, "phone"))]),
            HashMap::new(),
        )
        .await;
        let forged = json!({"generation":"fake","capability":"x".repeat(64),"tool":"alera.list_projects","arguments":{}});
        for client in [1, 2, 3] {
            assert!(actor
                .handle_management_mcp_request(client, "managementMcp.catalog", &forged)
                .await
                .is_err());
            assert!(actor
                .handle_management_mcp_request(client, "managementMcp.call", &forged)
                .await
                .is_err());
        }
    }
}
