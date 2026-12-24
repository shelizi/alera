//! Bounded in-memory Git Graph search. Never modifies graph history,
//! Git refs or source-control selections. Rows retain their original IDs.
use crate::git_history::{GitBranchRow, GitCommitRow, GitHistorySnapshot, GitTagRow};
use std::sync::{Arc, Weak};

/// Ref navigation is a UI-only projection. It never alters the selected
/// reference or the underlying Git History options, including favorites.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitGraphRefTab {
    All,
    #[default]
    Local,
    Remote,
    Tags,
}

impl GitGraphRefTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Local => "Local",
            Self::Remote => "Remote",
            Self::Tags => "Tags",
        }
    }

    pub fn shows_branch(self, branch: &GitBranchRow) -> bool {
        match self {
            Self::All => true,
            Self::Local => !branch.remote,
            Self::Remote => branch.remote,
            Self::Tags => false,
        }
    }

    pub fn shows_tag(self) -> bool {
        matches!(self, Self::All | Self::Tags)
    }

    /// Remote tab must request remote refs from Git History before rendering.
    pub fn needs_remote_history(self) -> bool {
        matches!(self, Self::All | Self::Remote)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitGraphSearchScope {
    All,
    Branch,
    Tag,
    Author,
    Sha,
    Message,
    Commit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitGraphSearch {
    pub scope: GitGraphSearchScope,
    pub terms: Vec<String>,
}

/// Lowercase each searchable field once per immutable display snapshot.
/// Separate fields preserve the original substring semantics, including
/// Unicode lowercasing and terms that can match different fields.
#[derive(Clone, Debug)]
pub(crate) struct NormalizedCommitSearch {
    text: Box<str>,
    // End offsets of SHA, subject, author, then each label. Fields must
    // remain separate: a term cannot match across adjacent fields.
    ends: Box<[u32]>,
}

impl NormalizedCommitSearch {
    fn storage_cost(count: usize, text_len: usize) -> Option<usize> {
        // Account for the Arc allocation (including its two counters) and
        // both boxed buffers. The page separately charges its Arc slots.
        std::mem::size_of::<Self>()
            .checked_add(2 * std::mem::size_of::<usize>())?
            .checked_add(count.checked_mul(std::mem::size_of::<u32>())?)?
            .checked_add(text_len)
    }

    pub(crate) fn charge(&self, remaining: &mut usize) -> bool {
        let Some(cost) = Self::storage_cost(self.ends.len(), self.text.len()) else {
            return false;
        };
        if cost > *remaining { return false; }
        *remaining -= cost;
        true
    }

    pub(crate) fn bounded(row: &GitCommitRow, remaining: &mut usize) -> Option<Self> {
        let count = row.labels.len().checked_add(3)?;
        let fixed = Self::storage_cost(count, 0)?;
        let available = remaining.checked_sub(fixed)?;
        let mut text = String::new();
        let mut ends = Vec::with_capacity(count);
        for raw in [row.oid.as_str(), row.subject.as_str(), row.author.as_str()].into_iter()
            .chain(row.labels.iter().map(String::as_str))
        {
            // Conservatively skip pathological fields before allocating.
            if raw.len() > available.saturating_sub(text.len()) { return None; }
            if raw.is_ascii() {
                if raw.bytes().any(|b| b.is_ascii_uppercase()) {
                    text.extend(raw.bytes().map(|b| char::from(b.to_ascii_lowercase())));
                } else {
                    text.push_str(raw);
                }
            } else {
                // Whole-field Unicode conversion preserves contextual casing
                // (e.g. Greek final sigma), unlike per-character lowering.
                let lower = raw.to_lowercase();
                if lower.len() > available.saturating_sub(text.len()) { return None; }
                text.push_str(&lower);
            }
            ends.push(u32::try_from(text.len()).ok()?);
        }
        let result = Self { text: text.into_boxed_str(), ends: ends.into_boxed_slice() };
        result.charge(remaining).then_some(result)
    }

    pub(crate) fn matches(&self, query: &GitGraphSearch) -> bool {
        let fields = match query.scope {
            GitGraphSearchScope::Branch | GitGraphSearchScope::Tag => return false,
            GitGraphSearchScope::Sha => 0..1,
            GitGraphSearchScope::Message => 1..2,
            GitGraphSearchScope::Author => 2..3,
            GitGraphSearchScope::All | GitGraphSearchScope::Commit => 0..self.ends.len(),
        };
        query.terms.iter().all(|term| fields.clone().any(|i| {
            let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
            self.text[start..self.ends[i] as usize].contains(term)
        }))
    }
}

impl GitGraphSearch {
    /// A sufficient (not necessary) implication test. Every previous term
    /// must be a substring of a required new term in the same search scope.
    /// When that is not provable, rescan the full original page.
    pub(crate) fn narrows(&self,previous:&Self)->bool{
        self.scope==previous.scope && previous.terms.iter()
            .all(|old|self.terms.iter().any(|new|new.contains(old)))
    }

    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        let lower = trimmed.to_lowercase();
        let (scope, rest) = [
            ("branch:", GitGraphSearchScope::Branch),
            ("tag:", GitGraphSearchScope::Tag),
            ("author:", GitGraphSearchScope::Author),
            ("sha:", GitGraphSearchScope::Sha),
            ("message:", GitGraphSearchScope::Message),
            ("commit:", GitGraphSearchScope::Commit),
        ]
        .into_iter()
        .find_map(|(prefix, scope)| lower.strip_prefix(prefix).map(|rest| (scope, rest)))
        .unwrap_or((GitGraphSearchScope::All, lower.as_str()));
        Self {
            scope,
            terms: rest
                .split_whitespace()
                .take(8)
                .map(|term| term.chars().take(128).collect::<String>())
                .collect(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.scope != GitGraphSearchScope::All || !self.terms.is_empty()
    }

    /// A repository-wide scan must have a real commit predicate. Ref-only
    /// filters and empty prefixes belong to the already bounded ref list.
    pub fn can_search_commits(&self) -> bool {
        !self.terms.is_empty()
            && !matches!(
                self.scope,
                GitGraphSearchScope::Branch | GitGraphSearchScope::Tag
            )
    }

    fn contains_all<'a>(&self, fields: impl Iterator<Item = &'a str> + Clone) -> bool {
        self.terms.iter().all(|term| fields.clone().any(|field| {
            // Lowercase ASCII fields (especially SHAs) need no allocation.
            // Unicode fields still use Rust's exact whole-field lowercase.
            if field.is_ascii() && !field.bytes().any(|b| b.is_ascii_uppercase()) {
                field.contains(term)
            } else {
                field.to_lowercase().contains(term)
            }
        }))
    }

    pub fn branch(&self, row: &GitBranchRow) -> bool {
        if !matches!(
            self.scope,
            GitGraphSearchScope::All | GitGraphSearchScope::Branch
        ) {
            return false;
        }
        self.contains_all([
            row.name.as_str(),
            row.tip.as_str(),
            if row.remote { "remote" } else { "local" },
        ].into_iter())
    }

    pub fn tag(&self, row: &GitTagRow) -> bool {
        if !matches!(
            self.scope,
            GitGraphSearchScope::All | GitGraphSearchScope::Tag
        ) {
            return false;
        }
        self.contains_all([row.name.as_str(), row.tip.as_str(), row.oid.as_str()].into_iter())
    }

    pub fn commit(&self, row: &GitCommitRow) -> bool {
        self.commit_fields_iter(&row.oid, &row.subject, &row.author, row.labels.iter().map(String::as_str))
    }

    /// Search the original Git message/author before shorter display strings
    /// are built. This also finds terms in commit message bodies.
    pub fn commit_fields(&self, oid: &str, message: &str, author: &str, labels: &[&str]) -> bool {
        self.commit_fields_iter(oid, message, author, labels.iter().copied())
    }

    fn commit_fields_iter<'a>(&self, oid: &'a str, message: &'a str, author: &'a str,
        labels: impl Iterator<Item = &'a str> + Clone,
    ) -> bool {
        match self.scope {
            GitGraphSearchScope::Branch | GitGraphSearchScope::Tag => false,
            GitGraphSearchScope::Author => self.contains_all(std::iter::once(author)),
            GitGraphSearchScope::Sha => self.contains_all(std::iter::once(oid)),
            GitGraphSearchScope::Message => self.contains_all(std::iter::once(message)),
            GitGraphSearchScope::All | GitGraphSearchScope::Commit => {
                self.contains_all([oid, message, author].into_iter().chain(labels))
            }
        }
    }
}

/// Immutable sidebar match indices, shared by both virtual ref lists.
/// A Weak source does not retain a second history page, and Arc::make_mut
/// invalidates the identity even when only favorite sorting changes.
#[derive(Debug)]
pub struct GitRefProjection {
    source: Weak<GitHistorySnapshot>,
    tab: GitGraphRefTab,
    filter: String,
    branches: Vec<usize>,
    tags: Vec<usize>,
}

impl GitRefProjection {
    pub fn new(history: &Arc<GitHistorySnapshot>, tab: GitGraphRefTab, filter: &str) -> Self {
        let filter = filter.trim();
        let query = GitGraphSearch::parse(filter);
        let branches = if tab == GitGraphRefTab::Tags {
            Vec::new()
        } else {
            history.branches.iter().enumerate()
                .filter_map(|(index, row)| (tab.shows_branch(row) && query.branch(row)).then_some(index))
                .collect()
        };
        let tags = if tab.shows_tag() {
            history.tags.iter().enumerate()
                .filter_map(|(index, row)| query.tag(row).then_some(index))
                .collect()
        } else {
            Vec::new()
        };
        Self { source: Arc::downgrade(history), tab, filter: filter.to_owned(), branches, tags }
    }

    pub fn belongs_to(&self, history: &Arc<GitHistorySnapshot>) -> bool {
        self.source.as_ptr() == Arc::as_ptr(history)
    }

    pub fn matches(&self, history: &Arc<GitHistorySnapshot>, tab: GitGraphRefTab, filter: &str) -> bool {
        self.belongs_to(history) && self.tab == tab && self.filter == filter.trim()
    }

    pub fn branch_indices(&self) -> &[usize] { &self.branches }
    pub fn tag_indices(&self) -> &[usize] { &self.tags }
}

/// Shared exact ref identity lookup for commit badges and overflow menus.
/// Only row indices are retained; the source strings remain in the snapshot.
/// A weak identity invalidates this index on snapshot replacement or
/// Arc::make_mut favorite reordering, without keeping old history alive.
#[derive(Debug)]
pub struct GitRefLookup {
    source: Weak<GitHistorySnapshot>,
    branches: Vec<usize>,
    tags: Vec<usize>,
    current_local: Option<usize>,
}

impl GitRefLookup {
    pub fn new(history: &Arc<GitHistorySnapshot>) -> Self {
        let mut branches: Vec<_> = (0..history.branches.len()).collect();
        let mut tags: Vec<_> = (0..history.tags.len()).collect();
        let branch_key = |i: usize| {
            let row = &history.branches[i];
            (row.remote, row.name.as_str(), row.oid.as_str(), i)
        };
        let tag_key = |i: usize| {
            let row = &history.tags[i];
            (row.name.as_str(), row.oid.as_str(), i)
        };
        branches.sort_unstable_by(|&a, &b| branch_key(a).cmp(&branch_key(b)));
        tags.sort_unstable_by(|&a, &b| tag_key(a).cmp(&tag_key(b)));
        let current_local = history.branches.iter().position(|row| row.current && !row.remote);
        Self { source: Arc::downgrade(history), branches, tags, current_local }
    }

    pub fn belongs_to(&self, history: &Arc<GitHistorySnapshot>) -> bool {
        self.source.as_ptr() == Arc::as_ptr(history)
    }

    pub fn current_local<'a>(&self, history: &'a Arc<GitHistorySnapshot>) -> Option<&'a GitBranchRow> {
        if !self.belongs_to(history) { return None; }
        history.branches.get(self.current_local?)
    }

    pub fn branch<'a>(&self, history: &'a Arc<GitHistorySnapshot>, name: &str, remote: bool, oid: &str) -> Option<&'a GitBranchRow> {
        if !self.belongs_to(history) { return None; }
        let key = (remote, name, oid);
        let position = self.branches.partition_point(|&index| {
            let row = &history.branches[index];
            (row.remote, row.name.as_str(), row.oid.as_str()) < key
        });
        let row = history.branches.get(*self.branches.get(position)?)?;
        (row.remote == remote && row.name == name && row.oid == oid).then_some(row)
    }

    pub fn tag<'a>(&self, history: &'a Arc<GitHistorySnapshot>, name: &str, oid: &str) -> Option<&'a GitTagRow> {
        if !self.belongs_to(history) { return None; }
        let key = (name, oid);
        let position = self.tags.partition_point(|&index| {
            let row = &history.tags[index];
            (row.name.as_str(), row.oid.as_str()) < key
        });
        let row = history.tags.get(*self.tags.get(position)?)?;
        (row.name == name && row.oid == oid).then_some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn branch() -> GitBranchRow {
        GitBranchRow {
            name: "Feature/Cleanup".into(),
            current: false,
            tip: "abcdef12".into(),
            oid: "abcdef1234567890".into(),
            remote: false,
            favorite: false,
        }
    }
    fn tag() -> GitTagRow {
        GitTagRow {
            name: "v1.2.3".into(),
            tip: "d00dbeef".into(),
            oid: "d00dbeef0123456789".into(),
            object_oid: "d00dbeef0123456789".into(),
        }
    }
    fn commit() -> GitCommitRow {
        GitCommitRow {
            oid: "abcdef1234567890".into(),
            short: "abcdef12".into(),
            subject: "Fix staged diff rendering".into(),
            full_message: Some(Arc::from("Fix staged diff rendering")),
            author: "Alice Chen".into(),
            timestamp: 0,
            parents: 1,
            parent_ids: vec![],
            labels: vec!["refs/heads/main".into()],
        }
    }

    #[test]
    fn ref_projection_reuses_indices_without_owning_history_and_invalidates_on_favorite_sort() {
        let mut branches = Vec::new();
        let mut tags = Vec::new();
        for index in 0..4096 {
            let mut row = branch();
            row.name = format!("Feature/功能-{index:04}");
            row.remote = index % 2 == 0;
            row.current = index == 1;
            branches.push(row);
            let mut release = tag();
            release.name = format!("Release/版本-{index:04}");
            tags.push(release);
        }
        let mut history = Arc::new(GitHistorySnapshot {
            current: branches[1].name.clone(),
            repository_relative_root: Some(None),
            branches, tags, remotes: vec![], commits: vec![],
            truncated: false, scanned_commits: 0, scan_limit_reached: false,
            merged_branch_refs: vec![], merged_target_oid: None, selected_tip: None, tracking: None,
            revision_order: None, revision_order_reused: false,
        });
        for tab in [GitGraphRefTab::All, GitGraphRefTab::Local, GitGraphRefTab::Remote, GitGraphRefTab::Tags] {
            for raw in ["", "功能-01", "remote", "BRANCH:FEATURE", "tag:版本", "message:feature", "sha:abcd", "branch:", "tag:"] {
                let projection = GitRefProjection::new(&history, tab, raw);
                let query = GitGraphSearch::parse(raw);
                assert!(projection.matches(&history, tab, raw));
                assert_eq!(projection.branch_indices(), history.branches.iter().enumerate()
                    .filter_map(|(i,row)| (tab.shows_branch(row) && query.branch(row)).then_some(i)).collect::<Vec<_>>());
                assert_eq!(projection.tag_indices(), history.tags.iter().enumerate()
                    .filter_map(|(i,row)| (tab.shows_tag() && query.tag(row)).then_some(i)).collect::<Vec<_>>());
            }
        }
        let projection = Arc::new(GitRefProjection::new(&history, GitGraphRefTab::All, ""));
        let lookup = GitRefLookup::new(&history);
        assert_eq!(Arc::strong_count(&history), 1);
        // All rows retain their exact identities, including localized names.
        for row in &history.branches {
            assert!(std::ptr::eq(lookup.branch(&history, &row.name, row.remote, &row.oid).unwrap(), row));
            assert!(lookup.branch(&history, &row.name, !row.remote, &row.oid).is_none());
            assert!(lookup.branch(&history, &row.name, row.remote, "wrong").is_none());
        }
        for row in &history.tags {
            assert!(std::ptr::eq(lookup.tag(&history, &row.name, &row.oid).unwrap(), row));
            assert!(lookup.tag(&history, &row.name, "wrong").is_none());
        }
        let reused = Arc::clone(&projection);
        assert!(Arc::ptr_eq(&projection, &reused));
        assert_eq!(projection.branch_indices().len(), 4096);
        assert_eq!(projection.tag_indices().len(), 4096);
        assert!(!projection.matches(&history, GitGraphRefTab::Tags, ""));
        assert!(!projection.matches(&history, GitGraphRefTab::All, "branch:"));

        // Cosmetic favorites reorder the live inventory without a Git
        // history reload. Weak identity must still retire the old indices.
        let moved = history.branches[2049].name.clone();
        let updated = Arc::make_mut(&mut history);
        updated.branches[2049].favorite = true;
        updated.branches.sort_by(|a,b| b.current.cmp(&a.current).then(b.favorite.cmp(&a.favorite)).then_with(|| a.name.cmp(&b.name)));
        assert!(!projection.belongs_to(&history));
        assert!(!lookup.belongs_to(&history));
        assert!(lookup.branch(&history, &moved, false, "abcdef1234567890").is_none());
        let fresh_lookup = GitRefLookup::new(&history);
        let favorite = fresh_lookup.branch(&history, &moved, false, "abcdef1234567890").unwrap();
        assert!(favorite.favorite);
        let fresh = GitRefProjection::new(&history, GitGraphRefTab::All, "");
        assert!(fresh.belongs_to(&history));
        assert_eq!(history.branches[fresh.branch_indices()[1]].name, moved);
        assert_eq!(Arc::strong_count(&history), 1);
        let replaced = Arc::new((*history).clone());
        assert!(!fresh.belongs_to(&replaced));
        assert!(!fresh_lookup.belongs_to(&replaced));
    }

    #[test]
    fn ref_lookup_distinguishes_same_name_types_and_annotated_tag_objects() {
        let mut local = branch();
        local.name = "origin/main".into();
        local.current = true;
        let mut remote = local.clone();
        remote.remote = true;
        remote.current = false;
        remote.oid = "remote-oid".into();
        let mut tagged = tag();
        tagged.name = local.name.clone();
        tagged.oid = local.oid.clone();
        tagged.object_oid = "annotated-tag-object".into();
        let mut duplicate = tagged.clone();
        duplicate.object_oid = "second-object".into();
        let history = Arc::new(GitHistorySnapshot {
            current: local.name.clone(), repository_relative_root: Some(None),
            branches: vec![remote.clone(), local.clone()], tags: vec![tagged.clone(), duplicate],
            remotes: vec![], commits: vec![], truncated: false, scanned_commits: 0,
            scan_limit_reached: false, merged_branch_refs: vec![], merged_target_oid: None, selected_tip: None,
            tracking: None, revision_order: None, revision_order_reused: false,
        });
        let lookup = GitRefLookup::new(&history);
        assert!(lookup.branch(&history, &local.name, false, &local.oid).unwrap().current);
        assert!(std::ptr::eq(lookup.current_local(&history).unwrap(), &history.branches[1]));
        assert!(lookup.branch(&history, &remote.name, true, &remote.oid).unwrap().remote);
        assert!(lookup.branch(&history, &remote.name, true, &local.oid).is_none());
        assert!(lookup.branch(&history, "ORIGIN/main", false, &local.oid).is_none());
        assert_eq!(lookup.tag(&history, &tagged.name, &tagged.oid).unwrap().object_oid, tagged.object_oid);
        assert!(lookup.tag(&history, &tagged.name, &tagged.object_oid).is_none());
        let mut detached = Arc::new((*history).clone());
        Arc::make_mut(&mut detached).branches.iter_mut().for_each(|row| row.current = false);
        let detached_lookup = GitRefLookup::new(&detached);
        assert!(detached_lookup.current_local(&detached).is_none());
        assert!(lookup.current_local(&detached).is_none());
    }

    #[test]
    fn normalized_commit_fields_preserve_exact_unicode_scope_and_field_boundaries(){
        let mut row=commit();
        row.subject="FIX Straße İSTANBUL ΟΣ 中文".into();
        row.author="ÉLODIE".into();
        row.labels=vec!["refs/heads/功能分支".into(),"refs/tags/V2".into()];
        let mut remaining=4096;
        let normalized=NormalizedCommitSearch::bounded(&row,&mut remaining).unwrap();
        assert!(remaining<4096);
        for raw in ["","fix","STRASSE","straße","İSTANBUL","ος","ΟΣ","中文",
            "ÉLODIE v2","message:élodie","author:ÉLODIE","sha:ABCDEF",
            "commit:功能分支","branch:","tag:v2","message:中文 ÉLODIE","message:文É",
            "message:","commit:","author:","sha:"]
        {
            let query=GitGraphSearch::parse(raw);
            assert_eq!(normalized.matches(&query),query.commit(&row),"{raw}");
        }
        let mut too_small=1;
        assert!(NormalizedCommitSearch::bounded(&row,&mut too_small).is_none());
        assert_eq!(too_small,1);
        let mut charged=4096;
        assert!(normalized.charge(&mut charged));
        assert_eq!(charged,remaining);
        let mut unavailable=0;
        assert!(!normalized.charge(&mut unavailable));
        assert_eq!(unavailable,0);
        let mut boundary=commit();
        boundary.oid="tail".into();
        boundary.subject="HEAD".into();
        boundary.author=String::new();
        boundary.labels=vec!["ΟΣ".into(),"中文".into()];
        let mut budget=4096;
        let packed=NormalizedCommitSearch::bounded(&boundary,&mut budget).unwrap();
        for raw in ["tailhead","headος","ος中文","tail head","ΟΣ 中文","sha:tail","message:HEAD","author:","message:ος","commit:中文"] {
            let query=GitGraphSearch::parse(raw);
            assert_eq!(packed.matches(&query),query.commit(&boundary),"{raw}");
        }
    }

    #[test]
    fn incremental_narrowing_requires_provable_implication(){
        let query=GitGraphSearch::parse;
        assert!(query("message:fix rendering").narrows(&query("message:fi")));
        assert!(query("fix rendering").narrows(&query("render")));
        assert!(query("message:fix rendering").narrows(&query("message:render fix")));
        assert!(!query("message:fi").narrows(&query("message:fix")));
        assert!(!query("author:fix").narrows(&query("message:fix")));
        assert!(!query("fix").narrows(&query("fix rendering")));
        assert!(!query("branch:fix").narrows(&query("tag:fix")));
    }

    #[test]
    fn ref_tabs_isolate_local_remote_and_tags_without_changing_rows() {
        let local = branch();
        let mut remote = local.clone();
        remote.remote = true;
        let tag = tag();
        assert!(GitGraphRefTab::All.shows_branch(&local));
        assert!(GitGraphRefTab::All.shows_branch(&remote));
        assert!(GitGraphRefTab::All.shows_tag());
        assert!(GitGraphRefTab::Local.shows_branch(&local));
        assert!(!GitGraphRefTab::Local.shows_branch(&remote));
        assert!(!GitGraphRefTab::Local.shows_tag());
        assert!(GitGraphRefTab::Remote.shows_branch(&remote));
        assert!(!GitGraphRefTab::Remote.shows_branch(&local));
        assert!(!GitGraphRefTab::Remote.shows_tag());
        assert!(!GitGraphRefTab::Tags.shows_branch(&local));
        assert!(!GitGraphRefTab::Tags.shows_branch(&remote));
        assert!(GitGraphRefTab::Tags.shows_tag());
        assert!(GitGraphRefTab::Remote.needs_remote_history());
        assert!(GitGraphRefTab::All.needs_remote_history());
        assert!(!GitGraphRefTab::Local.needs_remote_history());
        assert_eq!(GitGraphRefTab::default(), GitGraphRefTab::Local);
        assert_eq!(tag.name, "v1.2.3");
    }

    #[test]
    fn unfiltered_keeps_all_rows() {
        let search = GitGraphSearch::parse("");
        assert!(!search.is_active());
        assert!(search.branch(&branch()));
        assert!(search.tag(&tag()));
        assert!(search.commit(&commit()));
    }

    #[test]
    fn case_insensitive_terms_can_match_subject_author_hash_and_refs() {
        assert!(GitGraphSearch::parse("staged ALICE").commit(&commit()));
        assert!(GitGraphSearch::parse("CLEANUP").branch(&branch()));
        assert!(GitGraphSearch::parse("v1.2").tag(&tag()));
        assert!(GitGraphSearch::parse("d00db").tag(&tag()));
        assert!(GitGraphSearch::parse("refs/heads/main").commit(&commit()));
        assert!(GitGraphSearch::parse("missing").commit(&commit()) == false);
    }

    #[test]
    fn prefix_scopes_restrict_which_rows_are_visible() {
        let branch_query = GitGraphSearch::parse("branch:cleanup");
        assert!(branch_query.branch(&branch()));
        assert!(!branch_query.commit(&commit()));
        assert!(!branch_query.tag(&tag()));
        let tag_query = GitGraphSearch::parse("tag:v1");
        assert!(tag_query.tag(&tag()));
        assert!(!tag_query.branch(&branch()));
        let author_query = GitGraphSearch::parse("author:alice");
        assert!(author_query.commit(&commit()));
        assert!(!author_query.branch(&branch()));
        let sha_query = GitGraphSearch::parse("sha:ABCDEF12");
        assert!(sha_query.commit(&commit()));
        assert!(!sha_query.tag(&tag()));
        assert!(GitGraphSearch::parse("message:staged diff").commit(&commit()));
        assert!(!GitGraphSearch::parse("message:alice").commit(&commit()));
        assert!(GitGraphSearch::parse("commit:alice").commit(&commit()));
    }

    #[test]
    fn prefix_without_terms_only_shows_requested_category() {
        assert!(GitGraphSearch::parse("tag:").tag(&tag()));
        assert!(!GitGraphSearch::parse("tag:").commit(&commit()));
        assert!(GitGraphSearch::parse("branch:").branch(&branch()));
    }

    #[test]
    fn full_history_requires_nonempty_commit_terms_and_checks_full_message() {
        assert!(!GitGraphSearch::parse("  ").can_search_commits());
        assert!(!GitGraphSearch::parse("branch:feature").can_search_commits());
        assert!(!GitGraphSearch::parse("tag:v1").can_search_commits());
        assert!(!GitGraphSearch::parse("author:").can_search_commits());
        assert!(GitGraphSearch::parse("author:alice").can_search_commits());
        assert!(GitGraphSearch::parse("message:rare token").commit_fields(
            "1234567890abcdef",
            "Short subject\n\nA rare token is only in the body",
            "Bob",
            &[],
        ));
        assert!(!GitGraphSearch::parse("message:bob").commit_fields(
            "1234567890abcdef",
            "Short subject",
            "Bob",
            &[]
        ));
    }
}
