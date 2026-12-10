//! Conditional transfer of freshly generated, bounded working-tree patches.
//! Optional line deltas compress the freshly generated patch against an exact
//! previously served snapshot. No stat-only shortcut or write authorization.
#[path = "mobile_workspace_git_patch_delta.rs"]
mod patch_delta;
use crate::terminal_host::host_error::{HostError, HostResult};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub(super) struct Request {
    enabled: bool,
    known: Option<String>,
    delta: bool,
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
        let delta = match payload.get("diffDeltaV1") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) if enabled => true,
            _ => {
                return Err(HostError::format(
                    "Git patch delta requires snapshot support.",
                ))
            }
        };
        Ok(Self {
            enabled,
            known,
            delta,
        })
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
        let delta_scope = if self.delta {
            let scope = json!([
                "mobile-git-patch-delta-v1",
                identity,
                root.to_string_lossy(),
                result["relativePath"],
                result["area"],
                result["fullContext"]
            ]);
            Some(hex::encode(Sha256::digest(
                serde_json::to_vec(&scope)
                    .map_err(|_| HostError::state("Git patch scope unavailable."))?,
            )))
        } else {
            None
        };
        // Compare actual serialized sizes, including escaping and the delta
        // envelope. Never send a larger delta instead of a full patch.
        let delta = delta_scope.as_ref().and_then(|scope| {
            let known = self.known.as_deref()?;
            if known == token {
                return None;
            }
            let old = patch_delta::previous(scope, known)?;
            let edits = patch_delta::encode(&old, patch)?;
            let value = json!({"base":known,"edits":edits});
            let full_size = serde_json::to_vec(&result["patch"]).ok()?.len();
            let delta_size = serde_json::to_vec(&value).ok()?.len();
            (delta_size + 16 < full_size).then_some(value)
        });
        if let Some(scope) = &delta_scope {
            patch_delta::remember(scope, &token, patch);
        }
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
        } else if let Some(delta) = delta {
            result
                .as_object_mut()
                .expect("patch response")
                .remove("patch");
            result["patchDelta"] = delta;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{workspace_git_patch_scoped, MobileGitDiffArea};
    use super::*;

    #[test]
    fn git_diff_snapshot_delta_rebuilds_fresh_real_patch_and_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = Path::new("large.txt");
        let initial = (0..1400)
            .map(|i| format!("row {i:04} original text with unicode 中文 😀\n"))
            .collect::<String>();
        std::fs::write(root.join(path), &initial).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        let old = initial.replace("row 0700 original", "row 0700 updated");
        std::fs::write(root.join(path), &old).unwrap();
        let identity = json!({"workspaceId":"w","projectId":"p","instanceId":"delta-fixture"});
        let request =
            Request::from_payload(&json!({"diffSnapshotV1":true,"diffDeltaV1":true})).unwrap();
        let patch = || {
            workspace_git_patch_scoped(&root, "large.txt", true, Some(MobileGitDiffArea::Unstaged))
                .unwrap()
        };
        let before = request.response(identity.clone(), &root, patch()).unwrap();
        let token = before["patchSnapshot"].as_str().unwrap();
        let known = Request::from_payload(
            &json!({"diffSnapshotV1":true,"diffDeltaV1":true,"knownPatchSnapshot":token}),
        )
        .unwrap();
        let fresh_text = old
            .replace("row 1000 original", "row 1000 another update")
            .replace("row 0200 original text with unicode 中文 😀\n", "");
        std::fs::write(root.join(path), fresh_text).unwrap();
        let fresh = patch();
        let full = request
            .response(identity.clone(), &root, fresh.clone())
            .unwrap();
        let delta = known
            .response(identity.clone(), &root, fresh.clone())
            .unwrap();
        assert!(delta["patch"].is_null());
        assert!(delta["patchUnchanged"].is_null());
        assert_eq!(delta["patchDelta"]["base"], token);
        let lines: Vec<_> = before["patch"]
            .as_str()
            .unwrap()
            .split_inclusive('\n')
            .collect();
        let mut reconstructed = String::new();
        for edit in delta["patchDelta"]["edits"].as_array().unwrap() {
            if let Some(text) = edit.as_str() {
                reconstructed.push_str(text);
            } else {
                let start = edit[0].as_u64().unwrap() as usize;
                let count = edit[1].as_u64().unwrap() as usize;
                for line in &lines[start..start + count] {
                    reconstructed.push_str(line);
                }
            }
        }
        assert_eq!(reconstructed, fresh["patch"].as_str().unwrap());
        assert_eq!(delta["patchSha256"], full["patchSha256"]);
        assert_eq!(delta["patchSnapshot"], full["patchSnapshot"]);
        let full_bytes = serde_json::to_vec(&full).unwrap().len();
        let delta_bytes = serde_json::to_vec(&delta).unwrap().len();
        eprintln!("Changed real full-context Git patch JSON: {full_bytes} -> {delta_bytes} bytes");
        assert!(delta_bytes * 10 < full_bytes);
        let legacy =
            Request::from_payload(&json!({"diffSnapshotV1":true,"knownPatchSnapshot":token}))
                .unwrap();
        assert_eq!(
            legacy
                .response(identity.clone(), &root, fresh.clone())
                .unwrap()["patch"],
            fresh["patch"]
        );
        let mut replaced = identity.clone();
        replaced["instanceId"] = json!("new-instance");
        assert_eq!(
            known.response(replaced, &root, fresh.clone()).unwrap()["patch"],
            fresh["patch"]
        );
        assert_eq!(
            known
                .response(identity.clone(), Path::new("other-root"), fresh.clone())
                .unwrap()["patch"],
            fresh["patch"]
        );
        let mut other = fresh.clone();
        other["area"] = json!("staged");
        assert_eq!(
            known
                .response(identity.clone(), &root, other.clone())
                .unwrap()["patch"],
            other["patch"]
        );
        let mut small = fresh.clone();
        small["patch"] = json!("");
        assert_eq!(
            known.response(identity.clone(), &root, small).unwrap()["patch"],
            ""
        );
        let unknown = Request::from_payload(
            &json!({"diffSnapshotV1":true,"diffDeltaV1":true,"knownPatchSnapshot":"0".repeat(64)}),
        )
        .unwrap();
        assert_eq!(
            unknown
                .response(identity.clone(), &root, fresh.clone())
                .unwrap()["patch"],
            fresh["patch"]
        );
        assert!(Request::from_payload(&json!({"diffDeltaV1":true})).is_err());
        let confirmed = Request::from_payload(&json!({"diffSnapshotV1":true,"diffDeltaV1":true,"knownPatchSnapshot":full["patchSnapshot"]})).unwrap();
        assert_eq!(
            confirmed.response(identity, &root, fresh).unwrap()["patchUnchanged"],
            true
        );
    }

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
