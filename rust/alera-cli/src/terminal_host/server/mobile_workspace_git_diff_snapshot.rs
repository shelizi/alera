//! Conditional transfer of freshly generated, bounded working-tree patches.
//! No server-side patch cache, stat-only shortcut, or write authorization.
use crate::terminal_host::host_error::{HostError, HostResult};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub(super) struct Request {
    enabled: bool,
    known: Option<String>,
}

impl Request {
    pub(super) fn from_payload(payload: &Value) -> HostResult<Self> {
        let enabled = match payload.get("diffSnapshotV1") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            _ => return Err(HostError::format("Invalid Git diff snapshot option.")),
        };
        let known = match payload.get("knownPatchSnapshot") {
            None => None,
            Some(Value::String(token))
                if enabled
                    && token.len() == 64
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
            {
                Some(token.clone())
            }
            _ => return Err(HostError::format("Invalid Git diff snapshot token.")),
        };
        Ok(Self { enabled, known })
    }

    /// The caller has already resolved the authorized workspace, validated the
    /// exact path and regenerated the requested HEAD/index/worktree patch.
    pub(super) fn response(
        &self,
        identity: Value,
        root: &Path,
        mut result: Value,
    ) -> HostResult<Value> {
        if !self.enabled {
            return Ok(result);
        }
        let patch = result["patch"]
            .as_str()
            .ok_or_else(|| HostError::state("Git patch snapshot unavailable."))?;
        let content_hash = hex::encode(Sha256::digest(patch.as_bytes()));
        let binding = json!([
            "mobile-git-diff-snapshot-v1",
            identity,
            root.to_string_lossy(),
            result["relativePath"],
            result["area"],
            result["fullContext"],
            result["truncated"],
            content_hash
        ]);
        let token = hex::encode(Sha256::digest(
            serde_json::to_vec(&binding)
                .map_err(|_| HostError::state("Git patch snapshot unavailable."))?,
        ));
        for field in ["workspaceId", "projectId", "instanceId"] {
            result[field] = identity[field].clone();
        }
        result["patchSnapshot"] = json!(token);
        result["patchSha256"] = json!(content_hash);
        // "Unchanged" means the bounded printable patch, not that omitted
        // bytes in a truncated patch or the entire repository are unchanged.
        if self.known.as_deref() == Some(token.as_str()) {
            result
                .as_object_mut()
                .expect("patch response")
                .remove("patch");
            result["patchUnchanged"] = json!(true);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{workspace_git_patch_scoped, MobileGitDiffArea};
    use super::*;

    #[test]
    fn git_diff_snapshot_revalidates_live_git_index_and_worktree() {
        let directory = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(directory.path()).unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let path = Path::new("file.txt");
        std::fs::write(root.join(path), "before\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        std::fs::write(root.join(path), "changed working tree\n").unwrap();
        let identity = json!({"workspaceId":"w","projectId":"p","instanceId":"i"});
        let request = Request::from_payload(&json!({"diffSnapshotV1":true})).unwrap();
        let read = |request: &Request, area: MobileGitDiffArea, context: bool| {
            let patch = workspace_git_patch_scoped(&root, "file.txt", context, Some(area)).unwrap();
            request.response(identity.clone(), &root, patch).unwrap()
        };
        let first = read(&request, MobileGitDiffArea::Unstaged, false);
        assert!(first["patch"]
            .as_str()
            .unwrap()
            .contains("+changed working tree"));
        let known = Request::from_payload(
            &json!({"diffSnapshotV1":true,"knownPatchSnapshot":first["patchSnapshot"]}),
        )
        .unwrap();
        assert_eq!(
            read(&known, MobileGitDiffArea::Unstaged, false)["patchUnchanged"],
            true
        );
        assert!(read(&known, MobileGitDiffArea::Staged, false)["patchUnchanged"].is_null());
        assert!(read(&known, MobileGitDiffArea::Unstaged, true)["patchUnchanged"].is_null());
        std::fs::write(root.join(path), "another changed working tree\n").unwrap();
        let changed = read(&known, MobileGitDiffArea::Unstaged, false);
        assert!(changed["patch"]
            .as_str()
            .unwrap()
            .contains("+another changed working tree"));
        assert_ne!(changed["patchSnapshot"], first["patchSnapshot"]);
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let after_stage = read(&known, MobileGitDiffArea::Unstaged, false);
        assert_eq!(after_stage["patch"], "");
        assert!(after_stage["patchUnchanged"].is_null());
        let staged = read(&known, MobileGitDiffArea::Staged, false);
        assert!(staged["patch"]
            .as_str()
            .unwrap()
            .contains("+another changed working tree"));
        assert!(workspace_git_patch_scoped(
            &root,
            ".git/config",
            false,
            Some(MobileGitDiffArea::Staged)
        )
        .is_err());
    }

    #[test]
    fn git_diff_snapshot_is_exact_and_bound_to_scope() {
        let root = Path::new("fixture");
        let identity = json!({"workspaceId":"w","projectId":"p","instanceId":"i"});
        let patch = json!({"relativePath":"src/檔案.rs","area":"unstaged",
            "fullContext":false,"truncated":false,"patch":format!("@@ -1 +1 @@\n-old\n+{}\n","新".repeat(40000))});
        let initial = Request::from_payload(&json!({"diffSnapshotV1":true}))
            .unwrap()
            .response(identity.clone(), root, patch.clone())
            .unwrap();
        let known = Request::from_payload(
            &json!({"diffSnapshotV1":true,"knownPatchSnapshot":initial["patchSnapshot"]}),
        )
        .unwrap();
        let next = known
            .response(identity.clone(), root, patch.clone())
            .unwrap();
        assert!(next["patch"].is_null());
        assert_eq!(next["patchUnchanged"], true);
        assert_eq!(next["patchSha256"], initial["patchSha256"]);
        let full = serde_json::to_vec(&initial).unwrap().len();
        let conditional = serde_json::to_vec(&next).unwrap().len();
        eprintln!("Working-tree patch JSON: {full} -> {conditional} bytes");
        assert!(conditional * 100 < full);
        for (key, value) in [
            ("patch", json!("changed")),
            ("relativePath", json!("other.rs")),
            ("area", json!("staged")),
            ("truncated", json!(true)),
            ("fullContext", json!(true)),
        ] {
            let mut changed = patch.clone();
            changed[key] = value;
            let result = known
                .response(identity.clone(), root, changed.clone())
                .unwrap();
            assert_eq!(result["patch"], changed["patch"]);
            assert!(result["patchUnchanged"].is_null());
            assert_ne!(result["patchSnapshot"], initial["patchSnapshot"]);
        }
        let mut replaced = identity.clone();
        replaced["instanceId"] = json!("replacement");
        assert!(known.response(replaced, root, patch.clone()).unwrap()["patchUnchanged"].is_null());
        assert!(known
            .response(identity.clone(), Path::new("other"), patch.clone())
            .unwrap()["patchUnchanged"]
            .is_null());
        assert_eq!(
            Request::from_payload(&json!({}))
                .unwrap()
                .response(identity, root, patch.clone())
                .unwrap(),
            patch
        );
        assert!(Request::from_payload(&json!({"knownPatchSnapshot":"a".repeat(64)})).is_err());
        assert!(
            Request::from_payload(&json!({"diffSnapshotV1":true,"knownPatchSnapshot":"bad"}))
                .is_err()
        );
    }
}
