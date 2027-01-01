//! Which file names are taken for keys and credentials. A project that has
//! such a file in version control cannot be shared with an external Agent.
use anyhow::{Context, Result};
use std::path::Path;

const EXTENSIONS: &[&str] = &["pem", "key", "pfx", "p12", "jks", "keystore", "ppk"];
const PREFIXES: &[&str] = &["id_rsa", "id_ed25519", "credentials", "secrets"];
const SHOWN: usize = 20;

pub fn is_secret_file_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| EXTENSIONS.contains(&extension))
        || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// The first such files of the repository index.
pub fn tracked_secret_files(repository: &Path) -> Result<Vec<String>> {
    let index = git2::Repository::open(repository)
        .and_then(|repository| repository.index())
        .context("the project is not a readable git repository")?;
    Ok(index
        .iter()
        .filter_map(|entry| String::from_utf8(entry.path).ok())
        .filter(|path| is_secret_file_name(path.rsplit('/').next().unwrap_or(path)))
        .take(SHOWN)
        .collect())
}
