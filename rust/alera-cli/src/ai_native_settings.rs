//! Native AI Assist settings only. A running authenticated Host is required;
//! no settings update executes a command or starts a Host.
use super::*;
use alera_core::runtime::{apply_native_ai_assist_edit, NativeAiAssistEdit, NativeAiAssistSnapshot};
use std::path::Path;
use alera_core::native_ai_assist_contract::{NativeSummaryModelTestRequest, NativeSummaryModelTestResult, NativeSummaryModelTestStatus as TestStatus};

const MAX_EDIT_BYTES: usize = 64 * 1024;
const MAX_SNAPSHOT_BYTES: usize = 512 * 1024;

fn snapshot(response: &Value) -> Result<(NativeAiAssistSnapshot, RuntimeAiAssistSettings)> {
    let revision = response.get("revision").and_then(Value::as_i64)
        .filter(|r| *r >= 0).ok_or_else(|| anyhow!("Host AI Assist revision unavailable"))?;
    let encoded = response.get("aiTextGeneration").ok_or_else(|| anyhow!("Host AI Assist settings unavailable"))?;
    let initialized = !encoded.is_null();
    let settings = if initialized {
        serde_json::from_value::<RuntimeAiAssistSettings>(encoded.clone()).map_err(|_| anyhow!("Invalid Host AI Assist settings"))?
    } else { RuntimeAiAssistSettings::default() }.normalized();
    validate_ai_assist_settings(&settings)?;
    let projection = NativeAiAssistSnapshot::from_settings(revision, initialized, &settings);
    if serde_json::to_vec(&projection)?.len() > MAX_SNAPSHOT_BYTES {
        bail!("AI Assist settings exceed Native bounds");
    }
    Ok((projection, settings))
}

pub(super) async fn get(runtime: &Path) -> Result<Value> {
    let mut host = RuntimeHostRpcClient::connect(runtime).await?
        .ok_or_else(|| anyhow!("Existing Runtime Host is offline"))?;
    let response = host.request_value("runtimeSettings.get", &json!({})).await
        .map_err(|_| anyhow!("AI Assist settings unavailable"))?;
    Ok(serde_json::to_value(snapshot(&response)?.0)?)
}

async fn read_frame<T: serde::de::DeserializeOwned, R: AsyncRead + Unpin>(reader: &mut R) -> Result<T> {
    let mut header = [0; 4];
    reader.read_exact(&mut header).await.context("Missing AI Assist edit frame")?;
    let length = u32::from_le_bytes(header) as usize;
    if length == 0 || length > MAX_EDIT_BYTES { bail!("Invalid AI Assist edit size"); }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await.context("Incomplete AI Assist edit frame")?;
    serde_json::from_slice(&bytes).map_err(|_| anyhow!("Invalid AI Assist input"))
}

async fn read_edit<R: AsyncRead + Unpin>(reader: &mut R) -> Result<NativeAiAssistEdit> {
    read_frame(reader).await
}

fn summary_test_error(error: &str) -> TestStatus {
    // Exact allowlist of the existing Host's sanitized diagnostics. Never
    // include arbitrary RPC messages, model output, stderr or secrets.
    match error {
        "Host summary settings differ from this screen; save or refresh settings and retry" => TestStatus::SettingsChanged,
        "Enable AI Assist and choose Codex, Claude, Pi or Vibe for Agent Work Reports" => TestStatus::Unavailable,
        "Agent authentication failed; check login, account and model permissions" => TestStatus::Authentication,
        "Agent quota or rate limit reached" => TestStatus::Quota,
        "Agent CLI could not start; check installation and Runtime Host PATH" => TestStatus::AgentMissing,
        "AI Assist timed out; check the model or increase the timeout" => TestStatus::Timeout,
        "Model request failed; verify the selected model is supported by the account" => TestStatus::ModelFailed,
        "Model responded but did not pass the synthetic generation test" => TestStatus::UnexpectedResponse,
        _ => TestStatus::Failed,
    }
}

pub(super) async fn test_summary_model<R: AsyncRead + Unpin>(runtime: &Path, confirmed: bool, mut reader: R) -> Result<Value> {
    if !confirmed { bail!("Explicit model test confirmation required"); }
    let request: NativeSummaryModelTestRequest = tokio::time::timeout(Duration::from_secs(10),read_frame(&mut reader)).await
        .map_err(|_|anyhow!("AI Assist diagnostic input timed out"))??;
    // Validate against the authoritative saved settings before making a
    // quota-consuming call. The Host also checks the expected identity.
    let started=std::time::Instant::now();
    let result=|status,elapsed_ms|serde_json::to_value(NativeSummaryModelTestResult{
        request:request.clone(),status,elapsed_ms,
    }).map_err(anyhow::Error::from);
    let elapsed=||started.elapsed().as_millis() as u64;
    let Some(mut host)=RuntimeHostRpcClient::connect(runtime).await? else {
        return result(TestStatus::Failed,elapsed());
    };
    let current=host.request_value_with_deadline("runtimeSettings.get",&json!({}),5_000).await
        .map_err(|_|anyhow!("AI Assist diagnostic settings unavailable"))?;
    let (projection,_)=snapshot(&current)?;
    if projection.revision!=request.revision {
        return result(TestStatus::SettingsChanged,elapsed());
    }
    let Some(expected)=projection.summary_model_test_request() else {
        return result(TestStatus::Unavailable,elapsed());
    };
    if expected!=request {
        return result(TestStatus::SettingsChanged,elapsed());
    }
    let diagnostic_timeout=Duration::from_secs(projection.timeout_seconds+30);
    let reply=tokio::time::timeout(diagnostic_timeout,host.request_value("aiText.agentWorkReport.testModel",&json!({
        "confirmTest":true,"expectedAgent":request.agent,"expectedModel":request.model,"expectedThinking":request.thinking,
    }))).await;
    let reply=match reply {
        Ok(Ok(value))=>value,
        Ok(Err(error))=>return result(summary_test_error(&error.to_string()),elapsed()),
        Err(_)=>return result(TestStatus::Timeout,elapsed()),
    };
    let Some(host_elapsed)=reply["elapsedMs"].as_u64().filter(|v|*v<=diagnostic_timeout.as_millis() as u64) else {
        return result(TestStatus::UnexpectedResponse,elapsed());
    };
    if reply["passed"]!=true || reply["agent"].as_str()!=Some(request.agent.as_str()) || reply["model"].as_str()!=Some(request.model.as_str()) {
        return result(TestStatus::UnexpectedResponse,elapsed());
    }
    // Do not display success for a settings revision changed during inference.
    let saved=host.request_value_with_deadline("runtimeSettings.get",&json!({}),5_000).await
        .map_err(|_|anyhow!("AI Assist diagnostic readback unavailable"))?;
    let (saved,_)=snapshot(&saved)?;
    if saved.summary_model_test_request().as_ref()!=Some(&request) {
        return result(TestStatus::SettingsChanged,elapsed());
    }
    result(TestStatus::Passed,host_elapsed)
}

pub(super) async fn edit<R: AsyncRead + Unpin>(runtime: &Path, expected: i64, mut reader: R) -> Result<Value> {
    if expected < 0 { bail!("Invalid AI Assist settings revision"); }
    let edit = tokio::time::timeout(Duration::from_secs(10), read_edit(&mut reader)).await
        .map_err(|_| anyhow!("AI Assist settings input timed out"))??;
    let mut host = RuntimeHostRpcClient::connect(runtime).await?
        .ok_or_else(|| anyhow!("Existing Runtime Host is offline"))?;
    let response = host.request_value("runtimeSettings.get", &json!({})).await
        .map_err(|_| anyhow!("AI Assist settings unavailable"))?;
    let (current, settings) = snapshot(&response)?;
    if current.revision != expected { bail!("AI Assist settings changed; refresh and retry"); }
    let next = apply_native_ai_assist_edit(settings, edit)?;
    let response = host.request_value("runtimeSettings.update", &json!({
        "expectedRevision":expected, "aiTextGeneration":next
    })).await.map_err(|_| anyhow!("AI Assist edit refused; refresh before retrying"))?;
    let (readback, saved) = snapshot(&response)?;
    if readback.revision != expected.saturating_add(1) || !readback.initialized || saved != next {
        bail!("AI Assist readback changed; refresh before editing");
    }
    Ok(serde_json::to_value(readback)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_ai_assist_snapshot_requires_revision_and_explicit_settings_field() {
        assert!(snapshot(&json!({"revision":1})).is_err());
        assert!(snapshot(&json!({"aiTextGeneration":null})).is_err());
        let (p, settings) = snapshot(&json!({"revision":4,"aiTextGeneration":null})).unwrap();
        assert!(!p.initialized && p.revision == 4);
        assert_eq!(settings, RuntimeAiAssistSettings::default());
        let (p, _) = snapshot(&json!({"revision":5,"aiTextGeneration":{
            "agent":"claude","customCommand":"private",
            "instructionsByOperation":{"agentTitle":"reviewed title prompt","agentWorkReport":"reviewed report prompt","speechMessage":"reviewed speech prompt","branchName":"private prompt","commitMessage":"public commit"}
        }})).unwrap();
        let encoded = serde_json::to_string(&p).unwrap();
        assert!(p.initialized && p.commit_instructions == "public commit");
        assert!(encoded.contains("reviewed title prompt") && encoded.contains("reviewed report prompt") && encoded.contains("reviewed speech prompt"));
        assert!(!encoded.contains("private") && !encoded.contains("branchName"));
    }
    #[test]
    fn summary_model_diagnostic_errors_are_redacted_and_typed() {
        assert_eq!(summary_test_error("Agent authentication failed; check login, account and model permissions"),TestStatus::Authentication);
        assert_eq!(summary_test_error("Agent quota or rate limit reached"),TestStatus::Quota);
        assert_eq!(summary_test_error("Model responded but did not pass the synthetic generation test"),TestStatus::UnexpectedResponse);
        assert_eq!(summary_test_error("arbitrary secret from provider stderr"),TestStatus::Failed);
    }

    #[tokio::test]
    async fn native_ai_assist_edit_frame_refuses_unknown_fields_and_oversize() {
        let payload = br#"{"operation":"setEnabled","enabled":false,"customCommand":"refused"}"#;
        let mut frame = (payload.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(payload);
        assert!(read_edit(&mut frame.as_slice()).await.is_err());
        let payload = br#"{"operation":"setEnabled","enabled":false}"#;
        let mut frame = (payload.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(payload);
        assert_eq!(read_edit(&mut frame.as_slice()).await.unwrap(), NativeAiAssistEdit::SetEnabled{enabled:false});
        assert!(read_edit(&mut ((MAX_EDIT_BYTES + 1) as u32).to_le_bytes().as_slice()).await.is_err());
    }
}
