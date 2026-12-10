#[cfg(feature = "local-whisper")]
use std::collections::HashMap;
#[cfg(feature = "local-whisper")]
use std::fs;
#[cfg(feature = "local-whisper")]
use std::path::PathBuf;
#[cfg(feature = "local-whisper")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "local-whisper")]
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(feature = "local-whisper")]
use base64::Engine as _;
#[cfg(feature = "local-whisper")]
use hound::{SampleFormat, WavReader};
use serde_json::{json, Value};
#[cfg(feature = "local-whisper")]
use whisper_rs::{
    convert_integer_to_float_audio, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters,
};

use crate::terminal_host::host_error::{HostError, HostResult};

#[cfg(feature = "local-whisper")]
static ACTIVE_REQUESTS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();

#[cfg(feature = "local-whisper")]
fn active_requests() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    ACTIVE_REQUESTS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "local-whisper")]
struct DictationRequestGuard {
    request_id: String,
    temporary_audio: Option<PathBuf>,
}

#[cfg(feature = "local-whisper")]
impl Drop for DictationRequestGuard {
    fn drop(&mut self) {
        if let Ok(mut requests) = active_requests().lock() {
            requests.remove(&self.request_id);
        }
        if let Some(path) = self.temporary_audio.take() {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(feature = "local-whisper")]
pub(super) async fn transcribe_mobile(
    payload: &Value,
    runtime_dir: &std::path::Path,
) -> HostResult<Value> {
    if payload
        .get("engine")
        .and_then(Value::as_str)
        .unwrap_or("whisper")
        != "whisper"
    {
        return Err(HostError::format(
            "the paired runtime does not provide this system speech engine",
        ));
    }
    transcribe_whisper(payload, false, runtime_dir).await
}

#[cfg(not(feature = "local-whisper"))]
pub(super) async fn transcribe_mobile(
    _payload: &Value,
    _runtime_dir: &std::path::Path,
) -> HostResult<Value> {
    Err(HostError::state(
        "local Whisper dictation is disabled in this build",
    ))
}

#[cfg(feature = "local-whisper")]
async fn transcribe_whisper(
    payload: &Value,
    allow_explicit_model_path: bool,
    runtime_dir: &std::path::Path,
) -> HostResult<Value> {
    let request_id = string(payload, "requestId")?;
    let model_path = resolve_model_path(payload, allow_explicit_model_path, runtime_dir)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut requests = active_requests()
            .lock()
            .map_err(|_| HostError::state("dictation cancellation is unavailable"))?;
        if requests.contains_key(&request_id) {
            return Err(HostError::state(
                "another dictation request is already using this id",
            ));
        }
        requests.insert(request_id.clone(), Arc::clone(&cancelled));
    }
    let mut request_guard = DictationRequestGuard {
        request_id: request_id.clone(),
        temporary_audio: None,
    };
    let audio_path = if let Some(encoded) = payload.get("audioBase64").and_then(Value::as_str) {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| HostError::format("audioBase64 is invalid"))?;
        if bytes.len() > 25 * 1024 * 1024 {
            return Err(HostError::format("audio recording is too large"));
        }
        let path =
            std::env::temp_dir().join(format!("alera-dictation-{}.wav", uuid::Uuid::new_v4()));
        fs::write(&path, bytes)
            .map_err(|error| HostError::state(format!("audio could not be stored: {error}")))?;
        request_guard.temporary_audio = Some(path.clone());
        path.to_string_lossy().to_string()
    } else {
        string(payload, "audioPath")?
    };
    let language = normalize_whisper_language(payload.get("language").and_then(Value::as_str));
    let initial_prompt = payload
        .get("initialPrompt")
        .and_then(Value::as_str)
        .map(str::to_string);
    let started = std::time::Instant::now();
    let worker_cancelled = Arc::clone(&cancelled);
    let result = tokio::task::spawn_blocking(move || {
        // Keep the actual managed model locked until the worker exits, even
        // if the requesting connection disappears during inference.
        let _model_lease=alera_core::whisper_models::StoreLock::for_managed_model_file(std::path::Path::new(&model_path))
            .map_err(|_|HostError::state("Whisper model is busy or no longer installed"))?;
        transcribe_inner(
            &audio_path,
            &model_path,
            language.as_deref(),
            initial_prompt.as_deref(),
            &worker_cancelled,
        )
    })
    .await
    .map_err(|error| HostError::state(format!("dictation worker failed: {error}")))?;
    let result = result?;
    Ok(json!({
        "requestId": request_id,
        "text": result.0,
        "detectedLanguage": result.1,
        "durationMillis": result.2,
        "elapsedMillis": started.elapsed().as_millis() as i64,
    }))
}

#[cfg(feature = "local-whisper")]
pub(super) fn capabilities(runtime_dir: &std::path::Path) -> HostResult<Value> {
    let models = [
        ("whisper-tiny", "Whisper Tiny"),
        ("whisper-base", "Whisper Base"),
        ("whisper-small", "Whisper Small"),
        ("whisper-large-v3-turbo-q5-0", "Whisper Large v3 Turbo"),
    ]
    .into_iter()
    .map(|(id, label)| {
        json!({
            "id": id,
            "label": label,
            "installed": resolve_model_path(&json!({"modelId": id}), false, runtime_dir).is_ok(),
        })
    })
    .collect::<Vec<_>>();
    let platform = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    };
    Ok(json!({
        "platform": platform,
        "backends": [{
            "location": "pairedDevice",
            "backend": "whisper",
            "streaming": false,
            "batchFile": true,
            "requiresNetwork": false,
            "guaranteedOnDevice": true,
            "models": models,
        }],
    }))
}

#[cfg(not(feature = "local-whisper"))]
pub(super) fn capabilities(_runtime_dir: &std::path::Path) -> HostResult<Value> {
    let platform = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    };
    Ok(json!({
        "platform": platform,
        "backends": [],
    }))
}

#[cfg(feature = "local-whisper")]
fn resolve_model_path(
    payload: &Value,
    allow_explicit_model_path: bool,
    runtime_dir: &std::path::Path,
) -> HostResult<String> {
    if allow_explicit_model_path {
        if let Some(path) = payload
            .get("modelPath")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
        {
            return Ok(path.to_string());
        }
    }
    let model_id = payload
        .get("modelId")
        .and_then(Value::as_str)
        .unwrap_or("whisper-base");
    let file_name = match model_id {
        "whisper-tiny" => "ggml-tiny.bin",
        "whisper-base" | "whisper-cpp-base" => "ggml-base.bin",
        "whisper-small" => "ggml-small.bin",
        "whisper-large-v3-turbo-q5-0" => "ggml-large-v3-turbo-q5_0.bin",
        _ => return Err(HostError::format("unknown Whisper model id")),
    };
    let mut roots = Vec::new();
    if let Some(root) = std::env::var_os("ALERA_WHISPER_MODEL_ROOT") {
        roots.push(PathBuf::from(root));
    }
    if let Some(support_directory) = runtime_dir.parent() {
        roots.push(support_directory.join("models").join("ai-dictation"));
    }
    for root in roots {
        let path = root.join(model_id).join("1").join(file_name);
        if path.is_file() {
            return Ok(path.to_string_lossy().to_string());
        }
    }
    if matches!(model_id, "whisper-base" | "whisper-cpp-base") {
        if let Ok(path) = std::env::var("ALERA_WHISPER_MODEL_PATH") {
            if PathBuf::from(&path).is_file() {
                return Ok(path);
            }
        }
    }
    Err(HostError::state(format!(
        "Whisper model {model_id} is not installed on the paired device"
    )))
}

#[cfg(feature = "local-whisper")]
fn transcribe_inner(
    path: &str,
    model: &str,
    language: Option<&str>,
    prompt: Option<&str>,
    cancelled: &Arc<AtomicBool>,
) -> HostResult<(String, Option<String>, i64)> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(HostError::state("dictation was cancelled"));
    }
    let metadata = fs::metadata(path)
        .map_err(|error| HostError::state(format!("audio could not be opened: {error}")))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(HostError::format("audio file is empty"));
    }
    let mut reader = WavReader::open(path)
        .map_err(|error| HostError::format(format!("invalid WAV audio: {error}")))?;
    let spec = reader.spec();
    if spec.sample_format != SampleFormat::Int
        || spec.bits_per_sample != 16
        || spec.channels != 1
        || spec.sample_rate != 16_000
    {
        return Err(HostError::format(
            "runtime dictation requires 16-bit mono 16 kHz WAV audio",
        ));
    }
    if reader.duration() > crate::local_dictation_commands::MAX_AUDIO_SAMPLES as u32 {
        return Err(HostError::format("audio recording is too large"));
    }
    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| HostError::format(format!("invalid audio samples: {error}")))?;
    transcribe_samples(&samples, model, language, prompt, cancelled)
}

/// Shared actual Whisper inference for paired devices and the bounded Native
/// desktop PCM command. Neither path performs network transcription.
#[cfg(feature = "local-whisper")]
pub(crate) fn transcribe_samples(
    samples: &[i16],
    model: &str,
    language: Option<&str>,
    prompt: Option<&str>,
    cancelled: &Arc<AtomicBool>,
) -> HostResult<(String, Option<String>, i64)> {
    if samples.is_empty() || samples.len()>crate::local_dictation_commands::MAX_AUDIO_SAMPLES {
        return Err(HostError::format("empty or oversized audio recording"));
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(HostError::state("dictation was cancelled"));
    }
    let duration = ((samples.len() as u128 * 1000) / 16_000).min(i64::MAX as u128) as i64;
    let mut audio = vec![0.0; samples.len()];
    convert_integer_to_float_audio(samples, &mut audio)
        .map_err(|_| HostError::state("audio decode failed"))?;
    // Suppress native Whisper/GGML logs before model initialization.
    // Logging backend features are disabled in this workspace; native log
    // messages can contain private paths, prompts or recognized speech.
    whisper_rs::install_logging_hooks();
    let context = WhisperContext::new_with_params(model, desktop_whisper_context_parameters())
        .map_err(|_| HostError::state("Whisper model could not be loaded"))?;
    let mut state = context.create_state().map_err(|_| HostError::state("Whisper state could not be created"))?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 0 });
    params.set_n_threads(
        std::thread::available_parallelism()
            .map(|value| value.get().clamp(1, 8) as i32)
            .unwrap_or(2),
    );
    params.set_translate(false);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_language(language);
    if let Some(prompt) = prompt.filter(|value| !value.trim().is_empty()) {
        params.set_initial_prompt(prompt.trim());
    }
    let abort_flag = Arc::clone(cancelled);
    let callback: Box<dyn FnMut() -> bool> = Box::new(move || abort_flag.load(Ordering::Relaxed));
    params.set_abort_callback_safe::<_, Box<dyn FnMut() -> bool>>(Some(callback));
    state.full(params, &audio).map_err(|_| {
        if cancelled.load(Ordering::Relaxed) {
            HostError::state("dictation was cancelled")
        } else {
            HostError::state("Whisper inference failed")
        }
    })?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(HostError::state("dictation was cancelled"));
    }
    let mut text = String::new();
    for segment in state.as_iter() {
        text.push_str(&segment.to_str_lossy().map_err(|_| {
            HostError::state("Whisper returned invalid text")
        })?);
    }
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(HostError::format("Whisper did not detect speech"));
    }
    Ok((text, language.map(str::to_string), duration))
}

#[cfg(feature = "local-whisper")]
fn desktop_whisper_context_parameters() -> WhisperContextParameters<'static> {
    WhisperContextParameters {
        use_gpu: cfg!(target_os = "macos")
            || cfg!(all(
                feature = "local-whisper-vulkan",
                target_arch = "x86_64",
                any(target_os = "linux", target_os = "windows")
            )),
        ..Default::default()
    }
}

pub(crate) fn normalize_whisper_language(language: Option<&str>) -> Option<String> {
    language
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .split(['-', '_'])
                .next()
                .unwrap_or(value)
                .to_ascii_lowercase()
        })
}

pub(super) fn cancel(payload: &Value) -> HostResult<Value> {
    let request_id = string(payload, "requestId")?;
    let remote_cancelled = super::ai_dictation_remote_requests::cancel(&request_id)?;
    #[cfg(feature = "local-whisper")]
    let local_cancelled = {
        let mut local_cancelled = false;
        if let Ok(requests) = active_requests().lock() {
            if let Some(cancelled) = requests.get(&request_id) {
                cancelled.store(true, Ordering::Relaxed);
                local_cancelled = true;
            }
        }
        local_cancelled
    };
    #[cfg(not(feature = "local-whisper"))]
    let local_cancelled = false;
    Ok(json!({"canceled": remote_cancelled || local_cancelled}))
}

fn string(payload: &Value, key: &str) -> HostResult<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| HostError::format(format!("{key} is required")))
}

#[cfg(all(test, feature = "local-whisper"))]
mod tests {
    use super::*;

    #[test]
    fn unknown_model_ids_are_rejected() {
        let error = resolve_model_path(
            &json!({"modelId": "../outside"}),
            false,
            std::path::Path::new("/tmp/terminal-host"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("unknown Whisper model id"));
    }

    #[test]
    fn mobile_requests_cannot_select_an_arbitrary_model_path() {
        let error = resolve_model_path(
            &json!({
                "modelId": "../outside",
                "modelPath": "C:\\private\\other-model.bin"
            }),
            false,
            std::path::Path::new("/tmp/terminal-host"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("unknown Whisper model id"));
    }

    #[test]
    fn cancellation_is_idempotent() {
        cancel(&json!({"requestId": "missing"})).unwrap();
    }

    #[test]
    fn whisper_languages_use_the_primary_subtag() {
        assert_eq!(
            normalize_whisper_language(Some("en-US")).as_deref(),
            Some("en")
        );
        assert_eq!(
            normalize_whisper_language(Some("pt_BR")).as_deref(),
            Some("pt")
        );
    }

    #[test]
    fn hardware_acceleration_matches_the_supported_desktop_targets() {
        let expected = cfg!(target_os = "macos")
            || cfg!(all(
                target_arch = "x86_64",
                any(target_os = "linux", target_os = "windows")
            ));
        assert_eq!(desktop_whisper_context_parameters().use_gpu, expected);
    }

    #[test]
    fn whisper_model_failure_does_not_expose_private_path() {
        let directory = tempfile::tempdir().unwrap();
        let model = directory.path().join("ALERA_PRIVATE_MODEL_PATH_SENTINEL.bin");
        let cancelled = Arc::new(AtomicBool::new(false));
        let error = transcribe_samples(
            &[256; 1600],
            model.to_str().unwrap(),
            Some("en"),
            None,
            &cancelled,
        )
        .unwrap_err();
        assert!(error.to_string().contains("Whisper model could not be loaded"));
        assert!(!error.to_string().contains("ALERA_PRIVATE_MODEL_PATH_SENTINEL"));
    }

    #[test]
    fn capabilities_never_include_provider_secrets() {
        let payload = capabilities(std::path::Path::new("/tmp/terminal-host")).unwrap();
        let serialized = payload.to_string();
        assert!(!serialized.contains("apiKey"));
        assert!(!serialized.contains("Authorization"));
        assert!(serialized.contains("whisper"));
    }
}
