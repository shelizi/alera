//! Removal of a project and its settings.
use super::*;

impl RuntimeCliBridge {
    /// Query Classic Host for removal impact, without modifying any project.
    pub fn preview_project_removal(&self, project_id: &str) -> io::Result<ProjectRemovalPreview> {
        validate_catalog_identifier(project_id)?;
        let value = self.rpc_json_with_fallback(
            "project.remove.preview",
            serde_json::json!({ "id": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("remove-preview")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("Remove preview stdout unavailable"))?;
                const LIMIT: u64 = 16 * 1024;
                let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
                    let mut bytes = Vec::new();
                    stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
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
                    .map_err(|_| io::Error::other("Remove preview reader panicked"))??;
                if !status.success() || bytes.len() as u64 > LIMIT {
                    return Err(io::Error::other(
                        "Classic project remove preview unavailable",
                    ));
                }
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            },
        )?;
        if value.get("projectId").and_then(Value::as_str) != Some(project_id) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Removal preview identity mismatch",
            ));
        }
        Ok(ProjectRemovalPreview {
            workspace_count: value
                .get("workspaceCount")
                .and_then(Value::as_u64)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing workspace count"))?,
            tab_count: value
                .get("tabCount")
                .and_then(Value::as_u64)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing tab count"))?,
            active_session_count: value
                .get("activeSessionCount")
                .and_then(Value::as_u64)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing session count"))?,
            has_config_override: value
                .get("hasConfigOverride")
                .and_then(Value::as_bool)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing config flag"))?,
        })
    }

    /// Forget a Classic project record after its impact preview has been
    /// shown and repeated. Host cleanup stops its sessions; repository files
    /// and Git worktrees are retained.
    pub fn remove_project_record(
        &self,
        project_id: &str,
        preview: &ProjectRemovalPreview,
    ) -> io::Result<()> {
        validate_catalog_identifier(project_id)?;
        if &self.preview_project_removal(project_id)? != preview {
            return Err(io::Error::new(
                ErrorKind::WouldBlock,
                "Project impact changed; review removal preview again",
            ));
        }
        self.rpc_or_legacy_when_online(
            "project.remove",
            serde_json::json!({ "id": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("remove")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic Host refused project removal"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Fetch the complete effective ProjectConfig and exact source using the
    /// existing Host resolver. Unlike config-show, this includes repo files.
    pub fn read_project_settings_document(
        &self,
        project_id: &str,
    ) -> io::Result<HostProjectSettingsDocument> {
        validate_catalog_identifier(project_id)?;
        let response = self.rpc_or_legacy_when_online(
            "projectConfig.effective",
            serde_json::json!({ "projectId": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("config-effective")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("Config stdout unavailable"))?;
                const LIMIT: u64 = 64 * 1024;
                let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
                    let mut bytes = Vec::new();
                    stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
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
                    .map_err(|_| io::Error::other("Config reader panicked"))??;
                if !status.success() {
                    return Err(io::Error::other("Classic project settings unavailable"));
                }
                if bytes.len() as u64 > LIMIT {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "Project config too large",
                    ));
                }
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            },
        )?;
        let response = if response.get("kind").is_some() {
            response
        } else {
            serde_json::json!({
                "kind": "projectConfig",
                "projectId": project_id,
                "origin": response.get("origin").cloned().unwrap_or(Value::Null),
                "config": response.get("config").cloned().unwrap_or(Value::Null),
                "error": response.get("error").cloned().unwrap_or(Value::Null),
            })
        };
        parse_host_project_settings_document(&response, project_id)
    }

    /// Explicitly remove only the Host UI override; never modify alera.toml.
    /// No implicit Host start or direct RuntimeStore/SQLite access in Native.
    pub fn clear_project_settings_override(&self, project_id: &str) -> io::Result<()> {
        validate_catalog_identifier(project_id)?;
        self.rpc_or_legacy_when_online(
            "projectConfig.remove",
            serde_json::json!({ "projectId": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("config-clear")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Host refused ProjectConfig override removal or CLI is outdated",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    pub fn write_project_settings(&self, project_id: &str, json: &str) -> io::Result<()> {
        validate_catalog_identifier(project_id)?;
        if json.is_empty() || json.len() > 32 * 1024 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid project config length",
            ));
        }
        let parsed: Value = serde_json::from_str(json)
            .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?;
        if !parsed.is_object() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Project settings must be a JSON object",
            ));
        }
        self.rpc_or_legacy_when_online(
            "projectConfig.upsert",
            serde_json::json!({ "projectId": project_id, "config": parsed }),
            || {
                // The Alera CLI validates against the complete ProjectConfig type.
                // Avoid enabling RuntimeStore/SQLx in the standalone GPUI binary.
                // Use its explicit stdin sentinel rather than passing the entire
                // ProjectConfig in argv: worktree setup commands and prompt text may
                // contain secrets. Older CLI versions refuse this mode safely.
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("config-set")
                    .arg("--id")
                    .arg(project_id)
                    .arg("--config-json")
                    .arg("-")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let mut stdin = child
                    .stdin
                    .take()
                    .ok_or_else(|| io::Error::other("Project config stdin pipe missing"))?;
                if let Err(error) = stdin.write_all(json.as_bytes()) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
                drop(stdin); // Required: signal end of input before CLI validates.
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Classic project config update refused or CLI lacks stdin support",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_project_config_preview_keeps_empty_repo_errors_and_unknown_origins_distinct() {
        let mut reply = serde_json::json!({
            "kind": "projectConfig", "projectId": "fixture", "origin": "repoFile",
            "config": {}, "error": "",
        });
        let parsed = parse_host_project_settings_document(&reply, "fixture").unwrap();
        assert_eq!(parsed.origin, HostProjectConfigOrigin::RepoFile);
        assert!(!parsed.repo_config_error);
        reply["error"] = "malformed input".into();
        let parsed = parse_host_project_settings_document(&reply, "fixture").unwrap();
        assert!(parsed.repo_config_error);
        assert_eq!(parsed.config, serde_json::json!({}));
        reply["origin"] = "future-origin".into();
        assert_eq!(
            parse_host_project_settings_document(&reply, "fixture")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData,
        );
    }

    #[test]
    fn effective_project_config_source_is_strict_and_does_not_expose_repo_parse_errors() {
        let override_doc = serde_json::json!({
            "kind": "projectConfig", "projectId": "p-1",
            "origin": "uiOverride", "error": null,
            "config": {"worktree": {"setup": ["export SECRET=hidden"]}},
        });
        let parsed = parse_host_project_settings_document(&override_doc, "p-1").unwrap();
        assert_eq!(parsed.origin, HostProjectConfigOrigin::UiOverride);
        assert_eq!(parsed.origin.label(), "UI override");
        assert!(!parsed.repo_config_error);
        assert_eq!(
            parsed.config["worktree"]["setup"][0],
            "export SECRET=hidden"
        );
        assert!(parse_host_project_settings_document(&override_doc, "p-2").is_err());
        let repo = serde_json::json!({
            "kind": "projectConfig", "projectId": "p-1",
            "origin": "repoFile", "error": "private parser error with path",
            "config": {},
        });
        let parsed = parse_host_project_settings_document(&repo, "p-1").unwrap();
        assert_eq!(parsed.origin, HostProjectConfigOrigin::RepoFile);
        assert!(parsed.repo_config_error);
        assert!(parse_host_project_settings_document(
            &serde_json::json!({
                "kind": "projectConfig", "projectId": "p-1", "origin": "other",
                "error": null, "config": {},
            }),
            "p-1"
        )
        .is_err());
        assert!(parse_host_project_settings_document(
            &serde_json::json!({
                "kind": "projectConfig", "projectId": "p-1", "origin": "none",
                "error": null, "config": "not-an-object",
            }),
            "p-1"
        )
        .is_err());
        assert!(parse_host_project_settings_document(
            &serde_json::json!({
                "kind": "projectConfig", "projectId": "p-1", "origin": "uiOverride",
                "error": "wrong origin error", "config": {},
            }),
            "p-1"
        )
        .is_err());
    }
}
