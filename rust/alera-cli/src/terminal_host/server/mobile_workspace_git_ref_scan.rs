//! Per-inventory commit-object validation. Direct refs with the same object
//! ID need only one successful peel; symbolic refs always resolve afresh.
use git2::{Oid, Reference};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct CommitPeels {
    direct: HashMap<Oid, Oid>,
}

impl CommitPeels {
    pub(super) fn peel(&mut self, reference: &Reference<'_>) -> Result<Oid, git2::Error> {
        self.peel_with(reference, || {
            reference.peel_to_commit().map(|commit| commit.id())
        })
    }

    fn peel_with(
        &mut self,
        reference: &Reference<'_>,
        resolve: impl FnOnce() -> Result<Oid, git2::Error>,
    ) -> Result<Oid, git2::Error> {
        let Some(target) = reference.target() else {
            return resolve();
        };
        match self.direct.entry(target) {
            std::collections::hash_map::Entry::Occupied(entry) => Ok(*entry.get()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let oid = resolve()?;
                entry.insert(oid);
                Ok(oid)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Repository, Signature};

    #[test]
    fn mobile_git_ref_scan_reuses_direct_objects_but_revalidates_symbolic_refs() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let tree = repo.treebuilder(None).unwrap().write().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        let sig = Signature::now("Test", "test@example.invalid").unwrap();
        let first = repo.commit(None, &sig, &sig, "first", &tree, &[]).unwrap();
        let parent = repo.find_commit(first).unwrap();
        let second = repo
            .commit(None, &sig, &sig, "second", &tree, &[&parent])
            .unwrap();
        let mut memo = CommitPeels::default();
        let mut calls = 0;
        for index in 0..400 {
            let oid = if index % 2 == 0 { first } else { second };
            let name = if index < 200 {
                format!("refs/heads/topic/{index}")
            } else {
                format!("refs/remotes/origin/topic/{index}")
            };
            let reference = repo.reference(&name, oid, false, "fixture").unwrap();
            let result = memo
                .peel_with(&reference, || {
                    calls += 1;
                    reference.peel_to_commit().map(|commit| commit.id())
                })
                .unwrap();
            assert_eq!(result, oid);
        }
        assert_eq!(calls, 2);
        eprintln!("Direct branch validation: 400 refs -> {calls} commit peels");
        repo.reference("refs/heads/current", first, false, "fixture")
            .unwrap();
        let alias = repo
            .reference_symbolic(
                "refs/remotes/origin/HEAD",
                "refs/heads/current",
                false,
                "fixture",
            )
            .unwrap();
        assert_eq!(memo.peel(&alias).unwrap(), first);
        repo.reference("refs/heads/current", second, true, "move")
            .unwrap();
        let alias = repo.find_reference("refs/remotes/origin/HEAD").unwrap();
        assert_eq!(memo.peel(&alias).unwrap(), second);
        // A new direct target is looked up, even when the ref name is reused.
        let moved = repo
            .reference("refs/heads/topic/0", second, true, "move")
            .unwrap();
        assert_eq!(memo.peel(&moved).unwrap(), second);
        let blob = repo.blob(b"not a commit").unwrap();
        let invalid = repo
            .reference("refs/tags/not-a-commit", blob, false, "fixture")
            .unwrap();
        assert!(memo.peel(&invalid).is_err());
        assert!(memo.peel(&invalid).is_err());
        // A new inventory never inherits successful validation from another read.
        let mut fresh = CommitPeels::default();
        let mut fresh_calls = 0;
        fresh
            .peel_with(&moved, || {
                fresh_calls += 1;
                moved.peel_to_commit().map(|commit| commit.id())
            })
            .unwrap();
        assert_eq!(fresh_calls, 1);
    }
}
