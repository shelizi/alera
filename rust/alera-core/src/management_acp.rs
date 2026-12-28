//! Protocol v1 boundary for the global management agent.
//! No PTY, shell fallback, automatic install, or implicit permission grant.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub const ACP_VERSION: u64 = 1;
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub const MAX_PROMPT_BYTES: usize = 64 * 1024;
/// Prompts can carry pictures; nothing an Agent sends may be this large.
pub const MAX_SENT_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagementProvider {
    Claude,
    Codex,
    #[serde(rename = "agy")]
    Antigravity,
    Devin,
    Grok,
    Pi,
    Vibe,
}

/// How the Host talks to an Agent. A conversation keeps the one it began with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ManagementConnection {
    /// Through a separate ACP adapter.
    #[default]
    Acp,
    /// The program of the vendor itself, over its own protocol.
    Native,
}

impl ManagementConnection {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::Native => "native",
        }
    }
}

/// The vendor program that needs no adapter, and the oldest checked version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeProgram {
    pub executable: &'static str,
    /// Of npm, for a computer without the program.
    pub package: &'static str,
    pub minimum: [u64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchPreset {
    pub executable: &'static str,
    pub arguments: &'static [&'static str],
    pub primary: bool,
}

impl ManagementProvider {
    pub const ALL: [Self; 7] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Devin,
        Self::Grok,
        Self::Pi,
        Self::Vibe,
    ];

    pub fn native_program(self) -> Option<NativeProgram> {
        let (executable, package, minimum) = match self {
            Self::Claude => ("claude", "@anthropic-ai/claude-code", [2, 1, 358]),
            Self::Codex => ("codex", "@openai/codex", [0, 178, 0]),
            _ => return None,
        };
        Some(NativeProgram {
            executable,
            package,
            minimum,
        })
    }

    /// Preferred native mode for newly created management sessions.
    /// Never choose the provider's unrestricted permission bypass.
    pub fn preferred_management_mode(self) -> Option<&'static str> {
        match self {
            Self::Devin => Some("smart"),
            Self::Antigravity => Some("auto"),
            // vibe-acp starts in a mode that edits files without asking.
            Self::Vibe => Some("ask"),
            _ => None,
        }
    }

    /// Explicit adapter overrides must name the preset executable. They are
    /// local desktop settings, not command lines or model-provided scripts.
    pub fn valid_executable_path(self, path: &Path) -> bool {
        let name = self.launch_preset().executable;
        path.is_absolute()
            && path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|file| {
                    #[cfg(windows)]
                    {
                        [
                            name.to_owned(),
                            format!("{name}.exe"),
                            format!("{name}.cmd"),
                            format!("{name}.bat"),
                        ]
                        .iter()
                        .any(|s| file.eq_ignore_ascii_case(s))
                    }
                    #[cfg(not(windows))]
                    {
                        file == name
                    }
                })
    }

    /// Resolve these through the installed, user-approved executable catalog.
    /// Never run an installer or interpret a shell command from a conversation.
    pub fn launch_preset(self) -> LaunchPreset {
        let (executable, arguments, primary): (&str, &[&str], bool) = match self {
            Self::Claude => ("claude-agent-acp", &[], true),
            Self::Codex => ("codex-acp", &[], true),
            Self::Antigravity => ("agy", &["acp"], true),
            Self::Devin => ("devin", &["acp"], true),
            Self::Grok => ("grok", &["agent", "stdio"], false),
            // Unlike the generic pi-acp adapter, this bridge registers ACP
            // MCP descriptors for the lifetime of the individual Pi session.
            Self::Pi => ("openma-pi-acp", &[], false),
            // Installed next to `vibe` by the same package.
            Self::Vibe => ("vibe-acp", &[], false),
        };
        LaunchPreset {
            executable,
            arguments,
            primary,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    FrameTooLarge,
    InvalidJson,
    InvalidEnvelope,
    UnsupportedVersion,
    InvalidSession,
    InvalidPrompt,
    InvalidWorkingDirectory,
    LoadUnsupported,
    InvalidPermissionOption,
    RemoteError,
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ProtocolError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegotiatedCapabilities {
    pub load_session: bool,
    pub mcp_http: bool,
    pub mcp_sse: bool,
    pub images: bool,
}

impl NegotiatedCapabilities {
    pub fn from_initialize(result: &Value) -> Result<Self, ProtocolError> {
        if result["protocolVersion"].as_u64() != Some(ACP_VERSION) {
            return Err(ProtocolError::UnsupportedVersion);
        }
        let caps = &result["agentCapabilities"];
        Ok(Self {
            load_session: caps["loadSession"] == true,
            mcp_http: caps["mcpCapabilities"]["http"] == true,
            mcp_sse: caps["mcpCapabilities"]["sse"] == true,
            images: caps["promptCapabilities"]["image"] == true,
        })
    }
}

/// stdio MCP servers are configuration, not model-generated commands.
/// The Host must authorize and construct them before session setup.
#[derive(Clone, Serialize, Deserialize)]
pub struct StdioMcpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<McpEnvironment>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct McpEnvironment {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Response {
        id: Value,
        result: Result<Value, Value>,
    },
    SessionUpdate {
        session_id: String,
        update: Value,
    },
    PermissionRequest {
        id: Value,
        session_id: String,
        params: Value,
    },
    UnsupportedRequest {
        id: Value,
        method: String,
    },
    Notification {
        method: String,
    },
}

fn valid_id(id: &Value) -> bool {
    id.is_string() || id.is_i64() || id.is_u64()
}

fn session_id(value: &Value) -> Result<String, ProtocolError> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or(ProtocolError::InvalidSession)
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

pub fn initialize(id: u64, client_version: &str) -> Value {
    request(
        id,
        "initialize",
        json!({
            "protocolVersion": ACP_VERSION,
            // Explicitly do not expose client filesystem or terminal capabilities.
            "clientCapabilities": {},
            "clientInfo": {"name":"alera-management","title":"Alera Management Agent","version":client_version}
        }),
    )
}

fn session_params(cwd: &Path, servers: &[StdioMcpServer]) -> Result<Value, ProtocolError> {
    let cwd = cwd
        .to_str()
        .filter(|_| cwd.is_absolute())
        .ok_or(ProtocolError::InvalidWorkingDirectory)?;
    Ok(json!({"cwd":cwd,"mcpServers":servers}))
}

pub fn new_session(
    id: u64,
    cwd: &Path,
    servers: &[StdioMcpServer],
) -> Result<Value, ProtocolError> {
    Ok(request(id, "session/new", session_params(cwd, servers)?))
}

pub fn load_session(
    id: u64,
    capabilities: &NegotiatedCapabilities,
    session: &str,
    cwd: &Path,
    servers: &[StdioMcpServer],
) -> Result<Value, ProtocolError> {
    if !capabilities.load_session {
        return Err(ProtocolError::LoadUnsupported);
    }
    let mut params = session_params(cwd, servers)?;
    params["sessionId"] = json!(session_id(&json!(session))?);
    Ok(request(id, "session/load", params))
}

pub fn session_from_result(result: &Value) -> Result<String, ProtocolError> {
    session_id(&result["sessionId"])
}

/// `extra` holds further content blocks, such as pictures and file links.
pub fn prompt(
    id: u64,
    session: &str,
    text: &str,
    extra: Vec<Value>,
) -> Result<Value, ProtocolError> {
    if text.trim().is_empty() && extra.is_empty() || text.len() > MAX_PROMPT_BYTES {
        return Err(ProtocolError::InvalidPrompt);
    }
    let mut blocks = extra;
    if !text.trim().is_empty() {
        blocks.insert(0, json!({"type":"text","text":text}));
    }
    Ok(request(
        id,
        "session/prompt",
        json!({
            "sessionId": session_id(&json!(session))?,
            "prompt":blocks
        }),
    ))
}

pub fn cancel(session: &str) -> Result<Value, ProtocolError> {
    Ok(json!({"jsonrpc":"2.0","method":"session/cancel",
        "params":{"sessionId":session_id(&json!(session))?}}))
}

/// Bounded, display-safe projection of provider-advertised model settings.
/// Never treat arbitrary session modes (including permission modes) as models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementConfigOption {
    pub id: String,
    pub name: String,
    pub category: String,
    pub current_value: String,
    pub options: Vec<ManagementConfigChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagementConfigChoice {
    pub value: String,
    pub name: String,
}

pub const MANAGEMENT_LEGACY_MODEL_ID: &str = "__alera_acp_legacy_model";
const MAX_CONFIG_CHOICES: usize = 512;

pub fn is_management_config_update(update: &Value) -> bool {
    matches!(
        update["sessionUpdate"].as_str(),
        Some("config_option_update" | "current_model_update")
    )
}

fn config_text(value: &Value, max: usize) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
        .map(str::to_owned)
}

/// The whole list is a snapshot, not a delta. Drop ambiguous selectors and
/// bound the number/size of values before exposing them to any client.
pub fn management_config_options(value: &Value) -> Vec<ManagementConfigOption> {
    management_config_options_for_provider(value, None)
}

pub fn management_config_options_for_provider(
    value: &Value,
    provider: Option<ManagementProvider>,
) -> Vec<ManagementConfigOption> {
    let Some(rows) = value.as_array().filter(|a| a.len() <= 64) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for row in rows {
        let Some(category) = row["category"]
            .as_str()
            .filter(|s| {
                matches!(*s, "model" | "thought_level" | "model_config" | "speed")
                    || (*s == "mode"
                        && provider.and_then(ManagementProvider::preferred_management_mode).is_some()
                        && row["id"] == "mode")
            })
        else {
            continue;
        };
        if row["type"] != "select" {
            continue;
        }
        let (Some(id), Some(name), Some(current_value)) = (
            config_text(&row["id"], 256),
            config_text(&row["name"], 256),
            config_text(&row["currentValue"], 1024),
        ) else {
            continue;
        };
        if rows.iter().filter(|r| r["id"] == row["id"]).count() != 1 {
            continue;
        }
        if id == MANAGEMENT_LEGACY_MODEL_ID {
            continue;
        }
        let Some(raw) = row["options"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= MAX_CONFIG_CHOICES)
        else {
            continue;
        };
        let grouped = raw[0].get("group").is_some();
        let mut choices = Vec::new();
        let mut valid = true;
        let mut seen = std::collections::BTreeSet::new();
        for entry in raw {
            let entries = if grouped {
                if config_text(&entry["group"], 256).is_none()
                    || config_text(&entry["name"], 256).is_none()
                {
                    valid = false;
                    break;
                }
                let Some(children) = entry["options"].as_array() else {
                    valid = false;
                    break;
                };
                children.as_slice()
            } else {
                if entry.get("group").is_some() {
                    valid = false;
                    break;
                }
                std::slice::from_ref(entry)
            };
            for item in entries {
                let (Some(value), Some(name)) = (
                    config_text(&item["value"], 1024),
                    config_text(&item["name"], 256),
                ) else {
                    valid = false;
                    break;
                };
                if choices.len() >= MAX_CONFIG_CHOICES || !seen.insert(value.clone()) {
                    valid = false;
                    break;
                }
                choices.push(ManagementConfigChoice { value, name });
            }
            if !valid {
                break;
            }
        }
        if valid && seen.contains(&current_value) {
            result.push(ManagementConfigOption {
                id,
                name,
                category: category.to_owned(),
                current_value,
                options: choices,
            });
        }
    }
    // Cap the total projected payload (including Unicode labels) rather than
    // forwarding arbitrary metadata or oversize provider configurations.
    if serde_json::to_vec(&result).map_or(true, |v| v.len() > 128 * 1024) {
        return Vec::new();
    }
    result
}

pub fn management_config_allows(options: &[ManagementConfigOption], id: &str, value: &str) -> bool {
    options
        .iter()
        .any(|option| option.id == id && option.options.iter().any(|choice| choice.value == value))
}

/// Older ACP v1 adapters expose model state separately from configOptions.
/// Project their advertised IDs into the same UI without inventing models.
pub fn management_legacy_model(value: &Value) -> Option<ManagementConfigOption> {
    let current_value = config_text(&value["currentModelId"], 1024)?;
    let raw = value["availableModels"].as_array()?;
    if raw.is_empty() || raw.len() > MAX_CONFIG_CHOICES {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut options = Vec::with_capacity(raw.len());
    for row in raw {
        let value = config_text(&row["modelId"], 1024)?;
        let name = config_text(&row["name"], 256)?;
        if !seen.insert(value.clone()) {
            return None;
        }
        options.push(ManagementConfigChoice { value, name });
    }
    if !seen.contains(&current_value) {
        return None;
    }
    let option = ManagementConfigOption {
        id: MANAGEMENT_LEGACY_MODEL_ID.into(),
        name: "Model".into(),
        category: "model".into(),
        current_value,
        options,
    };
    (serde_json::to_vec(&option).ok()?.len() <= 128 * 1024).then_some(option)
}

pub fn set_management_legacy_model(
    id: u64,
    session: &str,
    model_id: &str,
) -> Result<Value, ProtocolError> {
    let session = session_id(&json!(session))?;
    if config_text(&json!(model_id), 1024).is_none() {
        return Err(ProtocolError::InvalidEnvelope);
    }
    Ok(request(
        id,
        "session/set_model",
        json!({"sessionId": session, "modelId": model_id}),
    ))
}

pub fn set_management_config_option(
    id: u64,
    session: &str,
    config_id: &str,
    value: &str,
) -> Result<Value, ProtocolError> {
    let session = session_id(&json!(session))?;
    if config_text(&json!(config_id), 256).is_none() || config_text(&json!(value), 1024).is_none() {
        return Err(ProtocolError::InvalidEnvelope);
    }
    Ok(request(
        id,
        "session/set_config_option",
        json!({
            "sessionId":session,"configId":config_id,"value":value
        }),
    ))
}

#[cfg(test)]
#[test]
fn management_config_selection_is_bounded_and_session_scoped() {
    let model = json!({"id":"model","name":"Model","category":"model","type":"select",
        "currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]});
    let options = management_config_options(&json!([model.clone()]));
    assert_eq!(options.len(), 1);
    assert!(management_config_allows(&options, "model", "b"));
    assert!(!management_config_allows(&options, "model", "unknown"));
    assert!(management_config_options(&json!([model.clone(), model.clone()])).is_empty());
    let mut invalid = model.clone();
    invalid["category"] = json!("mode");
    assert!(management_config_options(&json!([invalid])).is_empty());
    assert_eq!(
        set_management_config_option(5, "native", "model", "b").unwrap()["params"],
        json!({"sessionId":"native","configId":"model","value":"b"})
    );
}

#[cfg(test)]
#[test]
fn management_legacy_model_projection_uses_only_advertised_models() {
    let models = json!({"currentModelId":"provider/a","availableModels":[
        {"modelId":"provider/a","name":"A"},
        {"modelId":"provider/b","name":"B"}
    ]});
    let option = management_legacy_model(&models).unwrap();
    assert_eq!(option.id, MANAGEMENT_LEGACY_MODEL_ID);
    assert_eq!(option.current_value, "provider/a");
    assert!(management_config_allows(&[option], MANAGEMENT_LEGACY_MODEL_ID, "provider/b"));
    let mut invalid = models.clone();
    invalid["currentModelId"] = json!("unadvertised");
    assert!(management_legacy_model(&invalid).is_none());
    invalid = models.clone();
    invalid["availableModels"][1]["modelId"] = json!("provider/a");
    assert!(management_legacy_model(&invalid).is_none());
    let request = set_management_legacy_model(5, "native", "provider/b").unwrap();
    assert_eq!(request["method"], "session/set_model");
    assert_eq!(request["params"], json!({"sessionId":"native","modelId":"provider/b"}));
}

#[cfg(test)]
#[test]
fn management_devin_mode_is_native_and_not_a_model() {
    let options = json!([{
        "id":"mode","name":"Mode","category":"mode","type":"select",
        "currentValue":"accept-edits",
        "options":[{"value":"accept-edits","name":"Code"},{"value":"smart","name":"Smart"}]
    }]);
    assert!(management_config_options(&options).is_empty());
    let devin = management_config_options_for_provider(&options, Some(ManagementProvider::Devin));
    assert_eq!(devin.len(), 1);
    assert_eq!(devin[0].category, "mode");
    assert!(management_config_allows(&devin, "mode", "smart"));
    assert!(!management_config_allows(&devin, "mode", "bypass"));
    assert!(management_config_options_for_provider(&options, Some(ManagementProvider::Claude)).is_empty());
}

#[cfg(test)]
#[test]
fn management_antigravity_auto_mode_is_native_and_not_a_bypass() {
    let options = json!([{
        "id":"mode","name":"Mode","category":"mode","type":"select",
        "currentValue":"default",
        "options":[{"value":"default","name":"Default"},{"value":"accept-edits","name":"Accept edits"},{"value":"auto","name":"Auto"},{"value":"plan","name":"Plan"}]
    }]);
    let provider = ManagementProvider::Antigravity;
    assert_eq!(provider.preferred_management_mode(), Some("auto"));
    let parsed = management_config_options_for_provider(&options, Some(provider));
    assert_eq!(parsed[0].category, "mode");
    assert!(management_config_allows(&parsed, "mode", "auto"));
    assert!(!management_config_allows(&parsed, "mode", "bypass"));
    assert_eq!(ManagementProvider::Devin.preferred_management_mode(), Some("smart"));
    assert_eq!(ManagementProvider::Claude.preferred_management_mode(), None);
}

#[cfg(test)]
#[test]
fn management_vibe_asks_before_tools_instead_of_accepting_edits() {
    let options = json!([{
        "id":"mode","name":"Session Mode","category":"mode","type":"select",
        "currentValue":"accept-edits",
        "options":[{"value":"ask","name":"Ask"},{"value":"accept-edits","name":"Accept Edits"},{"value":"auto-approve","name":"Auto Approve"}]
    }]);
    let provider = ManagementProvider::Vibe;
    assert_eq!(serde_json::to_value(provider).unwrap(), json!("vibe"));
    assert_eq!(provider.launch_preset().executable, "vibe-acp");
    assert_eq!(provider.preferred_management_mode(), Some("ask"));
    let parsed = management_config_options_for_provider(&options, Some(provider));
    assert!(management_config_allows(&parsed, "mode", "ask"));
}

/// Decode only a bounded, complete newline-delimited JSON-RPC message.
/// Stderr/log output must use a different stream; no ANSI interpretation.
pub fn decode(frame: &[u8]) -> Result<Incoming, ProtocolError> {
    if frame.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge);
    }
    let value: Value = serde_json::from_slice(frame).map_err(|_| ProtocolError::InvalidJson)?;
    let obj = value.as_object().ok_or(ProtocolError::InvalidEnvelope)?;
    if value["jsonrpc"] != "2.0" {
        return Err(ProtocolError::InvalidEnvelope);
    }
    if let Some(method) = obj.get("method") {
        let method = method
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(ProtocolError::InvalidEnvelope)?;
        if obj.contains_key("result") || obj.contains_key("error") {
            return Err(ProtocolError::InvalidEnvelope);
        }
        if let Some(id) = obj.get("id") {
            if !valid_id(id) {
                return Err(ProtocolError::InvalidEnvelope);
            }
            if method == "session/request_permission" {
                let params = &value["params"];
                if !params["options"].is_array() {
                    return Err(ProtocolError::InvalidEnvelope);
                }
                return Ok(Incoming::PermissionRequest {
                    id: id.clone(),
                    session_id: session_id(&params["sessionId"])?,
                    params: params.clone(),
                });
            }
            return Ok(Incoming::UnsupportedRequest {
                id: id.clone(),
                method: method.to_owned(),
            });
        }
        if method == "session/update" {
            let params = &value["params"];
            let update = &params["update"];
            if !update["sessionUpdate"].is_string() {
                return Err(ProtocolError::InvalidEnvelope);
            }
            return Ok(Incoming::SessionUpdate {
                session_id: session_id(&params["sessionId"])?,
                update: update.clone(),
            });
        }
        return Ok(Incoming::Notification {
            method: method.to_owned(),
        });
    }
    let id = obj
        .get("id")
        .filter(|id| valid_id(id))
        .ok_or(ProtocolError::InvalidEnvelope)?;
    let result = match (obj.get("result"), obj.get("error")) {
        (Some(result), None) => Ok(result.clone()),
        (None, Some(error)) if error["code"].is_i64() && error["message"].is_string() => {
            Err(error.clone())
        }
        _ => return Err(ProtocolError::InvalidEnvelope),
    };
    Ok(Incoming::Response {
        id: id.clone(),
        result,
    })
}

/// Permission selections must come from the original request options.
/// None is explicit cancellation (including disconnection or cancelled turn).
/// The caller must first verify the live session and pending request identity.
pub fn permission_response(
    id: &Value,
    params: &Value,
    selected: Option<&str>,
) -> Result<Value, ProtocolError> {
    if !valid_id(id) {
        return Err(ProtocolError::InvalidEnvelope);
    }
    let outcome = if let Some(option) = selected {
        let options = params["options"]
            .as_array()
            .ok_or(ProtocolError::InvalidEnvelope)?;
        if option.is_empty()
            || options
                .iter()
                .filter(|v| v["optionId"].as_str() == Some(option))
                .count()
                != 1
        {
            return Err(ProtocolError::InvalidPermissionOption);
        }
        json!({"outcome":"selected","optionId":option})
    } else {
        json!({"outcome":"cancelled"})
    };
    Ok(json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}}))
}

pub fn unsupported_response(id: &Value) -> Result<Value, ProtocolError> {
    if !valid_id(id) {
        return Err(ProtocolError::InvalidEnvelope);
    }
    Ok(
        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported by Alera management client"}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_presets_are_direct_acp_only() {
        assert_eq!(
            ManagementProvider::Claude.launch_preset().executable,
            "claude-agent-acp"
        );
        assert_eq!(
            ManagementProvider::Codex.launch_preset().executable,
            "codex-acp"
        );
        assert_eq!(
            ManagementProvider::Antigravity.launch_preset().arguments,
            &["acp"]
        );
        assert_eq!(
            ManagementProvider::Devin.launch_preset().arguments,
            &["acp"]
        );
        assert_eq!(
            ManagementProvider::Grok.launch_preset().arguments,
            &["agent", "stdio"]
        );
        assert_eq!(
            ManagementProvider::Pi.launch_preset().executable,
            "openma-pi-acp"
        );
        assert!(ManagementProvider::Pi.launch_preset().arguments.is_empty());
        assert_eq!(
            serde_json::to_value(ManagementProvider::Pi).unwrap(),
            json!("pi")
        );
        assert_eq!(
            serde_json::from_value::<ManagementProvider>(json!("pi")).unwrap(),
            ManagementProvider::Pi
        );
        assert_eq!(ManagementProvider::ALL.len(), 7);
        assert_eq!(
            ManagementProvider::ALL
                .iter()
                .filter(|p| p.launch_preset().primary)
                .count(),
            4
        );
    }

    #[test]
    fn version_negotiation_does_not_assume_capabilities() {
        let init = initialize(1, "0.1.0");
        assert_eq!(init["params"]["protocolVersion"], 1);
        assert_eq!(init["params"]["clientCapabilities"], json!({}));
        assert_eq!(
            NegotiatedCapabilities::from_initialize(&json!({"protocolVersion":2})),
            Err(ProtocolError::UnsupportedVersion)
        );
        let caps = NegotiatedCapabilities::from_initialize(&json!({"protocolVersion":1})).unwrap();
        assert!(!caps.load_session);
        assert!(!caps.mcp_http);
        assert!(!caps.mcp_sse);
    }

    #[test]
    fn explicit_load_requires_capability_and_exact_session() {
        let cwd = std::env::current_dir().unwrap();
        let mut caps = NegotiatedCapabilities {
            load_session: false,
            mcp_http: false,
            mcp_sse: false,
            images: false,
        };
        assert_eq!(
            load_session(2, &caps, "session-123", &cwd, &[]),
            Err(ProtocolError::LoadUnsupported)
        );
        caps.load_session = true;
        let load = load_session(2, &caps, "session-123", &cwd, &[]).unwrap();
        assert_eq!(load["params"]["sessionId"], "session-123");
        assert_eq!(load["params"]["mcpServers"], json!([]));
        assert_eq!(
            new_session(2, Path::new("relative"), &[]),
            Err(ProtocolError::InvalidWorkingDirectory)
        );
    }

    #[test]
    fn prompts_are_structured_and_bounded() {
        let value = prompt(3, "s", "continue\n請繼續", vec![]).unwrap();
        assert_eq!(value["params"]["prompt"][0]["text"], "continue\n請繼續");
        assert_eq!(prompt(3, "s", "  ", vec![]), Err(ProtocolError::InvalidPrompt));
        assert_eq!(
            prompt(3, "s", &"a".repeat(MAX_PROMPT_BYTES + 1), vec![]),
            Err(ProtocolError::InvalidPrompt)
        );
        assert!(cancel("s").unwrap().get("id").is_none());
    }

    #[test]
    fn decodes_streamed_updates_without_terminal_parsing() {
        let bytes = serde_json::to_vec(&json!({"jsonrpc":"2.0","method":"session/update",
            "params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"你好"}}}})).unwrap();
        match decode(&bytes).unwrap() {
            Incoming::SessionUpdate { session_id, update } => {
                assert_eq!(session_id, "s");
                assert_eq!(update["content"]["text"], "你好");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rejects_oversized_invalid_and_ambiguous_frames() {
        assert_eq!(
            decode(&vec![b' '; MAX_FRAME_BYTES + 1]),
            Err(ProtocolError::FrameTooLarge)
        );
        assert_eq!(decode(b"not JSON"), Err(ProtocolError::InvalidJson));
        assert_eq!(
            decode(br#"{"jsonrpc":"2.0","id":1,"result":{},"error":{}}"#),
            Err(ProtocolError::InvalidEnvelope)
        );
        assert_eq!(
            decode(br#"{"jsonrpc":"2.0","id":null,"result":{}}"#),
            Err(ProtocolError::InvalidEnvelope)
        );
        assert_eq!(decode(br#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"","update":{"sessionUpdate":"plan"}}}"#), Err(ProtocolError::InvalidSession));
    }

    #[test]
    fn permission_never_invents_or_auto_selects_an_option() {
        let value = json!({"jsonrpc":"2.0","id":"p1","method":"session/request_permission",
            "params":{"sessionId":"s","options":[{"optionId":"allow","name":"Allow once","kind":"allow_once"}]}});
        match decode(&serde_json::to_vec(&value).unwrap()).unwrap() {
            Incoming::PermissionRequest {
                id,
                session_id,
                params,
            } => {
                assert_eq!(session_id, "s");
                assert_eq!(
                    permission_response(&id, &params, None).unwrap()["result"]["outcome"]
                        ["outcome"],
                    "cancelled"
                );
                assert_eq!(
                    permission_response(&id, &params, Some("wrong")),
                    Err(ProtocolError::InvalidPermissionOption)
                );
                assert_eq!(
                    permission_response(&id, &params, Some("allow")).unwrap()["result"]["outcome"]
                        ["optionId"],
                    "allow"
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unsupported_filesystem_and_terminal_requests_are_not_executed() {
        for method in ["fs/write_text_file", "terminal/create"] {
            let value = json!({"jsonrpc":"2.0","id":7,"method":method,"params":{}});
            let Incoming::UnsupportedRequest { id, method: actual } =
                decode(&serde_json::to_vec(&value).unwrap()).unwrap()
            else {
                panic!()
            };
            assert_eq!(actual, method);
            assert_eq!(unsupported_response(&id).unwrap()["error"]["code"], -32601);
        }
    }
}
