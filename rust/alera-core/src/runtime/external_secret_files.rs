//! Which file names are taken for keys and credentials. A project that has
//! such a file in version control cannot be shared with an external Agent.
use anyhow::{Context, Result};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard},
    time::SystemTime,
};

const EXTENSIONS: &[&str] = &[
    "pem", "key", "pfx", "p12", "jks", "keystore", "ppk", "tfstate",
];
const PREFIXES: &[&str] = &["id_rsa", "id_ed25519", "credentials", "secrets"];
const SHOWN: usize = 20;

pub fn is_secret_file_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| EXTENSIONS.contains(&extension))
        || name == "kubeconfig"
        || name.ends_with(".tfstate.backup")
        || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// What was found in a repository, with the time and size of its index then.
type Found = (Option<(SystemTime, u64)>, Vec<String>);

static FOUND: LazyLock<Mutex<HashMap<PathBuf, Found>>> = LazyLock::new(Default::default);

fn found() -> MutexGuard<'static, HashMap<PathBuf, Found>> {
    FOUND.lock().unwrap_or_else(|error| error.into_inner())
}

/// The first such files of the repository index. The index is read again only
/// after it changed. This blocks, so it does not belong on an async task.
pub fn tracked_secret_files(repository: &Path) -> Result<Vec<String>> {
    const UNREADABLE: &str = "the project is not a readable git repository";
    let opened = git2::Repository::open(repository).context(UNREADABLE)?;
    let stamp = std::fs::metadata(opened.path().join("index"))
        .ok()
        .and_then(|index| Some((index.modified().ok()?, index.len())));
    if stamp.is_some() {
        if let Some((seen, files)) = found().get(repository) {
            if *seen == stamp {
                return Ok(files.clone());
            }
        }
    }
    let index = opened.index().context(UNREADABLE)?;
    let files: Vec<String> = index
        .iter()
        .filter_map(|entry| String::from_utf8(entry.path).ok())
        .filter(|path| is_secret_file_name(path.rsplit('/').next().unwrap_or(path)))
        .take(SHOWN)
        .collect();
    found().insert(repository.to_path_buf(), (stamp, files.clone()));
    Ok(files)
}

/// What the last look found, without looking again.
pub fn last_secret_files(repository: &Path) -> Option<Vec<String>> {
    found().get(repository).map(|(_, files)| files.clone())
}
