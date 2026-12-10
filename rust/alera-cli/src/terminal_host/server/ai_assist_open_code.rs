#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OpenCodeGeneration {
    V1,
    V2,
}

impl OpenCodeGeneration {
    fn from_version(output: &str) -> Option<Self> {
        // Accept a bare semantic version or an explicitly named OpenCode
        // version, not numbers inside warning lines or unrelated output.
        output.lines().find_map(|line| {
            let line = line.trim();
            let line = line
                .strip_prefix("opencode ")
                .or_else(|| line.strip_prefix("OpenCode "))
                .unwrap_or(line);
            let version = line.strip_prefix('v').unwrap_or(line);
            let mut parts = version.splitn(3, '.');
            let major = parts.next()?.parse::<u32>().ok()?;
            parts.next()?.parse::<u32>().ok()?;
            let patch = parts
                .next()?
                .split(['-', '+'])
                .next()?
                .parse::<u32>()
                .ok()?;
            let _ = patch;
            match major {
                0 | 1 => Some(Self::V1),
                2 => Some(Self::V2),
                _ => None,
            }
        })
    }
}

/// Run only for the built-in canonical OpenCode plan, outside the Host actor.
/// Explicit opencode2 profiles retain their own generation and legacy identity.
pub(super) async fn adapt_detected_generation(
    plan: &mut super::ai_assist_requests::AiAssistCommandPlan,
) {
    if plan.binary != "opencode"
        || plan.label != "OpenCode"
        || plan.arguments.first().map(String::as_str) != Some("run")
    {
        return;
    }
    let [_, model_flag, model, agent_flag, agent, format_flag, format, variant_flag, thinking] =
        plan.arguments.as_slice()
    else {
        return;
    };
    if model_flag != "--model"
        || agent_flag != "--agent"
        || agent != "build"
        || format_flag != "--format"
        || format != "default"
        || variant_flag != "--variant"
    {
        return;
    }
    let mut environment = crate::login_shell_environment::login_shell_command_environment()
        .await
        .unwrap_or_else(|| std::env::vars().collect());
    environment.extend(
        plan.environment
            .iter()
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    if detected_generation(&environment).await == Some(OpenCodeGeneration::V2) {
        plan.arguments = open_code_run_arguments(model, Some(thinking), OpenCodeGeneration::V2);
    }
}

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, PartialEq, Eq)]
struct ProbeKey {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}
struct CachedProbe {
    key: ProbeKey,
    generation: Option<OpenCodeGeneration>,
    checked: Instant,
}
static GENERATION_CACHE: tokio::sync::Mutex<Option<CachedProbe>> =
    tokio::sync::Mutex::const_new(None);

fn resolve_probe(path: &str, extensions: Option<&str>) -> Option<ProbeKey> {
    let extensions = if cfg!(windows) {
        extensions
            .unwrap_or(".COM;.EXE;.BAT;.CMD")
            .split(';')
            .filter(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    ".com" | ".exe" | ".bat" | ".cmd"
                )
            })
            .collect::<Vec<_>>()
    } else {
        vec![""]
    };
    for directory in std::env::split_paths(path).filter(|p| p.is_absolute()) {
        for ext in &extensions {
            let candidate = directory.join(format!("opencode{ext}"));
            let Ok(metadata) = candidate.metadata() else {
                continue;
            };
            if metadata.is_file() {
                return Some(ProbeKey {
                    path: candidate,
                    len: metadata.len(),
                    modified: metadata.modified().ok(),
                });
            }
        }
    }
    None
}

fn environment_value<'a>(
    environment: &'a BTreeMap<String, String>,
    key: &str,
) -> Option<&'a String> {
    environment.get(key).or_else(|| {
        if cfg!(windows) {
            environment
                .iter()
                .find_map(|(name, value)| name.eq_ignore_ascii_case(key).then_some(value))
        } else {
            None
        }
    })
}

async fn detected_generation(environment: &BTreeMap<String, String>) -> Option<OpenCodeGeneration> {
    match environment_value(environment, "ALERA_OPENCODE_GENERATION").map(|v| v.trim()) {
        Some("1" | "v1") => return Some(OpenCodeGeneration::V1),
        Some("2" | "v2") => return Some(OpenCodeGeneration::V2),
        _ => {}
    }
    let path = environment_value(environment, "PATH").cloned()?;
    let extensions = environment_value(environment, "PATHEXT").cloned();
    let key = tokio::task::spawn_blocking(move || resolve_probe(&path, extensions.as_deref()))
        .await
        .ok()??;
    let mut cache = GENERATION_CACHE.lock().await;
    if let Some(hit) = cache
        .as_ref()
        .filter(|hit| hit.key == key && hit.checked.elapsed() < Duration::from_secs(30))
    {
        return hit.generation;
    }
    let directory = std::env::temp_dir();
    let mut command = alera_core::process_shell::windowless_async_shell_command(
        &key.path.to_string_lossy(),
        &["--version".into()],
        Some(&directory.to_string_lossy()),
        environment_value(environment, "PATH").map(String::as_str),
    );
    command
        .current_dir(directory)
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let generation = match tokio::time::timeout(Duration::from_secs(3), command.output()).await {
        Ok(Ok(output)) if output.status.success() => OpenCodeGeneration::from_version(
            &String::from_utf8_lossy(&output.stdout),
        )
        .or_else(|| OpenCodeGeneration::from_version(&String::from_utf8_lossy(&output.stderr))),
        _ => None,
    };
    *cache = Some(CachedProbe {
        key,
        generation,
        checked: Instant::now(),
    });
    generation
}

/// Adapt only canonical Managed Profiles. Custom executables and unknown
/// snapshots remain untouched. The saved profile is never rewritten.
pub(super) async fn adapt_managed_tui(
    agent: Option<&str>,
    launch: &mut alera_core::managed_agent_launch::ManagedAgentLaunch,
    environment: &BTreeMap<String, String>,
) -> Option<OpenCodeGeneration> {
    if agent != Some("opencode") || launch.executable != "opencode" {
        return None;
    }
    let generation = detected_generation(environment).await?;
    adapt_tui_arguments(&mut launch.arguments, generation).then_some(generation)
}

fn adapt_tui_arguments(args: &mut Vec<String>, generation: OpenCodeGeneration) -> bool {
    let mut retained = Vec::with_capacity(args.len() + 1);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--model" | "--agent" if i + 1 < args.len() && !args[i + 1].starts_with('-') => {
                if generation == OpenCodeGeneration::V1 {
                    retained.extend_from_slice(&args[i..i + 2]);
                }
                i += 2;
            }
            "--auto" => {
                retained.push(args[i].clone());
                i += 1;
            }
            "--standalone" => i += 1,
            _ => return false,
        }
    }
    if generation == OpenCodeGeneration::V2 {
        retained.insert(0, "--standalone".into());
    }
    *args = retained;
    true
}

pub(super) fn open_code_run_arguments(
    model: &str,
    thinking: Option<&str>,
    generation: OpenCodeGeneration,
) -> Vec<String> {
    // V2 encodes the reasoning variant in the model id, and rejects --variant.
    let model = match (generation, thinking) {
        (OpenCodeGeneration::V2, Some(level)) => format!(
            "{}#{level}",
            model.split_once('#').map_or(model, |(base, _)| base)
        ),
        _ => model.to_string(),
    };
    let mut arguments = vec![
        "run".to_string(),
        "--model".to_string(),
        model,
        "--agent".to_string(),
        "build".to_string(),
        "--format".to_string(),
        "default".to_string(),
    ];
    if let (OpenCodeGeneration::V1, Some(thinking)) = (generation, thinking) {
        arguments.push("--variant".to_string());
        arguments.push(thinking.to_string());
    }
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_probe_accepts_mixed_case_environment_keys() {
        let env = BTreeMap::from([
            ("Path".into(), "fixture-path".into()),
            ("PathExt".into(), ".CMD".into()),
        ]);
        assert_eq!(
            environment_value(&env, "PATH").map(String::as_str),
            Some("fixture-path")
        );
        assert_eq!(
            environment_value(&env, "PATHEXT").map(String::as_str),
            Some(".CMD")
        );
    }

    #[tokio::test]
    async fn canonical_managed_tui_uses_detected_generation_without_changing_profile() {
        let mut env = BTreeMap::from([("ALERA_OPENCODE_GENERATION".into(), "2".into())]);
        let launch = alera_core::managed_agent_launch::build_managed_agent_launch(
            "opencode",
            &serde_json::json!({"model": "provider/model", "agent": "build", "autoApprove": true}),
        )
        .unwrap();
        let mut v2 = launch.clone();
        assert_eq!(
            adapt_managed_tui(Some("opencode"), &mut v2, &env).await,
            Some(OpenCodeGeneration::V2)
        );
        assert_eq!(v2.arguments, ["--standalone", "--auto"]);
        assert_eq!(v2.executable, "opencode");
        let mut v1 = launch.clone();
        env.insert("ALERA_OPENCODE_GENERATION".into(), "1".into());
        assert_eq!(
            adapt_managed_tui(Some("opencode"), &mut v1, &env).await,
            Some(OpenCodeGeneration::V1)
        );
        assert_eq!(v1, launch);
        let mut explicit = alera_core::managed_agent_launch::build_managed_agent_launch(
            "opencode2",
            &serde_json::json!({}),
        )
        .unwrap();
        let original = explicit.clone();
        assert_eq!(
            adapt_managed_tui(Some("opencode2"), &mut explicit, &env).await,
            None
        );
        assert_eq!(explicit, original);
        let mut custom = launch.clone();
        custom.executable = "wrapper".into();
        let original = custom.clone();
        assert_eq!(
            adapt_managed_tui(Some("opencode"), &mut custom, &env).await,
            None
        );
        assert_eq!(custom, original);
    }

    #[test]
    fn tui_adapter_rejects_unknown_arguments_and_never_enables_auto_approval() {
        let mut args = vec!["--model".into(), "provider/model".into()];
        assert!(adapt_tui_arguments(&mut args, OpenCodeGeneration::V2));
        assert_eq!(args, ["--standalone"]);
        assert!(adapt_tui_arguments(&mut args, OpenCodeGeneration::V2));
        assert_eq!(args, ["--standalone"]);
        for mut args in [
            vec!["--model".into()],
            vec!["--agent".into(), "--auto".into()],
            vec!["--custom".into(), "value".into()],
            vec!["--".into(), "prompt".into()],
        ] {
            let original = args.clone();
            assert!(!adapt_tui_arguments(&mut args, OpenCodeGeneration::V2));
            assert_eq!(args, original);
        }
    }

    #[tokio::test]
    async fn real_version_probe_handles_cli_shims_and_changed_installations() {
        let root = tempfile::tempdir().unwrap();
        let shim = root.path().join(if cfg!(windows) {
            "opencode.CMD"
        } else {
            "opencode"
        });
        let script = |version: &str| {
            if cfg!(windows) {
                format!("@echo off\r\necho opencode {version}\r\n")
            } else {
                format!("#!/bin/sh\nprintf 'opencode {version}\\n'\n")
            }
        };
        std::fs::write(&shim, script("v2.1.4")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut env: BTreeMap<String, String> = std::env::vars().collect();
        env.remove("ALERA_OPENCODE_GENERATION");
        env.insert("PATH".into(), root.path().to_string_lossy().into_owned());
        env.insert("PATHEXT".into(), ".CMD".into());
        assert_eq!(
            detected_generation(&env).await,
            Some(OpenCodeGeneration::V2)
        );
        std::fs::write(&shim, script("v1.19.14")).unwrap();
        assert_eq!(
            detected_generation(&env).await,
            Some(OpenCodeGeneration::V1)
        );
        std::fs::remove_file(&shim).unwrap();
        assert_eq!(detected_generation(&env).await, None);
        env.insert("ALERA_OPENCODE_GENERATION".into(), "2".into());
        assert_eq!(
            detected_generation(&env).await,
            Some(OpenCodeGeneration::V2)
        );
    }

    #[test]
    fn version_parser_ignores_unrelated_numbers_and_unknown_generations() {
        assert_eq!(
            OpenCodeGeneration::from_version("1.19.4\n"),
            Some(OpenCodeGeneration::V1)
        );
        assert_eq!(
            OpenCodeGeneration::from_version("opencode v2.1.4\n"),
            Some(OpenCodeGeneration::V2)
        );
        assert_eq!(
            OpenCodeGeneration::from_version("Warning: 1.2.3\nopencode v2.1.4-beta.1"),
            Some(OpenCodeGeneration::V2)
        );
        assert_eq!(OpenCodeGeneration::from_version("3.0.0"), None);
        assert_eq!(OpenCodeGeneration::from_version("error 1.2.3"), None);
        assert_eq!(OpenCodeGeneration::from_version("2"), None);
    }

    #[test]
    fn v1_and_v2_receive_their_native_reasoning_syntax() {
        let v1 = open_code_run_arguments("opencode/model", Some("high"), OpenCodeGeneration::V1);
        assert_eq!(
            v1,
            [
                "run",
                "--model",
                "opencode/model",
                "--agent",
                "build",
                "--format",
                "default",
                "--variant",
                "high"
            ]
        );
        let v2 = open_code_run_arguments("opencode/model", Some("high"), OpenCodeGeneration::V2);
        assert_eq!(
            v2,
            [
                "run",
                "--model",
                "opencode/model#high",
                "--agent",
                "build",
                "--format",
                "default"
            ]
        );
        assert_eq!(
            open_code_run_arguments("opencode/model#low", Some("high"), OpenCodeGeneration::V2)[2],
            "opencode/model#high"
        );
        assert_eq!(
            open_code_run_arguments("opencode/model#low", None, OpenCodeGeneration::V2)[2],
            "opencode/model#low"
        );
    }
}
