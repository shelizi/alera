//! One Rust owner for Classic/GPUI Git branch favorites.
//! Identity is a validated (Host project ID, optional POSIX relative Git
//! root), never a Native absolute worktree path or a guessed Git remote.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use sqlx::Row;
use super::{ProjectKind, RuntimeStore};

const KEY: &str = "git.favorites.scopes.v1";
const MAX_SCOPES: usize = 512;
const MAX_BRANCHES: usize = 80;
const MAX_SCOPE_PROJECTS: usize = 512;
const MAX_SCOPE_WORKSPACES: usize = 4096;
// One decoded catalog per opened RuntimeStore (shared by its clones).
// Larger valid catalogs remain readable, but are not retained.
const MAX_CACHED_CATALOG_BYTES: usize = 512 * 1024;

#[cfg(test)]
#[path = "git_favorites_read_cache_tests.rs"]
mod read_cache_tests;

struct ScopeProject {
    id: String,
    path: String,
    kind: ProjectKind,
}

struct ScopeWorkspace {
    project_id: String,
    path: String,
}

// Read both registry projections from one SQLite snapshot, then release
// the connection before inspecting paths. Keep all active registrations:
// raw string equality alone cannot detect aliases or junctions.
async fn scope_registry(store: &RuntimeStore) -> Result<(Vec<ScopeProject>, Vec<ScopeWorkspace>)> {
    let mut tx = store.pool().begin().await?;
    let projects = sqlx::query("SELECT id, repoPath, kind FROM projects LIMIT ?")
        .bind((MAX_SCOPE_PROJECTS + 1) as i64)
        .fetch_all(&mut *tx).await?;
    ensure!(projects.len() <= MAX_SCOPE_PROJECTS, "Too many Host projects to resolve safely");
    let workspaces = sqlx::query("SELECT projectId, path FROM workspaces WHERE status = 'active' LIMIT ?")
        .bind((MAX_SCOPE_WORKSPACES + 1) as i64)
        .fetch_all(&mut *tx).await?;
    ensure!(workspaces.len() <= MAX_SCOPE_WORKSPACES, "Too many Host workspaces to resolve safely");
    tx.commit().await?;
    let projects = projects.into_iter().map(|row| -> Result<ScopeProject> {
        Ok(ScopeProject {
            id: row.try_get("id")?,
            path: row.try_get("repoPath")?,
            kind: ProjectKind::from_db(row.try_get::<String, _>("kind")?.as_str()),
        })
    }).collect::<Result<Vec<_>>>()?;
    let workspaces = workspaces.into_iter().map(|row| -> Result<ScopeWorkspace> {
        Ok(ScopeWorkspace { project_id: row.try_get("projectId")?, path: row.try_get("path")? })
    }).collect::<Result<Vec<_>>>()?;
    Ok((projects, workspaces))
}

// Reuse observations only within this resolution. Distinct strings,
// including aliases, are all canonicalized; no result survives a call.
fn matching_scope_project<'a>(
    canonical: &Path,
    projects: &'a [ScopeProject],
    workspaces: &'a [ScopeWorkspace],
    scoped_directory: bool,
) -> Result<&'a ScopeProject> {
    let mut matches_by_path = HashMap::<&str, bool>::new();
    let mut matches = |path: &'a str| {
        *matches_by_path.entry(path).or_insert_with(|| {
            dunce::canonicalize(path).ok().is_some_and(|registered| same_path(&registered, canonical))
        })
    };
    let mut ids = HashSet::<&str>::new();
    for project in projects {
        if (scoped_directory || project.kind == ProjectKind::GitRepository) && matches(&project.path) {
            ids.insert(&project.id);
        }
    }
    for workspace in workspaces {
        if matches(&workspace.path) {
            ids.insert(&workspace.project_id);
        }
    }
    ensure!(ids.len() == 1, "Workspace path is unregistered or ambiguous in Runtime Host");
    let id = ids.into_iter().next().unwrap();
    projects.iter().find(|project| project.id == id)
        .context("Workspace refers to a missing Host project")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FavoriteCatalog {
    version: u32,
    scopes: BTreeMap<String, Vec<String>>,
}

impl Default for FavoriteCatalog {
    fn default() -> Self {
        Self {
            version: 1,
            scopes: BTreeMap::new(),
        }
    }
}

impl FavoriteCatalog {
    fn decode(raw: Option<&str>) -> Result<Self> {
        let Some(raw) = raw else {
            return Ok(Self::default());
        };
        let result: Self = serde_json::from_str(raw)
            .context("Stored Git favorites metadata is malformed; refusing overwrite")?;
        ensure!(
            result.version == 1 && result.scopes.len() <= MAX_SCOPES,
            "Unsupported Git favorites schema or number of scopes"
        );
        for (key, branches) in &result.scopes {
            parse_scope(key)?;
            validate_branches(branches)?;
        }
        Ok(result)
    }

    fn snapshot(&self, changed: bool) -> Value {
        json!({"scopes":self.scopes, "changed":changed})
    }
}

#[derive(Clone, Default)]
pub(super) struct FavoriteReadCache(Arc<Mutex<Option<(String, Arc<FavoriteCatalog>)>>>);

impl FavoriteReadCache {
    // The caller MUST fetch the current SQLite row first. Never use time,
    // timestamps or scope keys to assume the persisted contents are fresh.
    // Decode and destruction of an evicted catalog happen outside the lock.
    fn resolve(&self, raw: Option<String>) -> Result<Arc<FavoriteCatalog>> {
        let Some(raw) = raw else {
            return Ok(Arc::new(FavoriteCatalog::default()));
        };
        if raw.len() > MAX_CACHED_CATALOG_BYTES {
            return Ok(Arc::new(FavoriteCatalog::decode(Some(&raw))?));
        }
        if let Some(hit) = self.0.lock().ok().and_then(|entry| {
            entry.as_ref().filter(|(previous, _)| previous == &raw)
                .map(|(_, catalog)| Arc::clone(catalog))
        }) {
            return Ok(hit);
        }
        // Only successfully validated, immutable values may be cached.
        let decoded = Arc::new(FavoriteCatalog::decode(Some(&raw))?);
        let evicted = self.0.lock().ok().and_then(|mut entry| {
            entry.replace((raw, Arc::clone(&decoded)))
        });
        drop(evicted);
        Ok(decoded)
    }
}

fn parse_scope(key: &str) -> Result<(String, Option<String>)> {
    ensure!(key.len() <= 1200, "Git favorites scope is too long");
    let (project_id, relative): (String, Option<String>) =
        serde_json::from_str(key).context("Invalid Git favorites project identity")?;
    ensure!(
        !project_id.is_empty()
            && project_id.len() <= 256
            && !project_id.chars().any(char::is_control),
        "Invalid project ID"
    );
    if let Some(root) = relative.as_deref() {
        ensure!(
            !root.is_empty()
                && root.len() <= 1024
                && !root.starts_with('/')
                && !root.contains('\\')
                && !root.contains(':')
                && !root.contains('\0')
                && root.split('/').all(|part| {
                    !part.is_empty()
                        && part != "."
                        && part != ".."
                        && !part.chars().any(char::is_control)
                }),
            "Invalid nested Git root"
        );
    }
    // Reject equivalent but non-canonical JSON identities.
    ensure!(
        serde_json::to_string(&(project_id.as_str(), &relative))? == key,
        "Noncanonical Git favorites scope"
    );
    Ok((project_id, relative))
}

fn validate_branches(branches: &[String]) -> Result<()> {
    ensure!(
        branches.len() <= MAX_BRANCHES,
        "Too many favorite Git branches"
    );
    let mut unique = HashSet::new();
    for branch in branches {
        ensure!(
            !branch.is_empty()
                && branch.len() <= 256
                && !branch.starts_with('-')
                && !branch.chars().any(char::is_control)
                && unique.insert(branch.as_str()),
            "Invalid or duplicate Git favorite branch"
        );
    }
    Ok(())
}

async fn catalog_in(tx: &mut sqlx::SqliteConnection) -> Result<FavoriteCatalog> {
    let raw: Option<String> = sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
        .bind(KEY)
        .fetch_optional(&mut *tx)
        .await?;
    FavoriteCatalog::decode(raw.as_deref())
}

async fn persist_in(tx: &mut sqlx::SqliteConnection, catalog: &FavoriteCatalog) -> Result<()> {
    let raw = serde_json::to_string(catalog)?;
    sqlx::query("INSERT INTO runtimeMetadata (key,value,updatedAt) VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
        .bind(KEY).bind(raw).execute(&mut *tx).await?;
    Ok(())
}

#[cfg(windows)]
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}
#[cfg(not(windows))]
fn same_path(a: &Path, b: &Path) -> bool {
    a == b
}

impl RuntimeStore {
    /// A single fresh SQLite observation. Reuse only an exact, previously
    /// validated copy of these bytes, and release the connection before
    /// decoding. Mutations use catalog_in inside their own transaction.
    async fn read_git_favorites_catalog(&self) -> Result<Arc<FavoriteCatalog>> {
        let raw: Option<String> = sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
            .bind(KEY)
            .fetch_optional(self.pool())
            .await?;
        self.git_favorites_read_cache.resolve(raw)
    }

    /// Snapshot of reviewed, non-secret Git favorites, keyed exactly as
    /// Classic's branchFavoritesScopeKey(projectId, relativeGitRoot).
    pub async fn git_favorites_snapshot(&self) -> Result<Value> {
        Ok(self.read_git_favorites_catalog().await?.snapshot(false))
    }

    /// Classic migration is insert-only. Missing/retired project IDs are
    /// skipped, not recreated. Entries explicitly cleared in Rust remain
    /// present as [] tombstones and will never be reseeded from old Drift.
    pub async fn git_favorites_seed_classic(&self, legacy: &Value) -> Result<Value> {
        let provided = legacy
            .as_object()
            .context("Classic favorites must be a scope map")?;
        ensure!(
            provided.len() <= MAX_SCOPES,
            "Too many legacy Git favorites scopes"
        );
        let existing_projects: std::collections::HashMap<String, ProjectKind> = self
            .list_projects()
            .await?
            .into_iter()
            .map(|p| (p.id, p.kind))
            .collect();
        let mut accepted = Vec::new();
        let mut skipped = Vec::new();
        for (key, values) in provided {
            let (project_id, relative_root) = match parse_scope(key) {
                Ok(id) => id,
                Err(_) => {
                    skipped.push(key.clone());
                    continue;
                }
            };
            let branches: Vec<String> = match serde_json::from_value(values.clone()) {
                Ok(v) => v,
                Err(_) => {
                    skipped.push(key.clone());
                    continue;
                }
            };
            if !existing_projects
                .get(&project_id)
                .is_some_and(|kind| *kind == ProjectKind::GitRepository || relative_root.is_some())
                || validate_branches(&branches).is_err()
            {
                skipped.push(key.clone());
                continue;
            }
            accepted.push((key.clone(), branches));
        }
        let mut tx = self.begin_write().await?;
        let mut catalog = catalog_in(&mut tx).await?;
        let mut changed = false;
        for (key, branches) in accepted {
            if catalog.scopes.len() >= MAX_SCOPES && !catalog.scopes.contains_key(&key) {
                bail!("Shared Git favorites catalog is full");
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = catalog.scopes.entry(key) {
                entry.insert(branches);
                changed = true;
            }
        }
        if changed {
            persist_in(&mut tx, &catalog).await?;
        }
        tx.commit().await?;
        let mut result = catalog.snapshot(changed);
        result["skipped"] = json!(skipped);
        Ok(result)
    }

    /// CAS at the exact repository scope. An empty list is persisted to
    /// prevent a subsequent old frontend import from reviving cleared pins.
    pub async fn git_favorites_compare_and_set(
        &self,
        scope_key: &str,
        expected: &[String],
        next: &[String],
    ) -> Result<Value> {
        let (project_id, relative_root) = parse_scope(scope_key)?;
        validate_branches(expected)?;
        validate_branches(next)?;
        let project = self.find_project(&project_id).await?;
        ensure!(
            project
                .is_some_and(|p| p.kind == ProjectKind::GitRepository || relative_root.is_some()),
            "Git favorites project is missing or lacks a nested Git root"
        );
        let mut tx = self.begin_write().await?;
        // Project might be removed concurrently; constrain the mutation in
        // the same transaction, not only through the initial lookup.
        let exists: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM projects WHERE id = ? AND (kind = 'gitRepository' OR ? = 1) LIMIT 1",
        )
        .bind(&project_id)
        .bind(i32::from(relative_root.is_some()))
        .fetch_optional(&mut *tx)
        .await?;
        ensure!(exists.is_some(), "Git favorites project was removed");
        let mut catalog = catalog_in(&mut tx).await?;
        let current = catalog
            .scopes
            .get(scope_key)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if current != expected {
            bail!("git_favorites_revision_conflict");
        }
        let changed = current != next || !catalog.scopes.contains_key(scope_key);
        if changed {
            ensure!(
                catalog.scopes.contains_key(scope_key) || catalog.scopes.len() < MAX_SCOPES,
                "Too many shared Git favorites scopes"
            );
            catalog.scopes.insert(scope_key.to_owned(), next.to_vec());
            persist_in(&mut tx, &catalog).await?;
        }
        tx.commit().await?;
        Ok(json!({"scopeKey":scope_key,"branches":next,"changed":changed}))
    }

    /// Only exact, canonical, Host-registered Project/Workspace roots are
    /// accepted from Native. Prevents a Native path from aliasing the wrong
    /// Project, another worktree, or nested Git repository.
    pub async fn git_favorites_scope_for_workspace(&self, root: &str) -> Result<String> {
        self.git_favorites_scope_for_directory(root,None).await
    }

    /// Resolve a directory inside an exact registered workspace, using its
    /// actual Git workdir (not the directory filter) as Classic's scope.
    /// No repository discovery above the registered root; reject aliases
    /// and traversal instead of creating a second identity for one repo.
    pub async fn git_favorites_scope_for_directory(&self,root:&str,directory:Option<&str>)->Result<String>{
        ensure!(
            !root.is_empty() && root.len() <= 4096,
            "Invalid Native workspace path"
        );
        let root = root.to_owned();
        let directory = directory.map(str::to_owned);
        let (projects, workspaces) = scope_registry(self).await?;
        tokio::task::spawn_blocking(move || -> Result<String> {
        let canonical =
            dunce::canonicalize(root).context("Native workspace directory unavailable")?;
        ensure!(canonical.is_dir(), "Native workspace must be a directory");
        let directory = directory.as_deref();
        let project = matching_scope_project(&canonical, &projects, &workspaces, directory.is_some())?;
        let id = &project.id;
        let relative=if let Some(directory)=directory{
            // Reuse the canonical Classic scope syntax validation for the
            // input path before touching the filesystem.
            parse_scope(&serde_json::to_string(&(id.as_str(),Some(directory)))?)?;
            let requested=directory.split('/').fold(canonical.clone(),|path,part|path.join(part));
            let target=dunce::canonicalize(&requested).context("Scoped Git directory unavailable")?;
            ensure!(target.is_dir() && target.starts_with(&canonical) && same_path(&requested,&target),"Scoped Git directory is an alias or escapes the Workspace");
            let repo=git2::Repository::discover(&target).context("No scoped Git repository")?;
            let workdir=dunce::canonicalize(repo.workdir().context("Scoped Git repository is bare")?)?;
            ensure!(target.starts_with(&workdir) && workdir.starts_with(&canonical),"Git repository is outside the Workspace");
            let relative=workdir.strip_prefix(&canonical)?;
            if relative.as_os_str().is_empty(){None}else{
                Some(relative.to_str().context("Non-Unicode Git root")?.replace('\\',"/"))
            }
        }else{None};
        ensure!(relative.is_some() || project.kind==ProjectKind::GitRepository,"Workspace refers to a non-Git Host project");
        let key=serde_json::to_string(&(id,relative))?;
        parse_scope(&key)?;
        Ok(key)
        }).await.context("Git favorites scope resolution failed")?
    }

    pub async fn git_favorites_for_workspace(&self, root: &str) -> Result<Value> {
        self.git_favorites_for_directory(root,None).await
    }

    /// Typed read for History/Graph: keep the same registered-root resolution
    /// and validation, but do not round-trip the branch list through JSON.
    pub async fn git_favorite_branches_for_workspace(&self, root: &str) -> Result<Vec<String>> {
        let key = self.git_favorites_scope_for_workspace(root).await?;
        let catalog = self.read_git_favorites_catalog().await?;
        Ok(catalog.scopes.get(&key).cloned().unwrap_or_default())
    }

    pub async fn git_favorites_for_directory(&self,root:&str,directory:Option<&str>)->Result<Value>{
        let key=self.git_favorites_scope_for_directory(root,directory).await?;
        let catalog = self.read_git_favorites_catalog().await?;
        let branches = catalog.scopes.get(&key);
        let present = branches.is_some();
        let branches = branches.map(Vec::as_slice).unwrap_or_default();
        Ok(json!({"scopeKey":key,"branches":branches,"present":present}))
    }

    pub async fn git_favorites_cas_for_workspace(
        &self,
        root: &str,
        expected: &[String],
        next: &[String],
    ) -> Result<Value> {
        let key = self.git_favorites_scope_for_workspace(root).await?;
        self.git_favorites_compare_and_set(&key, expected, next)
            .await
    }

    /// Scoped CAS binds the reviewed Classic identity to the currently
    /// resolved directory. An old client cannot silently write the root.
    pub async fn git_favorites_cas_for_directory(&self,root:&str,directory:&str,expected_scope:&str,expected:&[String],next:&[String])->Result<Value>{
        let key=self.git_favorites_scope_for_directory(root,Some(directory)).await?;
        ensure!(key==expected_scope,"git_favorites_revision_conflict");
        self.git_favorites_compare_and_set(&key,expected,next).await
    }

    /// Native's old per-root JSON is imported once per Host repository scope.
    pub async fn git_favorites_seed_native(&self, root: &str, legacy: &[String]) -> Result<Value> {
        let key = self.git_favorites_scope_for_workspace(root).await?;
        validate_branches(legacy)?;
        let mut tx = self.begin_write().await?;
        let mut catalog = catalog_in(&mut tx).await?;
        let changed = !catalog.scopes.contains_key(&key);
        if changed {
            ensure!(
                catalog.scopes.len() < MAX_SCOPES,
                "Too many shared Git favorites scopes"
            );
            catalog.scopes.insert(key.clone(), legacy.to_vec());
            persist_in(&mut tx, &catalog).await?;
        }
        let branches = catalog.scopes.get(&key).cloned().unwrap_or_default();
        tx.commit().await?;
        Ok(json!({"scopeKey":key,"branches":branches,"present":true,"changed":changed}))
    }
}

#[cfg(test)]
#[path = "git_favorites_store_tests.rs"]
mod git_favorites_store_tests;
