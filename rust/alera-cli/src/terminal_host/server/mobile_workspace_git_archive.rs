//! Bounded, authenticated export of an immutable Git commit. Archives are
//! streamed to a private temporary file, never to a phone-supplied Host path.
use super::{
    checked_mobile_git_commit, known_workspace_paths, mobile_git_authorized_branch_tips,
    mobile_git_selected_tag, open_mobile_git_repository, open_validated_mobile_workspace_root,
    require_string_key, resolve_mobile_git_tag, spawn_blocking_workspace,
    workspace_for_mobile_file_request, HostError, HostResult, MobileWorkspaceFileOperation,
};
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use uuid::Uuid;

const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
const MAX_CHUNK: u64 = 256 * 1024;
const MAX_ACTIVE: usize = 4;
const TTL: Duration = Duration::from_secs(600);
const TIMEOUT: Duration = Duration::from_secs(90);
static CREATION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
static ARCHIVES: OnceLock<Mutex<HashMap<String, Arc<Archive>>>> = OnceLock::new();

struct Archive {
    owner: u64,
    workspace_id: String,
    project_id: String,
    instance_id: String,
    workspace_path: String,
    target: String,
    format: String,
    dir: tempfile::TempDir,
    bytes: u64,
    digest: String,
    created: Instant,
}

impl Archive {
    fn path(&self) -> PathBuf {
        self.dir.path().join("archive")
    }
    fn name(&self) -> String {
        format!("git-{}.{}", &self.target[..12], self.format)
    }
    fn matches(&self, owner: u64, workspace: &Workspace) -> bool {
        self.owner == owner
            && self.workspace_id == workspace.id
            && self.project_id == workspace.project_id
            && self.instance_id == workspace.instance_id
            && self.workspace_path == workspace.path
            && self.created.elapsed() < TTL
    }
}

fn unavailable() -> HostError {
    HostError::state("Git archive is unavailable. Start a new export.")
}

fn registry() -> &'static Mutex<HashMap<String, Arc<Archive>>> {
    ARCHIVES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn release(owner: u64, id: &str) {
    if let Ok(mut entries) = registry().lock() {
        if entries
            .get(id)
            .is_some_and(|archive| archive.owner == owner)
        {
            entries.remove(id);
        }
    }
}

pub(super) fn disconnect(owner: u64) {
    if let Ok(mut entries) = registry().lock() {
        entries.retain(|_, archive| archive.owner != owner && archive.created.elapsed() < TTL);
    }
}

fn register(archive: Archive) -> HostResult<String> {
    let mut entries = registry().lock().map_err(|_| unavailable())?;
    entries.retain(|_, entry| entry.created.elapsed() < TTL);
    if entries.len() >= MAX_ACTIVE || entries.values().any(|entry| entry.owner == archive.owner) {
        return Err(HostError::state(
            "Too many active Git exports. Finish or cancel the previous export.",
        ));
    }
    let id = Uuid::new_v4().simple().to_string();
    entries.insert(id.clone(), Arc::new(archive));
    Ok(id)
}

fn lookup(owner: u64, workspace: &Workspace, id: &str) -> HostResult<Arc<Archive>> {
    let mut entries = registry().lock().map_err(|_| unavailable())?;
    entries.retain(|_, entry| entry.created.elapsed() < TTL);
    entries
        .get(id)
        .filter(|entry| entry.matches(owner, workspace))
        .cloned()
        .ok_or_else(unavailable)
}

fn valid_format(format: &str) -> bool {
    matches!(format, "zip" | "tar")
}

async fn create_file(
    root: &Path,
    target: &str,
    format: &str,
    path: &Path,
    limit: u64,
) -> HostResult<(u64, String)> {
    if !valid_format(format) || target.len() != 40 || !target.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(HostError::format(
            "Select a complete commit ID and ZIP or TAR",
        ));
    }
    let mut command = alera_core::child_process::windowless_async_command("git");
    command
        .arg("--no-replace-objects")
        .arg("archive")
        .arg(format!("--format={format}"))
        .arg(target)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|_| HostError::state("Could not start Git archive"))?;
    let mut stdout = child.stdout.take().ok_or_else(unavailable)?;
    let operation = async {
        let mut file = tokio::fs::File::create(path)
            .await
            .map_err(|_| unavailable())?;
        let mut digest = Sha256::new();
        let mut total = 0u64;
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let count = stdout.read(&mut buffer).await.map_err(|_| unavailable())?;
            if count == 0 {
                break;
            }
            total += count as u64;
            if total > limit {
                return Err(HostError::state(
                    "Archive exceeds the mobile 64 MiB export limit",
                ));
            }
            digest.update(&buffer[..count]);
            file.write_all(&buffer[..count])
                .await
                .map_err(|_| unavailable())?;
        }
        file.flush().await.map_err(|_| unavailable())?;
        if !child.wait().await.map_err(|_| unavailable())?.success() || total == 0 {
            return Err(HostError::state("Git archive failed"));
        }
        Ok((total, hex::encode(digest.finalize())))
    };
    match tokio::time::timeout(TIMEOUT, operation).await {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(error)) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(error)
        }
        Err(_) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(HostError::timeout("Git archive timed out"))
        }
    }
}

async fn read_chunk(archive: &Archive, id: &str, offset: u64, length: u64) -> HostResult<Value> {
    if offset >= archive.bytes || length == 0 || length > MAX_CHUNK {
        return Err(HostError::format("Invalid archive read range"));
    }
    let count = length.min(archive.bytes - offset) as usize;
    let mut file = tokio::fs::File::open(archive.path())
        .await
        .map_err(|_| unavailable())?;
    if file.metadata().await.map_err(|_| unavailable())?.len() != archive.bytes {
        return Err(unavailable());
    }
    file.seek(std::io::SeekFrom::Start(offset))
        .await
        .map_err(|_| unavailable())?;
    let mut bytes = vec![0u8; count];
    file.read_exact(&mut bytes)
        .await
        .map_err(|_| unavailable())?;
    Ok(
        json!({"archiveId":id,"offset":offset,"nextOffset":offset + count as u64,
        "totalBytes":archive.bytes,"dataBase64":STANDARD.encode(bytes)}),
    )
}

fn active(workspace: &Workspace) -> bool {
    workspace.status == WorkspaceStatus::Active && workspace.archived_at.is_none()
}

pub(super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitArchiveRelease {
        let id = require_string_key(payload, "archiveId")?;
        release(owner, &id);
        return Ok(json!({"archiveId":id}));
    }
    if !active(&workspace) {
        return Err(HostError::state("Select an active workspace"));
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceGitArchiveRead {
        let id = require_string_key(payload, "archiveId")?;
        let archive = lookup(owner, &workspace, &id)?;
        let offset = payload["offset"]
            .as_u64()
            .ok_or_else(|| HostError::format("Archive offset required"))?;
        let length = payload["length"]
            .as_u64()
            .ok_or_else(|| HostError::format("Archive length required"))?;
        return read_chunk(&archive, &id, offset, length).await;
    }
    let _permit = CREATION
        .try_acquire()
        .map_err(|_| HostError::state("Another Git export is running"))?;
    {
        let mut entries = registry().lock().map_err(|_| unavailable())?;
        entries.retain(|_, entry| entry.created.elapsed() < TTL);
        if entries.len() >= MAX_ACTIVE || entries.values().any(|entry| entry.owner == owner) {
            return Err(HostError::state("Finish or cancel the previous Git export"));
        }
    }
    let target = require_string_key(payload, "targetOid")?;
    let format = require_string_key(payload, "format")?;
    if !valid_format(&format) {
        return Err(HostError::format("Choose ZIP or TAR"));
    }
    let tag = mobile_git_selected_tag(payload)?;
    let roots = known_workspace_paths(store).await?;
    let path = workspace.path.clone();
    let requested = target.clone();
    let (root, target) = spawn_blocking_workspace("Git archive review", move || {
        let root = open_validated_mobile_workspace_root(&path, roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let mut tips = mobile_git_authorized_branch_tips(&repo, tag.is_none())?;
        if let Some(tag) = tag.as_ref() {
            tips.push(resolve_mobile_git_tag(&repo, tag)?);
        }
        let commit = checked_mobile_git_commit(&repo, &requested, &tips)?;
        Ok((root.canonical_path().to_owned(), commit.id().to_string()))
    })
    .await?;
    let dir = tempfile::Builder::new()
        .prefix("alera-git-export-")
        .tempdir()
        .map_err(|_| unavailable())?;
    let (bytes, digest) = create_file(
        &root,
        &target,
        &format,
        &dir.path().join("archive"),
        MAX_ARCHIVE,
    )
    .await?;
    let current = store
        .find_workspace(&workspace.id)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    if !active(&current)
        || current.instance_id != workspace.instance_id
        || current.project_id != workspace.project_id
        || current.path != workspace.path
    {
        return Err(unavailable());
    }
    let archive = Archive {
        owner,
        workspace_id: workspace.id,
        project_id: workspace.project_id,
        instance_id: workspace.instance_id,
        workspace_path: workspace.path,
        target,
        format,
        dir,
        bytes,
        digest,
        created: Instant::now(),
    };
    let response = json!({"workspaceId":archive.workspace_id,"targetOid":archive.target,
        "format":archive.format,"fileName":archive.name(),"totalBytes":archive.bytes,
        "sha256":archive.digest});
    let id = register(archive)?;
    let expiry_id = id.clone();
    tokio::spawn(async move {
        tokio::time::sleep(TTL).await;
        release(owner, &expiry_id);
    });
    let mut response = response;
    response["archiveId"] = json!(id);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Repository, Signature};

    #[tokio::test]
    async fn mobile_git_archive_exports_exact_tree_and_bounds_stream() {
        let repo_dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(repo_dir.path()).unwrap();
        std::fs::write(repo_dir.path().join("tracked.txt"), "committed").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("tracked.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = Signature::now("Test", "test@example.invalid").unwrap();
        let commit = repo
            .commit(Some("HEAD"), &signature, &signature, "archive", &tree, &[])
            .unwrap();
        std::fs::write(repo_dir.path().join("tracked.txt"), "dirty").unwrap();
        std::fs::write(repo_dir.path().join("untracked.txt"), "private").unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("archive");
        let (size, digest) = create_file(
            repo_dir.path(),
            &commit.to_string(),
            "tar",
            &path,
            MAX_ARCHIVE,
        )
        .await
        .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(size, bytes.len() as u64);
        assert_eq!(digest, hex::encode(Sha256::digest(&bytes)));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("tracked.txt") && text.contains("committed"));
        assert!(
            !text.contains("untracked.txt") && !text.contains("dirty") && !text.contains("private")
        );
        assert!(
            create_file(repo_dir.path(), &commit.to_string(), "tar", &path, 1)
                .await
                .is_err()
        );
        let (size, _) = create_file(
            repo_dir.path(),
            &commit.to_string(),
            "zip",
            &path,
            MAX_ARCHIVE,
        )
        .await
        .unwrap();
        assert!(size > 4 && std::fs::read(&path).unwrap().starts_with(b"PK"));
        assert!(
            create_file(repo_dir.path(), "HEAD", "zip", &path, MAX_ARCHIVE)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn mobile_git_archive_chunk_and_owner_lifetime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive");
        std::fs::write(&path, b"abcdef").unwrap();
        let archive = Archive {
            owner: 987654321,
            workspace_id: "workspace".into(),
            project_id: "project".into(),
            instance_id: "instance".into(),
            workspace_path: "path".into(),
            target: "a".repeat(40),
            format: "zip".into(),
            dir,
            bytes: 6,
            digest: hex::encode(Sha256::digest(b"abcdef")),
            created: Instant::now(),
        };
        let id = register(archive).unwrap();
        let entry = registry().lock().unwrap().get(&id).unwrap().clone();
        let chunk = read_chunk(&entry, &id, 2, 3).await.unwrap();
        assert_eq!(chunk["dataBase64"], STANDARD.encode(b"cde"));
        assert_eq!(chunk["nextOffset"], 5);
        assert!(read_chunk(&entry, &id, 6, 1).await.is_err());
        assert!(read_chunk(&entry, &id, 0, MAX_CHUNK + 1).await.is_err());
        release(987654322, &id);
        assert!(registry().lock().unwrap().contains_key(&id));
        drop(entry);
        disconnect(987654321);
        assert!(!registry().lock().unwrap().contains_key(&id));
        assert!(!path.exists());
    }
}
