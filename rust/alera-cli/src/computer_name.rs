//! What this computer is called where others see it: the name the user gave it
//! in Alera, or else the one of the system.
use alera_core::runtime::RuntimeStore;
use std::sync::{OnceLock, RwLock};

const METADATA_KEY: &str = "computer.name";
const MAX_CHARS: usize = 64;
/// When no name can be read. Never taken as a new name of another computer.
pub(crate) const UNNAMED: &str = "Alera Runtime";

static CHOSEN: RwLock<Option<String>> = RwLock::new(None);

pub(crate) fn current() -> String {
    chosen().unwrap_or_else(system)
}

pub(crate) fn chosen() -> Option<String> {
    CHOSEN.read().ok().and_then(|name| name.clone())
}

/// Asked of the system once. A name changed there counts from the next start.
pub(crate) fn system() -> String {
    static SYSTEM: OnceLock<String> = OnceLock::new();
    SYSTEM
        .get_or_init(|| read_system().unwrap_or_else(|| UNNAMED.to_owned()))
        .clone()
}

pub(crate) async fn load(store: &RuntimeStore) {
    match store.get_metadata(METADATA_KEY).await {
        Ok(stored) => keep(stored.as_deref().and_then(usable)),
        Err(error) => tracing::warn!("the name of this computer was not read: {error}"),
    }
}

/// An empty name goes back to the one of the system.
pub(crate) async fn choose(store: &RuntimeStore, name: Option<&str>) -> anyhow::Result<()> {
    let name = name.and_then(usable);
    store
        .set_metadata(METADATA_KEY, name.as_deref().unwrap_or_default())
        .await?;
    keep(name);
    Ok(())
}

fn keep(name: Option<String>) {
    if let Ok(mut chosen) = CHOSEN.write() {
        *chosen = name;
    }
}

/// Without characters that hide or reorder text, and none at all when empty.
fn usable(name: &str) -> Option<String> {
    let name: String = crate::terminal_host::peer_access::visible(name)
        .chars()
        .take(MAX_CHARS)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn from_environment() -> Option<String> {
    let name = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME"));
    name.ok().as_deref().and_then(usable)
}

#[cfg(windows)]
fn read_system() -> Option<String> {
    from_environment()
}

/// An app started by macOS has no HOSTNAME, and the name the user sees in the
/// system settings is another one anyway.
#[cfg(target_os = "macos")]
fn read_system() -> Option<String> {
    output_of("/usr/sbin/scutil", &["--get", "ComputerName"])
        .or_else(from_environment)
        .or_else(|| output_of("/bin/hostname", &[]))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_system() -> Option<String> {
    let pretty = std::fs::read_to_string("/etc/machine-info")
        .ok()
        .and_then(|text| {
            let line = text
                .lines()
                .find_map(|l| l.strip_prefix("PRETTY_HOSTNAME="))?;
            usable(line.trim_matches('"'))
        });
    pretty.or_else(from_environment).or_else(|| {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .as_deref()
            .and_then(usable)
    })
}

#[cfg(target_os = "macos")]
fn output_of(program: &str, arguments: &[&str]) -> Option<String> {
    let output = alera_core::child_process::windowless_command(program)
        .args(arguments)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())
        .flatten()
        .as_deref()
        .and_then(usable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_or_hidden_name_is_none() {
        assert_eq!(usable("  Neo's Mac  "), Some("Neo's Mac".into()));
        assert_eq!(usable(" \u{202e}\u{200b} "), None);
        assert_eq!(usable(&"a".repeat(90)).unwrap().len(), MAX_CHARS);
    }

    #[test]
    fn the_system_has_a_name() {
        assert!(!system().is_empty());
    }
}
