use super::*;
use crate::runtime::Project;
use std::time::{Duration, Instant};

fn catalog_fixture(scopes: usize, branches: usize, padding: usize) -> FavoriteCatalog {
    let mut catalog = FavoriteCatalog::default();
    for i in 0..scopes {
        let key = json!([format!("project-{i:03}"), null]).to_string();
        let names = (0..branches)
            .map(|n| format!("branch-{n:03}-{}", "x".repeat(padding)))
            .collect();
        catalog.scopes.insert(key, names);
    }
    catalog
}

#[test]
fn git_favorites_read_cache_is_exact_bounded_and_immutable() {
    let cache = FavoriteReadCache::default();
    let raw = serde_json::to_string(&catalog_fixture(2, 8, 16)).unwrap();
    let first = cache.resolve(Some(raw.clone())).unwrap();
    let repeated = cache.clone().resolve(Some(raw.clone())).unwrap();
    assert!(Arc::ptr_eq(&first, &repeated));
    assert!(!Arc::ptr_eq(&first, &FavoriteReadCache::default().resolve(Some(raw.clone())).unwrap()));

    let changed_raw = raw.replace("branch-000-", "branch-999-");
    assert_eq!(raw.len(), changed_raw.len());
    let changed = cache.resolve(Some(changed_raw.clone())).unwrap();
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_ne!(first.scopes, changed.scopes);
    assert!(Arc::ptr_eq(&changed, &cache.resolve(Some(changed_raw.clone())).unwrap()));

    for invalid in [
        "not json".to_owned(),
        changed_raw.replace("\"version\":1", "\"version\":2"),
        changed_raw.replace("branch-999-", "-invalid-"),
        changed_raw.replace("branch-001-", "branch-999-"),
    ] {
        assert!(cache.resolve(Some(invalid.clone())).is_err());
        assert!(cache.resolve(Some(invalid)).is_err());
    }

    // The size limit is a cache admission limit, never a new data limit.
    let large = serde_json::to_string(&catalog_fixture(32, 80, 235)).unwrap();
    assert!(large.len() > MAX_CACHED_CATALOG_BYTES);
    let a = cache.resolve(Some(large.clone())).unwrap();
    let b = cache.resolve(Some(large)).unwrap();
    assert!(!Arc::ptr_eq(&a, &b));
    assert_eq!(a.scopes, b.scopes);
    assert!(Arc::ptr_eq(&changed, &cache.resolve(Some(changed_raw)).unwrap()));
    assert!(cache.resolve(None).unwrap().scopes.is_empty());
}

async fn old_branch_read(store: &RuntimeStore, key: &str) -> Result<Vec<String>> {
    let mut tx = store.pool().begin().await?;
    let catalog = catalog_in(&mut tx).await?;
    let present = catalog.scopes.contains_key(key);
    let branches = catalog.scopes.get(key).cloned().unwrap_or_default();
    tx.commit().await?;
    let snapshot = json!({"scopeKey":key,"branches":branches,"present":present});
    Ok(serde_json::from_value(snapshot["branches"].clone())?)
}

#[tokio::test]
async fn git_favorites_read_cache_observes_current_sqlite_and_cas() {
    let temp = tempfile::tempdir().unwrap();
    let runtime = temp.path().join("runtime");
    let root = temp.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    let root_path = dunce::canonicalize(&root).unwrap().to_string_lossy().into_owned();
    let store = RuntimeStore::open_for_test(&runtime).await.unwrap();
    let writer = RuntimeStore::open(&runtime).await.unwrap();
    let key = json!(["project-000", null]).to_string();
    let now = chrono::Utc::now();
    store.upsert_project(Project {
        id: "project-000".into(), name: "repo".into(),
        repo_path: root_path.clone(), created_at: now, updated_at: now,
        kind: ProjectKind::GitRepository,
    }).await.unwrap();

    for (scopes, branches, padding) in [(1, 8, 16), (64, 40, 24)] {
        let catalog = catalog_fixture(scopes, branches, padding);
        let raw = serde_json::to_string(&catalog).unwrap();
        let mut tx = writer.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
        persist_in(&mut tx, &catalog).await.unwrap();
        tx.commit().await.unwrap();
        let expected = catalog.scopes[&key].clone();
        let first = store.read_git_favorites_catalog().await.unwrap();
        let second = store.clone().read_git_favorites_catalog().await.unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &writer.read_git_favorites_catalog().await.unwrap()));
        assert_eq!(store.git_favorite_branches_for_workspace(&root_path).await.unwrap(), expected);
        assert_eq!(store.git_favorites_for_workspace(&root_path).await.unwrap()["branches"], json!(expected));

        // Compare the same SQLite catalog read and branch extraction, before
        // root resolution, including the old transaction and JSON roundtrip.
        let mut legacy = Duration::ZERO;
        let mut cached = Duration::ZERO;
        let mut legacy_full = Duration::ZERO;
        let mut cached_full = Duration::ZERO;
        const ROUNDS: usize = 20;
        for round in 0..ROUNDS {
            for optimized in [round % 2 == 0, round % 2 != 0] {
                let start = Instant::now();
                if optimized {
                    let result = store.read_git_favorites_catalog().await.unwrap();
                    let list = result.scopes.get(&key).cloned().unwrap_or_default();
                    cached += start.elapsed();
                    assert_eq!(list, expected);
                } else {
                    let list = old_branch_read(&store, &key).await.unwrap();
                    legacy += start.elapsed();
                    assert_eq!(list, expected);
                }
                let start = Instant::now();
                if optimized {
                    let list = store.git_favorite_branches_for_workspace(&root_path).await.unwrap();
                    cached_full += start.elapsed();
                    assert_eq!(list, expected);
                } else {
                    let scope = store.git_favorites_scope_for_workspace(&root_path).await.unwrap();
                    let list = old_branch_read(&store, &scope).await.unwrap();
                    legacy_full += start.elapsed();
                    assert_eq!(list, expected);
                }
            }
        }
        eprintln!(
            "Git favorites catalog ({} scopes, {} branches/scope, {} bytes, {} paired rounds): legacy {:?}, cached {:?}; complete typed workspace read legacy {:?}, cached {:?}",
            scopes, branches, raw.len(), ROUNDS, legacy / ROUNDS as u32, cached / ROUNDS as u32,
            legacy_full / ROUNDS as u32, cached_full / ROUNDS as u32,
        );
    }

    let before = store.read_git_favorites_catalog().await.unwrap();
    let previous = before.scopes[&key].clone();
    let stamp: String = sqlx::query_scalar("SELECT updatedAt FROM runtimeMetadata WHERE key = ?")
        .bind(KEY).fetch_one(writer.pool()).await.unwrap();
    let mut revised = (*before).clone();
    revised.scopes.get_mut(&key).unwrap()[0] = "new-branch".into();
    let revised_raw = serde_json::to_string(&revised).unwrap();
    // Another RuntimeStore updates the actual persisted bytes, leaving its
    // timestamp untouched. Exact byte comparison must observe this change.
    sqlx::query("UPDATE runtimeMetadata SET value = ? WHERE key = ?")
        .bind(&revised_raw).bind(KEY).execute(writer.pool()).await.unwrap();
    let same_stamp: String = sqlx::query_scalar("SELECT updatedAt FROM runtimeMetadata WHERE key = ?")
        .bind(KEY).fetch_one(writer.pool()).await.unwrap();
    assert_eq!(stamp, same_stamp);
    assert_eq!(store.git_favorite_branches_for_workspace(&root_path).await.unwrap(), revised.scopes[&key]);
    assert!(store.git_favorites_compare_and_set(&key, &previous, &[]).await.is_err());
    assert_eq!(before.scopes[&key], previous);

    writer.git_favorites_compare_and_set(&key, &revised.scopes[&key], &[]).await.unwrap();
    let cleared = store.git_favorites_for_workspace(&root_path).await.unwrap();
    assert_eq!(cleared["present"], true);
    assert_eq!(cleared["branches"], json!([]));
    assert!(store.git_favorite_branches_for_workspace(&root_path).await.unwrap().is_empty());

    // Even corruption outside the requested scope fails closed for reads and
    // writes. The previous good cached catalog must not mask invalid bytes.
    let invalid = revised_raw.replace("branch-001-", "-bad-");
    sqlx::query("UPDATE runtimeMetadata SET value = ? WHERE key = ?")
        .bind(&invalid).bind(KEY).execute(writer.pool()).await.unwrap();
    assert!(store.git_favorites_snapshot().await.is_err());
    assert!(store.git_favorite_branches_for_workspace(&root_path).await.is_err());
    assert!(store.git_favorites_compare_and_set(&key, &[], &["wrong".into()]).await.is_err());
    let persisted: String = sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
        .bind(KEY).fetch_one(writer.pool()).await.unwrap();
    assert_eq!(persisted, invalid);

    sqlx::query("DELETE FROM runtimeMetadata WHERE key = ?")
        .bind(KEY).execute(writer.pool()).await.unwrap();
    assert_eq!(store.git_favorites_for_workspace(&root_path).await.unwrap()["present"], false);
    assert!(store.git_favorite_branches_for_workspace(&root_path).await.unwrap().is_empty());
}
