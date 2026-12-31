//! Opt-in live ACP acceptance, separate from ordinary unit tests.
//! Never connects an actual Alera runtime or uses real management credentials.
use crate::management_acp_transport::{AcpError, AcpEvent, AcpProcess};
use crate::management_agent::resolve_preset;
use alera_core::management_acp::{ManagementProvider, StdioMcpServer};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;

const PROMPT_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_REPLY_BYTES: usize = 16 * 1024;
const MCP_FIXTURE: &str = include_str!("management_acp_fixture.cjs");

fn node_executable() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}
fn error_code(error: AcpError) -> String {
    match error {
        AcpError::Remote(code) => format!("remote error {code}"),
        AcpError::Io(_) => "launch or I/O failure".into(),
        other => other.to_string(),
    }
}

#[derive(Default)]
struct PromptEvidence {
    text: String,
    truncated: bool,
    denied_permissions: usize,
    synthetic_approvals: usize,
    permission_diagnostics: Vec<Value>,
    finished: bool,
    reason: Option<String>,
    remote_error: Option<i64>,
}
/// Only bounded metadata is logged. Never log raw arguments or identities.
fn permission_diagnostic(params: &Value, review: &Value) -> Value {
    let call = &review["toolCall"];
    let raw = &call["rawInput"];
    let title = call["title"].as_str().unwrap_or_default();
    let input_keys = [
        "limit",
        "arguments",
        "input",
        "parameters",
        "name",
        "toolName",
        "tool_name",
        "serverName",
        "server_name",
        "tool",
        "query",
        "command",
        "cmd",
        "path",
    ];
    let option_kinds = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .take(32)
        .map(|o| match o["kind"].as_str() {
            Some("allow_once") => "allow_once",
            Some("allow_always") => "allow_always",
            Some("reject_once") => "reject_once",
            Some("reject_always") => "reject_always",
            _ => "unknown",
        })
        .collect::<Vec<_>>();
    let matches_query = |v: &Value| v == &json!({"limit":1});
    json!({
        "reviewReason": review["reason"],
        "reviewSource": review["source"],
        "conflictingFields": review["conflictingFields"],
        "requestHasTitle": params["toolCall"]["title"].is_string(),
        "requestHasInput": !params["toolCall"]["rawInput"].is_null(),
        "titleMatchesDiagnostic": title.contains("alera_list_terminals")
            || title.contains("alera.list_terminals") || title.contains("diagnostic_ping"),
        "toolKind": match call["kind"].as_str() {
            Some("read") => "read", Some("search") => "search",
            Some("execute") => "execute", Some("other") => "other",
            Some("edit") => "edit", _ => "unspecified",
        },
        "hasInput": !raw.is_null(),
        "inputIsObject": raw.is_object(),
        "knownInputKeys": input_keys.into_iter().filter(|key| raw.get(*key).is_some()).collect::<Vec<_>>(),
        "exactDiagnosticArguments": matches_query(raw) || matches_query(&raw["arguments"])
            || matches_query(&raw["input"]) || matches_query(&raw["parameters"]),
        "optionKinds": option_kinds,
        "selectableCount": review["selectableOptionIds"].as_array().map_or(0, Vec::len),
    })
}

#[test]
fn management_acceptance_permission_projection_does_not_disclose_raw_input() {
    let params = json!({"toolCall":{"toolCallId":"secret-call","title":"alera_list_terminals",
        "rawInput":{"arguments":{"limit":1},"private":"do not log"}},
        "options":[{"optionId":"secret-option","name":"Allow","kind":"allow_once"}]});
    let cache = crate::management_permission_review::ToolReviewCache::default();
    let result = permission_diagnostic(&params, &cache.review(&params));
    assert_eq!(result["reviewReason"], "ready");
    assert_eq!(result["titleMatchesDiagnostic"], true);
    assert_eq!(result["exactDiagnosticArguments"], true);
    assert_eq!(result["selectableCount"], 1);
    let serialized = result.to_string();
    assert!(!serialized.contains("secret-"));
    assert!(!serialized.contains("do not log"));
}

impl PromptEvidence {
    fn add(&mut self, update: &Value) {
        if update["sessionUpdate"] != "agent_message_chunk" || update["content"]["type"] != "text" {
            return;
        }
        if let Some(text) = update["content"]["text"].as_str() {
            let available = MAX_REPLY_BYTES.saturating_sub(self.text.len());
            if text.len() <= available {
                self.text.push_str(text);
            } else {
                let mut end = available.min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                self.text.push_str(&text[..end]);
                self.truncated = true;
            }
        }
    }
    fn exact(&self, nonce: &str) -> bool {
        self.reply_shape(nonce) == "exact"
    }

    // Report why the response contract failed without logging the raw
    // response or the diagnostic token. A successful tool call is not
    // equivalent to an exact final response.
    fn reply_shape(&self, nonce: &str) -> &'static str {
        if !self.finished || self.reason.as_deref() != Some("end_turn") {
            return "incomplete";
        }
        if self.truncated {
            return "truncated";
        }
        let text = self.text.trim();
        if text == nonce {
            "exact"
        } else if !nonce.is_empty() && text.contains(nonce) {
            "tokenWithExtraText"
        } else if text == "TOOL_UNAVAILABLE" {
            "toolUnavailable"
        } else if text.is_empty() {
            "empty"
        } else {
            "unexpectedReply"
        }
    }
}
// This scope exists exclusively in this opt-in test module. No real Host
// capability, production MCP server, or persistent permission is granted.
struct SyntheticApprovalScope<'a> {
    alias: &'a str,
    marker: &'a Path,
    nonce: &'a str,
}

fn exact_alias_in_title(title: &str, alias: &str) -> bool {
    let mut occurrences = title.match_indices(alias);
    let Some((start, _)) = occurrences.next() else {
        return false;
    };
    occurrences.next().is_none()
        && title[..start]
            .chars()
            .last()
            .is_none_or(|c| !c.is_ascii_alphanumeric())
        && title[start + alias.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
}

fn synthetic_allow_once(params: &Value, review: &Value, alias: &str) -> Option<String> {
    let call = &review["toolCall"];
    if review["reason"] != "ready"
        || review["source"] != "sameTurnToolUpdate"
        || !call["title"]
            .as_str()
            .is_some_and(|title| exact_alias_in_title(title, alias))
        || call["rawInput"] != json!({"limit":1})
        || !matches!(
            call["kind"].as_str(),
            None | Some("read" | "search" | "other")
        )
        || call["name"]
            .as_str()
            .is_some_and(|name| !exact_alias_in_title(name, alias))
    {
        return None;
    }
    let mut options = params["options"]
        .as_array()?
        .iter()
        .filter(|option| option["kind"] == "allow_once");
    let selected = options.next()?["optionId"].as_str()?;
    if options.next().is_some() || !crate::management_permission_review::permits(review, selected) {
        return None;
    }
    Some(selected.into())
}

#[test]
fn management_acceptance_synthetic_allow_once_is_exact_and_scoped() {
    let alias = "alera_list_terminals_test_0123456789abcdef";
    let mut cache = crate::management_permission_review::ToolReviewCache::default();
    cache.observe(&json!({"sessionUpdate":"tool_call","toolCallId":"fixture","title":format!("MCP: {alias}"),"rawInput":{"limit":1}}));
    let mut params = json!({"toolCall":{"toolCallId":"fixture"},
        "options":[{"optionId":"once","name":"Allow once","kind":"allow_once"},
            {"optionId":"always","name":"Always","kind":"allow_always"}]});
    assert_eq!(
        synthetic_allow_once(&params, &cache.review(&params), alias).as_deref(),
        Some("once")
    );
    assert_eq!(
        synthetic_allow_once(&params, &cache.review(&params), "other_tool"),
        None
    );
    params["toolCall"]["rawInput"] = json!({"limit":2});
    assert_eq!(
        synthetic_allow_once(&params, &cache.review(&params), alias),
        None
    );
    params["toolCall"]["rawInput"] = Value::Null;
    params["options"][0]["kind"] = json!("allow_always");
    assert_eq!(
        synthetic_allow_once(&params, &cache.review(&params), alias),
        None
    );
    assert!(!exact_alias_in_title(&format!("{alias}_other"), alias));
}

async fn prompt_evidence(
    process: &mut AcpProcess,
    prompt: &str,
    approval: Option<&SyntheticApprovalScope<'_>>,
) -> Result<PromptEvidence, AcpError> {
    timeout(PROMPT_TIMEOUT, async {
        process.session.start_prompt(prompt).await?;
        let mut proof = PromptEvidence::default();
        let mut reviews = crate::management_permission_review::ToolReviewCache::default();
        loop {
            let message = process.session.receive_message().await?;
            match process.session.handle_message(message).await? {
                Some(AcpEvent::Update(update)) => {
                    reviews.observe(&update);
                    proof.add(&update);
                }
                Some(AcpEvent::Permission { id, params }) => {
                    let review = reviews.review(&params);
                    let selected = approval
                        .filter(|scope| {
                            proof.synthetic_approvals == 0
                                && proof.denied_permissions == 0
                                && fixture_proof(scope.marker, scope.nonce) == (true, true, false)
                        })
                        .and_then(|scope| synthetic_allow_once(&params, &review, scope.alias));
                    if selected.is_some() {
                        proof.synthetic_approvals += 1;
                    } else {
                        proof.denied_permissions += 1;
                    }
                    if proof.permission_diagnostics.len() < 8 {
                        let mut diagnostic = permission_diagnostic(&params, &review);
                        diagnostic["metadataShape"] = reviews.diagnostic_metadata_shape(&params);
                        diagnostic["syntheticApprovalSelected"] = json!(selected.is_some());
                        proof.permission_diagnostics.push(diagnostic);
                    }
                    // Ordinary diagnostics deny every request. The isolated
                    // opt-in mode selects only its exact synthetic query.
                    process
                        .session
                        .answer_permission(&id, selected.as_deref())
                        .await?;
                }
                Some(AcpEvent::PromptFinished { stop_reason }) => {
                    proof.finished = true;
                    proof.reason = Some(stop_reason);
                    return Ok(proof);
                }
                Some(AcpEvent::PromptRejected { code, .. }) => {
                    proof.remote_error = Some(code);
                    return Ok(proof);
                }
                Some(
                    AcpEvent::Joined(_)
                    | AcpEvent::OwnTurn
                    | AcpEvent::WasOwnTurn
                    | AcpEvent::AboutOwnTurns(_)
                    | AcpEvent::ToolsRenewed(_),
                )
                | None => {}
            }
        }
    })
    .await
    .map_err(|_| AcpError::Timeout)?
}

fn fixture_proof(path: &Path, nonce: &str) -> (bool, bool, bool) {
    let Ok(meta) = path.metadata() else {
        return (false, false, false);
    };
    if meta.len() > 4096 {
        return (false, false, false);
    }
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (false, false, false);
    };
    let call = format!("tools/call:{nonce}");
    let expected = ["initialize", "initialized", "tools/list", call.as_str()];
    let mut count = 0;
    for line in raw.lines() {
        if expected.get(count).copied() != Some(line) {
            return (false, false, false);
        }
        count += 1;
    }
    (count >= 2, count >= 3, count == 4)
}

#[test]
fn management_acceptance_evidence_requires_exact_completed_reply_and_marker() {
    let mut p = PromptEvidence::default();
    p.add(&json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"diagnostic"}}));
    assert!(!p.exact("diagnostic"));
    p.finished = true;
    p.reason = Some("end_turn".into());
    assert!(p.exact("diagnostic"));
    p.add(&json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"extra"}}));
    assert!(!p.exact("diagnostic"));
    assert_eq!(p.reply_shape("diagnostic"), "tokenWithExtraText");
    p.text = "TOOL_UNAVAILABLE".into();
    assert_eq!(p.reply_shape("diagnostic"), "toolUnavailable");
    p.text.clear();
    assert_eq!(p.reply_shape("diagnostic"), "empty");
    p.truncated = true;
    assert_eq!(p.reply_shape("diagnostic"), "truncated");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("evidence");
    std::fs::write(&path, "initialize\ninitialized\ntools/list\n").unwrap();
    assert_eq!(fixture_proof(&path, "nonce"), (true, true, false));
    std::fs::write(
        &path,
        "initialize\ninitialized\ntools/list\ntools/call:other\n",
    )
    .unwrap();
    assert_eq!(fixture_proof(&path, "nonce"), (false, false, false));
    std::fs::write(
        &path,
        "initialize\ninitialized\ntools/list\ntools/call:nonce\n",
    )
    .unwrap();
    assert_eq!(fixture_proof(&path, "nonce"), (true, true, true));
    std::fs::write(&path, "tools/list\ntools/call:nonce\n").unwrap();
    assert_eq!(fixture_proof(&path, "nonce"), (false, false, false));
    std::fs::write(
        &path,
        "initialize\ninitialized\ntools/list\ntools/call:nonce\ninitialize\n",
    )
    .unwrap();
    assert_eq!(fixture_proof(&path, "nonce"), (false, false, false));
}

/// Explicit operator-run test. It can create provider test conversations
/// and consume model quota. It never runs a real Alera tool, shell command,
/// reads real project data or grants an ACP permission.
#[tokio::test]
#[ignore = "uses installed provider accounts for an isolated read-only MCP and prompt acceptance test"]
async fn acp_live_prompt_mcp_acceptance() {
    let _ = live_prompt_mcp_acceptance(&ManagementProvider::ALL, false, false).await;
}

#[tokio::test]
#[ignore = "uses installed Antigravity and Devin accounts; isolated catalog only, no real Host"]
async fn acp_live_management_compat_acceptance() {
    assert!(
        live_prompt_mcp_acceptance(
            &[ManagementProvider::Antigravity, ManagementProvider::Devin],
            true,
            false,
        )
        .await,
        "A management compatibility adapter failed real tool-call acceptance"
    );
}

#[tokio::test]
#[ignore = "uses installed Grok account; isolated read-only production catalog, no real Host"]
async fn acp_live_grok_management_catalog_acceptance() {
    assert!(
        live_prompt_mcp_acceptance(&[ManagementProvider::Grok], true, false).await,
        "Grok did not complete the isolated management catalog query"
    );
}

#[tokio::test]
#[ignore = "diagnoses Devin permission metadata in an isolated read-only fixture; denies every request"]
async fn acp_live_devin_permission_diagnostic() {
    let _ = live_prompt_mcp_acceptance(&[ManagementProvider::Devin], true, false).await;
}

#[tokio::test]
#[ignore = "operator opt-in: one exact synthetic read-only MCP permission; no real Host"]
async fn acp_live_devin_isolated_approved_mcp_acceptance() {
    assert!(
        live_prompt_mcp_acceptance(&[ManagementProvider::Devin], true, true).await,
        "Devin did not complete the isolated one-time approved synthetic query"
    );
}

#[tokio::test]
#[ignore = "requires an explicitly installed and authenticated Pi ACP adapter"]
async fn acp_live_pi_management_acceptance() {
    assert!(
        live_prompt_mcp_acceptance(&[ManagementProvider::Pi], true, false).await,
        "Pi did not complete the isolated management MCP query"
    );
}

async fn live_prompt_mcp_acceptance(
    providers: &[ManagementProvider],
    production_catalog: bool,
    synthetic_approval: bool,
) -> bool {
    let Some(node) = node_executable() else {
        println!("MANAGEMENT_ACP_MCP {}", json!({"stage":"nodeUnavailable"}));
        return false;
    };
    let root = tempfile::tempdir().unwrap();
    let mut all_passed = true;
    for (index, provider) in providers.iter().copied().enumerate() {
        let cwd = root.path().join(format!("provider-{index}"));
        std::fs::create_dir(&cwd).unwrap();
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let fixture = cwd.join("diagnostic.cjs");
        let marker = cwd.join("evidence.txt");
        std::fs::write(&fixture, MCP_FIXTURE).unwrap();
        let catalog_file = cwd.join("catalog.json");
        let alias = synthetic_approval.then(|| {
            let random = uuid::Uuid::new_v4().simple().to_string();
            format!("alera_list_terminals_test_{}", &random[..16])
        });
        let compatibility = matches!(
            provider,
            ManagementProvider::Antigravity | ManagementProvider::Devin
        );
        if production_catalog {
            let mut catalog = crate::management_mcp::client_catalog(
                crate::management_mcp::catalog(),
                compatibility,
            );
            if let Some(alias) = &alias {
                let tools = catalog["tools"].as_array_mut().unwrap();
                tools.retain(|tool| tool["name"] == "alera_list_terminals");
                assert_eq!(tools.len(), 1);
                tools[0]["name"] = json!(alias);
            }
            std::fs::write(&catalog_file, serde_json::to_vec(&catalog).unwrap()).unwrap();
        }
        let server_id = uuid::Uuid::new_v4().simple().to_string();
        let server_name = if synthetic_approval {
            format!("ad-{}", &server_id[..8])
        } else {
            format!("alera-diagnostic-{}", &server_id[..8])
        };
        let mut result = json!({"stage":"initialize","handshakeVerified":false,
            "sessionVerified":false,"promptVerified":false,"exactReply":false,
            "mcpInitialized":false,"mcpListed":false,"mcpCalled":false,"cleanupConfirmed":false});
        // The normal explicit-adapter resolver applies its executable
        // identity check; do not modify the operator's global PATH.
        let explicit = if provider == ManagementProvider::Pi {
            std::env::var_os("ALERA_TEST_PI_ACP_ADAPTER").map(PathBuf::from)
        } else {
            None
        };
        if let Ok(exe) = resolve_preset(
            provider,
            explicit,
            &std::env::var_os("PATH").unwrap_or_default(),
        ) {
            let checked:Result<(),AcpError>=async{
                let mut process=AcpProcess::spawn(provider,&exe,&cwd,env!("CARGO_PKG_VERSION")).await?;
                result["handshakeVerified"]=json!(true);
                let mut args = vec![fixture.to_str().ok_or(AcpError::InvalidLaunch)?.into(),
                        marker.to_str().ok_or(AcpError::InvalidLaunch)?.into(),nonce.clone()];
                if production_catalog {
                    args.push(catalog_file.to_str().ok_or(AcpError::InvalidLaunch)?.into());
                }
                if let Some(alias) = &alias {
                    args.push(alias.clone());
                }
                let servers=[StdioMcpServer{
                    name:server_name.clone(),
                    command:node.to_str().ok_or(AcpError::InvalidLaunch)?.into(),
                    args,
                    env:vec![],
                }];
                result["stage"]=json!("sessionNew");
                let opened=process.session.open(&cwd,&servers,None).await;
                let outcome=if opened.is_ok(){
                    result["sessionVerified"]=json!(true);
                    result["stage"]=json!("prompt");
                    // Do not include the expected token in the prompt or
                    // accept a claim of success without the local MCP marker.
                    // This is an integration observation, not a security
                    // attestation against a malicious local adapter.
                    let action = if let Some(alias) = &alias {
                        format!("{alias} with exactly {{\"limit\":1}}")
                    } else if production_catalog && compatibility {
                        "alera_list_terminals with exactly {\"limit\":1}".to_owned()
                    } else if production_catalog {
                        "alera.list_terminals with exactly {\"limit\":1}".to_owned()
                    } else {
                        "diagnostic_ping with empty arguments".to_owned()
                    };
                    let discovery = if provider == ManagementProvider::Pi {
                        "You may use Pi's tool_search only to discover and load that exact MCP tool. "
                    } else { "" };
                    let permission_rule = if synthetic_approval {
                        "Only this exact synthetic query may request one-time permission."
                    } else {
                        "Do not ask for permissions."
                    };
                    let prompt = format!("This is an isolated diagnostic. {discovery}Use only the {server_name} MCP tool {action}, once. Do not run commands, access files, browse or use unrelated tools. {permission_rule} Return exactly the opaque token supplied by the tool, with no explanation. If the tool is unavailable, reply TOOL_UNAVAILABLE.");
                    let scope = alias.as_deref().map(|alias| SyntheticApprovalScope { alias, marker: &marker, nonce: &nonce });
                    prompt_evidence(&mut process,&prompt,scope.as_ref()).await
                }else{opened.map(|_|PromptEvidence::default())};
                let closed=process.shutdown_gracefully(Duration::from_secs(10)).await;
                result["cleanupConfirmed"]=json!(closed.is_ok());
                result["shutdownOutcome"]=json!(closed.map_or("unconfirmed", |outcome| outcome.wire()));
                let (initialized,listed,called)=fixture_proof(&marker,&nonce);
                result["mcpInitialized"]=json!(initialized);
                result["mcpListed"]=json!(listed);result["mcpCalled"]=json!(called);
                let outcome=outcome?;
                result["promptVerified"]=json!(outcome.finished && outcome.reason.as_deref()==Some("end_turn"));
                result["stopReason"]=json!(outcome.reason);
                result["remoteCode"]=json!(outcome.remote_error);
                result["exactReply"]=json!(outcome.exact(&nonce));
                result["replyShape"]=json!(outcome.reply_shape(&nonce));
                result["deniedPermissions"]=json!(outcome.denied_permissions);
                result["syntheticApprovals"]=json!(outcome.synthetic_approvals);
                result["permissionDiagnostics"]=json!(outcome.permission_diagnostics);
                result["stage"]=json!("finished");
                Ok(())
            }.await;
            if let Err(error) = checked {
                result["error"] = json!(error_code(error));
            }
        } else {
            result["stage"] = json!("adapterUnavailable");
        }
        result["mcpToolVerified"] = json!(
            result["mcpInitialized"] == true
                && result["mcpListed"] == true
                && result["mcpCalled"] == true
        );
        result["acceptancePassed"] = json!(
            result["promptVerified"] == true
                && result["exactReply"] == true
                && result["mcpToolVerified"] == true
                && result["cleanupConfirmed"] == true
                && result["shutdownOutcome"] == "graceful"
                && (!synthetic_approval
                    || (result["syntheticApprovals"] == 1 && result["deniedPermissions"] == 0))
        );
        all_passed &= result["acceptancePassed"] == true;
        // No actual session IDs, raw replies, provider config, or nonce logs.
        println!(
            "MANAGEMENT_ACP_MCP {}",
            json!({"provider":provider,"result":result})
        );
    }
    all_passed
}
