//! Immutable committed comparison preparation. The phone chooses a registered
//! workspace and exact commit(s), never sends a prompt, patch, agent command,
//! executable, working directory or source location to the AI pipeline.
use super::*;
use alera_core::reading_diff::committed_review::{
    prepare_committed_review, PreparedReview, ReviewKind, MAX_COMMITTED_DIFF_BYTES,
};
use alera_core::runtime::{RuntimeAiAssistSettings, WorkspaceStatus};
use serde::{Deserialize, Serialize};

#[path = "mobile_workspace_git_ai_review_execution.rs"]
mod execution;
#[path = "mobile_workspace_git_ai_review_run.rs"]
mod run;
#[path = "mobile_workspace_git_ai_review_worktree.rs"]
mod worktree;
pub(super) use run::{cancel, disconnect, progress, start};
use worktree::WorkingArea;

const OPERATION: &str = "readingDiff";
const MAX_FILES: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    workspace_id: String,
    base_commit: Option<String>,
    target_commit: Option<String>,
    relative_path: Option<String>,
    #[serde(default)]
    include_branches: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected_tag: Option<MobileGitSelectedTag>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    working_tree_area: Option<WorkingArea>,
    kind: ReviewKind,
}

fn sha(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn portable(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 4096
        && !is_protected_workspace_path(Path::new(value))
        && value.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part.len() <= 255
                && !part.chars().any(|c| {
                    c.is_control()
                        || matches!(
                            c,
                            '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{fffd}'
                        )
                })
        })
}

impl Selection {
    fn decode(payload: &Value) -> HostResult<Self> {
        let value: Self = serde_json::from_value(payload.clone())
            .map_err(|_| HostError::format("Invalid committed AI review selection."))?;
        if value.workspace_id.is_empty()
            || value.workspace_id.len() > 256
            || value.workspace_id.chars().any(char::is_control)
            || value
                .relative_path
                .as_deref()
                .is_some_and(|path| !portable(path))
        {
            return Err(HostError::format(
                "Select a registered workspace and a valid file.",
            ));
        }
        if value.working_tree_area.is_some() {
            if value.kind != ReviewKind::ReadingDiff
                || value.base_commit.is_some()
                || value.target_commit.is_some()
                || value.include_branches
                || value.selected_tag.is_some()
            {
                return Err(HostError::format("Working-tree Reading Diff cannot also select a commit, tag, branch scope or Code Review."));
            }
            return Ok(value);
        }
        if !value.target_commit.as_deref().is_some_and(sha)
            || value.base_commit.as_deref().is_some_and(|base| !sha(base))
            || value.base_commit == value.target_commit
        {
            return Err(HostError::format("Select exact committed Git revisions."));
        }
        // Reuse the visible tag identity/validation from Git comparison.
        if mobile_git_selected_tag(payload)? != value.selected_tag {
            return Err(HostError::format("Invalid selected Git tag."));
        }
        Ok(value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelSelection {
    agent: String,
    model: String,
    reasoning: Option<String>,
    prompt_limit: usize,
    timeout_seconds: u64,
}

fn model_selection(settings: &RuntimeAiAssistSettings) -> HostResult<ModelSelection> {
    if !settings.enabled {
        return Err(HostError::state("AI Assist is disabled on the Host."));
    }
    let operation = settings.prompt_settings_by_operation.get(OPERATION);
    let configured = operation
        .and_then(|value| value.agent.as_deref())
        .unwrap_or(&settings.agent);
    // The existing Classic restricted policy falls back to Codex when the
    // general agent cannot guarantee diff-only access.
    let agent = if matches!(configured, "codex" | "claude" | "pi" | "copilot" | "grok" | "vibe") {
        configured
    } else {
        "codex"
    };
    let model = operation
        .filter(|_| agent == configured)
        .and_then(|value| value.model.as_deref())
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            settings
                .selected_model_by_agent
                .get(agent)
                .map(String::as_str)
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| {
            if matches!(agent, "pi" | "vibe") {
                ""
            } else {
                super::super::ai_assist_model_defaults::default_model(agent)
            }
        });
    if model.starts_with('-')
        || model.len() > 256
        || !model
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:/@+-".contains(&byte))
    {
        return Err(HostError::format("Invalid configured AI review model."));
    }
    let reasoning = settings
        .selected_thinking_by_operation
        .get(OPERATION)
        .and_then(|values| values.get(model))
        .or_else(|| settings.selected_thinking_by_model.get(model))
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty());
    if reasoning.is_some_and(|value| {
        !matches!(
            value,
            "off"
                | "on"
                | "none"
                | "minimal"
                | "low"
                | "medium"
                | "high"
                | "xhigh"
                | "max"
                | "default"
        )
    }) {
        return Err(HostError::format(
            "Invalid configured AI review reasoning level.",
        ));
    }
    let prompt_limit = match agent {
        "copilot" => 24000,
        "codex" | "claude" => 1024 * 1024,
        _ => 64 * 1024,
    };
    Ok(ModelSelection {
        agent: agent.into(),
        model: model.into(),
        reasoning: reasoning.map(str::to_owned),
        prompt_limit,
        timeout_seconds: settings.timeout_seconds,
    })
}

pub(super) fn path_allowed(root: &Path, registered: &[PathBuf], path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    if !portable(text) {
        return false;
    }
    let absolute = path_key(&root.join(path));
    let root = path_key(root);
    // Committed blobs are immutable and never resolved through live
    // filesystem symlinks; separate registered sub-workspaces remain
    // independent authorization boundaries even for deleted files.
    !registered
        .iter()
        .map(|nested| path_key(nested))
        .any(|nested| {
            nested != root
                && path_contains(&root, &nested)
                && (path_contains(&nested, &absolute) || path_contains(&absolute, &nested))
        })
}

fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let text = text.to_lowercase();
    text.trim_end_matches('/').to_owned()
}

fn path_contains(parent: &str, child: &str) -> bool {
    parent == child
        || child
            .strip_prefix(parent)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn committed_patch(
    root: &Path,
    registered: &[PathBuf],
    selection: &Selection,
) -> HostResult<(Vec<u8>, usize)> {
    let repo = open_mobile_git_repository(root)?;
    let mut tips = mobile_git_authorized_branch_tips(&repo, selection.include_branches)?;
    if let Some(tag) = &selection.selected_tag {
        tips.push(resolve_mobile_git_tag(&repo, tag)?);
    }
    let target = checked_mobile_git_commit(
        &repo,
        selection
            .target_commit
            .as_deref()
            .ok_or_else(|| HostError::format("Missing target commit."))?,
        &tips,
    )?;
    let base = selection
        .base_commit
        .as_deref()
        .map(|oid| checked_mobile_git_commit(&repo, oid, &tips))
        .transpose()?;
    let base_tree = base
        .as_ref()
        .map(|commit| commit.tree())
        .transpose()
        .map_err(|_| HostError::state("Committed AI review base tree unavailable."))?;
    let target_tree = target
        .tree()
        .map_err(|_| HostError::state("Committed AI review target tree unavailable."))?;
    let mut options = DiffOptions::new();
    // The mobile comparison lists the same two-tree deltas. Do not consume
    // its possibly truncated, lossy display patch or read current files.
    if let Some(path) = &selection.relative_path {
        options.pathspec(path).disable_pathspec_match(true);
    }
    let diff = repo
        .diff_tree_to_tree(base_tree.as_ref(), Some(&target_tree), Some(&mut options))
        .map_err(|_| HostError::state("Committed AI review diff unavailable."))?;
    let include = |delta: &git2::DiffDelta<'_>| {
        selection.relative_path.as_deref().is_none_or(|path| {
            let path = Path::new(path);
            delta.old_file().path() == Some(path) || delta.new_file().path() == Some(path)
        })
    };
    let mut files = 0;
    for delta in diff.deltas().filter(&include) {
        files += 1;
        if files > MAX_FILES {
            return Err(HostError::state(
                "Comparison exceeds 200 files; review individual files.",
            ));
        }
        if [delta.old_file().path(), delta.new_file().path()]
            .into_iter()
            .flatten()
            .any(|path| !path_allowed(root, registered, path))
        {
            return Err(HostError::state(
                "Comparison contains a path outside the permitted workspace scope.",
            ));
        }
    }
    if files == 0 {
        return Err(HostError::state(
            "No committed changes are available to review.",
        ));
    }
    let (bytes, truncated) =
        mobile_workspace_git_patch_budget::print(&diff, MAX_COMMITTED_DIFF_BYTES, include)
            .map_err(|_| HostError::state("Committed AI review patch unavailable."))?;
    if truncated {
        return Err(HostError::state(
            "Comparison exceeds 4 MiB; review individual files.",
        ));
    }
    Ok((bytes, files))
}

struct Prepared {
    selection: Selection,
    instance_id: String,
    root: PathBuf,
    model: ModelSelection,
    sections: Vec<ReviewSection>,
    diff_digest: String,
    files: usize,
    review_token: String,
    instructions_digest: String,
    scope_digest: String,
}

struct ReviewSection {
    area: Option<WorkingArea>,
    review: PreparedReview,
    files: usize,
}

fn scope_digest(root: &Path, registered: &[PathBuf]) -> String {
    let root = path_key(root);
    let mut nested = registered
        .iter()
        .map(|path| path_key(path))
        .filter(|path| path != &root && path_contains(&root, path))
        .collect::<Vec<_>>();
    nested.sort();
    nested.dedup();
    let bytes = serde_json::to_vec(&nested).unwrap_or_default();
    hex::encode(Sha256::digest(bytes))
}

fn snapshot_digest(sections: &[(Option<WorkingArea>, String, usize)]) -> String {
    if let [(None, digest, _)] = sections {
        return digest.clone();
    }
    hex::encode(Sha256::digest(json!(sections).to_string().as_bytes()))
}

fn working_digest(
    root: &Path,
    registered: &[PathBuf],
    selection: &Selection,
) -> HostResult<String> {
    let area = selection
        .working_tree_area
        .ok_or_else(|| HostError::format("Missing working-tree scope."))?;
    let sections = worktree::snapshots(root, registered, selection.relative_path.as_deref(), area)?;
    Ok(snapshot_digest(
        &sections
            .into_iter()
            .map(|section| {
                (
                    Some(section.area),
                    hex::encode(Sha256::digest(&section.bytes)),
                    section.files,
                )
            })
            .collect::<Vec<_>>(),
    ))
}

fn prepare_at_root(
    root: &Path,
    registered: &[PathBuf],
    instance_id: String,
    selection: Selection,
    settings: &RuntimeAiAssistSettings,
) -> HostResult<Prepared> {
    let model = model_selection(settings)?;
    let instructions = if selection.kind == ReviewKind::ReadingDiff {
        settings
            .instructions_by_operation
            .get(OPERATION)
            .map_or("", String::as_str)
    } else {
        ""
    };
    let mut sections = Vec::new();
    if let Some(area) = selection.working_tree_area {
        for section in
            worktree::snapshots(root, registered, selection.relative_path.as_deref(), area)?
        {
            let area_instructions=format!("The selected working-tree area is {}. Compare only that area; do not infer other index or disk changes.\n{}",section.area.name(),instructions);
            let review = prepare_committed_review(
                section.bytes,
                selection.kind,
                model.prompt_limit,
                &area_instructions,
            )
            .map_err(|error| HostError::state(error.message))?;
            sections.push(ReviewSection {
                area: Some(section.area),
                review,
                files: section.files,
            });
        }
    } else {
        let (bytes, files) = committed_patch(root, registered, &selection)?;
        let review =
            prepare_committed_review(bytes, selection.kind, model.prompt_limit, instructions)
                .map_err(|error| HostError::state(error.message))?;
        sections.push(ReviewSection {
            area: None,
            review,
            files,
        });
    }
    let chunk_count = sections
        .iter()
        .map(|s| s.review.chunks.len())
        .sum::<usize>();
    if chunk_count > alera_core::reading_diff::committed_review::MAX_REVIEW_CHUNKS {
        return Err(HostError::state(
            "Comparison exceeds 64 review chunks; select a smaller area.",
        ));
    }
    let files = sections.iter().map(|s| s.files).sum();
    let diff_digest = snapshot_digest(
        &sections
            .iter()
            .map(|s| (s.area, s.review.digest.clone(), s.files))
            .collect::<Vec<_>>(),
    );
    // Digest binds the exact immutable diff plus Host scope and effective
    // settings. A generation route must recompute this before running.
    // Never expose local paths, instructions or credentials in the receipt.
    let instructions_digest = hex::encode(Sha256::digest(instructions.as_bytes()));
    let scope_digest = scope_digest(root, registered);
    let token_data = json!({
        "version":1,"rubric":alera_core::reading_diff::RUBRIC_VERSION,
        "selection":&selection,"instanceId":&instance_id,"root":root,
        "diffSha256":&diff_digest,"model":&model,
        "instructionsSha256":&instructions_digest,"scopeSha256":&scope_digest,
    });
    let review_token = hex::encode(Sha256::digest(
        serde_json::to_vec(&token_data)
            .map_err(|_| HostError::state("AI review identity unavailable."))?,
    ));
    Ok(Prepared {
        selection,
        instance_id,
        root: root.to_path_buf(),
        model,
        sections,
        diff_digest,
        files,
        review_token,
        instructions_digest,
        scope_digest,
    })
}

impl Prepared {
    fn chunk_count(&self) -> usize {
        self.sections.iter().map(|s| s.review.chunks.len()).sum()
    }
    fn receipt(&self) -> Value {
        let mut receipt = json!({
            "workspaceId":self.selection.workspace_id,"instanceId":self.instance_id,
            "baseCommit":self.selection.base_commit,"targetCommit":self.selection.target_commit,
            "relativePath":self.selection.relative_path,"includeBranches":self.selection.include_branches,
            "selectedTag":self.selection.selected_tag,"kind":self.selection.kind,
            "diffSha256":self.diff_digest,"reviewToken":self.review_token,
            "rawBytes":self.sections.iter().map(|s|s.review.raw_bytes).sum::<usize>(),"fileCount":self.files,
            "chunkCount":self.chunk_count(),"skippedChunks":self.sections.iter().map(|s|s.review.skipped_chunks).sum::<usize>(),
            "agent":self.model.agent,"model":self.model.model,"reasoning":self.model.reasoning,
            "timeoutSeconds":self.model.timeout_seconds,
        });
        if let Some(area) = self.selection.working_tree_area {
            receipt["workingTreeArea"] = json!(area);
            receipt["areas"]=json!(self.sections.iter().map(|s|json!({
                "area":s.area,"fileCount":s.files,"rawBytes":s.review.raw_bytes,"chunkCount":s.review.chunks.len()
            })).collect::<Vec<_>>());
        }
        receipt
    }
}

async fn prepare_for_workspace(store: &RuntimeStore, selection: Selection) -> HostResult<Prepared> {
    let workspace =
        workspace_for_mobile_git_read(store, &json!({"workspaceId":selection.workspace_id}))
            .await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived {
        return Err(HostError::state(
            "Select an active workspace for AI review.",
        ));
    }
    let roots = known_workspace_paths(store).await?;
    let settings = store
        .effective_ai_assist_settings()
        .await
        .map_err(|_| HostError::state("Host AI Assist settings unavailable."))?;
    let expected = workspace.clone();
    let result = spawn_blocking_workspace("Committed AI review preparation", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        let registered = roots
            .iter()
            .filter_map(|path| dunce::canonicalize(path).ok())
            .collect::<Vec<_>>();
        prepare_at_root(
            root.canonical_path(),
            &registered,
            workspace.instance_id,
            selection,
            &settings,
        )
    })
    .await?;
    let current = store
        .find_git_read_workspace(&expected.id)
        .await
        .map_err(|_| HostError::state("Workspace changed; refresh AI review."))?;
    if current.as_ref().is_none_or(|workspace| {
        workspace.instance_id != expected.instance_id
            || workspace.path != expected.path
            || workspace.status != WorkspaceStatus::Active
            || workspace.archived
    }) {
        return Err(HostError::state("Workspace changed; refresh AI review."));
    }
    Ok(result)
}

pub(super) async fn handle_prepare(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let selection = Selection::decode(payload)?;
    let prepared = prepare_for_workspace(store, selection).await?;
    Ok(prepared.receipt())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn commit(repo: &Repository, parents: &[&git2::Commit<'_>], text: &str, extra: bool) -> Oid {
        let mut tree = repo.treebuilder(None).unwrap();
        tree.insert("main.rs", repo.blob(text.as_bytes()).unwrap(), 0o100644)
            .unwrap();
        if extra {
            tree.insert(
                "other.rs",
                repo.blob(b"another change\n").unwrap(),
                0o100644,
            )
            .unwrap();
        }
        let tree = repo.find_tree(tree.write().unwrap()).unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        repo.commit(None, &sig, &sig, "fixture", &tree, parents)
            .unwrap()
    }
    fn settings() -> RuntimeAiAssistSettings {
        RuntimeAiAssistSettings {
            enabled: true,
            agent: "claude".into(),
            ..Default::default()
        }
    }
    #[test]
    fn working_tree_ai_review_fingerprint_changes_with_disk_or_index() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        let base = commit(&repo, &[], "base\n", false);
        repo.reference("refs/heads/main", base, true, "fixture")
            .unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let mut index = repo.index().unwrap();
        index
            .read_tree(&repo.find_commit(base).unwrap().tree().unwrap())
            .unwrap();
        index.write().unwrap();
        std::fs::write(root.join("main.rs"), "staged\n").unwrap();
        index.add_path(Path::new("main.rs")).unwrap();
        index.write().unwrap();
        std::fs::write(root.join("main.rs"), "unstaged\n").unwrap();
        let value = json!({"workspaceId":"ws","baseCommit":null,"targetCommit":null,"relativePath":"main.rs","kind":"readingDiff","workingTreeArea":"all"});
        let selection = Selection::decode(&value).unwrap();
        let first = prepare_at_root(
            &root,
            &[],
            "instance".into(),
            selection.clone(),
            &settings(),
        )
        .unwrap();
        assert_eq!(first.sections.len(), 2);
        assert_eq!(
            first.diff_digest,
            working_digest(&root, &[], &selection).unwrap()
        );
        assert_eq!(first.receipt()["areas"][0]["area"], "staged");
        assert_eq!(first.receipt()["areas"][1]["area"], "unstaged");
        assert!(!first.receipt().to_string().contains("+unstaged"));
        std::fs::write(root.join("main.rs"), "new disk\n").unwrap();
        assert_ne!(
            first.diff_digest,
            working_digest(&root, &[], &selection).unwrap()
        );
        let second = prepare_at_root(
            &root,
            &[],
            "instance".into(),
            selection.clone(),
            &settings(),
        )
        .unwrap();
        assert_ne!(first.review_token, second.review_token);
        index.add_path(Path::new("main.rs")).unwrap();
        index.write().unwrap();
        assert_ne!(
            second.diff_digest,
            working_digest(&root, &[], &selection).unwrap()
        );
        for (key, invalid) in [
            ("targetCommit", json!("a".repeat(40))),
            ("kind", json!("codeReview")),
            ("includeBranches", json!(true)),
            ("workingTreeArea", json!("unknown")),
        ] {
            let mut bad = value.clone();
            bad[key] = invalid;
            assert!(Selection::decode(&bad).is_err());
        }
    }
    #[test]
    fn committed_ai_review_prepares_exact_revisions_not_live_files_and_binds_settings() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        let base = commit(&repo, &[], "fn a() {}\n", false);
        let base_commit = repo.find_commit(base).unwrap();
        let target = commit(&repo, &[&base_commit], "fn b() {}\n", true);
        repo.reference("refs/heads/main", target, true, "fixture")
            .unwrap();
        repo.set_head("refs/heads/main").unwrap();
        std::fs::write(root.join("main.rs"), b"DIRTY_WORKTREE_SECRET").unwrap();
        let selection=Selection::decode(&json!({"workspaceId":"ws","baseCommit":base.to_string(),"targetCommit":target.to_string(),"relativePath":"main.rs","kind":"codeReview"})).unwrap();
        let prepared = prepare_at_root(
            &root,
            &[],
            "instance".into(),
            selection.clone(),
            &settings(),
        )
        .unwrap();
        assert_eq!(prepared.files, 1);
        assert_eq!(prepared.root, root);
        assert!(!prepared.sections[0].review.chunks[0]
            .prompt
            .contains("DIRTY_WORKTREE_SECRET"));
        assert!(prepared.sections[0].review.chunks[0]
            .prompt
            .contains("fn b()"));
        assert!(!prepared.sections[0].review.chunks[0]
            .prompt
            .contains("another change"));
        let receipt = prepared.receipt();
        assert_eq!(receipt["kind"], "codeReview");
        assert_eq!(receipt["fileCount"], 1);
        assert!(!receipt.to_string().contains("fn b()"));
        let mut changed = settings();
        changed
            .selected_model_by_agent
            .insert("claude".into(), "opus".into());
        let again =
            prepare_at_root(&root, &[], "instance".into(), selection.clone(), &changed).unwrap();
        assert_ne!(prepared.review_token, again.review_token);
        let whole = Selection {
            relative_path: None,
            ..selection.clone()
        };
        assert_eq!(
            prepare_at_root(&root, &[], "instance".into(), whole, &settings())
                .unwrap()
                .files,
            2
        );
        let unrelated = commit(&repo, &[], "unrelated\n", false);
        assert!(prepare_at_root(
            &root,
            &[],
            "instance".into(),
            Selection {
                target_commit: Some(unrelated.to_string()),
                ..selection
            },
            &settings()
        )
        .is_err());
    }
    #[test]
    fn committed_ai_review_rejects_arbitrary_prompt_commands_or_paths() {
        let base = json!({"workspaceId":"ws","baseCommit":null,"targetCommit":"a".repeat(40),"kind":"readingDiff"});
        assert!(Selection::decode(&base).is_ok());
        for (key, value) in [
            ("prompt", json!("read files")),
            ("agent", json!("custom")),
            ("cwd", json!("outside")),
            ("patch", json!("invented")),
            ("relativePath", json!("../outside")),
            ("targetCommit", json!("HEAD")),
        ] {
            let mut bad = base.clone();
            bad[key] = value;
            assert!(Selection::decode(&bad).is_err(), "{key}");
        }
        let mut disabled = settings();
        disabled.enabled = false;
        assert!(model_selection(&disabled).is_err());
        let mut custom = settings();
        custom.agent = "custom".into();
        assert_eq!(model_selection(&custom).unwrap().agent, "codex");
        assert!(!path_allowed(
            Path::new("repo"),
            &[PathBuf::from("repo/nested")],
            Path::new("nested/a.rs")
        ));
        assert!(!path_allowed(
            Path::new("repo"),
            &[],
            Path::new(".git/config")
        ));
    }
}
