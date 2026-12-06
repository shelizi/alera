//! One bounded background language-server worker per Workbench. No child
//! processes are ever started, queried, killed or waited on by the UI thread.
use crate::{
    native_language_providers::{language_for_path, lsp_language_id, LocalLanguageServer},
    native_language_server::{LspSession, NavigationBuffer, NavigationKind, NavigationResult},
    native_language_watch::{NavigationFreshness, WorkspaceLanguageWatch},
    native_settings::NativeSettingsStore,
};
use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorNavigationSnapshot {
    pub instance: u64,
    pub epoch: u64,
    pub root: PathBuf,
    pub path: PathBuf,
    pub text: String,
    pub cursor: usize,
    pub selection: std::ops::Range<usize>,
    pub reversed: bool,
}

pub struct NavigationJob {
    pub source: EditorNavigationSnapshot,
    pub buffers: Arc<Vec<NavigationBuffer>>,
    pub server: LocalLanguageServer,
    pub settings: NativeSettingsStore,
    pub kind: NavigationKind,
}

/// Worker result carries the lifetime of the disk snapshot it observed.
#[derive(Debug)]
pub struct NavigationReply {
    pub result: NavigationResult,
    pub freshness: Option<NavigationFreshness>,
}

impl std::ops::Deref for NavigationReply {
    type Target = NavigationResult;
    fn deref(&self) -> &Self::Target {
        &self.result
    }
}

impl NavigationReply {
    pub fn is_current(&self) -> bool {
        self.freshness
            .as_ref()
            .is_none_or(NavigationFreshness::is_current)
    }
}

struct Request {
    job: NavigationJob,
    canceled: Arc<AtomicBool>,
    reply: mpsc::SyncSender<io::Result<NavigationReply>>,
}

pub struct NavigationTicket {
    pub canceled: Arc<AtomicBool>,
    receiver: mpsc::Receiver<io::Result<NavigationReply>>,
}

impl NavigationTicket {
    pub fn wait(self) -> io::Result<NavigationReply> {
        loop {
            if self.canceled.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Language navigation canceled",
                ));
            }
            match self.receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("Language navigation worker closed"))
                }
            }
        }
    }
}

pub struct LanguageWorker {
    sender: mpsc::SyncSender<Request>,
    stopped: Arc<AtomicBool>,
    active: Option<Arc<AtomicBool>>,
}

struct CachedSession {
    root: PathBuf,
    language: &'static str,
    server: LocalLanguageServer,
    session: LspSession,
    watch: Option<WorkspaceLanguageWatch>,
    last_used: Instant,
    last_approval_check: Instant,
    settings: NativeSettingsStore,
}

impl LanguageWorker {
    pub fn new() -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<Request>(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped = stopped.clone();
        thread::Builder::new()
            .name("alera-language-server".into())
            .spawn(move || {
                let mut cached: Option<CachedSession> = None;
                while !worker_stopped.load(Ordering::Acquire) {
                    match receiver.recv_timeout(Duration::from_millis(100)) {
                        Ok(request) => {
                            let result = execute(&mut cached, &request);
                            let _ = request.reply.send(result);
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(session) = cached.as_mut() {
                                let approval_revoked = if session.last_approval_check.elapsed()
                                    >= Duration::from_secs(1)
                                {
                                    session.last_approval_check = Instant::now();
                                    !session.settings.read().is_ok_and(|settings| {
                                        settings.language_servers.get(session.language)
                                            == Some(&session.server)
                                    })
                                } else {
                                    false
                                };
                                if approval_revoked
                                    || session
                                        .watch
                                        .as_ref()
                                        .is_none_or(|watch| !watch.is_current())
                                    || session.last_used.elapsed() >= Duration::from_secs(90)
                                    || session.session.service_idle().is_err()
                                {
                                    cached.take();
                                }
                            }
                        }
                    }
                }
                // Drop the session here, not on the window's rendering thread.
                drop(cached);
            })?;
        Ok(Self {
            sender,
            stopped,
            active: None,
        })
    }

    pub fn submit(&mut self, job: NavigationJob) -> io::Result<NavigationTicket> {
        if let Some(previous) = self.active.as_ref() {
            previous.store(true, Ordering::Release);
        }
        let (reply, receiver) = mpsc::sync_channel(1);
        let canceled = Arc::new(AtomicBool::new(false));
        self.sender
            .try_send(Request {
                job,
                canceled: canceled.clone(),
                reply,
            })
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Language navigation is busy; retry",
                )
            })?;
        self.active = Some(canceled.clone());
        Ok(NavigationTicket { canceled, receiver })
    }
}

impl Drop for LanguageWorker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(active) = self.active.take() {
            active.store(true, Ordering::Release);
        }
    }
}

fn execute(cached: &mut Option<CachedSession>, request: &Request) -> io::Result<NavigationReply> {
    // A single retry can absorb a save/rename burst or lockfile generated
    // during server startup. Never spin on a continuously changing project.
    for _ in 0..2 {
        if let Some(result) = execute_attempt(cached, request)? {
            return Ok(result);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::Interrupted,
        "Workspace files changed during navigation; rerun when changes settle",
    ))
}

fn execute_attempt(
    cached: &mut Option<CachedSession>,
    request: &Request,
) -> io::Result<Option<NavigationReply>> {
    let job = &request.job;
    let source = &job.source;
    let canceled = &request.canceled;
    if canceled.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Language navigation canceled",
        ));
    }
    let language = language_for_path(&source.path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "No language provider for this file",
        )
    })?;
    // Re-read the actual local preference immediately before startup/query.
    // Another window disabling or changing it must not authorize old settings.
    if !job.settings.read().is_ok_and(|settings| {
        settings.language_servers.get(language.settings_id) == Some(&job.server)
    }) {
        cached.take();
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Language server setting changed; refresh and retry",
        ));
    }
    let root = dunce::canonicalize(&source.root)?;
    let path = dunce::canonicalize(&source.path)?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Language navigation requires a saved file inside the local workspace",
        ));
    }
    if let Some(entry) = job.server.node_entrypoint.as_ref() {
        // Installed Node packages and runtime must not resolve inside the
        // current repository, even through junctions or symlinks.
        let local = [job.server.executable.as_str(), entry.as_str()]
            .iter()
            .all(|path| dunce::canonicalize(path).is_ok_and(|path| !path.starts_with(&root)));
        if !local {
            cached.take();
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Node language server must be installed outside the workspace",
            ));
        }
    }
    let launch = match job.server.launch(language.settings_id) {
        Ok(launch) => launch,
        Err(error) => {
            cached.take();
            return Err(error);
        }
    };
    if cached.as_ref().is_none_or(|session| {
        session.root != root
            || session.server != job.server
            || session
                .watch
                .as_ref()
                .is_none_or(|watch| !watch.is_current())
    }) {
        cached.take();
        // Monitor before initialize: project loading itself may change files.
        // If the platform cannot watch this root, use one-shot sessions
        // instead of keeping an unmonitored index between queries.
        let watch = WorkspaceLanguageWatch::start(&root).ok();
        let session = LspSession::start(&root, &launch, Duration::from_secs(25), canceled)?;
        *cached = Some(CachedSession {
            root,
            language: language.settings_id,
            server: job.server.clone(),
            session,
            watch,
            last_used: Instant::now(),
            last_approval_check: Instant::now(),
            settings: job.settings.clone(),
        });
    }
    let session = cached.as_mut().unwrap();
    let freshness = session.watch.as_ref().map(|watch| watch.stamp());
    if freshness.as_ref().is_some_and(|stamp| !stamp.is_current()) {
        cached.take();
        return Ok(None);
    }
    session.language = language.settings_id;
    session.settings = job.settings.clone();
    session.last_approval_check = Instant::now();
    let result = session.session.navigate_with_buffers(
        job.kind,
        &path,
        lsp_language_id(&path).unwrap(),
        &source.text,
        source.cursor,
        &job.buffers,
        Duration::from_secs(30),
        canceled,
    );
    session.last_used = Instant::now();
    let approved = job.settings.read().is_ok_and(|settings| {
        settings.language_servers.get(language.settings_id) == Some(&job.server)
    });
    if canceled.load(Ordering::Acquire) || !approved {
        cached.take();
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Language server setting or request changed",
        ));
    }
    if freshness.as_ref().is_some_and(|stamp| !stamp.is_current()) {
        cached.take();
        return Ok(None);
    }
    if freshness.is_none()
        || result.as_ref().is_err_and(|error| {
            !matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Unsupported
            )
        })
    {
        cached.take();
    }
    result.map(|result| Some(NavigationReply { result, freshness }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_language_server::navigation_text_hash;
    use std::path::Path;

    fn fixture_source(
        root: &Path,
        path: &Path,
        text: &str,
        cursor: usize,
    ) -> EditorNavigationSnapshot {
        EditorNavigationSnapshot {
            instance: 1,
            epoch: 1,
            root: root.to_path_buf(),
            path: path.to_path_buf(),
            text: text.to_owned(),
            cursor,
            selection: cursor..cursor,
            reversed: false,
        }
    }

    #[test]
    fn lsp_local_settings_require_explicit_review_and_guard_stale_edits() {
        let dir = tempfile::tempdir().unwrap();
        let store = NativeSettingsStore::new(dir.path());
        assert!(store.read().unwrap().language_servers.is_empty());
        let exe = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let approved = LocalLanguageServer {
            node_entrypoint: None,
            provider_id: "rust.rust-analyzer".into(),
            executable: exe.clone(),
        };
        assert!(store
            .compare_and_set_language_server("python", None, Some(&approved))
            .is_err());
        let relative = LocalLanguageServer {
            node_entrypoint: None,
            provider_id: "rust.rust-analyzer".into(),
            executable: "tool.exe".into(),
        };
        assert!(store
            .compare_and_set_language_server("rust", None, Some(&relative))
            .is_err());
        let stored = store
            .compare_and_set_language_server("rust", None, Some(&approved))
            .unwrap();
        assert_eq!(stored.language_servers.get("rust"), Some(&approved));
        assert!(store.get("editor.languageIntelligence").is_err());
        assert!(store
            .compare_and_set_language_server("rust", None, None)
            .is_err());
        let removed = store
            .compare_and_set_language_server("rust", Some(&approved), None)
            .unwrap();
        assert!(removed.language_servers.is_empty());
        assert_eq!(
            removed.agent_executable_paths,
            stored.agent_executable_paths
        );
    }

    #[test]
    fn lsp_worker_rejects_revoked_local_approval_before_spawning() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = root.join("fixture.rs");
        std::fs::write(&path, "fn fixture() {}").unwrap();
        let server = LocalLanguageServer {
            node_entrypoint: None,
            provider_id: "rust.rust-analyzer".into(),
            executable: std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        };
        let store = NativeSettingsStore::new(dir.path());
        let mut worker = LanguageWorker::new().unwrap();
        let result = worker
            .submit(NavigationJob {
                buffers: Arc::default(),
                source: fixture_source(&root, &path, "fn fixture() {}", 3),
                server,
                settings: store,
                kind: NavigationKind::Definition,
            })
            .unwrap()
            .wait();
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    /// Opt-in real installed provider. Only a synthetic, dependency-free Go
    /// module is opened; no user workspace or production settings are used.
    #[test]
    #[ignore = "requires an explicitly supplied installed gopls executable"]
    fn lsp_installed_gopls_semantic_navigation() {
        let exe = std::env::var("ALERA_TEST_GOPLS")
            .expect("set ALERA_TEST_GOPLS to reviewed gopls binary");
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let state = root.join("native-state");
        std::fs::create_dir(&state).unwrap();
        let store = NativeSettingsStore::new(&state);
        let server = LocalLanguageServer {
            node_entrypoint: None,
            provider_id: "go.gopls".into(),
            executable: exe,
        };
        store
            .compare_and_set_language_server("go", None, Some(&server))
            .unwrap();
        std::fs::write(
            root.join("go.mod"),
            "module example.invalid/native-fixture\n\ngo 1.21\n",
        )
        .unwrap();
        let path = root.join("main.go");
        let disk = "package fixture\n\ntype Speaker interface { Speak() string }\ntype Dog struct{}\nfunc (Dog) Speak() string { return \"woof\" }\nfunc Caller() string { return Dog{}.Speak() }\n";
        std::fs::write(&path, disk).unwrap();
        // The extra line exists only in the editor; the destination must be
        // based on the unsaved didOpen text, not the file's previous lines.
        let text = disk.replace("package fixture\n", "package fixture\n// Unsaved 中文 🦀\n");
        let mut worker = LanguageWorker::new().unwrap();
        let mut query = |kind, cursor| {
            worker
                .submit(NavigationJob {
                    buffers: Arc::default(),
                    source: fixture_source(&root, &path, &text, cursor),
                    server: server.clone(),
                    settings: store.clone(),
                    kind,
                })
                .unwrap()
                .wait()
                .unwrap()
        };
        let call = text.rfind("Speak()").unwrap() + 1;
        let definition = query(NavigationKind::Definition, call);
        assert!(
            definition
                .locations
                .iter()
                .any(|location| location.path == path
                    && location.line == 6
                    && location.text_hash == navigation_text_hash(&text)),
            "expected concrete method definition at unsaved line 6, got {:?}",
            definition.locations
        );
        let references = query(NavigationKind::References, call);
        assert!(references
            .locations
            .iter()
            .any(|location| location.path == path && location.line == 7));
        assert!(references
            .locations
            .iter()
            .any(|location| location.path == path && location.line == 6));
        let interface_method = text.find("Speak()").unwrap() + 1;
        let implementations = query(NavigationKind::Implementation, interface_method);
        assert!(
            implementations
                .locations
                .iter()
                .any(|location| location.path == path && location.line == 6),
            "expected interface implementation, got {:?}",
            implementations.locations
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), disk);
        drop(query);
        store
            .compare_and_set_language_server("go", Some(&server), None)
            .unwrap();
        let revoked = worker
            .submit(NavigationJob {
                buffers: Arc::default(),
                source: fixture_source(&root, &path, &text, call),
                server,
                settings: store,
                kind: NavigationKind::Definition,
            })
            .unwrap()
            .wait()
            .unwrap_err();
        assert_eq!(revoked.kind(), io::ErrorKind::PermissionDenied);
    }
    /// Opt-in actual Rust provider; never touches the production workspace.
    #[test]
    #[ignore = "requires an explicitly supplied installed rust-analyzer binary"]
    fn lsp_installed_rust_analyzer_semantic_navigation() {
        let executable =
            std::env::var("ALERA_TEST_RUST_ANALYZER").expect("provide installed rust-analyzer");
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let state = root.join("native-state");
        std::fs::create_dir(&state).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        let store = NativeSettingsStore::new(&state);
        let server = LocalLanguageServer {
            node_entrypoint: None,
            provider_id: "rust.rust-analyzer".into(),
            executable,
        };
        store
            .compare_and_set_language_server("rust", None, Some(&server))
            .unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"alera-lsp-fixture\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        let path = root.join("src/lib.rs");
        let disk = "pub trait Speak { fn speak(&self) -> u32; }\npub struct Dog;\nimpl Speak for Dog { fn speak(&self) -> u32 { 1 } }\npub fn answer() -> u32 { 42 }\npub fn caller() -> u32 { answer() }\n";
        std::fs::write(&path, disk).unwrap();
        let text = format!("// Unsaved 中文 🦀\n{disk}");
        let mut worker = LanguageWorker::new().unwrap();
        let mut query = |kind, cursor| {
            let mut last = String::new();
            for _ in 0..3 {
                match worker
                    .submit(NavigationJob {
                        buffers: Arc::default(),
                        source: fixture_source(&root, &path, &text, cursor),
                        server: server.clone(),
                        settings: store.clone(),
                        kind,
                    })
                    .unwrap()
                    .wait()
                {
                    Ok(result) if !result.locations.is_empty() => return result,
                    Ok(_) => last = "empty while server indexes".into(),
                    Err(error) => last = error.to_string(),
                }
                thread::sleep(Duration::from_secs(2));
            }
            panic!("rust-analyzer did not return {kind:?}: {last}");
        };
        let call = text.rfind("answer()").unwrap() + 1;
        let definition = query(NavigationKind::Definition, call);
        assert!(
            definition
                .locations
                .iter()
                .any(|location| location.path == path
                    && location.line == 5
                    && location.text_hash == navigation_text_hash(&text)),
            "wrong definition: {:?}",
            definition.locations
        );
        let references = query(NavigationKind::References, call);
        assert!(references
            .locations
            .iter()
            .any(|location| location.path == path && location.line == 5));
        assert!(references
            .locations
            .iter()
            .any(|location| location.path == path && location.line == 6));
        let trait_name = text.find("trait Speak").unwrap() + "trait ".len() + 1;
        let implementations = query(NavigationKind::Implementation, trait_name);
        assert!(
            implementations
                .locations
                .iter()
                .any(|location| location.path == path && location.line == 4),
            "wrong trait implementation: {:?}",
            implementations.locations
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), disk);
    }

    /// Test Flutter's actual SDK executable instead of its Windows batch
    /// wrapper. Synthetic Dart package with no dependencies or pub get.
    #[test]
    #[ignore = "requires an explicitly supplied installed Dart SDK executable"]
    fn lsp_installed_dart_semantic_navigation() {
        let executable =
            std::env::var("ALERA_TEST_DART").expect("provide direct Dart SDK executable");
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let state = root.join("native-state");
        std::fs::create_dir(&state).unwrap();
        std::fs::create_dir(root.join("lib")).unwrap();
        let store = NativeSettingsStore::new(&state);
        let server = LocalLanguageServer {
            node_entrypoint: None,
            provider_id: "dart.analysis-server".into(),
            executable,
        };
        store
            .compare_and_set_language_server("dart", None, Some(&server))
            .unwrap();
        std::fs::write(
            root.join("pubspec.yaml"),
            "name: alera_lsp_fixture\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\n",
        )
        .unwrap();
        let path = root.join("lib/fixture.dart");
        let disk="abstract class Speaker { int speak(); }\nclass Dog implements Speaker { int speak() => 1; }\nint answer() => 42;\nint caller() => answer();\n";
        std::fs::write(&path, disk).unwrap();
        let text = format!("// Unsaved 中文 🦀\n{disk}");
        let mut worker = LanguageWorker::new().unwrap();
        let mut query = |kind, cursor| {
            let mut last = String::new();
            for _ in 0..4 {
                match worker
                    .submit(NavigationJob {
                        buffers: Arc::default(),
                        source: fixture_source(&root, &path, &text, cursor),
                        server: server.clone(),
                        settings: store.clone(),
                        kind,
                    })
                    .unwrap()
                    .wait()
                {
                    Ok(result) if !result.locations.is_empty() => return result,
                    Ok(_) => last = "empty while server indexes".into(),
                    Err(error) => last = error.to_string(),
                }
                thread::sleep(Duration::from_secs(2));
            }
            panic!("Dart analysis server did not return {kind:?}: {last}");
        };
        let call = text.rfind("answer()").unwrap() + 1;
        let definition = query(NavigationKind::Definition, call);
        assert!(
            definition
                .locations
                .iter()
                .any(|location| location.path == path
                    && location.line == 4
                    && location.text_hash == navigation_text_hash(&text)),
            "wrong Dart definition: {:?}",
            definition.locations
        );
        let references = query(NavigationKind::References, call);
        assert!(references
            .locations
            .iter()
            .any(|location| location.path == path && location.line == 5));
        let interface = text.find("class Speaker").unwrap() + "class ".len() + 1;
        let implementations = query(NavigationKind::Implementation, interface);
        assert!(
            implementations
                .locations
                .iter()
                .any(|location| location.path == path && location.line == 3),
            "wrong Dart implementation: {:?}",
            implementations.locations
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), disk);
    }

    /// Actual installed ty, no dependency resolution or user project.
    #[test]
    #[ignore = "requires explicitly supplied installed ty executable"]
    fn lsp_installed_ty_semantic_navigation() {
        let exe = std::env::var("ALERA_TEST_TY").expect("provide installed ty executable");
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = root.join("fixture.py");
        let disk="from abc import ABC, abstractmethod\n\nclass Speaker(ABC):\n    @abstractmethod\n    def speak(self) -> int: ...\n\nclass Dog(Speaker):\n    def speak(self) -> int:\n        return 1\n\ndef answer() -> int:\n    return 42\n\ndef caller() -> int:\n    return answer()\n";
        std::fs::write(&path, disk).unwrap();
        std::fs::write(root.join("pyproject.toml"),"[project]\nname = \"alera-lsp-fixture\"\nversion = \"0.0.0\"\nrequires-python = \">=3.10\"\n").unwrap();
        let text = format!("# Unsaved 中文 🦀\n{disk}");
        let state = root.join("state");
        std::fs::create_dir(&state).unwrap();
        let store = NativeSettingsStore::new(&state);
        let server = LocalLanguageServer {
            provider_id: "python.ty".into(),
            executable: exe,
            node_entrypoint: None,
        };
        store
            .compare_and_set_language_server("python", None, Some(&server))
            .unwrap();
        let mut worker = LanguageWorker::new().unwrap();
        let mut query = |kind, cursor| {
            let mut last = String::new();
            for _ in 0..3 {
                match worker
                    .submit(NavigationJob {
                        buffers: Arc::default(),
                        source: fixture_source(&root, &path, &text, cursor),
                        server: server.clone(),
                        settings: store.clone(),
                        kind,
                    })
                    .unwrap()
                    .wait()
                {
                    Ok(result) if !result.locations.is_empty() => return result,
                    Ok(_) => last = "empty result".into(),
                    Err(error) => last = error.to_string(),
                }
                thread::sleep(Duration::from_secs(1));
            }
            panic!("ty did not return {kind:?}: {last}");
        };
        let call = text.rfind("answer()").unwrap() + 1;
        let definition = query(NavigationKind::Definition, call);
        assert!(
            definition.locations.iter().any(|loc| loc.path == path
                && loc.line == 12
                && loc.text_hash == navigation_text_hash(&text)),
            "wrong ty definition: {:?}",
            definition.locations
        );
        let references = query(NavigationKind::References, call);
        assert!(references
            .locations
            .iter()
            .any(|loc| loc.path == path && loc.line == 12));
        assert!(references
            .locations
            .iter()
            .any(|loc| loc.path == path && loc.line == 16));
        drop(query);
        let abstract_method = text.find("def speak").unwrap() + 5;
        // Implementation is an optional LSP capability. ty 0.0.21 does
        // not advertise it; newer versions may. A refusal must not make
        // ordinary navigation unusable or restart the warm session.
        let implementation = worker
            .submit(NavigationJob {
                buffers: Arc::default(),
                source: fixture_source(&root, &path, &text, abstract_method),
                server: server.clone(),
                settings: store.clone(),
                kind: NavigationKind::Implementation,
            })
            .unwrap()
            .wait();
        match implementation {
            Ok(found) => assert!(
                found
                    .locations
                    .iter()
                    .any(|loc| loc.path == path && loc.line == 9),
                "wrong ty implementation: {:?}",
                found.locations
            ),
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::Unsupported);
                println!("TY_CAPABILITY: installed server does not advertise Implementation");
            }
        }
        let subsequent = worker
            .submit(NavigationJob {
                buffers: Arc::default(),
                source: fixture_source(&root, &path, &text, call),
                server: server.clone(),
                settings: store.clone(),
                kind: NavigationKind::Definition,
            })
            .unwrap()
            .wait()
            .unwrap();
        assert!(subsequent
            .locations
            .iter()
            .any(|loc| loc.path == path && loc.line == 12));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), disk);
    }

    /// Real installed Node process, but synthetic package entrypoints for
    /// the three allowed npm providers. This tests the launcher/transport,
    /// not the semantics of uninstalled third-party language servers.
    #[test]
    #[ignore = "requires explicitly supplied installed Node executable"]
    fn lsp_installed_node_launches_reviewed_npm_entrypoints() {
        let node = dunce::canonicalize(
            std::env::var_os("ALERA_TEST_NODE").expect("provide installed Node"),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let workspace = root.join("workspace");
        let tools = root.join("tools/node_modules");
        let state = root.join("state");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let store = NativeSettingsStore::new(&state);
        let script = r#"
const {Buffer}=require('node:buffer');
if (process.argv.slice(2).join('|') !== '--stdio' ||
    process.env.NODE_OPTIONS || process.env.NODE_PATH) process.exit(17);
let input=Buffer.alloc(0), doc;
function send(msg) {
  const body=Buffer.from(JSON.stringify({jsonrpc:'2.0',...msg}),'utf8');
  process.stdout.write(Buffer.concat([Buffer.from('Content-Length: '+body.length+'\r\n\r\n'),body]));
}
function handle(msg) {
  if(msg.method==='initialize') {
    send({id:msg.id,result:{capabilities:{textDocumentSync:1,definitionProvider:true,referencesProvider:true}}});
  } else if(msg.method==='textDocument/didOpen') {
    doc=msg.params.textDocument;
  } else if(msg.method==='textDocument/didChange') {
    doc.text=msg.params.contentChanges[0].text;
  } else if(msg.method==='textDocument/definition'||msg.method==='textDocument/references') {
    if(!doc || !doc.text.includes('🦀')) process.exit(18);
    const loc={uri:doc.uri,range:{start:{line:1,character:0},end:{line:1,character:6}}};
    send({id:msg.id,result:msg.method.endsWith('definition')?loc:[loc]});
  } else if(msg.method==='shutdown') {send({id:msg.id,result:null});}
  else if(msg.method==='exit'){process.exit(0);}
}
process.stdin.on('data',chunk=>{
  input=Buffer.concat([input,chunk]);
  for(;;){
    const split=input.indexOf('\r\n\r\n'); if(split<0)return;
    const match=/Content-Length:\s*(\d+)/i.exec(input.subarray(0,split).toString());
    if(!match)process.exit(19);
    const n=Number(match[1]); if(input.length<split+4+n)return;
    const msg=JSON.parse(input.subarray(split+4,split+4+n).toString());
    input=input.subarray(split+4+n); handle(msg);
  }
});
"#;
        for (language, provider_id, extension) in [
            ("python", "python.pyright", "py"),
            (
                "typescript",
                "typescript-javascript.typescript-language-server",
                "ts",
            ),
            ("php", "php.intelephense", "php"),
        ] {
            let provider = crate::native_language_npm::npm_provider(provider_id).unwrap();
            let package = tools.join(provider.package);
            std::fs::create_dir_all(&package).unwrap();
            let entry = package.join("server.cjs");
            std::fs::write(&entry, script).unwrap();
            let manifest = package.join("package.json");
            std::fs::write(&manifest,serde_json::json!({"name":provider.package,"bin":{(provider.command):"server.cjs"}}).to_string()).unwrap();
            let path = workspace.join(format!("source.{extension}"));
            let disk = "symbol = 1\n";
            std::fs::write(&path, disk).unwrap();
            let text = format!("# Unsaved 中文 🦀\n{disk}");
            let server = LocalLanguageServer {
                provider_id: provider_id.into(),
                executable: node.to_str().unwrap().into(),
                node_entrypoint: Some(entry.to_str().unwrap().into()),
            };
            let saved = store
                .compare_and_set_language_server(language, None, Some(&server))
                .unwrap();
            assert_eq!(saved.language_servers.get(language), Some(&server));
            // Old direct approvals deserialize without an entrypoint; bare
            // Node and cross-provider script configurations are refused.
            let legacy: LocalLanguageServer = serde_json::from_value(
                serde_json::json!({"provider_id":"go.gopls","executable":"gopls"}),
            )
            .unwrap();
            assert!(legacy.node_entrypoint.is_none());
            let mut bare = server.clone();
            bare.node_entrypoint = None;
            assert!(!bare.valid_shape(language));
            let mut cached = None;
            let make_request = |kind| {
                let (reply, _receiver) = mpsc::sync_channel(1);
                Request {
                    job: NavigationJob {
                        buffers: Arc::default(),
                        source: fixture_source(
                            &workspace,
                            &path,
                            &text,
                            text.find("symbol").unwrap(),
                        ),
                        server: server.clone(),
                        settings: store.clone(),
                        kind,
                    },
                    canceled: Arc::new(AtomicBool::new(false)),
                    reply,
                }
            };
            let def = execute(&mut cached, &make_request(NavigationKind::Definition)).unwrap();
            assert_eq!(def.locations.len(), 1);
            assert_eq!(def.locations[0].line, 2);
            assert_eq!(def.locations[0].text_hash, navigation_text_hash(&text));
            let unsupported =
                execute(&mut cached, &make_request(NavigationKind::Implementation)).unwrap_err();
            assert_eq!(unsupported.kind(), io::ErrorKind::Unsupported);
            assert!(
                cached.is_some(),
                "optional unsupported method must retain the healthy session"
            );
            let refs = execute(&mut cached, &make_request(NavigationKind::References)).unwrap();
            assert_eq!(refs.locations, def.locations);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), disk);
            // Package manifest changed: no implicit authorization to run the
            // replacement, and previously retained server is reaped.
            std::fs::write(package.join("other.cjs"), "throw new Error('not approved')").unwrap();
            std::fs::write(
                &manifest,
                serde_json::json!({"name":provider.package,"bin":{(provider.command):"other.cjs"}})
                    .to_string(),
            )
            .unwrap();
            assert!(execute(&mut cached, &make_request(NavigationKind::Definition)).is_err());
            assert!(cached.is_none());
            println!("NODE_LAUNCH_PASS {provider_id}: exact pair, real stdio, unsupported capability, manifest change");
        }
    }

    #[test]
    #[ignore = "requires explicitly supplied installed ty executable"]
    fn lsp_installed_ty_refreshes_cross_file_definition_after_disk_edit() {
        let executable = std::env::var("ALERA_TEST_TY").expect("provide installed ty executable");
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let workspace = root.join("workspace");
        let state = root.join("state");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let store = NativeSettingsStore::new(&state);
        let server = LocalLanguageServer {
            provider_id: "python.ty".into(),
            executable,
            node_entrypoint: None,
        };
        store
            .compare_and_set_language_server("python", None, Some(&server))
            .unwrap();
        std::fs::write(workspace.join("pyproject.toml"),"[project]\nname = \"alera-watch-fixture\"\nversion = \"0.0.0\"\nrequires-python = \">=3.10\"\n").unwrap();
        let source = workspace.join("caller.py");
        let target = workspace.join("helper.py");
        let disk = "from helper import answer\n\ndef caller() -> int:\n    return answer()\n";
        let text = format!("# Unsaved 中文 🦀\n{disk}");
        let before = "def answer() -> int:\n    return 42\n";
        let after = format!("# External edit\n# Shifted definition\n{before}");
        std::fs::write(&source, disk).unwrap();
        std::fs::write(&target, before).unwrap();
        let mut worker = LanguageWorker::new().unwrap();
        let mut query = || {
            worker
                .submit(NavigationJob {
                    buffers: Arc::default(),
                    source: fixture_source(
                        &workspace,
                        &source,
                        &text,
                        text.rfind("answer()").unwrap() + 1,
                    ),
                    server: server.clone(),
                    settings: store.clone(),
                    kind: NavigationKind::Definition,
                })
                .unwrap()
                .wait()
                .unwrap()
        };
        let initial = query();
        assert!(
            initial.freshness.is_some(),
            "fixture requires actual filesystem watching"
        );
        assert!(
            initial.locations.iter().any(|loc| loc.path == target
                && loc.line == 1
                && loc.text_hash == navigation_text_hash(before)),
            "initial cross-file definition: {:?}",
            initial.locations
        );
        let warm = query();
        assert!(
            warm.is_current() && initial.is_current(),
            "unchanged queries invalidated the warm session"
        );
        assert_eq!(warm.locations, initial.locations);
        std::fs::write(&target, &after).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while initial.is_current() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !initial.is_current() && !warm.is_current(),
            "external edit did not invalidate returned rows"
        );
        let refreshed = query();
        assert!(refreshed.is_current());
        assert!(
            refreshed.locations.iter().any(|loc| loc.path == target
                && loc.line == 3
                && loc.text_hash == navigation_text_hash(&after)),
            "stale cross-file definition: {:?}",
            refreshed.locations
        );
        std::fs::rename(&target, workspace.join("renamed.py")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while refreshed.is_current() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !refreshed.is_current(),
            "external rename did not invalidate returned rows"
        );
        let renamed = query();
        assert!(
            renamed.locations.iter().all(|loc| loc.path != target),
            "removed file returned as definition"
        );
        assert_eq!(std::fs::read_to_string(&source).unwrap(), disk);
        println!("TY_WATCH_PASS: warm reuse; external edit line 1 -> 3; rename invalidates prior results; active unsaved source untouched");
    }

    /// Use installed provider with two real files and a second unsaved
    /// buffer. Verify target coordinate conversion against its exact text,
    /// incremental overlay updates, and didClose restoring disk content.
    fn multi_buffer_provider(
        language: &str,
        provider_id: &str,
        variable: &str,
        extension: &str,
        manifest: (&str, &str),
        source_disk: &str,
        target_disk: &str,
        prefix: &str,
    ) {
        let executable = std::env::var(variable).expect("provide installed language server");
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let workspace = root.join("workspace");
        let state = root.join("state");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let store = NativeSettingsStore::new(&state);
        let server = LocalLanguageServer {
            provider_id: provider_id.into(),
            executable,
            node_entrypoint: None,
        };
        store
            .compare_and_set_language_server(language, None, Some(&server))
            .unwrap();
        std::fs::write(workspace.join(manifest.0), manifest.1).unwrap();
        let source = workspace.join(format!("caller.{extension}"));
        let target = workspace.join(format!("helper.{extension}"));
        std::fs::write(&source, source_disk).unwrap();
        std::fs::write(&target, target_disk).unwrap();
        let source_text = format!("{prefix} Unsaved 中文 🦀\n{source_disk}");
        let target_first = format!("{prefix} Dirty target 中文 🦀\n{target_disk}");
        let target_second = format!("{prefix} Another change\n{target_first}");
        let symbol = if language == "go" { "Answer" } else { "answer" };
        let cursor = source_text.rfind(&format!("{symbol}()")).unwrap() + 1;
        let mut worker = LanguageWorker::new().unwrap();
        let mut query = |kind, buffers: Vec<NavigationBuffer>| {
            worker
                .submit(NavigationJob {
                    source: fixture_source(&workspace, &source, &source_text, cursor),
                    buffers: Arc::new(buffers),
                    server: server.clone(),
                    settings: store.clone(),
                    kind,
                })
                .unwrap()
                .wait()
                .unwrap()
        };
        let overlay = |text: &str| {
            vec![NavigationBuffer {
                instance: 2,
                path: target.clone(),
                text: text.into(),
            }]
        };
        let disk_line = if language == "go" { 2 } else { 1 };
        let assert_definition = |result: &NavigationReply, line: usize, text: &str| {
            assert!(
                result.locations.iter().any(|loc| loc.path == target
                    && loc.line == line
                    && loc.text_hash == navigation_text_hash(text)),
                "expected target line {line}, got {:?}",
                result.locations
            );
        };
        let initial = query(NavigationKind::Definition, overlay(&target_first));
        assert_definition(&initial, disk_line + 1, &target_first);
        let warm = query(NavigationKind::Definition, overlay(&target_first));
        assert_eq!(warm.locations, initial.locations);
        assert!(
            initial.is_current() && warm.is_current(),
            "unchanged buffers restarted the session"
        );
        let changed = query(NavigationKind::Definition, overlay(&target_second));
        assert_definition(&changed, disk_line + 2, &target_second);
        let refs = query(NavigationKind::References, overlay(&target_second));
        assert_definition(&refs, disk_line + 2, &target_second);
        assert!(
            refs.locations.iter().any(
                |loc| loc.path == source && loc.text_hash == navigation_text_hash(&source_text)
            ),
            "source reference does not use active unsaved content"
        );
        let closed = query(NavigationKind::Definition, vec![]);
        assert_definition(&closed, disk_line, target_disk);
        assert!(
            initial.is_current() && closed.is_current(),
            "overlay-only changes restarted the disk session"
        );
        assert_eq!(std::fs::read_to_string(&source).unwrap(), source_disk);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), target_disk);
        println!("MULTI_BUFFER_PASS {provider_id}: unsaved target, incremental shift, references, didClose to disk; warm session retained");
    }

    #[test]
    #[ignore = "requires explicitly supplied installed gopls"]
    fn lsp_installed_gopls_multi_unsaved_buffers() {
        multi_buffer_provider(
            "go",
            "go.gopls",
            "ALERA_TEST_GOPLS",
            "go",
            ("go.mod", "module example.invalid/multi-buffer\n\ngo 1.21\n"),
            "package fixture\nfunc Caller() int { return Answer() }\n",
            "package fixture\nfunc Answer() int { return 42 }\n",
            "//",
        );
    }

    #[test]
    #[ignore = "requires explicitly supplied installed ty"]
    fn lsp_installed_ty_multi_unsaved_buffers() {
        multi_buffer_provider("python","python.ty","ALERA_TEST_TY","py",
            ("pyproject.toml","[project]\nname = \"alera-multi-buffer\"\nversion = \"0.0.0\"\nrequires-python = \">=3.10\"\n"),
            "from helper import answer\n\ndef caller() -> int:\n    return answer()\n",
            "def answer() -> int:\n    return 42\n","#");
    }
}
