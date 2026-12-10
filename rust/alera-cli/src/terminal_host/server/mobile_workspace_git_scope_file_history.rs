//! Immutable, exact-path nested Git file history and HEAD blame.
use super::*;
use git2::BlameOptions;

const BLAME_PAGE: usize = 60;
const MAX_LINES: usize = 10_000;
const MAX_TEXT: usize = 512 * 1024;

fn entry(
    repo: &Repository,
    commit: &git2::Commit<'_>,
    path: &str,
) -> HostResult<Option<(Oid, i32)>> {
    let entry = super::super::super::mobile_workspace_git_file_history::file_entry(
        repo,
        commit.tree().map_err(git_error)?,
        path,
    )?;
    if entry.is_some_and(|(_, mode)| !matches!(mode, 0o100644 | 0o100755)) {
        return Err(HostError::state("File history requires an ordinary file."));
    }
    Ok(entry)
}

pub(super) fn page(repo: &Repository, head: Oid, path: &str, offset: usize) -> HostResult<Value> {
    if offset >= HISTORY_LIMIT || offset % PAGE != 0 {
        return Err(unavailable());
    }
    let mut walk = repo.revwalk().map_err(git_error)?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
        .map_err(git_error)?;
    walk.push(head).map_err(git_error)?;
    for _ in 0..offset {
        walk.next().ok_or_else(unavailable)?.map_err(git_error)?;
    }
    let mut items = Vec::new();
    let mut scanned = 0;
    for id in walk.by_ref().take(PAGE) {
        let commit = repo
            .find_commit(id.map_err(git_error)?)
            .map_err(git_error)?;
        scanned += 1;
        let current = entry(repo, &commit, path)?;
        let parent = if commit.parent_count() == 0 {
            None
        } else {
            Some(commit.parent(0).map_err(git_error)?)
        };
        let previous = parent
            .as_ref()
            .map(|p| entry(repo, p, path))
            .transpose()?
            .flatten();
        if current == previous {
            continue;
        }
        let author = commit.author();
        items.push(json!({
            "oid":commit.id().to_string(),
            "summary":commit.summary().ok().flatten().unwrap_or("").chars().take(300).collect::<String>(),
            "author":author.name().unwrap_or("").chars().take(100).collect::<String>(),
            "time":commit.time().seconds(),
            "parentCount":commit.parent_count(),
            "firstParent":parent.as_ref().map(|p|p.id().to_string()),
            "status":if previous.is_none() {"added"} else if current.is_none() {"deleted"} else {"modified"}
        }));
    }
    if scanned == 0 && offset != 0 {
        return Err(unavailable());
    }
    let more = walk.next().transpose().map_err(git_error)?.is_some();
    let next = offset + scanned;
    Ok(json!({"offset":offset,"scanned":scanned,"items":items,
        "nextOffset":if more && next < HISTORY_LIMIT {Some(next)} else {None},
        "truncated":more && next >= HISTORY_LIMIT}))
}

pub(super) fn blame(repo: &Repository, head: Oid, path: &str, offset: usize) -> HostResult<Value> {
    if offset >= MAX_LINES || offset % BLAME_PAGE != 0 {
        return Err(unavailable());
    }
    let commit = repo.find_commit(head).map_err(git_error)?;
    let (id, _) =
        entry(repo, &commit, path)?.ok_or_else(|| HostError::state("File is absent from HEAD."))?;
    let blob = repo.find_blob(id).map_err(git_error)?;
    if blob.size() > MAX_TEXT || blob.content().contains(&0) {
        return Err(HostError::state("HEAD file is binary or exceeds 512 KiB."));
    }
    let text = std::str::from_utf8(blob.content())
        .map_err(|_| HostError::state("HEAD file is not UTF-8."))?;
    let lines = text.split_terminator('\n').collect::<Vec<_>>();
    if lines.len() > MAX_LINES || (offset != 0 && offset >= lines.len()) {
        return Err(HostError::state(
            "Blame page is out of range or exceeds 10,000 lines.",
        ));
    }
    let end = (offset + BLAME_PAGE).min(lines.len());
    let mut rows = Vec::new();
    if end > offset {
        let mut options = BlameOptions::new();
        options.newest_commit(head);
        let blame = repo
            .blame_file(Path::new(path), Some(&mut options))
            .map_err(git_error)?;
        for (index, line) in lines.iter().enumerate().take(end).skip(offset) {
            let hunk = blame.get_line(index + 1).ok_or_else(unavailable)?;
            let attributed = hunk.final_commit_id();
            if attributed == Oid::ZERO_SHA1 {
                return Err(unavailable());
            }
            let sig = hunk.final_signature();
            let line = line.strip_suffix('\r').unwrap_or(line);
            let preview = line.chars().take(400).collect::<String>();
            rows.push(json!({"line":index+1,"text":preview,"textTruncated":preview.len()<line.len(),
                "commitId":attributed.to_string(),
                "author":sig.as_ref().and_then(|s|s.name().ok()).unwrap_or("").chars().take(100).collect::<String>(),
                "summary":hunk.summary().ok().flatten().unwrap_or("").chars().take(160).collect::<String>()}));
        }
    }
    Ok(
        json!({"offset":offset,"totalLines":lines.len(),"lines":rows,
        "nextOffset":if end < lines.len() {Some(end)} else {None},"version":"head"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_file_history_scans_empty_pages_and_blame_pages_pin_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("File Test", "file@example.invalid").unwrap();
        let mut builder = repo.treebuilder(None).unwrap();
        let text = (1..=61).map(|i| format!("line {i}\n")).collect::<String>();
        let id = repo.blob(text.as_bytes()).unwrap();
        builder.insert("note.txt", id, 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let empty = repo
            .find_tree(repo.treebuilder(None).unwrap().write().unwrap())
            .unwrap();
        let first = repo
            .commit(Some("HEAD"), &sig, &sig, "Add", &tree, &[])
            .unwrap();
        let mut head = first;
        for i in 0..41 {
            head = repo
                .commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    &format!("Unrelated {i}"),
                    &tree,
                    &[&repo.find_commit(head).unwrap()],
                )
                .unwrap();
        }
        let p1 = page(&repo, head, "note.txt", 0).unwrap();
        assert_eq!(p1["items"], json!([]));
        assert_eq!(p1["nextOffset"], 40);
        let p2 = page(&repo, head, "note.txt", 40).unwrap();
        assert_eq!(p2["items"][0]["oid"], first.to_string());
        assert_eq!(p2["items"][0]["status"], "added");
        assert_eq!(p2["nextOffset"], Value::Null);
        let first_page = blame(&repo, head, "note.txt", 0).unwrap();
        assert_eq!(first_page["lines"].as_array().unwrap().len(), 60);
        assert_eq!(first_page["nextOffset"], 60);
        let last_page = blame(&repo, head, "note.txt", 60).unwrap();
        assert_eq!(last_page["totalLines"], 61);
        assert_eq!(last_page["lines"][0]["text"], "line 61");
        assert_eq!(last_page["lines"][0]["commitId"], first.to_string());
        assert_eq!(last_page["nextOffset"], Value::Null);
        assert!(blame(&repo, head, "note.txt", 1).is_err());
        let deleted = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "Delete",
                &empty,
                &[&repo.find_commit(head).unwrap()],
            )
            .unwrap();
        assert_eq!(
            page(&repo, deleted, "note.txt", 0).unwrap()["items"][0]["status"],
            "deleted"
        );
        assert!(blame(&repo, deleted, "note.txt", 0).is_err());
        assert_eq!(
            blame(&repo, head, "note.txt", 60).unwrap()["lines"][0]["commitId"],
            first.to_string()
        );
    }
}
