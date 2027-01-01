//! The branch a new workspace starts from, chosen as Classic chooses it.

/// Classic's default: the first of these that exists, else the first branch.
pub fn default_source_branch(branches: &[String]) -> Option<&str> {
    ["main", "origin/main", "master", "origin/master"]
        .into_iter()
        .find_map(|preferred| branches.iter().find(|branch| *branch == preferred))
        .or_else(|| branches.first())
        .map(String::as_str)
}

/// The local branches a new workspace can check out: those that no worktree
/// has checked out already.
pub fn free_local_branches(
    branches: &[String],
    local: impl Fn(&str) -> bool,
    checked_out: &[String],
) -> Vec<String> {
    branches
        .iter()
        .filter(|branch| local(branch) && !checked_out.contains(branch))
        .cloned()
        .collect()
}

/// The branches that contain `query`, without regard to case.
pub fn matching_source_branches<'a>(branches: &'a [String], query: &str) -> Vec<&'a str> {
    let query = query.trim().to_lowercase();
    branches
        .iter()
        .map(String::as_str)
        .filter(|branch| branch.to_lowercase().contains(&query))
        .collect()
}

/// What is sent: the selected branch, or the typed one where none could be listed.
pub fn chosen_source_branch(
    branches: &[String],
    selected: Option<&str>,
    typed: &str,
) -> Option<String> {
    let chosen = if branches.is_empty() {
        Some(typed)
    } else {
        selected
    };
    chosen
        .map(str::trim)
        .filter(|branch| !branch.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branches(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_default_is_the_one_classic_takes() {
        let all = branches(&["a", "master", "origin/main", "main"]);
        assert_eq!(default_source_branch(&all), Some("main"));
        assert_eq!(default_source_branch(&all[..3]), Some("origin/main"));
        assert_eq!(default_source_branch(&all[..2]), Some("master"));
        assert_eq!(default_source_branch(&all[..1]), Some("a"));
        assert_eq!(default_source_branch(&[]), None);
    }

    #[test]
    fn only_local_branches_without_a_worktree_can_be_checked_out() {
        let all = branches(&["feat/a", "feat/b", "main", "origin/main"]);
        let local = |name: &str| !name.starts_with("origin/");
        assert_eq!(
            free_local_branches(&all, local, &branches(&["main"])),
            branches(&["feat/a", "feat/b"])
        );
    }

    #[test]
    fn a_search_narrows_and_a_typed_name_counts_only_without_a_list() {
        let all = branches(&["main", "feat/Login", "origin/main"]);
        assert_eq!(matching_source_branches(&all, " login "), ["feat/Login"]);
        assert_eq!(matching_source_branches(&all, "").len(), 3);
        assert_eq!(
            chosen_source_branch(&all, Some("main"), "feat"),
            Some("main".into())
        );
        assert_eq!(chosen_source_branch(&all, None, "feat"), None);
        assert_eq!(chosen_source_branch(&[], None, " dev "), Some("dev".into()));
        assert_eq!(chosen_source_branch(&[], None, "  "), None);
    }
}
