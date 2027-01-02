//! Host-owned interactive Agent tab discovery and creation. The phone sends
//! only a registry Agent ID or a declared Profile ID, never executable paths
//! or shell arguments. Discovery uses the same effective terminal PATH.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use alera_core::agent_descriptor::{agent_descriptor, AgentDescriptor, AGENT_DESCRIPTORS};
use alera_core::runtime::{AgentProfileLaunchReceiptOutcome, RuntimeStore, WorkspaceStatus};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::host_service_requests::required_non_blank;
use super::terminal_launch_defaults::terminal_environment;
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ServerActor;

// Local-only snapshots of the executable overrides that each desktop owns.
// These are not cloud configuration, Profile commands, or mobile-editable settings.
const CLASSIC_OVERRIDES: &str = "settings.localAgentExecutables.classic.v1";
const GPUI_OVERRIDES: &str = "settings.localAgentExecutables.gpui.v1";
type ExecutableOverrides = BTreeMap<String, String>;

#[derive(Default)]
struct DesktopExecutableOverrides {
    classic: ExecutableOverrides,
    gpui: ExecutableOverrides,
}

fn parse_desktop_overrides(value: &Value) -> HostResult<ExecutableOverrides> {
    let paths = value
        .as_object()
        .ok_or_else(|| HostError::format("Agent executable overrides must be an object."))?;
    if paths.len() > AGENT_DESCRIPTORS.len() {
        return Err(HostError::format("Too many Agent executable overrides."));
    }
    let mut result = BTreeMap::new();
    for (id, value) in paths {
        let path = value
            .as_str()
            .filter(|path| {
                path.len() <= 4096
                    && !path.chars().any(char::is_control)
                    && Path::new(path).is_absolute()
            })
            .ok_or_else(|| {
                HostError::format("Agent executable override must be an absolute path.")
            })?;
        if !agent_descriptor(id).is_some_and(|descriptor| descriptor.id == id) {
            return Err(HostError::format(
                "Unknown Agent executable override identity.",
            ));
        }
        result.insert(id.clone(), path.to_owned());
    }
    Ok(result)
}

/// Called exclusively by the authenticated local-desktop route, never by
/// a paired phone. Return a count, not paths or the existing settings.
pub(super) async fn publish_desktop_overrides(
    store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let key = match payload.get("edition").and_then(Value::as_str) {
        Some("classic") => CLASSIC_OVERRIDES,
        Some("gpui") => GPUI_OVERRIDES,
        _ => return Err(HostError::format("Unknown desktop edition.")),
    };
    let paths = parse_desktop_overrides(&payload["paths"])?;
    let encoded = serde_json::to_string(&paths)
        .map_err(|_| HostError::state("Could not encode Agent executable overrides."))?;
    if store
        .get_metadata(key)
        .await
        .map_err(|_| HostError::state("Could not read Agent executable overrides."))?
        .as_deref()
        != Some(encoded.as_str())
    {
        store
            .set_metadata(key, &encoded)
            .await
            .map_err(|_| HostError::state("Could not save Agent executable overrides."))?;
    }
    Ok(json!({"published": true, "count": paths.len()}))
}

async fn read_desktop_overrides(store: &RuntimeStore) -> HostResult<DesktopExecutableOverrides> {
    async fn read(store: &RuntimeStore, key: &str) -> HostResult<ExecutableOverrides> {
        match store
            .get_metadata(key)
            .await
            .map_err(|_| HostError::state("Could not read Agent executable overrides."))?
        {
            None => Ok(BTreeMap::new()),
            Some(raw) => {
                let value = serde_json::from_str(&raw)
                    .map_err(|_| HostError::state("Invalid stored Agent executable overrides."))?;
                parse_desktop_overrides(&value)
            }
        }
    }
    let (classic, gpui) =
        tokio::try_join!(read(store, CLASSIC_OVERRIDES), read(store, GPUI_OVERRIDES))?;
    Ok(DesktopExecutableOverrides { classic, gpui })
}

fn runnable(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        path.extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                ["exe", "com", "cmd", "bat"]
                    .iter()
                    .any(|ext| value.eq_ignore_ascii_case(ext))
            })
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

fn environment_value<'a>(env: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    if cfg!(windows) {
        env.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    } else {
        env.get(key).map(String::as_str)
    }
}

fn resolve_installed(
    descriptor: &AgentDescriptor,
    env: &BTreeMap<String, String>,
) -> Option<PathBuf> {
    let path = environment_value(env, "PATH")?;
    // Never search the checkout or a relative PATH entry on behalf of a
    // remote caller. The executable must come from the Host environment.
    let mut directories = std::env::split_paths(path)
        .filter(|path| path.is_absolute())
        .collect::<Vec<_>>();
    #[cfg(windows)]
    {
        // Match the terminal launch resolver's package-manager fallbacks.
        for (key, suffixes) in [
            (
                "USERPROFILE",
                &["scoop/shims", ".cargo/bin", ".local/bin"][..],
            ),
            ("APPDATA", &["npm"][..]),
            ("LOCALAPPDATA", &["pnpm"][..]),
        ] {
            if let Some(base) = environment_value(env, key) {
                let base = Path::new(base);
                if base.is_absolute() {
                    directories.extend(suffixes.iter().map(|suffix| base.join(suffix)));
                }
            }
        }
    }
    #[cfg(not(windows))]
    directories.dedup();
    let names = if cfg!(windows) {
        environment_value(env, "PATHEXT")
            .unwrap_or(".COM;.EXE;.BAT;.CMD")
            .split(';')
            .map(str::trim)
            .filter(|ext| {
                [".com", ".exe", ".bat", ".cmd"]
                    .iter()
                    .any(|allowed| ext.eq_ignore_ascii_case(allowed))
            })
            .map(|ext| format!("{}{}", descriptor.default_command, ext))
            .collect::<Vec<_>>()
    } else {
        vec![descriptor.default_command.to_owned()]
    };
    for directory in directories {
        for name in &names {
            let candidate = directory.join(name);
            if runnable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Classic is the parity baseline. If both desktops have valid distinct
/// overrides, prefer Classic; otherwise use the available explicit override.
/// An explicitly configured but unavailable executable must not silently
/// turn into a different PATH installation.
fn resolve_host_agent(
    descriptor: &AgentDescriptor,
    env: &BTreeMap<String, String>,
    overrides: &DesktopExecutableOverrides,
) -> Option<PathBuf> {
    let configured = [
        overrides.classic.get(descriptor.id),
        overrides.gpui.get(descriptor.id),
    ];
    if configured.iter().any(|path| path.is_some()) {
        return configured
            .into_iter()
            .flatten()
            .map(PathBuf::from)
            .find(|path| runnable(path));
    }
    resolve_installed(descriptor, env)
}

async fn agy_healthy(path: &Path, env: &BTreeMap<String, String>) -> bool {
    let Some(executable) = path.to_str() else {
        return false;
    };
    let mut command = alera_core::process_shell::windowless_async_shell_command(
        executable,
        &["--version".into()],
        None,
        environment_value(env, "PATH"),
    );
    use std::process::Stdio;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    matches!(
        tokio::time::timeout(std::time::Duration::from_secs(5), command.status()).await,
        Ok(Ok(status)) if status.success()
    )
}

/// The installed Agent CLIs, or only the one asked for by its exact id.
pub(super) async fn installed_agents(
    store: &RuntimeStore,
    only: Option<&str>,
) -> HostResult<Vec<(&'static AgentDescriptor, String, bool)>> {
    let wanted: Vec<_> = AGENT_DESCRIPTORS
        .iter()
        .filter(|descriptor| only.is_none_or(|id| id == descriptor.id))
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let env = terminal_environment().await;
    let overrides = read_desktop_overrides(store).await?;
    tokio::task::spawn_blocking(move || {
        wanted
            .into_iter()
            .filter_map(|descriptor| {
                let path = resolve_host_agent(descriptor, &env, &overrides)?;
                let custom = overrides.classic.contains_key(descriptor.id)
                    || overrides.gpui.contains_key(descriptor.id);
                Some((descriptor, path.to_str()?.to_owned(), custom))
            })
            .collect()
    })
    .await
    .map_err(|_| HostError::state("Agent discovery failed."))
}

/// Deferred read: discovery (including the bounded AGY health check) must
/// not block the Host actor that serves live terminal output and input.
pub(super) async fn catalog(store: RuntimeStore) -> HostResult<Value> {
    let env = terminal_environment().await;
    let overrides = read_desktop_overrides(&store).await?;
    let (env, resolved) = tokio::task::spawn_blocking(move || {
        let resolved = AGENT_DESCRIPTORS
            .iter()
            .filter_map(|descriptor| {
                resolve_host_agent(descriptor, &env, &overrides).map(|path| (descriptor, path))
            })
            .collect::<Vec<_>>();
        (env, resolved)
    })
    .await
    .map_err(|_| HostError::state("Agent discovery failed."))?;
    let mut installed = Vec::new();
    for (descriptor, path) in resolved {
        if descriptor.id == "agy" && !agy_healthy(&path, &env).await {
            continue;
        }
        installed.push(json!({"id": descriptor.id, "name": descriptor.display_name}));
    }
    // Profiles are explicitly separate from installed CLIs. A saved profile
    // may intentionally launch a remote wrapper or a configured executable.
    let profiles = store
        .list_agent_profiles()
        .await
        .map_err(|_| HostError::state("Agent profile discovery failed."))?;
    let profiles = profiles.into_iter()
        .filter(|profile| agent_descriptor(&profile.agent_type).is_some())
        .map(|profile| json!({"id": profile.id, "name": profile.name, "agentType": profile.agent_type}))
        .collect::<Vec<_>>();
    Ok(json!({"installed": installed, "profiles": profiles}))
}

fn direct_digest(workspace: &str, agent: &str) -> String {
    hex::encode(Sha256::digest(
        serde_json::to_vec(&json!({
            "kind": "mobileInstalledAgentOpenV1", "workspaceId": workspace, "agentId": agent,
        }))
        .expect("serializable Agent launch identity"),
    ))
}

impl ServerActor {
    /// Query the existing durable receipt without launching, attaching or
    /// refreshing its retention. The authenticated caller must match exactly.
    pub(super) async fn read_mobile_agent_terminal_receipt(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let object = payload.as_object().ok_or_else(|| HostError::format("Agent receipt requires an object."))?;
        if object.keys().any(|key| !matches!(key.as_str(), "workspaceId" | "agentId" | "profileId" | "clientMutationId")) {
            return Err(HostError::format("Agent receipt accepts only catalog identities."));
        }
        let workspace = required_non_blank(payload, "workspaceId")?;
        let mutation = required_non_blank(payload, "clientMutationId")?;
        if mutation.len() > 128 {
            return Err(HostError::format("Agent receipt identity is too long."));
        }
        let (digest, profile) = match (payload.get("agentId"), payload.get("profileId")) {
            (Some(Value::String(_)), None) => {
                let id = required_non_blank(payload, "agentId")?;
                let descriptor = agent_descriptor(&id)
                    .filter(|descriptor| descriptor.id == id)
                    .ok_or_else(|| HostError::format("Unknown installed Agent identity."))?;
                (direct_digest(&workspace, descriptor.id), false)
            }
            (None, Some(Value::String(_))) => {
                let id = required_non_blank(payload, "profileId")?;
                (super::agent_profile_launch_requests::interactive_profile_open_digest(&workspace, &id), true)
            }
            _ => return Err(HostError::format("Select exactly one Agent or Profile.")),
        };
        let scope = self.agent_profile_launch_caller_scope(client_id)?;
        match self.runtime_store.read_agent_profile_launch_receipt(&scope, &workspace, &mutation, &digest)
            .await.map_err(|_| HostError::state("Agent receipt lookup failed."))? {
            Some(AgentProfileLaunchReceiptOutcome::Replay(result)) => {
                let tab = if profile { &result["tab"]["id"] } else { &result["tabId"] };
                let tab_id = tab.as_str().filter(|id| !id.is_empty()).ok_or_else(|| HostError::state("Invalid stored Agent receipt."))?;
                let agent_type = result["agentType"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| HostError::state("Invalid stored Agent receipt."))?;
                Ok(json!({"status":"found","tabId":tab_id,"agentType":agent_type}))
            }
            Some(AgentProfileLaunchReceiptOutcome::Conflict) => Err(HostError::state("Agent receipt identity conflicts with another launch.")),
            _ => Ok(json!({"status":"unknown"})),
        }
    }

    pub(super) async fn open_mobile_agent_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let object = payload
            .as_object()
            .ok_or_else(|| HostError::format("Agent open requires an object."))?;
        if object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "workspaceId" | "agentId" | "profileId" | "clientMutationId"
            )
        }) {
            return Err(HostError::format(
                "Agent open accepts only Host catalog identities, not commands or prompts.",
            ));
        }
        let workspace_id = required_non_blank(payload, "workspaceId")?;
        let mutation_id = required_non_blank(payload, "clientMutationId")?;
        if mutation_id.len() > 128 {
            return Err(HostError::format(
                "Agent open mutation identity is too long.",
            ));
        }
        match (payload.get("agentId"), payload.get("profileId")) {
            (None, Some(Value::String(_))) => {
                let result = self.open_agent_profile_terminal(client_id, payload).await?;
                let tab_id = result["tab"]["id"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Host returned no Agent tab identity."))?;
                let agent_type = result["agentType"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Host returned no Agent type."))?;
                return Ok(json!({"tabId": tab_id, "agentType": agent_type}));
            }
            (Some(Value::String(_)), None) => {}
            _ => {
                return Err(HostError::format(
                    "Select exactly one installed Agent or Profile.",
                ))
            }
        }
        let agent_id = required_non_blank(payload, "agentId")?;
        let descriptor = agent_descriptor(&agent_id)
            .filter(|descriptor| descriptor.id == agent_id)
            .ok_or_else(|| HostError::format("Unknown installed Agent identity."))?;
        if !self
            .mutation_queue
            .permits_workspace_execution(&self.runtime_store, &workspace_id, None)
            .await
        {
            return Err(HostError::state(
                "A runtime mutation is in progress for this execution scope.",
            ));
        }
        let scope = self.agent_profile_launch_caller_scope(client_id)?;
        let digest = direct_digest(&workspace_id, descriptor.id);
        match self
            .runtime_store
            .find_agent_profile_launch_receipt(&scope, &workspace_id, &mutation_id, &digest)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
        {
            Some(AgentProfileLaunchReceiptOutcome::Replay(result)) => return Ok(result),
            Some(AgentProfileLaunchReceiptOutcome::Conflict) => {
                return Err(HostError::state(
                    "Agent open retry identity conflicts with another launch.",
                ))
            }
            _ => {}
        }
        let workspace = self
            .runtime_store
            .find_workspace(&workspace_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .filter(|workspace| workspace.status == WorkspaceStatus::Active)
            .ok_or_else(|| HostError::state("Selected workspace is no longer active."))?;
        let env = terminal_environment().await;
        let overrides = read_desktop_overrides(&self.runtime_store).await?;
        let path =
            tokio::task::spawn_blocking(move || resolve_host_agent(descriptor, &env, &overrides))
                .await
                .map_err(|_| HostError::state("Agent executable discovery failed."))?
                .ok_or_else(|| {
                    HostError::state("Agent CLI is no longer installed. Refresh the menu.")
                })?;
        let executable_path = path
            .to_str()
            .ok_or_else(|| HostError::state("Agent executable path is not supported."))?
            .to_owned();
        let mut tab =
            crate::tab_record_factory::agent_tab_from_args(crate::cli::TerminalCreateAgentArgs {
                workspace_id: workspace.id.clone(),
                agent_id: descriptor.id.to_owned(),
                executable_path,
            })
            .map_err(HostError::format)?;
        super::agent_title_state::initialize(&mut tab, "");
        // Return only identity, not the resolved local executable path.
        let result = json!({"tabId": tab.id, "agentType": descriptor.id});
        match self
            .runtime_store
            .record_agent_profile_launch(
                &scope,
                &workspace_id,
                &mutation_id,
                &digest,
                &result,
                &tab,
            )
            .await
            .map_err(|error| HostError::state(error.to_string()))?
        {
            AgentProfileLaunchReceiptOutcome::Replay(result) => return Ok(result),
            AgentProfileLaunchReceiptOutcome::Conflict => {
                return Err(HostError::state(
                    "Agent open retry identity conflicts with another launch.",
                ))
            }
            AgentProfileLaunchReceiptOutcome::Created => {}
        }
        if let Err(error) = self.ensure_spawn_on_create_terminal(&tab).await {
            if let Err(cleanup_error) = WorkspaceTabStoreHandler::new(&self.runtime_store)
                .remove(&tab.id)
                .await
            {
                tracing::error!(tab_id = %tab.id, "failed to roll back installed Agent launch: {cleanup_error}");
            }
            self.terminate_sessions_for_tab(&tab.id).await;
            return Err(error);
        }
        self.broadcast_workspace_tabs_changed(Some(&workspace_id));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::server::actor_test_harness::{mobile_client, test_actor};
    use std::collections::HashMap;

    #[test]
    fn mobile_agent_terminal_only_resolves_known_executables_on_absolute_host_path() {
        let dir = tempfile::tempdir().unwrap();
        let descriptor = agent_descriptor("codex").unwrap();
        let binary = dir
            .path()
            .join(if cfg!(windows) { "codex.exe" } else { "codex" });
        std::fs::write(&binary, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let env = BTreeMap::from([
            ("PATH".to_owned(), dir.path().to_string_lossy().into_owned()),
            ("PATHEXT".to_owned(), ".EXE;.TXT".to_owned()),
        ]);
        // Windows PATHEXT may use a different letter case than the file name.
        assert_eq!(
            resolve_installed(descriptor, &env)
                .unwrap()
                .canonicalize()
                .unwrap(),
            binary.canonicalize().unwrap(),
        );
        assert!(resolve_installed(agent_descriptor("claude").unwrap(), &env).is_none());
        std::fs::remove_file(&binary).unwrap();
        assert!(resolve_installed(descriptor, &env).is_none());
        assert!(!runnable(Path::new("relative.exe")));
    }

    #[tokio::test]
    async fn mobile_agent_terminal_uses_local_desktop_overrides_without_exposing_paths() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let make = |name: &str| {
            let path = dir.path().join(if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.to_owned()
            });
            std::fs::write(&path, b"fixture").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
            path
        };
        let classic = make("classic-custom");
        let native = make("native-custom");
        let path_cli = make("codex");
        let env = BTreeMap::from([
            ("PATH".to_owned(), dir.path().to_string_lossy().into_owned()),
            ("PATHEXT".to_owned(), ".EXE".to_owned()),
        ]);
        let descriptor = agent_descriptor("codex").unwrap();
        for (edition, path) in [("classic", &classic), ("gpui", &native)] {
            let reply = publish_desktop_overrides(
                &store,
                &json!({"edition":edition,"paths":{"codex":path}}),
            )
            .await
            .unwrap();
            assert_eq!(reply, json!({"published":true,"count":1}));
            assert!(!reply.to_string().contains("custom"));
        }
        let overrides = read_desktop_overrides(&store).await.unwrap();
        assert_eq!(
            resolve_host_agent(descriptor, &env, &overrides),
            Some(classic.clone())
        );
        std::fs::remove_file(&classic).unwrap();
        assert_eq!(
            resolve_host_agent(descriptor, &env, &overrides),
            Some(native.clone())
        );
        std::fs::remove_file(&native).unwrap();
        assert!(
            resolve_host_agent(descriptor, &env, &overrides).is_none(),
            "do not silently fall back when explicit overrides are unavailable"
        );
        for invalid in [
            json!({"edition":"mobile","paths":{}}),
            json!({"edition":"classic","paths":{"unknown":path_cli}}),
            json!({"edition":"classic","paths":{"codex":"relative.exe"}}),
            json!({"edition":"classic","paths":{"codex":12}}),
        ] {
            assert!(publish_desktop_overrides(&store, &invalid).await.is_err());
        }
        for edition in ["classic", "gpui"] {
            publish_desktop_overrides(&store, &json!({"edition":edition,"paths":{}}))
                .await
                .unwrap();
        }
        let overrides = read_desktop_overrides(&store).await.unwrap();
        assert_eq!(
            resolve_host_agent(descriptor, &env, &overrides)
                .unwrap()
                .canonicalize()
                .unwrap(),
            path_cli.canonicalize().unwrap(),
        );
    }

    #[tokio::test]
    async fn mobile_agent_terminal_rejects_commands_and_replays_exact_receipt_without_respawn() {
        let dir = tempfile::tempdir().unwrap();
        let (handle, _) = ClientHandle::test_channels();
        let (other_handle, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, mobile_client(handle, "phone")), (2, mobile_client(other_handle, "another-phone"))]),
            HashMap::new(),
        )
        .await;
        let args = json!({"workspaceId": "workspace-1", "agentId": "codex", "clientMutationId": "launch-1"});
        for key in [
            "command",
            "executablePath",
            "prompt",
            "arguments",
            "profileId",
        ] {
            let mut invalid = args.clone();
            invalid[key] = json!("untrusted");
            assert!(actor.open_mobile_agent_terminal(1, &invalid).await.is_err());
        }
        let mut missing = args.clone();
        missing.as_object_mut().unwrap().remove("clientMutationId");
        assert!(actor.open_mobile_agent_terminal(1, &missing).await.is_err());
        let exe = std::env::current_exe().unwrap();
        let tab =
            crate::tab_record_factory::agent_tab_from_args(crate::cli::TerminalCreateAgentArgs {
                workspace_id: "workspace-1".into(),
                agent_id: "codex".into(),
                executable_path: exe.to_string_lossy().into_owned(),
            })
            .unwrap();
        assert_eq!(
            tab.payload["initialManagedAgentLaunch"]["arguments"],
            json!([])
        );
        assert!(tab.payload.get("initialPrompt").is_none());
        let result = json!({"tabId": tab.id, "agentType": "codex"});
        actor
            .runtime_store
            .record_agent_profile_launch(
                "mobile:phone",
                "workspace-1",
                "launch-1",
                &direct_digest("workspace-1", "codex"),
                &result,
                &tab,
            )
            .await
            .unwrap();
        assert_eq!(
            actor.open_mobile_agent_terminal(1, &args).await.unwrap(),
            result
        );
        let found = json!({"status":"found","tabId":tab.id,"agentType":"codex"});
        assert_eq!(actor.read_mobile_agent_terminal_receipt(1, &args).await.unwrap(), found);
        assert_eq!(actor.read_mobile_agent_terminal_receipt(2, &args).await.unwrap(), json!({"status":"unknown"}));
        let mut other_workspace = args.clone();
        other_workspace["workspaceId"] = json!("other-workspace");
        assert_eq!(actor.read_mobile_agent_terminal_receipt(1, &other_workspace).await.unwrap(), json!({"status":"unknown"}));
        let mut changed = args.clone();
        changed["agentId"] = json!("claude");
        assert!(actor.open_mobile_agent_terminal(1, &changed).await.is_err());
        assert!(actor.read_mobile_agent_terminal_receipt(1, &changed).await.is_err());
        let mut invalid = args.clone();
        invalid["command"] = json!("no");
        assert!(actor.read_mobile_agent_terminal_receipt(1, &invalid).await.is_err());

        let profile_tab = crate::tab_record_factory::agent_tab_from_args(crate::cli::TerminalCreateAgentArgs {
            workspace_id: "workspace-1".into(),
            agent_id: "codex".into(),
            executable_path: exe.to_string_lossy().into_owned(),
        }).unwrap();
        let profile_args = json!({"workspaceId":"workspace-1","profileId":"saved-profile","clientMutationId":"profile-1"});
        actor.runtime_store.record_agent_profile_launch(
            "mobile:phone", "workspace-1", "profile-1",
            &super::super::agent_profile_launch_requests::interactive_profile_open_digest("workspace-1", "saved-profile"),
            &json!({"tab":{"id":profile_tab.id,"payload":{"private":"never return"}},"agentType":"codex"}), &profile_tab,
        ).await.unwrap();
        assert_eq!(actor.read_mobile_agent_terminal_receipt(1, &profile_args).await.unwrap(), json!({"status":"found","tabId":profile_tab.id,"agentType":"codex"}));

        actor.runtime_store.remove_workspace_tab(&tab.id).await.unwrap();
        assert_eq!(actor.read_mobile_agent_terminal_receipt(1, &args).await.unwrap(), json!({"status":"unknown"}));
        assert!(actor.sessions.is_empty());
    }
}
