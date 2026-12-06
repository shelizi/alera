use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use hound::WavReader;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, ok_response};

use super::ai_dictation_credentials::{AiDictationCredentialStore, StoredAiDictationCredential};
use super::ai_dictation_openai::OpenAiDictationRequest;
use super::{ServerActor, ServerCommand};

static ACTIVE_REQUESTS: OnceLock<Mutex<HashMap<String, oneshot::Sender<()>>>> = OnceLock::new();

fn active_requests() -> &'static Mutex<HashMap<String, oneshot::Sender<()>>> {
    ACTIVE_REQUESTS.get_or_init(|| Mutex::new(HashMap::new()))
}

impl ServerActor {
    pub(super) async fn start_ai_dictation(
        &mut self,
        client_id: u64,
        response_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        let request_id = required_string(payload, "requestId")?;
        let engine = payload
            .get("engine")
            .and_then(Value::as_str)
            .unwrap_or("whisper");
        let timeout = request_timeout(payload);
        let audio = RemoteAudioSource::Path(PathBuf::from(required_string(payload, "audioPath")?));
        let model = payload
            .get("modelId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let language = payload
            .get("language")
            .and_then(Value::as_str)
            .map(str::to_string);
        let prompt = payload
            .get("initialPrompt")
            .and_then(Value::as_str)
            .map(str::to_string);
        let job = match engine {
            "openAiCompatible" => {
                let base_url = required_string(payload, "baseUrl")?;
                let model = model
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| HostError::format("modelId is required"))?;
                let origin = super::ai_dictation_openai::provider_origin(&base_url)?;
                let token =
                    token_for_origin(self.ai_dictation_credentials().load().await?, &origin)?;
                RemoteDictationJob::OpenAi {
                    audio,
                    base_url,
                    model,
                    token,
                    language,
                    prompt,
                    timeout,
                }
            }
            "codexSubscription" => {
                let runtime_dir = self.runtime_dir.clone();
                let cwd = runtime_dir.to_string_lossy().to_string();
                let server = self.ensure_codex_server(Some(&cwd)).await?;
                RemoteDictationJob::Codex {
                    server,
                    audio,
                    runtime_dir,
                    model,
                    timeout,
                }
            }
            _ => {
                return Err(HostError::format(
                    "desktop remote AI Dictation requires a remote engine",
                ));
            }
        };
        self.enqueue_ai_dictation_job(client_id, response_id, request_id, job)
    }

    /// Native sends only bounded PCM and the exact destination/settings
    /// explicitly reviewed in the UI. Older clients cannot accidentally use
    /// this route, and the existing Classic/mobile contract is unchanged.
    pub(super) async fn start_native_remote_dictation(
        &mut self,client_id:u64,response_id:i64,payload:&Value
    )->HostResult<()>{
        use alera_core::native_remote_dictation_contract::RemoteDictationPlan;
        if payload["confirmRemote"]!=true{return Err(HostError::format("Explicit remote audio consent required"));}
        let request_id=required_string(payload,"requestId")?;
        if uuid::Uuid::parse_str(&request_id).is_err(){return Err(HostError::format("Invalid Native dictation request ID"));}
        let plan:RemoteDictationPlan=serde_json::from_value(payload["plan"].clone())
            .map_err(|_|HostError::format("Invalid Native remote plan"))?;
        let credentials=self.ai_dictation_credentials();
        // Recheck authoritative settings before opening a Codex server or
        // accepting the audio for deferred network work.
        let _=checked_native_plan(&self.runtime_store,&credentials,&plan).await?;
        let pcm=decode_native_pcm(payload)?;
        let codex=if plan.engine=="codexSubscription"{
            let cwd=self.runtime_dir.to_string_lossy().to_string();
            Some(self.ensure_codex_server(Some(&cwd)).await?)
        }else{None};
        self.enqueue_ai_dictation_job(client_id,response_id,request_id,RemoteDictationJob::Native{
            pcm,plan,store:self.runtime_store.clone(),credentials,codex,runtime_dir:self.runtime_dir.clone()
        })
    }

    pub(super) async fn try_start_mobile_ai_dictation(
        &mut self,
        client_id: u64,
        response_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        let engine = payload
            .get("engine")
            .and_then(Value::as_str)
            .unwrap_or("whisper");
        if !matches!(engine, "openAiCompatible" | "codexSubscription") {
            return Ok(false);
        }
        let request_id = required_string(payload, "requestId")?;
        let audio = RemoteAudioSource::Base64(required_string(payload, "audioBase64")?);
        let timeout = request_timeout(payload);
        let model = payload
            .get("modelId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let job = match engine {
            "openAiCompatible" => {
                let base_url = required_string(payload, "baseUrl")?;
                let model = model
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| HostError::format("modelId is required"))?;
                let origin = super::ai_dictation_openai::provider_origin(&base_url)?;
                let token =
                    token_for_origin(self.ai_dictation_credentials().load().await?, &origin)?;
                RemoteDictationJob::OpenAi {
                    audio,
                    base_url,
                    model,
                    token,
                    language: payload
                        .get("language")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    prompt: payload
                        .get("initialPrompt")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    timeout,
                }
            }
            "codexSubscription" => {
                let runtime_dir = self.runtime_dir.clone();
                let cwd = runtime_dir.to_string_lossy().to_string();
                RemoteDictationJob::Codex {
                    server: self.ensure_codex_server(Some(&cwd)).await?,
                    audio,
                    runtime_dir,
                    model,
                    timeout,
                }
            }
            _ => unreachable!(),
        };
        self.enqueue_ai_dictation_job(client_id, response_id, request_id, job)?;
        Ok(true)
    }

    fn enqueue_ai_dictation_job(
        &self,
        client_id: u64,
        response_id: i64,
        request_id: String,
        job: RemoteDictationJob,
    ) -> HostResult<()> {
        let (cancel_tx, cancel_rx) = oneshot::channel();
        {
            let mut active = active_requests()
                .lock()
                .map_err(|_| HostError::state("dictation cancellation is unavailable"))?;
            if active.contains_key(&request_id) {
                return Err(HostError::state(
                    "another dictation request is already using this id",
                ));
            }
            active.insert(request_id.clone(), cancel_tx);
        }
        let inbox = self.inbox.clone();
        let task_request_id = request_id.clone();
        let task = async move {
            let result = job.run(&task_request_id, cancel_rx).await;
            if let Ok(mut active) = active_requests().lock() {
                active.remove(&task_request_id);
            }
            let _ = inbox.send(ServerCommand::AiDictationFinished {
                client_id,
                request_id: response_id,
                result,
            });
        };
        if let Err(error) = self.deferred_admission.schedule(
            super::deferred_admission::DeferredRequestClass::Bulk,
            "aiDictation.transcribe",
            Some(client_id),
            task,
        ) {
            if let Ok(mut active) = active_requests().lock() {
                active.remove(&request_id);
            }
            return Err(error);
        }
        Ok(())
    }

    pub(super) async fn native_remote_dictation_settings(&self,edit:Option<&Value>)->HostResult<Value>{
        use alera_core::native_remote_dictation_contract::{RemoteDictationEdit,RemoteDictationSnapshot,RemoteCredentialStatus};
        let config=if let Some(value)=edit{
            let edit:RemoteDictationEdit=serde_json::from_value(value.clone())
                .map_err(|_|HostError::format("Invalid remote transcription edit"))?;
            self.runtime_store.native_remote_dictation_cas(&edit).await
                .map_err(|_|HostError::state("Remote transcription settings changed or invalid; refresh in Settings"))?
        }else{
            self.runtime_store.native_remote_dictation_config().await
                .map_err(|_|HostError::state("Remote settings contain an unsupported endpoint or are unavailable"))?
        };
        let credential=match self.ai_dictation_credentials().load().await{
            Ok(None)=>RemoteCredentialStatus::Missing,
            Ok(Some(saved))=>{
                let origin=config.base_url.as_deref().and_then(|base|super::ai_dictation_openai::provider_origin(base).ok());
                if origin.is_some()&&saved.origin==origin{RemoteCredentialStatus::Matched}
                else{RemoteCredentialStatus::OtherOrigin}
            }
            Err(_)=>RemoteCredentialStatus::Unavailable,
        };
        serde_json::to_value(RemoteDictationSnapshot{config,credential})
            .map_err(|_|HostError::state("Remote settings reply unavailable"))
    }

    pub(super) async fn edit_native_remote_credential(&self,payload:&Value)->HostResult<Value>{
        use alera_core::native_remote_dictation_contract::{RemoteCredentialEdit,RemoteCredentialAction,RemoteCredentialStatus,RemoteDictationSnapshot};
        if payload["confirmCredential"]!=true{return Err(HostError::format("Explicit credential confirmation required"));}
        let edit:RemoteCredentialEdit=serde_json::from_value(payload["edit"].clone())
            .map_err(|_|HostError::format("Invalid credential edit"))?;
        if !edit.valid_shape(){return Err(HostError::format("Invalid credential edit"));}
        let snapshot:RemoteDictationSnapshot=serde_json::from_value(self.native_remote_dictation_settings(None).await?)
            .map_err(|_|HostError::state("Remote credential status unavailable"))?;
        if snapshot.config!=edit.expected||snapshot.credential!=edit.expected_status{
            return Err(HostError::state("Remote credential configuration changed; refresh and retry"));
        }
        let expected_status=match edit.action{
            RemoteCredentialAction::Save{token}=>{
                let base=edit.expected.base_url.as_deref().ok_or_else(||HostError::format("Save an endpoint first"))?;
                // Do not save a bearer token for a destination that the
                // existing provider security policy would refuse to use.
                super::ai_dictation_openai::transcription_endpoint(base,true)?;
                let origin=super::ai_dictation_openai::provider_origin(base)?;
                self.ai_dictation_credentials().save(StoredAiDictationCredential{token,origin:Some(origin)}).await
                    .map_err(|_|HostError::state("Credential could not be saved"))?;
                RemoteCredentialStatus::Matched
            }
            RemoteCredentialAction::Clear=>{
                self.ai_dictation_credentials().delete().await.map_err(|_|HostError::state("Credential could not be removed"))?;
                RemoteCredentialStatus::Missing
            }
        };
        let readback:RemoteDictationSnapshot=serde_json::from_value(self.native_remote_dictation_settings(None).await?)
            .map_err(|_|HostError::state("Credential readback unavailable"))?;
        if readback.config!=edit.expected||readback.credential!=expected_status{
            return Err(HostError::state("Credential readback changed; refresh"));
        }
        serde_json::to_value(readback).map_err(|_|HostError::state("Credential status unavailable"))
    }

    pub(super) async fn ai_dictation_credential_status(
        &self,
        payload: &Value,
    ) -> HostResult<Value> {
        let credential = self.ai_dictation_credentials().load().await?;
        let requested_origin = payload
            .get("baseUrl")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(super::ai_dictation_openai::provider_origin)
            .transpose()?;
        Ok(json!({
            "configured": credential.is_some(),
            "matchesBaseUrl": credential.as_ref().is_some_and(|credential| {
                requested_origin.as_ref().is_some_and(|origin| {
                    credential.origin.as_ref() == Some(origin)
                })
            }),
        }))
    }

    pub(super) async fn save_ai_dictation_credential(&self, payload: &Value) -> HostResult<Value> {
        let token = required_string(payload, "token")?;
        let origin =
            super::ai_dictation_openai::provider_origin(&required_string(payload, "baseUrl")?)?;
        self.ai_dictation_credentials()
            .save(StoredAiDictationCredential {
                token,
                origin: Some(origin),
            })
            .await?;
        Ok(json!({"configured": true, "matchesBaseUrl": true}))
    }

    pub(super) async fn clear_ai_dictation_credential(&self) -> HostResult<Value> {
        self.ai_dictation_credentials().delete().await?;
        Ok(json!({"configured": false}))
    }

    pub(super) fn handle_ai_dictation_finished(
        &mut self,
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    ) {
        match result {
            Ok(value) => self.client_write(client_id, ok_response(request_id, value)),
            Err(error) => self.client_write(client_id, error_response(request_id, &error)),
        }
    }

    fn ai_dictation_credentials(&self) -> AiDictationCredentialStore {
        AiDictationCredentialStore::new(&self.runtime_dir, self.account_push.service.runtime_id())
    }
}

pub(super) fn cancel(request_id: &str) -> HostResult<bool> {
    Ok(active_requests()
        .lock()
        .map_err(|_| HostError::state("dictation cancellation is unavailable"))?
        .remove(request_id)
        .is_some_and(|sender| sender.send(()).is_ok()))
}

const MAX_NATIVE_PCM_BYTES:usize=16_000*120*2;

fn decode_native_pcm(payload:&Value)->HostResult<Vec<u8>>{
    let encoded=payload["audioBase64"].as_str().ok_or_else(||HostError::format("Missing Native PCM"))?;
    if encoded.is_empty()||encoded.len()>MAX_NATIVE_PCM_BYTES.div_ceil(3)*4{
        return Err(HostError::format("Native audio recording is too large"));
    }
    let mut bytes=base64::engine::general_purpose::STANDARD.decode(encoded)
        .map_err(|_|HostError::format("Invalid Native PCM encoding"))?;
    if bytes.len()<3200||bytes.len()%2!=0||bytes.len()>MAX_NATIVE_PCM_BYTES{
        bytes.fill(0);
        return Err(HostError::format("Invalid Native PCM length"));
    }
    if bytes.chunks_exact(2).all(|sample|i16::from_le_bytes([sample[0],sample[1]]).unsigned_abs()<32){
        bytes.fill(0);
        return Err(HostError::format("No speech detected"));
    }
    Ok(bytes)
}

fn pcm_wav(mut pcm:Vec<u8>)->Vec<u8>{
    let n=pcm.len() as u32;
    let mut wav=Vec::with_capacity(44+pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(n+36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&32_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&n.to_le_bytes());
    wav.extend_from_slice(&pcm);
    pcm.fill(0);
    wav
}

async fn checked_native_plan(
    store:&alera_core::runtime::RuntimeStore,credentials:&AiDictationCredentialStore,
    plan:&alera_core::native_remote_dictation_contract::RemoteDictationPlan
)->HostResult<Option<String>>{
    use alera_core::native_remote_dictation_contract::{RemoteDictationPlan,RemoteDictationSnapshot,RemoteCredentialStatus};
    let config=store.native_remote_dictation_config().await
        .map_err(|_|HostError::state("Remote configuration unavailable"))?;
    let shared=store.desktop_shared_settings_snapshot().await
        .map_err(|_|HostError::state("Shared dictation settings unavailable"))?;
    if config!=plan.config||!plan.matches_shared(&shared){
        return Err(HostError::state("Remote dictation settings changed; review again"));
    }
    let token=if plan.engine=="openAiCompatible"{
        let base=config.base_url.as_deref().ok_or_else(||HostError::format("Remote endpoint missing"))?;
        let origin=super::ai_dictation_openai::provider_origin(base)?;
        let token=token_for_origin(credentials.load().await?,&origin)?;
        super::ai_dictation_openai::transcription_endpoint(base,token.is_some())?;
        token
    }else{None};
    let credential=if token.is_some(){RemoteCredentialStatus::Matched}else{RemoteCredentialStatus::Missing};
    let current=RemoteDictationPlan::from_saved(&shared,&RemoteDictationSnapshot{config,credential})
        .map_err(HostError::format)?;
    if &current!=plan{return Err(HostError::state("Remote dictation configuration or token status changed; review again"));}
    Ok(token)
}

enum RemoteDictationJob {
    Native {
        pcm:Vec<u8>,
        plan:alera_core::native_remote_dictation_contract::RemoteDictationPlan,
        store:alera_core::runtime::RuntimeStore,
        credentials:AiDictationCredentialStore,
        codex:Option<super::codex_app_server::CodexAppServer>,
        runtime_dir:PathBuf,
    },
    OpenAi {
        audio: RemoteAudioSource,
        base_url: String,
        model: String,
        token: Option<String>,
        language: Option<String>,
        prompt: Option<String>,
        timeout: Duration,
    },
    Codex {
        server: super::codex_app_server::CodexAppServer,
        audio: RemoteAudioSource,
        runtime_dir: PathBuf,
        model: Option<String>,
        timeout: Duration,
    },
}

impl RemoteDictationJob {
    async fn run(self, request_id: &str, mut cancel: oneshot::Receiver<()>) -> HostResult<Value> {
        let started = std::time::Instant::now();
        match self {
            RemoteDictationJob::Native{pcm,plan,store,credentials,codex,runtime_dir}=>{
                // Deferred admission may queue a request. Revalidate at the
                // actual point of network use, and honor a queued cancellation
                // before any provider work is polled.
                let duration=(pcm.len() as u64*1000/32_000) as i64;
                let token=tokio::select!{
                    biased;
                    _=&mut cancel=>return Err(HostError::state("dictation was cancelled")),
                    result=checked_native_plan(&store,&credentials,&plan)=>result?,
                };
                let timeout=Duration::from_secs(plan.timeout_seconds);
                let result=if plan.engine=="openAiCompatible"{
                    let base=plan.config.base_url.as_deref().ok_or_else(||HostError::format("Remote endpoint missing"))?;
                    let model=plan.config.model.as_deref().ok_or_else(||HostError::format("Remote model missing"))?;
                    let language=super::ai_dictation_requests::normalize_whisper_language(plan.language.as_deref());
                    let operation=super::ai_dictation_openai::transcribe_bytes(
                        pcm_wav(pcm),base,model,token.as_deref(),language.as_deref(),None,timeout,true);
                    tokio::select!{
                        biased;
                        _=&mut cancel=>Err(HostError::state("dictation was cancelled")),
                        result=operation=>result,
                    }?
                }else{
                    let server=codex.as_ref().ok_or_else(||HostError::state("Codex realtime unavailable"))?;
                    let result=super::codex_dictation::transcribe_pcm(server,pcm,&runtime_dir,
                        plan.config.codex_model.as_deref(),timeout,cancel).await
                        .map_err(|_|HostError::state("Codex remote transcription failed or was cancelled"))?;
                    if result.duration_millis!=duration{return Err(HostError::state("Invalid remote audio duration"));}
                    json!({"text":result.text,"providerId":"codex-subscription"})
                };
                let text=result["text"].as_str().filter(|s|!s.trim().is_empty()&&s.len()<=64*1024
                    &&!s.chars().any(|ch|ch.is_control()&&!matches!(ch,'\n'|'\r'|'\t')))
                    .ok_or_else(||HostError::format("Invalid remote transcript"))?;
                Ok(json!({"requestId":request_id,"text":text,"providerId":result["providerId"],
                    "durationMillis":duration,"elapsedMillis":started.elapsed().as_millis().min(i64::MAX as u128) as i64}))
            }
            RemoteDictationJob::OpenAi {
                audio,
                base_url,
                model,
                token,
                language,
                prompt,
                timeout,
            } => {
                let audio = audio.prepare().await?;
                let operation = async {
                    let mut response =
                        super::ai_dictation_openai::transcribe(OpenAiDictationRequest {
                            audio_path: &audio.path,
                            base_url: &base_url,
                            model: &model,
                            token: token.as_deref(),
                            language: language.as_deref(),
                            prompt: prompt.as_deref(),
                            timeout,
                        })
                        .await?;
                    let duration_millis = wav_duration_millis(&audio.path)?;
                    if let Some(response) = response.as_object_mut() {
                        response.insert("requestId".to_string(), json!(request_id));
                        response.insert("durationMillis".to_string(), json!(duration_millis));
                        response.insert(
                            "elapsedMillis".to_string(),
                            json!(started.elapsed().as_millis().min(i64::MAX as u128) as i64),
                        );
                    }
                    Ok(response)
                };
                tokio::select! {
                    _ = &mut cancel => Err(HostError::state("dictation was cancelled")),
                    result = operation => result,
                }
            }
            RemoteDictationJob::Codex {
                server,
                audio,
                runtime_dir,
                model,
                timeout,
            } => {
                let audio = audio.prepare().await?;
                let result = super::codex_dictation::transcribe(
                    &server,
                    &audio.path,
                    &runtime_dir,
                    model.as_deref(),
                    timeout,
                    cancel,
                )
                .await?;
                Ok(json!({
                    "requestId": request_id,
                    "text": result.text,
                    "providerId": "codex-subscription",
                    "durationMillis": result.duration_millis,
                    "elapsedMillis": started.elapsed().as_millis().min(i64::MAX as u128) as i64,
                }))
            }
        }
    }
}

enum RemoteAudioSource {
    Path(PathBuf),
    Base64(String),
}

impl RemoteAudioSource {
    async fn prepare(self) -> HostResult<PreparedAudio> {
        match self {
            RemoteAudioSource::Path(path) => Ok(PreparedAudio {
                path,
                temporary: false,
            }),
            RemoteAudioSource::Base64(encoded) => tokio::task::spawn_blocking(move || {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .map_err(|_| HostError::format("audioBase64 is invalid"))?;
                if bytes.is_empty() || bytes.len() > 25 * 1024 * 1024 {
                    return Err(HostError::format("audio recording size is invalid"));
                }
                let path = std::env::temp_dir().join(format!(
                    "alera-mobile-dictation-{}.wav",
                    uuid::Uuid::new_v4()
                ));
                std::fs::write(&path, bytes).map_err(|error| {
                    HostError::state(format!("audio could not be stored: {error}"))
                })?;
                Ok(PreparedAudio {
                    path,
                    temporary: true,
                })
            })
            .await
            .map_err(|error| HostError::state(format!("audio decode task failed: {error}")))?,
        }
    }
}

struct PreparedAudio {
    path: PathBuf,
    temporary: bool,
}

impl Drop for PreparedAudio {
    fn drop(&mut self) {
        if self.temporary {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn request_timeout(payload: &Value) -> Duration {
    let seconds = payload
        .get("timeoutSeconds")
        .and_then(Value::as_u64)
        .unwrap_or(60)
        .clamp(5, 300);
    Duration::from_secs(seconds)
}

fn wav_duration_millis(path: &std::path::Path) -> HostResult<i64> {
    let reader = WavReader::open(path)
        .map_err(|error| HostError::format(format!("invalid WAV audio: {error}")))?;
    let spec = reader.spec();
    if spec.sample_rate == 0 || spec.channels == 0 {
        return Err(HostError::format("invalid WAV audio format"));
    }
    let samples_per_channel = u128::from(reader.duration()) / u128::from(spec.channels);
    Ok(((samples_per_channel * 1000) / u128::from(spec.sample_rate)).min(i64::MAX as u128) as i64)
}

fn token_for_origin(
    credential: Option<StoredAiDictationCredential>,
    requested_origin: &str,
) -> HostResult<Option<String>> {
    match credential {
        Some(credential) if credential.origin.as_deref() == Some(requested_origin) => {
            Ok(Some(credential.token))
        }
        Some(_) => Err(HostError::state(
            "The saved AI Dictation token belongs to a different API origin. Replace or remove it before transcribing.",
        )),
        None => Ok(None),
    }
}

fn required_string(payload: &Value, key: &str) -> HostResult<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| HostError::format(format!("{key} is required")))
}

#[cfg(test)]
#[path = "ai_dictation_remote_requests_tests.rs"]
mod tests;
