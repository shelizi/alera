//! Local, read-only discovery. Detection is not approval: no process is
//! launched, no installer or shell is invoked, and nothing is persisted.
//! Ignore relative PATH entries, network/UNC syntax and workspace-local tools.
use crate::{
    native_language_npm::{is_node_runtime, is_node_script, npm_provider, package_entry},
    native_language_providers::{LocalLanguageServer, LANGUAGES},
};
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_DIRS: usize = 192;
const MAX_TOOLCHAINS: usize = 32;
const MAX_PER_PROVIDER: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoverySource {
    RustToolchain,
    InstalledTools,
    NpmPackage,
    Path,
}

impl DiscoverySource {
    pub fn label(self) -> &'static str {
        match self {
            Self::RustToolchain => "Rust toolchain",
            Self::InstalledTools => "Installed tools",
            Self::NpmPackage => "npm · direct Node",
            Self::Path => "PATH",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredServer {
    pub server: LocalLanguageServer,
    pub source: DiscoverySource,
}

fn local_absolute(path: &Path) -> bool {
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
        // No UNC, verbatim UNC, device or drive-relative paths.
        matches!(path.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn candidate_name(program: &str) -> String {
    if cfg!(windows) {
        format!("{program}.exe")
    } else {
        program.to_owned()
    }
}

fn executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn discover_from(
    language: &str,
    workspace: &Path,
    directories: &[(PathBuf, DiscoverySource)],
    canceled: &AtomicBool,
) -> Vec<DiscoveredServer> {
    let Some(language) = LANGUAGES.iter().find(|item| item.settings_id == language) else {
        return Vec::new();
    };
    // Fail closed when the workspace cannot be resolved.
    let Ok(root) = dunce::canonicalize(workspace) else {
        return Vec::new();
    };
    let mut directories_seen = HashSet::new();
    let mut checked = Vec::new();
    for (directory, source) in directories.iter().take(MAX_DIRS) {
        if canceled.load(Ordering::Acquire) {
            return Vec::new();
        }
        if !local_absolute(directory) || directory.starts_with(workspace) {
            continue;
        }
        let Ok(directory) = dunce::canonicalize(directory) else {
            continue;
        };
        if !local_absolute(&directory) || directory.starts_with(&root) || !directory.is_dir() {
            continue;
        }
        if directories_seen.insert(directory.clone()) {
            checked.push((directory, *source));
        }
    }
    // Resolve one reviewed-looking runtime from the same already-filtered
    // installed directories. Never use the current working directory or a
    // shell to discover node. Nothing is authorized by this lookup.
    let node = language
        .providers
        .iter()
        .any(|provider| npm_provider(provider.id).is_some())
        .then(|| {
            checked.iter().find_map(|(directory, _)| {
                let path = dunce::canonicalize(directory.join(candidate_name("node"))).ok()?;
                (is_node_runtime(&path) && !path.starts_with(&root) && executable(&path))
                    .then_some(path)
            })
        })
        .flatten();
    let mut results = Vec::new();
    for provider in language.providers {
        let mut seen = HashSet::new();
        for (directory, source) in &checked {
            if canceled.load(Ordering::Acquire) {
                return Vec::new();
            }
            if seen.len() >= MAX_PER_PROVIDER {
                break;
            }
            let mut candidates = vec![(directory.join(candidate_name(provider.program)), *source)];
            // Flutter ships a Windows dart.bat shim, but its SDK contains
            // a real dart.exe that speaks LSP directly. Do not run the shim
            // (it may update/download the SDK) or execute arbitrary batch.
            #[cfg(windows)]
            if provider.id == "dart.analysis-server" && directory.join("dart.bat").is_file() {
                candidates.push((
                    directory.join("cache/dart-sdk/bin/dart.exe"),
                    DiscoverySource::InstalledTools,
                ));
            }
            for (candidate, source) in candidates {
                if seen.len() >= MAX_PER_PROVIDER {
                    break;
                }
                let Ok(path) = dunce::canonicalize(&candidate) else {
                    continue;
                };
                if !local_absolute(&path)
                    || path.starts_with(&root)
                    || !executable(&path)
                    || (npm_provider(provider.id).is_some() && is_node_script(&path))
                {
                    continue;
                }
                let Some(executable) = path.to_str() else {
                    continue;
                };
                let server = LocalLanguageServer {
                    node_entrypoint: None,
                    provider_id: provider.id.into(),
                    executable: executable.into(),
                };
                if !server.valid_shape(language.settings_id) || !seen.insert(path.clone()) {
                    continue;
                }
                results.push(DiscoveredServer { server, source });
            }
            if let (Some(npm), Some(node)) = (npm_provider(provider.id), node.as_ref()) {
                // Windows global npm prefix/node_modules, Unix prefix/lib/node_modules.
                let mut packages = vec![directory.join("node_modules").join(npm.package)];
                if let Some(parent) = directory.parent() {
                    packages.push(parent.join("lib/node_modules").join(npm.package));
                }
                for package in packages {
                    if seen.len() >= MAX_PER_PROVIDER {
                        break;
                    }
                    if canceled.load(Ordering::Acquire) {
                        return Vec::new();
                    }
                    let Ok(entry) = package_entry(&package, npm) else {
                        continue;
                    };
                    if entry.starts_with(&root) || !seen.insert(entry.clone()) {
                        continue;
                    }
                    let Some(executable) = node.to_str() else {
                        continue;
                    };
                    let Some(entry) = entry.to_str() else {
                        continue;
                    };
                    let server = LocalLanguageServer {
                        provider_id: provider.id.into(),
                        executable: executable.into(),
                        node_entrypoint: Some(entry.into()),
                    };
                    if server.valid_shape(language.settings_id) {
                        results.push(DiscoveredServer {
                            server,
                            source: DiscoverySource::NpmPackage,
                        });
                    }
                }
            }
        }
    }
    results
}

fn push_directory(
    directories: &mut Vec<(PathBuf, DiscoverySource)>,
    path: PathBuf,
    source: DiscoverySource,
) {
    if directories.len() < MAX_DIRS && local_absolute(&path) {
        directories.push((path, source));
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| local_absolute(path))
}

fn toolchain_bins(
    home: &Path,
    workspace: &Path,
    directories: &mut Vec<(PathBuf, DiscoverySource)>,
    canceled: &AtomicBool,
) {
    let root = home.join("toolchains");
    if !local_absolute(&root) || root.starts_with(workspace) {
        return;
    }
    let Ok(root) = dunce::canonicalize(root) else {
        return;
    };
    if !local_absolute(&root) || root.starts_with(workspace) {
        return;
    }
    let Ok(entries) = root.read_dir() else {
        return;
    };
    // Only inspect the direct children of the conventional rustup
    // toolchain directory; never walk an arbitrary repository.
    let mut bins = Vec::new();
    for entry in entries.take(MAX_TOOLCHAINS).flatten() {
        if canceled.load(Ordering::Acquire) {
            return;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            bins.push(entry.path().join("bin"));
        }
    }
    bins.sort();
    for bin in bins {
        push_directory(directories, bin, DiscoverySource::RustToolchain);
    }
}

pub fn discover_language_servers(
    language: &str,
    workspace: &Path,
    canceled: &AtomicBool,
) -> Vec<DiscoveredServer> {
    let Ok(workspace) = dunce::canonicalize(workspace) else {
        return Vec::new();
    };
    let mut directories = Vec::new();
    let home = env_path(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    if language == "rust" {
        // Prefer the installed binary over a rustup PATH proxy. Neither
        // rustup nor cargo is invoked by discovery.
        if let Some(root) = env_path("RUSTUP_HOME") {
            toolchain_bins(&root, &workspace, &mut directories, canceled);
        }
        if let Some(home) = &home {
            toolchain_bins(
                &home.join(".rustup"),
                &workspace,
                &mut directories,
                canceled,
            );
        }
        if let Some(root) = env_path("CARGO_HOME") {
            push_directory(
                &mut directories,
                root.join("bin"),
                DiscoverySource::InstalledTools,
            );
        }
    }
    if language == "go" {
        if let Some(root) = env_path("GOBIN") {
            push_directory(&mut directories, root, DiscoverySource::InstalledTools);
        }
        if let Some(value) = std::env::var_os("GOPATH") {
            for root in std::env::split_paths(&value).take(16) {
                push_directory(
                    &mut directories,
                    root.join("bin"),
                    DiscoverySource::InstalledTools,
                );
            }
        }
    }
    if let Some(home) = home {
        for relative in [".cargo/bin", "go/bin", ".dotnet/tools", ".local/bin"] {
            push_directory(
                &mut directories,
                home.join(relative),
                DiscoverySource::InstalledTools,
            );
        }
    }
    if let Some(root) = env_path("VIRTUAL_ENV") {
        push_directory(
            &mut directories,
            root.join(if cfg!(windows) { "Scripts" } else { "bin" }),
            DiscoverySource::InstalledTools,
        );
    }
    if let Some(prefix) = env_path("NPM_CONFIG_PREFIX") {
        push_directory(
            &mut directories,
            prefix.clone(),
            DiscoverySource::InstalledTools,
        );
        push_directory(
            &mut directories,
            prefix.join("bin"),
            DiscoverySource::InstalledTools,
        );
    }
    #[cfg(windows)]
    if let Some(appdata) = env_path("APPDATA") {
        push_directory(
            &mut directories,
            appdata.join("npm"),
            DiscoverySource::InstalledTools,
        );
    }
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path)
            .filter(|directory| directory.is_absolute())
            .take(MAX_DIRS)
        {
            push_directory(&mut directories, directory, DiscoverySource::Path);
        }
    }
    discover_from(language, &workspace, &directories, canceled)
}

// Only available to the opt-in debug Workbench fixture. It exercises the
// same bounded discovery with explicitly owned test installation paths.
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub fn smoke_discover_language_servers(
    language: &str,
    workspace: &Path,
    directories: &[PathBuf],
    canceled: &AtomicBool,
) -> Vec<DiscoveredServer> {
    let directories = directories
        .iter()
        .cloned()
        .map(|path| (path, DiscoverySource::InstalledTools))
        .collect::<Vec<_>>();
    discover_from(language, workspace, &directories, canceled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_executable(dir: &Path, program: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(candidate_name(program));
        // Deliberately not a runnable program: discovery must only inspect
        // metadata and must never start the detected executable.
        std::fs::write(&path, b"not a real binary").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        dunce::canonicalize(path).unwrap()
    }

    #[test]
    fn lsp_discovery_is_bounded_deduplicated_and_never_uses_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let installed = root.join("installed");
        let first = fixture_executable(&installed, "gopls");
        fixture_executable(&workspace.join("bin"), "gopls");
        let mut dirs = vec![
            (PathBuf::from("."), DiscoverySource::Path),
            (workspace.join("bin"), DiscoverySource::Path),
            (installed.clone(), DiscoverySource::InstalledTools),
            (installed, DiscoverySource::Path),
        ];
        for index in 0..8 {
            let dir = root.join(format!("tool-{index}"));
            fixture_executable(&dir, "gopls");
            dirs.push((dir, DiscoverySource::Path));
        }
        let flag = AtomicBool::new(false);
        let results = discover_from("go", &workspace, &dirs, &flag);
        assert_eq!(results.len(), MAX_PER_PROVIDER);
        assert_eq!(results[0].server.executable, first.to_str().unwrap());
        assert_eq!(results[0].source, DiscoverySource::InstalledTools);
        assert!(results
            .iter()
            .all(|candidate| candidate.server.provider_id == "go.gopls"
                && !Path::new(&candidate.server.executable).starts_with(&workspace)));
        flag.store(true, Ordering::Release);
        assert!(discover_from("go", &workspace, &dirs, &flag).is_empty());
    }

    #[test]
    fn lsp_discovery_keeps_multiple_providers_and_refuses_wrapper_candidates() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let tools = root.join("tools");
        fixture_executable(&tools, "ty");
        fixture_executable(&tools, "pyrefly");
        std::fs::write(tools.join("pyright-langserver.cmd"), b"fake wrapper").unwrap();
        let results = discover_from(
            "python",
            &workspace,
            &[(tools, DiscoverySource::Path)],
            &AtomicBool::new(false),
        );
        assert_eq!(
            results
                .iter()
                .map(|item| item.server.provider_id.as_str())
                .collect::<Vec<_>>(),
            vec!["python.pyrefly", "python.ty"]
        );
        assert!(discover_from("unknown", &workspace, &[], &AtomicBool::new(false)).is_empty());
    }

    #[test]
    fn lsp_discovery_prefers_toolchain_binary_without_starting_rustup() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let rustup = root.join("rustup");
        let actual = fixture_executable(&rustup.join("toolchains/stable/bin"), "rust-analyzer");
        let proxy = root.join("proxy");
        fixture_executable(&proxy, "rust-analyzer");
        let flag = AtomicBool::new(false);
        let mut directories = Vec::new();
        toolchain_bins(&rustup, &workspace, &mut directories, &flag);
        directories.push((proxy, DiscoverySource::Path));
        let candidates = discover_from("rust", &workspace, &directories, &flag);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].server.executable, actual.to_str().unwrap());
        assert_eq!(candidates[0].source, DiscoverySource::RustToolchain);
    }

    #[cfg(unix)]
    #[test]
    fn lsp_discovery_rejects_workspace_symlink_and_non_executable() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        let target = fixture_executable(&workspace, "gopls");
        let tools = root.join("tools");
        std::fs::create_dir(&tools).unwrap();
        std::os::unix::fs::symlink(&target, tools.join("gopls")).unwrap();
        std::fs::write(tools.join("ty"), b"not executable").unwrap();
        let dirs = vec![(tools, DiscoverySource::Path)];
        let flag = AtomicBool::new(false);
        assert!(discover_from("go", &workspace, &dirs, &flag).is_empty());
        assert!(discover_from("python", &workspace, &dirs, &flag).is_empty());
    }
    #[test]
    #[ignore = "requires installed gopls and rust-analyzer in local tool paths"]
    fn lsp_installed_discovery_matches_reviewed_executables() {
        let dir = tempfile::tempdir().unwrap();
        let flag = AtomicBool::new(false);
        for (language, variable) in [
            ("go", "ALERA_TEST_GOPLS"),
            ("rust", "ALERA_TEST_RUST_ANALYZER"),
        ] {
            let expected =
                dunce::canonicalize(std::env::var_os(variable).expect(variable)).unwrap();
            let found = discover_language_servers(language, dir.path(), &flag);
            assert!(
                found
                    .iter()
                    .any(|candidate| Path::new(&candidate.server.executable) == expected),
                "installed {language} binary not found by local discovery"
            );
            if language == "rust" {
                assert_eq!(found[0].source, DiscoverySource::RustToolchain);
            }
            println!(
                "DISCOVERY_PASS {language}: {} candidate(s), reviewed executable found",
                found.len()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn lsp_discovery_resolves_flutter_dart_shim_without_running_batch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let flutter = root.join("flutter/bin");
        std::fs::create_dir_all(&flutter).unwrap();
        std::fs::write(flutter.join("dart.bat"), b"never execute this shim").unwrap();
        let dirs = vec![(flutter.clone(), DiscoverySource::Path)];
        let flag = AtomicBool::new(false);
        assert!(discover_from("dart", &workspace, &dirs, &flag).is_empty());
        let dart = fixture_executable(&flutter.join("cache/dart-sdk/bin"), "dart");
        let candidates = discover_from("dart", &workspace, &dirs, &flag);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].server.executable, dart.to_str().unwrap());
        assert_eq!(candidates[0].source, DiscoverySource::InstalledTools);
    }

    #[test]
    fn lsp_npm_discovery_requires_node_and_manifest_never_uses_shell_or_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let tools = root.join("tools");
        let package = tools.join("node_modules/pyright");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(tools.join("pyright-langserver.cmd"), "never execute").unwrap();
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"pyright","bin":{"pyright-langserver":"server.js"}}"#,
        )
        .unwrap();
        let script = package.join("server.js");
        std::fs::write(&script, "// fixture").unwrap();
        let dirs = vec![(tools.clone(), DiscoverySource::Path)];
        let flag = AtomicBool::new(false);
        assert!(discover_from("python", &workspace, &dirs, &flag).is_empty());
        let node = fixture_executable(&tools, "node");
        let candidates = discover_from("python", &workspace, &dirs, &flag);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].source, DiscoverySource::NpmPackage);
        assert_eq!(candidates[0].server.executable, node.to_str().unwrap());
        assert_eq!(
            candidates[0].server.node_entrypoint.as_deref(),
            dunce::canonicalize(&script).unwrap().to_str()
        );
        // A package root inside the current workspace is never a detection.
        assert!(discover_from("python", &tools, &dirs, &flag).is_empty());
        // Corrupt or redirected manifest must not silently produce a candidate.
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"pyright","bin":{"pyright-langserver":"../outside.js"}}"#,
        )
        .unwrap();
        assert!(discover_from("python", &workspace, &dirs, &flag).is_empty());
    }
}
