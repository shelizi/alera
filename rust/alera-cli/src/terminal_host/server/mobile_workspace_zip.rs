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
    MAX_ZIP_CREATE_ROOTS, MAX_ZIP_SOURCE_BYTES, WorkspaceFileErrorKind, WorkspaceFileRoot,
    WorkspaceZipCreateRoot, WorkspaceZipReview, create_workspace_zip, extract_workspace_zip,
    inspect_workspace_zip, review_workspace_zip, review_workspace_zip_create,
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
    if matches!(operation, WorkspaceZipCreateReview | WorkspaceZipCreate) {
        return handle_create(owner, store, operation, payload).await;
    }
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

async fn handle_create(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    if !cfg!(any(windows, target_os = "linux")) || payload.get("cwd").is_some() {
        return Err(HostError::state(
            "ZIP creation requires a supported registered workspace",
        ));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let source_directory = payload
        .get("sourceDirectory")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Missing sourceDirectory"))?
        .to_owned();
    let directory = payload
        .get("destinationDirectory")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Missing destinationDirectory"))?
        .to_owned();
    let name = require_string_key(payload, "newName")?;
    let show_hidden = payload
        .get("showHidden")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Missing showHidden"))?;
    let raw = payload
        .get("roots")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty() && items.len() <= MAX_ZIP_CREATE_ROOTS)
        .ok_or_else(|| HostError::format("Invalid ZIP selection count"))?;
    let selected: Vec<WorkspaceZipCreateRoot> = raw
        .iter()
        .map(|item| {
            serde_json::from_value(item.clone())
                .map_err(|_| HostError::format("Invalid ZIP selection"))
        })
        .collect::<HostResult<_>>()?;
    if !safe_path(&source_directory, true)
        || !safe_path(&directory, true)
        || !safe_path(&name, false)
        || name.contains('/')
        || selected.iter().any(|item| {
            !safe_path(&item.name, false) || item.name.contains('/') || item.name.len() > 255
        })
    {
        return Err(HostError::format("Invalid ZIP selection or destination"));
    }
    let expected = if operation == MobileWorkspaceFileOperation::WorkspaceZipCreate {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format(
                "ZIP creation requires explicit confirmation",
            ));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else {
        None
    };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed ZIP creation",move||{
        let _guard=ZIP_GATE.try_lock().map_err(|_|HostError::state("Another ZIP operation is in progress"))?;
        let root=open_validated_mobile_workspace_root(&workspace.path,roots.clone())?;
        let target=if directory.is_empty(){name.clone()}else{format!("{directory}/{name}")};
        for item in &selected{
            let path=if source_directory.is_empty(){item.name.clone()}else{format!("{source_directory}/{}",item.name)};
            mobile_workspace_directory_relocate::check_registered_boundaries(&root,&roots,&path,&target)?;
        }
        let reviewed=review_workspace_zip_create(&root,&source_directory,&selected,show_hidden,&directory,&name)
            .map_err(review_error)?;
        let binding=json!([owner,workspace.id,workspace.instance_id,root.canonical_path().to_string_lossy(),
            "zip-create-v1",reviewed]);
        let current=hex::encode(Sha256::digest(binding.to_string().as_bytes()));
        let count=reviewed.entries.len();
        let bytes=reviewed.expanded_bytes;
        if let Some(expected)=expected{
            if expected!=current{return Err(HostError::state("ZIP selection or destination changed; review again"));}
            let receipt=create_workspace_zip(&root,&source_directory,&selected,show_hidden,&directory,&name,&reviewed)
                .map_err(workspace_file_error)?;
            mobile_workspace_content_index::note_change(root.canonical_path(),None);
            Ok(json!({"workspaceId":workspace.id,"sourceDirectory":source_directory,"roots":selected,
                "showHidden":show_hidden,"destination":receipt.destination,"entryCount":count,
                "expandedBytes":bytes,"token":current,"sizeBytes":receipt.size_bytes,"sha256":receipt.sha256,"created":true}))
        }else{
            Ok(json!({"workspaceId":workspace.id,"sourceDirectory":source_directory,"roots":selected,
                "showHidden":show_hidden,"destination":reviewed.destination,"entries":reviewed.entries,
                "entryCount":count,"expandedBytes":bytes,"token":current}))
        }
    }).await
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use alera_core::runtime::{LOCAL_HOST_ID, Project, ProjectKind, Workspace, WorkspaceKind};

    static TEST_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn inspected_zip_requires_same_owner_and_confirmed_destination() {
        let _guard = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        std::fs::create_dir_all(root.join("target")).unwrap();
        // Ordinary empty ZIP32. Core tests separately verify binary/deflate data.
        let mut archive = [0u8; 22];
        archive[..4].copy_from_slice(b"PK\x05\x06");
        std::fs::write(root.join("empty.zip"), archive).unwrap();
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

    #[tokio::test]
    async fn reviewed_zip_creation_requires_same_owner_and_selection() {
        let _guard = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        std::fs::create_dir_all(root.join("assets/empty")).unwrap();
        std::fs::write(root.join("assets/file.bin"), [0, 255, 128]).unwrap();
        std::fs::write(root.join("note.txt"), b"hello").unwrap();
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

        let owner = 90124;
        let mut payload = json!({"workspaceId":"ws","sourceDirectory":"","showHidden":false,
            "roots":[{"name":"assets","isDirectory":true,"sizeBytes":0},{"name":"note.txt","isDirectory":false,"sizeBytes":5}],
            "destinationDirectory":"","newName":"selected.zip"});
        let review = handle(owner, &store, WorkspaceZipCreateReview, &payload)
            .await
            .unwrap();
        assert_eq!(review["entryCount"], 4);
        assert_eq!(review["expandedBytes"], 8);
        assert!(!root.join("selected.zip").exists());
        payload["expectedToken"] = review["token"].clone();
        assert!(
            handle(owner, &store, WorkspaceZipCreate, &payload)
                .await
                .is_err()
        );
        payload["confirmed"] = json!(true);
        assert!(
            handle(owner + 1, &store, WorkspaceZipCreate, &payload)
                .await
                .is_err()
        );
        let mut wrong = payload.clone();
        wrong["showHidden"] = json!(true);
        assert!(
            handle(owner, &store, WorkspaceZipCreate, &wrong)
                .await
                .is_err()
        );
        std::fs::write(root.join("note.txt"), b"other").unwrap();
        assert!(
            handle(owner, &store, WorkspaceZipCreate, &payload)
                .await
                .is_err()
        );
        assert!(!root.join("selected.zip").exists());
        let reviewed = handle(owner, &store, WorkspaceZipCreateReview, &payload)
            .await
            .unwrap();
        payload["expectedToken"] = reviewed["token"].clone();
        let result = handle(owner, &store, WorkspaceZipCreate, &payload)
            .await
            .unwrap();
        assert_eq!(result["created"], true);
        assert_eq!(result["destination"], "selected.zip");
        let inspection = handle(
            owner,
            &store,
            WorkspaceZipInspect,
            &json!({
                "workspaceId":"ws","relativePath":"selected.zip","sizeBytes":result["sizeBytes"]
            }),
        )
        .await
        .unwrap();
        assert_eq!(inspection["inventory"]["expandedBytes"], 8);
        assert_eq!(inspection["inventory"]["sha256"], result["sha256"]);
        assert_eq!(
            std::fs::read(root.join("assets/file.bin")).unwrap(),
            [0, 255, 128]
        );
        assert!(root.join("assets/empty").is_dir());
        assert!(
            handle(owner, &store, WorkspaceZipCreate, &payload)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3);
    }
}
