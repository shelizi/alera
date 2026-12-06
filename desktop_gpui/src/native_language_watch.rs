//! Bounded disk invalidation for retained navigation-only language servers.
//! The callback performs no file reads or UI work; a single atomic flag
//! invalidates the entire workspace snapshot. We deliberately restart the
//! server on the next request rather than claiming dynamic LSP file-watch
//! registrations we do not implement.
use notify::{event::ModifyKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::{Component, Path},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Clone, Debug)]
pub struct NavigationFreshness(Arc<AtomicBool>);

impl NavigationFreshness {
    fn new() -> Self {
        Self(Arc::new(AtomicBool::new(true)))
    }
    pub fn is_current(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    fn invalidate(&self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) struct WorkspaceLanguageWatch {
    // Keep exactly one watcher for the currently retained server.
    _watcher: RecommendedWatcher,
    stamp: NavigationFreshness,
}

fn ignored(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => matches!(
            name.to_string_lossy().to_ascii_lowercase().as_str(),
            ".git"
                | ".hg"
                | ".svn"
                | ".worktrees"
                | "target"
                | "node_modules"
                | ".dart_tool"
                | "__pycache__"
                | ".venv"
                | "venv"
                | ".mypy_cache"
                | ".ruff_cache"
                | ".pytest_cache"
                | ".gradle"
                | ".idea"
                | ".alera"
                | "dist"
                | "build"
        ),
        _ => false,
    })
}

fn source_or_config(path: &Path) -> bool {
    if crate::native_language_providers::language_for_path(path).is_some() {
        return true;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return true;
    };
    let name = name.to_ascii_lowercase();
    // Manifests, project/solution files and language-server configuration.
    // Include non-primary languages where they may affect generated types.
    matches!(
        name.as_str(),
        "cargo.toml"
            | "cargo.lock"
            | "rust-toolchain"
            | "rust-toolchain.toml"
            | "rust-project.json"
            | "go.mod"
            | "go.sum"
            | "go.work"
            | "go.work.sum"
            | "pubspec.yaml"
            | "pubspec.lock"
            | "analysis_options.yaml"
            | "package.json"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "pyproject.toml"
            | "pyrightconfig.json"
            | "ty.toml"
            | "pyrefly.toml"
            | "setup.py"
            | "setup.cfg"
            | "requirements.txt"
            | "uv.lock"
            | "poetry.lock"
            | "composer.json"
            | "composer.lock"
            | "phpactor.yml"
            | "phpactor.yaml"
            | "global.json"
            | "directory.build.props"
            | "directory.build.targets"
            | "directory.packages.props"
            | "nuget.config"
            | ".editorconfig"
            | "config.toml"
    ) || (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && name.ends_with(".json")
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "csproj" | "fsproj" | "vbproj" | "sln" | "slnx" | "props" | "targets" | "proto"
                )
            })
}

fn affects_workspace(root: &Path, event: &Event) -> bool {
    // notify marks overflow/rescan events with a flag even if their kind is
    // otherwise uninteresting. Fail closed on lost events.
    if event.need_rescan() {
        return true;
    }
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    let structural = matches!(
        event.kind,
        EventKind::Create(_)
            | EventKind::Remove(_)
            | EventKind::Modify(ModifyKind::Name(_))
            | EventKind::Any
            | EventKind::Other
    );
    if !structural && !matches!(event.kind, EventKind::Modify(_)) {
        return false;
    }
    // On rename, either the old or new path can affect the workspace. Treat
    // structural events conservatively: an extensionless or dotted directory
    // might contain source files. Ignore build caches after stripping root.
    event.paths.is_empty()
        || event.paths.iter().any(|path| {
            let relative = match path.strip_prefix(root) {
                Ok(path) => path,
                Err(_) => return false,
            };
            !ignored(relative) && (structural || source_or_config(relative))
        })
}

impl WorkspaceLanguageWatch {
    pub(crate) fn start(root: &Path) -> notify::Result<Self> {
        let stamp = NavigationFreshness::new();
        let observed = stamp.clone();
        let root = root.to_path_buf();
        let watched_root = root.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            if event
                .as_ref()
                .map_or(true, |event| affects_workspace(&root, event))
            {
                observed.invalidate();
            }
        })?;
        watcher.watch(&watched_root, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: watcher,
            stamp,
        })
    }

    pub(crate) fn stamp(&self) -> NavigationFreshness {
        self.stamp.clone()
    }
    pub(crate) fn is_current(&self) -> bool {
        self.stamp.is_current()
    }
}

impl Drop for WorkspaceLanguageWatch {
    fn drop(&mut self) {
        // The UI must not treat old rows as monitored after the watcher
        // has been destroyed (idle expiry, workspace/provider change).
        self.stamp.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, DataChange, RemoveKind, RenameMode};

    #[test]
    fn lsp_watch_filters_generated_churn_and_keeps_semantic_changes() {
        let root = Path::new(if cfg!(windows) {
            "C:/repo/.worktrees/topic"
        } else {
            "/repo/.worktrees/topic"
        });
        let event = |kind, path: &str| Event::new(kind).add_path(root.join(path));
        let modify = EventKind::Modify(ModifyKind::Data(DataChange::Content));
        for path in [
            "src/main.rs",
            "lib/mod.py",
            "types/index.d.ts",
            "Cargo.toml",
            "go.mod",
            "tsconfig.app.json",
            "src/App.csproj",
            "pyproject.toml",
        ] {
            assert!(
                affects_workspace(root, &event(modify, path)),
                "missed {path}"
            );
        }
        for path in [
            "target/debug/generated.rs",
            ".git/index",
            "node_modules/pkg/index.js",
            ".venv/lib/foo.py",
            ".dart_tool/generated.dart",
            "dist/generated.ts",
            "readme.md",
        ] {
            assert!(
                !affects_workspace(root, &event(modify, path)),
                "unneeded {path}"
            );
        }
        assert!(!affects_workspace(
            root,
            &event(EventKind::Access(AccessKind::Any), "src/main.rs")
        ));
        assert!(affects_workspace(
            root,
            &event(EventKind::Create(CreateKind::Folder), "pkg.v2")
        ));
        assert!(affects_workspace(
            root,
            &event(EventKind::Remove(RemoveKind::Any), "old_package")
        ));
        let rename = event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            "target/old.rs",
        )
        .add_path(root.join("src/new.rs"));
        assert!(affects_workspace(root, &rename));
        assert!(affects_workspace(root, &Event::new(EventKind::Any)));
        assert!(!affects_workspace(
            root,
            &Event::new(modify).add_path(root.parent().unwrap().join("unrelated.py"))
        ));
    }

    fn wait_until_stale(stamp: &NavigationFreshness) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while stamp.is_current() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            !stamp.is_current(),
            "actual filesystem change was not observed"
        );
    }

    #[test]
    fn lsp_watch_observes_real_cross_file_changes_without_queuing_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let file = root.join("target.py");
        let cache = root.join("target");
        std::fs::create_dir(&cache).unwrap();
        std::fs::write(&file, "old").unwrap();
        let watch = WorkspaceLanguageWatch::start(&root).unwrap();
        let first = watch.stamp();
        std::fs::write(cache.join("generated.py"), "ignored").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(
            first.is_current(),
            "ignored build output invalidated session"
        );
        std::fs::write(&file, "changed").unwrap();
        wait_until_stale(&first);
        drop(watch);
        let next = WorkspaceLanguageWatch::start(&root).unwrap();
        let stamp = next.stamp();
        std::fs::rename(&file, root.join("renamed.py")).unwrap();
        wait_until_stale(&stamp);
        drop(next);
        let next = WorkspaceLanguageWatch::start(&root).unwrap();
        let stamp = next.stamp();
        assert!(stamp.is_current());
        drop(next);
        assert!(!stamp.is_current(), "rows cannot outlive their watcher");
    }
}
