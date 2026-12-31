//! Shared settings of the desktop apps, the sidebar order and local setup.
use super::*;

/// `settings sidebar-order-get` prints the answer as it is, up to the limit of
/// every settings response.
fn sidebar_order_cli_shape(answer: Value) -> io::Result<Value> {
    if serde_json::to_vec_pretty(&answer)?.len() as u64 >= MAX_RESPONSE_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Settings response exceeded limit",
        ));
    }
    Ok(answer)
}

impl RuntimeCliBridge {
    /// Read exactly six non-secret Classic/Native shared settings through the
    /// already running Host; this does not read RuntimeStore SQLite directly.
    pub fn desktop_settings_snapshot(&self) -> io::Result<Value> {
        let response =
            self.rpc_json_with_fallback("desktopSettings.get", serde_json::json!({}), || {
                self.desktop_settings_command(&[OsString::from("get")])
            })?;
        validate_desktop_settings_response(Some("get"), &response)?;
        Ok(response)
    }

    pub fn install_skill(&self, skill: &str, runner: &str) -> io::Result<Value> {
        if crate::skill_install::package(skill).is_none()
            || !matches!(runner, "auto" | "npx" | "bunx")
        {
            return Err(io::Error::other("Invalid skill or runner"));
        }
        let value = self.desktop_settings_command(&[
            OsString::from("skill-install"),
            OsString::from("--skill"),
            OsString::from(skill),
            OsString::from("--runner"),
            OsString::from(runner),
        ])?;
        if value["skill"] != skill {
            return Err(io::Error::other(
                "Skill installation result did not match request",
            ));
        }
        Ok(value)
    }

    pub fn remote_hosts(&self, operation: &str, request: Option<&Value>) -> io::Result<Value> {
        if !matches!(
            operation,
            "list" | "save" | "remove" | "plan" | "bootstrap" | "cancel"
        ) {
            return Err(io::Error::other("Invalid Remote Hosts operation"));
        }
        let input = request.map(serde_json::to_vec).transpose()?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("remote-hosts"),
                OsString::from("--operation"),
                OsString::from(operation),
            ],
            input.as_deref(),
        )
    }

    pub fn reload_shell_environment(&self) -> io::Result<Value> {
        self.desktop_settings_command(&[OsString::from("shell-environment-reload")])
    }

    pub fn workspace_directory_snapshot(&self) -> io::Result<Value> {
        self.desktop_settings_command(&[OsString::from("workspace-directory-get")])
    }

    pub fn workspace_directory_set(
        &self,
        expected_revision: i64,
        value: Option<&str>,
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("workspace-directory-set"),
            OsString::from("--expected-revision"),
            OsString::from(expected_revision.to_string()),
            OsString::from("--value"),
            OsString::from(serde_json::to_string(&value)?),
        ])
    }

    /// Publish only the Native-owned local path map; no path is returned by
    /// the Host and nothing is placed in the command line or cloud settings.
    pub fn publish_agent_executables(
        &self,
        paths: &std::collections::BTreeMap<String, String>,
    ) -> io::Result<()> {
        let input = serde_json::to_vec(paths)?;
        let response = self.desktop_settings_command_with_input(
            &[
                OsString::from("publish-agent-executables"),
                OsString::from("--stdin"),
            ],
            Some(&input),
        )?;
        if response["published"] != true || response["count"].as_u64() != Some(paths.len() as u64) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Agent executable publication not confirmed",
            ));
        }
        Ok(())
    }

    /// Older GPUI builds saved the default Agent Profile in Native JSON.
    /// Migrate at most once in the Host; the Host checks the existing catalog
    /// and prefers an already saved Classic selection.
    pub fn desktop_settings_migrate_profile(&self, profile: Option<&str>) -> io::Result<Value> {
        let mut args = vec![OsString::from("migrate-profile")];
        if let Some(profile) = profile {
            args.push(OsString::from("--profile-id"));
            args.push(OsString::from(profile));
        }
        self.desktop_settings_command(&args)
    }

    pub fn desktop_settings_migrate_explorer(
        &self,
        show_hidden: bool,
        show_ignored: bool,
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("migrate-explorer"),
            OsString::from("--show-hidden"),
            OsString::from(show_hidden.to_string()),
            OsString::from("--show-ignored"),
            OsString::from(show_ignored.to_string()),
        ])
    }

    /// Seed a persisted Native-only choice without overwriting Classic's
    /// existing Rust value. Never writes the legacy Native JSON.
    pub fn desktop_settings_migrate_two_row(&self, enabled: bool) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("migrate-two-row"),
            OsString::from("--enabled"),
            OsString::from(enabled.to_string()),
        ])
    }

    pub fn desktop_settings_compare_and_set(
        &self,
        path: &str,
        expected: &Value,
        next: &Value,
    ) -> io::Result<Value> {
        if !alera_core::desktop_settings_contract::cli_writable(path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unknown shared Settings path",
            ));
        }
        if matches!(path, "keyboard.overrides" | "keyboard.terminalPolicy")
            && (!alera_core::desktop_settings_contract::cli_set_value_allowed(path, expected)
                || !alera_core::desktop_settings_contract::cli_set_value_allowed(path, next))
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid or oversized shared keyboard setting",
            ));
        }
        let snapshot = self.rpc_json_with_fallback(
            "desktopSettings.compareAndSet",
            serde_json::json!({
                "path": path,
                "expectedValue": expected,
                "value": next,
            }),
            || {
                self.desktop_settings_command(&[
                    OsString::from("set"),
                    OsString::from("--path"),
                    OsString::from(path),
                    OsString::from("--expected"),
                    OsString::from(expected.to_string()),
                    OsString::from("--value"),
                    OsString::from(next.to_string()),
                ])
            },
        )?;
        validate_desktop_settings_response(Some("set"), &snapshot)?;
        validate_desktop_settings_cas_readback(path, next, &snapshot)?;
        Ok(snapshot)
    }

    /// Read only the Host-owned manual Project/Worktree order. No local shadow.
    /// Read every time the project tree is refreshed, so it uses the connection
    /// that stays open. Changes to the order still go through the CLI.
    pub fn sidebar_order_snapshot(&self) -> io::Result<SidebarOrderPrefs> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let response = polled_reads::host_or_cli(
            self.rpc_client
                .request("sidebarOrder.get", serde_json::json!({})),
            sidebar_order_cli_shape,
            || self.desktop_settings_command(&[OsString::from("sidebar-order-get")]),
        )
        .map_err(polled_reads::ReadFailure::into_io)?;
        SidebarOrderPrefs::from_json(&response)
    }

    pub fn set_sidebar_sort(&self, kind: &str, mode: &str) -> io::Result<SidebarOrderPrefs> {
        if !matches!(kind, "project" | "workspace")
            || !matches!(mode, "name" | "recent" | "activity" | "manual")
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid sidebar sort",
            ));
        }
        let response = self.desktop_settings_command(&[
            OsString::from("sidebar-sort-set"),
            OsString::from("--kind"),
            OsString::from(kind),
            OsString::from("--mode"),
            OsString::from(mode),
        ])?;
        let prefs = SidebarOrderPrefs::from_json(&response)?;
        if (kind == "project" && prefs.project_sort != mode)
            || (kind == "workspace" && prefs.workspace_sort != mode)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Sidebar sort was not confirmed",
            ));
        }
        Ok(prefs)
    }

    pub fn move_sidebar_order(
        &self,
        kind: &str,
        source_id: &str,
        target_id: &str,
        visible_order: &[String],
    ) -> io::Result<SidebarOrderPrefs> {
        if !matches!(kind, "project" | "workspace")
            || source_id.is_empty()
            || source_id == target_id
            || visible_order.len() > 512
            || !visible_order.iter().any(|id| id == source_id)
            || !visible_order.iter().any(|id| id == target_id)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid sidebar drag",
            ));
        }
        let encoded = serde_json::to_string(visible_order)
            .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?;
        let response = self.desktop_settings_command(&[
            OsString::from("sidebar-order-move"),
            OsString::from("--kind"),
            OsString::from(kind),
            OsString::from("--source-id"),
            OsString::from(source_id),
            OsString::from("--target-id"),
            OsString::from(target_id),
            OsString::from("--visible-order"),
            OsString::from(encoded),
        ])?;
        SidebarOrderPrefs::from_json(&response)
    }
}

/// The CLI may exit successfully while returning a stale/malformed Host
/// snapshot. Only acknowledge a Settings edit after the specific field reads
/// back as the requested value; do not confuse the two Client windows.
fn validate_desktop_settings_cas_readback(
    path: &str,
    next: &Value,
    snapshot: &Value,
) -> io::Result<()> {
    let readback = snapshot.get("values").and_then(|values| values.get(path));
    let matches_requested = readback.is_some_and(|readback| {
        if path == "terminal.fontSize" {
            readback
                .as_f64()
                .zip(next.as_f64())
                .is_some_and(|(a, b)| a == b)
        } else {
            readback == next
        }
    });
    if !matches_requested {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Shared settings Host CAS readback did not match requested value",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_rpc_client::{RpcError, RpcErrorKind};

    fn rpc_error(kind: RpcErrorKind) -> RpcError {
        RpcError {
            kind,
            elapsed_ms: 0,
            message: "test".to_owned(),
        }
    }

    /// The bridge tests of the CLI prove that the Host data gives `cli`.
    #[test]
    fn the_sidebar_order_is_the_same_from_the_connection_and_the_cli() {
        let data: Value = serde_json::from_str(include_str!(
            "../../rust/alera-cli/tests/fixtures/polled_host_reads.json"
        ))
        .unwrap();
        let cli = data["sidebarOrder"]["cli"].clone();
        let shown = polled_reads::host_or_cli(Ok(cli.clone()), sidebar_order_cli_shape, || {
            panic!("the CLI must not be started")
        })
        .unwrap();
        assert_eq!(shown, cli);
        let prefs = SidebarOrderPrefs::from_json(&shown).unwrap();
        assert_eq!(prefs.revision, 7);
        assert_eq!(prefs.workspace_activity_ms.len(), 1);
        let huge = serde_json::json!({"projectOrder": ["x".repeat(MAX_RESPONSE_BYTES as usize)]});
        assert!(sidebar_order_cli_shape(huge).is_err());
    }

    #[test]
    fn only_a_bridge_without_the_sidebar_order_starts_the_cli() {
        for kind in [
            RpcErrorKind::UnsupportedBridge,
            RpcErrorKind::InvalidRequest,
        ] {
            let mut started = 0;
            let answer = polled_reads::host_or_cli(Err(rpc_error(kind)), Ok, || {
                started += 1;
                Ok(serde_json::json!({}))
            });
            assert!(answer.is_ok());
            assert_eq!(started, 1, "{kind:?}");
        }
        for kind in [
            RpcErrorKind::NotRunning,
            RpcErrorKind::Timeout,
            RpcErrorKind::Disconnected,
            RpcErrorKind::HeartbeatExhausted,
            RpcErrorKind::HostError,
            RpcErrorKind::InvalidResponse,
            RpcErrorKind::ResponseTooLarge,
            RpcErrorKind::IoError,
        ] {
            let answer = polled_reads::host_or_cli(Err(rpc_error(kind)), Ok, || {
                panic!("the CLI must not be started")
            });
            assert!(answer.is_err(), "{kind:?}");
        }
    }

    #[test]
    fn desktop_settings_workspace_directory_requires_scoped_readback_shape() {
        let fixture = serde_json::json!({"revision": 0, "workspaceDirectory": "C:/example"});
        let unset = serde_json::json!({"revision": 1, "workspaceDirectory": null});
        for verb in ["workspace-directory-get", "workspace-directory-set"] {
            assert!(validate_desktop_settings_response(Some(verb), &fixture).is_ok());
            assert!(validate_desktop_settings_response(Some(verb), &unset).is_ok());
            for malformed in [
                serde_json::json!({"values": {}}),
                serde_json::json!({"revision": -1, "workspaceDirectory": null}),
                serde_json::json!({"revision": 0, "workspaceDirectory": " \n"}),
                serde_json::json!({"revision": 0, "workspaceDirectory": "C:/x\t"}),
                serde_json::json!({"revision": 0, "workspaceDirectory": null, "unexpected": true}),
            ] {
                let error = validate_desktop_settings_response(Some(verb), &malformed).unwrap_err();
                assert_eq!(error.kind(), ErrorKind::InvalidData);
            }
        }
    }

    #[test]
    fn desktop_agent_publication_readback_requires_acknowledged_count() {
        let verb = Some("publish-agent-executables");
        for count in [0, 2] {
            assert!(validate_desktop_settings_response(
                verb,
                &serde_json::json!({"published":true,"count":count})
            )
            .is_ok());
        }
        for invalid in [
            serde_json::json!({"values":{}}),
            serde_json::json!({"published":false,"count":1}),
            serde_json::json!({"published":true}),
            serde_json::json!({"published":true,"count":-1}),
        ] {
            assert!(validate_desktop_settings_response(verb, &invalid).is_err());
        }
    }

    #[test]
    fn s03_shared_settings_cas_rejects_mismatched_or_missing_host_readback() {
        let correct = serde_json::json!({"values":{"editor.tabSize":8}});
        assert!(validate_desktop_settings_cas_readback(
            "editor.tabSize",
            &serde_json::json!(8),
            &correct
        )
        .is_ok());
        let stale = serde_json::json!({"values":{"editor.tabSize":7}});
        assert!(validate_desktop_settings_cas_readback(
            "editor.tabSize",
            &serde_json::json!(8),
            &stale
        )
        .is_err());
        assert!(validate_desktop_settings_cas_readback(
            "editor.tabSize",
            &serde_json::json!(8),
            &serde_json::json!({"values":{}})
        )
        .is_err());
        assert!(validate_desktop_settings_cas_readback(
            "terminal.fontSize",
            &serde_json::json!(13.0),
            &serde_json::json!({"values":{"terminal.fontSize":13}})
        )
        .is_ok());
        assert!(validate_desktop_settings_cas_readback(
            "general.language",
            &serde_json::json!("english"),
            &serde_json::json!({"values":{"general.language":"system"}})
        )
        .is_err());
    }

    #[test]
    fn desktop_settings_bridge_accepts_both_host_pin_reply_shapes() {
        let pin = serde_json::json!({
            "workspaceId": "ws-1",
            "id": "tab-1",
            "updatedAt": "2026-11-10T01:23:45.001Z",
            "pinned": true,
            "terminalSessionId": "host-pty-1"
        });
        let list = serde_json::json!([pin.clone()]);
        assert!(validate_desktop_settings_response(Some("pin-list"), &list).is_ok());
        assert!(validate_desktop_settings_response(Some("pin-set"), &pin).is_ok());
        assert!(validate_desktop_settings_response(Some("pin-list"), &pin).is_err());
        assert!(validate_desktop_settings_response(Some("pin-set"), &list).is_err());
        // The secret-free pin projection must never satisfy the existing
        // Settings snapshot contract, nor the Git favorites contract.
        assert!(validate_desktop_settings_response(Some("get"), &pin).is_err());
        assert!(validate_desktop_settings_response(Some("favorites-get"), &pin).is_err());
        assert!(validate_desktop_settings_response(
            Some("get"),
            &serde_json::json!({"values": {"editor.twoRowTabs": false}})
        )
        .is_ok());
        assert!(validate_desktop_settings_response(
            Some("favorites-get"),
            &serde_json::json!({"scopeKey": "[\"project:1\",null]", "branches": []})
        )
        .is_ok());
        // The strict parsers still reject injected Agent secrets or an
        // incorrect workspace/terminal identity after shape dispatch.
        assert!(crate::host_tab_pins::parse_pin_snapshot(&list, "ws-other").is_err());
        let unsafe_reply = serde_json::json!([{
            "workspaceId": "ws-1",
            "id": "tab-1",
            "updatedAt": "2026-11-10T01:23:45.001Z",
            "pinned": true,
            "terminalSessionId": "host-pty-1",
            "initialCommand": "secret"
        }]);
        assert!(crate::host_tab_pins::parse_pin_snapshot(&unsafe_reply, "ws-1").is_err());
    }
}
