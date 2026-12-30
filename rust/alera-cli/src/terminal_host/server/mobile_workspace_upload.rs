//! Connection-owned, bounded binary imports. Only an explicitly reviewed
//! destination can be reserved. Incoming bytes live in an anonymous temporary
//! file; no workspace name is visible until the complete verified publication.
use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    mobile_workspace_content_index, mobile_workspace_directory_relocate,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request,
};
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus};
use alera_core::workspace_files::{
    MAX_WORKSPACE_UPLOAD_BYTES, WorkspaceFileErrorKind, WorkspaceFileRoot, WorkspaceUploadReview,
    publish_workspace_upload, review_workspace_upload,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};
use uuid::Uuid;

const CHUNK: usize = 256 * 1024;
const MAX_ACTIVE: usize = 8;
const MAX_RESERVED: u64 = 256 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(30 * 60);
static UPLOADS: OnceLock<Mutex<HashMap<String, Arc<Upload>>>> = OnceLock::new();
static RESERVED_BYTES: AtomicU64 = AtomicU64::new(0);
static RESERVED_SLOTS: AtomicUsize = AtomicUsize::new(0);

// Retired uploads may have in-flight operations. Charge their reservation
// until the last reference and anonymous source file have been dropped.
struct Reservation(u64);
impl Drop for Reservation {
    fn drop(&mut self) {
        RESERVED_BYTES.fetch_sub(self.0, Ordering::AcqRel);
        RESERVED_SLOTS.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Incoming {
    file: File,
    offset: u64,
    digest: Sha256,
    failed: bool,
}

struct Upload {
    owner: u64,
    workspace_id: String,
    project_id: String,
    instance_id: String,
    workspace_path: String,
    review: WorkspaceUploadReview,
    token: String,
    created: Instant,
    retired: AtomicBool,
    incoming: Mutex<Incoming>,
    retirement: tokio::sync::Notify,
    _reservation: Option<Reservation>,
}

impl Upload {
    fn retire(&self) {
        self.retired.store(true, Ordering::Release);
        self.retirement.notify_one();
    }
    fn current(&self) -> bool {
        !self.retired.load(Ordering::Acquire) && self.created.elapsed() < TTL
    }

    fn matches(&self, owner: u64, workspace: &Workspace) -> bool {
        self.current()
            && self.owner == owner
            && self.workspace_id == workspace.id
            && self.project_id == workspace.project_id
            && self.instance_id == workspace.instance_id
            && self.workspace_path == workspace.path
    }
}

fn unavailable() -> HostError {
    HostError::state("Workspace upload is unavailable; review and start a new upload")
}

fn registry() -> &'static Mutex<HashMap<String, Arc<Upload>>> {
    UPLOADS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn retire_expired(entries: &mut HashMap<String, Arc<Upload>>) {
    entries.retain(|_, item| {
        if item.current() {
            true
        } else {
            item.retire();
            false
        }
    });
}

pub(super) fn release(owner: u64, id: &str) {
    if let Ok(mut entries) = registry().lock() {
        if entries.get(id).is_some_and(|item| item.owner == owner) {
            if let Some(item) = entries.remove(id) {
                item.retire();
            }
        }
    }
}

pub(super) fn disconnect(owner: u64) {
    if let Ok(mut entries) = registry().lock() {
        entries.retain(|_, item| {
            if item.owner == owner || !item.current() {
                item.retire();
                false
            } else {
                true
            }
        });
    }
}

fn register(
    owner: u64,
    workspace: &Workspace,
    review: WorkspaceUploadReview,
    token: String,
) -> HostResult<String> {
    let file = tempfile::tempfile()
        .map_err(|_| HostError::state("Could not reserve private upload storage"))?;
    let mut entries = registry().lock().map_err(|_| unavailable())?;
    retire_expired(&mut entries);
    if RESERVED_SLOTS.load(Ordering::Acquire) >= MAX_ACTIVE
        || RESERVED_BYTES
            .load(Ordering::Acquire)
            .saturating_add(review.size_bytes)
            > MAX_RESERVED
        || entries.values().filter(|item| item.owner == owner).count() >= 2
    {
        return Err(HostError::state(
            "Upload storage is busy; finish or cancel earlier imports",
        ));
    }
    let id = Uuid::new_v4().simple().to_string();
    RESERVED_BYTES.fetch_add(review.size_bytes, Ordering::AcqRel);
    RESERVED_SLOTS.fetch_add(1, Ordering::AcqRel);
    let reservation = Reservation(review.size_bytes);
    entries.insert(
        id.clone(),
        Arc::new(Upload {
            owner,
            workspace_id: workspace.id.clone(),
            project_id: workspace.project_id.clone(),
            instance_id: workspace.instance_id.clone(),
            workspace_path: workspace.path.clone(),
            review,
            token,
            created: Instant::now(),
            retired: AtomicBool::new(false),
            incoming: Mutex::new(Incoming {
                file,
                offset: 0,
                digest: Sha256::new(),
                failed: false,
            }),
            retirement: tokio::sync::Notify::new(),
            _reservation: Some(reservation),
        }),
    );
    Ok(id)
}

fn lookup(owner: u64, workspace: &Workspace, id: &str) -> HostResult<Arc<Upload>> {
    let mut entries = registry().lock().map_err(|_| unavailable())?;
    retire_expired(&mut entries);
    entries
        .get(id)
        .filter(|item| item.matches(owner, workspace))
        .cloned()
        .ok_or_else(unavailable)
}

fn token(
    owner: u64,
    workspace: &Workspace,
    root: &WorkspaceFileRoot,
    review: &WorkspaceUploadReview,
) -> String {
    let snapshot = json!([
        owner,
        workspace.id,
        workspace.project_id,
        workspace.instance_id,
        root.canonical_path().to_string_lossy(),
        review.relative_path,
        review.size_bytes,
        review.parent_identity
    ]);
    hex::encode(Sha256::digest(snapshot.to_string().as_bytes()))
}

fn number(payload: &Value, key: &str) -> HostResult<u64> {
    payload
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| HostError::format(format!("Invalid {key}")))
}

fn review_error(error: alera_core::workspace_files::WorkspaceFileError) -> HostError {
    if error.kind == WorkspaceFileErrorKind::Conflict {
        HostError::conflict(
            "mobile_workspace_upload_exists",
            error.to_string(),
            json!({}),
        )
    } else {
        workspace_file_error(error)
    }
}

fn append(upload: &Upload, offset: u64, bytes: &[u8]) -> HostResult<u64> {
    let mut incoming = upload
        .incoming
        .try_lock()
        .map_err(|_| HostError::state("Upload is busy"))?;
    if !upload.current() || incoming.failed {
        return Err(unavailable());
    }
    if bytes.is_empty()
        || bytes.len() > CHUNK
        || offset != incoming.offset
        || offset.saturating_add(bytes.len() as u64) > upload.review.size_bytes
    {
        return Err(HostError::format("Invalid upload offset or length"));
    }
    if incoming.file.write_all(bytes).is_err() {
        incoming.failed = true;
        return Err(HostError::state("Could not write incoming file"));
    }
    incoming.digest.update(bytes);
    incoming.offset += bytes.len() as u64;
    if !upload.current() {
        return Err(unavailable());
    }
    Ok(incoming.offset)
}

fn finish(upload: &Upload, root: &WorkspaceFileRoot, sha: &str) -> HostResult<()> {
    let mut incoming = upload
        .incoming
        .try_lock()
        .map_err(|_| HostError::state("Upload is busy"))?;
    if !upload.current() || incoming.failed {
        return Err(unavailable());
    }
    if incoming.offset != upload.review.size_bytes
        || hex::encode(incoming.digest.clone().finalize()) != sha
    {
        return Err(HostError::state(
            "Upload length or SHA-256 differs; nothing was published",
        ));
    }
    // Claim completion before any IO; no later chunk or duplicate complete
    // can re-use this reservation, including on an uncertain response.
    incoming.failed = true;
    incoming
        .file
        .sync_all()
        .map_err(|_| HostError::state("Could not sync incoming file"))?;
    publish_workspace_upload(root, &upload.review, &mut incoming.file, sha, || {
        upload.current()
    })
    .map_err(workspace_file_error)
}

pub(super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    if operation == WorkspaceUploadCancel {
        let id = require_string_key(payload, "uploadId")?;
        release(owner, &id);
        return Ok(json!({"uploadId": id}));
    }
    if payload.get("cwd").is_some() {
        return Err(HostError::format(
            "Upload must use the registered workspace root",
        ));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    if matches!(operation, WorkspaceUploadReview | WorkspaceUploadStart) {
        let directory = payload
            .get("relativeDirectory")
            .and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Invalid relativeDirectory"))?
            .to_owned();
        let name = require_string_key(payload, "name")?;
        let size = number(payload, "sizeBytes")?;
        let expected = if operation == WorkspaceUploadStart {
            if payload.get("confirmed") != Some(&Value::Bool(true)) {
                return Err(HostError::format("Upload requires explicit confirmation"));
            }
            Some(require_string_key(payload, "expectedToken")?)
        } else {
            None
        };
        let roots = known_workspace_paths(store).await?;
        let response = spawn_blocking_workspace("Workspace upload review", move || {
            let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
            let review = review_workspace_upload(&root, &directory, &name, size).map_err(review_error)?;
            mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &review.relative_path, "")?;
            let current_token = token(owner, &workspace, &root, &review);
            let mut response = json!({"workspaceId": workspace.id, "relativePath": review.relative_path,
                "sizeBytes": size, "token": current_token, "chunkBytes": CHUNK,
                "maxFileBytes": MAX_WORKSPACE_UPLOAD_BYTES});
            if let Some(expected) = expected {
                if expected != current_token {
                    return Err(HostError::state("Upload destination changed; review again"));
                }
                response["uploadId"] = json!(register(owner, &workspace, review, current_token)?);
            }
            Ok(response)
        }).await?;
        if let Some(id) = response["uploadId"].as_str() {
            let id = id.to_owned();
            let entry = registry()
                .lock()
                .ok()
                .and_then(|entries| entries.get(&id).cloned());
            if let Some(entry) = entry {
                tokio::spawn(async move {
                    tokio::select! {
                        _ = tokio::time::sleep(TTL.saturating_sub(entry.created.elapsed())) => release(owner, &id),
                        _ = entry.retirement.notified() => {},
                    }
                });
            }
        }
        return Ok(response);
    }
    let id = require_string_key(payload, "uploadId")?;
    let upload = lookup(owner, &workspace, &id)?;
    if operation == WorkspaceUploadChunk {
        let offset = number(payload, "offset")?;
        let encoded = require_string_key(payload, "dataBase64")?;
        if encoded.len() > CHUNK.div_ceil(3) * 4 {
            return Err(HostError::format("Upload chunk exceeds limit"));
        }
        return spawn_blocking_workspace("Workspace upload chunk", move || {
            let bytes = STANDARD
                .decode(encoded)
                .map_err(|_| HostError::format("Invalid upload base64"))?;
            let next_offset = append(&upload, offset, &bytes)?;
            Ok(json!({"uploadId": id, "nextOffset": next_offset}))
        })
        .await;
    }
    if operation != WorkspaceUploadComplete {
        return Err(HostError::format("Invalid upload operation"));
    }
    let sha = require_string_key(payload, "sha256")?;
    if sha.len() != 64
        || !sha
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(HostError::format("Invalid SHA-256"));
    }
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Workspace upload publication", move || {
        let result = (|| {
            let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &root,
                &roots,
                &upload.review.relative_path,
                "",
            )?;
            if token(owner, &workspace, &root, &upload.review) != upload.token {
                return Err(HostError::state("Upload workspace changed"));
            }
            finish(&upload, &root, &sha)?;
            mobile_workspace_content_index::note_change(root.canonical_path(), None);
            Ok(json!({"uploadId": id, "workspaceId": workspace.id,
                "relativePath": upload.review.relative_path, "sizeBytes": upload.review.size_bytes,
                "sha256": sha, "created": true}))
        })();
        // Release even on error: a failed/uncertain completion is never retried.
        release(owner, &id);
        result
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;

    #[tokio::test]
    async fn reviewed_rpc_uploads_binary_and_empty_files_and_never_clobbers() {
        use MobileWorkspaceFileOperation::*;
        use alera_core::runtime::{LOCAL_HOST_ID, Project, ProjectKind, WorkspaceKind};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: root.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: None,
                path: root.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let owner = 987654002;
        let bytes = [0u8, 255, 128, 13, 10];
        let request = json!({"workspaceId":"ws","relativeDirectory":"assets","name":"data.bin","sizeBytes":bytes.len()});
        let reviewed = handle(owner, &store, WorkspaceUploadReview, &request)
            .await
            .unwrap();
        assert_eq!(reviewed["relativePath"], "assets/data.bin");
        assert_eq!(std::fs::read_dir(root.join("assets")).unwrap().count(), 0);
        let mut start = request.clone();
        start["expectedToken"] = reviewed["token"].clone();
        assert!(
            handle(owner, &store, WorkspaceUploadStart, &start)
                .await
                .is_err()
        );
        start["confirmed"] = json!(true);
        assert!(
            handle(owner + 1, &store, WorkspaceUploadStart, &start)
                .await
                .is_err()
        );
        let started = handle(owner, &store, WorkspaceUploadStart, &start)
            .await
            .unwrap();
        let id = started["uploadId"].as_str().unwrap();
        let chunk = json!({"workspaceId":"ws","uploadId":id,"offset":0,"dataBase64":STANDARD.encode(bytes)});
        assert!(
            handle(owner + 1, &store, WorkspaceUploadChunk, &chunk)
                .await
                .is_err()
        );
        let _ = handle(
            owner + 1,
            &store,
            WorkspaceUploadCancel,
            &json!({"uploadId":id}),
        )
        .await
        .unwrap();
        assert_eq!(
            handle(owner, &store, WorkspaceUploadChunk, &chunk)
                .await
                .unwrap()["nextOffset"],
            bytes.len()
        );
        assert!(
            handle(owner, &store, WorkspaceUploadChunk, &chunk)
                .await
                .is_err()
        );
        assert!(!root.join("assets/data.bin").exists());
        let sha = hex::encode(Sha256::digest(bytes));
        let complete = json!({"workspaceId":"ws","uploadId":id,"sha256":sha});
        assert!(
            handle(owner + 1, &store, WorkspaceUploadComplete, &complete)
                .await
                .is_err()
        );
        let result = handle(owner, &store, WorkspaceUploadComplete, &complete)
            .await
            .unwrap();
        assert_eq!(result["sha256"], sha);
        assert_eq!(std::fs::read(root.join("assets/data.bin")).unwrap(), bytes);
        assert!(
            handle(owner, &store, WorkspaceUploadComplete, &complete)
                .await
                .is_err()
        );
        assert!(
            handle(owner, &store, WorkspaceUploadReview, &request)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read_dir(root.join("assets")).unwrap().count(), 1);

        let empty =
            json!({"workspaceId":"ws","relativeDirectory":"","name":"empty.txt","sizeBytes":0});
        let mut start = empty.clone();
        start["expectedToken"] = handle(owner, &store, WorkspaceUploadReview, &empty)
            .await
            .unwrap()["token"]
            .clone();
        start["confirmed"] = json!(true);
        let reserved = handle(owner, &store, WorkspaceUploadStart, &start)
            .await
            .unwrap();
        let id = reserved["uploadId"].as_str().unwrap();
        let complete =
            json!({"workspaceId":"ws","uploadId":id,"sha256":hex::encode(Sha256::digest([]))});
        handle(owner, &store, WorkspaceUploadComplete, &complete)
            .await
            .unwrap();
        assert_eq!(std::fs::metadata(root.join("empty.txt")).unwrap().len(), 0);

        let later = json!({"workspaceId":"ws","relativeDirectory":"assets","name":"later.bin","sizeBytes":0});
        let mut start = later.clone();
        start["expectedToken"] = handle(owner, &store, WorkspaceUploadReview, &later)
            .await
            .unwrap()["token"]
            .clone();
        start["confirmed"] = json!(true);
        let reserved = handle(owner, &store, WorkspaceUploadStart, &start)
            .await
            .unwrap();
        let id = reserved["uploadId"].as_str().unwrap();
        let held = registry().lock().unwrap().get(id).unwrap().clone();
        disconnect(owner);
        assert!(!held.current());
        let complete =
            json!({"workspaceId":"ws","uploadId":id,"sha256":hex::encode(Sha256::digest([]))});
        assert!(
            handle(owner, &store, WorkspaceUploadComplete, &complete)
                .await
                .is_err()
        );
        assert!(!root.join("assets/later.bin").exists());
    }

    #[test]
    fn chunk_offsets_digest_and_retirement_are_checked() {
        let upload = Upload {
            owner: 1,
            workspace_id: "w".into(),
            project_id: "p".into(),
            instance_id: "i".into(),
            workspace_path: "unused".into(),
            review: WorkspaceUploadReview {
                relative_path: "x.bin".into(),
                size_bytes: 3,
                parent_identity: 0,
            },
            token: String::new(),
            created: Instant::now(),
            retired: AtomicBool::new(false),
            incoming: Mutex::new(Incoming {
                file: tempfile::tempfile().unwrap(),
                offset: 0,
                digest: Sha256::new(),
                failed: false,
            }),
            retirement: tokio::sync::Notify::new(),
            _reservation: None,
        };
        assert!(append(&upload, 1, &[0]).is_err());
        assert!(append(&upload, 0, &[]).is_err());
        assert!(append(&upload, 0, &[1, 2, 3, 4]).is_err());
        assert_eq!(append(&upload, 0, &[0, 255]).unwrap(), 2);
        assert!(append(&upload, 0, &[1]).is_err());
        assert_eq!(append(&upload, 2, &[128]).unwrap(), 3);
        let dir = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        assert!(finish(&upload, &root, &"0".repeat(64)).is_err());
        upload.retired.store(true, Ordering::Release);
        assert!(append(&upload, 3, &[1]).is_err());
        assert!(finish(&upload, &root, &hex::encode(Sha256::digest([0, 255, 128]))).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
