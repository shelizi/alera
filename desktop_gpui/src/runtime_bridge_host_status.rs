//! State of the Host: status, privacy, diagnostics, quitting and archiving.
use super::*;

impl RuntimeCliBridge {
    pub fn has_runtime_control_file(&self) -> bool {
        ["host.json", "runtime-host.json"]
            .iter()
            .any(|name| self.runtime_dir.join(name).is_file())
    }

    pub fn prepare_runtime_quit(&self, force_instance: Option<&str>) -> io::Result<Value> {
        if !self.has_runtime_control_file() {
            return Ok(serde_json::json!({"status":"notRunning"}));
        }
        let mut args = vec![OsString::from("runtime-quit")];
        if let Some(instance) = force_instance {
            if uuid::Uuid::parse_str(instance).is_err() {
                return Err(io::Error::other("Invalid Runtime identity"));
            }
            args.extend([OsString::from("--force-instance"), OsString::from(instance)]);
        }
        self.desktop_settings_command(&args)
    }

    pub fn archive_idle_workspaces(
        &self,
        expected_days: u64,
        ids: &[String],
    ) -> io::Result<Vec<String>> {
        if !(1..=36_500).contains(&expected_days) || ids.len() > 32 {
            return Err(io::Error::other("Invalid archive candidates"));
        }
        for id in ids {
            validate_catalog_identifier(id)?;
        }
        let response = self.desktop_settings_command(&[
            OsString::from("auto-archive-idle"),
            OsString::from("--expected-days"),
            OsString::from(expected_days.to_string()),
            OsString::from("--workspace-ids"),
            OsString::from(serde_json::to_string(ids)?),
        ])?;
        let archived: Vec<String> =
            serde_json::from_value(response["archivedWorkspaceIds"].clone())?;
        if archived.len() > ids.len() || archived.iter().any(|id| !ids.contains(id)) {
            return Err(io::Error::other("Unexpected archive readback"));
        }
        Ok(archived)
    }

    /// Never start a host on behalf of the GPUI preview, and never read its
    /// control file's token. The CLI itself performs authenticated requests.
    pub fn probe(&self) -> io::Result<RuntimeStatus> {
        let bytes = self.runtime_status_bytes()?;
        parse_status(&bytes)
    }

    /// Read only policy bits from the authenticated, no-start Host probe.
    /// A legacy configurationCloudSyncEnabled bit does not prove that
    /// an explicitly configured self-hosted Cloud is in use.
    pub fn privacy_policy_snapshot(&self) -> io::Result<(Option<bool>, Option<bool>)> {
        parse_privacy_policy(&self.runtime_status_bytes()?)
    }

    /// Export only version facts, never the complete Host status document.
    pub fn diagnostics_metadata(&self) -> Value {
        let payload: Value = self
            .runtime_status_bytes()
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let host = &payload["host"];
        serde_json::json!({
            "version": host["runtimeHostVersion"].as_str(),
            "commit": host["runtimeHostCommit"].as_str(),
            "protocolVersion": host["protocolVersion"].as_u64(),
            "capabilities": host["runtimeCapabilities"].as_array().map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>()).unwrap_or_default(),
        })
    }

    pub fn diagnostics_log_directory(&self) -> PathBuf {
        self.runtime_dir.join("logs")
    }

    pub(crate) fn runtime_status_bytes(&self) -> io::Result<Vec<u8>> {
        if !self.has_control_file() {
            return Ok(br#"{"running":false}"#.to_vec());
        }
        match self.rpc_client.request("status.get", serde_json::json!({})) {
            Ok(host) => serde_json::to_vec(&serde_json::json!({
                "running": true,
                "host": host,
            }))
            .map_err(io::Error::other),
            Err(error) if error.kind == crate::native_rpc_client::RpcErrorKind::NotRunning => {
                Ok(br#"{"running":false}"#.to_vec())
            }
            Err(error)
                if error.kind == crate::native_rpc_client::RpcErrorKind::UnsupportedBridge =>
            {
                self.runtime_status_bytes_cli()
            }
            Err(error) => Err(error.into_io()),
        }
    }

    fn runtime_status_bytes_cli(&self) -> io::Result<Vec<u8>> {
        if !self.has_control_file() {
            return Ok(br#"{"running":false}"#.to_vec());
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg("runtime")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("status")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("CLI stdout pipe unavailable"))?;

        // Drain while the process runs: even unexpectedly large CLI output
        // cannot fill a pipe and hang the UI or the subprocess indefinitely.
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("CLI response reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(format!("Alera CLI returned {status}")));
        }
        if bytes.len() as u64 > MAX_RESPONSE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "CLI output exceeded 128 KiB",
            ));
        }
        Ok(bytes)
    }
}

fn parse_privacy_policy(bytes: &[u8]) -> io::Result<(Option<bool>, Option<bool>)> {
    let payload: Value = serde_json::from_slice(bytes).map_err(io::Error::other)?;
    if payload["running"] != true || !payload["host"].is_object() {
        return Err(io::Error::other("Runtime Host unavailable"));
    }
    Ok((
        payload["host"]["selfHostedCloudConfigured"].as_bool(),
        payload["host"]["crashReportingEnabled"].as_bool(),
    ))
}

fn parse_status(bytes: &[u8]) -> io::Result<RuntimeStatus> {
    let payload: Value = serde_json::from_slice(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    match payload.get("running").and_then(Value::as_bool) {
        Some(true) => Ok(RuntimeStatus::Running {
            active_sessions: payload
                .get("host")
                .and_then(|host| host.get("activeSessions"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }),
        Some(false) => Ok(RuntimeStatus::Stopped),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "CLI status response is missing running boolean",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interprets_existing_cli_runtime_status_contract() {
        assert_eq!(
            parse_status(br#"{"status":"ok","running":true,"host":{"activeSessions":4}}"#).unwrap(),
            RuntimeStatus::Running { active_sessions: 4 }
        );
        assert_eq!(
            parse_status(br#"{"status":"ok","running":false,"host":null}"#).unwrap(),
            RuntimeStatus::Stopped
        );
        assert!(RuntimeStatus::Running { active_sessions: 2 }
            .label()
            .contains("2 active"));
    }

    #[test]
    fn privacy_policy_requires_explicit_self_hosted_status() {
        for configured in [true, false] {
            let reply = serde_json::json!({
                "running": true,
                "host": {"selfHostedCloudConfigured": configured,
                    "configurationCloudSyncEnabled": !configured,
                    "crashReportingEnabled": false}
            });
            assert_eq!(
                parse_privacy_policy(&serde_json::to_vec(&reply).unwrap()).unwrap(),
                (Some(configured), Some(false))
            );
        }
        assert_eq!(
            parse_privacy_policy(br#"{"running":true,"host":{"configurationCloudSyncEnabled":true,"crashReportingEnabled":true}}"#).unwrap(),
            (None, Some(true))
        );
    }

    #[test]
    fn privacy_policy_keeps_missing_or_non_boolean_fields_unknown() {
        assert_eq!(
            parse_privacy_policy(br#"{"running":true,"host":{}}"#).unwrap(),
            (None, None)
        );
        assert_eq!(
            parse_privacy_policy(br#"{"running":true,"host":{"selfHostedCloudConfigured":"true","crashReportingEnabled":1}}"#).unwrap(),
            (None, None)
        );
    }

    #[test]
    fn privacy_policy_rejects_offline_or_invalid_host_responses() {
        for reply in [
            br#"{"running":false,"host":{"selfHostedCloudConfigured":true}}"#.as_slice(),
            br#"{"running":true,"host":null}"#.as_slice(),
            br#"{"host":{}}"#.as_slice(),
            b"not-json".as_slice(),
        ] {
            assert!(parse_privacy_policy(reply).is_err());
        }
    }

    #[test]
    fn rejects_malformed_or_unrecognized_host_payloads() {
        for content in ["{}", r#"{"running":"true"}"#, "not json"] {
            assert_eq!(
                parse_status(content.as_bytes()).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}
