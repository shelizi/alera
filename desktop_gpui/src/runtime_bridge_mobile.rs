//! The account, phones, other computers and their approvals.
use super::*;

impl RuntimeCliBridge {
    pub fn account_local_status(&self) -> io::Result<Value> {
        self.desktop_settings_command(&[OsString::from("account-status")])
    }

    pub fn local_mobile_status(&self) -> io::Result<Value> {
        self.local_mobile_status_with_network(true)
    }

    /// Poll mobile settings through the long-lived native RPC process. Network
    /// discovery is omitted here; callers preserve their last LAN address list.
    pub fn local_mobile_status_poll(&self) -> io::Result<Value> {
        self.local_mobile_status_with_network(false)
    }

    fn local_mobile_status_with_network(&self, include_network_status: bool) -> io::Result<Value> {
        let fallback = || self.desktop_settings_command(&[OsString::from("mobile-status")]);
        let data = match self.rpc_client.request(
            "mobile.status.get",
            serde_json::json!({"includeNetworkStatus": include_network_status}),
        ) {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.kind,
                    crate::native_rpc_client::RpcErrorKind::UnsupportedBridge
                        | crate::native_rpc_client::RpcErrorKind::InvalidRequest
                ) =>
            {
                return fallback();
            }
            Err(error) => return Err(error.into_io()),
        };
        let host_status = match self.rpc_client.request("status.get", serde_json::json!({})) {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.kind,
                    crate::native_rpc_client::RpcErrorKind::UnsupportedBridge
                        | crate::native_rpc_client::RpcErrorKind::InvalidRequest
                ) =>
            {
                return fallback();
            }
            Err(error) => return Err(error.into_io()),
        };
        settings_responses::project_mobile_status(&data, &host_status)
    }

    /// The requests of the External Agents page, and the project names it shows.
    pub fn external_call(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !matches!(
            method,
            "external.access"
                | "external.audit"
                | "external.setAccess"
                | "external.confirmGrant"
                | "external.revokeGrant"
                | "external.revokeAgent"
                | "external.updateAgent"
                | "connector.list"
                | "connector.set"
                | "connector.setSecret"
                | "connector.test"
                | "project.list"
        ) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Unsupported external access RPC method",
            ));
        }
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        self.rpc_client
            .request_with_timeout(method, payload, std::time::Duration::from_secs(65))
            .map_err(|error| error.into_io())
    }

    pub fn peer_access_status(&self) -> io::Result<Value> {
        self.peer_access_call("peerAccess.status", serde_json::json!({}))
    }

    pub fn peer_access_audit(&self) -> io::Result<Value> {
        self.peer_access_call("peerAccess.audit", serde_json::json!({}))
    }

    pub fn peer_access_call(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !matches!(
            method,
            "peerAccess.status"
                | "peerAccess.audit"
                | "peerAccess.update"
                | "peerAccess.answer"
                | "peerAccess.setName"
                | "peerAccess.limitSource"
                | "peerAccess.revoke"
                | "peerAccess.forgetSource"
                | "peerHosts.list"
                | "peerHosts.connect"
                | "peerHosts.confirm"
                | "peerHosts.refresh"
                | "peerHosts.forget"
        ) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Unsupported peer access RPC method",
            ));
        }
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        // Connecting and looking cross the relay, which takes longer than a
        // request the Host answers by itself.
        let answer = if method.starts_with("peerHosts.") {
            let within = std::time::Duration::from_secs(75);
            self.rpc_client
                .request_with_timeout(method, payload, within)
        } else {
            self.rpc_client.request(method, payload)
        };
        answer.map_err(|error| error.into_io())
    }

    pub fn local_mobile_gateway_set(&self, expected: &Value, enabled: bool) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("mobile-gateway-set"),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--enabled"),
            OsString::from(enabled.to_string()),
        ])
    }

    pub fn local_mobile_gateway_configure(
        &self,
        expected: &Value,
        mode: &str,
        host: &str,
        port: u16,
        netbird: &str,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("mobile-gateway-configure"),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--mode"),
            OsString::from(mode),
            OsString::from("--port"),
            OsString::from(port.to_string()),
            OsString::from("--netbird"),
            OsString::from(netbird),
        ];
        if !host.trim().is_empty() {
            args.push(OsString::from(format!("--host={host}")));
        }
        self.desktop_settings_command(&args)
    }

    pub fn local_mobile_pairing_create(
        &self,
        expected: &Value,
        name: &str,
        endpoint: &str,
        minutes: u16,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("mobile-pairing-create"),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--minutes"),
            OsString::from(minutes.to_string()),
        ];
        if !name.trim().is_empty() {
            args.push(OsString::from(format!("--name={name}")));
        }
        if !endpoint.trim().is_empty() {
            args.push(OsString::from(format!("--endpoint={endpoint}")));
        }
        self.desktop_settings_command(&args)
    }

    pub fn local_mobile_device_action(
        &self,
        action: &str,
        id: &str,
        name: Option<&str>,
    ) -> io::Result<Value> {
        validate_catalog_identifier(id)?;
        if !matches!(action, "cancel" | "revoke" | "delete" | "rename") {
            return Err(io::Error::other("Invalid mobile action"));
        }
        let mut args = vec![
            OsString::from("mobile-device-action"),
            OsString::from("--action"),
            OsString::from(action),
            OsString::from("--id"),
            OsString::from(id),
        ];
        if let Some(name) = name {
            args.push(OsString::from(format!("--name={name}")));
        }
        self.desktop_settings_command(&args)
    }

    /// Read the exact registered current workspace, without creating a Host.
    pub fn mobile_language_approval_snapshot(
        &self,
        root: &Path,
    ) -> io::Result<alera_core::language_navigation::approval::DesktopApprovalSnapshot> {
        use alera_core::language_navigation::approval::{
            DesktopApprovalSnapshot, WorkspaceRequest,
        };
        let workspaces = self.current_registered_workspaces()?;
        let workspace_id = crate::terminal::select_registered_host_workspace(root, &workspaces)?;
        let request = WorkspaceRequest { workspace_id };
        request.validate()?;
        let value = self.mobile_language_approval_command("snapshot", &request)?;
        let snapshot: DesktopApprovalSnapshot = serde_json::from_value(value)?;
        snapshot.validate(&request.workspace_id)?;
        if Path::new(&snapshot.root) != root {
            return Err(io::Error::other("Host workspace root changed; refresh"));
        }
        Ok(snapshot)
    }

    pub fn review_mobile_language_approval(
        &self,
        request: &alera_core::language_navigation::approval::DesktopApprovalEdit,
    ) -> io::Result<alera_core::language_navigation::approval::DesktopApprovalEdit> {
        request.validate(false)?;
        let review: alera_core::language_navigation::approval::DesktopApprovalEdit =
            serde_json::from_value(self.mobile_language_approval_command("review", request)?)?;
        review.validate_review(request)?;
        Ok(review)
    }

    pub fn apply_mobile_language_approval(
        &self,
        request: &alera_core::language_navigation::approval::DesktopApprovalEdit,
    ) -> io::Result<alera_core::language_navigation::approval::DesktopApprovalSnapshot> {
        request.validate(true)?;
        let receipt: alera_core::language_navigation::approval::DesktopApprovalSnapshot =
            serde_json::from_value(self.mobile_language_approval_command("apply", request)?)?;
        request.validate_receipt(&receipt)?;
        Ok(receipt)
    }

    fn mobile_language_approval_command(
        &self,
        operation: &str,
        request: &impl serde::Serialize,
    ) -> io::Result<Value> {
        let bytes = serde_json::to_vec(request)?;
        if bytes.len() > 16384 {
            return Err(io::Error::other(
                "Local language approval request exceeded limit",
            ));
        }
        self.desktop_settings_command_with_input(
            &[
                OsString::from("mobile-language-approval"),
                OsString::from("--operation"),
                OsString::from(operation),
            ],
            Some(&bytes),
        )
    }
}
