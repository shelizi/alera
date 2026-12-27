//! Native Text Actions transport. Selected text is sent only through
//! bounded stdin framing; no custom shell or Agent command is accepted.
use crate::runtime_bridge::RuntimeCliBridge;
use alera_core::child_process::windowless_command;
use alera_core::native_ai_assist_contract::{NativeAiAssistEdit, NativeAiAssistSnapshot, NativeSummaryModelTestRequest, NativeSummaryModelTestResult};
use serde::Deserialize;
use std::{
    ffi::OsString,
    io::{self, Read, Write},
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub const MAX_SELECTION_BYTES: usize = 64 * 1024;
const MAX_JSON_BYTES: u64 = 512 * 1024;
const CANCEL_GRACE: Duration = Duration::from_secs(8);
pub const NATIVE_DICTATION_MAX_SAMPLES:usize=16_000*120;

fn local_dictation_args(id:&str,fixture:bool)->io::Result<Vec<OsString>>{
    if !alera_core::whisper_models::MODELS.iter().any(|model|model.id==id){
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"Unknown Whisper model"));
    }
    let mut command="native-local-dictation";
    if fixture{
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        {command="native-local-dictation-fixture";}
        #[cfg(not(all(feature="workbench-graph-smoke",debug_assertions)))]
        {return Err(io::Error::new(io::ErrorKind::Unsupported,"Fixture unavailable"));}
    }
    Ok(vec![command.into(),"--model".into(),id.into()])
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextActionEntry {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub agent_label: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TextActionCatalog {
    pub enabled: bool,
    pub actions: Vec<TextActionEntry>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextActionOutput {
    pub action_id: String,
    pub text: String,
    pub agent_label: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextActionConfig {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub enabled: bool,
    pub agent_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_by_model: std::collections::HashMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TextActionSettingsSnapshot {
    pub revision: i64,
    pub actions: Vec<TextActionConfig>,
}

#[derive(Clone, serde::Serialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
pub enum TextActionEdit {
    Create {
        name: String,
        prompt: String,
    },
    Update {
        id: String,
        name: String,
        prompt: String,
        enabled: bool,
    },
    Delete {
        id: String,
    },
    Move {
        id: String,
        direction: i8,
    },
}

fn parse_ai_assist_settings(bytes: &[u8]) -> io::Result<NativeAiAssistSnapshot> {
    let snapshot: NativeAiAssistSnapshot = serde_json::from_slice(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid AI Assist settings response"))?;
    if snapshot.revision < 0 || !(10..=600).contains(&snapshot.timeout_seconds)
        || !alera_core::native_ai_assist_contract::AI_ASSIST_AGENTS.contains(&snapshot.agent.as_str())
        || snapshot.commit_agent.as_ref().is_some_and(|agent| !alera_core::native_ai_assist_contract::AI_ASSIST_AGENTS.contains(&agent.as_str()))
        || snapshot.operations.values().any(|operation| operation.agent.as_ref().is_some_and(|agent| !alera_core::native_ai_assist_contract::AI_ASSIST_AGENTS.contains(&agent.as_str()))) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid AI Assist settings revision or agent"));
    }
    Ok(snapshot)
}

fn parse_settings(bytes: &[u8]) -> io::Result<TextActionSettingsSnapshot> {
    let snapshot: TextActionSettingsSnapshot = serde_json::from_slice(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid Text Actions settings"))?;
    let mut ids = std::collections::HashSet::new();
    if snapshot.revision < 0
        || snapshot.actions.len() > 256
        || snapshot
            .actions
            .iter()
            .any(|a| !valid_id(&a.id) || !ids.insert(&a.id))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Text Actions settings revision or IDs",
        ));
    }
    Ok(snapshot)
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

fn frame(text: &str) -> io::Result<Vec<u8>> {
    if text.is_empty() || text.len() > MAX_SELECTION_BYTES || text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Select 1–64 KiB of valid text",
        ));
    }
    let mut bytes = Vec::with_capacity(4 + text.len());
    bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
    Ok(bytes)
}

fn args_for(runtime: &Path, id: Option<&str>) -> Vec<OsString> {
    let mut args = vec![
        "ai-assist".into(),
        "--no-start".into(),
        "--json".into(),
        "--runtime-dir".into(),
        runtime.as_os_str().to_os_string(),
    ];
    match id {
        Some(id) => args.extend(["text-action".into(), "--action-id".into(), id.into()]),
        None => args.push("text-actions".into()),
    }
    args
}

fn settings_args(runtime: &Path, revision: Option<i64>) -> Vec<OsString> {
    let mut args = args_for(runtime, None);
    args.pop();
    match revision {
        Some(revision) => args.extend([
            "text-actions-edit".into(),
            "--expected-revision".into(),
            revision.to_string().into(),
        ]),
        None => args.push("text-actions-settings".into()),
    }
    args
}

impl RuntimeCliBridge {
    pub fn ai_assist_settings(&self) -> io::Result<NativeAiAssistSnapshot> {
        let mut args = args_for(self.agent_cli_paths().1, None);
        args.pop();
        args.push("settings".into());
        let bytes = self.text_action_request(args, None, &AtomicBool::new(false), Duration::from_secs(15))?;
        parse_ai_assist_settings(&bytes)
    }

    pub fn edit_ai_assist_settings(&self, revision: i64, edit: &NativeAiAssistEdit) -> io::Result<NativeAiAssistSnapshot> {
        if revision < 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid AI Assist revision")); }
        let json = serde_json::to_string(edit)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid AI Assist edit"))?;
        let mut args = args_for(self.agent_cli_paths().1, None);
        args.pop();
        args.extend(["settings-edit".into(), "--expected-revision".into(), revision.to_string().into()]);
        let bytes = self.text_action_request(args, Some(frame(&json)?), &AtomicBool::new(false), Duration::from_secs(30))?;
        let snapshot = parse_ai_assist_settings(&bytes)?;
        if snapshot.revision != revision.saturating_add(1) || !snapshot.initialized
            || matches!(edit, NativeAiAssistEdit::Operation { target, .. } if !snapshot.operations.contains_key(target)) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "AI Assist readback changed; refresh"));
        }
        Ok(snapshot)
    }

    /// Manual, quota-consuming test of the exact saved summary settings.
    /// The CLI and Host each validate the reviewed identity before inference.
    pub fn test_summary_model(&self, request: &NativeSummaryModelTestRequest, timeout_seconds: u64) -> io::Result<NativeSummaryModelTestResult> {
        if request.revision < 0 || !(10..=600).contains(&timeout_seconds) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid summary model test request"));
        }
        let mut args=args_for(self.agent_cli_paths().1,None);
        args.pop();
        args.extend(["summary-model-test".into(),"--confirm-test".into()]);
        let json=serde_json::to_string(request).map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"Invalid summary model test request"))?;
        let bytes=self.text_action_request(args,Some(frame(&json)?),&AtomicBool::new(false),Duration::from_secs(timeout_seconds+50))?;
        let result:NativeSummaryModelTestResult=serde_json::from_slice(&bytes)
            .map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"Invalid summary model diagnostic response"))?;
        if &result.request!=request || result.elapsed_ms>(timeout_seconds+50)*1000 {
            return Err(io::Error::new(io::ErrorKind::InvalidData,"Summary model diagnostic response does not match saved settings"));
        }
        Ok(result)
    }

    pub fn text_action_settings(
        &self,
        canceled: &AtomicBool,
    ) -> io::Result<TextActionSettingsSnapshot> {
        let (_, runtime) = self.agent_cli_paths();
        parse_settings(&self.text_action_request(
            settings_args(runtime, None),
            None,
            canceled,
            Duration::from_secs(15),
        )?)
    }

    pub fn edit_text_action_settings(
        &self,
        revision: i64,
        edit: &TextActionEdit,
    ) -> io::Result<TextActionSettingsSnapshot> {
        if revision < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid Text Actions revision",
            ));
        }
        let json = serde_json::to_string(edit)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid Text Action edit"))?;
        let (_, runtime) = self.agent_cli_paths();
        let bytes = self.text_action_request(
            settings_args(runtime, Some(revision)),
            Some(frame(&json)?),
            &AtomicBool::new(false),
            Duration::from_secs(30),
        )?;
        let snapshot = parse_settings(&bytes)?;
        if snapshot.revision != revision.saturating_add(1) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Text Actions readback changed; refresh",
            ));
        }
        Ok(snapshot)
    }

    pub fn list_text_actions(&self, canceled: &AtomicBool) -> io::Result<TextActionCatalog> {
        let bytes = self.text_action_request(
            args_for(self.agent_cli_paths().1, None),
            None,
            canceled,
            Duration::from_secs(15),
        )?;
        let mut catalog: TextActionCatalog = serde_json::from_slice(&bytes).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "Invalid Text Actions catalog")
        })?;
        if catalog.actions.len() > 256
            || catalog.actions.iter().any(|a| {
                !valid_id(&a.id)
                    || a.name.trim().is_empty()
                    || a.name.len() > 512
                    || a.name.chars().any(char::is_control)
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid Text Actions catalog",
            ));
        }
        let mut ids = std::collections::HashSet::new();
        if catalog.actions.iter().any(|a| !ids.insert(a.id.clone())) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Duplicate Text Action ID",
            ));
        }
        if !catalog.enabled {
            catalog.actions.clear();
        }
        Ok(catalog)
    }

    pub fn run_text_action(
        &self,
        id: &str,
        selected: &str,
        canceled: &AtomicBool,
    ) -> io::Result<TextActionOutput> {
        if !valid_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid Text Action ID",
            ));
        }
        let bytes = self.text_action_request(
            args_for(self.agent_cli_paths().1, Some(id)),
            Some(frame(selected)?),
            canceled,
            Duration::from_secs(650),
        )?;
        let result: TextActionOutput = serde_json::from_slice(&bytes).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "Invalid Text Action response")
        })?;
        if result.action_id != id
            || result.text.trim().is_empty()
            || result.text.len() > MAX_SELECTION_BYTES
            || result.text.contains('\0')
            || !alera_core::native_ai_assist_contract::is_supported_ai_assist_agent_label(
                &result.agent_label,
            )
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Stale or invalid Text Action response",
            ));
        }
        Ok(result)
    }

    pub fn native_speech_plan(&self)->io::Result<Option<alera_core::native_ai_assist_contract::NativeSpeechPlan>>{
        use alera_core::native_ai_assist_contract::NativeSpeechPlan;
        let (_,runtime)=self.agent_cli_paths();
        let args=vec!["native-speech-processing".into(),"--runtime-dir".into(),runtime.as_os_str().to_owned()];
        let bytes=self.text_action_request(args,None,&AtomicBool::new(false),Duration::from_secs(15))?;
        let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|io::Error::other("Invalid speech plan reply"))?;
        let plan:Option<NativeSpeechPlan>=serde_json::from_value(value.get("plan").ok_or_else(||io::Error::other("Missing speech plan"))?.clone())
            .map_err(|_|io::Error::other("Invalid speech plan"))?;
        if plan.as_ref().is_some_and(|p|!p.valid()){return Err(io::Error::other("Unsupported speech plan"));}
        Ok(plan)
    }

    pub fn native_speech_process(&self,plan:&alera_core::native_ai_assist_contract::NativeSpeechPlan,text:&str,canceled:&AtomicBool)->io::Result<String>{
        use alera_core::native_ai_assist_contract::{NativeSpeechPlan,NativeSpeechRequest,valid_native_speech_text};
        if !plan.valid()||!valid_native_speech_text(text){return Err(io::Error::other("Invalid speech processing request"));}
        let request=NativeSpeechRequest{plan:plan.clone(),text:text.to_owned()};
        let mut bytes=serde_json::to_vec(&request).map_err(|_|io::Error::other("Invalid speech processing input"))?;
        if bytes.len()>512*1024{return Err(io::Error::other("Speech processing input too large"));}
        let mut frame=Vec::from((bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(&bytes);bytes.fill(0);
        let (_,runtime)=self.agent_cli_paths();
        let args=vec!["native-speech-processing".into(),"--runtime-dir".into(),runtime.as_os_str().to_owned(),"--confirm-processing".into()];
        let bytes=self.text_action_request(args,Some(frame),canceled,Duration::from_secs(plan.timeout_seconds+15))
            .map_err(|_|io::Error::other("Speech processing cancelled or unavailable"))?;
        let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|io::Error::other("Invalid speech processing response"))?;
        let reply=serde_json::from_value::<NativeSpeechPlan>(value["plan"].clone()).ok();
        if value["status"]!="processed"||reply.as_ref()!=Some(plan){return Err(io::Error::other("Speech processing failed or settings changed"));}
        let text=value["text"].as_str().filter(|text|valid_native_speech_text(text))
            .ok_or_else(||io::Error::other("Invalid processed transcript"))?;
        Ok(text.trim().to_owned())
    }

    pub fn native_remote_dictation_credential(&self,edit:alera_core::native_remote_dictation_contract::RemoteCredentialEdit)
        ->io::Result<alera_core::native_remote_dictation_contract::RemoteDictationSnapshot>{
        use alera_core::native_remote_dictation_contract::{RemoteCredentialAction,RemoteCredentialStatus,RemoteDictationSnapshot};
        if !edit.valid_shape(){return Err(io::Error::other("Invalid credential input"));}
        let status=match &edit.action{RemoteCredentialAction::Save{..}=>RemoteCredentialStatus::Matched,RemoteCredentialAction::Clear=>RemoteCredentialStatus::Missing};
        let mut bytes=serde_json::to_vec(&edit).map_err(|_|io::Error::other("Invalid credential input"))?;
        if bytes.len()>16*1024{bytes.fill(0);return Err(io::Error::other("Credential input too large"));}
        let mut frame=Vec::from((bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(&bytes);bytes.fill(0);
        let expected=edit.expected;
        drop(edit.action);
        let (_,runtime)=self.agent_cli_paths();
        let args=vec!["native-remote-dictation-credential".into(),"--runtime-dir".into(),runtime.as_os_str().to_owned(),"--confirm-credential".into()];
        let bytes=self.text_action_request(args,Some(frame),&AtomicBool::new(false),Duration::from_secs(15))
            .map_err(|_|io::Error::other("Credential change failed or settings changed; refresh and retry"))?;
        let snapshot:RemoteDictationSnapshot=serde_json::from_slice(&bytes).map_err(|_|io::Error::other("Invalid credential status"))?;
        if snapshot.config!=expected||snapshot.credential!=status{return Err(io::Error::other("Credential readback changed; refresh"));}
        Ok(snapshot)
    }

    pub fn native_remote_dictation_settings(&self,edit:Option<&alera_core::native_remote_dictation_contract::RemoteDictationEdit>)
        ->io::Result<alera_core::native_remote_dictation_contract::RemoteDictationSnapshot>{
        use alera_core::native_remote_dictation_contract::RemoteDictationSnapshot;
        let (_,runtime)=self.agent_cli_paths();
        let mut args=vec!["native-remote-dictation-settings".into(),"--runtime-dir".into(),runtime.as_os_str().to_owned()];
        let input=if let Some(edit)=edit{
            args.push("--save".into());
            let bytes=serde_json::to_vec(edit).map_err(|_|io::Error::other("Invalid remote settings edit"))?;
            if bytes.is_empty()||bytes.len()>16*1024{return Err(io::Error::other("Remote settings edit too large"));}
            let mut frame=Vec::from((bytes.len() as u32).to_le_bytes());
            frame.extend_from_slice(&bytes);
            Some(frame)
        }else{None};
        let bytes=self.text_action_request(args,input,&AtomicBool::new(false),Duration::from_secs(15))
            .map_err(|_|io::Error::other("Remote settings unavailable, invalid, or changed in Classic. Refresh and retry."))?;
        let snapshot:RemoteDictationSnapshot=serde_json::from_slice(&bytes)
            .map_err(|_|io::Error::other("Remote settings response unavailable"))?;
        snapshot.config.validate_shape().map_err(io::Error::other)?;
        if edit.is_some_and(|edit|edit.next!=snapshot.config){return Err(io::Error::other("Remote settings changed; refresh and retry"));}
        Ok(snapshot)
    }

    /// The caller must have explicitly approved this exact saved plan.
    /// All request fields and audio go through bounded stdin, never argv.
    pub fn native_remote_dictation_transcribe(
        &self,plan:&alera_core::native_remote_dictation_contract::RemoteDictationPlan,
        mut samples:Vec<i16>,canceled:&AtomicBool
    )->io::Result<String>{
        if samples.is_empty()||samples.len()>NATIVE_DICTATION_MAX_SAMPLES{
            samples.fill(0);return Err(io::Error::other("Invalid microphone sample count"));
        }
        let expected_duration=(samples.len() as u64*1000/16_000) as i64;
        let encoded=serde_json::to_vec(plan).map_err(|_|io::Error::other("Invalid reviewed remote plan"))?;
        if encoded.is_empty()||encoded.len()>16*1024{
            samples.fill(0);return Err(io::Error::other("Remote transcription configuration too large"));
        }
        let mut frame=Vec::with_capacity(8+encoded.len()+samples.len()*2);
        frame.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
        frame.extend_from_slice(&encoded);
        frame.extend_from_slice(&((samples.len()*2) as u32).to_le_bytes());
        for sample in &samples{frame.extend_from_slice(&sample.to_le_bytes());}
        samples.fill(0);
        let (_,runtime)=self.agent_cli_paths();
        let args=vec!["native-remote-dictation".into(),"--runtime-dir".into(),runtime.as_os_str().to_owned(),"--confirm-remote".into()];
        let bytes=self.text_action_request(args,Some(frame),canceled,Duration::from_secs(plan.timeout_seconds.clamp(5,300)+15))
            .map_err(|_|io::Error::other("Remote transcription cancelled, timed out or unavailable."))?;
        let result:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|io::Error::other("Invalid remote reply"))?;
        let provider=if plan.engine=="openAiCompatible"{"openai-compatible"}else{"codex-subscription"};
        if result["status"]!="transcribed"||result["providerId"]!=provider||result["durationMillis"].as_i64()!=Some(expected_duration){
            return Err(io::Error::other("Remote transcription failed. Check settings, consent, credentials and connection."));
        }
        let text=result["text"].as_str().filter(|text|!text.trim().is_empty()&&text.len()<=MAX_SELECTION_BYTES
            && !text.chars().any(|ch|ch.is_control()&&!matches!(ch,'\n'|'\r'|'\t')))
            .ok_or_else(||io::Error::other("Invalid remote transcript"))?;
        Ok(text.trim().to_owned())
    }

    /// Probe the exact matching CLI before any microphone is opened.
    pub fn native_local_dictation_probe(&self,id:&str,fixture:bool,canceled:&AtomicBool)->io::Result<bool>{
        let mut args=local_dictation_args(id,fixture)?;
        args.push("--probe".into());
        let bytes=self.text_action_request(args,None,canceled,Duration::from_secs(10))?;
        let result:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"Invalid dictation capability reply"))?;
        if result["status"]!="capabilities"||result["model"]!=id{
            return Err(io::Error::other("Local dictation capability unavailable"));
        }
        if result["available"]!=true{return Err(io::Error::new(io::ErrorKind::Unsupported,"Runtime CLI needs a local-whisper build"));}
        Ok(result["installed"]==true)
    }

    /// Bounded stdin PCM frame, then retained stdin cancellation lease.
    /// No transcript or audio is sent to the Host PTY or any remote engine.
    pub fn native_local_dictation_transcribe(
        &self,id:&str,language:Option<&str>,mut samples:Vec<i16>,timeout:u64,fixture:bool,canceled:&AtomicBool
    )->io::Result<String>{
        let mut args=local_dictation_args(id,fixture)?;
        if !fixture{
            args.push("--confirm-transcription".into());
            if let Some(language)=language{
                args.extend(["--language".into(),language.into()]);
            }
        }
        if samples.is_empty()||samples.len()>NATIVE_DICTATION_MAX_SAMPLES{
            samples.fill(0);
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"Invalid microphone sample count"));
        }
        let expected_duration=(samples.len() as u64*1000/16_000) as i64;
        let mut frame=Vec::with_capacity(4+samples.len()*2);
        frame.extend_from_slice(&((samples.len()*2) as u32).to_le_bytes());
        for sample in &samples{frame.extend_from_slice(&sample.to_le_bytes());}
        samples.fill(0);
        drop(samples);
        let bytes=self.text_action_request(args,Some(frame),canceled,Duration::from_secs(timeout.clamp(5,300)))?;
        let result:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"Invalid transcription reply"))?;
        if result["model"]!=id{return Err(io::Error::other("Unexpected model response"));}
        if result["status"]!="transcribed"{
            let message=match result["status"].as_str(){
                Some("noSpeech")=>"No speech detected.",
                Some("busy")=>"Whisper model is being used by another process.",
                Some("modelUnavailable")=>"Whisper model is missing or failed verification.",
                Some("cancelled")=>"Transcription cancelled.",
                Some("unavailable")=>"Runtime CLI needs a local-whisper build.",
                _=>"Local Whisper transcription failed.",
            };
            return Err(io::Error::other(message));
        }
        let text=result["text"].as_str().filter(|text|!text.trim().is_empty()&&text.len()<=MAX_SELECTION_BYTES
            && !text.chars().any(|ch|ch.is_control()&&!matches!(ch,'\n'|'\r'|'\t')))
            .ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"Invalid transcript text"))?;
        if result["durationMillis"].as_i64()!=Some(expected_duration){
            return Err(io::Error::new(io::ErrorKind::InvalidData,"Transcript audio duration did not match recording"));
        }
        Ok(text.trim().to_owned())
    }

    /// Uses the bounded child/lease transport, never a user supplied URL or path.
    pub fn whisper_model_download(&self, id:&str, canceled:&AtomicBool)->io::Result<String>{
        if !alera_core::whisper_models::MODELS.iter().any(|m|m.id==id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"Unknown Whisper model"));
        }
        let args=vec!["whisper-model-download".into(),"--model".into(),id.into(),"--confirm-download".into(),"--stdin-lease".into()];
        self.whisper_download_request(args,id,canceled)
    }

    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
    pub fn whisper_model_fixture_download(&self,id:&str,root:&Path,port:u16,canceled:&AtomicBool)->io::Result<String>{
        let args=vec!["whisper-model-fixture-download".into(),"--model".into(),id.into(),"--fixture-root".into(),
            root.as_os_str().to_owned(),"--port".into(),port.to_string().into()];
        self.whisper_download_request(args,id,canceled)
    }

    fn whisper_download_request(&self,args:Vec<OsString>,id:&str,canceled:&AtomicBool)->io::Result<String>{
        let bytes=self.leased_cli_request(args,Some(Vec::new()),canceled,Duration::from_secs(3650),true)?;
        let result:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"Invalid Whisper transfer response"))?;
        if result["model"]!=id{return Err(io::Error::new(io::ErrorKind::InvalidData,"Wrong Whisper model response"));}
        let status=result["status"].as_str().filter(|s|matches!(*s,"installed"|"paused"|"busy"|"failed"|"classicRequired"|"storageUnavailable"))
            .ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"Unknown Whisper transfer status"))?;
        Ok(status.to_owned())
    }

    // Blocking worker only. Write the frame concurrently with stdout drain,
    // and retain the stdin pipe as a cancellation lease after the write.
    pub fn reading_diff_plan(&self, revision: i64, prompt: &str, canceled: &AtomicBool) -> io::Result<String> {
        let mut args = args_for(self.agent_cli_paths().1, None);
        args.pop();
        args.extend(["reading-diff".into(), "--expected-revision".into(), revision.to_string().into(), "--confirm".into()]);
        let bytes = self.text_action_request(args, Some(frame(prompt)?), canceled, Duration::from_secs(650))?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        value["plan"].as_str().map(str::to_owned)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Missing reading diff plan"))
    }

    pub fn resource_snapshot(&self, expanded: bool) -> io::Result<crate::resource_monitor::Snapshot> {
        let pid = std::process::id();
        let mut payload = serde_json::json!({
            "appPid": pid,
            "intervalMs": if expanded { 2000 } else { 15000 },
        });
        if let Some(created) = crate::resource_monitor::creation() {
            payload["appCreationFiletime"] = serde_json::json!(created.to_string());
        }
        let value = self.rpc_json_with_fallback(
            "resources.snapshot",
            payload,
            || {
                let mut args = vec![
                    OsString::from("quota"), "--no-start".into(), "--json".into(), "--runtime-dir".into(),
                    self.agent_cli_paths().1.as_os_str().to_owned(), "resources".into(),
                    "--app-pid".into(), pid.to_string().into(),
                ];
                if let Some(created) = crate::resource_monitor::creation() {
                    args.extend(["--app-creation".into(), created.to_string().into()]);
                }
                if expanded {
                    args.push("--expanded".into());
                }
                let bytes = self.text_action_request(args, None, &AtomicBool::new(false), Duration::from_secs(6))?;
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            },
        )?;
        let bytes = serde_json::to_vec(&value)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        crate::resource_monitor::parse(&bytes, pid)
    }

    fn text_action_request(
        &self,
        args: Vec<OsString>,
        input: Option<Vec<u8>>,
        canceled: &AtomicBool,
        limit: Duration,
    ) -> io::Result<Vec<u8>> {
        self.leased_cli_request(args,input,canceled,limit,false)
    }

    // Transfers may acknowledge a requested pause with a validated final
    // result. Ordinary text actions retain their discard-on-cancel behavior.
    fn leased_cli_request(
        &self,args:Vec<OsString>,input:Option<Vec<u8>>,canceled:&AtomicBool,
        limit:Duration,accept_cancel_ack:bool,
    )->io::Result<Vec<u8>>{
        if canceled.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Text Action cancelled",
            ));
        }
        let (exe, runtime) = self.agent_cli_paths();
        if !runtime.join("host.json").is_file() && !runtime.join("runtime-host.json").is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Classic Runtime Host is offline",
            ));
        }
        let mut child = windowless_command(exe)
            .args(args)
            .env_remove("ALERA_WORKSPACE_ID")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (output_tx, output_rx) = mpsc::sync_channel(1);
        let stdout = child.stdout.take().expect("piped stdout");
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let result = stdout
                .take(MAX_JSON_BYTES + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes);
            let _ = output_tx.send(result);
        });
        let (lease_tx, lease_rx) = mpsc::sync_channel(1);
        let mut awaiting_lease = input.is_some();
        if let Some(mut input) = input {
            let mut pipe = child.stdin.take().expect("piped stdin");
            thread::spawn(move || {
                let result = pipe.write_all(&input).map(|_| pipe);
                input.fill(0);
                let _ = lease_tx.send(result);
            });
        } else {
            drop(lease_tx);
        }
        let start = Instant::now();
        let mut lease = None;
        let mut cancel_at = None;
        let mut write_error = false;
        let exit = loop {
            if awaiting_lease {
                match lease_rx.try_recv() {
                    Ok(Ok(pipe)) => {
                        awaiting_lease = false;
                        if cancel_at.is_none() {
                            lease = Some(pipe);
                        }
                    }
                    Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                        awaiting_lease = false;
                        write_error = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if canceled.load(Ordering::Acquire) || start.elapsed() >= limit || write_error {
                if cancel_at.is_none() {
                    lease.take();
                    cancel_at = Some(Instant::now());
                }
                if cancel_at.is_some_and(|at| at.elapsed() >= CANCEL_GRACE) {
                    let _ = child.kill();
                    break child.wait()?;
                }
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => thread::sleep(Duration::from_millis(40)),
                Err(error) => {
                    lease.take();
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            }
        };
        drop(lease);
        if canceled.load(Ordering::Acquire) && !accept_cancel_ack {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Text Action cancelled",
            ));
        }
        if start.elapsed() >= limit {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Text Action timed out",
            ));
        }
        if write_error || !exit.success() {
            return Err(io::Error::other(
                "Text Action refused; check compatible CLI, Host and Classic AI Assist settings",
            ));
        }
        let bytes = output_rx
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| {
                io::Error::new(io::ErrorKind::TimedOut, "Text Action output unavailable")
            })??;
        if bytes.len() as u64 > MAX_JSON_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Text Action response exceeds limit",
            ));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_action_transport_uses_only_id_and_framed_selection() {
        let text = "私人文字🦀\r\n";
        let bytes = frame(text).unwrap();
        assert_eq!(
            u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize,
            text.len()
        );
        assert_eq!(&bytes[4..], text.as_bytes());
        let args = args_for(Path::new("C:/runtime"), Some("rewrite"));
        assert!(args.iter().any(|value| value == "--no-start"));
        assert!(args.iter().any(|value| value == "rewrite"));
        assert!(!args
            .iter()
            .any(|value| value.to_string_lossy().contains(text)));
        assert!(frame("").is_err());
        assert!(frame("\0").is_err());
        assert!(frame(&"x".repeat(MAX_SELECTION_BYTES + 1)).is_err());
    }

    #[test]
    fn text_action_cancellation_rejects_before_starting_missing_host() {
        let root = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(root.path().join("missing.exe"), root.path());
        let canceled = AtomicBool::new(true);
        assert_eq!(
            bridge.list_text_actions(&canceled).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(
            bridge
                .run_text_action("rewrite", "text", &canceled)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
    }
}
