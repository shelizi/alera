//! Mobile language navigation is read-only. Local Host approval is required
//! for both a registered workspace and an exact provider command.
use super::{
    known_workspace_paths, open_validated_mobile_workspace_root, spawn_blocking_workspace,
    workspace_for_mobile_file_request, HostError, HostResult, MobileWorkspaceFileOperation,
    ServerActor, ServerCommand,
};
use alera_core::{
    language_navigation::{
        npm::local_absolute,
        providers::{language_for_path, LocalLanguageServer, LANGUAGES},
        server::{LspSession, MAX_DOCUMENT},
        watch::{NavigationFreshness, WorkspaceLanguageWatch},
        workspace::{
            PreparedWorkspaceNavigation, WorkspaceNavigationRequest, WorkspaceNavigationResult,
        },
    },
    runtime::{RuntimeStore, Workspace, WorkspaceStatus},
    workspace_files::{
        open_workspace_file_root, read_workspace_text_snapshot_from_root, WorkspaceFileRoot,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const POLICY_FILE: &str = "mobile-language-navigation.json";
// A registered workspace may be changed remotely. Pin the exact approval
// bytes in the Host startup environment, not in another writable file.
const POLICY_DIGEST_ENV: &str = "ALERA_MOBILE_LANGUAGE_NAVIGATION_POLICY_SHA256";
const MAX_POLICY_BYTES: u64 = 64 * 1024;
const MAX_WORKERS: usize = 4;
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
const IDLE_POLL: Duration = Duration::from_millis(250);
const START_TIMEOUT: Duration = Duration::from_secs(12);
const QUERY_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_WIRE_LOCATIONS: usize = 200;
const MAX_WIRE_PATH_BYTES: usize = 128 * 1024;

#[path = "mobile_workspace_language_persistence.rs"]
mod persistence;
use persistence::{ApprovalStorage, Seal};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StatusRequest {
    workspace_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NavigateRequest {
    workspace_id: String,
    request_token: String,
    query: WorkspaceNavigationRequest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CancelRequest {
    request_token: String,
}

fn decode<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
    // Never include rejected user data (including editor source) in errors.
    serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid language navigation request"))
}

fn token(value: &str) -> HostResult<Uuid> {
    if value.len() != 36 {
        return Err(HostError::format("Invalid navigation request token"));
    }
    Uuid::parse_str(value).map_err(|_| HostError::format("Invalid navigation request token"))
}

fn validate_workspace_id(id: &str) -> HostResult<()> {
    if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
        return Err(HostError::format("Invalid navigation workspace ID"));
    }
    Ok(())
}

fn check_active(workspace: &Workspace) -> HostResult<()> {
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    Ok(())
}

fn disabled() -> HostError {
    HostError::conflict(
        "language_navigation_disabled",
        "Language navigation is not approved for this workspace and language on the Host.",
        json!({}),
    )
}

fn navigation_error(error: io::Error) -> HostError {
    match error.kind() {
        io::ErrorKind::Interrupted => HostError::conflict(
            "language_navigation_canceled",
            "Language navigation canceled",
            json!({}),
        ),
        io::ErrorKind::TimedOut => HostError::timeout("Language navigation timed out"),
        io::ErrorKind::WouldBlock => HostError::conflict(
            "language_navigation_retry",
            "The source changed or language server is indexing; refresh and retry.",
            json!({}),
        ),
        io::ErrorKind::Unsupported => {
            HostError::state("Language server does not support this navigation")
        }
        io::ErrorKind::InvalidInput => {
            HostError::format("Invalid navigation path, text snapshot or caret")
        }
        _ => HostError::state("Language navigation failed on the Host"),
    }
}

fn check_cancel(canceled: &AtomicBool) -> HostResult<()> {
    if canceled.load(Ordering::Acquire) {
        return Err(navigation_error(io::ErrorKind::Interrupted.into()));
    }
    Ok(())
}

// The file is local-only. It is not a portable preference and cannot be
// authored by any of the mobile navigation routes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Policy {
    version: u32,
    workspaces: Vec<Approval>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    workspace_id: String,
    instance_id: String,
    root: String,
    servers: BTreeMap<String, LocalLanguageServer>,
}

impl Policy {
    fn empty() -> Self {
        Self {
            version: 1,
            workspaces: vec![],
        }
    }

    fn parse(text: &str) -> HostResult<Self> {
        if text.len() > MAX_POLICY_BYTES as usize {
            return Err(invalid_policy());
        }
        let policy: Self = serde_json::from_str(text).map_err(|_| invalid_policy())?;
        let mut ids = HashSet::new();
        if policy.version != 1
            || policy.workspaces.len() > 64
            || policy.workspaces.iter().any(|approval| {
                validate_workspace_id(&approval.workspace_id).is_err()
                    || validate_workspace_id(&approval.instance_id).is_err()
                    || !ids.insert(&approval.workspace_id)
                    || approval.root.len() > 4096
                    || !local_absolute(Path::new(&approval.root))
                    || approval.servers.len() > LANGUAGES.len()
                    || approval
                        .servers
                        .iter()
                        .any(|(language, server)| !server.valid_shape(language))
            })
        {
            return Err(invalid_policy());
        }
        Ok(policy)
    }
}

fn invalid_policy() -> HostError {
    HostError::state("Invalid local Host language navigation approval file")
}

/// Process-local authority. Disk policy bytes are never trusted unless
/// pinned by the operator's startup seal.
#[derive(Clone, Debug)]
struct ApprovalSnapshot {
    revision: Uuid,
    valid: Arc<AtomicBool>,
    sealed_digest: Option<String>,
    live: Option<Arc<Policy>>,
    session_only: bool,
    storage_available: bool,
}

impl PartialEq for ApprovalSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
            && self.sealed_digest == other.sealed_digest
            && self.live == other.live
    }
}
impl Eq for ApprovalSnapshot {}

impl ApprovalSnapshot {
    fn startup(digest: Option<String>, revision: Uuid) -> Self {
        Self {
            revision,
            valid: Arc::new(AtomicBool::new(true)),
            sealed_digest: digest,
            live: None,
            session_only: true,
            storage_available: true,
        }
    }

    fn check(&self) -> HostResult<()> {
        if self.valid.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(disabled())
        }
    }

    fn has_authority(&self) -> bool {
        self.sealed_digest.is_some()
            || self
                .live
                .as_ref()
                .is_some_and(|policy| !policy.workspaces.is_empty())
    }
}

pub(in crate::terminal_host) struct LocalLanguageApprovals {
    current: ApprovalSnapshot,
    persistence: Option<Persistence>,
}

#[derive(Clone)]
struct Persistence {
    storage: ApprovalStorage,
    seal: Option<Seal>,
}

impl Default for LocalLanguageApprovals {
    fn default() -> Self {
        Self {
            current: ApprovalSnapshot::startup(
                std::env::var(POLICY_DIGEST_ENV).ok(),
                Uuid::new_v4(),
            ),
            persistence: None,
        }
    }
}

impl LocalLanguageApprovals {
    /// Only the production Runtime owner calls this. Test actors do not
    /// access the operator's credential store.
    pub(in crate::terminal_host) async fn load(runtime_dir: &Path) -> Self {
        let runtime_dir = runtime_dir.to_path_buf();
        let digest = std::env::var(POLICY_DIGEST_ENV).ok();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::task::spawn_blocking(move || {
                ApprovalStorage::native(&runtime_dir)
                    .and_then(|storage| Self::restore(storage, digest))
            }),
        )
        .await;
        match result {
            Ok(Ok(Ok(approvals))) => approvals,
            _ => {
                tracing::warn!("Local language approval storage unavailable; mobile language navigation disabled");
                let mut approvals = Self::default();
                approvals.disable_storage();
                approvals
            }
        }
    }

    fn restore(storage: ApprovalStorage, startup_digest: Option<String>) -> HostResult<Self> {
        let seal = storage.anchor()?;
        let has_slots = storage.has_policy_files()?;
        let mut current = ApprovalSnapshot::startup(
            if seal.is_some() || has_slots {
                None
            } else {
                startup_digest
            },
            Uuid::new_v4(),
        );
        current.session_only = false;
        if let Some(seal) = seal.as_ref() {
            // Never fall back to an earlier policy if the selected slot is
            // missing or corrupt. A new explicit review can recover it.
            let policy = storage.read_policy(seal).unwrap_or_else(|_| {
                tracing::warn!("Stored local language approval did not match its credential seal; no approvals restored");
                Policy::empty()
            });
            current.live = Some(Arc::new(policy));
        }
        Ok(Self {
            current,
            persistence: Some(Persistence { storage, seal }),
        })
    }

    fn disable_storage(&mut self) {
        self.replace(Policy::empty());
        self.current.session_only = false;
        self.current.storage_available = false;
    }

    async fn commit(&mut self, policy: Policy) -> HostResult<()> {
        if !self.current.storage_available {
            return Err(HostError::state("Local language approval credential storage is unavailable; restart the Host after unlocking it"));
        }
        self.current.valid.store(false, Ordering::Release);
        if let Some(persistence) = self.persistence.clone() {
            let candidate = policy.clone();
            let result = tokio::task::spawn_blocking(move || {
                persistence
                    .storage
                    .commit(persistence.seal.as_ref(), &candidate)
            })
            .await;
            match result {
                Ok(Ok(seal)) => {
                    if let Some(persistence) = self.persistence.as_mut() {
                        persistence.seal = Some(seal);
                    }
                }
                _ => {
                    self.disable_storage();
                    return Err(HostError::state("Local language approval could not be durably verified; navigation disabled until Host restart"));
                }
            }
        }
        self.replace(policy);
        Ok(())
    }

    fn replace(&mut self, policy: Policy) {
        self.current.valid.store(false, Ordering::Release);
        self.current = ApprovalSnapshot {
            revision: Uuid::new_v4(),
            valid: Arc::new(AtomicBool::new(true)),
            sealed_digest: None,
            live: Some(Arc::new(policy)),
            session_only: self.current.session_only,
            storage_available: self.current.storage_available,
        };
    }
}

impl Drop for LocalLanguageApprovals {
    fn drop(&mut self) {
        self.current.valid.store(false, Ordering::Release);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LocalApprovalEdit {
    workspace_id: String,
    instance_id: String,
    root: String,
    expected_revision: Uuid,
    language: String,
    server: Option<LocalLanguageServer>,
    #[serde(default)]
    confirmed: bool,
}

fn require_local(actor: &ServerActor, client_id: u64) -> HostResult<()> {
    actor.require_auth(client_id)?;
    if actor
        .clients
        .get(&client_id)
        .is_some_and(|client| client.kind == super::super::ClientKind::Local)
    {
        Ok(())
    } else {
        Err(HostError::unauthorized(
            "Language server approval requires a local Host client",
        ))
    }
}

fn approval_conflict() -> HostError {
    HostError::conflict(
        "language_approval_changed",
        "Language approval or workspace changed. Review again.",
        json!({}),
    )
}

fn local_snapshot(scope: &Scope) -> HostResult<Value> {
    let servers = scope.reviewed_servers()?;
    let enabled: Vec<_> = servers
        .keys()
        .filter(|language| scope.reviewed_provider(language).is_ok())
        .collect();
    let catalog: Vec<_> = LANGUAGES
        .iter()
        .map(|language| {
            json!({
                "language":language.settings_id,
                "providers":language.providers.iter().map(|provider| json!({
                    "id":provider.id, "program":provider.program, "args":provider.default_args,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "workspaceId":scope.workspace_id, "instanceId":scope.instance_id,
        "root":scope.root, "revision":scope.approval.revision,
        "servers":servers, "enabledLanguages":enabled, "catalog":catalog,
        "startupSealed":scope.approval.sealed_digest.is_some(),
        "sessionOnly":scope.approval.session_only,
        "storageAvailable":scope.approval.storage_available,
    }))
}

async fn local_scope(actor: &ServerActor, workspace_id: &str) -> HostResult<Scope> {
    validate_workspace_id(workspace_id)?;
    let workspace = workspace_for_mobile_file_request(
        &actor.runtime_store,
        &json!({"workspaceId":workspace_id}),
    )
    .await?;
    let roots = known_workspace_paths(&actor.runtime_store).await?;
    let runtime_dir = actor.runtime_dir.clone();
    let approval = actor.language_approvals.current.clone();
    spawn_blocking_workspace("Inspect local language approval", move || {
        Scope::open_with_approval(&runtime_dir, &workspace, roots, approval).map(|(scope, _)| scope)
    })
    .await
}

fn check_edit(scope: &Scope, edit: &LocalApprovalEdit) -> HostResult<()> {
    if !scope.approval.storage_available {
        return Err(HostError::state(
            "Local language approval credential storage is unavailable",
        ));
    }
    if scope.workspace_id != edit.workspace_id
        || scope.instance_id != edit.instance_id
        || scope.root != Path::new(&edit.root)
        || scope.approval.revision != edit.expected_revision
    {
        return Err(approval_conflict());
    }
    if !LANGUAGES
        .iter()
        .any(|language| language.settings_id == edit.language)
    {
        return Err(HostError::format("Unknown language server language"));
    }
    Ok(())
}

fn canonicalize_provider(
    scope: &Scope,
    language: &str,
    mut server: LocalLanguageServer,
) -> HostResult<LocalLanguageServer> {
    fn path(value: &str) -> HostResult<String> {
        if value.len() > 1024
            || !local_absolute(Path::new(value))
            || value.chars().any(char::is_control)
        {
            return Err(HostError::format(
                "Choose an absolute local installed language server",
            ));
        }
        dunce::canonicalize(value)
            .ok()
            .and_then(|path| path.into_os_string().into_string().ok())
            .ok_or_else(|| HostError::format("Language server path is unavailable"))
    }
    server.executable = path(&server.executable)?;
    server.node_entrypoint = server.node_entrypoint.as_deref().map(path).transpose()?;
    scope.validate_provider(language, &server)?;
    Ok(server)
}

fn apply_edit(scope: &Scope, edit: &LocalApprovalEdit) -> HostResult<Policy> {
    check_edit(scope, edit)?;
    if !edit.confirmed {
        return Err(HostError::format(
            "Confirm the exact local language server approval",
        ));
    }
    let mut policy = scope.read_policy()?.unwrap_or(Policy {
        version: 1,
        workspaces: vec![],
    });
    let mut servers = scope.reviewed_servers()?;
    if let Some(server) = &edit.server {
        scope.validate_provider(&edit.language, server)?;
        servers.insert(edit.language.clone(), server.clone());
    } else {
        servers.remove(&edit.language);
    }
    policy
        .workspaces
        .retain(|entry| entry.workspace_id != scope.workspace_id);
    if !servers.is_empty() {
        policy.workspaces.push(Approval {
            workspace_id: scope.workspace_id.clone(),
            instance_id: scope.instance_id.clone(),
            root: scope.root.to_str().ok_or_else(invalid_policy)?.to_owned(),
            servers,
        });
    }
    if policy.workspaces.len() > 64
        || serde_json::to_vec(&policy)
            .map_err(|_| invalid_policy())?
            .len()
            > MAX_POLICY_BYTES as usize
    {
        return Err(HostError::state("Local language approval limit reached"));
    }
    Ok(policy)
}

impl ServerActor {
    pub(in crate::terminal_host::server) async fn local_language_snapshot(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        require_local(self, client_id)?;
        let request: StatusRequest = decode(payload)?;
        let scope = local_scope(self, &request.workspace_id).await?;
        spawn_blocking_workspace("Read local language approval", move || {
            local_snapshot(&scope)
        })
        .await
    }

    pub(in crate::terminal_host::server) async fn local_language_review(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        require_local(self, client_id)?;
        let edit: LocalApprovalEdit = decode(payload)?;
        let scope = local_scope(self, &edit.workspace_id).await?;
        spawn_blocking_workspace("Review local language approval", move || {
            check_edit(&scope, &edit)?;
            if edit.confirmed { return Err(HostError::format("Review before confirming a language server")); }
            let server = edit.server.map(|server| canonicalize_provider(&scope, &edit.language, server)).transpose()?;
            Ok(json!({
                "workspaceId":scope.workspace_id, "instanceId":scope.instance_id, "root":scope.root,
                "expectedRevision":scope.approval.revision, "language":edit.language, "server":server,
            }))
        }).await
    }

    pub(in crate::terminal_host::server) async fn local_language_apply(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        require_local(self, client_id)?;
        let edit: LocalApprovalEdit = decode(payload)?;
        let scope = local_scope(self, &edit.workspace_id).await?;
        let (mut scope, policy) =
            spawn_blocking_workspace("Apply local language approval", move || {
                let policy = apply_edit(&scope, &edit)?;
                Ok((scope, policy))
            })
            .await?;
        if self.language_approvals.current.revision != scope.approval.revision {
            return Err(approval_conflict());
        }
        registry().cancel_runtime(&self.runtime_dir);
        self.language_approvals.commit(policy).await?;
        scope.approval = self.language_approvals.current.clone();
        local_snapshot(&scope)
    }
}

fn contains(parent: &Path, child: &Path) -> bool {
    #[cfg(windows)]
    {
        let parent = parent.to_string_lossy().replace('\\', "/").to_lowercase();
        let child = child.to_string_lossy().replace('\\', "/").to_lowercase();
        let parent = parent.trim_end_matches('/');
        child == parent
            || child
                .strip_prefix(parent)
                .is_some_and(|suffix| suffix.starts_with('/'))
    }
    #[cfg(not(windows))]
    {
        child.starts_with(parent)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    workspace_id: String,
    instance_id: String,
    root: PathBuf,
    runtime_root: PathBuf,
    registered: Vec<PathBuf>,
    approval: ApprovalSnapshot,
}

impl Scope {
    fn open_with_approval(
        runtime_dir: &Path,
        workspace: &Workspace,
        roots: Vec<String>,
        approval: ApprovalSnapshot,
    ) -> HostResult<(Self, WorkspaceFileRoot)> {
        check_active(workspace)?;
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        let runtime_root = dunce::canonicalize(runtime_dir).map_err(|_| invalid_policy())?;
        let mut registered = roots
            .into_iter()
            .filter_map(|path| dunce::canonicalize(path).ok())
            .collect::<Vec<_>>();
        registered.sort();
        registered.dedup();
        let scope = Self {
            workspace_id: workspace.id.clone(),
            instance_id: workspace.instance_id.clone(),
            root: root.canonical_path().to_path_buf(),
            runtime_root,
            registered,
            approval,
        };
        if !local_absolute(&scope.root)
            || !local_absolute(&scope.runtime_root)
            || scope
                .registered
                .iter()
                .any(|registered| contains(registered, &scope.runtime_root))
        {
            // A paired phone must not be able to modify the approval file
            // using ordinary workspace file operations.
            return Err(disabled());
        }
        Ok((scope, root))
    }

    fn allows_path(&self, path: &Path) -> bool {
        contains(&self.root, path)
            && !self.registered.iter().any(|nested| {
                nested != &self.root && contains(&self.root, nested) && contains(nested, path)
            })
    }

    fn read_policy(&self) -> HostResult<Option<Policy>> {
        self.approval.check()?;
        if let Some(policy) = &self.approval.live {
            return Ok(Some((**policy).clone()));
        }
        let Some(digest) = self.approval.sealed_digest.as_ref() else {
            return Ok(None);
        };
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid_policy());
        }
        let path = self.runtime_root.join(POLICY_FILE);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(invalid_policy()),
            Ok(meta)
                if !meta.is_file()
                    || meta.file_type().is_symlink()
                    || meta.len() > MAX_POLICY_BYTES =>
            {
                return Err(invalid_policy())
            }
            Ok(_) => {}
        }
        let root = open_workspace_file_root(self.runtime_root.to_str().ok_or_else(invalid_policy)?)
            .map_err(|_| invalid_policy())?;
        let text = read_workspace_text_snapshot_from_root(&root, POLICY_FILE, MAX_POLICY_BYTES)
            .map_err(|_| invalid_policy())?
            .ok_or_else(invalid_policy)?;
        if hex::encode(Sha256::digest(text.as_bytes())) != *digest {
            return Err(disabled());
        }
        Ok(Some(Policy::parse(&text)?))
    }

    fn reviewed_servers(&self) -> HostResult<BTreeMap<String, LocalLanguageServer>> {
        let Some(policy) = self.read_policy()? else {
            return Ok(BTreeMap::new());
        };
        let Some(approval) = policy
            .workspaces
            .into_iter()
            .find(|item| item.workspace_id == self.workspace_id)
        else {
            return Ok(BTreeMap::new());
        };
        if approval.instance_id != self.instance_id || Path::new(&approval.root) != self.root {
            return Ok(BTreeMap::new());
        }
        Ok(approval.servers)
    }

    fn tool_is_safe(&self, value: &str) -> bool {
        let path = Path::new(value);
        local_absolute(path)
            && dunce::canonicalize(path).is_ok_and(|resolved| {
                resolved == path
                    && resolved.is_file()
                    && !self.registered.iter().any(|root| contains(root, &resolved))
                    && !contains(&self.runtime_root, &resolved)
            })
    }

    fn validate_provider(&self, language: &str, server: &LocalLanguageServer) -> HostResult<()> {
        if !self.tool_is_safe(&server.executable)
            || server
                .node_entrypoint
                .as_ref()
                .is_some_and(|entry| !self.tool_is_safe(entry))
            || server.launch(language).is_err()
        {
            return Err(disabled());
        }
        Ok(())
    }

    fn reviewed_provider(&self, language: &str) -> HostResult<LocalLanguageServer> {
        let server = self
            .reviewed_servers()?
            .remove(language)
            .ok_or_else(disabled)?;
        self.validate_provider(language, &server)?;
        Ok(server)
    }

    fn filter_result(&self, result: &mut WorkspaceNavigationResult) {
        let before = result.locations.len();
        result
            .locations
            .retain(|location| self.allows_path(&self.root.join(&location.relative_path)));
        result.rejected += before - result.locations.len();
        let mut bytes = 0usize;
        let count = result
            .locations
            .iter()
            .take(MAX_WIRE_LOCATIONS)
            .take_while(|location| {
                bytes = bytes.saturating_add(location.relative_path.len());
                bytes <= MAX_WIRE_PATH_BYTES
            })
            .count();
        if count < result.locations.len() {
            result.locations.truncate(count);
            result.truncated = true;
        }
    }
}

#[cfg(test)]
async fn status_with_digest(
    store: &RuntimeStore,
    runtime_dir: PathBuf,
    payload: &Value,
    policy_digest: Option<String>,
) -> HostResult<Value> {
    status_with_approval(
        store,
        runtime_dir,
        payload,
        ApprovalSnapshot::startup(policy_digest, Uuid::nil()),
    )
    .await
}

async fn status_with_approval(
    store: &RuntimeStore,
    runtime_dir: PathBuf,
    payload: &Value,
    approval: ApprovalSnapshot,
) -> HostResult<Value> {
    let request: StatusRequest = decode(payload)?;
    validate_workspace_id(&request.workspace_id)?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    check_active(&workspace)?;
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Language navigation status", move || {
        let (scope, _) = Scope::open_with_approval(&runtime_dir, &workspace, roots, approval)?;
        let servers = scope.reviewed_servers()?;
        let languages: Vec<String> = servers
            .into_keys()
            .filter(|language| scope.reviewed_provider(language).is_ok())
            .collect();
        Ok(json!({"workspaceId":workspace.id, "enabledLanguages":languages}))
    })
    .await
}

pub(super) fn start_status(
    actor: &ServerActor,
    client_id: u64,
    request_id: i64,
    request_type: &str,
    payload: &Value,
) -> HostResult<()> {
    actor.require_auth(client_id)?;
    let approval = actor.language_approvals.current.clone();
    let store = actor.runtime_store.clone();
    let runtime_dir = actor.runtime_dir.clone();
    let payload = payload.clone();
    let inbox = actor.inbox.clone();
    actor.deferred_admission.schedule(
        super::super::deferred_admission::DeferredRequestClass::Bulk,
        request_type,
        Some(client_id),
        async move {
            let revision = approval.revision;
            let result = status_with_approval(&store, runtime_dir, &payload, approval)
                .await
                .map(|mut result| {
                    result["_languageApprovalRevision"] = json!(revision);
                    result
                });
            let _ = inbox.send(ServerCommand::MobileWorkspaceFileFinished {
                client_id,
                request_id,
                operation: MobileWorkspaceFileOperation::WorkspaceLanguageStatus,
                changed_workspace: None,
                result,
            });
        },
    )?;
    Ok(())
}

type Owner = (PathBuf, u64);

struct Slot {
    alive: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    sender: SyncSender<Work>,
    active: Option<(Uuid, Arc<AtomicBool>)>,
}

#[derive(Default)]
struct Registry {
    slots: Mutex<HashMap<Owner, Slot>>,
}

fn registry() -> &'static Arc<Registry> {
    static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Arc::new(Registry::default()))
}

struct Lease {
    registry: Arc<Registry>,
    owner: Owner,
    token: Uuid,
    canceled: Arc<AtomicBool>,
    sender: SyncSender<Work>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
        if let Ok(mut slots) = self.registry.slots.lock() {
            if let Some(slot) = slots.get_mut(&self.owner) {
                if slot.active.as_ref().is_some_and(|(token, flag)| {
                    *token == self.token && Arc::ptr_eq(flag, &self.canceled)
                }) {
                    slot.active = None;
                }
            }
        }
    }
}

impl Registry {
    fn cancel_runtime(&self, runtime_dir: &Path) {
        if let Ok(slots) = self.slots.lock() {
            for ((runtime, _), slot) in slots.iter() {
                if runtime == runtime_dir {
                    if let Some((_, canceled)) = &slot.active {
                        canceled.store(true, Ordering::Release);
                    }
                }
            }
        }
    }

    fn reserve(self: &Arc<Self>, owner: Owner, token: Uuid) -> HostResult<Lease> {
        let mut slots = self
            .slots
            .lock()
            .map_err(|_| HostError::state("Language navigation unavailable"))?;
        slots.retain(|_, slot| slot.alive.load(Ordering::Acquire) || slot.active.is_some());
        if let Some(slot) = slots.get(&owner) {
            if slot.active.is_some()
                || slot.stop.load(Ordering::Acquire)
                || !slot.alive.load(Ordering::Acquire)
            {
                return Err(HostError::state(
                    "Language navigation is busy; retry shortly",
                ));
            }
        } else {
            if slots.len() >= MAX_WORKERS {
                return Err(HostError::state(
                    "Host language navigation capacity reached; retry shortly",
                ));
            }
            let (sender, receiver) = mpsc::sync_channel(1);
            let alive = Arc::new(AtomicBool::new(true));
            let stop = Arc::new(AtomicBool::new(false));
            let flags = (alive.clone(), stop.clone());
            thread::Builder::new()
                .name("alera-language-navigation".into())
                .spawn(move || worker(receiver, flags.0, flags.1))
                .map_err(|_| HostError::state("Could not start language navigation worker"))?;
            slots.insert(
                owner.clone(),
                Slot {
                    alive,
                    stop,
                    sender,
                    active: None,
                },
            );
        }
        let slot = slots.get_mut(&owner).expect("reserved worker");
        let canceled = Arc::new(AtomicBool::new(false));
        slot.active = Some((token, canceled.clone()));
        Ok(Lease {
            registry: self.clone(),
            owner,
            token,
            canceled,
            sender: slot.sender.clone(),
        })
    }

    fn cancel(&self, owner: &Owner, token: Uuid) -> bool {
        let Ok(slots) = self.slots.lock() else {
            return false;
        };
        if let Some((_, flag)) = slots
            .get(owner)
            .and_then(|slot| slot.active.as_ref())
            .filter(|(id, _)| *id == token)
        {
            flag.store(true, Ordering::Release);
            return true;
        }
        false
    }

    fn disconnect(&self, owner: &Owner) {
        if let Ok(slots) = self.slots.lock() {
            if let Some(slot) = slots.get(owner) {
                slot.stop.store(true, Ordering::Release);
                if let Some((_, flag)) = &slot.active {
                    flag.store(true, Ordering::Release);
                }
            }
        }
    }
}

pub(super) fn cancel(runtime_dir: &Path, client_id: u64, payload: &Value) -> HostResult<Value> {
    let request: CancelRequest = decode(payload)?;
    let canceled = registry().cancel(
        &(runtime_dir.to_path_buf(), client_id),
        token(&request.request_token)?,
    );
    Ok(json!({"canceled":canceled}))
}

pub(super) fn disconnect(runtime_dir: &Path, client_id: u64) {
    registry().disconnect(&(runtime_dir.to_path_buf(), client_id));
}

struct Work {
    scope: Scope,
    prepared: PreparedWorkspaceNavigation,
    language: String,
    provider: LocalLanguageServer,
    canceled: Arc<AtomicBool>,
    reply:
        tokio::sync::oneshot::Sender<HostResult<(WorkspaceNavigationResult, NavigationFreshness)>>,
}

struct Cached {
    scope: Scope,
    language: String,
    server: LocalLanguageServer,
    session: LspSession,
    watch: WorkspaceLanguageWatch,
}

fn run_work(
    work: &Work,
    cached: &mut Option<Cached>,
) -> HostResult<(WorkspaceNavigationResult, NavigationFreshness)> {
    check_cancel(&work.canceled)?;
    let server = work.scope.reviewed_provider(&work.language)?;
    if server != work.provider {
        return Err(disabled());
    }
    let reusable = cached.as_mut().is_some_and(|entry| {
        entry.scope == work.scope
            && entry.language == work.language
            && entry.server == server
            && entry.watch.is_current()
            && entry.session.service_idle().is_ok()
    });
    if !reusable {
        cached.take();
        let launch = server.launch(&work.language).map_err(navigation_error)?;
        let watch = WorkspaceLanguageWatch::start(work.prepared.root())
            .map_err(|_| HostError::state("Could not monitor the language workspace"))?;
        let session =
            LspSession::start(work.prepared.root(), &launch, START_TIMEOUT, &work.canceled)
                .map_err(navigation_error)?;
        *cached = Some(Cached {
            scope: work.scope.clone(),
            language: work.language.clone(),
            server: server.clone(),
            session,
            watch,
        });
    }
    check_cancel(&work.canceled)?;
    let result = work.prepared.navigate(
        &mut cached.as_mut().expect("initialized session").session,
        QUERY_TIMEOUT,
        &work.canceled,
    );
    if result
        .as_ref()
        .is_err_and(|error| error.kind() != io::ErrorKind::WouldBlock)
    {
        cached.take();
    }
    let mut result = result.map_err(navigation_error)?;
    check_cancel(&work.canceled)?;
    let freshness = cached.as_ref().expect("navigation session").watch.stamp();
    if !freshness.is_current() {
        cached.take();
        return Err(navigation_error(io::ErrorKind::WouldBlock.into()));
    }
    if work.scope.reviewed_provider(&work.language).ok().as_ref() != Some(&server) {
        cached.take();
        return Err(disabled());
    }
    work.scope.filter_result(&mut result);
    Ok((result, freshness))
}

fn worker(receiver: Receiver<Work>, alive: Arc<AtomicBool>, stop: Arc<AtomicBool>) {
    struct Exit(Arc<AtomicBool>);
    impl Drop for Exit {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _exit = Exit(alive);
    let mut cached: Option<Cached> = None;
    let mut idle = Instant::now();
    let mut approval_checked = idle;
    while !stop.load(Ordering::Acquire) {
        match receiver.recv_timeout(IDLE_POLL) {
            Ok(work) => {
                if stop.load(Ordering::Acquire) {
                    work.canceled.store(true, Ordering::Release);
                }
                let result = run_work(&work, &mut cached);
                if work.canceled.load(Ordering::Acquire) || stop.load(Ordering::Acquire) {
                    cached.take();
                }
                let _ = work.reply.send(result);
                idle = Instant::now();
                approval_checked = idle;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if idle.elapsed() >= IDLE_TIMEOUT {
                    break;
                }
                let recheck = approval_checked.elapsed() >= Duration::from_secs(1);
                if recheck {
                    approval_checked = Instant::now();
                }
                if cached.as_mut().is_some_and(|entry| {
                    !entry.watch.is_current()
                        || entry.session.service_idle().is_err()
                        || (recheck
                            && entry.scope.reviewed_provider(&entry.language).ok().as_ref()
                                != Some(&entry.server))
                }) {
                    cached.take();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // LspSession Drop kills and waits for the contained child on this worker,
    // never on the Host actor or a mobile request dispatcher.
}

pub(super) fn start(
    actor: &ServerActor,
    client_id: u64,
    request_id: i64,
    request_type: &str,
    payload: &Value,
) -> HostResult<()> {
    actor.require_auth(client_id)?;
    if payload
        .get("query")
        .and_then(|query| query.get("text"))
        .and_then(Value::as_str)
        .is_some_and(|text| text.len() > MAX_DOCUMENT)
    {
        return Err(HostError::format("Navigation source exceeds 256 KiB"));
    }
    let request: NavigateRequest = decode(payload)?;
    validate_workspace_id(&request.workspace_id)?;
    if request.query.text.len() > MAX_DOCUMENT {
        return Err(HostError::format("Navigation source exceeds 256 KiB"));
    }
    let approval = actor.language_approvals.current.clone();
    if !approval.has_authority() {
        return Err(disabled());
    }
    let lease = registry().reserve(
        (actor.runtime_dir.clone(), client_id),
        token(&request.request_token)?,
    )?;
    let runtime_dir = actor.runtime_dir.clone();
    let store = actor.runtime_store.clone();
    let inbox = actor.inbox.clone();
    actor.deferred_admission.schedule(
        super::super::deferred_admission::DeferredRequestClass::Bulk,
        request_type,
        Some(client_id),
        async move {
            let revision = approval.revision;
            let result = navigate_with_approval(&store, runtime_dir, request, &lease, approval)
                .await
                .map(|mut result| {
                    result["_languageApprovalRevision"] = json!(revision);
                    result
                });
            drop(lease);
            let _ = inbox.send(ServerCommand::MobileWorkspaceFileFinished {
                client_id,
                request_id,
                operation: MobileWorkspaceFileOperation::WorkspaceLanguageNavigate,
                changed_workspace: None,
                result,
            });
        },
    )?;
    Ok(())
}

#[cfg(test)]
async fn navigate(
    store: &RuntimeStore,
    runtime_dir: PathBuf,
    request: NavigateRequest,
    lease: &Lease,
    policy_digest: Option<String>,
) -> HostResult<Value> {
    navigate_with_approval(
        store,
        runtime_dir,
        request,
        lease,
        ApprovalSnapshot::startup(policy_digest, Uuid::nil()),
    )
    .await
}

async fn navigate_with_approval(
    store: &RuntimeStore,
    runtime_dir: PathBuf,
    request: NavigateRequest,
    lease: &Lease,
    approval: ApprovalSnapshot,
) -> HostResult<Value> {
    approval.check()?;
    check_cancel(&lease.canceled)?;
    let payload = json!({"workspaceId":request.workspace_id});
    let workspace = workspace_for_mobile_file_request(store, &payload).await?;
    check_active(&workspace)?;
    let roots = known_workspace_paths(store).await?;
    let initial_workspace = workspace.clone();
    let initial_runtime = runtime_dir.clone();
    let query = request.query;
    let source_relative = query.relative_path.clone();
    let initial_approval = approval.clone();
    let (scope, prepared, language, provider) =
        spawn_blocking_workspace("Prepare language navigation", move || {
            let (scope, root) = Scope::open_with_approval(
                &initial_runtime,
                &initial_workspace,
                roots,
                initial_approval,
            )?;
            let prepared =
                PreparedWorkspaceNavigation::prepare(root, query).map_err(navigation_error)?;
            if !scope.allows_path(prepared.path()) {
                return Err(disabled());
            }
            let language = language_for_path(prepared.path())
                .ok_or_else(disabled)?
                .settings_id
                .to_owned();
            let provider = scope.reviewed_provider(&language)?;
            Ok((scope, prepared, language, provider))
        })
        .await?;
    check_cancel(&lease.canceled)?;
    let (reply, receiver) = tokio::sync::oneshot::channel();
    lease
        .sender
        .try_send(Work {
            scope,
            prepared,
            language: language.clone(),
            provider: provider.clone(),
            canceled: lease.canceled.clone(),
            reply,
        })
        .map_err(|_| HostError::state("Language navigation worker unavailable; retry shortly"))?;
    let (mut result, freshness) = receiver
        .await
        .map_err(|_| HostError::state("Language navigation worker stopped"))??;
    check_cancel(&lease.canceled)?;
    if !freshness.is_current() {
        return Err(navigation_error(io::ErrorKind::WouldBlock.into()));
    }
    // Re-read the registry and local approval before returning any result.
    let latest = workspace_for_mobile_file_request(store, &payload).await?;
    check_active(&latest)?;
    if latest.path != workspace.path || latest.instance_id != workspace.instance_id {
        return Err(HostError::state(
            "Workspace changed during language navigation",
        ));
    }
    let roots = known_workspace_paths(store).await?;
    let final_approval = approval.clone();
    let response = spawn_blocking_workspace("Validate language navigation result", move || {
        let (scope, _) = Scope::open_with_approval(&runtime_dir, &latest, roots, final_approval)?;
        if !scope.allows_path(&scope.root.join(&source_relative)) {
            return Err(disabled());
        }
        if scope.reviewed_provider(&language)? != provider {
            return Err(disabled());
        }
        scope.filter_result(&mut result);
        let mut response = serde_json::to_value(result)
            .map_err(|_| HostError::state("Invalid language navigation response"))?;
        response["workspaceId"] = json!(latest.id);
        response["requestToken"] = json!(request.request_token);
        Ok(response)
    })
    .await?;
    check_cancel(&lease.canceled)?;
    approval.check()?;
    if !freshness.is_current() {
        return Err(navigation_error(io::ErrorKind::WouldBlock.into()));
    }
    Ok(response)
}

pub(super) fn validate_delivery(
    actor: &ServerActor,
    result: HostResult<Value>,
) -> HostResult<Value> {
    let mut value = result?;
    let revision = value
        .as_object_mut()
        .and_then(|map| map.remove("_languageApprovalRevision"));
    if revision != Some(json!(actor.language_approvals.current.revision)) {
        return Err(disabled());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::language_navigation::server::NavigationKind;
    use alera_core::runtime::{Project, ProjectKind, WorkspaceKind, LOCAL_HOST_ID};
    use std::fs;

    async fn fixture() -> (tempfile::TempDir, RuntimeStore, Workspace, PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let runtime = root.join("runtime");
        let source = root.join("workspace");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("中文 #.rs"), "disk").unwrap();
        let store = RuntimeStore::open_for_test(&runtime).await.unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "project".into(),
                name: "Project".into(),
                repo_path: source.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        let workspace = Workspace {
            id: "ws".into(),
            instance_id: "instance".into(),
            host_id: LOCAL_HOST_ID.into(),
            project_id: "project".into(),
            name: "Workspace".into(),
            branch: None,
            path: source.to_string_lossy().into_owned(),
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
        };
        store.upsert_workspace(workspace.clone()).await.unwrap();
        (directory, store, workspace, runtime)
    }

    fn provider(path: &Path) -> LocalLanguageServer {
        LocalLanguageServer {
            provider_id: "rust.rust-analyzer".into(),
            executable: path.to_string_lossy().into_owned(),
            node_entrypoint: None,
        }
    }

    fn write_policy(runtime: &Path, workspace: &Workspace, server: &LocalLanguageServer) -> String {
        let text = json!({"version":1, "workspaces":[{
            "workspaceId":workspace.id, "instanceId":workspace.instance_id, "root":workspace.path,
            "servers":{"rust":server}
        }]})
        .to_string();
        fs::write(runtime.join(POLICY_FILE), text.as_bytes()).unwrap();
        hex::encode(Sha256::digest(text.as_bytes()))
    }

    fn request(
        lease: &Lease,
        kind: NavigationKind,
        draft: &str,
        caret_utf16: usize,
    ) -> NavigateRequest {
        NavigateRequest {
            workspace_id: "ws".into(),
            request_token: lease.token.to_string(),
            query: WorkspaceNavigationRequest {
                relative_path: "中文 #.rs".into(),
                expected_sha256: hex::encode(Sha256::digest(b"disk")),
                text: draft.into(),
                caret_utf16,
                kind,
            },
        }
    }

    fn stop_worker(registry: &Registry, owner: &Owner) {
        let alive = registry
            .slots
            .lock()
            .unwrap()
            .get(owner)
            .unwrap()
            .alive
            .clone();
        registry.disconnect(owner);
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!alive.load(Ordering::Acquire), "worker did not exit");
    }

    #[tokio::test]
    async fn host_language_navigation_local_approval_is_explicit_revocable_and_revision_bound() {
        use crate::terminal_host::client::ClientHandle;
        use crate::terminal_host::server::actor_test_harness::{
            local_client, mobile_client, test_actor,
        };
        let (directory, store, workspace, runtime) = fixture().await;
        let (local, _local_rx) = ClientHandle::test_channels();
        let (phone, _phone_rx) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &directory,
            HashMap::from([(1, local_client(local)), (2, mobile_client(phone, "phone"))]),
            HashMap::new(),
        )
        .await;
        actor.runtime_store = store.clone();
        actor.runtime_dir = runtime.clone();
        actor.language_approvals = LocalLanguageApprovals {
            current: ApprovalSnapshot::startup(None, Uuid::new_v4()),
            persistence: None,
        };
        let tool = dunce::canonicalize(directory.path())
            .unwrap()
            .join(if cfg!(windows) {
                "reviewed.exe"
            } else {
                "reviewed"
            });
        fs::write(&tool, b"review only").unwrap();
        let payload = json!({"workspaceId":"ws"});
        let before = actor.local_language_snapshot(1, &payload).await.unwrap();
        assert_eq!(before["enabledLanguages"], json!([]));
        assert!(actor.local_language_snapshot(2, &payload).await.is_err());
        assert!(actor.local_language_snapshot(123, &payload).await.is_err());
        let mut edit = json!({
            "workspaceId":"ws", "instanceId":workspace.instance_id, "root":workspace.path,
            "expectedRevision":before["revision"], "language":"rust", "server":provider(&tool),
        });
        assert!(actor.local_language_apply(1, &edit).await.is_err());
        assert!(actor.local_language_review(2, &edit).await.is_err());
        let mut wrong_instance = edit.clone();
        wrong_instance["instanceId"] = json!("stale");
        assert!(actor
            .local_language_review(1, &wrong_instance)
            .await
            .is_err());
        let inside = Path::new(&workspace.path).join(if cfg!(windows) {
            "inside.exe"
        } else {
            "inside"
        });
        fs::write(&inside, b"workspace tool").unwrap();
        let mut unsafe_edit = edit.clone();
        unsafe_edit["server"] = json!(provider(&inside));
        assert!(actor.local_language_review(1, &unsafe_edit).await.is_err());
        let reviewed = actor.local_language_review(1, &edit).await.unwrap();
        assert_eq!(reviewed["server"], json!(provider(&tool)));
        edit = reviewed;
        edit["confirmed"] = json!(true);
        assert!(actor.local_language_apply(2, &edit).await.is_err());
        let previous = actor.language_approvals.current.clone();
        let approved = actor.local_language_apply(1, &edit).await.unwrap();
        assert_eq!(approved["enabledLanguages"], json!(["rust"]));
        assert_ne!(approved["revision"], before["revision"]);
        assert!(previous.check().is_err());
        assert!(actor.local_language_apply(1, &edit).await.is_err());
        let current = actor.language_approvals.current.clone();
        assert_eq!(
            status_with_approval(&store, runtime.clone(), &payload, current.clone())
                .await
                .unwrap(),
            json!({"workspaceId":"ws","enabledLanguages":["rust"]})
        );
        assert!(
            !runtime.join(POLICY_FILE).exists(),
            "local approval must not trust a writable policy file"
        );
        let queued = json!({"workspaceId":"ws","enabledLanguages":["rust"],"_languageApprovalRevision":current.revision});
        assert_eq!(
            validate_delivery(&actor, Ok(queued.clone())).unwrap()["enabledLanguages"],
            json!(["rust"])
        );
        let mut revoke = edit;
        revoke["expectedRevision"] = approved["revision"].clone();
        revoke["server"] = Value::Null;
        let revoked = actor.local_language_apply(1, &revoke).await.unwrap();
        assert_eq!(revoked["enabledLanguages"], json!([]));
        assert!(current.check().is_err());
        assert!(validate_delivery(&actor, Ok(queued)).is_err());
        assert!(
            status_with_approval(&store, runtime.clone(), &payload, current)
                .await
                .is_err()
        );
        assert_eq!(
            status_with_approval(
                &store,
                runtime,
                &payload,
                actor.language_approvals.current.clone()
            )
            .await
            .unwrap()["enabledLanguages"],
            json!([])
        );
        for route in [
            "languageNavigation.local.snapshot",
            "languageNavigation.local.review",
            "languageNavigation.local.apply",
        ] {
            assert!(
                !crate::terminal_host::server::mobile_gateway_surface::mobile_request_allowed(
                    route
                )
            );
        }
    }

    #[tokio::test]
    async fn host_language_navigation_persistent_approval_restart_revoke_and_tamper() {
        let (directory, store, workspace, runtime) = fixture().await;
        let tool = dunce::canonicalize(directory.path())
            .unwrap()
            .join(if cfg!(windows) {
                "reviewed.exe"
            } else {
                "reviewed"
            });
        fs::write(&tool, b"test provider").unwrap();
        let digest = write_policy(&runtime, &workspace, &provider(&tool));
        let (storage, backend) = persistence::testing::storage(&runtime);
        let policy = Policy {
            version: 1,
            workspaces: vec![Approval {
                workspace_id: workspace.id.clone(),
                instance_id: workspace.instance_id.clone(),
                root: workspace.path.clone(),
                servers: BTreeMap::from([("rust".into(), provider(&tool))]),
            }],
        };
        let payload = json!({"workspaceId":"ws"});
        let mut first =
            LocalLanguageApprovals::restore(storage.clone(), Some(digest.clone())).unwrap();
        assert!(first.current.sealed_digest.is_some());
        let old = first.current.clone();
        first.commit(policy.clone()).await.unwrap();
        assert!(old.check().is_err());
        assert!(!first.current.session_only);
        let first_seal = storage.anchor().unwrap().unwrap();
        drop(first);
        let mut restarted =
            LocalLanguageApprovals::restore(storage.clone(), Some(digest.clone())).unwrap();
        assert!(restarted.current.sealed_digest.is_none());
        assert_eq!(
            status_with_approval(&store, runtime.clone(), &payload, restarted.current.clone())
                .await
                .unwrap()["enabledLanguages"],
            json!(["rust"])
        );
        restarted.commit(Policy::empty()).await.unwrap();
        let revoked_seal = storage.anchor().unwrap().unwrap();
        assert_ne!(first_seal, revoked_seal);
        drop(restarted);
        let revoked =
            LocalLanguageApprovals::restore(storage.clone(), Some(digest.clone())).unwrap();
        assert!(
            !revoked.current.has_authority(),
            "empty revocation supersedes startup seal"
        );
        drop(revoked);
        // Replace the active slot with the former approved policy. The
        // untrusted file cannot reactivate either the old slot or startup seal.
        let bytes = serde_json::to_vec(&policy).unwrap();
        for name in [
            "mobile-language-navigation.local-a.json",
            "mobile-language-navigation.local-b.json",
        ] {
            fs::write(runtime.join(name), &bytes).unwrap();
        }
        let mut tampered =
            LocalLanguageApprovals::restore(storage.clone(), Some(digest.clone())).unwrap();
        assert!(!tampered.current.has_authority());
        // Explicit local review can replace a corrupt stored policy.
        tampered.commit(policy.clone()).await.unwrap();
        let before = tampered.current.clone();
        backend.fail(true);
        assert!(tampered.commit(Policy::empty()).await.is_err());
        assert!(before.check().is_err());
        assert!(!tampered.current.has_authority());
        assert!(!tampered.current.storage_available);
        assert!(LocalLanguageApprovals::restore(storage.clone(), Some(digest.clone())).is_err());
        backend.fail(false);
        // A failed write is not a successful persistent revoke. Recover by
        // reloading and explicitly revoking again.
        let mut recovered =
            LocalLanguageApprovals::restore(storage.clone(), Some(digest.clone())).unwrap();
        assert!(recovered.current.has_authority());
        recovered.commit(Policy::empty()).await.unwrap();
        assert!(!LocalLanguageApprovals::restore(storage, Some(digest))
            .unwrap()
            .current
            .has_authority());
    }

    #[tokio::test]
    async fn host_language_navigation_requires_sealed_local_approval_and_never_returns_commands() {
        let (directory, store, workspace, runtime) = fixture().await;
        let tool = dunce::canonicalize(directory.path())
            .unwrap()
            .join(if cfg!(windows) {
                "approved.exe"
            } else {
                "approved"
            });
        fs::write(&tool, b"not executed by status").unwrap();
        let digest = write_policy(&runtime, &workspace, &provider(&tool));
        let payload = json!({"workspaceId":"ws"});
        let off = status_with_digest(&store, runtime.clone(), &payload, None)
            .await
            .unwrap();
        assert_eq!(off, json!({"workspaceId":"ws","enabledLanguages":[]}));
        let on = status_with_digest(&store, runtime.clone(), &payload, Some(digest.clone()))
            .await
            .unwrap();
        assert_eq!(on, json!({"workspaceId":"ws","enabledLanguages":["rust"]}));
        assert!(status_with_digest(
            &store,
            runtime.clone(),
            &json!({"workspaceId":"missing"}),
            Some(digest.clone())
        )
        .await
        .is_err());
        assert!(status_with_digest(
            &store,
            runtime.clone(),
            &json!({"workspaceId":"ws","cwd":workspace.path}),
            Some(digest.clone())
        )
        .await
        .is_err());
        let mut relocated = workspace.clone();
        relocated.path = directory.path().to_string_lossy().into_owned();
        let invalid_root_digest = write_policy(&runtime, &relocated, &provider(&tool));
        let relocated =
            status_with_digest(&store, runtime.clone(), &payload, Some(invalid_root_digest))
                .await
                .unwrap();
        assert_eq!(relocated["enabledLanguages"], json!([]));
        // Replacing an approved file, even with otherwise valid JSON, never
        // acquires a fresh approval from a mobile request.
        assert!(
            status_with_digest(&store, runtime.clone(), &payload, Some(digest))
                .await
                .is_err()
        );
        let inside = Path::new(&workspace.path).join(if cfg!(windows) {
            "workspace.exe"
        } else {
            "workspace-tool"
        });
        fs::write(&inside, b"workspace local").unwrap();
        let unsafe_digest = write_policy(&runtime, &workspace, &provider(&inside));
        let disabled = status_with_digest(&store, runtime, &payload, Some(unsafe_digest))
            .await
            .unwrap();
        assert_eq!(disabled["enabledLanguages"], json!([]));
    }

    #[test]
    fn host_language_navigation_admission_is_bounded_and_cancel_is_client_owned() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Arc::new(Registry::default());
        let owner = (directory.path().to_path_buf(), 1);
        let lease = registry.reserve(owner.clone(), Uuid::new_v4()).unwrap();
        assert!(registry.reserve(owner.clone(), Uuid::new_v4()).is_err());
        let mut other = Vec::new();
        for client_id in 2..=MAX_WORKERS as u64 {
            let key = (directory.path().to_path_buf(), client_id);
            other.push(registry.reserve(key, Uuid::new_v4()).unwrap());
        }
        assert!(registry
            .reserve(
                (directory.path().to_path_buf(), MAX_WORKERS as u64 + 1),
                Uuid::new_v4()
            )
            .is_err());
        assert!(!registry.cancel(&other[0].owner, lease.token));
        assert!(!registry.cancel(&owner, Uuid::new_v4()));
        assert!(!lease.canceled.load(Ordering::Acquire));
        assert!(registry.cancel(&owner, lease.token));
        assert!(lease.canceled.load(Ordering::Acquire));
        let old = lease.token;
        drop(lease);
        let next = registry.reserve(owner.clone(), Uuid::new_v4()).unwrap();
        assert!(!registry.cancel(&owner, old));
        assert!(!next.canceled.load(Ordering::Acquire));
        stop_worker(&registry, &owner);
        assert!(next.canceled.load(Ordering::Acquire));
        drop(next);
        for lease in other {
            stop_worker(&registry, &lease.owner);
        }
    }

    #[tokio::test]
    async fn host_language_navigation_real_process_reuses_session_and_preserves_draft() {
        let (directory, store, workspace, runtime) = fixture().await;
        let executable = dunce::canonicalize(directory.path())
            .unwrap()
            .join(if cfg!(windows) {
                "fixture-lsp.exe"
            } else {
                "fixture-lsp"
            });
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../alera-core/tests/fixtures/native_lsp_server.rs");
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = alera_core::child_process::windowless_command(rustc)
            .arg("--edition=2021")
            .arg(source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "fixture compile: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let digest = write_policy(&runtime, &workspace, &provider(&executable));
        let registry = Arc::new(Registry::default());
        let owner = (runtime.clone(), 1);

        let lease = registry.reserve(owner.clone(), Uuid::new_v4()).unwrap();
        let mut stale = request(&lease, NavigationKind::Definition, "🦀foo\r\n", 2);
        stale.query.expected_sha256 = "0".repeat(64);
        assert_eq!(
            navigate(&store, runtime.clone(), stale, &lease, Some(digest.clone()))
                .await
                .unwrap_err()
                .error_code(),
            Some("language_navigation_retry")
        );
        drop(lease);
        // The fixture requires these three operations in this exact session.
        // Restarting the server before References/Implementation would fail.
        for (kind, draft, caret, count) in [
            (NavigationKind::Definition, "🦀foo\r\n", 2, 1),
            (NavigationKind::References, "🦀foo\r\n", 2, 0),
            (NavigationKind::Implementation, "中文🦀foo\r\n", 4, 1),
        ] {
            let lease = registry.reserve(owner.clone(), Uuid::new_v4()).unwrap();
            let response = navigate(
                &store,
                runtime.clone(),
                request(&lease, kind, draft, caret),
                &lease,
                Some(digest.clone()),
            )
            .await
            .unwrap();
            assert_eq!(response["workspaceId"], "ws");
            assert_eq!(response["requestToken"], lease.token.to_string());
            assert_eq!(
                response["sourceSha256"],
                hex::encode(Sha256::digest(draft.as_bytes()))
            );
            assert_eq!(response["locations"].as_array().unwrap().len(), count);
            if count == 1 {
                assert_eq!(response["locations"][0]["relativePath"], "中文 #.rs");
                assert_eq!(response["locations"][0]["line"], 0);
                assert_eq!(response["locations"][0]["character"], caret);
                assert_eq!(response["locations"][0]["sha256"], response["sourceSha256"]);
            }
        }
        assert_eq!(
            fs::read_to_string(Path::new(&workspace.path).join("中文 #.rs")).unwrap(),
            "disk"
        );
        stop_worker(&registry, &owner);
    }

    #[tokio::test]
    async fn host_language_navigation_rejects_unauthenticated_admission_and_launch_fields() {
        let directory = tempfile::tempdir().unwrap();
        let actor = super::super::super::actor_test_harness::test_actor(
            &directory,
            HashMap::new(),
            HashMap::new(),
        )
        .await;
        let payload = json!({"workspaceId":"ws", "requestToken":Uuid::new_v4().to_string(),
            "query":{"relativePath":"main.rs","expectedSha256":"0".repeat(64),"text":"foo",
            "caretUtf16":1,"kind":"definition"}});
        assert!(decode::<NavigateRequest>(&payload).is_ok());
        let mut with_command = payload.clone();
        with_command["query"]["executable"] = json!("unreviewed");
        assert!(decode::<NavigateRequest>(&with_command).is_err());
        assert!(matches!(
            start(
                &actor,
                123,
                1,
                "mobile.workspaceLanguage.navigate",
                &payload
            ),
            Err(HostError::Unauthorized(_))
        ));
    }
}
