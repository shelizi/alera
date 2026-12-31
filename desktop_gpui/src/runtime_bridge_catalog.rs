//! Projects, workspaces, tags and sections as lists, and their names.
use super::*;

impl RuntimeCliBridge {
    /// Query Classic's persistent RuntimeStore using the existing CLI.
    /// Read-only; does not create an RPC session or start any Host.
    pub fn list_runtime_catalog(&self) -> io::Result<crate::runtime_catalog::RuntimeCatalog> {
        self.list_runtime_catalog_with_snapshot(
            &mut crate::worktree_manager::WorktreeReadSnapshot::default(),
        )
    }

    pub fn list_runtime_catalog_with_snapshot(
        &self,
        snapshot: &mut crate::worktree_manager::WorktreeReadSnapshot,
    ) -> io::Result<crate::runtime_catalog::RuntimeCatalog> {
        let projects = self.catalog_list_json("project")?;
        let workspaces = self.catalog_list_json("workspace")?;
        let tags = self.catalog_list_json("tag")?;
        let sections = self.catalog_list_json("workspace-section")?;
        let mut catalog = crate::runtime_catalog::parse_runtime_catalog_with_snapshot(
            &projects,
            &workspaces,
            snapshot,
        )?;
        crate::runtime_catalog::attach_runtime_tags(&mut catalog, &tags)?;
        crate::runtime_catalog::attach_runtime_sections(&mut catalog, &sections)?;
        Ok(catalog)
    }

    pub(super) fn catalog_list_json(&self, noun: &str) -> io::Result<Value> {
        let (method, kind) = match noun {
            "project" => ("project.list", "projects"),
            "workspace" => ("workspace.listAll", "workspaces"),
            "tag" => ("workspaceTag.list", "tags"),
            "workspace-section" => ("workspaceSection.list", "workspaceSections"),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Only read-only project/workspace listings are allowed",
                ));
            }
        };
        if self.has_control_file() {
            let value = self.rpc_json_with_fallback(method, serde_json::json!({}), || {
                self.catalog_list_cli(noun)
            })?;
            return Ok(wrap_catalog_list_response(kind, value));
        }
        self.catalog_list_cli(noun)
    }

    fn catalog_list_cli(&self, noun: &str) -> io::Result<Value> {
        if !matches!(noun, "project" | "workspace" | "tag" | "workspace-section") {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Only read-only project/workspace listings are allowed",
            ));
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg(if noun == "workspace-section" {
                "workspace"
            } else {
                noun
            })
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg(if noun == "workspace-section" {
                "section-list"
            } else {
                "list"
            });
        if noun == "workspace" {
            command.arg("--all");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("CLI catalog stdout pipe unavailable"))?;
        const LIMIT: u64 = 512 * 1024;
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
            .map_err(|_| io::Error::other("Catalog reader panicked"))??;
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "CLI catalog output too large",
            ));
        }
        if !status.success() {
            return Err(io::Error::other("Alera CLI catalog query failed"));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Rename an existing RuntimeStore record. Neither Git path nor branch is changed.
    pub fn rename_catalog_record(&self, noun: &str, record_id: &str, name: &str) -> io::Result<()> {
        if !matches!(noun, "project" | "workspace") {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid catalog record kind",
            ));
        }
        validate_catalog_identifier(record_id)?;
        validate_display_name(name)?;
        let (method, payload) = if noun == "project" {
            (
                "project.rename",
                serde_json::json!({ "id": record_id, "name": name }),
            )
        } else {
            (
                "workspace.rename",
                serde_json::json!({ "workspaceId": record_id, "name": name }),
            )
        };
        self.rpc_or_legacy_when_online(method, payload, || {
            let mut command = windowless_command(&self.executable);
            command
                .arg(noun)
                .arg("--json")
                .arg("--runtime-dir")
                .arg(&self.runtime_dir)
                .arg("rename")
                .arg("--id")
                .arg(record_id)
                .arg("--name")
                .arg(name)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut child = command.spawn()?;
            let status = wait_with_timeout(&mut child, PROBE_TIMEOUT)?;
            if !status.success() {
                return Err(io::Error::other(format!(
                    "Classic {noun} rename was rejected"
                )));
            }
            Ok(Value::Null)
        })?;
        Ok(())
    }
}

fn wrap_catalog_list_response(kind: &str, value: Value) -> Value {
    if value.is_array() {
        serde_json::json!({
            "kind": kind,
            "items": value,
            "filters": {},
        })
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_list_rpc_arrays_are_wrapped_for_runtime_catalog_parser() {
        let projects = wrap_catalog_list_response("projects", serde_json::json!([]));
        let workspaces = wrap_catalog_list_response("workspaces", serde_json::json!([]));
        let tags = wrap_catalog_list_response("tags", serde_json::json!([]));
        let sections = wrap_catalog_list_response("workspaceSections", serde_json::json!([]));
        let mut catalog =
            crate::runtime_catalog::parse_runtime_catalog(&projects, &workspaces).unwrap();
        crate::runtime_catalog::attach_runtime_tags(&mut catalog, &tags).unwrap();
        crate::runtime_catalog::attach_runtime_sections(&mut catalog, &sections).unwrap();
        assert!(catalog.projects.is_empty());
        assert!(catalog.workspaces.is_empty());
        // Already-wrapped CLI fallback responses pass through untouched.
        let cli_shape = serde_json::json!({"kind": "projects", "items": [], "filters": {}});
        assert_eq!(
            wrap_catalog_list_response("projects", cli_shape.clone()),
            cli_shape
        );
    }
}
