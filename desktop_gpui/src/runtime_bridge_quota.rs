//! Host quota and usage reads.
use super::*;

impl RuntimeCliBridge {
    /// Read Classic's Host quota snapshot. Native never starts a Host, reads
    /// credentials, or invokes an agent CLI directly.
    pub fn agent_quota_snapshot(
        &self,
        force_refresh: bool,
        provider: Option<&str>,
        account_id: Option<&str>,
    ) -> io::Result<Value> {
        if provider.is_none() && account_id.is_some() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Quota account requires provider",
            ));
        }
        if provider
            .is_some_and(|value| value.len() > 32 || !value.bytes().all(|b| b.is_ascii_lowercase()))
            || account_id.is_some_and(|value| value.is_empty() || value.len() > 256)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid quota filter",
            ));
        }
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let result = polled_reads::host_or_cli(
            self.rpc_client.request_with_timeout(
                "agentQuota.snapshot",
                serde_json::json!({
                    "forceRefresh": force_refresh,
                    "provider": provider,
                    "accountId": account_id,
                }),
                QUOTA_TIMEOUT,
            ),
            polled_reads::quota_cli_shape,
            || self.agent_quota_snapshot_cli(force_refresh, provider, account_id),
        )
        .map_err(polled_reads::ReadFailure::into_io)?;
        if !result.get("snapshots").is_some_and(Value::is_array) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Invalid quota snapshot payload",
            ));
        }
        Ok(result)
    }

    /// Uses one Codex reset credit. The Host reads the account and the offer
    /// again and refuses one that changed.
    pub fn consume_codex_reset_credit(
        &self,
        offer_revision: &str,
        client_mutation_id: &str,
    ) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        self.rpc_client
            .request_with_timeout(
                "agentQuota.consumeCodexResetCredit",
                serde_json::json!({
                    "offerRevision": offer_revision,
                    "clientMutationId": client_mutation_id,
                }),
                Duration::from_secs(45),
            )
            .map_err(|error| io::Error::other(error.message))
    }

    /// What was left of one limit over its present week. Only a Host that
    /// sends a forecast is asked.
    pub fn agent_quota_history(
        &self,
        provider: &str,
        account_id: &str,
        period_label: &str,
    ) -> io::Result<crate::agent_quota_forecast::QuotaHistory> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let data = self
            .rpc_client
            .request_with_timeout(
                "agentQuota.history",
                serde_json::json!({
                    "provider": provider,
                    "accountId": account_id,
                    "periodLabel": period_label,
                }),
                QUOTA_TIMEOUT,
            )
            .map_err(|error| io::Error::other(error.message))?;
        serde_json::from_value(data).map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
    }

    /// Puts the built-in estimate settings of the local Host back.
    pub fn agent_quota_restore_forecast(
        &self,
        provider: &str,
        period_label: &str,
    ) -> io::Result<()> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        self.rpc_client
            .request_with_timeout(
                "agentQuota.restoreForecast",
                serde_json::json!({"provider": provider, "periodLabel": period_label}),
                QUOTA_TIMEOUT,
            )
            .map(|_| ())
            .map_err(|error| io::Error::other(error.message))
    }

    fn agent_quota_snapshot_cli(
        &self,
        force_refresh: bool,
        provider: Option<&str>,
        account_id: Option<&str>,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("quota"),
            OsString::from("--no-start"),
            OsString::from("--json"),
            OsString::from("--runtime-dir"),
            self.runtime_dir.as_os_str().to_os_string(),
            OsString::from("snapshot"),
        ];
        if force_refresh {
            args.push(OsString::from("--force-refresh"));
        }
        if let Some(provider) = provider {
            args.extend([OsString::from("--provider"), OsString::from(provider)]);
        }
        if let Some(account_id) = account_id {
            args.extend([OsString::from("--account-id"), OsString::from(account_id)]);
        }
        let mut child = windowless_command(&self.executable)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Quota CLI stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_QUOTA_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, QUOTA_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Quota CLI reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(
                "Quota unavailable: existing Runtime Host/CLI is offline or incompatible",
            ));
        }
        if bytes.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Quota response exceeds 512 KiB",
            ));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
    }

    /// Retrieve the existing Host's read-only daily usage projection. The
    /// CLI resolves configured accounts inside the Host and strips raw
    /// transcript/model/account details before Native receives the summary.
    pub fn agent_usage_summary(&self, days: u8) -> io::Result<Value> {
        if !matches!(days, 7 | 30 | 90) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Usage period must be 7, 30 or 90 days",
            ));
        }
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let mut child = windowless_command(&self.executable)
            .arg("quota")
            .arg("--no-start")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("usage")
            .arg("--days")
            .arg(days.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Usage CLI stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_QUOTA_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, Duration::from_secs(105)) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Usage CLI reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(
                "Usage unavailable: existing Runtime Host/CLI is offline or incompatible",
            ));
        }
        if bytes.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Usage response exceeds 512 KiB",
            ));
        }
        let result: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        crate::agent_quota::parse_agent_usage_summary(&result)
            .map_err(|reason| io::Error::new(ErrorKind::InvalidData, reason))?;
        Ok(result)
    }

    /// Return only the Host-configured enabled provider order. No environment
    /// keys, credentials, profile command lines or other Host fields.
    pub fn agent_quota_enabled_order(&self) -> io::Result<Vec<String>> {
        let response = self.rpc_json_with_fallback(
            "runtimeSettings.quotaConfigGet",
            serde_json::json!({}),
            || self.agent_quota_enabled_order_cli(),
        )?;
        parse_quota_enabled_order(&response)
    }

    fn agent_quota_enabled_order_cli(&self) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is offline",
            ));
        }
        let mut child = windowless_command(&self.executable)
            .arg("quota")
            .arg("--no-start")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("config")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Quota config stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_QUOTA_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, QUOTA_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Quota config reader panicked"))??;
        if !status.success() || bytes.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
            return Err(io::Error::other(
                "Quota config unavailable: existing Host or CLI is incompatible",
            ));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
    }

    pub fn quota_settings(&self, edit: Option<&Value>) -> io::Result<Value> {
        let mut args = vec![OsString::from("quota-settings")];
        let bytes = edit.map(serde_json::to_vec).transpose()?;
        if edit.is_some() {
            args.push(OsString::from("--edit"));
        }
        self.desktop_settings_command_with_input(&args, bytes.as_deref())
    }
}

fn parse_quota_enabled_order(response: &Value) -> io::Result<Vec<String>> {
    let order = response["enabledProviders"]
        .as_array()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing quota display order"))?;
    if order.len() > 11 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Too many quota providers",
        ));
    }
    let allowed = [
        "claude", "codex", "kimi", "grok", "cursor", "agy", "minimax", "zai", "devin", "opencode",
        "vibe",
    ];
    let mut safe = Vec::<String>::new();
    for value in order {
        let id = value
            .as_str()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid quota ID"))?;
        if !allowed.contains(&id) || safe.iter().any(|existing| existing == id) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Unsupported quota ID",
            ));
        }
        safe.push(id.to_owned());
    }
    Ok(safe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u05_usage_bridge_rejects_unsupported_period_without_starting_host() {
        let runtime = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(runtime.path().join("missing"), runtime.path());
        assert_eq!(
            bridge.agent_usage_summary(1).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        for days in [7, 30, 90] {
            assert_eq!(
                bridge.agent_usage_summary(days).unwrap_err().kind(),
                ErrorKind::NotConnected
            );
        }
        assert!(!runtime.path().join("runtime-host.json").exists());
    }
}
