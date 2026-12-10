//! Preserve the exact bounded patch prefix while aborting libgit2's print
//! callback at the first omitted byte. No unbounded discarded line walk.
use git2::{Diff, DiffDelta, DiffFormat};

pub(super) fn print(
    diff: &Diff<'_>,
    limit: usize,
    mut include: impl FnMut(&DiffDelta<'_>) -> bool,
) -> Result<(Vec<u8>, bool), git2::Error> {
    let mut bytes = Vec::new();
    let mut truncated = false;
    let printed = diff.print(DiffFormat::Patch, |delta, _, line| {
        if !include(&delta) {
            return true;
        }
        let prefix = matches!(line.origin(), '+' | '-' | ' ');
        let available = limit.saturating_sub(bytes.len());
        if prefix && available > 0 {
            bytes.push(line.origin() as u8);
        }
        let content = line.content();
        let take = content
            .len()
            .min(available.saturating_sub(usize::from(prefix)));
        bytes.extend_from_slice(&content[..take]);
        if content.len().saturating_add(usize::from(prefix)) > available {
            truncated = true;
            return false;
        }
        true
    });
    // Only our deliberate overflow cancellation is converted into a
    // successful truncated response. Unexpected printer errors propagate.
    if let Err(error) = printed {
        if !truncated {
            return Err(error);
        }
    }
    Ok((bytes, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{DiffOptions, Repository};

    #[test]
    fn mobile_git_patch_budget_matches_full_print_and_stops_at_first_omitted_byte() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let empty = repo.blob(b"").unwrap();
        let content = (0..80_000)
            .map(|i| format!("line {i:05} content for mobile patch\n"))
            .collect::<String>();
        let blob = repo.blob(content.as_bytes()).unwrap();
        let mut old_builder = repo.treebuilder(None).unwrap();
        old_builder.insert("file.txt", empty, 0o100644).unwrap();
        let old = repo.find_tree(old_builder.write().unwrap()).unwrap();
        let mut new_builder = repo.treebuilder(None).unwrap();
        new_builder.insert("file.txt", blob, 0o100644).unwrap();
        let new = repo.find_tree(new_builder.write().unwrap()).unwrap();
        let diff = repo
            .diff_tree_to_tree(Some(&old), Some(&new), Some(&mut DiffOptions::new()))
            .unwrap();
        let mut full = Vec::new();
        let mut full_callbacks = 0;
        diff.print(DiffFormat::Patch, |_, _, line| {
            full_callbacks += 1;
            if matches!(line.origin(), '+' | '-' | ' ') {
                full.push(line.origin() as u8);
            }
            full.extend_from_slice(line.content());
            true
        })
        .unwrap();
        assert!(full.len() > 512 * 1024);
        for limit in [0, 1, 512 * 1024, full.len() - 1, full.len(), full.len() + 1] {
            let mut callbacks = 0;
            let (prefix, truncated) = print(&diff, limit, |_| {
                callbacks += 1;
                true
            })
            .unwrap();
            assert_eq!(prefix, full[..full.len().min(limit)]);
            assert_eq!(truncated, full.len() > limit);
            if limit == 512 * 1024 {
                assert!(callbacks * 2 < full_callbacks);
                eprintln!(
                    "Large patch: {} bytes, {} full callbacks -> {} bounded callbacks",
                    full.len(),
                    full_callbacks,
                    callbacks
                );
            }
        }
        let (empty, truncated) = print(&diff, 0, |_| false).unwrap();
        assert!(empty.is_empty() && !truncated);
    }
}
