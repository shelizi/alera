use super::*;
use git2::Signature;

fn repo_fixture() -> (tempfile::TempDir, GitActions) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    // Keep disposable Windows test checkouts byte-for-byte LF; the
    // developer's global Git autocrlf must not contaminate fixtures.
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    fs::write(dir.path().join("a.txt"), "before").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    index.write().unwrap();
    drop(tree);
    drop(repo);
    let root = dunce::canonicalize(dir.path()).unwrap();
    let actions = GitActions::open(&root).unwrap();
    (dir, actions)
}

fn soft_reset_fixture() -> (tempfile::TempDir, GitActions, Oid, Oid) {
    let (dir, actions) = repo_fixture();
    let root = actions.root.clone();
    drop(actions);
    let repo = Repository::open(&root).unwrap();
    let first = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("feature/reset", &first, false).unwrap();
    repo.set_head("refs/heads/feature/reset").unwrap();
    fs::write(root.join("a.txt"), "after").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let second = repo
        .commit(Some("HEAD"), &sig, &sig, "second", &tree, &[&first])
        .unwrap();
    let first_oid = first.id();
    drop(tree);
    drop(first);
    drop(repo);
    (dir, GitActions::open(&root).unwrap(), first_oid, second)
}


#[test]
fn graph_named_ref_dialog_operations_validate_source_and_preserve_dirty_checkout() {
    let (_dir,actions,first,second)=soft_reset_fixture();
    let repo=&actions.repo;
    repo.config().unwrap().set_str("user.name","Fixture").unwrap();
    repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
    let source=GitGraphArchiveSource{commit_oid:first.to_string(),reference:None};
    fs::write(actions.root.join("a.txt"),"dirty editor content").unwrap();
    let original_index=fs::read(repo.path().join("index")).unwrap();
    let branch=GitGraphNamedOperation::Branch;
    assert!(!branch.valid_name("bad branch"));
    assert!(!branch.valid_name("HEAD"));
    actions.apply_graph_named_operation(&source,&branch,"graph/source").unwrap();
    assert!(actions.apply_graph_named_operation(&source,&branch,"graph/source").is_err());
    let annotation="Release notes\nSecond line".to_owned();
    let tag=GitGraphNamedOperation::AnnotatedTag{message:annotation.clone()};
    assert!(actions.apply_graph_named_operation(&source,&GitGraphNamedOperation::AnnotatedTag{message:" ".into()},"empty-tag").is_err());
    actions.apply_graph_named_operation(&source,&tag,"graph-release").unwrap();
    let raw=repo.find_reference("refs/tags/graph-release").unwrap().target().unwrap();
    assert_ne!(raw,first);
    let annotated=repo.find_tag(raw).unwrap();
    assert_eq!(annotated.target_id(),first);
    assert_eq!(annotated.message().unwrap().unwrap().trim_end(),annotation);
    assert!(actions.apply_graph_named_operation(&source,&tag,"graph-release").is_err());
    let reference="refs/heads/graph/source";
    let reviewed=GitGraphArchiveSource{commit_oid:first.to_string(),reference:Some((reference.into(),first.to_string()))};
    repo.reference(reference,second,true,"moved after review").unwrap();
    assert!(actions.apply_graph_named_operation(&reviewed,&GitGraphNamedOperation::Rename{owned:false},"graph/renamed").is_err());
    repo.reference(reference,first,true,"restore fixture").unwrap();
    actions.apply_graph_named_operation(&reviewed,&GitGraphNamedOperation::Rename{owned:false},"graph/renamed").unwrap();
    assert!(repo.find_reference(reference).is_err());
    assert_eq!(repo.find_reference("refs/heads/graph/renamed").unwrap().target(),Some(first));
    assert_eq!(repo.head().unwrap().target(),Some(second));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),original_index);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"dirty editor content");
}

#[test]
fn reviewed_graph_repository_refuses_parent_fallback_and_creates_refs_only_in_nested_repo() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    let nested = actions.root.join("nested").join("repo");
    fs::create_dir_all(&nested).unwrap();
    // A normal folder in the parent repository is not a nested repo.
    assert!(GitActions::open_reviewed_graph_repository(&actions.root, Some("nested/repo")).is_err());
    assert!(GitActions::open_reviewed_graph_repository(&actions.root, Some("../outside")).is_err());
    assert!(GitActions::open_reviewed_graph_repository(&actions.root, Some("")).is_err());
    let repo = Repository::init(&nested).unwrap();
    repo.config().unwrap().set_str("user.name", "Nested Fixture").unwrap();
    repo.config().unwrap().set_str("user.email", "fixture@example.invalid").unwrap();
    let blob = repo.blob(b"nested only\n").unwrap();
    let mut builder = repo.treebuilder(None).unwrap();
    builder.insert("nested.txt", blob, 0o100644).unwrap();
    let tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let sig = repo.signature().unwrap();
    let oid = repo.commit(Some("HEAD"), &sig, &sig, "nested commit", &tree, &[]).unwrap();
    let mut index = repo.index().unwrap();
    index.read_tree(&tree).unwrap();
    index.write().unwrap();
    let index_before = fs::read(repo.path().join("index")).unwrap();
    fs::write(nested.join("nested.txt"), b"dirty nested\n").unwrap();
    let parent_before = fs::read(actions.repo.path().join("index")).unwrap();
    // Same ref name in the parent is independent, not a collision.
    let branch = GitGraphNamedOperation::Branch;
    actions.apply_graph_named_operation(&GitGraphArchiveSource{commit_oid:first.to_string(),reference:None}, &branch, "same-name").unwrap();
    let scoped = GitActions::open_reviewed_graph_repository(&actions.root, Some("nested/repo")).unwrap();
    let source = GitGraphArchiveSource{commit_oid:oid.to_string(),reference:None};
    scoped.apply_graph_named_operation(&source, &branch, "same-name").unwrap();
    scoped.apply_graph_named_operation(&source, &GitGraphNamedOperation::LightweightTag, "nested-light").unwrap();
    scoped.apply_graph_named_operation(&source, &GitGraphNamedOperation::AnnotatedTag{message:"nested annotation".into()}, "nested-annotated").unwrap();
    assert!(scoped.apply_graph_named_operation(&source, &branch, "same-name").is_err());
    assert_eq!(repo.refname_to_id("refs/heads/same-name").unwrap(),oid);
    assert_eq!(repo.refname_to_id("refs/tags/nested-light").unwrap(),oid);
    assert_eq!(repo.find_reference("refs/tags/nested-annotated").unwrap().peel_to_commit().unwrap().id(),oid);
    assert_eq!(actions.repo.refname_to_id("refs/heads/same-name").unwrap(),first);
    assert!(actions.repo.find_reference("refs/tags/nested-light").is_err());
    assert!(actions.repo.find_reference("refs/tags/nested-annotated").is_err());
    assert_eq!(actions.repo.head().unwrap().target(),Some(second));
    assert_eq!(repo.head().unwrap().target(),Some(oid));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index_before);
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(),parent_before);
    assert_eq!(fs::read(nested.join("nested.txt")).unwrap(),b"dirty nested\n");
    assert!(!GitGraphNamedOperation::Worktree.allows_scoped_creation());
    assert!(!GitGraphNamedOperation::Rename{owned:false}.allows_scoped_creation());
}

#[test]
fn graph_named_worktree_uses_reviewed_tag_and_keeps_dirty_primary() {
    let (_dir,actions,first,second)=soft_reset_fixture();
    let repo=&actions.repo;
    let tag=repo.tag("worktree-source",repo.find_commit(first).unwrap().as_object(),&Signature::now("Fixture","fixture@example.invalid").unwrap(),"reviewed",false).unwrap();
    let source=GitGraphArchiveSource{commit_oid:first.to_string(),reference:Some(("refs/tags/worktree-source".into(),tag.to_string()))};
    fs::write(actions.root.join("a.txt"),"dirty primary").unwrap();
    let index=fs::read(repo.path().join("index")).unwrap();
    actions.apply_graph_named_operation(&source,&GitGraphNamedOperation::Worktree,"graph/worktree").unwrap();
    let manager=crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
    let entry=manager.list().unwrap().into_iter().find(|entry|entry.branch.as_deref()==Some("graph/worktree")).unwrap();
    let created=Repository::open(&entry.path).unwrap();
    assert_eq!(created.head().unwrap().target(),Some(first));
    assert_eq!(fs::read_to_string(entry.path.join("a.txt")).unwrap(),"before");
    assert_eq!(repo.head().unwrap().target(),Some(second));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"dirty primary");
    assert!(actions.apply_graph_named_operation(&source,&GitGraphNamedOperation::Worktree,"graph/worktree").is_err());
}


#[test]
fn graph_working_discard_rechecks_exact_bytes_and_preserves_staging() {
    let (_dir,mut actions,_first,head)=soft_reset_fixture();
    fs::write(actions.root.join("a.txt"),"staged content").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    fs::write(actions.root.join("a.txt"),"reviewed work edit").unwrap();
    fs::write(actions.root.join("untracked.txt"),"keep").unwrap();
    let plan=actions.preview_graph_working(GitGraphWorkingOperation::DiscardUnstaged).unwrap();
    assert_eq!(plan.files.len(),1);
    let index=fs::read(actions.repo.path().join("index")).unwrap();
    fs::write(actions.root.join("a.txt"),"changed after review").unwrap();
    assert!(actions.apply_graph_working(&plan,"").is_err());
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"changed after review");
    fs::write(actions.root.join("a.txt"),"reviewed work edit").unwrap();
    actions.apply_graph_working(&plan,"").unwrap();
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"staged content");
    assert_eq!(fs::read_to_string(actions.root.join("untracked.txt")).unwrap(),"keep");
    assert_eq!(actions.repo.head().unwrap().target(),Some(head));
    let mut idx=actions.repo.index().unwrap();idx.read(true).unwrap();
    assert_eq!(idx.write_tree().unwrap().to_string(),plan.index_tree);
    assert!(!index.is_empty());
}

#[test]
fn graph_working_commit_is_exact_staged_tree_and_preserves_unstaged_bytes() {
    let (_dir,mut actions,_first,head)=soft_reset_fixture();
    actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
    actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
    fs::write(actions.root.join("a.txt"),"staged original").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    let plan=actions.preview_graph_working(GitGraphWorkingOperation::Commit).unwrap();
    fs::write(actions.root.join("a.txt"),"other staged bytes").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    assert!(actions.apply_graph_working(&plan,"reviewed commit").is_err());
    assert_eq!(actions.repo.head().unwrap().target(),Some(head));
    fs::write(actions.root.join("a.txt"),"staged original").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    fs::write(actions.root.join("a.txt"),"unstaged after review").unwrap();
    fs::write(actions.root.join("untracked.txt"),"keep").unwrap();
    actions.apply_graph_working(&plan,"reviewed commit").unwrap();
    let commit=actions.repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(commit.parent_id(0).unwrap(),head);
    assert_eq!(commit.tree_id().to_string(),plan.index_tree);
    let blob=commit.tree().unwrap().get_path(Path::new("a.txt")).unwrap().id();
    assert_eq!(actions.repo.find_blob(blob).unwrap().content(),b"staged original");
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"unstaged after review");
    assert_eq!(fs::read_to_string(actions.root.join("untracked.txt")).unwrap(),"keep");
}

#[test]
fn graph_working_stash_refuses_stale_plan_and_saves_tracked_only() {
    let (_dir,mut actions,_first,head)=soft_reset_fixture();
    actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
    actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
    fs::write(actions.root.join("a.txt"),"staged content").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    fs::write(actions.root.join("a.txt"),"unstaged content").unwrap();
    fs::write(actions.root.join("untracked.txt"),"keep").unwrap();
    let plan=actions.preview_graph_working(GitGraphWorkingOperation::Stash).unwrap();
    fs::write(actions.root.join("a.txt"),"new edit").unwrap();
    assert!(actions.apply_graph_working(&plan,"").is_err());
    assert!(actions.repo.find_reference("refs/stash").is_err());
    fs::write(actions.root.join("a.txt"),"unstaged content").unwrap();
    actions.apply_graph_working(&plan,"").unwrap();
    assert_eq!(actions.repo.head().unwrap().target(),Some(head));
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
    assert_eq!(fs::read_to_string(actions.root.join("untracked.txt")).unwrap(),"keep");
    let stash=actions.repo.find_reference("refs/stash").unwrap().peel_to_commit().unwrap();
    let blob=stash.tree().unwrap().get_path(Path::new("a.txt")).unwrap().id();
    assert_eq!(actions.repo.find_blob(blob).unwrap().content(),b"unstaged content");
    let staged=stash.parent(1).unwrap().tree().unwrap().get_path(Path::new("a.txt")).unwrap().id();
    assert_eq!(actions.repo.find_blob(staged).unwrap().content(),b"staged content");
}

#[test]
fn source_control_merge_reviews_literal_local_ref_without_graph_snapshot() {
    let (_dir,actions,_first,head)=soft_reset_fixture();
    let repo=&actions.repo;
    let incoming=graph_remote_commit(&actions,head,"reviewed source");
    repo.reference("refs/heads/topic",incoming,false,"fixture").unwrap();
    repo.reference("refs/tags/topic",head,false,"tag with same name").unwrap();
    repo.reference("refs/remotes/origin/topic",head,false,"remote with same short name").unwrap();
    repo.reference_symbolic("refs/heads/alias","refs/heads/topic",false,"symbolic branch").unwrap();
    let source=actions.graph_local_branch_source("topic").unwrap();
    assert_eq!(source.commit_oid,incoming.to_string());
    assert_eq!(source.reference,Some(("refs/heads/topic".into(),incoming.to_string())));
    for invalid in ["HEAD","topic~1","topic^","refs/tags/topic","origin/topic","alias","--force","missing"] {
        assert!(actions.graph_local_branch_source(invalid).is_err(),"{invalid}");
    }
    let plan=actions.preview_graph_commit_operation(&source.commit_oid,GitGraphCommitOperation::Merge).unwrap();
    repo.reference("refs/heads/topic",head,true,"branch moved after preview").unwrap();
    assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
    assert_eq!(repo.head().unwrap().target(),Some(head));
    repo.reference("refs/heads/topic",incoming,true,"restore reviewed source").unwrap();
    actions.apply_graph_commit_review(&plan,&source).unwrap();
    assert_eq!(repo.head().unwrap().target(),Some(incoming));
    assert_eq!(repo.find_reference("refs/tags/topic").unwrap().target(),Some(head));
}
#[test]
fn graph_merge_fast_forward_rejects_moved_source_and_dirty_worktree() {
    let (_dir,actions,_first,head)=soft_reset_fixture();
    let repo=&actions.repo;
    let next=graph_remote_commit(&actions,head,"incoming reviewed change");
    let reference="refs/heads/graph/merge-source";
    repo.reference(reference,next,false,"fixture").unwrap();
    let source=GitGraphArchiveSource{commit_oid:next.to_string(),reference:Some((reference.into(),next.to_string()))};
    let index=fs::read(repo.path().join("index")).unwrap();
    let plan=actions.preview_graph_commit_operation(&next.to_string(),GitGraphCommitOperation::Merge).unwrap();
    assert!(plan.fast_forward);
    assert_eq!(repo.head().unwrap().target(),Some(head));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    repo.reference(reference,head,true,"source moved").unwrap();
    assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
    repo.reference(reference,next,true,"restore source").unwrap();
    fs::write(actions.root.join("a.txt"),"dirty worktree").unwrap();
    assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
    fs::write(actions.root.join("a.txt"),"after").unwrap();
    actions.apply_graph_commit_review(&plan,&source).unwrap();
    assert_eq!(repo.head().unwrap().target(),Some(next));
    assert_eq!(repo.head().unwrap().name().ok(),Some("refs/heads/feature/reset"));
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"incoming reviewed change");
    assert_eq!(repo.find_reference(&format!("refs/alera/native-merge-backup/{head}")).unwrap().target(),Some(head));
}

#[test]
fn graph_merge_divergent_commit_has_exact_two_parents_and_refuses_conflicts() {
    let (_dir,actions,first,head)=soft_reset_fixture();
    let repo=&actions.repo;
    repo.config().unwrap().set_str("user.name","Fixture").unwrap();
    repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
    let conflicting=graph_remote_commit(&actions,first,"conflicting edit");
    let index=fs::read(repo.path().join("index")).unwrap();
    assert!(actions.preview_graph_commit_operation(&conflicting.to_string(),GitGraphCommitOperation::Merge).unwrap_err().contains("conflicts"));
    assert_eq!(repo.head().unwrap().target(),Some(head));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
    let base=repo.find_commit(first).unwrap();
    let tree=base.tree().unwrap();
    let mut builder=repo.treebuilder(Some(&tree)).unwrap();
    builder.insert("other.txt",repo.blob(b"independent contribution").unwrap(),0o100644).unwrap();
    let tree=repo.find_tree(builder.write().unwrap()).unwrap();
    let identity=repo.signature().unwrap();
    let source=repo.commit(None,&identity,&identity,"other branch",&tree,&[&base]).unwrap();
    let plan=actions.preview_graph_commit_operation(&source.to_string(),GitGraphCommitOperation::Merge).unwrap();
    assert!(!plan.fast_forward);
    assert_eq!(repo.head().unwrap().target(),Some(head));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    actions.apply_graph_commit_operation(&plan).unwrap();
    let merged=repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(merged.parent_count(),2);
    assert_eq!(merged.parent_id(0).unwrap(),head);
    assert_eq!(merged.parent_id(1).unwrap(),source);
    assert_eq!(merged.tree_id().to_string(),plan.merge_tree.unwrap());
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
    assert_eq!(fs::read_to_string(actions.root.join("other.txt")).unwrap(),"independent contribution");
}

#[test]
fn scoped_reviewed_checkout_never_falls_back_to_parent_even_with_same_commit_objects() {
    let (_dir,parent,first,second)=soft_reset_fixture();
    let nested=parent.root.join("review-scope");
    let clone=Repository::clone(parent.root.to_str().unwrap(),&nested).unwrap();
    assert_eq!(clone.head().unwrap().target(),Some(second));
    drop(clone);
    let parent_index=fs::read(parent.repo.path().join("index")).unwrap();
    let scoped=GitActions::open_reviewed_graph_repository(&parent.root,Some("review-scope")).unwrap();
    let source=GitGraphArchiveSource{commit_oid:first.to_string(),reference:None};
    let plan=scoped.preview_graph_commit_operation(&source.commit_oid,GitGraphCommitOperation::Checkout).unwrap();
    let nested_index=fs::read(scoped.repo.path().join("index")).unwrap();
    fs::write(nested.join("a.txt"),"later dirty edit").unwrap();
    assert!(scoped.apply_graph_commit_review(&plan,&source).is_err());
    assert_eq!(fs::read(scoped.repo.path().join("index")).unwrap(),nested_index);
    assert_eq!(fs::read_to_string(nested.join("a.txt")).unwrap(),"later dirty edit");
    fs::write(nested.join("a.txt"),"after").unwrap();
    drop(scoped);
    // Both repositories contain the same commit OIDs. Discovery from
    // the selected folder alone is insufficient to authorize writes.
    let retired=nested.join("retired-git");
    fs::rename(nested.join(".git"),&retired).unwrap();
    assert!(GitActions::open_reviewed_graph_repository(&parent.root,Some("review-scope")).is_err());
    assert_eq!(parent.repo.head().unwrap().target(),Some(second));
    assert_eq!(fs::read(parent.repo.path().join("index")).unwrap(),parent_index);
    fs::rename(&retired,nested.join(".git")).unwrap();
    let scoped=GitActions::open_reviewed_graph_repository(&parent.root,Some("review-scope")).unwrap();
    scoped.apply_graph_commit_review(&plan,&source).unwrap();
    assert_eq!(scoped.repo.head().unwrap().target(),Some(first));
    assert!(scoped.repo.head_detached().unwrap());
    assert_eq!(scoped.repo.refname_to_id(&format!("refs/alera/native-checkout-backup/{second}")).unwrap(),second);
    assert_eq!(fs::read_to_string(nested.join("a.txt")).unwrap(),"before");
    assert_eq!(parent.repo.head().unwrap().target(),Some(second));
    assert_eq!(fs::read(parent.repo.path().join("index")).unwrap(),parent_index);
    assert_eq!(fs::read_to_string(parent.root.join("a.txt")).unwrap(),"after");
    assert!(parent.repo.find_reference(&format!("refs/alera/native-checkout-backup/{second}")).is_err());
}

#[test]
fn graph_commit_checkout_detaches_exact_reviewed_commit_and_keeps_branch() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    let plan = actions.preview_graph_commit_operation(&first.to_string(), GitGraphCommitOperation::Checkout).unwrap();
    assert_eq!(plan.head_ref.as_deref(), Some("refs/heads/feature/reset"));
    assert_eq!(plan.head_oid, second.to_string());
    fs::write(actions.root.join("a.txt"), "unsaved disk changes").unwrap();
    let index = fs::read(actions.repo.path().join("index")).unwrap();
    assert!(actions.apply_graph_commit_operation(&plan).is_err());
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(), "unsaved disk changes");
    fs::write(actions.root.join("a.txt"), "after").unwrap();
    actions.apply_graph_commit_operation(&plan).unwrap();
    assert!(actions.repo.head_detached().unwrap());
    assert_eq!(actions.repo.head().unwrap().target(), Some(first));
    assert_eq!(actions.repo.find_reference("refs/heads/feature/reset").unwrap().target(), Some(second));
    assert_eq!(actions.repo.find_reference(&format!("refs/alera/native-checkout-backup/{second}")).unwrap().target(), Some(second));
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(), "before");
    assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(), actions.repo.find_commit(first).unwrap().tree_id());
    assert!(actions.apply_graph_commit_operation(&plan).is_err());
}

#[test]
fn graph_hard_reset_rechecks_remote_refs_ignored_files_and_recovery() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    let plan = actions.preview_graph_commit_operation(&first.to_string(), GitGraphCommitOperation::HardReset).unwrap();
    let remote = "refs/remotes/origin/another-published-branch";
    actions.repo.reference(remote, second, false, "published fixture").unwrap();
    assert!(actions.apply_graph_commit_operation(&plan).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(second));
    assert!(actions.repo.find_reference(&format!("refs/alera/native-hard-reset-backup/{second}")).is_err());
    actions.repo.find_reference(remote).unwrap().delete().unwrap();
    fs::write(actions.root.join("extra-untracked.txt"), "keep").unwrap();
    assert!(actions.apply_graph_commit_operation(&plan).is_err());
    fs::remove_file(actions.root.join("extra-untracked.txt")).unwrap();
    actions.apply_graph_commit_operation(&plan).unwrap();
    assert_eq!(actions.repo.head().unwrap().name().ok(), Some("refs/heads/feature/reset"));
    assert_eq!(actions.repo.head().unwrap().target(), Some(first));
    assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(), actions.repo.find_commit(first).unwrap().tree_id());
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(), "before");
    assert_eq!(actions.repo.find_reference(&format!("refs/alera/native-hard-reset-backup/{second}")).unwrap().target(), Some(second));

    // A committed file removed later and recreated as an ignored file
    // must not be overwritten by checkout/reset back to its old commit.
    let (_dir, actions, _first, _second) = soft_reset_fixture();
    let with_file = fixture_commit(&actions, "ignored.txt", "tracked original", "add");
    fs::remove_file(actions.root.join("ignored.txt")).unwrap();
    git_in_dir(actions.root(), &["add", "-u", "--", "ignored.txt"]).unwrap();
    fs::write(actions.root.join(".gitignore"), "ignored.txt\n").unwrap();
    fixture_commit(&actions, ".gitignore", "ignored.txt\n", "remove and ignore");
    fs::write(actions.root.join("ignored.txt"), "user ignored data").unwrap();
    for kind in [GitGraphCommitOperation::Checkout, GitGraphCommitOperation::HardReset] {
        assert!(actions.preview_graph_commit_operation(&with_file.to_string(),kind).is_err());
    }
    assert_eq!(fs::read_to_string(actions.root.join("ignored.txt")).unwrap(), "user ignored data");
}

#[test]
fn graph_drop_replays_later_linear_commits_and_keeps_original_tip() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
    actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
    let third = fixture_commit(&actions, "later.txt", "later independent change", "third");
    let fourth = fixture_commit(&actions, "fourth.txt", "keep fourth", "fourth");
    let before = fs::read(actions.repo.path().join("index")).unwrap();
    let plan = actions.preview_graph_commit_operation(&second.to_string(),GitGraphCommitOperation::Drop).unwrap();
    assert_eq!(plan.replay,vec![third.to_string(),fourth.to_string()]);
    assert_eq!(actions.repo.head().unwrap().target(),Some(fourth));
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(),before);
    assert!(actions.repo.find_reference(&format!("refs/alera/native-drop-backup/{fourth}")).is_err());
    actions.apply_graph_commit_operation(&plan).unwrap();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
    assert_ne!(head.id(), fourth);
    assert_eq!(head.message().unwrap(),"fourth");
    let parent = head.parent(0).unwrap();
    assert_eq!(parent.message().unwrap(),"third");
    assert_eq!(parent.parent_id(0).unwrap(), first);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"before");
    assert_eq!(fs::read_to_string(actions.root.join("later.txt")).unwrap(),"later independent change");
    assert_eq!(fs::read_to_string(actions.root.join("fourth.txt")).unwrap(),"keep fourth");
    assert_eq!(actions.repo.find_reference(&format!("refs/alera/native-drop-backup/{fourth}")).unwrap().target(),Some(fourth));
    assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(),head.tree_id());
}

#[test]
fn graph_drop_conflict_never_moves_refs_index_or_files() {
    let (_dir, actions, _first, second) = soft_reset_fixture();
    actions.repo.config().unwrap().set_str("user.name","Fixture").unwrap();
    actions.repo.config().unwrap().set_str("user.email","fixture@example.invalid").unwrap();
    let third = fixture_commit(&actions,"a.txt","depends on second","dependent");
    let before = fs::read(actions.repo.path().join("index")).unwrap();
    let plan = actions.preview_graph_commit_operation(&second.to_string(),GitGraphCommitOperation::Drop).unwrap();
    let error = actions.apply_graph_commit_operation(&plan).unwrap_err();
    assert!(error.contains("conflict"),"{error}");
    assert_eq!(actions.repo.head().unwrap().target(),Some(third));
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(),before);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"depends on second");
    assert_eq!(actions.repo.state(),git2::RepositoryState::Clean);
    assert!(actions.repo.find_reference(&format!("refs/alera/native-drop-backup/{third}")).is_err());
}

#[test]
fn graph_archive_exports_exact_committed_bytes_without_overwriting() {
    let (_dir,actions,first,second) = soft_reset_fixture();
    let output = tempfile::tempdir().unwrap();
    let repo = &actions.repo;
    let index = fs::read(repo.path().join("index")).unwrap();
    fs::write(actions.root.join("a.txt"),"live worktree edit, not archive content").unwrap();
    fs::write(actions.root.join("untracked.txt"),"not committed").unwrap();
    let tag = repo.tag("archive/v1",repo.find_commit(first).unwrap().as_object(),&Signature::now("Fixture","fixture@example.invalid").unwrap(),"annotated",false).unwrap();
    let source = GitGraphArchiveSource {
        commit_oid:first.to_string(),
        reference:Some(("refs/tags/archive/v1".into(),tag.to_string())),
    };
    let tar = output.path().join("snapshot.tar");
    actions.create_graph_archive(&source,&tar).unwrap();
    let bytes = fs::read(&tar).unwrap();
    assert!(bytes.windows(b"before".len()).any(|window| window==b"before"));
    assert!(!bytes.windows(b"live worktree edit".len()).any(|window| window==b"live worktree edit"));
    assert!(!bytes.windows(b"untracked.txt".len()).any(|window| window==b"untracked.txt"));
    assert!(actions.create_graph_archive(&source,&tar).is_err());
    assert_eq!(fs::read(&tar).unwrap(),bytes);
    let zip = output.path().join("snapshot.zip");
    actions.create_graph_archive(&GitGraphArchiveSource{commit_oid:second.to_string(),reference:None},&zip).unwrap();
    assert!(fs::read(&zip).unwrap().starts_with(b"PK"));
    repo.tag("archive/v1",repo.find_commit(first).unwrap().as_object(),&Signature::now("Fixture","fixture@example.invalid").unwrap(),"retagged",true).unwrap();
    assert!(actions.create_graph_archive(&source,&output.path().join("stale.zip")).is_err());
    assert!(actions.create_graph_archive(&source,&repo.path().join("forbidden.zip")).is_err());
    let mut names = fs::read_dir(output.path()).unwrap().map(|entry|entry.unwrap().file_name()).collect::<Vec<_>>();
    names.sort();
    assert_eq!(names.len(),2,"staging files must be removed");
    assert_eq!(repo.head().unwrap().target(),Some(second));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"live worktree edit, not archive content");
}

#[test]
fn soft_reset_preserves_index_and_worktree_and_records_reflog() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    let before = fs::read(actions.root.join("a.txt")).unwrap();
    let index_tree = actions.repo.index().unwrap().write_tree().unwrap();
    let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
    assert_eq!(plan.current_oid, second.to_string());
    assert_eq!(plan.removed_commits, 1);
    assert_eq!(plan.upstream_oid, None);
    let message = actions.apply_soft_reset(&plan).unwrap();
    assert!(message.contains("index and worktree untouched"));
    assert_eq!(actions.repo.head().unwrap().target(), Some(first));
    assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(), before);
    assert_eq!(
        actions.repo.index().unwrap().write_tree().unwrap(),
        index_tree
    );
    assert_eq!(
        actions
            .repo
            .reflog("refs/heads/feature/reset")
            .unwrap()
            .get(0)
            .unwrap()
            .id_new(),
        first
    );
    assert!(actions.preview_soft_reset(&first.to_string()).is_err());
}

#[test]
fn soft_reset_rejects_stale_head_dirty_files_and_nonancestor_targets() {
    let (_dir, actions, first, _second) = soft_reset_fixture();
    assert!(actions.preview_soft_reset("HEAD~1").is_err());
    let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
    fs::write(actions.root.join("untracked.tmp"), "new").unwrap();
    assert!(actions.preview_soft_reset(&first.to_string()).is_err());
    assert!(actions.apply_soft_reset(&plan).is_err());
    fs::remove_file(actions.root.join("untracked.tmp")).unwrap();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
    let tree = head.tree().unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    actions
        .repo
        .commit(Some("HEAD"), &sig, &sig, "third", &tree, &[&head])
        .unwrap();
    assert!(actions.apply_soft_reset(&plan).is_err());
    assert!(actions.repo.head().unwrap().target().is_some());
}

#[test]
fn soft_reset_blocks_upstream_published_commits_and_protected_branches() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    actions
        .repo
        .remote("origin", "https://example.invalid/repo.git")
        .unwrap();
    actions
        .repo
        .reference("refs/remotes/origin/feature/reset", second, true, "fixture")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/reset.remote", "origin")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/reset.merge", "refs/heads/feature/reset")
        .unwrap();
    assert!(actions.preview_soft_reset(&first.to_string()).is_err());
    actions
        .repo
        .branch("main", &actions.repo.find_commit(second).unwrap(), false)
        .unwrap();
    actions.repo.set_head("refs/heads/main").unwrap();
    assert!(actions.preview_soft_reset(&first.to_string()).is_err());
}

#[test]
fn mixed_reset_moves_head_and_index_but_preserves_working_file_bytes() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    let before = fs::read(actions.root.join("a.txt")).unwrap();
    let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
    let result = actions.apply_mixed_reset(&plan).unwrap();
    assert!(result.contains("working files preserved"));
    assert_eq!(actions.repo.head().unwrap().target(), Some(first));
    assert_eq!(
        actions.repo.index().unwrap().write_tree().unwrap(),
        actions.repo.find_commit(first).unwrap().tree_id()
    );
    assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(), before);
    assert!(actions
        .repo
        .status_file(Path::new("a.txt"))
        .unwrap()
        .contains(git2::Status::WT_MODIFIED));
    assert_eq!(
        actions
            .repo
            .find_reference(&format!("refs/alera/native-mixed-reset-backup/{second}"))
            .unwrap()
            .target(),
        Some(second)
    );
    assert_eq!(actions.repo.state(), git2::RepositoryState::Clean);
}

#[test]
fn mixed_reset_revalidates_dirty_and_published_state_without_backup() {
    let (_dir, actions, first, second) = soft_reset_fixture();
    let plan = actions.preview_soft_reset(&first.to_string()).unwrap();
    fs::write(actions.root.join("extra.tmp"), "untracked").unwrap();
    assert!(actions.apply_mixed_reset(&plan).is_err());
    fs::remove_file(actions.root.join("extra.tmp")).unwrap();
    actions
        .repo
        .remote("origin", "https://example.invalid/repo.git")
        .unwrap();
    actions
        .repo
        .reference("refs/remotes/origin/feature/reset", second, true, "fixture")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/reset.remote", "origin")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/reset.merge", "refs/heads/feature/reset")
        .unwrap();
    assert!(actions.apply_mixed_reset(&plan).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(second));
    assert!(actions
        .repo
        .find_reference(&format!("refs/alera/native-mixed-reset-backup/{second}"))
        .is_err());
}

fn rebase_fixture(conflicting: bool) -> (tempfile::TempDir, GitActions, Oid, Oid) {
    let (dir, actions) = repo_fixture();
    let root = actions.root.clone();
    drop(actions);
    let repo = Repository::open(&root).unwrap();
    repo.config()
        .unwrap()
        .set_str("user.name", "Fixture")
        .unwrap();
    repo.config()
        .unwrap()
        .set_str("user.email", "fixture@example.invalid")
        .unwrap();
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let tree = base.tree().unwrap();
    let mut builder = repo.treebuilder(Some(&tree)).unwrap();
    let target_file = if conflicting { "a.txt" } else { "target.txt" };
    let blob = repo.blob(b"target content").unwrap();
    builder.insert(target_file, blob, 0o100644).unwrap();
    let target_tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let target_oid = repo
        .commit(
            Some("refs/heads/target"),
            &sig,
            &sig,
            "target change",
            &target_tree,
            &[&base],
        )
        .unwrap();
    repo.branch("feature/rebase", &base, false).unwrap();
    repo.set_head("refs/heads/feature/rebase").unwrap();
    let mut previous = base.id();
    for n in 0..2 {
        let name = if conflicting && n == 0 {
            "a.txt".to_owned()
        } else {
            format!("feature{n}.txt")
        };
        fs::write(root.join(&name), format!("feature content {n}")).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(&name)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.find_commit(previous).unwrap();
        previous = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                &format!("feature change {n}"),
                &tree,
                &[&parent],
            )
            .unwrap();
    }
    drop(target_tree);
    drop(builder);
    drop(tree);
    drop(base);
    drop(repo);
    (dir, GitActions::open(&root).unwrap(), previous, target_oid)
}


#[test]
fn graph_exact_rebase_replays_reviewed_linear_commits_and_rejects_moved_ref() {
    let (_dir,actions,old_head,target)=rebase_fixture(false);
    let repo=&actions.repo;
    let old=repo.find_commit(old_head).unwrap();
    let parent=old.parent(0).unwrap();
    let source=GitGraphArchiveSource{commit_oid:target.to_string(),reference:Some(("refs/heads/target".into(),target.to_string()))};
    let plan=actions.preview_graph_commit_operation(&target.to_string(),GitGraphCommitOperation::Rebase).unwrap();
    assert_eq!(plan.replay,vec![parent.id().to_string(),old_head.to_string()]);
    assert_eq!(plan.replay_subjects,vec!["feature change 0","feature change 1"]);
    let index=fs::read(repo.path().join("index")).unwrap();
    repo.reference("refs/heads/target",old_head,true,"moved after review").unwrap();
    assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
    repo.reference("refs/heads/target",target,true,"restore reviewed tip").unwrap();
    repo.reference("refs/remotes/other/published",old_head,true,"published fixture").unwrap();
    assert!(actions.apply_graph_commit_review(&plan,&source).is_err());
    repo.find_reference("refs/remotes/other/published").unwrap().delete().unwrap();
    assert_eq!(repo.head().unwrap().target(),Some(old_head));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    actions.apply_graph_commit_review(&plan,&source).unwrap();
    let head=repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(head.parent(0).unwrap().parent_id(0).unwrap(),target);
    assert_eq!(head.message().unwrap(),"feature change 1");
    assert_eq!(head.parent(0).unwrap().message().unwrap(),"feature change 0");
    assert_eq!(head.author().name().unwrap(),old.author().name().unwrap());
    assert_eq!(repo.find_reference("refs/heads/target").unwrap().target(),Some(target));
    assert_eq!(repo.find_reference(&format!("refs/alera/native-rebase-backup/{old_head}")).unwrap().target(),Some(old_head));
    assert_eq!(fs::read_to_string(actions.root.join("target.txt")).unwrap(),"target content");
    for n in 0..2 {assert_eq!(fs::read_to_string(actions.root.join(format!("feature{n}.txt"))).unwrap(),format!("feature content {n}"));}
    assert!(actions.require_clean_worktree().is_ok());
}

#[test]
fn graph_exact_rebase_conflict_never_changes_head_index_or_worktree() {
    let (_dir,actions,old_head,target)=rebase_fixture(true);
    let repo=&actions.repo;
    let original=fs::read(actions.root.join("a.txt")).unwrap();
    let index=fs::read(repo.path().join("index")).unwrap();
    let plan=actions.preview_graph_commit_operation(&target.to_string(),GitGraphCommitOperation::Rebase).unwrap();
    let error=actions.apply_graph_commit_operation(&plan).unwrap_err();
    assert!(error.contains("conflict"),"{error}");
    assert_eq!(repo.head().unwrap().target(),Some(old_head));
    assert_eq!(repo.find_reference("refs/heads/target").unwrap().target(),Some(target));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(),original);
    assert_eq!(repo.state(),git2::RepositoryState::Clean);
    assert!(repo.find_reference(&format!("refs/alera/native-rebase-backup/{old_head}")).is_err());
}

#[test]
fn graph_reset_review_keeps_soft_and_mixed_index_semantics_and_guards_other_remotes() {
    for (operation,backup_name) in [(GitGraphCommitOperation::SoftReset,"soft-reset"),(GitGraphCommitOperation::MixedReset,"mixed-reset")] {
        let (_dir,actions,first,second)=soft_reset_fixture();
        let repo=&actions.repo;
        let index=fs::read(repo.path().join("index")).unwrap();
        let plan=actions.preview_graph_commit_operation(&first.to_string(),operation).unwrap();
        assert_eq!(plan.reset_guard.as_ref().unwrap().removed_commits,1);
        repo.reference("refs/remotes/another/published",second,false,"fixture").unwrap();
        assert!(actions.apply_graph_commit_operation(&plan).is_err());
        repo.find_reference("refs/remotes/another/published").unwrap().delete().unwrap();
        assert_eq!(repo.head().unwrap().target(),Some(second));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
        actions.apply_graph_commit_operation(&plan).unwrap();
        assert_eq!(repo.head().unwrap().target(),Some(first));
        assert_eq!(fs::read_to_string(actions.root.join("a.txt")).unwrap(),"after");
        let mut updated=repo.index().unwrap();updated.read(true).unwrap();
        if operation==GitGraphCommitOperation::SoftReset {
            assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
            assert_eq!(updated.write_tree().unwrap(),repo.find_commit(second).unwrap().tree_id());
        } else {
            assert_eq!(updated.write_tree().unwrap(),repo.find_commit(first).unwrap().tree_id());
        }
        assert_eq!(repo.find_reference(&format!("refs/alera/native-{backup_name}-backup/{second}")).unwrap().target(),Some(second));
    }
}

#[test]
fn graph_commit_apply_review_preserves_cherry_pick_author_and_revert_history() {
    let (_dir,actions,first,head)=soft_reset_fixture();
    let repo=&actions.repo;
    repo.config().unwrap().set_str("user.name","Current Committer").unwrap();
    repo.config().unwrap().set_str("user.email","committer@example.invalid").unwrap();
    let base=repo.find_commit(first).unwrap();
    let tree=base.tree().unwrap();
    let mut builder=repo.treebuilder(Some(&tree)).unwrap();
    builder.insert("incoming.txt",repo.blob(b"reviewed file").unwrap(),0o100644).unwrap();
    let tree=repo.find_tree(builder.write().unwrap()).unwrap();
    let original_author=Signature::now("Original Author","original@example.invalid").unwrap();
    let source=repo.commit(None,&original_author,&original_author,"incoming contribution",&tree,&[&base]).unwrap();
    let plan=actions.preview_graph_commit_operation(&source.to_string(),GitGraphCommitOperation::Apply{kind:GitCommitApplyKind::CherryPick,mainline:0}).unwrap();
    assert_eq!(plan.commit_apply.as_ref().unwrap().changed_paths,vec!["incoming.txt"]);
    let index=fs::read(repo.path().join("index")).unwrap();
    fs::write(actions.root.join("a.txt"),"unsaved disk change").unwrap();
    assert!(actions.apply_graph_commit_operation(&plan).is_err());
    assert_eq!(repo.head().unwrap().target(),Some(head));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(),index);
    fs::write(actions.root.join("a.txt"),"after").unwrap();
    actions.apply_graph_commit_operation(&plan).unwrap();
    let picked=repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(picked.parent_id(0).unwrap(),head);
    assert_eq!(picked.author().name().unwrap(),"Original Author");
    assert_eq!(picked.committer().name().unwrap(),"Current Committer");
    assert_eq!(fs::read_to_string(actions.root.join("incoming.txt")).unwrap(),"reviewed file");
    let revert=actions.preview_graph_commit_operation(&picked.id().to_string(),GitGraphCommitOperation::Apply{kind:GitCommitApplyKind::Revert,mainline:0}).unwrap();
    actions.apply_graph_commit_operation(&revert).unwrap();
    let reverted=repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(reverted.parent_id(0).unwrap(),picked.id());
    assert_eq!(reverted.tree_id(),repo.find_commit(head).unwrap().tree_id());
    assert!(!actions.root.join("incoming.txt").exists());
    assert_eq!(repo.find_reference(&format!("refs/alera/native-commit-apply-backup/{head}")).unwrap().target(),Some(head));
}

#[test]
fn rebase_preview_and_apply_replay_local_linear_commits_with_backup() {
    let (_dir, actions, old_head, target) = rebase_fixture(false);
    let plan = actions.preview_rebase_onto_branch("target").unwrap();
    assert_eq!(plan.current_oid, old_head.to_string());
    assert_eq!(plan.onto_oid, target.to_string());
    assert_eq!(plan.commits.len(), 2);
    assert_eq!(plan.commits[0].1, "feature change 0");
    assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
    let status = actions.apply_rebase_preview(&plan).unwrap();
    assert!(status.contains("original tip kept"));
    let updated = actions.repo.head().unwrap().peel_to_commit().unwrap();
    assert_ne!(updated.id(), old_head);
    assert!(actions
        .repo
        .graph_descendant_of(updated.id(), target)
        .unwrap());
    let tree = updated.tree().unwrap();
    for name in ["target.txt", "feature0.txt", "feature1.txt"] {
        assert!(tree.get_name(name).is_some(), "missing {name}");
    }
    let backup = format!("refs/alera/native-rebase-backup/{old_head}");
    assert_eq!(
        actions.repo.find_reference(&backup).unwrap().target(),
        Some(old_head)
    );
    assert_eq!(actions.repo.state(), git2::RepositoryState::Clean);
    assert!(actions.require_clean_worktree().is_ok());
}

#[test]
fn rebase_conflict_aborts_and_keeps_original_branch_and_backup() {
    let (_dir, actions, old_head, _target) = rebase_fixture(true);
    let original_file = fs::read(actions.root.join("a.txt")).unwrap();
    let plan = actions.preview_rebase_onto_branch("target").unwrap();
    assert!(actions.apply_rebase_preview(&plan).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
    assert_eq!(fs::read(actions.root.join("a.txt")).unwrap(), original_file);
    assert_eq!(actions.repo.state(), git2::RepositoryState::Clean);
    assert!(actions.require_clean_worktree().is_ok());
    let backup = format!("refs/alera/native-rebase-backup/{old_head}");
    assert_eq!(
        actions.repo.find_reference(&backup).unwrap().target(),
        Some(old_head)
    );
}

#[test]
fn rebase_rejects_changed_target_before_creating_backup() {
    let (_dir, actions, old_head, target) = rebase_fixture(false);
    let plan = actions.preview_rebase_onto_branch("target").unwrap();
    let target_commit = actions.repo.find_commit(target).unwrap();
    let tree = target_commit.tree().unwrap();
    let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    actions
        .repo
        .commit(
            Some("refs/heads/target"),
            &sig,
            &sig,
            "target moved",
            &tree,
            &[&target_commit],
        )
        .unwrap();
    assert!(actions.apply_rebase_preview(&plan).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
    assert!(actions
        .repo
        .find_reference(&format!("refs/alera/native-rebase-backup/{old_head}"))
        .is_err());
    assert!(actions.require_clean_worktree().is_ok());
}

#[test]
fn rebase_accepts_published_common_base_but_rejects_protected_current_branch() {
    let (_dir, actions, old_head, target) = rebase_fixture(false);
    let base = actions.repo.merge_base(old_head, target).unwrap();
    actions
        .repo
        .remote("origin", "https://example.invalid/repo.git")
        .unwrap();
    actions
        .repo
        .reference("refs/remotes/origin/feature/rebase", base, true, "fixture")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/rebase.remote", "origin")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/rebase.merge", "refs/heads/feature/rebase")
        .unwrap();
    let plan = actions.preview_rebase_onto_branch("target").unwrap();
    assert_eq!(plan.upstream_oid, Some(base.to_string()));
    actions
        .repo
        .reference("refs/heads/main", old_head, true, "fixture")
        .unwrap();
    actions.repo.set_head("refs/heads/main").unwrap();
    assert!(actions.preview_rebase_onto_branch("target").is_err());
    assert!(actions.apply_rebase_preview(&plan).is_err());
    assert!(actions
        .repo
        .find_reference(&format!("refs/alera/native-rebase-backup/{old_head}"))
        .is_err());
}

#[test]
fn rebase_rejects_dirty_stale_and_published_replay() {
    let (_dir, actions, old_head, _target) = rebase_fixture(false);
    let plan = actions.preview_rebase_onto_branch("target").unwrap();
    assert!(actions
        .preview_rebase_onto_branch("feature/rebase")
        .is_err());
    assert!(actions
        .preview_rebase_onto_branch("refs/remotes/origin/main")
        .is_err());
    fs::write(actions.root.join("untracked.txt"), "must stay").unwrap();
    assert!(actions.preview_rebase_onto_branch("target").is_err());
    assert!(actions.apply_rebase_preview(&plan).is_err());
    fs::remove_file(actions.root.join("untracked.txt")).unwrap();
    actions
        .repo
        .remote("origin", "https://example.invalid/repo.git")
        .unwrap();
    actions
        .repo
        .reference(
            "refs/remotes/origin/feature/rebase",
            old_head,
            true,
            "fixture",
        )
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/rebase.remote", "origin")
        .unwrap();
    actions
        .repo
        .config()
        .unwrap()
        .set_str("branch.feature/rebase.merge", "refs/heads/feature/rebase")
        .unwrap();
    assert!(actions.preview_rebase_onto_branch("target").is_err());
    assert!(actions.apply_rebase_preview(&plan).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(old_head));
    assert!(actions
        .repo
        .find_reference(&format!("refs/alera/native-rebase-backup/{old_head}"))
        .is_err());
}

#[test]
fn g01_batch_stage_unstage_includes_staged_deletion_and_preserves_worktree() {
    let (_dir, actions) = repo_fixture();
    let root = actions.root().to_path_buf();
    // Commit a second tracked file, so its deletion is a normal Git
    // staged deletion: the path is *absent* from the current index.
    fs::write(root.join("removed.txt"), "remove from disk").unwrap();
    actions.stage_file(Path::new("removed.txt")).unwrap();
    actions.commit("track second file").unwrap();
    let before_head = actions.repo.head().unwrap().target();
    fs::remove_file(root.join("removed.txt")).unwrap();
    fs::write(root.join("a.txt"), "first saved version").unwrap();
    fs::write(root.join("new.txt"), "untracked contents").unwrap();
    let selection = [
        PathBuf::from("a.txt"),
        PathBuf::from("new.txt"),
        PathBuf::from("removed.txt"),
    ];
    assert_eq!(actions.stage_files(&selection).unwrap(), 3);
    assert!(actions
        .repo
        .index()
        .unwrap()
        .get_path(Path::new("removed.txt"), 0)
        .is_none());
    // A later working-tree edit must remain untouched by Unstage.
    fs::write(root.join("a.txt"), "later disk edit").unwrap();
    let staged = crate::git_inspect::GitSnapshot::load(&root)
        .unwrap()
        .visible_rows("");
    assert!(staged
        .iter()
        .any(|row| row.area == crate::git_inspect::GitChangeArea::Staged
            && row.relative == Path::new("removed.txt")
            && row.label == "D"));
    assert!(staged
        .iter()
        .any(|row| row.area == crate::git_inspect::GitChangeArea::Changes
            && row.relative == Path::new("a.txt")));
    assert_eq!(actions.unstage_files(&selection).unwrap(), 3);
    let remaining = crate::git_inspect::GitSnapshot::load(&root)
        .unwrap()
        .visible_rows("");
    assert!(remaining
        .iter()
        .all(|row| row.area != crate::git_inspect::GitChangeArea::Staged));
    assert!(remaining
        .iter()
        .any(|row| row.area == crate::git_inspect::GitChangeArea::Changes
            && row.relative == Path::new("removed.txt")));
    assert!(remaining.iter().any(|row| row.area
        == crate::git_inspect::GitChangeArea::Untracked
        && row.relative == Path::new("new.txt")));
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap(),
        "later disk edit"
    );
    assert_eq!(
        fs::read_to_string(root.join("new.txt")).unwrap(),
        "untracked contents"
    );
    assert!(!root.join("removed.txt").exists());
    assert_eq!(actions.repo.head().unwrap().target(), before_head);
}

#[test]
fn g01_unstage_many_rejects_unstaged_selected_row_without_index_change() {
    let (_dir, actions) = repo_fixture();
    let root = actions.root();
    fs::write(root.join("a.txt"), "staged content").unwrap();
    fs::write(root.join("other.txt"), "not staged").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    let before = actions.repo.index().unwrap().write_tree().unwrap();
    assert!(actions
        .unstage_files(&[PathBuf::from("a.txt"), PathBuf::from("other.txt")])
        .is_err());
    assert_eq!(actions.repo.index().unwrap().write_tree().unwrap(), before);
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap(),
        "staged content"
    );
}
#[test]
fn explicit_stage_unstage_commit_do_not_stage_unrelated_file() {
    let (_dir, actions) = repo_fixture();
    fs::write(actions.root().join("a.txt"), "after").unwrap();
    fs::write(actions.root().join("extra.txt"), "untracked").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    assert!(actions
        .repo
        .index()
        .unwrap()
        .get_path(Path::new("extra.txt"), 0)
        .is_none());
    actions.unstage_file(Path::new("a.txt")).unwrap();
    assert!(actions.commit("empty").is_err());
    actions.stage_file(Path::new("a.txt")).unwrap();
    assert!(!actions.commit("change").unwrap().is_empty());
    assert!(actions
        .repo
        .index()
        .unwrap()
        .get_path(Path::new("extra.txt"), 0)
        .is_none());
}

#[test]
fn g03_initial_commit_then_history_and_preview_in_new_repo() {
    let temp = tempfile::tempdir().unwrap();
    let repo = Repository::init(temp.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    repo.config()
        .unwrap()
        .set_str("user.name", "Git QA")
        .unwrap();
    repo.config()
        .unwrap()
        .set_str("user.email", "qa@example.invalid")
        .unwrap();
    assert!(repo.head().is_err(), "fresh repo must have no HEAD commit");
    let root = dunce::canonicalize(temp.path()).unwrap();
    fs::write(root.join("initial.txt"), "first saved content\n").unwrap();
    fs::write(root.join("unstaged.txt"), "private untracked content\n").unwrap();
    drop(repo);
    let actions = GitActions::open(&root).unwrap();
    assert!(actions.commit("empty initial commit").is_err());
    actions.stage_file(Path::new("initial.txt")).unwrap();
    let new_oid = actions.commit("first Native commit").unwrap();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(head.id().to_string(), new_oid);
    assert_eq!(head.parent_count(), 0);
    assert_eq!(head.message().unwrap(), "first Native commit");
    assert!(head
        .tree()
        .unwrap()
        .get_path(Path::new("initial.txt"))
        .is_ok());
    assert!(head
        .tree()
        .unwrap()
        .get_path(Path::new("unstaged.txt"))
        .is_err());
    let history = crate::git_history::GitHistorySnapshot::load(&root).unwrap();
    assert_eq!(history.commits.len(), 1);
    assert_eq!(history.commits[0].oid, new_oid);
    let preview = crate::git_history::preview_commit(&root, &new_oid).unwrap();
    assert!(preview.contains("first Native commit"), "{preview}");
    assert!(preview.contains("+first saved content"), "{preview}");
    assert_eq!(
        fs::read_to_string(root.join("unstaged.txt")).unwrap(),
        "private untracked content\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("initial.txt")).unwrap(),
        "first saved content\n"
    );
}

#[test]
fn g03_commit_amend_history_readback_preserves_unsaved_disk_changes() {
    let (_temp, actions) = repo_fixture();
    let root = actions.root().to_path_buf();
    fs::write(root.join("a.txt"), "staged version\n").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    fs::write(root.join("a.txt"), "later worktree edit\n").unwrap();
    fs::write(root.join("untracked.txt"), "private not staged\n").unwrap();
    let new_oid = actions.commit("work in progress").unwrap();
    let new_commit = actions
        .repo
        .find_commit(Oid::from_str(&new_oid).unwrap())
        .unwrap();
    assert_eq!(new_commit.parent_count(), 1);
    let blob = new_commit
        .tree()
        .unwrap()
        .get_path(Path::new("a.txt"))
        .unwrap()
        .to_object(&actions.repo)
        .unwrap()
        .peel_to_blob()
        .unwrap();
    assert_eq!(blob.content(), b"staged version\n");
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap(),
        "later worktree edit\n"
    );
    let preview = actions.preview_amend_commit("finished work").unwrap();
    assert_eq!(preview.head_oid, new_oid);
    actions.apply_amend_preview(&preview).unwrap();
    let amended_oid = actions.repo.head().unwrap().target().unwrap();
    assert_ne!(amended_oid.to_string(), new_oid);
    let history = crate::git_history::GitHistorySnapshot::load(&root).unwrap();
    assert_eq!(history.commits[0].oid, amended_oid.to_string());
    assert_eq!(history.commits[0].subject, "finished work");
    let changed = crate::git_history::preview_commit(&root, &amended_oid.to_string()).unwrap();
    assert!(changed.contains("+staged version"), "{changed}");
    assert!(!changed.contains("later worktree edit"));
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap(),
        "later worktree edit\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("untracked.txt")).unwrap(),
        "private not staged\n"
    );
}
#[test]
fn offline_commit_draft_uses_staged_changes_only_and_never_moves_head() {
    let (_dir, actions) = repo_fixture();
    let before = actions.repo.head().unwrap().target();
    assert!(actions.draft_commit_message().is_err());
    fs::write(actions.root.join("a.txt"), "after").unwrap();
    fs::write(actions.root.join("private-untracked.txt"), "SECRET").unwrap();
    assert!(actions.draft_commit_message().is_err());
    actions.stage_file(Path::new("a.txt")).unwrap();
    let draft = actions.draft_commit_message().unwrap();
    assert_eq!(draft.text, "Update a.txt");
    assert_eq!(draft.staged_files, 1);
    assert_eq!(draft.head_oid, before.unwrap().to_string());
    assert!(!draft.text.contains("private"));
    assert_eq!(actions.repo.head().unwrap().target(), before);
    assert_eq!(
        fs::read(actions.root.join("private-untracked.txt")).unwrap(),
        b"SECRET"
    );
    fs::write(actions.root.join("second.txt"), "second").unwrap();
    actions.stage_file(Path::new("second.txt")).unwrap();
    let draft = actions.draft_commit_message().unwrap();
    assert_eq!(draft.text, "Update 2 staged files");
    assert_eq!(draft.staged_files, 2);
    assert_eq!(actions.repo.head().unwrap().target(), before);
}

#[test]
fn offline_commit_draft_distinguishes_added_and_deleted_files() {
    let (_dir, actions) = repo_fixture();
    fs::write(actions.root.join("added.txt"), "new").unwrap();
    actions.stage_file(Path::new("added.txt")).unwrap();
    assert_eq!(
        actions.draft_commit_message().unwrap().text,
        "Add added.txt"
    );
    actions.unstage_file(Path::new("added.txt")).unwrap();
    fs::remove_file(actions.root.join("a.txt")).unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    assert_eq!(actions.draft_commit_message().unwrap().text, "Remove a.txt");
}

#[test]
fn trash_preview_is_read_only_and_rejects_staged_symlink_and_stale_data() {
    let (_dir, actions) = repo_fixture();
    let root = actions.root();
    fs::write(root.join("new-note.txt"), "private untracked data").unwrap();
    let plan = actions
        .preview_untracked_trash(&[PathBuf::from("new-note.txt")])
        .unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].size, "private untracked data".len() as u64);
    assert_eq!(
        fs::read_to_string(root.join("new-note.txt")).unwrap(),
        "private untracked data"
    );
    assert!(actions
        .preview_untracked_trash(&[PathBuf::from("a.txt")])
        .is_err());
    assert!(actions
        .preview_untracked_trash(&[PathBuf::from("../escape")])
        .is_err());
    assert!(actions
        .preview_untracked_trash(&[PathBuf::from("missing.txt")])
        .is_err());
    fs::write(root.join("new-note.txt"), "changed after preview").unwrap();
    assert!(actions.apply_untracked_trash(&plan).is_err());
    assert_eq!(
        fs::read_to_string(root.join("new-note.txt")).unwrap(),
        "changed after preview"
    );
    actions.stage_file(Path::new("new-note.txt")).unwrap();
    assert!(actions
        .preview_untracked_trash(&[PathBuf::from("new-note.txt")])
        .is_err());
    assert!(actions.apply_untracked_trash(&plan).is_err());
    assert!(root.join("new-note.txt").exists());
}

#[test]
fn trash_preview_rejects_invalid_batch_without_touching_other_files() {
    let (_dir, actions) = repo_fixture();
    fs::write(actions.root().join("valid.txt"), "keep").unwrap();
    let result =
        actions.preview_untracked_trash(&[PathBuf::from("valid.txt"), PathBuf::from("a.txt")]);
    assert!(result.is_err());
    assert_eq!(
        fs::read_to_string(actions.root().join("valid.txt")).unwrap(),
        "keep"
    );
    assert!(actions
        .repo
        .index()
        .unwrap()
        .get_path(Path::new("valid.txt"), 0)
        .is_none());
}

#[test]
fn discard_restores_only_unstaged_tracked_files_and_preserves_index() {
    let (_dir, actions) = repo_fixture();
    let root = actions.root();
    // A file can have BOTH staged and unstaged changes. The discard must
    // retain the staged snapshot rather than resetting to HEAD.
    fs::write(root.join("a.txt"), "staged version").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    fs::write(root.join("a.txt"), "unstaged version").unwrap();
    fs::write(root.join("untracked.txt"), "do not touch").unwrap();
    let staged = actions
        .repo
        .index()
        .unwrap()
        .get_path(Path::new("a.txt"), 0)
        .unwrap()
        .id;
    assert_eq!(
        actions
            .discard_unstaged_tracked(&[PathBuf::from("a.txt")])
            .unwrap(),
        1
    );
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap(),
        "staged version"
    );
    assert_eq!(
        fs::read_to_string(root.join("untracked.txt")).unwrap(),
        "do not touch"
    );
    assert_eq!(
        actions
            .repo
            .index()
            .unwrap()
            .get_path(Path::new("a.txt"), 0)
            .unwrap()
            .id,
        staged
    );
    assert!(actions
        .repo
        .status_file(Path::new("a.txt"))
        .unwrap()
        .contains(git2::Status::INDEX_MODIFIED));
    assert!(!actions
        .repo
        .status_file(Path::new("a.txt"))
        .unwrap()
        .contains(git2::Status::WT_MODIFIED));
}

#[test]
fn discard_preflight_rejects_entire_batch_on_invalid_target() {
    let (_dir, actions) = repo_fixture();
    let root = actions.root();
    fs::write(root.join("a.txt"), "keep this unstaged edit").unwrap();
    fs::write(root.join("untracked.txt"), "private new file").unwrap();
    for bad in ["untracked.txt", "../outside", ".git/config"] {
        assert!(
            actions
                .discard_unstaged_tracked(&[PathBuf::from("a.txt"), PathBuf::from(bad)])
                .is_err(),
            "{bad}"
        );
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "keep this unstaged edit"
        );
        assert_eq!(
            fs::read_to_string(root.join("untracked.txt")).unwrap(),
            "private new file"
        );
    }
    assert!(actions
        .discard_unstaged_tracked(&[PathBuf::from("a.txt")])
        .is_ok());
    assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "before");
}

#[test]
fn batch_staging_validates_all_paths_before_writing_index() {
    let (_dir, actions) = repo_fixture();
    fs::write(actions.root().join("a.txt"), "changed").unwrap();
    fs::write(actions.root().join("new.txt"), "new").unwrap();
    assert!(actions
        .stage_files(&[PathBuf::from("a.txt"), PathBuf::from("../outside")])
        .is_err());
    let index = actions.repo.index().unwrap();
    let initial = index.get_path(Path::new("a.txt"), 0).unwrap().id;
    let head = actions.repo.head().unwrap().peel_to_tree().unwrap();
    assert_eq!(initial, head.get_path(Path::new("a.txt")).unwrap().id());
    drop(index);
    assert_eq!(
        actions
            .stage_files(&[
                PathBuf::from("a.txt"),
                PathBuf::from("new.txt"),
                PathBuf::from("a.txt")
            ])
            .unwrap(),
        2
    );
    let index = actions.repo.index().unwrap();
    assert!(index.get_path(Path::new("new.txt"), 0).is_some());
    drop(index);
    assert_eq!(
        actions
            .unstage_files(&[PathBuf::from("a.txt"), PathBuf::from("new.txt")])
            .unwrap(),
        2
    );
    assert!(actions
        .repo
        .index()
        .unwrap()
        .get_path(Path::new("new.txt"), 0)
        .is_none());
    assert_eq!(
        fs::read_to_string(actions.root().join("a.txt")).unwrap(),
        "changed"
    );
    assert_eq!(
        fs::read_to_string(actions.root().join("new.txt")).unwrap(),
        "new"
    );
}

#[test]
fn traversal_git_internals_and_wrong_workspace_are_refused() {
    let (_dir, actions) = repo_fixture();
    for path in [
        "../a.txt",
        ".git/config",
        "missing-file",
        "extra/../../a.txt",
    ] {
        assert!(actions.stage_file(Path::new(path)).is_err(), "{path}");
    }
    let child = actions.root().join("child");
    fs::create_dir(&child).unwrap();
    assert!(GitActions::open(&child).is_err());
    assert!(actions.switch_branch("missing").is_err());
    assert!(actions.commit(" ").is_err());
}

#[test]
fn amend_requires_exact_head_index_and_replaces_only_local_commit() {
    let (_dir, actions) = repo_fixture();
    let old = actions.repo.head().unwrap().target().unwrap();
    let path = actions.root().join("a.txt");
    fs::write(&path, "amended content").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    let preview = actions
        .preview_amend_commit("replace commit message")
        .unwrap();
    assert_eq!(preview.head_oid, old.to_string());
    assert!(preview.staged_changes);
    assert_eq!(actions.repo.head().unwrap().target(), Some(old));
    let message = actions.apply_amend_preview(&preview).unwrap();
    assert!(message.contains("Amended"));
    let new_oid = actions.repo.head().unwrap().target().unwrap();
    assert_ne!(new_oid, old);
    assert_eq!(
        actions
            .repo
            .find_commit(new_oid)
            .unwrap()
            .message()
            .unwrap(),
        "replace commit message"
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "amended content");
    assert!(actions.repo.statuses(None).unwrap().is_empty());
    assert!(actions.apply_amend_preview(&preview).is_err());
}

#[test]
fn amend_refuses_stale_index_and_no_op() {
    let (_dir, actions) = repo_fixture();
    let original = actions
        .repo
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .message()
        .unwrap()
        .to_owned();
    assert!(actions.preview_amend_commit(&original).is_err());
    assert!(actions.preview_amend_commit("").is_err());
    let preview = actions.preview_amend_commit("message-only amend").unwrap();
    assert!(!preview.staged_changes);
    fs::write(actions.root().join("a.txt"), "changed after preview").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    assert!(actions.apply_amend_preview(&preview).is_err());
    assert_eq!(
        actions.repo.head().unwrap().target().unwrap().to_string(),
        preview.head_oid
    );
}

#[test]
fn root_commit_cherry_pick_and_revert_are_reviewed_against_empty_parent_tree() {
    let (_dir, actions) = repo_fixture();
    let repo = &actions.repo;
    let original = repo.head().unwrap().target().unwrap();
    let original_index = repo.index().unwrap().write_tree().unwrap();
    let sig = Signature::now("Root Tester", "root@example.invalid").unwrap();
    let mut builder = repo.treebuilder(None).unwrap();
    builder.insert("root-only.txt", repo.blob(b"root content\n").unwrap(), 0o100644).unwrap();
    let tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let source = repo.commit(Some("refs/heads/independent-root"), &sig, &sig, "independent root", &tree, &[]).unwrap();
    let sha = source.to_string();

    for kind in [GitCommitApplyKind::CherryPick, GitCommitApplyKind::Revert] {
        assert!(actions.preview_commit_apply_with_mainline(&sha, kind, 1).is_err());
    }
    let cherry = actions.preview_commit_apply(&sha, GitCommitApplyKind::CherryPick).unwrap();
    assert_eq!(cherry.mainline, 0);
    assert_eq!(cherry.changed_paths, vec!["root-only.txt"]);
    assert_eq!(repo.head().unwrap().target(), Some(original));
    assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_index);
    assert!(!actions.root().join("root-only.txt").exists());
    assert!(repo.statuses(None).unwrap().is_empty());
    actions.apply_commit_preview(&cherry).unwrap();
    assert_eq!(fs::read_to_string(actions.root().join("root-only.txt")).unwrap(), "root content\n");
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "before");
    assert!(actions.apply_commit_preview(&cherry).is_err());

    let picked = repo.head().unwrap().target().unwrap();
    let revert = actions.preview_commit_apply(&sha, GitCommitApplyKind::Revert).unwrap();
    assert_eq!(revert.changed_paths, vec!["root-only.txt"]);
    assert_eq!(repo.head().unwrap().target(), Some(picked));
    assert!(actions.root().join("root-only.txt").exists());
    actions.apply_commit_preview(&revert).unwrap();
    assert!(!actions.root().join("root-only.txt").exists());
    assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_index);
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "before");
    assert!(repo.statuses(None).unwrap().is_empty());
    assert_eq!(repo.find_reference("refs/heads/independent-root").unwrap().target(), Some(source));
}

#[test]
fn octopus_merge_uses_exact_selected_parent_and_rejects_invalid_mainline() {
    let (_dir, actions) = repo_fixture();
    let repo = &actions.repo;
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let base_tree = base.tree().unwrap();
    let sig = Signature::now("Octopus Tester", "octopus@example.invalid").unwrap();
    let mut parents = Vec::new();
    let mut combined = repo.treebuilder(Some(&base_tree)).unwrap();
    for i in 1..=3 {
        let filename = format!("parent-{i}.txt");
        let blob = repo.blob(format!("from parent {i}\n").as_bytes()).unwrap();
        let mut builder = repo.treebuilder(Some(&base_tree)).unwrap();
        builder.insert(&filename, blob, 0o100644).unwrap();
        combined.insert(&filename, blob, 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let oid = repo.commit(Some(&format!("refs/heads/parent-{i}")), &sig, &sig, &format!("parent {i}"), &tree, &[&base]).unwrap();
        parents.push(repo.find_commit(oid).unwrap());
    }
    let combined_tree = repo.find_tree(combined.write().unwrap()).unwrap();
    let merge = repo.commit(Some("refs/heads/octopus"), &sig, &sig, "three parent merge", &combined_tree, &[&parents[0], &parents[1], &parents[2]]).unwrap();
    actions.switch_branch("parent-3").unwrap();
    let current = parents[2].id();
    let original_tree = parents[2].tree_id();
    let sha = merge.to_string();

    for mainline in [0, 4, u32::MAX] {
        for kind in [GitCommitApplyKind::CherryPick, GitCommitApplyKind::Revert] {
            assert!(actions.preview_commit_apply_with_mainline(&sha, kind, mainline).is_err());
        }
    }
    let preview = actions.preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::CherryPick, 3).unwrap();
    assert_eq!(preview.mainline, 3);
    assert_eq!(preview.changed_paths, vec!["parent-1.txt", "parent-2.txt"]);
    assert_eq!(repo.head().unwrap().target(), Some(current));
    assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_tree);
    assert!(!actions.root().join("parent-1.txt").exists());
    assert!(!actions.root().join("parent-2.txt").exists());
    actions.apply_commit_preview(&preview).unwrap();
    for i in 1..=3 {
        assert_eq!(fs::read_to_string(actions.root().join(format!("parent-{i}.txt"))).unwrap(), format!("from parent {i}\n"));
    }
    assert!(actions.apply_commit_preview(&preview).is_err());

    let revert = actions.preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::Revert, 3).unwrap();
    assert_eq!(revert.changed_paths, vec!["parent-1.txt", "parent-2.txt"]);
    actions.apply_commit_preview(&revert).unwrap();
    assert!(!actions.root().join("parent-1.txt").exists());
    assert!(!actions.root().join("parent-2.txt").exists());
    assert_eq!(fs::read_to_string(actions.root().join("parent-3.txt")).unwrap(), "from parent 3\n");
    assert_eq!(repo.index().unwrap().write_tree().unwrap(), original_tree);
    assert!(repo.statuses(None).unwrap().is_empty());
    assert_eq!(repo.find_reference("refs/heads/octopus").unwrap().target(), Some(merge));
}

#[test]
fn two_parent_merge_requires_explicit_mainline_and_keeps_head_untouched_during_preview() {
    let (_dir, actions) = repo_fixture();
    let repo = &actions.repo;
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let original = base.id();
    let sig = git2::Signature::now("Merge Tester", "merge@example.invalid").unwrap();
    let base_tree = base.tree().unwrap();
    let mut builder = repo.treebuilder(Some(&base_tree)).unwrap();
    let topic_blob = repo.blob(b"topic data\n").unwrap();
    builder
        .insert("topic-file.txt", topic_blob, 0o100644)
        .unwrap();
    let topic_tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let topic_oid = repo
        .commit(
            Some("refs/heads/topic"),
            &sig,
            &sig,
            "topic",
            &topic_tree,
            &[&base],
        )
        .unwrap();
    let topic = repo.find_commit(topic_oid).unwrap();
    let merge_oid = repo
        .commit(
            Some("refs/heads/merge-source"),
            &sig,
            &sig,
            "merge topic",
            &topic_tree,
            &[&base, &topic],
        )
        .unwrap();
    let sha = merge_oid.to_string();
    assert!(actions
        .preview_commit_apply(&sha, GitCommitApplyKind::CherryPick)
        .is_err());
    assert!(actions
        .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::CherryPick, 3)
        .is_err());
    assert!(actions
        .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::Revert, 0)
        .is_err());
    let preview = actions
        .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::CherryPick, 1)
        .unwrap();
    assert_eq!(preview.mainline, 1);
    assert_eq!(repo.head().unwrap().target(), Some(original));
    assert!(!actions.root().join("topic-file.txt").exists());
    assert!(actions.apply_commit_preview(&preview).is_ok());
    assert_eq!(
        fs::read_to_string(actions.root().join("topic-file.txt")).unwrap(),
        "topic data\n"
    );
    let revert = actions
        .preview_commit_apply_with_mainline(&sha, GitCommitApplyKind::Revert, 1)
        .unwrap();
    assert_eq!(revert.mainline, 1);
    assert!(actions.apply_commit_preview(&revert).is_ok());
    assert!(!actions.root().join("topic-file.txt").exists());
    assert!(repo.statuses(None).unwrap().is_empty());
}

#[test]
fn commit_apply_preview_and_confirm_cherry_pick_and_revert() {
    let (_dir, actions) = repo_fixture();
    let base = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    let old_branch = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    actions
        .repo
        .branch("topic", &actions.repo.find_commit(base).unwrap(), false)
        .unwrap();
    actions.switch_branch("topic").unwrap();
    fs::write(actions.root().join("topic.txt"), "topic content\n").unwrap();
    actions.stage_file(Path::new("topic.txt")).unwrap();
    let topic_commit = actions.commit("topic change").unwrap();
    actions.switch_branch(&old_branch).unwrap();
    let initial = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    let cherry = actions
        .preview_commit_apply(&topic_commit, GitCommitApplyKind::CherryPick)
        .unwrap();
    assert_eq!(cherry.current_oid, initial.to_string());
    assert!(cherry.changed_paths.iter().any(|path| path == "topic.txt"));
    assert!(!actions.root().join("topic.txt").exists());
    assert_eq!(actions.repo.head().unwrap().target(), Some(initial));
    actions.apply_commit_preview(&cherry).unwrap();
    let cherry_oid = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    assert_ne!(cherry_oid, initial);
    assert_eq!(
        fs::read_to_string(actions.root().join("topic.txt")).unwrap(),
        "topic content\n"
    );
    let revert = actions
        .preview_commit_apply(&cherry_oid.to_string(), GitCommitApplyKind::Revert)
        .unwrap();
    assert_eq!(actions.repo.head().unwrap().target(), Some(cherry_oid));
    actions.apply_commit_preview(&revert).unwrap();
    assert!(!actions.root().join("topic.txt").exists());
    assert_ne!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        cherry_oid
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn commit_apply_conflicts_and_stale_preview_never_overwrite_user_work() {
    let (_dir, actions) = repo_fixture();
    let current_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
    actions.repo.branch("conflicting", &head, false).unwrap();
    drop(head);
    actions.switch_branch("conflicting").unwrap();
    fs::write(actions.root().join("a.txt"), "theirs").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    let conflicting = actions.commit("theirs").unwrap();
    actions.switch_branch(&current_name).unwrap();
    fs::write(actions.root().join("a.txt"), "ours").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    actions.commit("ours").unwrap();
    let before_head = actions.repo.head().unwrap().target().unwrap();
    assert!(actions
        .preview_commit_apply(&conflicting, GitCommitApplyKind::CherryPick)
        .is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(before_head));
    assert_eq!(
        fs::read_to_string(actions.root().join("a.txt")).unwrap(),
        "ours"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());

    let commit = actions.repo.find_commit(before_head).unwrap();
    actions.repo.branch("separate", &commit, false).unwrap();
    drop(commit);
    actions.switch_branch("separate").unwrap();
    fs::write(actions.root().join("extra.txt"), "extra").unwrap();
    actions.stage_file(Path::new("extra.txt")).unwrap();
    let extra = actions.commit("extra").unwrap();
    actions.switch_branch(&current_name).unwrap();
    let stale = actions
        .preview_commit_apply(&extra, GitCommitApplyKind::CherryPick)
        .unwrap();
    fs::write(actions.root().join("a.txt"), "changed again").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    actions.commit("advance current").unwrap();
    let advanced = actions.repo.head().unwrap().target().unwrap();
    assert!(actions.apply_commit_preview(&stale).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(advanced));
    assert!(!actions.root().join("extra.txt").exists());
    assert_eq!(
        fs::read_to_string(actions.root().join("a.txt")).unwrap(),
        "changed again"
    );
}

#[test]
fn commit_apply_refuses_dirty_stale_and_invalid_preview() {
    let (_dir, actions) = repo_fixture();
    let base = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    assert!(actions
        .preview_commit_apply(&base.to_string(), GitCommitApplyKind::CherryPick)
        .is_err());
    assert!(actions
        .preview_commit_apply("abc", GitCommitApplyKind::Revert)
        .is_err());
    fs::write(actions.root().join("untracked.txt"), "private").unwrap();
    assert!(actions
        .preview_commit_apply(&base.to_string(), GitCommitApplyKind::Revert)
        .is_err());
    assert!(fs::read_to_string(actions.root().join("untracked.txt")).is_ok());
}

#[test]
fn create_ref_at_commit_does_not_move_head_or_working_files() {
    let (_dir, actions) = repo_fixture();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    let original = fs::read(actions.root().join("a.txt")).unwrap();
    let sha = head.to_string();
    let branch = actions
        .create_ref_at_commit(GitCommitRefKind::LocalBranch, &sha, "from-graph/topic")
        .unwrap();
    assert!(branch.contains("local branch"));
    assert_eq!(
        actions
            .repo
            .find_reference("refs/heads/from-graph/topic")
            .unwrap()
            .target(),
        Some(head)
    );
    let tag = actions
        .create_ref_at_commit(GitCommitRefKind::LightweightTag, &sha, "v1.0.0")
        .unwrap();
    assert!(tag.contains("lightweight tag"));
    assert_eq!(
        actions
            .repo
            .find_reference("refs/tags/v1.0.0")
            .unwrap()
            .target(),
        Some(head)
    );
    assert_eq!(actions.repo.head().unwrap().target(), Some(head));
    assert_eq!(fs::read(actions.root().join("a.txt")).unwrap(), original);
}

#[test]
fn create_ref_at_commit_refuses_existing_unsafe_or_noncommit_target() {
    let (_dir, actions) = repo_fixture();
    let oid = actions.repo.head().unwrap().target().unwrap().to_string();
    actions
        .create_ref_at_commit(GitCommitRefKind::LocalBranch, &oid, "created")
        .unwrap();
    for kind in [
        GitCommitRefKind::LocalBranch,
        GitCommitRefKind::LightweightTag,
    ] {
        for name in [
            "",
            "../escape",
            "evil..branch",
            "-option",
            "bad name",
            "refs/heads/a.lock",
            "a//b",
        ] {
            assert!(
                actions.create_ref_at_commit(kind, &oid, name).is_err(),
                "{name}"
            );
        }
    }
    assert!(actions
        .create_ref_at_commit(GitCommitRefKind::LocalBranch, &oid, "created")
        .is_err());
    assert!(actions
        .create_ref_at_commit(GitCommitRefKind::LightweightTag, &oid, "v0")
        .is_ok());
    assert!(actions
        .create_ref_at_commit(GitCommitRefKind::LightweightTag, &oid, "v0")
        .is_err());
    assert!(actions
        .create_ref_at_commit(GitCommitRefKind::LocalBranch, "0123", "new")
        .is_err());
    assert!(actions
        .create_ref_at_commit(GitCommitRefKind::LightweightTag, &"0".repeat(40), "new")
        .is_err());
}

#[test]
fn inactive_branch_rename_preserves_worktree_head_and_does_not_overwrite() {
    let (_dir, actions) = repo_fixture();
    let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let head_id = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    let head_commit = actions.repo.find_commit(head_id).unwrap();
    actions.repo.branch("source", &head_commit, false).unwrap();
    actions
        .repo
        .branch("existing", &head_commit, false)
        .unwrap();
    assert!(actions
        .rename_inactive_branch("source", "existing")
        .is_err());
    assert!(actions
        .rename_inactive_branch("source", "../traversal")
        .is_err());
    assert!(actions
        .rename_inactive_branch(&current, "renamed-current")
        .is_err());
    assert!(actions
        .repo
        .find_branch("source", BranchType::Local)
        .is_ok());
    assert!(actions
        .rename_inactive_branch("source", "renamed-source")
        .is_ok());
    assert!(actions
        .repo
        .find_branch("source", BranchType::Local)
        .is_err());
    assert!(actions
        .repo
        .find_branch("renamed-source", BranchType::Local)
        .is_ok());
    assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        head_id
    );
}

#[test]
fn current_branch_rename_preserves_head_and_refuses_other_worktree_ownership() {
    let (_dir, actions) = repo_fixture();
    let prior = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let oid = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    assert!(actions
        .rename_owned_branch("not-current", "renamed")
        .is_err());
    assert!(actions.rename_owned_branch(&prior, "../unsafe").is_err());
    assert!(actions
        .rename_owned_branch(&prior, "renamed-current")
        .is_ok());
    assert_eq!(
        actions.repo.head().unwrap().shorthand().unwrap(),
        "renamed-current"
    );
    assert_eq!(actions.repo.head().unwrap().target(), Some(oid));
    assert!(actions.repo.find_branch(&prior, BranchType::Local).is_err());
    assert!(actions.rename_owned_branch(&prior, "again").is_err());
    assert_eq!(
        fs::read_to_string(actions.root().join("a.txt")).unwrap(),
        "before"
    );
}

#[test]
fn linked_worktree_branch_rename_only_from_owning_checkout() {
    let (_dir, actions) = repo_fixture();
    let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
    let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let original = actions.repo.head().unwrap().target();
    let linked = manager.create("linked-owned").unwrap();
    assert!(actions
        .rename_owned_branch("linked-owned", "not-allowed")
        .is_err());
    let owner = GitActions::open(&linked).unwrap();
    assert!(owner
        .rename_owned_branch("linked-owned", "linked-renamed")
        .is_ok());
    assert_eq!(
        owner.repo.head().unwrap().shorthand().unwrap(),
        "linked-renamed"
    );
    assert!(actions
        .repo
        .find_branch("linked-renamed", BranchType::Local)
        .is_ok());
    assert!(actions
        .repo
        .find_branch("linked-owned", BranchType::Local)
        .is_err());
    assert_eq!(actions.repo.head().unwrap().target(), original);
    assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
    assert!(
        manager
            .list()
            .unwrap()
            .iter()
            .any(|entry| entry.path == linked
                && entry.branch.as_deref() == Some("linked-renamed"))
    );
    drop(owner);
    manager.remove(&linked, true).unwrap();
}

#[test]
fn branch_rename_refuses_linked_worktree_owner() {
    let (_dir, actions) = repo_fixture();
    let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
    let linked = manager.create("owned").unwrap();
    assert!(actions.rename_inactive_branch("owned", "renamed").is_err());
    assert!(linked.exists());
    assert!(actions.repo.find_branch("owned", BranchType::Local).is_ok());
    manager.remove(&linked, true).unwrap();
}


/// Create a real remote branch without touching local HEAD/index/worktree.
fn graph_remote_commit(actions: &GitActions, parent: Oid, content: &str) -> Oid {
    let parent = actions.repo.find_commit(parent).unwrap();
    let parent_tree = parent.tree().unwrap();
    let blob = actions.repo.blob(content.as_bytes()).unwrap();
    let mut builder = actions.repo.treebuilder(Some(&parent_tree)).unwrap();
    builder.insert("a.txt", blob, 0o100644).unwrap();
    let tree = actions.repo.find_tree(builder.write().unwrap()).unwrap();
    let sig = Signature::now("Graph remote test", "fixture@example.invalid").unwrap();
    actions.repo.commit(None, &sig, &sig, content, &tree, &[&parent]).unwrap()
}

fn graph_push_remote_tip(actions: &GitActions, branch: &str, oid: Oid) {
    let refspec = format!("{oid}:refs/heads/{branch}");
    git_in_dir(actions.root(), &["push", "--no-follow-tags", "--", "origin", &refspec]).unwrap();
    let fetch = format!("refs/heads/{branch}:refs/remotes/origin/{branch}");
    git_in_dir(actions.root(), &["fetch", "--no-tags", "--", "origin", &fetch]).unwrap();
}

#[test]
fn graph_remote_checkout_uses_reviewed_commit_and_configures_upstream() {
    let (_work, _remote, actions, current) = bare_remote_fixture();
    let original = actions.repo.head().unwrap().target().unwrap();
    let target = graph_remote_commit(&actions, original, "remote checkout contents");
    let name = "feature/remote-checkout";
    graph_push_remote_tip(&actions, name, target);
    let reference = format!("refs/remotes/origin/{name}");
    let action = GitGraphRefMutation::CheckoutRemoteBranch { current_branch: current.clone(), current_oid: original.to_string() };
    assert!(!action.is_worktree_independent());
    let index = fs::read(actions.repo.path().join("index")).unwrap();
    let original_file = fs::read(actions.root().join("a.txt")).unwrap();
    fs::write(actions.root().join("a.txt"), "dirty working file").unwrap();
    assert!(actions.apply_graph_ref_mutation(&reference, &target.to_string(), &action).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(original));
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "dirty working file");
    fs::write(actions.root().join("a.txt"), original_file).unwrap();
    assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &action).is_err());
    actions.apply_graph_ref_mutation(&reference, &target.to_string(), &action).unwrap();
    assert_eq!(actions.repo.head().unwrap().shorthand().ok(), Some(name));
    assert_eq!(actions.repo.head().unwrap().target(), Some(target));
    assert_eq!(actions.repo.find_branch(name, BranchType::Local).unwrap().upstream().unwrap().get().name().ok(), Some(reference.as_str()));
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "remote checkout contents");
    git_in_dir(actions.root(), &["checkout", &current]).unwrap();
    assert!(actions.apply_graph_ref_mutation(&reference, &target.to_string(), &action).is_err(), "must never overwrite existing local branch");
    assert_eq!(actions.repo.head().unwrap().target(), Some(original));
}

#[test]
fn graph_current_pull_fetches_and_fast_forwards_only_reviewed_checked_out_branch() {
    let (work, _remote, actions, current) = bare_remote_fixture();
    let original = actions.repo.head().unwrap().target().unwrap();
    let reference = format!("refs/heads/{current}");
    let tracking = format!("refs/remotes/origin/{current}");
    let incoming = graph_remote_commit(&actions, original, "current pull incoming");
    let refspec = format!("{incoming}:{reference}");
    git_in_dir(actions.root(), &["push", "--no-follow-tags", "--", "origin", &refspec]).unwrap();
    actions.repo.reference(&tracking, original, true, "stale upstream fixture").unwrap();
    let mutation = GitGraphRefMutation::PullCurrentBranch;
    assert!(!mutation.is_worktree_independent());
    let index_before = fs::read(actions.repo.path().join("index")).unwrap();
    let file_before = fs::read(work.path().join("a.txt")).unwrap();
    fs::write(work.path().join("untracked.txt"), "keep me").unwrap();
    assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).is_err());
    assert_eq!(actions.repo.find_reference(&tracking).unwrap().target(), Some(original));
    assert_eq!(actions.repo.head().unwrap().target(), Some(original));
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index_before);
    assert_eq!(fs::read(work.path().join("a.txt")).unwrap(), file_before);
    assert_eq!(fs::read_to_string(work.path().join("untracked.txt")).unwrap(), "keep me");
    fs::remove_file(work.path().join("untracked.txt")).unwrap();

    actions.repo.branch("other", &actions.repo.find_commit(original).unwrap(), false).unwrap();
    actions.repo.set_head("refs/heads/other").unwrap();
    assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).is_err());
    assert_eq!(actions.repo.head().unwrap().name().ok(), Some("refs/heads/other"));
    actions.repo.set_head(&reference).unwrap();
    assert!(actions.apply_graph_ref_mutation(&reference, &incoming.to_string(), &mutation).is_err());

    let result = actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).unwrap();
    assert!(result.contains("fast-forward only"));
    assert_eq!(actions.repo.head().unwrap().name().ok(), Some(reference.as_str()));
    assert_eq!(actions.repo.head().unwrap().target(), Some(incoming));
    assert_eq!(fs::read_to_string(work.path().join("a.txt")).unwrap(), "current pull incoming");
    assert!(actions.repo.statuses(None).unwrap().is_empty());
    assert!(actions.apply_graph_ref_mutation(&reference, &original.to_string(), &mutation).is_err());
    assert!(actions.apply_graph_ref_mutation(&reference, &incoming.to_string(), &mutation).unwrap().contains("already up to date"));
}

#[test]
fn graph_current_pull_rejects_divergence_and_preserves_local_files() {
    let (work, _remote, actions, current) = bare_remote_fixture();
    let original = actions.repo.head().unwrap().target().unwrap();
    let incoming = graph_remote_commit(&actions, original, "remote divergent contents");
    graph_push_remote_tip(&actions, &current, incoming);
    let local = fixture_commit(&actions, "a.txt", "local divergent contents", "local divergence");
    let reference = format!("refs/heads/{current}");
    let index = fs::read(actions.repo.path().join("index")).unwrap();
    let result = actions.apply_graph_ref_mutation(&reference, &local.to_string(), &GitGraphRefMutation::PullCurrentBranch);
    assert!(result.unwrap_err().contains("diverged"));
    assert_eq!(actions.repo.head().unwrap().target(), Some(local));
    assert_eq!(fs::read(work.path().join("a.txt")).unwrap(), b"local divergent contents");
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn graph_remote_pull_rejects_stale_remote_and_head_before_fast_forward() {
    let (_work, _remote, actions, current) = bare_remote_fixture();
    let original = actions.repo.head().unwrap().target().unwrap();
    let old = graph_remote_commit(&actions, original, "reviewed incoming");
    graph_push_remote_tip(&actions, "topic-pull", old);
    let new = graph_remote_commit(&actions, old, "new remote tip");
    graph_push_remote_tip(&actions, "topic-pull", new);
    let reference = "refs/remotes/origin/topic-pull";
    actions.repo.reference(reference, old, true, "stale tracking fixture").unwrap();
    let action = GitGraphRefMutation::PullRemoteBranch { current_branch: current.clone(), current_oid: original.to_string() };
    assert!(!action.is_worktree_independent());
    let index = fs::read(actions.repo.path().join("index")).unwrap();
    let original_file = fs::read(actions.root().join("a.txt")).unwrap();
    assert!(actions.apply_graph_ref_mutation(reference, &old.to_string(), &action).is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(original));
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read(actions.root().join("a.txt")).unwrap(), original_file);
    assert_eq!(actions.repo.find_reference(reference).unwrap().target(), Some(new));
    fs::write(actions.root().join("untracked.txt"), "must keep").unwrap();
    assert!(actions.apply_graph_ref_mutation(reference, &new.to_string(), &action).is_err());
    fs::remove_file(actions.root().join("untracked.txt")).unwrap();
    actions.apply_graph_ref_mutation(reference, &new.to_string(), &action).unwrap();
    assert_eq!(actions.repo.head().unwrap().shorthand().ok(), Some(current.as_str()));
    assert_eq!(actions.repo.head().unwrap().target(), Some(new));
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "new remote tip");
    assert!(actions.apply_graph_ref_mutation(reference, &new.to_string(), &action).is_err(), "reviewed HEAD changed");
    assert_eq!(actions.repo.find_branch(&current, BranchType::Local).unwrap().upstream().unwrap().get().name().ok(), Some(format!("refs/remotes/origin/{current}").as_str()), "pull selected branch must not replace current upstream");
}

#[test]
fn graph_remote_delete_leases_exact_tip_and_protects_default_unmerged_and_live_upstream() {
    let (_work, remote, actions, current) = bare_remote_fixture();
    let head = actions.repo.head().unwrap().target().unwrap();
    let bare = Repository::open_bare(remote.path()).unwrap();
    let action = GitGraphRefMutation::DeleteRemoteBranch { current_branch: current.clone(), current_oid: head.to_string() };
    assert!(action.is_worktree_independent());
    let index = fs::read(actions.repo.path().join("index")).unwrap();
    fs::write(actions.root().join("a.txt"), "dirty but keep").unwrap();
    for branch in ["merged-topic", "moved-topic", "special-default", "trunk", "checked-upstream", "unmerged-topic"] {
        graph_push_remote_tip(&actions, branch, head);
    }
    // The remote default may have an arbitrary branch name.
    bare.set_head("refs/heads/special-default").unwrap();
    assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/special-default", &head.to_string(), &action).is_err());
    bare.set_head(&format!("refs/heads/{current}")).unwrap();
    assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/trunk", &head.to_string(), &action).is_err());
    git_in_dir(actions.root(), &["branch", "--set-upstream-to=refs/remotes/origin/checked-upstream", "--", &current]).unwrap();
    assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/checked-upstream", &head.to_string(), &action).is_err());
    git_in_dir(actions.root(), &["branch", &format!("--set-upstream-to=refs/remotes/origin/{current}"), "--", &current]).unwrap();

    let next = graph_remote_commit(&actions, head, "unmerged remote work");
    graph_push_remote_tip(&actions, "unmerged-topic", next);
    assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/unmerged-topic", &next.to_string(), &action).is_err());
    graph_push_remote_tip(&actions, "moved-topic", next);
    actions.repo.reference("refs/remotes/origin/moved-topic", head, true, "stale tracking fixture").unwrap();
    assert!(actions.apply_graph_ref_mutation("refs/remotes/origin/moved-topic", &head.to_string(), &action).is_err(), "server-side lease must reject concurrent move");
    assert_eq!(bare.find_reference("refs/heads/moved-topic").unwrap().target(), Some(next));

    actions.repo.branch("merged-topic", &actions.repo.find_commit(head).unwrap(), false).unwrap();
    actions.apply_graph_ref_mutation("refs/remotes/origin/merged-topic", &head.to_string(), &action).unwrap();
    assert!(bare.find_reference("refs/heads/merged-topic").is_err());
    assert!(actions.repo.find_reference("refs/remotes/origin/merged-topic").is_err());
    assert_eq!(actions.repo.find_reference("refs/heads/merged-topic").unwrap().target(), Some(head));
    for branch in ["special-default", "trunk", "checked-upstream", "unmerged-topic"] {
        assert!(bare.find_reference(&format!("refs/heads/{branch}")).is_ok());
    }
    assert_eq!(actions.repo.head().unwrap().target(), Some(head));
    assert_eq!(fs::read(actions.repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "dirty but keep");
}

#[test]
fn graph_tag_mutations_review_exact_annotated_object_and_never_force_or_follow_tags() {
    let (_work, remote, actions, _) = bare_remote_fixture();
    let repo = &actions.repo;
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let sig = Signature::now("Test", "test@example.invalid").unwrap();
    let tag = repo.tag("release/v1", head.as_object(), &sig, "reviewed release", false).unwrap();
    let unrelated = repo.tag("unrelated", head.as_object(), &sig, "do not publish", false).unwrap();
    repo.config().unwrap().set_bool("push.followTags", true).unwrap();
    let graph = crate::git_history::GitHistorySnapshot::load(actions.root()).unwrap();
    let loaded = graph.tags.iter().find(|tag| tag.name == "release/v1").unwrap();
    assert_eq!(loaded.oid, head.id().to_string());
    assert_eq!(loaded.object_oid, tag.to_string());
    assert_eq!(graph.remotes, vec!["origin".to_owned()]);
    let reference = "refs/tags/release/v1";
    let index = fs::read(repo.path().join("index")).unwrap();
    fs::write(actions.root().join("a.txt"), "dirty editor disk").unwrap();
    let push = GitGraphRefMutation::PushTag { remote: "origin".into() };
    assert!(actions.apply_graph_ref_mutation(reference, &head.id().to_string(), &push).is_err());
    assert!(actions.apply_graph_ref_mutation(reference, &tag.to_string(), &GitGraphRefMutation::PushTag { remote: "-bad".into() }).is_err());
    actions.apply_graph_ref_mutation(reference, &tag.to_string(), &push).unwrap();
    let bare = Repository::open_bare(remote.path()).unwrap();
    assert_eq!(bare.find_reference(reference).unwrap().target(), Some(tag));
    assert!(bare.find_reference("refs/tags/unrelated").is_err());
    // Retag the same commit: the peeled commit hash stays identical but
    // the annotation changed. Old review must refuse, and the new tag
    // cannot force-overwrite the already published tag.
    let retag = repo.tag("release/v1", head.as_object(), &sig, "new annotation", true).unwrap();
    assert_ne!(tag, retag);
    assert!(actions.apply_graph_ref_mutation(reference, &tag.to_string(), &GitGraphRefMutation::DeleteTag).is_err());
    assert!(actions.apply_graph_ref_mutation(reference, &retag.to_string(), &push).is_err());
    assert_eq!(repo.find_reference(reference).unwrap().target(), Some(retag));
    assert_eq!(bare.find_reference(reference).unwrap().target(), Some(tag));
    actions.apply_graph_ref_mutation(reference, &retag.to_string(), &GitGraphRefMutation::DeleteTag).unwrap();
    assert!(repo.find_reference(reference).is_err());
    assert_eq!(bare.find_reference(reference).unwrap().target(), Some(tag));
    assert_eq!(repo.find_reference("refs/tags/unrelated").unwrap().target(), Some(unrelated));
    assert_eq!(repo.head().unwrap().target(), Some(head.id()));
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read_to_string(actions.root().join("a.txt")).unwrap(), "dirty editor disk");
}

#[test]
fn graph_reviewed_merged_branch_deletion_rejects_stale_and_protected_refs() {
    let (_dir, actions) = repo_fixture();
    let repo = &actions.repo;
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("merged-exact", &head, false).unwrap();
    repo.branch("develop", &head, false).unwrap();
    let mutation = GitGraphRefMutation::DeleteMergedBranch;
    let expected = head.id().to_string();
    assert!(actions.apply_graph_ref_mutation("refs/heads/merged-exact", &"a".repeat(40), &mutation).is_err());
    assert!(actions.apply_graph_ref_mutation("refs/heads/develop", &expected, &mutation).is_err());
    assert!(repo.find_branch("merged-exact", BranchType::Local).is_ok());
    actions.apply_graph_ref_mutation("refs/heads/merged-exact", &expected, &mutation).unwrap();
    assert!(repo.find_branch("merged-exact", BranchType::Local).is_err());
    assert_eq!(repo.head().unwrap().target(), Some(head.id()));
}

#[test]
fn safe_branch_delete_only_allows_merged_inactive_local() {
    let (_dir, actions) = repo_fixture();
    let repo = &actions.repo;
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let current_id = head.id();
    let active_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("merged-safe", &head, false).unwrap();
    repo.branch("develop", &head, false).unwrap();
    assert!(actions.delete_merged_inactive_branch("develop").is_err());
    assert!(actions.delete_merged_inactive_branch(&active_name).is_err());
    assert!(actions.delete_merged_inactive_branch("../escape").is_err());
    assert!(actions.delete_merged_inactive_branch("merged-safe").is_ok());
    assert!(repo.find_branch("merged-safe", BranchType::Local).is_err());
    assert_eq!(repo.head().unwrap().target(), Some(current_id));
    assert_eq!(repo.head().unwrap().shorthand().unwrap(), active_name);

    // A unique branch commit not reachable from current HEAD is protected.
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let next = repo
        .commit(
            Some("refs/heads/unmerged-safe"),
            &sig,
            &sig,
            "unique commit",
            &head.tree().unwrap(),
            &[&head],
        )
        .unwrap();
    assert_ne!(next, current_id);
    assert!(actions
        .delete_merged_inactive_branch("unmerged-safe")
        .is_err());
    assert!(repo.find_branch("unmerged-safe", BranchType::Local).is_ok());
    assert_eq!(repo.head().unwrap().target(), Some(current_id));
}

#[test]
fn safe_branch_delete_refuses_any_worktree_owner() {
    let (_dir, actions) = repo_fixture();
    let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
    let linked = manager.create("occupied-delete").unwrap();
    assert!(actions
        .delete_merged_inactive_branch("occupied-delete")
        .is_err());
    assert!(actions
        .repo
        .find_branch("occupied-delete", BranchType::Local)
        .is_ok());
    manager.remove(&linked, true).unwrap();
}

#[test]
fn branch_switch_cannot_checkout_branch_owned_by_linked_worktree() {
    let (_dir, actions) = repo_fixture();
    let manager = crate::worktree_manager::WorktreeManager::discover(actions.root()).unwrap();
    let linked = manager.create("occupied").unwrap();
    let initial = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    let failure = actions.switch_branch("occupied").unwrap_err();
    assert!(failure.contains("another worktree"), "{failure}");
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        initial
    );
    assert!(linked.exists());
    manager.remove(&linked, true).unwrap();
}

#[test]
fn dirty_worktree_never_switches_branches() {
    let (_dir, actions) = repo_fixture();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
    actions.repo.branch("other", &head, false).unwrap();
    fs::write(actions.root().join("a.txt"), "dirty").unwrap();
    assert!(actions.switch_branch("other").is_err());
    assert_ne!(actions.repo.head().unwrap().shorthand().unwrap(), "other");
}

#[test]
fn explicit_fast_forward_merge_advances_current_branch_without_switching() {
    let (dir, actions) = repo_fixture();
    let first = actions.repo.head().unwrap().peel_to_commit().unwrap();
    let initial_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    actions.repo.branch("feature", &first, false).unwrap();
    actions.repo.set_head("refs/heads/feature").unwrap();
    // Both local refs start at the same commit: there is no worktree
    // checkout needed before committing new fixture changes on feature.
    fs::write(dir.path().join("a.txt"), "feature changes").unwrap();
    let mut index = actions.repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    let tree = actions.repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let feature_oid = actions
        .repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            "feature",
            &tree,
            &[&first],
        )
        .unwrap();
    drop(tree);
    drop(index);
    actions
        .repo
        .set_head(&format!("refs/heads/{initial_name}"))
        .unwrap();
    // Fixture-only reset after switching symbolic HEAD; unlike the
    // production merge action this disposable checkout may discard the
    // fixture's previous feature-branch index/workdir contents.
    actions
        .repo
        .checkout_head(Some(CheckoutBuilder::new().force()))
        .unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "before"
    );
    let message = actions.merge_fast_forward("feature").unwrap();
    assert!(message.contains("Fast-forwarded"));
    assert_eq!(
        actions.repo.head().unwrap().shorthand().unwrap(),
        initial_name
    );
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        feature_oid
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "feature changes"
    );
    assert!(actions
        .merge_fast_forward("feature")
        .unwrap()
        .contains("already up to date"));
}

#[test]
fn fast_forward_refuses_dirty_or_divergent_histories() {
    let (dir, actions) = repo_fixture();
    let initial = actions.repo.head().unwrap().peel_to_commit().unwrap();
    actions.repo.branch("feature", &initial, false).unwrap();
    fs::write(dir.path().join("untracked.txt"), "do not change").unwrap();
    assert!(actions.merge_fast_forward("feature").is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
        "do not change"
    );
    fs::remove_file(dir.path().join("untracked.txt")).unwrap();
    // The source is behind HEAD after another commit; it cannot be
    // fast-forwarded into the new HEAD.
    fs::write(dir.path().join("a.txt"), "new main").unwrap();
    actions.stage_file(Path::new("a.txt")).unwrap();
    actions.commit("main advanced").unwrap();
    let before = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    assert!(actions.merge_fast_forward("feature").is_err());
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        before
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "new main"
    );
}

fn fixture_commit(actions: &GitActions, file: &str, content: &str, message: &str) -> git2::Oid {
    fs::write(actions.root.join(file), content).unwrap();
    let mut index = actions.repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    let tree = actions.repo.find_tree(index.write_tree().unwrap()).unwrap();
    index.write().unwrap();
    let parent = actions.repo.head().unwrap().peel_to_commit().unwrap();
    let signature = Signature::now("Merge Fixture", "merge@example.invalid").unwrap();
    actions
        .repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &[&parent],
        )
        .unwrap()
}

fn fixture_divergence(
    conflicting: bool,
) -> (tempfile::TempDir, GitActions, git2::Oid, git2::Oid) {
    let (dir, actions) = repo_fixture();
    let initial_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let first = actions.repo.head().unwrap().peel_to_commit().unwrap();
    actions.repo.branch("feature", &first, false).unwrap();
    let ours = fixture_commit(
        &actions,
        if conflicting { "a.txt" } else { "ours.txt" },
        "ours\n",
        "ours change",
    );
    actions.repo.set_head("refs/heads/feature").unwrap();
    // Force checkout is fixture-only, to restore the other disposable tree.
    actions
        .repo
        .checkout_head(Some(CheckoutBuilder::new().force()))
        .unwrap();
    let mut index = actions.repo.index().unwrap();
    index.read_tree(&first.tree().unwrap()).unwrap();
    index.write().unwrap();
    drop(index);
    let theirs = fixture_commit(
        &actions,
        if conflicting { "a.txt" } else { "theirs.txt" },
        "theirs\n",
        "theirs change",
    );
    actions
        .repo
        .set_head(&format!("refs/heads/{initial_name}"))
        .unwrap();
    actions
        .repo
        .checkout_head(Some(CheckoutBuilder::new().force()))
        .unwrap();
    let ours_tree = actions.repo.find_commit(ours).unwrap().tree().unwrap();
    let mut index = actions.repo.index().unwrap();
    index.read_tree(&ours_tree).unwrap();
    index.write().unwrap();
    drop(index);
    drop(ours_tree);
    drop(first);
    (dir, actions, ours, theirs)
}

#[test]
fn non_fast_forward_without_conflicts_creates_two_parent_commit_and_clean_tree() {
    let (dir, actions, ours, theirs) = fixture_divergence(false);
    let name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let result = actions
        .merge_without_conflicts("feature")
        .unwrap_or_else(|error| {
            let statuses = actions.repo.statuses(None).unwrap();
            panic!(
                "{error}; fixture statuses: {:?}",
                statuses
                    .iter()
                    .map(|s| (s.path().map(str::to_owned), s.status()))
                    .collect::<Vec<_>>()
            );
        });
    assert!(result.contains("Merged"), "{result}");
    let merged = actions.repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(merged.parent_count(), 2);
    assert_eq!(merged.parent_id(0).unwrap(), ours);
    assert_eq!(merged.parent_id(1).unwrap(), theirs);
    assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), name);
    assert_eq!(
        fs::read_to_string(dir.path().join("ours.txt")).unwrap(),
        "ours\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("theirs.txt")).unwrap(),
        "theirs\n"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn divergent_conflicts_do_not_modify_index_worktree_or_branch() {
    let (dir, actions, ours, theirs) = fixture_divergence(true);
    let index_tree = actions.repo.index().unwrap().write_tree().unwrap();
    let error = actions.merge_without_conflicts("feature").unwrap_err();
    assert!(error.contains("conflict"), "{error}");
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        ours
    );
    assert_eq!(
        actions
            .repo
            .find_branch("feature", BranchType::Local)
            .unwrap()
            .get()
            .peel_to_commit()
            .unwrap()
            .id(),
        theirs
    );
    assert_eq!(
        actions.repo.index().unwrap().write_tree().unwrap(),
        index_tree
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "ours\n"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn divergent_merge_rejects_untracked_files_without_modifying_them() {
    let (dir, actions, ours, _) = fixture_divergence(false);
    fs::write(dir.path().join("private-notes.txt"), "leave me").unwrap();
    assert!(actions.merge_without_conflicts("feature").is_err());
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        ours
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("private-notes.txt")).unwrap(),
        "leave me"
    );
    assert!(!dir.path().join("theirs.txt").exists());
}

#[test]
fn stash_save_and_apply_preserve_untracked_files_and_stash_identity() {
    let (dir, mut actions) = repo_fixture();
    let before = actions.repo.head().unwrap().target().unwrap();
    let original = fs::read(dir.path().join("a.txt")).unwrap();
    fs::write(dir.path().join("a.txt"), "unsaved tracked edits").unwrap();
    fs::write(dir.path().join("untracked.txt"), "personal untracked").unwrap();
    assert!(actions
        .stash_tracked_changes()
        .unwrap()
        .contains("Saved tracked"));
    assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), original);
    assert_eq!(
        fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
        "personal untracked"
    );
    // Failed application must not remove the stash or touch an untracked
    // file the user created after saving their tracked changes.
    assert!(actions.apply_latest_stash().is_err());
    fs::remove_file(dir.path().join("untracked.txt")).unwrap();
    assert!(actions.apply_latest_stash().unwrap().contains("retained"));
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "unsaved tracked edits"
    );
    let mut entries = Vec::new();
    actions
        .repo
        .stash_foreach(|index, _message, oid| {
            entries.push((index, *oid));
            true
        })
        .unwrap();
    assert_eq!(entries.len(), 1, "Apply must never silently pop the stash");
    assert!(actions.apply_latest_stash().is_err());
    assert_eq!(actions.repo.head().unwrap().target().unwrap(), before);
    assert!(actions.stash_tracked_changes().is_ok());
}

#[test]
fn classic_stash_pop_restores_changes_and_consumes_only_successful_stash() {
    let (dir, mut actions) = repo_fixture();
    fs::write(dir.path().join("a.txt"), "stash pop should restore this").unwrap();
    actions.stash_tracked_changes().unwrap();
    assert!(actions.pop_latest_stash().unwrap().contains("popped"));
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "stash pop should restore this",
    );
    let mut count = 0usize;
    actions.repo.stash_foreach(|_, _, _| {
        count += 1;
        true
    }).unwrap();
    assert_eq!(count, 0, "Classic Stash Pop must consume the applied stash");
    assert!(actions.pop_latest_stash().is_err());
}

#[test]
fn stash_refuses_missing_tracked_changes_and_keeps_untracked_files() {
    let (dir, mut actions) = repo_fixture();
    fs::write(dir.path().join("untracked.txt"), "only untracked").unwrap();
    assert!(actions
        .stash_tracked_changes()
        .unwrap_err()
        .contains("No tracked"));
    assert!(actions.apply_latest_stash().is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
        "only untracked"
    );
}

fn bare_remote_fixture() -> (tempfile::TempDir, tempfile::TempDir, GitActions, String) {
    let (work, actions) = repo_fixture();
    let remote = tempfile::tempdir().unwrap();
    let bare = Repository::init_bare(remote.path()).unwrap();
    let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    bare.set_head(&format!("refs/heads/{current}")).unwrap();
    let remote_path = remote.path().to_str().unwrap();
    git_in_dir(actions.root(), &["remote", "add", "origin", remote_path]).unwrap();
    let refspec = format!("refs/heads/{current}");
    git_in_dir(actions.root(), &["push", "-u", "origin", &refspec]).unwrap();
    assert_eq!(
        actions.current_tracking().unwrap(),
        (current.clone(), "origin".into(), current.clone())
    );
    (work, remote, actions, current)
}

#[test]
fn publish_branch_sets_upstream_without_touching_unsaved_worktree_files() {
    let (work, actions) = repo_fixture();
    let remote = tempfile::tempdir().unwrap();
    Repository::init_bare(remote.path()).unwrap();
    actions.repo.remote("origin", remote.path().to_str().unwrap()).unwrap();
    let branch = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let oid = actions.repo.head().unwrap().target().unwrap();
    let index_before = fs::read(actions.repo.path().join("index")).unwrap();
    fs::write(work.path().join("untracked.txt"), "do not touch").unwrap();
    let response = actions.publish_current_branch().unwrap();
    assert!(response.contains("upstream configured"));
    let remote_repo = Repository::open_bare(remote.path()).unwrap();
    assert_eq!(
        remote_repo.find_reference(&format!("refs/heads/{branch}")).unwrap().target(),
        Some(oid),
    );
    let reopened = Repository::open(actions.root()).unwrap();
    let tracking = reopened.find_branch(&branch, BranchType::Local).unwrap()
        .upstream().unwrap();
    assert_eq!(tracking.name().unwrap(), Some(format!("origin/{branch}").as_str()));
    assert_eq!(reopened.head().unwrap().target(), Some(oid));
    assert_eq!(fs::read(reopened.path().join("index")).unwrap(), index_before);
    assert_eq!(fs::read_to_string(work.path().join("untracked.txt")).unwrap(), "do not touch");
    assert!(actions.publish_current_branch().is_err(), "repeating Publish must refuse tracking");
}

#[test]
fn publish_branch_refuses_missing_remote_and_existing_remote_branch() {
    let (_work, actions) = repo_fixture();
    assert!(actions.publish_current_branch().unwrap_err().contains("No Git remote"));
    let remote = tempfile::tempdir().unwrap();
    Repository::init_bare(remote.path()).unwrap();
    actions.repo.remote("origin", remote.path().to_str().unwrap()).unwrap();
    let branch = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    let branch_ref = format!("refs/heads/{branch}");
    git_in_dir(actions.root(), &["push", "--", "origin", &branch_ref]).unwrap();
    let result = actions.publish_current_branch().unwrap_err();
    assert!(result.contains("already exists"), "{result}");
    assert!(actions.repo.config().unwrap().get_string(&format!("branch.{branch}.remote")).is_err());
}

#[test]
fn explicit_push_and_ff_pull_exchange_commits_through_configured_local_remote() {
    let (work, remote, actions, branch) = bare_remote_fixture();
    let first = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    actions
        .fetch_current_remote()
        .expect("CLI Fetch works with configured local remote");
    let ours = fixture_commit(&actions, "a.txt", "local update", "local new");
    assert!(actions
        .push_current_upstream()
        .unwrap()
        .contains("without force"));
    assert_eq!(
        Repository::open_bare(remote.path())
            .unwrap()
            .find_reference(&format!("refs/heads/{branch}"))
            .unwrap()
            .target()
            .unwrap(),
        ours
    );
    assert_ne!(first, ours);
    let second = tempfile::tempdir().unwrap();
    let clone = second.path().join("clone");
    git_in_dir(
        second.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    )
    .unwrap();
    let clone_actions = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
    let remote_tip = fixture_commit(&clone_actions, "a.txt", "remote update", "remote new");
    let refspec = format!("refs/heads/{branch}");
    git_in_dir(&clone, &["push", "origin", &refspec]).unwrap();
    assert!(actions.pull_ff_only().unwrap().contains("fast-forward"));
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        remote_tip
    );
    assert_eq!(
        fs::read_to_string(work.path().join("a.txt")).unwrap(),
        "remote update"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn selected_branch_fetch_fast_forwards_ref_without_switching_or_touching_files() {
    let (work, remote, actions, current) = bare_remote_fixture();
    let original = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    actions
        .repo
        .branch("topic", &actions.repo.find_commit(original).unwrap(), false)
        .unwrap();
    git_in_dir(
        actions.root(),
        &["push", "-u", "origin", "refs/heads/topic"],
    )
    .unwrap();
    let clone_dir = tempfile::tempdir().unwrap();
    let clone = clone_dir.path().join("clone");
    git_in_dir(
        clone_dir.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    )
    .unwrap();
    git_in_dir(
        &clone,
        &["checkout", "-b", "topic", "--track", "origin/topic"],
    )
    .unwrap();
    let clone_actions = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
    let upstream_oid =
        fixture_commit(&clone_actions, "topic.txt", "branch update", "topic new");
    git_in_dir(&clone, &["push", "origin", "refs/heads/topic"]).unwrap();
    let before_file = fs::read(work.path().join("a.txt")).unwrap();
    assert!(
        actions.pull_branch_without_switch(&current).is_err(),
        "checked-out current branch must not be advanced without updating its worktree"
    );
    assert!(actions
        .pull_branch_without_switch("topic")
        .unwrap()
        .contains("without switching"));
    assert_eq!(
        actions
            .repo
            .find_branch("topic", BranchType::Local)
            .unwrap()
            .get()
            .peel_to_commit()
            .unwrap()
            .id(),
        upstream_oid
    );
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        original
    );
    assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
    assert_eq!(fs::read(work.path().join("a.txt")).unwrap(), before_file);
    assert!(!work.path().join("topic.txt").exists());
}

#[test]
fn g05_selected_pull_push_and_merge_preserve_active_branch_and_dirty_worktree() {
    let (work, remote, actions, current) = bare_remote_fixture();
    let original_head = actions.repo.head().unwrap().target().unwrap();
    let first = actions.repo.find_commit(original_head).unwrap();
    actions.repo.branch("topic", &first, false).unwrap();
    git_in_dir(
        actions.root(),
        &["push", "-u", "origin", "refs/heads/topic"],
    )
    .unwrap();
    let clone_dir = tempfile::tempdir().unwrap();
    let clone = clone_dir.path().join("clone");
    git_in_dir(
        clone_dir.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    )
    .unwrap();
    git_in_dir(
        &clone,
        &["checkout", "-b", "topic", "--track", "origin/topic"],
    )
    .unwrap();
    let upstream = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
    let upstream_oid =
        fixture_commit(&upstream, "topic.txt", "topic from remote", "topic update");
    git_in_dir(&clone, &["push", "origin", "refs/heads/topic"]).unwrap();

    // The active Editor may have unsaved text and the active worktree
    // may contain unrelated dirty/untracked files. Neither selected
    // branch Pull nor Push may modify them.
    fs::write(work.path().join("a.txt"), "active workspace local edits").unwrap();
    fs::write(work.path().join("keep.txt"), "untouched untracked").unwrap();
    assert!(actions
        .pull_branch_without_switch("topic")
        .unwrap()
        .contains("without switching"));
    assert_eq!(
        actions
            .repo
            .find_reference("refs/heads/topic")
            .unwrap()
            .target(),
        Some(upstream_oid)
    );
    assert_eq!(actions.repo.head().unwrap().target(), Some(original_head));
    assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
    assert_eq!(
        fs::read_to_string(work.path().join("a.txt")).unwrap(),
        "active workspace local edits"
    );
    assert_eq!(
        fs::read_to_string(work.path().join("keep.txt")).unwrap(),
        "untouched untracked"
    );
    assert!(!work.path().join("topic.txt").exists());

    let parent = actions.repo.find_commit(upstream_oid).unwrap();
    let original_tree = parent.tree().unwrap();
    let mut builder = actions.repo.treebuilder(Some(&original_tree)).unwrap();
    let content = actions.repo.blob(b"local topic commit").unwrap();
    builder
        .insert("topic-local.txt", content, 0o100644)
        .unwrap();
    let next_tree = actions.repo.find_tree(builder.write().unwrap()).unwrap();
    let sig = Signature::now("G05 QA", "g05@example.invalid").unwrap();
    let next = actions
        .repo
        .commit(None, &sig, &sig, "topic local", &next_tree, &[&parent])
        .unwrap();
    actions
        .repo
        .find_reference("refs/heads/topic")
        .unwrap()
        .set_target(next, "g05 topic ref update")
        .unwrap();

    assert!(actions
        .push_branch_without_switch("topic")
        .unwrap()
        .contains("without switching"));
    assert_eq!(
        Repository::open_bare(remote.path())
            .unwrap()
            .find_reference("refs/heads/topic")
            .unwrap()
            .target(),
        Some(next)
    );
    assert_eq!(actions.repo.head().unwrap().target(), Some(original_head));
    assert_eq!(
        fs::read_to_string(work.path().join("keep.txt")).unwrap(),
        "untouched untracked"
    );
    assert_eq!(
        fs::read_to_string(work.path().join("a.txt")).unwrap(),
        "active workspace local edits"
    );

    // Merge is different: it intentionally updates the current branch's
    // checked-out worktree and must refuse dirty files until saved.
    assert!(actions.merge_without_conflicts("topic").is_err());
    assert_eq!(actions.repo.head().unwrap().target(), Some(original_head));
    fs::write(work.path().join("a.txt"), "before").unwrap();
    fs::remove_file(work.path().join("keep.txt")).unwrap();
    let merged = actions.merge_without_conflicts("topic").unwrap();
    assert!(merged.contains(&current), "{merged}");
    assert_eq!(actions.repo.head().unwrap().shorthand().unwrap(), current);
    assert_eq!(actions.repo.head().unwrap().target(), Some(next));
    assert_eq!(
        fs::read_to_string(work.path().join("topic.txt")).unwrap(),
        "topic from remote"
    );
    assert_eq!(
        fs::read_to_string(work.path().join("topic-local.txt")).unwrap(),
        "local topic commit"
    );
}
#[test]
fn selected_branch_push_uses_exact_upstream_and_never_moves_head() {
    let (work, remote, actions, _current) = bare_remote_fixture();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap();
    let original = head.id();
    actions.repo.branch("topic", &head, false).unwrap();
    git_in_dir(
        actions.root(),
        &["push", "-u", "origin", "refs/heads/topic"],
    )
    .unwrap();
    let tree = head.tree().unwrap();
    let signature = Signature::now("Test", "test@example.invalid").unwrap();
    let new = actions
        .repo
        .commit(None, &signature, &signature, "topic only", &tree, &[&head])
        .unwrap();
    actions
        .repo
        .find_reference("refs/heads/topic")
        .unwrap()
        .set_target(new, "test fixture advances non-checked-out topic")
        .unwrap();
    assert!(actions
        .push_branch_without_switch("topic")
        .unwrap()
        .contains("without switching"));
    assert_eq!(
        Repository::open_bare(remote.path())
            .unwrap()
            .find_reference("refs/heads/topic")
            .unwrap()
            .target()
            .unwrap(),
        new
    );
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        original
    );
    assert_eq!(
        fs::read_to_string(work.path().join("a.txt")).unwrap(),
        "before"
    );
    assert!(actions.push_branch_without_switch("../unsafe").is_err());
}

#[test]
fn pull_never_merges_divergence_or_overwrites_dirty_workspace() {
    let (work, remote, actions, branch) = bare_remote_fixture();
    let second = tempfile::tempdir().unwrap();
    let clone = second.path().join("clone");
    git_in_dir(
        second.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    )
    .unwrap();
    let clone_actions = GitActions::open(&dunce::canonicalize(&clone).unwrap()).unwrap();
    fixture_commit(
        &clone_actions,
        "remote.txt",
        "remote change",
        "upstream diverges",
    );
    let refspec = format!("refs/heads/{branch}");
    git_in_dir(&clone, &["push", "origin", &refspec]).unwrap();
    let ours = fixture_commit(&actions, "a.txt", "local divergence", "local diverges");
    assert!(
        actions.pull_ff_only().is_err(),
        "Diverged histories must not auto merge"
    );
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        ours
    );
    assert_eq!(
        fs::read_to_string(work.path().join("a.txt")).unwrap(),
        "local divergence"
    );
    assert!(!work.path().join("remote.txt").exists());
    assert!(
        actions.push_current_upstream().is_err(),
        "Non-FF push must be rejected"
    );
    fs::write(work.path().join("untracked.txt"), "private").unwrap();
    assert!(
        actions.pull_ff_only().is_err(),
        "Untracked files block Pull"
    );
    assert_eq!(
        fs::read_to_string(work.path().join("untracked.txt")).unwrap(),
        "private"
    );
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        ours
    );
}

#[test]
fn source_control_scope_remote_actions_use_only_child_tracking_repository() {
    let (_work, parent_remote, parent, parent_branch) = bare_remote_fixture();
    let parent_oid = parent.repo.head().unwrap().target().unwrap();
    let nested = parent.root.join("child");
    fs::create_dir(&nested).unwrap();
    let child = Repository::init(&nested).unwrap();
    child.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    fs::write(nested.join("a.txt"), "child baseline").unwrap();
    let mut index = child.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = child.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let base = child.commit(Some("HEAD"), &signature, &signature, "child base", &tree, &[]).unwrap();
    let branch = child.head().unwrap().shorthand().unwrap().to_owned();
    let child_remote = tempfile::tempdir().unwrap();
    let bare = Repository::init_bare(child_remote.path()).unwrap();
    bare.set_head(&format!("refs/heads/{branch}")).unwrap();
    child.remote("child-remote", child_remote.path().to_str().unwrap()).unwrap();
    let scope = crate::git_inspect::GitSourceControlScope::new(&parent.root, Some(Path::new("child"))).unwrap();
    let writer = GitActions::open_scoped(&scope).unwrap();
    writer.run_scoped_remote(ScopedRemoteAction::Publish, &branch, None).unwrap();
    let tracking = format!("child-remote/{branch}");
    assert_eq!(bare.find_reference(&format!("refs/heads/{branch}")).unwrap().target(), Some(base));
    // A competing origin must not override the configured upstream.
    child.remote("origin", parent_remote.path().to_str().unwrap()).unwrap();
    let clone = tempfile::tempdir().unwrap();
    let clone_path = clone.path().join("checkout");
    git_in_dir(clone.path(), &["clone", child_remote.path().to_str().unwrap(), clone_path.to_str().unwrap()]).unwrap();
    let peer = GitActions::open(&dunce::canonicalize(&clone_path).unwrap()).unwrap();
    peer.repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    let next = fixture_commit(&peer, "peer.txt", "peer", "child upstream");
    peer.push_current_upstream().unwrap();
    writer.run_scoped_remote(ScopedRemoteAction::Fetch, &branch, Some(&tracking)).unwrap();
    assert_eq!(child.find_reference(&format!("refs/remotes/{tracking}")).unwrap().target(), Some(next));
    assert!(child.find_reference(&format!("refs/remotes/origin/{parent_branch}")).is_err());
    assert!(writer.run_scoped_remote(ScopedRemoteAction::Pull, &branch, Some("wrong/upstream")).is_err());
    fs::write(nested.join("untracked.txt"), "private").unwrap();
    assert!(writer.run_scoped_remote(ScopedRemoteAction::Pull, &branch, Some(&tracking)).is_err());
    fs::remove_file(nested.join("untracked.txt")).unwrap();
    writer.run_scoped_remote(ScopedRemoteAction::Pull, &branch, Some(&tracking)).unwrap();
    assert_eq!(child.head().unwrap().target(), Some(next));
    assert_eq!(fs::read_to_string(nested.join("peer.txt")).unwrap(), "peer");
    // Production opens a fresh scoped writer for each operation.
    // Do not reuse the index cached before the external Git pull.
    let writer = GitActions::open_scoped(&scope).unwrap();
    writer.require_clean_worktree().unwrap();
    let pushed = fixture_commit(&writer, "child.txt", "local", "child local");
    assert!(writer.repo.find_commit(pushed).unwrap().tree().unwrap().get_path(Path::new("peer.txt")).is_ok());
    writer.require_clean_worktree().unwrap();
    writer.run_scoped_remote(ScopedRemoteAction::Push, &branch, Some(&tracking)).unwrap();
    assert_eq!(bare.find_reference(&format!("refs/heads/{branch}")).unwrap().target(), Some(pushed));
    let writer = GitActions::open_scoped(&scope).unwrap();
    let synced = fixture_commit(&writer, "child.txt", "sync", "child sync");
    writer.require_clean_worktree().unwrap();
    writer.run_scoped_remote(ScopedRemoteAction::Sync, &branch, Some(&tracking)).unwrap();
    assert_eq!(bare.find_reference(&format!("refs/heads/{branch}")).unwrap().target(), Some(synced));
    let other = Repository::open_bare(parent_remote.path()).unwrap();
    assert_eq!(other.find_reference(&format!("refs/heads/{parent_branch}")).unwrap().target(), Some(parent_oid));
    assert_eq!(parent.repo.head().unwrap().target(), Some(parent_oid));
    assert_eq!(fs::read_to_string(parent.root.join("a.txt")).unwrap(), "before");
}

#[test]
fn upstream_only_remote_actions_refuse_unpublished_branches() {
    let (dir, actions) = repo_fixture();
    let head = actions.repo.head().unwrap().peel_to_commit().unwrap().id();
    assert!(actions.pull_ff_only().is_err());
    assert!(actions.push_current_upstream().is_err());
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        head
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "before"
    );
}

#[test]
fn conflict_preview_is_read_only_and_exposes_two_text_sides() {
    let (dir, actions, ours, theirs) = fixture_divergence(true);
    let index_before = actions.repo.index().unwrap().write_tree().unwrap();
    let plan = actions.preview_merge_conflicts("feature").unwrap();
    assert_eq!(plan.current_oid, ours.to_string());
    assert_eq!(plan.source_oid, theirs.to_string());
    assert_eq!(plan.source_branch, "feature");
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].path, "a.txt");
    assert_eq!(plan.conflicts[0].ours_preview, "ours\n");
    assert_eq!(plan.conflicts[0].theirs_preview, "theirs\n");
    assert_eq!(
        actions.repo.index().unwrap().write_tree().unwrap(),
        index_before
    );
    assert_eq!(
        actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
        ours
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "ours\n"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn conflict_choice_commits_two_parents_without_losing_unrelated_files() {
    for (choice, content) in [
        (GitConflictChoice::Ours, "ours\n"),
        (GitConflictChoice::Theirs, "theirs\n"),
    ] {
        let (dir, actions, ours, theirs) = fixture_divergence(true);
        let original_name = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
        let preview = actions.preview_merge_conflicts("feature").unwrap();
        let result = actions
            .merge_with_conflict_choices(&preview, &[("a.txt".into(), choice)])
            .unwrap();
        assert!(result.contains("Merged"), "{result}");
        let merged = actions.repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(merged.parent_count(), 2);
        assert_eq!(merged.parent_id(0).unwrap(), ours);
        assert_eq!(merged.parent_id(1).unwrap(), theirs);
        assert_eq!(
            actions.repo.head().unwrap().shorthand().unwrap(),
            original_name
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            content
        );
        assert!(actions.repo.statuses(None).unwrap().is_empty());
        assert!(!actions.repo.index().unwrap().has_conflicts());
    }
}

#[test]
fn conflict_resolution_requires_exact_complete_choices_and_fresh_refs() {
    let (dir, actions, ours, _) = fixture_divergence(true);
    let plan = actions.preview_merge_conflicts("feature").unwrap();
    for choices in [
        vec![],
        vec![("wrong.txt".into(), GitConflictChoice::Ours)],
        vec![
            ("a.txt".into(), GitConflictChoice::Ours),
            ("a.txt".into(), GitConflictChoice::Theirs),
        ],
    ] {
        assert!(actions
            .merge_with_conflict_choices(&plan, &choices)
            .is_err());
        assert_eq!(
            actions.repo.head().unwrap().peel_to_commit().unwrap().id(),
            ours
        );
    }
    fs::write(dir.path().join("untracked-notes.txt"), "private").unwrap();
    assert!(actions
        .merge_with_conflict_choices(&plan, &[("a.txt".into(), GitConflictChoice::Ours)])
        .is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("untracked-notes.txt")).unwrap(),
        "private"
    );
    fs::remove_file(dir.path().join("untracked-notes.txt")).unwrap();
    // The UI could have kept an older plan while another agent advanced
    // the source branch. Never apply a stale selection to a new commit.
    let original = actions.repo.head().unwrap().peel_to_commit().unwrap();
    actions
        .repo
        .branch("feature-updated", &original, false)
        .unwrap();
    let mut feature_branch = actions.repo.find_reference("refs/heads/feature").unwrap();
    feature_branch
        .set_target(ours, "fixture: ref changed after preview")
        .unwrap();
    assert!(actions
        .merge_with_conflict_choices(&plan, &[("a.txt".into(), GitConflictChoice::Ours)])
        .is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "ours\n"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn chosen_conflict_side_keeps_automatic_nonconflicting_source_additions() {
    let (dir, actions, ours, theirs) = fixture_divergence(true);
    let current = actions.repo.head().unwrap().shorthand().unwrap().to_owned();
    actions.repo.set_head("refs/heads/feature").unwrap();
    // Fixture-only force checkout while switching to the disposable
    // source branch, then restore its committed index before editing.
    actions
        .repo
        .checkout_head(Some(CheckoutBuilder::new().force()))
        .unwrap();
    let theirs_tree = actions.repo.find_commit(theirs).unwrap().tree().unwrap();
    let mut index = actions.repo.index().unwrap();
    index.read_tree(&theirs_tree).unwrap();
    index.write().unwrap();
    drop(index);
    let new_theirs = fixture_commit(
        &actions,
        "source-only.txt",
        "source auto-merged content\n",
        "source file addition",
    );
    actions
        .repo
        .set_head(&format!("refs/heads/{current}"))
        .unwrap();
    actions
        .repo
        .checkout_head(Some(CheckoutBuilder::new().force()))
        .unwrap();
    let ours_tree = actions.repo.find_commit(ours).unwrap().tree().unwrap();
    let mut index = actions.repo.index().unwrap();
    index.read_tree(&ours_tree).unwrap();
    index.write().unwrap();
    drop(index);
    let plan = actions.preview_merge_conflicts("feature").unwrap();
    assert_eq!(plan.source_oid, new_theirs.to_string());
    assert_eq!(plan.conflicts.len(), 1);
    actions
        .merge_with_conflict_choices(&plan, &[("a.txt".into(), GitConflictChoice::Ours)])
        .unwrap();
    let merged = actions.repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(merged.parent_id(0).unwrap(), ours);
    assert_eq!(merged.parent_id(1).unwrap(), new_theirs);
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "ours\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("source-only.txt")).unwrap(),
        "source auto-merged content\n"
    );
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}

#[test]
fn binary_merge_conflicts_are_never_offered_as_text_file_choices() {
    let (dir, actions, ours, _) = fixture_divergence(true);
    let new_ours = fixture_commit(&actions, "a.txt", "binary\0file", "binary ours");
    assert_ne!(new_ours, ours);
    let error = actions.preview_merge_conflicts("feature").unwrap_err();
    assert!(
        error.contains("Binary") || error.contains("binary"),
        "{error}"
    );
    assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"binary\0file");
    assert!(actions.repo.statuses(None).unwrap().is_empty());
}
