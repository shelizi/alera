//! How workspaces are organized: archive, pins, parents, sections and tags.
use super::*;

impl RuntimeCliBridge {
    /// Archive/restore only the registered metadata; Git branch and files
    /// are kept intact by Classic RuntimeStore.
    pub fn set_workspace_archived(&self, workspace_id: &str, archived: bool) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        self.rpc_or_legacy_when_online(
            "workspace.setArchived",
            serde_json::json!({ "id": workspace_id, "archived": archived }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if archived { "archive" } else { "restore" })
                    .arg("--id")
                    .arg(workspace_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic workspace archive/restore failed"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Move a registered workspace into an existing Classic section, or into
    /// Others when section_id is None. Never create a duplicate local section.
    pub fn set_workspace_section(
        &self,
        workspace_id: &str,
        section_id: Option<&str>,
    ) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        if let Some(id) = section_id {
            validate_catalog_identifier(id)?;
        }
        self.rpc_or_legacy_when_online(
            "workspaceSection.setForWorkspace",
            serde_json::json!({ "workspaceId": workspace_id, "sectionId": section_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("section-set")
                    .arg("--workspace-id")
                    .arg(workspace_id);
                if let Some(id) = section_id {
                    command.arg("--section-id").arg(id);
                } else {
                    command.arg("--clear");
                }
                command
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic workspace section update failed"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    pub fn remove_workspace_section(&self, section_id: &str) -> io::Result<()> {
        validate_catalog_identifier(section_id)?;
        self.rpc_or_legacy_when_online(
            "workspaceSection.remove",
            serde_json::json!({ "id": section_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("section-remove")
                    .arg("--id")
                    .arg(section_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic section removal refused"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    pub fn create_workspace_section(&self, workspace_id: &str, name: &str) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        validate_display_name(name)?;
        if name.eq_ignore_ascii_case("Others") {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Others is a reserved section",
            ));
        }
        self.rpc_or_legacy_when_online(
            "workspaceSection.create",
            serde_json::json!({ "workspaceId": workspace_id, "name": name }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("section-create")
                    .arg("--workspace-id")
                    .arg(workspace_id)
                    .arg("--name")
                    .arg(name)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Classic workspace section creation failed",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Change one registered RuntimeStore workspace only after a user action.
    /// No direct SQLite writes, no Host startup, no Git worktree mutation.
    pub fn set_workspace_pinned(&self, workspace_id: &str, pinned: bool) -> io::Result<()> {
        if workspace_id.is_empty()
            || workspace_id.starts_with('-')
            || workspace_id.len() > 128
            || !workspace_id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid workspace ID",
            ));
        }
        self.rpc_or_legacy_when_online(
            "workspace.setPinned",
            serde_json::json!({ "id": workspace_id, "isPinned": pinned }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if pinned { "pin" } else { "unpin" })
                    .arg("--id")
                    .arg(workspace_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let status = wait_with_timeout(&mut child, PROBE_TIMEOUT)?;
                if !status.success() {
                    return Err(io::Error::other("Alera CLI workspace pin/unpin failed"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Link or unlink existing Classic RuntimeStore workspaces without
    /// moving their Git paths, Git branches, or native PTY ownership.
    pub fn set_workspace_parent(
        &self,
        parent_id: &str,
        child_id: &str,
        link: bool,
    ) -> io::Result<()> {
        validate_catalog_identifier(parent_id)?;
        validate_catalog_identifier(child_id)?;
        if parent_id == child_id {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "A workspace cannot be its own parent",
            ));
        }
        self.rpc_or_legacy_when_online(
            if link {
                "workspaceRelation.link"
            } else {
                "workspaceRelation.unlink"
            },
            serde_json::json!({
                "parentWorkspaceId": parent_id,
                "childWorkspaceId": child_id,
            }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if link { "link" } else { "unlink" })
                    .arg("--parent-workspace-id")
                    .arg(parent_id)
                    .arg("--child-workspace-id")
                    .arg(child_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Classic workspace relation change rejected",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Create a globally shared Classic tag using Host uniqueness checks.
    pub fn create_workspace_tag(&self, name: &str) -> io::Result<String> {
        validate_display_name(name)?;
        if name.len() > 64 {
            return Err(io::Error::new(ErrorKind::InvalidInput, "Tag name too long"));
        }
        let value = self.rpc_json_with_fallback(
            "workspaceTag.create",
            serde_json::json!({ "name": name }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("tag")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("create")
                    .arg("--name")
                    .arg(name)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("Tag creation output unavailable"))?;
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
                    .map_err(|_| io::Error::other("Tag reader panicked"))??;
                if !status.success() || bytes.len() as u64 > LIMIT {
                    return Err(io::Error::other("Classic tag creation refused"));
                }
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            },
        )?;
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Created tag missing ID"))?;
        validate_catalog_identifier(id)?;
        Ok(id.to_string())
    }

    /// Remove a globally shared Classic tag only after native UI double confirmation.
    /// Classic Host clears all workspace assignments in the same registry.
    pub fn remove_global_tag(&self, tag_id: &str) -> io::Result<()> {
        validate_catalog_identifier(tag_id)?;
        self.rpc_or_legacy_when_online(
            "workspaceTag.remove",
            serde_json::json!({ "id": tag_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("tag")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("remove")
                    .arg("--id")
                    .arg(tag_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic Host refused global tag removal"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Assign or remove a Classic RuntimeStore workspace tag.
    pub fn set_workspace_tag(
        &self,
        workspace_id: &str,
        tag_id: &str,
        assign: bool,
    ) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        validate_catalog_identifier(tag_id)?;
        self.rpc_or_legacy_when_online(
            if assign {
                "workspaceTag.assign"
            } else {
                "workspaceTag.unassign"
            },
            serde_json::json!({ "workspaceId": workspace_id, "tagId": tag_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if assign { "tag" } else { "untag" })
                    .arg("--workspace-id")
                    .arg(workspace_id)
                    .arg("--tag-id")
                    .arg(tag_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic workspace tag change rejected"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }
}
