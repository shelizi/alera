//! Tabs the Host keeps: pins, titles, scratch documents and workspace tabs.
use super::*;

impl RuntimeCliBridge {
    /// Read secret-free pin/revision metadata through the authenticated Host.
    pub fn host_tab_pin_list(&self, workspace_id: &str) -> io::Result<Vec<HostTabPinSnapshot>> {
        if workspace_id.is_empty() || workspace_id.len() > 256 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid Host workspace",
            ));
        }
        let args = [
            OsString::from("pin-list"),
            OsString::from("--workspace-id"),
            OsString::from(workspace_id),
        ];
        // Keep both previous read-only wire contracts intact. Never
        // downgrade a mutation to an unguarded operation or retry on timeout/offline.
        let fetch_pin_list =
            |include_titles: bool, include_generation: bool| -> io::Result<Value> {
                let mut cli_args = args.to_vec();
                if include_titles {
                    cli_args.push(OsString::from("--include-titles"));
                }
                if include_generation {
                    cli_args.push(OsString::from("--include-title-generation"));
                }
                let value = self.rpc_json_with_fallback(
                    "tab.pin.list",
                    serde_json::json!({
                        "workspaceId": workspace_id,
                        "includeTitles": include_titles,
                        "includeTitleGeneration": include_generation,
                    }),
                    || self.desktop_settings_command(&cli_args),
                )?;
                validate_desktop_settings_response(Some("pin-list"), &value)?;
                Ok(value)
            };
        let should_downgrade = |error: &io::Error| {
            !matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::NotConnected)
        };
        let value = match fetch_pin_list(true, true) {
            Ok(value) => value,
            Err(error) if should_downgrade(&error) => match fetch_pin_list(true, false) {
                Ok(value) => value,
                Err(error) if should_downgrade(&error) => fetch_pin_list(false, false)?,
                Err(error) => return Err(error),
            },
            Err(error) => return Err(error),
        };
        parse_pin_snapshot(&value, workspace_id)
    }

    /// Shared scratch methods intentionally do not downgrade to an older
    /// unguarded CLI route. An older Host reports Unsupported and callers keep
    /// using their existing local recovery store.
    pub fn host_scratch_tabs(&self, workspace_id: &str) -> io::Result<Vec<HostScratchTab>> {
        let value = self.host_runtime_request(
            "tab.list",
            serde_json::json!({
                "workspaceId": workspace_id,
            }),
        )?;
        let tabs = value
            .as_array()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Host omitted workspace Tabs"))?;
        let mut scratch = Vec::new();
        for tab in tabs {
            if tab.get("kind").and_then(Value::as_str) != Some("editor")
                || tab.pointer("/payload/untitled").and_then(Value::as_bool) != Some(true)
            {
                continue;
            }
            let (Some(id), Some(title)) = (
                tab.get("id").and_then(Value::as_str),
                tab.get("title").and_then(Value::as_str),
            ) else {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "Invalid Host scratch Tab",
                ));
            };
            scratch.push(HostScratchTab {
                workspace_id: workspace_id.to_owned(),
                id: id.to_owned(),
                title: title.to_owned(),
            });
        }
        Ok(scratch)
    }

    /// Read workspace tabs through the authenticated existing Host. Unknown
    /// kinds are retained in the Host store and ignored only by this view.
    pub fn host_workspace_tabs(
        &self,
        workspace_id: &str,
    ) -> io::Result<Vec<HostWorkspaceTabRecord>> {
        let value = self.host_runtime_request(
            "tab.list",
            serde_json::json!({
                "workspaceId": workspace_id,
            }),
        )?;
        serde_json::from_value(value).map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
    }

    pub fn host_workspace_tab_upsert(
        &self,
        tab: &HostWorkspaceTabRecord,
    ) -> io::Result<HostWorkspaceTabRecord> {
        let value = self.host_runtime_request(
            "tab.upsert",
            serde_json::to_value(tab)
                .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?,
        )?;
        let saved: HostWorkspaceTabRecord = serde_json::from_value(value)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        if saved.id != tab.id || saved.workspace_id != tab.workspace_id || saved.kind != tab.kind {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host saved a web-preview tab with a different identity",
            ));
        }
        Ok(saved)
    }

    pub fn host_workspace_tab_remove(&self, id: &str) -> io::Result<()> {
        let value = self.host_runtime_request("tab.remove", serde_json::json!({ "id": id }))?;
        if value.get("id").and_then(Value::as_str) != Some(id) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host removed a different workspace tab",
            ));
        }
        Ok(())
    }

    pub fn host_supports_shared_scratch(&self) -> io::Result<bool> {
        if !self.has_control_file() {
            return Ok(false);
        }
        let status = match self.host_runtime_request("status.get", serde_json::json!({})) {
            Ok(status) => status,
            Err(error) if error.kind() == ErrorKind::Unsupported => return Ok(false),
            Err(error) => return Err(error),
        };
        Ok(status
            .get("runtimeCapabilities")
            .and_then(Value::as_array)
            .is_some_and(|capabilities| {
                capabilities
                    .iter()
                    .any(|capability| capability.as_str() == Some("sharedScratchTabsV1"))
            }))
    }

    pub fn host_scratch_ensure(
        &self,
        workspace_id: &str,
        tab_id: &str,
        title: &str,
    ) -> io::Result<HostScratchTab> {
        let value = self.host_runtime_request(
            "tab.scratch.ensure",
            serde_json::json!({
                "workspaceId": workspace_id,
                "tabId": tab_id,
                "title": title,
            }),
        )?;
        parse_host_scratch_tab(&value, workspace_id)
    }

    pub fn host_scratch_read(
        &self,
        workspace_id: &str,
        tab_id: &str,
    ) -> io::Result<HostScratchDocument> {
        let value = self.host_runtime_request(
            "tab.scratch.read",
            serde_json::json!({
                "workspaceId": workspace_id,
                "tabId": tab_id,
            }),
        )?;
        parse_host_scratch_document(&value, workspace_id, tab_id)
    }

    pub fn host_scratch_compare_and_set(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_revision: u64,
        content: &str,
    ) -> io::Result<HostScratchDocument> {
        let value = self.host_runtime_request(
            "tab.scratch.write",
            serde_json::json!({
                "workspaceId": workspace_id,
                "tabId": tab_id,
                "expectedRevision": expected_revision,
                "content": content,
            }),
        )?;
        parse_host_scratch_document(&value, workspace_id, tab_id)
    }

    pub fn host_scratch_remove(&self, workspace_id: &str, tab_id: &str) -> io::Result<()> {
        self.host_runtime_request(
            "tab.scratch.remove",
            serde_json::json!({
                "workspaceId": workspace_id,
                "tabId": tab_id,
            }),
        )?
        .as_bool()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Host scratch remove was invalid"))?;
        Ok(())
    }

    pub fn host_scratch_rename(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_title: &str,
        title: &str,
    ) -> io::Result<HostScratchTab> {
        let value = self.host_runtime_request(
            "tab.scratch.rename",
            serde_json::json!({
                "workspaceId": workspace_id,
                "tabId": tab_id,
                "expectedTitle": expected_title,
                "title": title,
            }),
        )?;
        parse_host_scratch_tab(&value, workspace_id)
    }

    /// The saved terminal tabs of every workspace, and the names of all of them.
    pub fn host_terminal_inventory(&self) -> io::Result<ResourceInventory> {
        ResourceInventory::read(|method, payload| self.host_runtime_request(method, payload))
    }

    fn host_runtime_request(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Runtime Host is offline",
            ));
        }
        self.rpc_client
            .request(method, payload)
            .map_err(|error| error.into_io())
    }

    /// Never accept a stale/recycled Terminal or persist an optimistic pin.
    pub fn host_tab_pin_compare_and_set(
        &self,
        observed: &HostTabPinSnapshot,
        pinned: bool,
    ) -> io::Result<HostTabPinSnapshot> {
        let session = observed.terminal_session_id.as_deref().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Tab has no Host Terminal session")
        })?;
        let value = self.desktop_settings_command(&[
            OsString::from("pin-set"),
            OsString::from("--workspace-id"),
            OsString::from(&observed.workspace_id),
            OsString::from("--id"),
            OsString::from(&observed.id),
            OsString::from("--expected-updated-at"),
            OsString::from(&observed.updated_at),
            OsString::from("--expected-pinned"),
            OsString::from(observed.pinned.to_string()),
            OsString::from("--pinned"),
            OsString::from(pinned.to_string()),
            OsString::from("--expected-terminal-session-id"),
            OsString::from(session),
        ])?;
        let mut next = parse_pin_readback(&value, observed, pinned)?;
        // Pin CAS preserves the title metadata in the same transaction.
        next.title = observed.title.clone();
        next.manual_title = observed.manual_title;
        next.title_generation = observed.title_generation.clone();
        Ok(next)
    }

    pub fn host_tab_title_compare_and_set(
        &self,
        observed: &HostTabPinSnapshot,
        title: &str,
    ) -> io::Result<HostTabPinSnapshot> {
        if !valid_host_title(title) || observed.title.is_none() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Host title unavailable or invalid",
            ));
        }
        let session = observed.terminal_session_id.as_deref().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Tab has no Host Terminal session")
        })?;
        let input = serde_json::to_vec(
            &serde_json::json!({"expectedTitle": observed.title, "title": title.trim()}),
        )?;
        let value = self.desktop_settings_command_with_input(
            &[
                OsString::from("title-set"),
                OsString::from("--workspace-id"),
                OsString::from(&observed.workspace_id),
                OsString::from("--id"),
                OsString::from(&observed.id),
                OsString::from("--expected-updated-at"),
                OsString::from(&observed.updated_at),
                OsString::from("--expected-terminal-session-id"),
                OsString::from(session),
                OsString::from("--stdin"),
            ],
            Some(&input),
        )?;
        parse_title_readback(&value, observed, title)
    }

    /// Gives up the name of the user, so the tab shows its work again.
    pub fn host_tab_use_automatic_title(&self, observed: &HostTabPinSnapshot) -> io::Result<()> {
        let value = self.desktop_settings_command(&[
            OsString::from("title-automatic"),
            OsString::from("--id"),
            OsString::from(&observed.id),
        ])?;
        if value["id"].as_str() != Some(observed.id.as_str()) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host title readback mismatch",
            ));
        }
        Ok(())
    }

    /// Short queue acknowledgement; the Host owns the model process.
    pub fn host_tab_generate_title(
        &self,
        observed: &HostTabPinSnapshot,
    ) -> io::Result<HostTabPinSnapshot> {
        let generation = observed
            .title_generation
            .as_ref()
            .filter(|state| state.valid() && !state.pending())
            .ok_or_else(|| {
                io::Error::new(ErrorKind::InvalidInput, "Host title generation unavailable")
            })?;
        let session = observed
            .terminal_session_id
            .as_deref()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "Host Tab has no session"))?;
        let value = self.desktop_settings_command(&[
            OsString::from("title-generate"),
            OsString::from("--workspace-id"),
            OsString::from(&observed.workspace_id),
            OsString::from("--id"),
            OsString::from(&observed.id),
            OsString::from("--terminal-session-id"),
            OsString::from(session),
            OsString::from("--expected-title-guard"),
            OsString::from(&generation.guard),
        ])?;
        parse_title_generation_readback(&value, observed)
    }
}

fn parse_host_scratch_tab(value: &Value, workspace_id: &str) -> io::Result<HostScratchTab> {
    let id = value.get("id").and_then(Value::as_str);
    let title = value.get("title").and_then(Value::as_str);
    if value.get("workspaceId").and_then(Value::as_str) != Some(workspace_id)
        || value.get("kind").and_then(Value::as_str) != Some("editor")
        || value.pointer("/payload/untitled").and_then(Value::as_bool) != Some(true)
        || id.is_none_or(|id| !valid_scratch_tab_id(id))
        || title.is_none_or(|title| title.trim().is_empty() || title.len() > 512)
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Invalid Host scratch Tab",
        ));
    }
    Ok(HostScratchTab {
        workspace_id: workspace_id.to_owned(),
        id: id.unwrap().to_owned(),
        title: title.unwrap().to_owned(),
    })
}

fn parse_host_scratch_document(
    value: &Value,
    workspace_id: &str,
    tab_id: &str,
) -> io::Result<HostScratchDocument> {
    let revision = value.get("revision").and_then(Value::as_u64);
    let content = value.get("content").and_then(Value::as_str);
    if value.get("workspaceId").and_then(Value::as_str) != Some(workspace_id)
        || value.get("tabId").and_then(Value::as_str) != Some(tab_id)
        || revision.is_none()
        || content.is_none_or(|text| text.len() > 4 * 1024 * 1024 || text.contains('\0'))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Invalid Host scratch document",
        ));
    }
    Ok(HostScratchDocument {
        workspace_id: workspace_id.to_owned(),
        tab_id: tab_id.to_owned(),
        revision: revision.unwrap(),
        content: content.unwrap().to_owned(),
    })
}

fn valid_scratch_tab_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_scratch_replies_accept_classic_tab_ids_and_reject_wrong_scope() {
        let workspace = "workspace-1";
        let tab = "36e5ae42-15da-4ba7-8f8b-2ae019b49f1a";
        let reply = serde_json::json!({
            "workspaceId": workspace,
            "id": tab,
            "kind": "editor",
            "title": "Shared note",
            "payload": {"untitled": true}
        });
        assert_eq!(parse_host_scratch_tab(&reply, workspace).unwrap().id, tab);
        assert_eq!(
            parse_host_scratch_tab(&reply, "another-workspace")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
        assert!(!valid_scratch_tab_id("../escape"));

        let document = serde_json::json!({
            "workspaceId": workspace,
            "tabId": tab,
            "revision": 2,
            "content": "shared text"
        });
        assert_eq!(
            parse_host_scratch_document(&document, workspace, tab)
                .unwrap()
                .content,
            "shared text"
        );
    }
}
