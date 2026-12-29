//! Human-owned CLI bridge for Classic/GPUI shared settings. Never starts
//! a Runtime Host and never prints whole configuration or secret material.
use serde_json::{json, Value};

use crate::cli::{DesktopSettingsAction, DesktopSettingsCommand};
use crate::runtime_host_client::RuntimeHostRpcClient;
use crate::{print_error, print_value, runtime_dir, USAGE_EXIT_CODE};

/// The CLI supports only a narrow Native pinned-tab readback; never emit a
/// WorkspaceTabRecord payload that may include Agent instructions or tokens.
fn native_pin_projection(record: &Value) -> Option<Value> {
    let id = record.get("id")?.as_str()?;
    let workspace_id = record.get("workspaceId")?.as_str()?;
    let updated_at = record.get("updatedAt")?.as_str()?;
    let payload = record.get("payload")?.as_object()?;
    let session = payload.get("terminalSessionId")?.as_str()?;
    if id.is_empty() || workspace_id.is_empty() || session.is_empty() || updated_at.is_empty() {
        return None;
    }
    Some(json!({
        "id": id,
        "workspaceId": workspace_id,
        "updatedAt": updated_at,
        "pinned": payload.get("pinned") == Some(&json!(true)),
        "terminalSessionId": session,
    }))
}

// The exact Hook CAS contract is compiled by both this CLI and the
// small isolated offline test harness; no duplicated production logic.
#[path = "agent_hook_cas_contract.rs"]
pub(crate) mod hook_cas_contract;
#[path = "desktop_runtime_quit.rs"]
mod runtime_quit;
#[path = "desktop_account_mobile.rs"]
mod account_mobile;
#[path = "desktop_remote_hosts.rs"]
mod remote_hosts;
#[path = "desktop_quota_settings.rs"]
mod quota_settings;
#[path = "desktop_skill_install.rs"]
mod skill_install;
#[path = "desktop_automations.rs"]
mod desktop_automations;
use hook_cas_contract::{
    native_agent_hook_cas_payload, native_agent_hook_cas_readback, native_agent_hooks_projection,
};

fn workspace_directory_projection(value: &Value) -> Option<Value> {
    let revision = value.get("revision")?.as_i64().filter(|revision| *revision >= 0)?;
    let directory = value.get("workspaceDirectory")?;
    if !directory.is_null() && !directory.as_str().is_some_and(|path| !path.trim().is_empty() && path.len() <= 4096 && !path.chars().any(char::is_control)) {
        return None;
    }
    Some(json!({"revision": revision, "workspaceDirectory": directory}))
}

fn workspace_directory_value(value: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(value).ok()?;
    match value {
        Value::Null => Some(Value::Null),
        Value::String(path) if path.len() <= 4096 && !path.chars().any(char::is_control) => {
            let trimmed = path.trim();
            Some(if trimmed.is_empty() { Value::Null } else { json!(trimmed) })
        }
        _ => None,
    }
}

async fn workspace_directory_command(client: &mut RuntimeHostRpcClient, action: &DesktopSettingsAction, output_json: bool) -> i32 {
    let (request, payload, expected) = match action {
        DesktopSettingsAction::WorkspaceDirectoryGet => ("runtimeSettings.get", json!({}), None),
        DesktopSettingsAction::WorkspaceDirectorySet { expected_revision, value } => {
            if *expected_revision < 0 || *expected_revision == i64::MAX {
                return print_error("Invalid runtime settings revision");
            }
            let Some(value) = workspace_directory_value(value) else {
                return print_error("Invalid workspace directory");
            };
            ("runtimeSettings.update", json!({"expectedRevision": expected_revision, "workspaceDirectory": value}), Some((*expected_revision + 1, value)))
        }
        _ => unreachable!("not a workspace directory command"),
    };
    let result = client.request_value(request, &payload).await.ok().and_then(|value| workspace_directory_projection(&value));
    let Some(result) = result else { return print_error("Workspace directory unavailable or changed; refresh and retry"); };
    if let Some((revision, value)) = expected {
        if result["revision"] != revision || result["workspaceDirectory"] != value {
            return print_error("Workspace directory write not confirmed; refresh and retry");
        }
    }
    print_value(&result, output_json, "Workspace directory ready");
    0
}

pub async fn run(command: DesktopSettingsCommand) -> i32 {
    if !command.no_start {
        eprintln!("Shared settings require --no-start and an existing Runtime Host");
        return USAGE_EXIT_CODE;
    }
    let runtime_path = runtime_dir(&command.runtime);
    if let DesktopSettingsAction::RuntimeQuit { force_instance } = &command.action {
        let result = runtime_quit::prepare(&runtime_path, force_instance.as_deref()).await;
        print_value(&result, command.output.json, "Desktop Runtime quit result");
        return 0;
    }
    // Desktop lifecycle controls must use the same authenticated human role as Classic.
    // The CLI role can be resolved as a managed agent for managed runs.
    let human_control=matches!(&command.action,DesktopSettingsAction::Automations{operation,..}
        if matches!(operation.as_str(),"cancelRun"|"resumeWaiting"|"extendWaiting"|"pauseCancel"|"pause"|"agentPolicy"|"projectPolicy"|"saveAgentPolicy"|"saveProjectPolicy"))
        || matches!(&command.action, DesktopSettingsAction::MobileLanguageApproval { .. });
    let connection=if human_control{RuntimeHostRpcClient::connect_native_ui_app(&runtime_path).await}
        else{RuntimeHostRpcClient::connect(&runtime_path).await};
    let Some(mut client) = (match connection {
        Ok(client) => client,
        Err(error) => return print_error(error),
    }) else {
        return print_error("Existing Alera Runtime Host is not running");
    };
    if matches!(&command.action,DesktopSettingsAction::ShellEnvironmentReload){
        if cfg!(windows){
            print_value(&json!({"supported":false,"pathEntryCount":0,"variableCount":0}),command.output.json,"Login shell reload is not supported on Windows");
            return 0;
        }
        return match client.request_value_with_deadline("shellEnvironment.reload",&json!({}),30_000).await{
            Ok(data)=>{
                match (data["pathEntryCount"].as_u64(),data["variableCount"].as_u64()){
                    (Some(path_count),Some(variable_count))=>{
                        print_value(&json!({"supported":true,"pathEntryCount":path_count,"variableCount":variable_count}),command.output.json,"Host shell environment reload completed");
                        0
                    }
                    _=>print_error("Invalid shell environment reload result"),
                }
            }
            Err(_)=>print_error("Host shell environment reload not confirmed"),
        };
    }
    if let DesktopSettingsAction::MobileLanguageApproval { operation } = &command.action {
        use alera_core::language_navigation::approval::{DesktopApprovalEdit, DesktopApprovalSnapshot, WorkspaceRequest};
        use std::io::Read;
        let mut input = String::new();
        if std::io::stdin().lock().take(16385).read_to_string(&mut input).is_err() || input.len() > 16384 {
            return print_error("Invalid local language approval input");
        }
        let result: anyhow::Result<Value> = async {
            match operation.as_str() {
                "snapshot" => {
                    let request: WorkspaceRequest = serde_json::from_str(&input)?;
                    request.validate()?;
                    let reply = client.request_value_with_deadline("languageNavigation.local.snapshot", &serde_json::to_value(&request)?, 25_000).await?;
                    let snapshot: DesktopApprovalSnapshot = serde_json::from_value(reply)?;
                    snapshot.validate(&request.workspace_id)?;
                    Ok(serde_json::to_value(snapshot)?)
                }
                "review" | "apply" => {
                    let apply = operation == "apply";
                    let request: DesktopApprovalEdit = serde_json::from_str(&input)?;
                    request.validate(apply)?;
                    let route = if apply { "languageNavigation.local.apply" } else { "languageNavigation.local.review" };
                    let reply = client.request_value_with_deadline(route, &serde_json::to_value(&request)?, 25_000).await?;
                    if apply {
                        let receipt: DesktopApprovalSnapshot = serde_json::from_value(reply)?;
                        request.validate_receipt(&receipt)?;
                        Ok(serde_json::to_value(receipt)?)
                    } else {
                        let review: DesktopApprovalEdit = serde_json::from_value(reply)?;
                        review.validate_review(&request)?;
                        Ok(serde_json::to_value(review)?)
                    }
                }
                _ => anyhow::bail!("Unknown local language approval operation"),
            }
        }.await;
        return match result {
            Ok(value) => { print_value(&value,command.output.json,"Local language approval ready"); 0 }
            Err(_) => print_error("Local language approval not confirmed; refresh and review again"),
        };
    }
    if let DesktopSettingsAction::Automations { operation,id,revision,updated,include_trashed } = &command.action {
        return match desktop_automations::run(&mut client,operation,id.as_deref(),*revision,updated.as_deref(),*include_trashed).await {
            Ok(value)=>{print_value(&value,command.output.json,"Automation data ready");0},
            Err(error)=>print_error(error),
        };
    }
    if let DesktopSettingsAction::SkillInstall { skill, runner } = &command.action {
        return match skill_install::run(&mut client,skill,runner).await {
            Ok(value)=>{print_value(&value,command.output.json,"Skill installation finished; inspect result");0},
            Err(error)=>print_error(error),
        };
    }
    if let DesktopSettingsAction::QuotaSettings { edit } = &command.action {
        return match quota_settings::run(&mut client,*edit).await {
            Ok(value)=>{print_value(&value,command.output.json,"Quota settings ready");0},
            Err(error)=>print_error(error),
        };
    }
    if let DesktopSettingsAction::RemoteHosts { operation } = &command.action {
        return match remote_hosts::run(&mut client,operation).await {
            Ok(value)=>{print_value(&value,command.output.json,"Remote hosts ready");0},
            Err(error)=>print_error(error),
        };
    }
    if let DesktopSettingsAction::MobilePairingCreate {expected,name,endpoint,minutes} = &command.action {
        use std::io::IsTerminal;
        if !command.output.json || std::io::stdout().is_terminal() {
            return print_error("Pairing creation requires a private desktop JSON pipe");
        }
        return match account_mobile::pairing_create(&mut client,expected,name.as_deref(),endpoint.as_deref(),*minutes).await {
            Ok(value) => { print_value(&value,true,""); 0 },
            Err(error) => print_error(error),
        };
    }
    let local_mobile = match &command.action {
        DesktopSettingsAction::AccountStatus => Some(account_mobile::account_status(&mut client).await),
        DesktopSettingsAction::MobileStatus => Some(account_mobile::read_mobile(&mut client).await),
        DesktopSettingsAction::MobileGatewaySet { expected, enabled } => Some(account_mobile::toggle_gateway(&mut client, expected, *enabled).await),
        DesktopSettingsAction::MobileGatewayConfigure {expected,mode,host,port,netbird} => Some(account_mobile::configure_gateway(&mut client,expected,mode,host.as_deref(),*port,netbird).await),
        DesktopSettingsAction::MobileDeviceAction { action, id, name } => Some(account_mobile::device_action(&mut client, action, id, name.as_deref()).await),
        _ => None,
    };
    if let Some(result) = local_mobile {
        return match result {
            Ok(value) => { print_value(&value, command.output.json, "Local account/mobile settings ready"); 0 },
            Err(error) => print_error(error),
        };
    }
    if let DesktopSettingsAction::AutoArchiveIdle { expected_days, workspace_ids } = &command.action {
        let ids: Vec<String> = match serde_json::from_str(workspace_ids) {
            Ok(ids) => ids,
            Err(_) => return print_error("Invalid idle archive candidate list"),
        };
        if !(1..=36_500).contains(expected_days) || ids.len() > 32 || ids.iter().any(|id| id.is_empty() || id.len() > 128 || id.chars().any(char::is_control)) {
            return print_error("Invalid idle archive candidates");
        }
        let response = match client.request_value("workspace.autoArchiveIdle", &json!({"expectedDays":expected_days,"workspaceIds":ids})).await {
            Ok(value) => value,
            Err(_) => return print_error("Idle archive unavailable"),
        };
        let Some(archived) = response["archivedWorkspaceIds"].as_array() else { return print_error("Invalid idle archive response"); };
        if archived.len() > ids.len() || archived.iter().any(|id| !id.as_str().is_some_and(|id| ids.iter().any(|requested| requested == id))) {
            return print_error("Invalid idle archive response");
        }
        print_value(&json!({"archivedWorkspaceIds":archived}), command.output.json, "Idle archive complete");
        return 0;
    }
    if matches!(&command.action, DesktopSettingsAction::WorkspaceDirectoryGet | DesktopSettingsAction::WorkspaceDirectorySet { .. }) {
        return workspace_directory_command(&mut client, &command.action, command.output.json).await;
    }
    if matches!(
        &command.action,
        DesktopSettingsAction::SidebarOrderGet
            | DesktopSettingsAction::SidebarSortSet { .. }
            | DesktopSettingsAction::SidebarOrderMove { .. }
    ) {
        return crate::sidebar_order_commands::run(
            &mut client,
            &command.action,
            command.output.json,
        )
        .await;
    }
    let (request, payload) = match command.action {
        DesktopSettingsAction::SidebarOrderGet
        | DesktopSettingsAction::SidebarSortSet { .. }
        | DesktopSettingsAction::SidebarOrderMove { .. } => unreachable!("handled above"),
        DesktopSettingsAction::WorkspaceDirectoryGet | DesktopSettingsAction::WorkspaceDirectorySet { .. } | DesktopSettingsAction::ShellEnvironmentReload => unreachable!("handled above"),
        DesktopSettingsAction::RuntimeQuit { .. } | DesktopSettingsAction::AutoArchiveIdle { .. }
        | DesktopSettingsAction::AccountStatus | DesktopSettingsAction::MobileStatus
        | DesktopSettingsAction::MobileGatewaySet { .. } | DesktopSettingsAction::MobileDeviceAction { .. }
        | DesktopSettingsAction::MobileGatewayConfigure { .. } | DesktopSettingsAction::MobilePairingCreate { .. }
        | DesktopSettingsAction::RemoteHosts { .. } | DesktopSettingsAction::QuotaSettings { .. }
        | DesktopSettingsAction::SkillInstall { .. } | DesktopSettingsAction::Automations { .. }
        | DesktopSettingsAction::MobileLanguageApproval { .. } => unreachable!("handled above"),
        DesktopSettingsAction::Get => ("desktopSettings.get", json!({})),
        DesktopSettingsAction::PrivateCloudGet => ("privateCloud.status", json!({})),
        DesktopSettingsAction::PrivateCloudSetOrigin { origin } => ("privateCloud.setOrigin", json!({"origin":origin})),
        DesktopSettingsAction::PrivateCloudSetEnabled { expected_origin, enabled } => ("privateCloud.setEnabled", json!({"expectedOrigin":expected_origin,"enabled":enabled})),
        DesktopSettingsAction::PrivateCloudSignIn { provider } => ("account.signIn.start", json!({"provider":provider})),
        DesktopSettingsAction::PrivateCloudSignInLocal { stdin } => {
            use std::io::Read;
            if !stdin {
                return print_error("Local sign-in credentials must be supplied on stdin");
            }
            let mut input = String::new();
            if std::io::stdin().lock().take(8193).read_to_string(&mut input).is_err() || input.len() > 8192 {
                return print_error("Invalid local sign-in input");
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Credentials {
                expected_origin: String,
                login: String,
                password: String,
            }
            let credentials: Credentials = match serde_json::from_str(&input) {
                Ok(value) => value,
                Err(_) => return print_error("Invalid local sign-in input"),
            };
            ("account.signIn.local", json!({
                "expectedOrigin":credentials.expected_origin,
                "login":credentials.login,
                "password":credentials.password,
            }))
        }
        DesktopSettingsAction::PrivateCloudPreferences { action, stdin } => {
            use std::io::Read;
            if !stdin { return print_error("Preference request requires stdin"); }
            let mut input=String::new();
            if std::io::stdin().lock().take(16385).read_to_string(&mut input).is_err() || input.len()>16384 {
                return print_error("Invalid preference request");
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all="camelCase",deny_unknown_fields)]
            struct Request {
                account_id:String,
                expected_origin:String,
                operation:Value,
            }
            let request:Request=match serde_json::from_str(&input) {
                Ok(value)=>value,
                Err(_)=>return print_error("Invalid preference request"),
            };
            if request.account_id.is_empty() || request.account_id.len()>256
                || request.expected_origin.is_empty() || request.expected_origin.len()>2048
                || !request.operation.is_object() {
                return print_error("Invalid preference request");
            }
            let payload=json!({"accountId":request.account_id,"expectedOrigin":request.expected_origin,"operation":request.operation});
            if let Some(action)=action.strip_prefix("bots-") {
                return crate::lead_settings_commands::run(&mut client,action,&payload).await;
            }
            let route=match action.as_str(){
                "review"=>"configuration.cloud.nativeReview",
                "history"=>"configuration.cloud.nativeHistory",
                "apply"=>"configuration.cloud.nativeApply",
                "retry"=>"configuration.cloud.nativeRetry",
                _=>return print_error("Unsupported preference action"),
            };
            (route,payload)
        }
        DesktopSettingsAction::PrivateCloudSignOut => ("account.signOut", json!({})),
        DesktopSettingsAction::PrivateCloudCancelSignIn => ("account.signIn.cancel", json!({})),
        DesktopSettingsAction::AgentHooksGet => ("runtimeSettings.get", json!({})),
        DesktopSettingsAction::AgentHooksCas {
            agent_id,
            expected_revision,
            expected_enabled,
            enabled,
        } => {
            // Read only from the already authenticated, existing Host.
            // On failure never retry blindly or manufacture a revision.
            let current = match client
                .request_value("runtimeSettings.get", &json!({}))
                .await
            {
                Ok(snapshot) => snapshot,
                Err(_) => return print_error("Host Hook settings unavailable"),
            };
            match native_agent_hook_cas_payload(
                &current,
                &agent_id,
                expected_revision,
                expected_enabled,
                enabled,
            ) {
                Ok(Some(payload)) => ("runtimeSettings.update", payload),
                Ok(None) => {
                    let safe = match native_agent_hooks_projection(&current) {
                        Ok(projection) => projection,
                        Err(error) => return print_error(error),
                    };
                    print_value(&safe, command.output.json, "Agent Hook already matches");
                    return 0;
                }
                Err(error) => return print_error(error),
            }
        }
        DesktopSettingsAction::FavoritesGet { root_path } => {
            ("gitFavorites.forWorkspace", json!({"rootPath":root_path}))
        }
        DesktopSettingsAction::FavoritesSeed {
            root_path,
            branches,
        } => {
            let branches: Vec<String> = match serde_json::from_str::<Vec<String>>(&branches) {
                Ok(v) if v.len() <= 80 => v,
                _ => {
                    return print_error("favorites seed requires JSON array of at most 80 branches")
                }
            };
            (
                "gitFavorites.seedNative",
                json!({"rootPath":root_path,"branches":branches}),
            )
        }
        DesktopSettingsAction::FavoritesSet {
            root_path,
            expected,
            value,
        } => {
            let expected: Vec<String> = match serde_json::from_str::<Vec<String>>(&expected) {
                Ok(v) if v.len() <= 80 => v,
                _ => {
                    return print_error(
                        "favorites expected must be a JSON array of at most 80 branches",
                    )
                }
            };
            let value: Vec<String> = match serde_json::from_str::<Vec<String>>(&value) {
                Ok(v) if v.len() <= 80 => v,
                _ => {
                    return print_error(
                        "favorites value must be a JSON array of at most 80 branches",
                    )
                }
            };
            (
                "gitFavorites.casForWorkspace",
                json!({"rootPath":root_path,"expected":expected,"value":value}),
            )
        }
        DesktopSettingsAction::FavoritesScopedGet{root_path,directory}=>(
            "gitFavorites.forDirectory",json!({"rootPath":root_path,"directory":directory})
        ),
        DesktopSettingsAction::FavoritesScopedSet{root_path,directory,expected_scope,expected,value}=>{
            let expected=match serde_json::from_str::<Vec<String>>(&expected){
                Ok(v) if v.len()<=80=>v,
                _=>return print_error("favorites expected must be a JSON array of at most 80 branches"),
            };
            let value=match serde_json::from_str::<Vec<String>>(&value){
                Ok(v) if v.len()<=80=>v,
                _=>return print_error("favorites value must be a JSON array of at most 80 branches"),
            };
            ("gitFavorites.casForDirectory",json!({"rootPath":root_path,"directory":directory,"expectedScopeKey":expected_scope,"expected":expected,"value":value}))
        }
        DesktopSettingsAction::PublishAgentExecutables { stdin } => {
            use std::io::Read;
            if !stdin {
                return print_error("Agent executable publication requires --stdin");
            }
            let mut input = String::new();
            if std::io::stdin().lock().take(65537).read_to_string(&mut input).is_err()
                || input.len() > 65536
            {
                return print_error("Invalid Agent executable override map");
            }
            let paths: Value = match serde_json::from_str(&input) {
                Ok(value) if Value::is_object(&value) => value,
                _ => return print_error("Invalid Agent executable override map"),
            };
            ("desktopAgentExecutables.publish", json!({"edition":"gpui","paths":paths}))
        }
        DesktopSettingsAction::MigrateProfile { profile_id } => (
            "desktopSettings.seedNativeProfile",
            json!({"profileId":profile_id}),
        ),
        DesktopSettingsAction::MigrateExplorer {
            show_hidden,
            show_ignored,
        } => (
            "desktopSettings.seedExplorer",
            json!({"showHidden":show_hidden,"showIgnored":show_ignored}),
        ),
        DesktopSettingsAction::MigrateTwoRow { enabled } => (
            "desktopSettings.seedLocal",
            json!({"values":{"editor.twoRowTabs":enabled}}),
        ),
        DesktopSettingsAction::PinList { workspace_id, include_titles, include_title_generation } => {
            ("tab.pin.list", json!({"workspaceId": workspace_id, "includeTitles": include_titles,
                "includeTitleGeneration": include_title_generation}))
        }
        DesktopSettingsAction::TitleGenerate { workspace_id, id, terminal_session_id, expected_title_guard } => {
            if [&workspace_id, &id, &terminal_session_id].iter().any(|value|
                value.is_empty() || value.len() > 256 || value.chars().any(char::is_control))
                || expected_title_guard.len() != 64 || !expected_title_guard.bytes().all(|b| b.is_ascii_hexdigit()) {
                return print_error("Invalid Host Agent title target");
            }
            ("tab.title.generate", json!({"workspaceId": workspace_id, "id": id,
                "terminalSessionId": terminal_session_id, "expectedTitleGuard": expected_title_guard}))
        }
        DesktopSettingsAction::TitleAutomatic { id } => {
            if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
                return print_error("Invalid Host Tab identity");
            }
            ("tab.useAutomaticTitle", json!({"id": id}))
        }
        DesktopSettingsAction::TitleSet { workspace_id, id, expected_updated_at, expected_terminal_session_id, stdin } => {
            use std::io::Read;
            if !stdin || [&workspace_id, &id, &expected_terminal_session_id].iter().any(|value|
                value.is_empty() || value.len() > 256 || value.chars().any(char::is_control))
                || chrono::DateTime::parse_from_rfc3339(&expected_updated_at).is_err() {
                return print_error("Invalid Host Tab title identity or revision");
            }
            let mut input = String::new();
            if std::io::stdin().lock().take(8193).read_to_string(&mut input).is_err() || input.len() > 8192 {
                return print_error("Invalid Host Tab title input");
            }
            let titles: Value = match serde_json::from_str(&input) {
                Ok(value) => value,
                Err(_) => return print_error("Invalid Host Tab title input"),
            };
            let valid_title = |value: &str| !value.trim().is_empty() && value.len() <= 512
                && !value.chars().any(char::is_control);
            let Some(expected_title) = titles.get("expectedTitle").and_then(Value::as_str).filter(|value| valid_title(value)) else {
                return print_error("Invalid Host Tab expected title");
            };
            let Some(title) = titles.get("title").and_then(Value::as_str).filter(|value| valid_title(value)) else {
                return print_error("Invalid Host Tab title");
            };
            ("tab.title.cas", json!({"workspaceId": workspace_id, "id": id,
                "expectedUpdatedAt": expected_updated_at,
                "expectedTerminalSessionId": expected_terminal_session_id, "expectedTitle": expected_title, "title": title}))
        }
        DesktopSettingsAction::PinSet {
            workspace_id,
            id,
            expected_updated_at,
            expected_pinned,
            pinned,
            expected_terminal_session_id,
        } => {
            if workspace_id.is_empty()
                || workspace_id.len() > 256
                || id.is_empty()
                || id.len() > 256
                || expected_terminal_session_id.is_empty()
                || expected_terminal_session_id.len() > 256
                || chrono::DateTime::parse_from_rfc3339(&expected_updated_at).is_err()
            {
                return print_error("Invalid Host Tab pin identity or revision");
            }
            (
                "tab.pin.cas",
                json!({
                    "workspaceId": workspace_id,
                    "id": id,
                    "expectedUpdatedAt": expected_updated_at,
                    "expectedPinned": expected_pinned,
                    "pinned": pinned,
                    "expectedTerminalSessionId": expected_terminal_session_id
                }),
            )
        }
        DesktopSettingsAction::Set {
            path,
            expected,
            value,
        } => {
            // Destructive confirmation switches and auto-archiving are
            // explicitly user-facing Classic Settings controls, not
            // available for arbitrary Agent-executable CLI mutation.
            if !alera_core::desktop_settings_contract::cli_writable(&path) {
                return print_error("Unsupported shared desktop setting path");
            }
            let expected: Value = match serde_json::from_str(&expected) {
                Ok(v) => v,
                Err(_) => return print_error("expected must be valid JSON"),
            };
            let value: Value = match serde_json::from_str(&value) {
                Ok(v) => v,
                Err(_) => return print_error("value must be valid JSON"),
            };
            // Validate both CAS values; only specifically reviewed structured
            // preferences are accepted by the shared contract.
            if !alera_core::desktop_settings_contract::cli_set_value_allowed(&path, &expected)
                || !alera_core::desktop_settings_contract::cli_set_value_allowed(&path, &value)
            {
                return print_error("Unsupported or invalid shared setting value (including oversized keyboard bindings)");
            }
            (
                "desktopSettings.compareAndSet",
                json!({"path":path,"expectedValue":expected,"value":value}),
            )
        }
    };
    let reply=if request.starts_with("configuration.cloud.native") {
        client.request_value_with_deadline(request,&payload,65_000).await
    } else if request=="account.signIn.local" {
        client.request_value_with_deadline(request,&payload,23_000).await
    } else {
        client.request_value(request,&payload).await
    };
    match reply {
        Ok(data) => {
            // The Host's CAS response is a complete Tab for Classic. The
            // CLI is Native's low-trust readback, so never print its payload.
            let safe = if request == "runtimeSettings.get" {
                match native_agent_hooks_projection(&data) {
                    Ok(projection) => projection,
                    Err(error) => return print_error(error),
                }
            } else if request == "runtimeSettings.update" {
                match native_agent_hook_cas_readback(&data, &payload) {
                    Ok(projection) => projection,
                    Err(error) => return print_error(error),
                }
            } else if request == "desktopAgentExecutables.publish" {
                if data["published"] != true || data["count"].as_u64().is_none() {
                    return print_error("Agent executable publication not confirmed");
                }
                json!({"published":true,"count":data["count"]})
            } else if request == "tab.useAutomaticTitle" {
                json!({"id": data["id"]})
            } else if request == "tab.pin.cas" {
                match native_pin_projection(&data) {
                    Some(projection) => projection,
                    None => return print_error("Invalid Host Tab pin readback"),
                }
            } else {
                data
            };
            print_value(&safe, command.output.json, "Shared desktop settings ready");
            0
        }
        Err(_) if request == "tab.title.generate" => {
            print_error("Host title generation rejected; check AI Assist settings and refresh")
        }
        Err(_) if request == "tab.title.cas" => {
            print_error("Host title rejected; refresh and retry")
        }
        Err(error) if request == "runtimeSettings.update" => {
            // Do not print a full Host Settings diagnostic or retry after
            // conflict; the UI must fetch fresh Host truth before another CAS.
            let _ = error;
            print_error("Host Hook CAS rejected; refresh and retry")
        }
        Err(_) if request.starts_with("configuration.cloud.native") || request=="account.signIn.local" => {
            print_error("Private cloud operation failed; refresh or review again")
        }
        Err(error) => print_error(error),
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use serde_json::json;

    #[test]
    fn workspace_directory_projection_and_value_match_classic() {
        let snapshot = super::workspace_directory_projection(&json!({
            "revision": 42, "workspaceDirectory": "D:\\Workspaces",
            "aiTextGeneration": {"token": "not for desktop output"}
        })).unwrap();
        assert_eq!(snapshot, json!({"revision": 42, "workspaceDirectory": "D:\\Workspaces"}));
        assert_eq!(super::workspace_directory_value("\"  \"").unwrap(), json!(null));
        assert_eq!(super::workspace_directory_value("null").unwrap(), json!(null));
        assert_eq!(super::workspace_directory_value("\" D:\\\\Workspaces \"").unwrap(), json!("D:\\Workspaces"));
        assert!(super::workspace_directory_value("\"a\\nb\"").is_none());
        assert!(super::workspace_directory_value("true").is_none());
        assert!(super::workspace_directory_projection(&json!({"revision": 1})).is_none());
    }

    #[test]
    fn native_cli_pin_projection_never_exposes_agent_or_transfer_payload() {
        let full = json!({
            "id": "tab-1",
            "workspaceId": "workspace-1",
            "updatedAt": "2026-11-09T14:00:00.001Z",
            "title": "Agent",
            "payload": {
                "terminalSessionId": "session-1",
                "pinned": true,
                "initialCommand": "sensitive instruction",
                "lastTerminalTabTransfer": {"token": "not-for-cli"},
            }
        });
        let projected = super::native_pin_projection(&full).unwrap();
        assert_eq!(projected.as_object().unwrap().len(), 5);
        assert_eq!(projected["pinned"], true);
        assert!(!projected.to_string().contains("sensitive"));
        assert!(!projected.to_string().contains("not-for-cli"));
        assert!(super::native_pin_projection(&json!({
            "id": "tab-1", "workspaceId": "workspace-1", "updatedAt": "now",
            "payload": {"pinned": true}
        }))
        .is_none());
    }

    #[test]
    fn agent_hook_readback_is_boolean_only_and_never_leaks_runtime_secrets() {
        let host = json!({
            "revision": 19,
            "agentStatusHooks": {"codex": true, "claude": false, "grok": true},
            "aiAssist": {"apiKey":"VERY_SECRET", "prompt":"Do not disclose"},
            "agentQuotas": {"tokens":"PRIVATE"},
            "automation": {"privateKey":"BAD"}
        });
        let projected = super::native_agent_hooks_projection(&host).unwrap();
        assert_eq!(projected["kind"], "agentHookSettings");
        assert_eq!(projected["revision"], 19);
        assert_eq!(projected["agentStatusHooks"]["codex"], true);
        assert_eq!(projected["agentStatusHooks"]["claude"], false);
        assert_eq!(projected.as_object().unwrap().len(), 3);
        let text = projected.to_string();
        for secret in ["VERY_SECRET", "Do not disclose", "PRIVATE", "BAD", "apiKey"] {
            assert!(!text.contains(secret));
        }
        assert!(super::native_agent_hooks_projection(&json!({"revision":19})).is_err());
        assert!(super::native_agent_hooks_projection(&json!({
            "agentStatusHooks":{"codex":true}
        }))
        .is_err());
        assert!(super::native_agent_hooks_projection(&json!({
            "revision":19, "agentStatusHooks": {"codex": "yes"}
        }))
        .is_err());
        assert!(super::native_agent_hooks_projection(&json!({
            "revision":19, "agentStatusHooks": {"bad\nname": true}
        }))
        .is_err());
    }

    #[test]
    fn agent_hook_readback_cli_requires_no_start_and_cannot_mutate_host() {
        let command = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "agent-hooks-get",
        ])
        .unwrap();
        assert!(matches!(
            command.command,
            crate::cli::Command::Settings(crate::cli::DesktopSettingsCommand {
                no_start: true,
                action: crate::cli::DesktopSettingsAction::AgentHooksGet,
                ..
            })
        ));
    }

    #[test]
    fn agent_hook_cas_only_mutates_one_switch_and_requires_exact_host_revision() {
        let host = json!({
            "revision": 7,
            "agentStatusHooks": {"codex": false, "claude": true},
            "aiTextGeneration": {"apiKey":"HIDDEN", "prompt":"PRIVATE"},
            "agentQuotas": {"clientSecret":"SECRET"},
        });
        let payload = super::native_agent_hook_cas_payload(&host, "codex", 7, false, true)
            .unwrap()
            .expect("changed Hook must write");
        assert_eq!(
            payload,
            json!({
                "expectedRevision": 7,
                "agentStatusHooks": {"codex": true, "claude": true}
            })
        );
        let text = payload.to_string();
        for secret in ["HIDDEN", "PRIVATE", "SECRET"] {
            assert!(!text.contains(secret));
        }
        assert!(super::native_agent_hook_cas_payload(&host, "codex", 6, false, true).is_err());
        assert!(super::native_agent_hook_cas_payload(&host, "codex", 7, true, false).is_err());
        assert!(super::native_agent_hook_cas_payload(&host, "bad\nagent", 7, false, true).is_err());
        assert!(super::native_agent_hook_cas_payload(&host, "codex", -1, false, true).is_err());
        assert!(
            super::native_agent_hook_cas_payload(&host, "claude", 7, true, true)
                .unwrap()
                .is_none(),
            "no-op cannot create an extra Host update revision"
        );
        assert!(
            super::native_agent_hook_cas_payload(
                &json!({"agentStatusHooks":{"codex":false}}),
                "codex",
                0,
                false,
                true
            )
            .is_err(),
            "no Host revision means no CAS"
        );
    }

    #[test]
    fn agent_hook_cas_cli_requires_observed_value_and_revision() {
        let parsed = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "agent-hooks-cas",
            "--agent-id",
            "codex",
            "--expected-revision",
            "7",
            "--expected-enabled",
            "false",
            "--enabled",
            "true",
        ])
        .unwrap();
        assert!(matches!(
            parsed.command,
            crate::cli::Command::Settings(crate::cli::DesktopSettingsCommand {
                no_start: true,
                action: crate::cli::DesktopSettingsAction::AgentHooksCas {
                    expected_revision: 7,
                    expected_enabled: false,
                    enabled: true,
                    ..
                },
                ..
            })
        ));
        assert!(
            crate::cli::Cli::try_parse_from([
                "alera",
                "settings",
                "--no-start",
                "agent-hooks-cas",
                "--agent-id",
                "codex",
                "--enabled",
                "true"
            ])
            .is_err(),
            "blind Hook updates must be impossible from CLI"
        );
    }

    #[test]
    fn cli_requires_explicit_no_start_and_typed_json() {
        let parsed = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "set",
            "--path",
            "general.language",
            "--expected",
            "\"system\"",
            "--value",
            "\"traditionalChinese\"",
        ])
        .unwrap();
        assert!(matches!(parsed.command, crate::cli::Command::Settings(_)));
        let rejected = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "migrate-profile",
            "--profile-id",
            "prof_alpha",
        ])
        .unwrap();
        assert!(matches!(rejected.command, crate::cli::Command::Settings(_)));
        let explorer = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "migrate-explorer",
            "--show-hidden",
            "true",
            "--show-ignored",
            "false",
        ])
        .unwrap();
        assert!(matches!(
            explorer.command,
            crate::cli::Command::Settings(crate::cli::DesktopSettingsCommand {
                action: crate::cli::DesktopSettingsAction::MigrateExplorer {
                    show_hidden: true,
                    show_ignored: false,
                },
                ..
            })
        ));
        let two_row = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "migrate-two-row",
            "--enabled",
            "true",
        ])
        .unwrap();
        assert!(matches!(
            two_row.command,
            crate::cli::Command::Settings(crate::cli::DesktopSettingsCommand {
                action: crate::cli::DesktopSettingsAction::MigrateTwoRow { enabled: true },
                ..
            })
        ));
        let pin_list = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "pin-list",
            "--workspace-id",
            "ws-1",
        ])
        .unwrap();
        assert!(matches!(
            pin_list.command,
            crate::cli::Command::Settings(crate::cli::DesktopSettingsCommand {
                action: crate::cli::DesktopSettingsAction::PinList { .. },
                no_start: true,
                ..
            })
        ));
        let pin_set = crate::cli::Cli::try_parse_from([
            "alera",
            "settings",
            "--no-start",
            "--json",
            "pin-set",
            "--workspace-id",
            "ws-1",
            "--id",
            "tab-1",
            "--expected-updated-at",
            "2026-11-09T14:00:00.000Z",
            "--expected-pinned",
            "false",
            "--pinned",
            "true",
            "--expected-terminal-session-id",
            "pty-1",
        ])
        .unwrap();
        assert!(matches!(
            pin_set.command,
            crate::cli::Command::Settings(crate::cli::DesktopSettingsCommand {
                action: crate::cli::DesktopSettingsAction::PinSet { pinned: true, .. },
                no_start: true,
                ..
            })
        ));
        assert!(
            crate::cli::Cli::try_parse_from([
                "alera",
                "settings",
                "--no-start",
                "pin-set",
                "--workspace-id",
                "ws-1",
                "--id",
                "tab-1",
                "--expected-updated-at",
                "2026-11-09T14:00:00.000Z",
                "--expected-pinned",
                "false",
                "--pinned",
                "true",
            ])
            .is_err(),
            "pin CAS must have an exact Host session guard"
        );
        for verb in ["favorites-get", "favorites-seed", "favorites-set"] {
            let mut arguments = vec![
                "alera",
                "settings",
                "--no-start",
                "--json",
                verb,
                "--root-path",
                "C:/repo",
            ];
            if verb == "favorites-seed" {
                arguments.extend(["--branches", "[]"]);
            }
            if verb == "favorites-set" {
                arguments.extend(["--expected", "[]", "--value", "[\"main\"]"]);
            }
            assert!(
                crate::cli::Cli::try_parse_from(arguments).is_ok(),
                "cannot parse {verb}"
            );
        }
    }
}
