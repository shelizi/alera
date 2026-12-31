//! Terminal CLI verbs and the bridge calls that run them.
use super::*;

pub fn list_terminal_verb() -> Vec<OsString> {
    vec![OsString::from("list")]
}

pub fn read_terminal_verb(handle: &str, cursor: Option<u64>) -> io::Result<Vec<OsString>> {
    read_terminal_verb_bounded(handle, cursor, TERMINAL_READ_BYTES)
}

pub fn read_terminal_verb_bounded(
    handle: &str,
    cursor: Option<u64>,
    max_bytes: u64,
) -> io::Result<Vec<OsString>> {
    if !valid_handle(handle) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid terminal handle",
        ));
    }
    if !(4 * 1024..=TERMINAL_READ_BYTES).contains(&max_bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Terminal read budget must be 4–64 KiB",
        ));
    }
    let mut args = vec![
        OsString::from("read"),
        OsString::from(format!("--handle={handle}")),
        OsString::from("--max-bytes"),
        OsString::from(max_bytes.to_string()),
    ];
    if let Some(cursor) = cursor {
        args.push(OsString::from("--cursor"));
        args.push(OsString::from(cursor.to_string()));
    }
    Ok(args)
}

impl RuntimeCliBridge {
    /// Read only already-registered Host history. Consent is supplied by the
    /// Native view on each deliberate click, and transcript text uses stdin.
    pub fn search_agent_history(
        &self,
        text: &str,
        provider: Option<&str>,
        account_id: Option<&str>,
        project_id: Option<&str>,
        workspace_id: Option<&str>,
    ) -> io::Result<Value> {
        if text.trim().is_empty()
            || text.chars().count() > 256
            || text.len() > 1024
            || text.contains('\0')
            || provider.is_some_and(|value| !matches!(value, "claude" | "codex"))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid or oversized historical Agent search",
            ));
        }
        let mut args = vec![
            OsString::from("history-search"),
            OsString::from("--stdin"),
            OsString::from("--consent-index-user-text"),
        ];
        for (flag, value) in [
            ("--provider", provider),
            ("--account-id", account_id),
            ("--project-id", project_id),
            ("--workspace-id", workspace_id),
        ] {
            if let Some(value) = value {
                if value.is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Invalid history scope",
                    ));
                }
                args.push(OsString::from(flag));
                args.push(OsString::from(value));
            }
        }
        self.terminal_json_with_input(&args, text.as_bytes())
    }

    /// Provider-native transcripts are never modified by this operation.
    pub fn clear_agent_history_search_cache(&self) -> io::Result<()> {
        self.terminal_json(&[OsString::from("history-clear")])?;
        Ok(())
    }

    /// Native exact history resume is a user-confirmed Host mutation. No
    /// caller-supplied paths, shell snippets, prompts, or ambient Host startup.
    pub fn resume_exact_agent_history(
        &self,
        provider: &str,
        account_id: &str,
        project_id: &str,
        workspace_id: &str,
        native_id: &str,
        profile_id: &str,
        mutation_id: &str,
    ) -> io::Result<Value> {
        if !matches!(provider, "claude" | "codex")
            || account_id.is_empty()
            || account_id.len() > 256
            || account_id.chars().any(char::is_control)
            || uuid::Uuid::parse_str(native_id).is_err()
            || uuid::Uuid::parse_str(mutation_id).is_err()
            || [project_id, workspace_id, profile_id]
                .iter()
                .any(|id| id.is_empty() || id.len() > 256 || id.chars().any(char::is_control))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Exact Resume requires a verified default account and canonical identity",
            ));
        }
        let args = vec![
            OsString::from("history-resume"),
            OsString::from("--provider"),
            OsString::from(provider),
            OsString::from("--account-id"),
            OsString::from(account_id),
            OsString::from("--project-id"),
            OsString::from(project_id),
            OsString::from("--workspace-id"),
            OsString::from(workspace_id),
            OsString::from("--session-id"),
            OsString::from(native_id),
            OsString::from("--profile-id"),
            OsString::from(profile_id),
            OsString::from("--client-mutation-id"),
            OsString::from(mutation_id),
            OsString::from("--confirm-account"),
            OsString::from("--confirm-resume"),
        ];
        self.terminal_json(&args)
    }

    /// Look up an already saved native Agent Tab after UI restart without
    /// starting a Host, running a CLI Agent or touching its history files.
    pub fn locate_exact_agent_history(
        &self,
        provider: &str,
        account_id: &str,
        project_id: &str,
        workspace_id: &str,
        native_id: &str,
    ) -> io::Result<Value> {
        if !matches!(provider, "codex" | "claude")
            || [account_id, project_id, workspace_id].iter().any(|value| {
                value.is_empty() || value.len() > 256 || value.chars().any(char::is_control)
            })
            || !uuid::Uuid::parse_str(native_id).is_ok_and(|parsed| parsed.to_string() == native_id)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "History Tab lookup requires a canonical verified source identity",
            ));
        }
        self.terminal_json(&[
            OsString::from("history-locate"),
            OsString::from("--provider"),
            OsString::from(provider),
            OsString::from("--account-id"),
            OsString::from(account_id),
            OsString::from("--project-id"),
            OsString::from(project_id),
            OsString::from("--workspace-id"),
            OsString::from(workspace_id),
            OsString::from("--session-id"),
            OsString::from(native_id),
        ])
    }

    /// Explicitly fetch a Host-authenticated original resumed Session's
    /// historical user/assistant messages. Never touch the live PTY buffer.
    pub fn read_resumed_agent_messages(
        &self,
        workspace_id: &str,
        tab_id: &str,
        before: Option<u64>,
    ) -> io::Result<Value> {
        if [workspace_id, tab_id]
            .iter()
            .any(|id| id.is_empty() || id.len() > 256 || id.chars().any(char::is_control))
            || before == Some(0)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid original resumed Tab identity/cursor",
            ));
        }
        let mut args = vec![
            OsString::from("history-messages"),
            OsString::from("--workspace-id"),
            OsString::from(workspace_id),
            OsString::from("--tab-id"),
            OsString::from(tab_id),
            OsString::from("--max-messages"),
            OsString::from("30"),
            OsString::from("--confirm-read"),
        ];
        if let Some(cursor) = before {
            args.push(OsString::from("--before"));
            args.push(OsString::from(cursor.to_string()));
        }
        self.terminal_json(&args)
    }

    pub fn list_terminals(&self) -> io::Result<Vec<TerminalSession>> {
        let response = self.rpc_json_with_fallback(
            "orchestration.terminals",
            serde_json::json!({}),
            || self.terminal_json(&list_terminal_verb()),
        )?;
        parse_terminal_list(&response)
    }

    pub fn read_terminal(&self, handle: &str, cursor: Option<u64>) -> io::Result<TerminalChunk> {
        self.read_terminal_bounded(handle, cursor, TERMINAL_READ_BYTES)
    }

    pub fn read_terminal_bounded(
        &self,
        handle: &str,
        cursor: Option<u64>,
        max_bytes: u64,
    ) -> io::Result<TerminalChunk> {
        let args = read_terminal_verb_bounded(handle, cursor, max_bytes)?;
        let mut payload = serde_json::json!({
            "sessionId": handle,
            "maxBytes": max_bytes,
        });
        if let Some(cursor) = cursor {
            payload["cursor"] = serde_json::json!(cursor);
        }
        let response = self.rpc_json_with_fallback(
            "terminal.read",
            payload,
            || self.terminal_json(&args),
        )?;
        parse_terminal_chunk(&response, handle)
    }

    /// Write to one explicitly selected Host session using the existing CLI.
    /// This never creates, attaches, owns or terminates a PTY.
    pub fn write_terminal(&self, handle: &str, text: &str, enter: bool) -> io::Result<()> {
        let args = write_terminal_verb(handle, text, enter)?;
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, text.as_bytes());
        self.rpc_json_with_fallback(
            "terminal.write",
            serde_json::json!({
                "sessionId": handle,
                "dataBase64": encoded,
                "deferredEnter": enter,
                "bracketedPaste": false,
            }),
            || self.terminal_json_with_input(&args, text.as_bytes()),
        )?;
        Ok(())
    }

    /// Live GPUI Inspector raw keyboard/IME input. The same Host route used
    /// by guarded Agent prompts verifies Workspace + Tab + Session before
    /// writing each PTY byte. No implicit Enter, new Agent or attach.
    pub fn write_verified_agent_raw(
        &self,
        handle: &str,
        workspace_id: &str,
        tab_id: &str,
        text: &str,
    ) -> io::Result<()> {
        let args = verified_agent_raw_verb(handle, workspace_id, tab_id, text)?;
        self.terminal_json_with_input(&args, text.as_bytes())?;
        Ok(())
    }

    /// Full Host identity validation is performed inside the write request.
    /// Never resolve a global dashboard target by handle alone.
    pub fn submit_verified_agent_prompt(
        &self,
        handle: &str,
        workspace_id: &str,
        tab_id: &str,
        prompt: &str,
    ) -> io::Result<()> {
        let args = verified_agent_prompt_verb(handle, workspace_id, tab_id, prompt)?;
        self.terminal_json_with_input(&args, prompt.as_bytes())?;
        Ok(())
    }

    /// Explicit local-only lifecycle control of an exact Host Agent.
    /// Never retries an unknown outcome or opens a new Host process.
    pub fn control_verified_agent(
        &self,
        handle: &str,
        workspace_id: &str,
        tab_id: &str,
        terminate: bool,
    ) -> io::Result<()> {
        let args = verified_agent_control_verb(handle, workspace_id, tab_id, terminate)?;
        self.terminal_json(&args)?;
        Ok(())
    }

    /// Read-only inspection, bound to the same triple as verified close.
    pub fn inspect_verified_terminal_close(&self,target:&TerminalTabContextTarget)->io::Result<TerminalCloseInspection>{
        let mut args=verified_terminal_close_verb(&target.handle,target.workspace_id(),target.tab_id())?;
        args[4]=OsString::from("--inspect-only");
        parse_terminal_close_inspection(&self.terminal_json(&args)?,target)
    }

    /// Close the exact Host-owned tab; never use a local detach as a close.
    pub fn close_verified_terminal(&self, target: &TerminalTabContextTarget) -> io::Result<()> {
        let args =
            verified_terminal_close_verb(&target.handle, target.workspace_id(), target.tab_id())?;
        let result = self.terminal_json(&args)?;
        if result.get("closed").and_then(serde_json::Value::as_bool) != Some(true) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Host close was not confirmed",
            ));
        }
        Ok(())
    }

    /// Resource Manager actions carry the same exact Host identity as an
    /// explicit tab close, without depending on a locally mounted terminal.
    pub fn close_resource_terminal(
        &self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
    ) -> io::Result<()> {
        let args = verified_terminal_close_verb(session_id, workspace_id, tab_id)?;
        let result = self.terminal_json(&args)?;
        if result.get("closed").and_then(serde_json::Value::as_bool) != Some(true) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Host close was not confirmed",
            ));
        }
        Ok(())
    }

    /// Create one Host-owned terminal tab inside an already-registered
    /// workspace and return its session identity. The Host owns the PTY; this
    /// bridge only relays the explicit request through the existing CLI.
    pub fn create_terminal(&self, workspace_id: &str) -> io::Result<CreatedHostTerminal> {
        let args = create_terminal_verb(workspace_id)?;
        let response = self.terminal_json(&args)?;
        parse_created_terminal(&response, workspace_id)
    }

    /// The explicit desktop shell route never falls back to an older
    /// unconditional create on an unsupported Host.
    pub fn create_desktop_shell_terminal(&self, workspace_id:&str, shell:&str, initial_only:bool)->io::Result<Option<CreatedHostTerminal>>{
        let args=create_desktop_shell_terminal_verb(workspace_id,shell,initial_only)?;
        let response=self.terminal_json(&args)?;
        if initial_only {parse_initial_terminal_result(&response,workspace_id)}
        else {parse_created_terminal(&response,workspace_id).map(Some)}
    }

    /// Host decides whether a persisted Workspace is empty. An older Host
    /// rejects the distinct route; never fall back to unconditional create.
    pub fn ensure_initial_terminal(&self, workspace_id: &str) -> io::Result<Option<CreatedHostTerminal>> {
        let mut args = create_terminal_verb(workspace_id)?;
        args.push(OsString::from("--if-empty"));
        parse_initial_terminal_result(&self.terminal_json(&args)?, workspace_id)
    }

    /// Host-owned direct launch of a canonical installed Agent. Unlike
    /// `tab create`, the authenticated terminal request has no offline-store
    /// fallback. The response is still corroborated by the session list.
    pub fn create_agent_terminal(
        &self,
        workspace_id: &str,
        agent_id: &str,
        executable: &str,
    ) -> io::Result<CreatedHostTerminal> {
        let args = create_agent_terminal_verb(workspace_id, agent_id, executable)?;
        let response = self.terminal_json(&args)?;
        parse_created_agent_terminal(&response, workspace_id, agent_id, executable)
    }

    /// Resize requests can succeed without changing the PTY while a mobile
    /// client holds the viewport lease. Older Hosts respond with {}.
    pub fn resize_terminal(
        &self,
        handle: &str,
        cols: u16,
        rows: u16,
    ) -> io::Result<TerminalResizeOutcome> {
        let args = resize_terminal_verb(handle, cols, rows)?;
        let result = self.rpc_json_with_fallback(
            "resize",
            serde_json::json!({
                "sessionId": handle,
                "cols": cols,
                "rows": rows,
            }),
            || self.terminal_json(&args),
        )?;
        Ok(TerminalResizeOutcome::from_host_payload(&result))
    }
}

/// Host request acceptance is not proof that ConPTY was resized. Older Host
/// binaries return an empty payload; retain their legacy behavior until they
/// are upgraded to report applied vs deferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalResizeOutcome {
    Applied,
    Deferred,
    LegacyUnconfirmed,
}

impl TerminalResizeOutcome {
    pub fn from_host_payload(value: &Value) -> Self {
        match value.get("applied").and_then(Value::as_bool) {
            Some(true) => Self::Applied,
            Some(false) => Self::Deferred,
            None => Self::LegacyUnconfirmed,
        }
    }

    pub fn may_update_preview(self) -> bool {
        !matches!(self, Self::Deferred)
    }
}

/// Construct an explicit write to an already-selected Host terminal.
/// No shell is involved. Text is sent via the child stdin pipe, never argv
/// (which could be visible to unrelated process-list observers).
pub fn write_terminal_verb(handle: &str, text: &str, enter: bool) -> io::Result<Vec<OsString>> {
    const MAX_INPUT_BYTES: usize = 4 * 1024;
    if !valid_handle(handle) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid terminal handle",
        ));
    }
    if text.is_empty() || text.len() > MAX_INPUT_BYTES || text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Terminal input must be nonempty, NUL-free and at most 4 KiB",
        ));
    }
    let mut args = vec![
        OsString::from("write"),
        OsString::from(format!("--handle={handle}")),
        OsString::from("--stdin"),
    ];
    if enter {
        args.push(OsString::from("--enter"));
    }
    Ok(args)
}

/// Guard every raw PTY key with the exact original Host source identity.
/// Omit --submit: Escape, arrows, characters and Enter already carry their
/// native bytes and must not inject a second newline.
pub fn verified_agent_raw_verb(
    handle: &str,
    workspace_id: &str,
    tab_id: &str,
    text: &str,
) -> io::Result<Vec<OsString>> {
    if !valid_handle(workspace_id) || !valid_handle(tab_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid guarded Agent owner",
        ));
    }
    let mut args = write_terminal_verb(handle, text, false)?;
    args.extend([
        OsString::from(format!("--expected-workspace-id={workspace_id}")),
        OsString::from(format!("--expected-tab-id={tab_id}")),
    ]);
    Ok(args)
}

/// List workspaces registered with the running Host. No arguments beyond the
/// verb itself are permitted by the bridge allowlist.
pub fn verified_agent_prompt_verb(
    handle: &str,
    workspace_id: &str,
    tab_id: &str,
    text: &str,
) -> io::Result<Vec<OsString>> {
    if !valid_handle(workspace_id) || !valid_handle(tab_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid guarded Agent workspace or tab identity",
        ));
    }
    let mut args = write_terminal_verb(handle, text, false)?;
    args.extend([
        OsString::from(format!("--expected-workspace-id={workspace_id}")),
        OsString::from(format!("--expected-tab-id={tab_id}")),
        OsString::from("--submit"),
    ]);
    Ok(args)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalCloseInspection{
    Idle,
    BusyAgent,
    BusyProcesses(Vec<String>),
    Unknown,
}
pub fn parse_terminal_close_inspection(value:&Value,target:&TerminalTabContextTarget)->io::Result<TerminalCloseInspection>{
    let invalid=||io::Error::new(io::ErrorKind::InvalidData,"Host did not verify the exact close inspection");
    if value["sessionId"].as_str()!=Some(target.handle.as_str())
        || value["workspaceId"].as_str()!=Some(target.workspace_id())
        || value["tabId"].as_str()!=Some(target.tab_id()) {return Err(invalid());}
    let running=value["running"].as_bool().ok_or_else(invalid)?;
    let working=value["agentWorking"].as_bool().ok_or_else(invalid)?;
    if value["checked"].as_bool()!=Some(true){return Ok(TerminalCloseInspection::Unknown);}
    let rows=value["processes"].as_array().ok_or_else(invalid)?;
    if rows.len()>4096 || (!running&&(working||!rows.is_empty())){return Err(invalid());}
    if working{return Ok(TerminalCloseInspection::BusyAgent);}
    let mut names=Vec::new();
    for row in rows{
        let name=row["name"].as_str().filter(|name|!name.is_empty()).ok_or_else(invalid)?;
        let name=name.chars().filter(|ch|!ch.is_control()).take(100).collect::<String>();
        if !name.is_empty()&&!names.contains(&name)&&names.len()<12{names.push(name);}
    }
    if rows.is_empty(){Ok(TerminalCloseInspection::Idle)}
    else{Ok(TerminalCloseInspection::BusyProcesses(names))}
}

/// Fixed action and exact Host IDs. Never assemble arbitrary process args.
pub fn verified_terminal_close_verb(
    handle: &str,
    workspace_id: &str,
    tab_id: &str,
) -> io::Result<Vec<OsString>> {
    if ![handle, workspace_id, tab_id].into_iter().all(valid_handle) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid Host tab identity",
        ));
    }
    Ok(vec![
        OsString::from("close-verified"),
        OsString::from(format!("--handle={handle}")),
        OsString::from(format!("--expected-workspace-id={workspace_id}")),
        OsString::from(format!("--expected-tab-id={tab_id}")),
        OsString::from("--confirm-close"),
    ])
}

pub fn verified_agent_control_verb(
    handle: &str,
    workspace_id: &str,
    tab_id: &str,
    terminate: bool,
) -> io::Result<Vec<OsString>> {
    if !valid_handle(handle) || !valid_handle(workspace_id) || !valid_handle(tab_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid Agent Session, Workspace or Tab identity",
        ));
    }
    let mut args = vec![
        OsString::from("control-agent-verified"),
        OsString::from(format!("--handle={handle}")),
        OsString::from(format!("--expected-workspace-id={workspace_id}")),
        OsString::from(format!("--expected-tab-id={tab_id}")),
        OsString::from("--action"),
        OsString::from(if terminate { "terminate" } else { "interrupt" }),
    ];
    if terminate {
        args.push(OsString::from("--confirm-terminate"));
    }
    Ok(args)
}

#[cfg(test)]
mod gpui_agent_inspector_raw_input_tests {
    use super::*;

    #[test]
    fn escape_and_enter_go_to_exact_host_agent_as_raw_bytes_without_submit() {
        for key in ["\u{1b}", "\r", "a", "繁體"] {
            let args = verified_agent_raw_verb(
                "current-session",
                "original-worktree",
                "original-tab",
                key,
            )
            .expect("valid raw Host key");
            let rendered = args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            assert_eq!(rendered[0], "write");
            assert!(rendered.contains(&"--stdin".to_owned()));
            assert!(rendered.contains(&"--expected-workspace-id=original-worktree".to_owned()));
            assert!(rendered.contains(&"--expected-tab-id=original-tab".to_owned()));
            assert!(!rendered.contains(&"--enter".to_owned()));
            assert!(!rendered.contains(&"--submit".to_owned()));
            assert!(!rendered.iter().any(|part| part == key));
        }
    }

    #[test]
    fn raw_input_rejects_stale_invalid_identifiers_and_nul_or_large_payloads() {
        assert!(verified_agent_raw_verb("", "workspace", "tab", "a").is_err());
        assert!(verified_agent_raw_verb("session", "workspace\nbad", "tab", "a").is_err());
        assert!(verified_agent_raw_verb("session", "workspace", "tab", "").is_err());
        assert!(verified_agent_raw_verb("session", "workspace", "tab", "\0").is_err());
        assert!(verified_agent_raw_verb("session", "workspace", "tab", &"x".repeat(4097)).is_err());
    }
}

pub fn workspaces_verb() -> Vec<OsString> {
    vec![OsString::from("workspaces")]
}

pub fn resize_terminal_verb(handle: &str, cols: u16, rows: u16) -> io::Result<Vec<OsString>> {
    if !valid_handle(handle) || !(20..=512).contains(&cols) || !(5..=200).contains(&rows) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid Host terminal viewport",
        ));
    }
    Ok(vec![
        OsString::from("resize"),
        OsString::from(format!("--handle={handle}")),
        OsString::from(format!("--cols={cols}")),
        OsString::from(format!("--rows={rows}")),
    ])
}

pub fn create_terminal_verb(workspace_id: &str) -> io::Result<Vec<OsString>> {
    if !valid_host_id(workspace_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid workspace id",
        ));
    }
    Ok(vec![
        OsString::from("create"),
        OsString::from(format!("--workspace-id={workspace_id}")),
    ])
}

pub fn create_desktop_shell_terminal_verb(workspace_id:&str,shell:&str,initial_only:bool)->io::Result<Vec<OsString>>{
    if shell!="auto" && !alera_core::windows_terminal_shell::valid_pwsh_shape(shell){
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"Invalid desktop shell selection"));
    }
    let mut args=create_terminal_verb(workspace_id)?;
    if initial_only {args.push(OsString::from("--if-empty"));}
    args.push(OsString::from(format!("--desktop-shell={shell}")));
    Ok(args)
}

/// Never accept generic commands from menu text. The Host derives the
/// launch command from the common descriptor registry and checks overrides.
pub fn create_agent_terminal_verb(
    workspace_id: &str,
    agent_id: &str,
    executable: &str,
) -> io::Result<Vec<OsString>> {
    if !valid_host_id(workspace_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid Host workspace",
        ));
    }
    if !alera_core::agent_descriptor::agent_descriptor(agent_id)
        .is_some_and(|descriptor| descriptor.id == agent_id)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unknown Agent type",
        ));
    }
    let path = Path::new(executable);
    if executable.is_empty()
        || executable.len() > 1024
        || executable.chars().any(|ch| ch.is_control())
        || !path.is_absolute()
        || !path.is_file()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid Agent executable",
        ));
    }
    Ok(vec![
        OsString::from("create-agent"),
        OsString::from(format!("--workspace-id={workspace_id}")),
        OsString::from(format!("--agent-id={agent_id}")),
        OsString::from(format!("--executable-path={executable}")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_resize_verb_never_starts_host_and_rejects_unsafe_geometry() {
        use crate::runtime_bridge::terminal_cli_arguments;
        let args = resize_terminal_verb("term-1", 120, 36).unwrap();
        assert_eq!(args[0], "resize");
        assert_eq!(args[1], "--handle=term-1");
        let routed = terminal_cli_arguments(Path::new("C:/runtime"), &args);
        assert!(routed.iter().any(|arg| arg == "--no-start"));
        for dims in [(0, 24), (19, 24), (80, 4), (513, 24), (80, 201)] {
            assert!(resize_terminal_verb("term-1", dims.0, dims.1).is_err());
        }
        assert!(resize_terminal_verb("bad\nhandle", 80, 24).is_err());
    }

    #[test]
    fn terminal_writes_are_explicit_bounded_and_never_start_host() {
        use crate::runtime_bridge::terminal_cli_arguments;
        use std::path::Path;
        let args = write_terminal_verb("term-1", "echo 貓", true).unwrap();
        assert_eq!(args[0], "write");
        assert!(args.iter().any(|arg| arg == "--enter"));
        assert!(args.iter().any(|arg| arg == "--stdin"));
        assert!(!args.iter().any(|arg| arg == "echo 貓" || arg == "--text"));
        let routed = terminal_cli_arguments(Path::new("C:/runtime"), &args);
        assert!(routed.iter().any(|arg| arg == "--no-start"));
        assert!(!routed.iter().any(|arg| arg == "attach"));
        assert!(!write_terminal_verb("term-1", "echo ok", false)
            .unwrap()
            .iter()
            .any(|arg| arg == "--enter"));
        for handle in ["", "evil\n--handle=other", "../bad"] {
            assert!(write_terminal_verb(handle, "cmd", true).is_err());
        }
        for text in ["", "x\0y"] {
            assert!(write_terminal_verb("term-1", text, true).is_err());
        }
        assert!(write_terminal_verb("term-1", &"a".repeat(4097), true).is_err());

        let guarded =
            verified_agent_prompt_verb("term-1", "workspace-1", "tab-1", "修正 Windows 注音")
                .unwrap();
        assert_eq!(guarded[0], "write");
        assert!(guarded.iter().any(|v| v == "--submit"));
        assert!(guarded
            .iter()
            .any(|v| v == "--expected-workspace-id=workspace-1"));
        assert!(guarded.iter().any(|v| v == "--expected-tab-id=tab-1"));
        assert!(!guarded.iter().any(|v| v == "修正 Windows 注音"));
        let routed = terminal_cli_arguments(Path::new("C:/runtime"), &guarded);
        assert!(routed.iter().any(|v| v == "--no-start"));
        assert!(verified_agent_prompt_verb("term-1", "", "tab-1", "prompt").is_err());
        assert!(verified_agent_prompt_verb("term-1", "ws", "../tab", "prompt").is_err());
        for terminate in [false, true] {
            let args = verified_agent_control_verb("term-1", "ws-one", "tab-one", terminate)
                .expect("verified Agent control");
            assert_eq!(args[0], "control-agent-verified");
            assert!(args
                .iter()
                .any(|arg| arg == "--expected-workspace-id=ws-one"));
            assert!(args.iter().any(|arg| arg == "--expected-tab-id=tab-one"));
            assert!(args
                .iter()
                .any(|arg| arg == if terminate { "terminate" } else { "interrupt" }));
            assert_eq!(
                args.iter().any(|arg| arg == "--confirm-terminate"),
                terminate
            );
            let routed = terminal_cli_arguments(Path::new("C:/runtime"), &args);
            assert!(routed.iter().any(|arg| arg == "--no-start"));
        }
        assert!(verified_agent_control_verb("term-1", "ws-one", "../bad", true).is_err());
        assert!(verified_agent_control_verb("", "ws-one", "tab-one", false).is_err());
    }

    #[test]
    fn direct_agent_launch_uses_only_canonical_adapter_with_verified_executable() {
        let current_exe = std::env::current_exe().unwrap();
        let exe = current_exe.to_string_lossy().into_owned();
        let args = create_agent_terminal_verb("ws-123", "codex", &exe).unwrap();
        assert_eq!(args[0], "create-agent");
        assert_eq!(args[1], "--workspace-id=ws-123");
        assert_eq!(args[2], "--agent-id=codex");
        assert_eq!(
            args[3].to_str(),
            Some(format!("--executable-path={exe}").as_str())
        );
        assert!(create_agent_terminal_verb("../bad", "codex", &exe).is_err());
        assert!(create_agent_terminal_verb("ws-123", "unknown", &exe).is_err());
        assert!(create_agent_terminal_verb("ws-123", "claude", "./relative.exe").is_err());
        assert!(create_agent_terminal_verb("ws-123", "claude", "C:/missing.exe").is_err());
    }

    #[test]
    fn workspace_and_create_verbs_are_bounded_and_never_start_host() {
        use crate::runtime_bridge::terminal_cli_arguments;
        use std::path::Path;
        assert_eq!(workspaces_verb(), vec![OsString::from("workspaces")]);
        let args = create_terminal_verb("ws-123").unwrap();
        assert_eq!(args[0], "create");
        assert_eq!(args[1], "--workspace-id=ws-123");
        let routed = terminal_cli_arguments(Path::new("C:/runtime"), &args);
        assert!(routed.iter().any(|arg| arg == "terminal"));
        assert!(routed.iter().any(|arg| arg == "--no-start"));
        assert!(routed.iter().any(|arg| arg == "--json"));
        assert!(!routed.iter().any(|arg| arg == "attach" || arg == "prune"));
        for id in ["", "bad\nid", "bad\0id"] {
            assert!(create_terminal_verb(id).is_err());
        }
        assert!(create_terminal_verb(&"x".repeat(257)).is_err());
        assert!(create_terminal_verb(&"x".repeat(256)).is_ok());
    }

    #[test]
    fn workspace_and_create_calls_fail_before_spawn_without_host() {
        let runtime = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(runtime.path().join("missing-cli"), runtime.path());
        assert_eq!(
            bridge.create_terminal("bad\nid").unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
        );
        assert_eq!(
            bridge.create_terminal("ws-1").unwrap_err().kind(),
            io::ErrorKind::NotConnected,
        );
        assert_eq!(
            bridge.list_registered_workspaces().unwrap_err().kind(),
            io::ErrorKind::NotConnected,
        );
        assert!(!runtime.path().join("host.json").exists());
        assert!(!runtime.path().join("runtime-host.json").exists());
    }

    #[test]
    fn missing_host_and_malformed_handle_fail_before_process_spawn() {
        let runtime = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(runtime.path().join("missing-cli.exe"), runtime.path());
        assert_eq!(
            bridge.list_terminals().unwrap_err().kind(),
            io::ErrorKind::NotConnected,
        );
        assert_eq!(
            bridge
                .read_terminal("bad\nhandle", None)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput,
        );
        assert!(!runtime.path().join("host.json").exists());
        assert!(!runtime.path().join("runtime-host.json").exists());
    }

    #[test]
    fn verified_close_verb_requires_all_three_exact_ids_and_confirmation() {
        let args = verified_terminal_close_verb("session-1", "workspace-2", "tab-3").unwrap();
        assert_eq!(
            args,
            [
                "close-verified",
                "--handle=session-1",
                "--expected-workspace-id=workspace-2",
                "--expected-tab-id=tab-3",
                "--confirm-close"
            ]
            .map(OsString::from)
        );
        assert!(verified_terminal_close_verb("session-1", "", "tab-3").is_err());
        assert!(verified_terminal_close_verb("session-1", "workspace-2", "../tab").is_err());
    }
}
