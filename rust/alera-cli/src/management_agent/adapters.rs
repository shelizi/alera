//! Finding the program or adapter of a provider and testing it.
use super::*;

/// A lightweight snapshot of the resolved launch file, not an attestation
/// of the transitive executables behind a Windows shim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdapterFileStamp {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
}

impl AdapterFileStamp {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let path = dunce::canonicalize(path).ok()?;
        let meta = path.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            path,
            len: meta.len(),
            modified: meta.modified().ok()?,
        })
    }
}

type AdapterProbeResult = Arc<Mutex<(Option<AdapterFileStamp>, Value)>>;

pub(super) struct AdapterProbe {
    revision: u64,
    configured: Option<PathBuf>,
    result: AdapterProbeResult,
    task: JoinHandle<()>,
}

impl AdapterProbe {
    // Publish logical completion before notifying the Host. The join
    // handle may not have returned yet when its completion event arrives.
    pub(super) fn running(&self) -> bool {
        !self.task.is_finished()
            && self.result.lock().unwrap_or_else(|p| p.into_inner()).1["status"] == "checking"
    }
}

struct ProbeFinishGuard {
    result: AdapterProbeResult,
    notify: Option<Box<dyn FnOnce() + Send>>,
}

impl Drop for ProbeFinishGuard {
    fn drop(&mut self) {
        {
            let mut result = self.result.lock().unwrap_or_else(|p| p.into_inner());
            if result.1["status"] == "checking" {
                result.1 = json!({"status":"interrupted","handshakeVerified":false,"sessionVerified":false,"promptVerified":false});
            }
        }
        if let Some(notify) = self.notify.take() {
            notify();
        }
    }
}

impl Drop for AdapterProbe {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) fn valid_preset_path(provider: ManagementProvider, path: &Path) -> bool {
    provider.valid_executable_path(path)
}

pub(crate) fn resolve_preset(
    provider: ManagementProvider,
    explicit: Option<PathBuf>,
    path: &std::ffi::OsStr,
) -> Result<PathBuf, AcpError> {
    if let Some(p) = explicit {
        return if valid_preset_path(provider, &p) && p.is_file() {
            Ok(p)
        } else {
            Err(AcpError::InvalidLaunch)
        };
    }
    find_installed_program(provider.launch_preset().executable, path).ok_or(AcpError::InvalidLaunch)
}

pub(crate) fn find_installed_program(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    installed_programs(name, path).into_iter().next()
}

/// Every one on PATH, in its order. One folder counts once.
pub(crate) fn installed_programs(name: &str, path: &std::ffi::OsStr) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in std::env::split_paths(path).filter(|p| p.is_absolute()) {
        #[cfg(windows)]
        let names = [
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
        ];
        #[cfg(not(windows))]
        let names = [name.to_owned()];
        for candidate in names {
            let file = dir.join(candidate);
            if file.is_file() {
                if !found.contains(&file) {
                    found.push(file);
                }
                break;
            }
        }
    }
    found
}

/// Informational discovery only. A terminal CLI is never a fallback ACP
/// executable, and no installation or authentication is triggered here.
pub(crate) fn adapter_discovery_details(
    provider: ManagementProvider,
    configured: bool,
    available: bool,
    path: &std::ffi::OsStr,
) -> Value {
    let cli = match provider {
        ManagementProvider::Claude => Some(("claude", "@agentclientprotocol/claude-agent-acp")),
        ManagementProvider::Codex => Some(("codex", "@agentclientprotocol/codex-acp")),
        ManagementProvider::Pi => Some(("pi", "@openma/pi-acp")),
        ManagementProvider::Vibe => Some(("vibe", "mistral-vibe")),
        _ => None,
    };
    let cli_available = cli.map(|(name, _)| find_installed_program(name, path).is_some());
    discovery_details(
        configured,
        available,
        cli_available,
        cli.map(|(_, package)| package),
    )
}

fn discovery_details(
    configured: bool,
    available: bool,
    cli_available: Option<bool>,
    package: Option<&str>,
) -> Value {
    let status = if available {
        "available"
    } else if configured {
        "configuredPathUnavailable"
    } else if cli_available == Some(true) {
        "cliOnly"
    } else {
        "adapterMissing"
    };
    json!({"status":status,"cliAvailable":cli_available,"adapterPackage":package})
}

impl ManagementAgent {
    pub(crate) fn probe_status(
        &self,
        provider: ManagementProvider,
        revision: u64,
        configured: Option<&Path>,
        resolved: Option<&AdapterFileStamp>,
    ) -> Value {
        let Some(probe) = self
            .probes
            .get(&provider)
            .filter(|p| p.revision == revision && p.configured.as_deref() == configured)
        else {
            return json!({"status":"notTested","handshakeVerified":false});
        };
        let result = probe.result.lock().unwrap_or_else(|p| p.into_inner());
        if result.1["status"] != "checking" && result.0.as_ref() != resolved {
            return json!({"status":"notTested","handshakeVerified":false});
        }
        if result.1["status"] == "checking" && probe.task.is_finished() {
            return json!({"status":"interrupted","handshakeVerified":false});
        }
        result.1.clone()
    }

    pub(crate) fn start_adapter_probe(
        &mut self,
        provider: ManagementProvider,
        revision: u64,
        configured: Option<PathBuf>,
        cwd: PathBuf,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Value, ManagerError> {
        if self.probes.values().any(AdapterProbe::running)
            || self.occupied_count() >= MAX_RUNNING_SESSIONS
        {
            return Err(ManagerError::Busy);
        }
        let initial = json!({"status":"checking","handshakeVerified":false,"sessionVerified":false,"promptVerified":false});
        let result = Arc::new(Mutex::new((None, initial.clone())));
        let shared = result.clone();
        let guard = ProbeFinishGuard {
            result: shared.clone(),
            notify: Some(Box::new(on_finished)),
        };
        let path_override = configured.clone();
        let task = tokio::spawn(async move {
            let _guard = guard;
            let directory = cwd.clone();
            let resolved = tokio::task::spawn_blocking(move || {
                alera_core::runtime::prepare_private_runtime_directory(&directory)?;
                let launch = find_launch(provider, path_override, None, Patience::Start)
                    .launch
                    .ok_or(AcpError::InvalidLaunch)?;
                let stamp =
                    AdapterFileStamp::read(&launch.executable).ok_or(AcpError::InvalidLaunch)?;
                Ok::<_, AcpError>((launch, stamp))
            })
            .await;
            let (path, mut outcome) = match resolved {
                Ok(Ok((launch, stamp))) => {
                    let outcome = crate::management_acp_transport::probe_initialized_adapter(
                        provider, &launch, &cwd,
                    )
                    .await;
                    let after = tokio::task::spawn_blocking(move || {
                        AdapterFileStamp::read(&launch.executable)
                    })
                    .await
                    .ok()
                    .flatten();
                    if after.as_ref() == Some(&stamp) {
                        (Some(stamp), outcome)
                    } else {
                        (
                            after,
                            json!({"status":"adapterChanged","handshakeVerified":false,"sessionVerified":false,"promptVerified":false}),
                        )
                    }
                }
                _ => (
                    None,
                    json!({"status":"adapterUnavailable","handshakeVerified":false,"sessionVerified":false,"promptVerified":false}),
                ),
            };
            outcome["checkedAt"] = json!(chrono::Utc::now());
            *shared.lock().unwrap_or_else(|p| p.into_inner()) = (path, outcome);
        });
        self.probes.insert(
            provider,
            AdapterProbe {
                revision,
                configured,
                result,
                task,
            },
        );
        Ok(initial)
    }
}

#[cfg(test)]
#[path = "adapters_tests.rs"]
mod tests;
