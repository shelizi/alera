//! Whether a commit belongs to the history a request may read.
use git2::{Error, Oid, Repository, Sort};

/// Whether `oid` is one of `tips` or one of their ancestors.
///
/// Asking tip by tip walks the shared history once per branch, which took over
/// 30 seconds with 650 branches. A single walk visits every commit once.
pub(super) fn reachable_from_any(repo: &Repository, tips: &[Oid], oid: Oid) -> bool {
    if tips.contains(&oid) {
        return true;
    }
    // A history that cannot be read completely ends the single walk early. The
    // other branches still count, so only then is every tip asked by itself.
    walk_from_all(repo, tips, oid).unwrap_or_else(|_| {
        tips.iter()
            .any(|&tip| repo.graph_descendant_of(tip, oid).unwrap_or(false))
    })
}

fn walk_from_all(repo: &Repository, tips: &[Oid], oid: Oid) -> Result<bool, Error> {
    if tips.is_empty() {
        return Ok(false);
    }
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TIME)?;
    for &tip in tips {
        walk.push(tip)?;
    }
    for commit in walk {
        if commit? == oid {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Commit, Signature, Time};

    fn commit(repo: &Repository, parents: &[Oid], number: i64) -> Oid {
        let tree = repo.treebuilder(None).unwrap().write().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        // Dates run backwards at times, as they do in real histories.
        let time = Time::new(1_700_000_000 + number * 7 % 13 * 60, 0);
        let who = Signature::new("Test", "test@example.invalid", &time).unwrap();
        let parents = parents
            .iter()
            .map(|&oid| repo.find_commit(oid).unwrap())
            .collect::<Vec<Commit<'_>>>();
        let parents = parents.iter().collect::<Vec<_>>();
        let message = format!("commit {number}");
        repo.commit(None, &who, &who, &message, &tree, &parents)
            .unwrap()
    }

    fn one_by_one(repo: &Repository, tips: &[Oid], oid: Oid) -> bool {
        tips.iter()
            .any(|&tip| tip == oid || repo.graph_descendant_of(tip, oid).unwrap())
    }

    #[test]
    fn one_walk_allows_exactly_what_every_tip_by_itself_allows() {
        let directory = tempfile::tempdir().unwrap();
        let repo = Repository::init(directory.path()).unwrap();
        let mut commits = Vec::<Oid>::new();
        let mut state = 7usize;
        let mut next = |limit: usize| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (state >> 8) % limit
        };
        for number in 0..60 {
            let mut parents = Vec::new();
            // Some commits start a history of their own and some are merges.
            if number > 0 && next(12) > 0 {
                parents.push(commits[number - 1 - next(number.min(8))]);
                if next(3) == 0 {
                    parents.push(commits[next(number)]);
                    parents.dedup();
                }
            }
            commits.push(commit(&repo, &parents, number as i64));
        }
        let (mut allowed, mut refused) = (0, 0);
        for count in [0, 1, 2, 5] {
            for _ in 0..6 {
                let tips = (0..count)
                    .map(|_| commits[next(commits.len())])
                    .collect::<Vec<_>>();
                for &oid in &commits {
                    let expected = one_by_one(&repo, &tips, oid);
                    assert_eq!(reachable_from_any(&repo, &tips, oid), expected);
                    if expected {
                        allowed += 1;
                    } else {
                        refused += 1;
                    }
                }
            }
        }
        assert!(allowed > 100 && refused > 100, "{allowed} {refused}");
    }

    #[test]
    fn objects_outside_the_given_histories_stay_refused() {
        let directory = tempfile::tempdir().unwrap();
        let repo = Repository::init(directory.path()).unwrap();
        let base = commit(&repo, &[], 0);
        let tip = commit(&repo, &[base], 1);
        // Newer than the tip, but on no branch, such as an amended commit.
        let dropped = commit(&repo, &[tip], 2);
        let blob = repo.blob(b"secret").unwrap();
        let missing = Oid::from_str(&"1".repeat(40)).unwrap();
        for oid in [dropped, blob, missing] {
            assert!(!reachable_from_any(&repo, &[tip], oid));
        }
        assert!(reachable_from_any(&repo, &[tip], base));
        assert!(!reachable_from_any(&repo, &[], tip));
    }

    #[test]
    fn a_branch_with_missing_objects_does_not_hide_the_others() {
        let directory = tempfile::tempdir().unwrap();
        let repo = Repository::init(directory.path()).unwrap();
        let base = commit(&repo, &[], 0);
        let whole = commit(&repo, &[base], 1);
        let lost = commit(&repo, &[], 2);
        let broken = commit(&repo, &[lost], 3);
        let alone = commit(&repo, &[], 4);
        let name = lost.to_string();
        let object = repo
            .path()
            .join("objects")
            .join(&name[..2])
            .join(&name[2..]);
        let mut permissions = std::fs::metadata(&object).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&object, permissions).unwrap();
        std::fs::remove_file(&object).unwrap();

        let repo = Repository::open(directory.path()).unwrap();
        assert!(walk_from_all(&repo, &[broken, whole], alone).is_err());
        assert!(reachable_from_any(&repo, &[broken, whole], base));
        assert!(!reachable_from_any(&repo, &[broken, whole], alone));
    }
}
