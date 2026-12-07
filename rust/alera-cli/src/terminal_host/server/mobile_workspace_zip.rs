//! Reviewed ZIP inventory and create-only extraction, scoped to a registered
//! workspace and the authenticated mobile connection.
use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    mobile_workspace_content_index, mobile_workspace_directory_relocate,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    MAX_ZIP_SOURCE_BYTES, WorkspaceFileErrorKind, WorkspaceFileRoot, WorkspaceZipReview,
    extract_workspace_zip, inspect_workspace_zip, review_workspace_zip,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

// Keep the gate inside the blocking closure: even if the async caller is
// dropped, its bounded snapshot and staging operation still own the slot.
static ZIP_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn token(
    owner: u64,
    workspace_id: &str,
    instance: &str,
    root: &WorkspaceFileRoot,
    reviewed: &WorkspaceZipReview,
) -> String {
    let snapshot = json!([
        owner,
        workspace_id,
        instance,
        root.canonical_path().to_string_lossy(),
        "zip-extract-v1",
        reviewed.inventory,
        reviewed.destination,
        reviewed.parent_identity
    ]);
    hex::encode(Sha256::digest(snapshot.to_string().as_bytes()))
}

fn safe_path(value: &str, allow_empty: bool) -> bool {
    if value.is_empty() {
        return allow_empty;
    }
    value.len() <= 4096
        && value.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\\' | ':'))
        })
}

fn review_error(error: alera_core::workspace_files::WorkspaceFileError) -> HostError {
    if error.kind == WorkspaceFileErrorKind::Conflict
        && error.context.contains("Destination exists")
    {
        HostError::conflict("mobile_workspace_zip_exists", error.to_string(), json!({}))
    } else {
        workspace_file_error(error)
    }
}

pub(super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(HostError::state(
            "ZIP extraction is not supported on this Host",
        ));
    }
    if payload.get("cwd").is_some() {
        return Err(HostError::format(
            "ZIP operations require a registered workspace",
        ));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    let size = payload
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .filter(|n| *n >= 22 && *n <= MAX_ZIP_SOURCE_BYTES)
        .ok_or_else(|| HostError::format("Invalid ZIP source size"))?;
    if !safe_path(&path, false) {
        return Err(HostError::format("Invalid ZIP source path"));
    }
    let inspecting = operation == WorkspaceZipInspect;
    let applying = operation == WorkspaceZipExtract;
    let (directory, name, sha) = if inspecting {
        (String::new(), String::new(), String::new())
    } else {
        let directory = payload
            .get("destinationDirectory")
            .and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Missing destinationDirectory"))?
            .to_owned();
        let name = require_string_key(payload, "newName")?;
        let sha = require_string_key(payload, "sourceSha256")?;
        if !safe_path(&directory, true)
            || !safe_path(&name, false)
            || name.contains('/')
            || sha.len() != 64
            || !sha
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(HostError::format("Invalid ZIP destination or digest"));
        }
        (directory, name, sha)
    };
    let expected = if applying {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format(
                "ZIP extraction requires explicit confirmation",
            ));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else {
        None
    };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed ZIP extraction",move||{
        let _guard=ZIP_GATE.try_lock().map_err(|_|HostError::state("Another ZIP operation is in progress"))?;
        let root=open_validated_mobile_workspace_root(&workspace.path,roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root,&roots,&path,"")?;
        if inspecting {
            let inventory=inspect_workspace_zip(&root,&path,size).map_err(workspace_file_error)?;
            return Ok(json!({"workspaceId":workspace.id,"inventory":inventory}));
        }
        let destination=if directory.is_empty(){name.clone()}else{format!("{directory}/{name}")};
        mobile_workspace_directory_relocate::check_registered_boundaries(&root,&roots,&path,&destination)?;
        let reviewed=review_workspace_zip(&root,&path,size,&directory,&name,&sha).map_err(review_error)?;
        let current=token(owner,&workspace.id,&workspace.instance_id,&root,&reviewed);
        let count=reviewed.inventory.entries.len();
        let expanded=reviewed.inventory.expanded_bytes;
        if let Some(expected)=expected {
            if expected!=current{return Err(HostError::state("ZIP or destination changed; review again"));}
            let created=extract_workspace_zip(&root,&path,size,&directory,&name,&reviewed).map_err(workspace_file_error)?;
            mobile_workspace_content_index::note_change(root.canonical_path(),None);
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"sizeBytes":size,
                "sourceSha256":sha,"destination":created,"entryCount":count,"expandedBytes":expanded,
                "token":current,"extracted":true}))
        }else{
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"sizeBytes":size,
                "sourceSha256":sha,"destination":reviewed.destination,"entryCount":count,
                "expandedBytes":expanded,"token":current}))
        }
    }).await
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use alera_core::runtime::{LOCAL_HOST_ID, Project, ProjectKind, Workspace, WorkspaceKind};

    #[tokio::test]
    async fn inspected_zip_requires_same_owner_and_confirmed_destination() {
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        std::fs::create_dir_all(root.join("target")).unwrap();
        // Ordinary empty ZIP32. Core tests separately verify binary/deflate data.
        let mut archive = [0u8; 22];
        archive[..4].copy_from_slice(b"PK\x05\x06");
        std::fs::write(root.join("empty.zip"), archive).unwrap();
        let store = RuntimeStore::open(&dir.path().join("runtime"))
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
        let owner = 90123;
        let request = json!({"workspaceId":"ws","relativePath":"empty.zip","sizeBytes":22});
        let inspection = handle(owner, &store, WorkspaceZipInspect, &request)
            .await
            .unwrap();
        assert_eq!(inspection["inventory"]["expandedBytes"], 0);
        let mut review = request.clone();
        review["sourceSha256"] = inspection["inventory"]["sha256"].clone();
        review["destinationDirectory"] = json!("target");
        review["newName"] = json!("out");
        let reviewed = handle(owner, &store, WorkspaceZipReview, &review)
            .await
            .unwrap();
        assert!(!root.join("target/out").exists());
        review["expectedToken"] = reviewed["token"].clone();
        assert!(
            handle(owner, &store, WorkspaceZipExtract, &review)
                .await
                .is_err()
        );
        review["confirmed"] = json!(true);
        assert!(
            handle(owner + 1, &store, WorkspaceZipExtract, &review)
                .await
                .is_err()
        );
        assert!(!root.join("target/out").exists());
        let created = handle(owner, &store, WorkspaceZipExtract, &review)
            .await
            .unwrap();
        assert_eq!(created["destination"], "target/out");
        assert_eq!(created["extracted"], true);
        assert!(root.join("target/out").is_dir());
        assert_eq!(std::fs::read(root.join("empty.zip")).unwrap(), archive);
        assert!(
            handle(owner, &store, WorkspaceZipExtract, &review)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read_dir(root.join("target")).unwrap().count(), 1);
    }
}
