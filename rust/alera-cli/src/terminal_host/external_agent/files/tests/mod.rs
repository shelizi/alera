//! A throwaway repository and a claim check that only the test controls.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use alera_core::runtime::RuntimeStore;
use chrono::Utc;
use git2::{Repository, Signature};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::super::{
    CallContext, Claim, ClaimCheck, ErrorCode, ExternalAccess, ExternalError, ExternalFuture,
    ExternalToolHandler,
};
use super::FileTools;

mod commit;
mod read;
mod write;

struct FakeClaims {
    claim: Mutex<Claim>,
    calls: AtomicUsize,
    /// The number of checks that still pass.
    passes: AtomicUsize,
    /// The number of checks that still allow writing.
    writable_passes: AtomicUsize,
}

impl ClaimCheck for FakeClaims {
    fn claim<'a>(&'a self, _: &'a CallContext, _: &'a str) -> ExternalFuture<'a, Claim> {
        Box::pin(async move {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if call >= self.passes.load(Ordering::SeqCst) {
                return Err(ErrorCode::LeaseExpired.into());
            }
            let mut claim = self.claim.lock().unwrap().clone();
            claim.writable &= call < self.writable_passes.load(Ordering::SeqCst);
            Ok(claim)
        })
    }
}

struct Fixture {
    _folder: tempfile::TempDir,
    worktree: PathBuf,
    outside: PathBuf,
    claims: Arc<FakeClaims>,
    tools: FileTools,
}

impl Fixture {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(folder.path()).unwrap();
        let (worktree, outside, runtime) = (
            base.join("work"),
            base.join("outside"),
            base.join("runtime"),
        );
        for directory in [&worktree, &outside, &runtime] {
            fs::create_dir(directory).unwrap();
        }
        let repo = Repository::init(&worktree).unwrap();
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Fixture").unwrap();
        config
            .set_str("user.email", "fixture@example.invalid")
            .unwrap();
        config.set_bool("commit.gpgsign", false).unwrap();
        config.set_bool("core.autocrlf", false).unwrap();
        // Keeps the ignore rules of the user of this computer out.
        let no_excludes = base.join("no-excludes");
        config
            .set_str("core.excludesfile", no_excludes.to_str().unwrap())
            .unwrap();

        write_file(&worktree, ".gitignore", "*.log\nbuild/\n");
        write_file(&worktree, "src/main.rs", "fn main() {}\n");
        write_file(&worktree, "kept.log", "tracked needle\n");
        let mut index = repo.index().unwrap();
        for path in [".gitignore", "src/main.rs"] {
            index.add_path(Path::new(path)).unwrap();
        }
        index
            .add_all(["kept.log"], git2::IndexAddOption::FORCE, None)
            .unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let author = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let head = repo
            .commit(Some("HEAD"), &author, &author, "initial", &tree, &[])
            .unwrap();
        let branch = repo.head().unwrap().shorthand().unwrap().to_owned();

        let claims = Arc::new(FakeClaims {
            claim: Mutex::new(Claim {
                assignment_id: "assignment".into(),
                worktree: worktree.clone(),
                base_commit: head.to_string(),
                branch,
                writable: true,
            }),
            calls: AtomicUsize::new(0),
            passes: AtomicUsize::new(usize::MAX),
            writable_passes: AtomicUsize::new(usize::MAX),
        });
        let tools = FileTools {
            claims: claims.clone(),
            store: RuntimeStore::open(&runtime).await.unwrap(),
            runtime_dir: runtime,
        };
        Self {
            _folder: folder,
            worktree,
            outside,
            claims,
            tools,
        }
    }

    fn repo(&self) -> Repository {
        Repository::open(&self.worktree).unwrap()
    }

    fn write(&self, path: &str, content: &str) {
        write_file(&self.worktree, path, content);
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.worktree.join(path)).unwrap()
    }

    async fn call(&self, tool: &str, arguments: Value) -> Result<Value, ExternalError> {
        self.call_as(ExternalAccess::Write, tool, arguments).await
    }

    async fn call_as(
        &self,
        access: ExternalAccess,
        tool: &str,
        mut arguments: Value,
    ) -> Result<Value, ExternalError> {
        arguments["claimId"] = json!("clm_test");
        let context = CallContext {
            agent_id: "agent".into(),
            grant_id: "grant".into(),
            access,
            now: Utc::now(),
        };
        self.tools
            .call(&context, tool, arguments.as_object().unwrap())
            .await
    }

    async fn code(&self, tool: &str, arguments: Value) -> ErrorCode {
        self.call(tool, arguments).await.unwrap_err().code
    }

    /// `apply_patch` with these changes.
    async fn patch(&self, changes: Value) -> Result<Value, ExternalError> {
        self.call(
            "apply_patch",
            json!({ "requestId": "request-1", "changes": changes }),
        )
        .await
    }
}

fn write_file(root: &Path, path: &str, content: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn sha(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn paths(entries: &Value) -> Vec<&str> {
    entries
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect()
}
