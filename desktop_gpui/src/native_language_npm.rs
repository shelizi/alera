//! Resolve only Classic's known npm language server package/bin pairs.
//! No npm commands, shell wrappers, downloads, or repository-local discovery.
//! The persisted approval contains both the Node executable and exact script.
use serde_json::Value;
use std::{
    fs::File,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

const MAX_MANIFEST: usize = 128 * 1024;
const MAX_ANCESTORS: usize = 6;

#[derive(Clone, Copy)]
pub struct NpmProvider {
    pub package: &'static str,
    pub command: &'static str,
}

pub fn npm_provider(id: &str) -> Option<NpmProvider> {
    let (package, command) = match id {
        "python.pyright" => ("pyright", "pyright-langserver"),
        "typescript-javascript.typescript-language-server" => {
            ("typescript-language-server", "typescript-language-server")
        }
        "php.intelephense" => ("intelephense", "intelephense"),
        _ => return None,
    };
    Some(NpmProvider { package, command })
}

pub(crate) fn local_absolute(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub(crate) fn is_node_runtime(path: &Path) -> bool {
    local_absolute(path)
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                if cfg!(windows) {
                    name.eq_ignore_ascii_case("node.exe")
                } else {
                    name == "node"
                }
            })
}

pub(crate) fn is_node_script(path: &Path) -> bool {
    local_absolute(path) && script_extension(path)
}

fn script_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["js", "mjs", "cjs"]
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Choose a verified installed npm language server entry and Node executable",
    )
}

/// Only inspect the known package's bounded manifest. Never interpret the
/// contents of its .cmd/.bat shim or execute package lifecycle hooks.
pub fn package_entry(package_dir: &Path, provider: NpmProvider) -> io::Result<PathBuf> {
    if !local_absolute(package_dir) {
        return Err(invalid());
    }
    let package_dir = dunce::canonicalize(package_dir)?;
    if !local_absolute(&package_dir)
        || !package_dir.is_dir()
        || package_dir.file_name().and_then(|name| name.to_str()) != Some(provider.package)
    {
        return Err(invalid());
    }
    let manifest = dunce::canonicalize(package_dir.join("package.json"))?;
    if manifest.parent() != Some(package_dir.as_path()) || !manifest.is_file() {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    File::open(&manifest)?
        .take((MAX_MANIFEST + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_MANIFEST {
        return Err(invalid());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if value["name"].as_str() != Some(provider.package) {
        return Err(invalid());
    }
    let bin = &value["bin"];
    let relative = if let Some(entries) = bin.as_object() {
        entries.get(provider.command).and_then(Value::as_str)
    } else if provider.package == provider.command {
        bin.as_str()
    } else {
        None
    }
    .ok_or_else(invalid)?;
    if relative.is_empty() || relative.len() > 1024 || relative.chars().any(char::is_control) {
        return Err(invalid());
    }
    let relative = Path::new(relative);
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        || !script_extension(relative)
    {
        return Err(invalid());
    }
    let entry = dunce::canonicalize(package_dir.join(relative))?;
    if !is_node_script(&entry) || !entry.starts_with(&package_dir) || !entry.is_file() {
        return Err(invalid());
    }
    Ok(entry)
}

/// Revalidate the exact reviewed pair on save and before use. A changed bin
/// manifest cannot redirect a previous approval to a different script.
pub fn reviewed_node_pair(
    executable: &Path,
    script: &Path,
    provider: NpmProvider,
) -> io::Result<(PathBuf, PathBuf)> {
    if !is_node_runtime(executable) || !is_node_script(script) {
        return Err(invalid());
    }
    let node = dunce::canonicalize(executable)?;
    let entry = dunce::canonicalize(script)?;
    if node != executable
        || entry != script
        || !is_node_runtime(&node)
        || !node.is_file()
        || !is_node_script(&entry)
        || !entry.is_file()
    {
        return Err(invalid());
    }
    for parent in entry.ancestors().skip(1).take(MAX_ANCESTORS) {
        if parent.file_name().and_then(|name| name.to_str()) == Some(provider.package)
            && package_entry(parent, provider).is_ok_and(|candidate| candidate == entry)
        {
            return Ok((node, entry));
        }
    }
    Err(invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(dir: &Path, provider: NpmProvider, relative: &str) -> PathBuf {
        let package = dir.join(provider.package);
        std::fs::create_dir_all(&package).unwrap();
        let bin = package.join(relative);
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "// fixture only; never executed during detection").unwrap();
        std::fs::write(
            package.join("package.json"),
            json!({"name":provider.package,"bin":{(provider.command):relative}}).to_string(),
        )
        .unwrap();
        dunce::canonicalize(bin).unwrap()
    }

    #[test]
    fn lsp_npm_known_package_bin_is_bounded_and_exact() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(dir.path()).unwrap();
        let node = dir.join(if cfg!(windows) { "node.exe" } else { "node" });
        std::fs::write(&node, b"fixture").unwrap();
        for id in [
            "python.pyright",
            "typescript-javascript.typescript-language-server",
            "php.intelephense",
        ] {
            let provider = npm_provider(id).unwrap();
            let entry = fixture(&dir, provider, "lib/server.mjs");
            assert_eq!(
                package_entry(&dir.join(provider.package), provider).unwrap(),
                entry
            );
            assert_eq!(
                reviewed_node_pair(&node, &entry, provider).unwrap(),
                (node.clone(), entry.clone())
            );
            let other = entry.with_file_name("other.mjs");
            std::fs::write(&other, "// not approved").unwrap();
            assert!(reviewed_node_pair(&node, &other, provider).is_err());
            std::fs::write(
                dir.join(provider.package).join("package.json"),
                json!({"name":provider.package,"bin":{(provider.command):"lib/other.mjs"}})
                    .to_string(),
            )
            .unwrap();
            assert!(reviewed_node_pair(&node, &entry, provider).is_err());
        }
        assert!(npm_provider("go.gopls").is_none());
    }

    #[test]
    fn lsp_npm_refuses_traversal_wrappers_and_invalid_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let provider = npm_provider("python.pyright").unwrap();
        let entry = fixture(&root, provider, "server.js");
        let package = root.join(provider.package);
        for bin in [
            "../outside.js",
            "C:/other.js",
            "/other.js",
            "server.cmd",
            "server.bat",
            "server.exe",
        ] {
            std::fs::write(
                package.join("package.json"),
                json!({"name":provider.package,"bin":{(provider.command):bin}}).to_string(),
            )
            .unwrap();
            assert!(package_entry(&package, provider).is_err(), "accepted {bin}");
        }
        std::fs::write(
            package.join("package.json"),
            json!({"name":"not-pyright","bin":{(provider.command):"server.js"}}).to_string(),
        )
        .unwrap();
        assert!(package_entry(&package, provider).is_err());
        std::fs::write(package.join("package.json"), " ".repeat(MAX_MANIFEST + 1)).unwrap();
        assert!(package_entry(&package, provider).is_err());
        assert!(entry.is_file());
    }
}
