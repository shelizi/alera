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
    finished: bool,
    reason: Option<String>,
    remote_error: Option<i64>,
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
async fn prompt_evidence(
    process: &mut AcpProcess,
    prompt: &str,
) -> Result<PromptEvidence, AcpError> {
    timeout(PROMPT_TIMEOUT, async {
        process.session.start_prompt(prompt).await?;
        let mut proof = PromptEvidence::default();
        loop {
            let message = process.session.receive_message().await?;
            match process.session.handle_message(message).await? {
                Some(AcpEvent::Update(update)) => proof.add(&update),
                Some(AcpEvent::Permission { id, .. }) => {
                    proof.denied_permissions += 1;
                    // Never grant permissions to a real provider during a test.
                    process.session.answer_permission(&id, None).await?;
                }
                Some(AcpEvent::PromptFinished { stop_reason }) => {
                    proof.finished = true;
                    proof.reason = Some(stop_reason);
                    return Ok(proof);
                }
                Some(AcpEvent::PromptRejected { code }) => {
                    proof.remote_error = Some(code);
                    return Ok(proof);
                }
                None => {}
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
    let Some(node) = node_executable() else {
        println!("MANAGEMENT_ACP_MCP {}", json!({"stage":"nodeUnavailable"}));
        return;
    };
    let root = tempfile::tempdir().unwrap();
    for (index, provider) in ManagementProvider::ALL.into_iter().enumerate() {
        let cwd = root.path().join(format!("provider-{index}"));
        std::fs::create_dir(&cwd).unwrap();
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let fixture = cwd.join("diagnostic.cjs");
        let marker = cwd.join("evidence.txt");
        std::fs::write(&fixture, MCP_FIXTURE).unwrap();
        let mut result = json!({"stage":"initialize","handshakeVerified":false,
            "sessionVerified":false,"promptVerified":false,"exactReply":false,
            "mcpInitialized":false,"mcpListed":false,"mcpCalled":false,"cleanupConfirmed":false});
        if let Ok(exe) = resolve_preset(provider, None) {
            let checked:Result<(),AcpError>=async{
                let mut process=AcpProcess::spawn(provider,&exe,&cwd,env!("CARGO_PKG_VERSION")).await?;
                result["handshakeVerified"]=json!(true);
                let servers=[StdioMcpServer{
                    name:"alera-diagnostic".into(),
                    command:node.to_str().ok_or(AcpError::InvalidLaunch)?.into(),
                    args:vec![fixture.to_str().ok_or(AcpError::InvalidLaunch)?.into(),
                        marker.to_str().ok_or(AcpError::InvalidLaunch)?.into(),nonce.clone()],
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
                    prompt_evidence(&mut process,"This is an isolated diagnostic. Use only the alera-diagnostic MCP tool diagnostic_ping with empty arguments, once. Do not run commands, access files, browse, use other tools or ask for permissions. Return exactly the text supplied by diagnostic_ping, with no explanation. If the tool is unavailable, reply TOOL_UNAVAILABLE.").await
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
        );
        // No actual session IDs, raw replies, provider config, or nonce logs.
        println!(
            "MANAGEMENT_ACP_MCP {}",
            json!({"provider":provider,"result":result})
        );
    }
}
