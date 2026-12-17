//! Bounded LRU of immutable committed-file previews for one comparison snapshot.
use crate::git_branch_compare::BranchFileComparison;
use std::collections::VecDeque;
use std::sync::Arc;

const MAX_PREVIEWS: usize = 16;
const MAX_RETAINED_BYTES: usize = 8 * 1024 * 1024;

struct Entry<T> {
    index: usize,
    value: Arc<T>,
    bytes: usize,
}

pub struct CommittedPreviewCache<T> {
    scope: Option<(u64, Arc<BranchFileComparison>)>,
    entries: VecDeque<Entry<T>>,
    all_preview: Option<Arc<T>>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl<T> Default for CommittedPreviewCache<T> {
    fn default() -> Self {
        Self::with_limits(MAX_PREVIEWS, MAX_RETAINED_BYTES)
    }
}

impl<T> CommittedPreviewCache<T> {
    fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            scope: None,
            entries: VecDeque::new(),
            all_preview: None,
            bytes: 0,
            max_entries,
            max_bytes,
        }
    }

    pub fn clear(&mut self) {
        self.scope = None;
        self.entries.clear();
        self.all_preview = None;
        self.bytes = 0;
    }

    /// An Arc identity, not just a SHA or file index, separates refreshed
    /// comparisons, repositories, directions and Graph invocations.
    pub fn bind(&mut self, generation: u64, snapshot: &Arc<BranchFileComparison>) {
        if self.scope.as_ref().is_some_and(|(current, expected)| {
            *current == generation && Arc::ptr_eq(expected, snapshot)
        }) {
            return;
        }
        self.clear();
        self.scope = Some((generation, snapshot.clone()));
    }

    fn valid_scope(&self, generation: u64, snapshot: &Arc<BranchFileComparison>) -> bool {
        self.scope.as_ref().is_some_and(|(current, expected)| {
            *current == generation && Arc::ptr_eq(expected, snapshot)
        })
    }

    fn valid(&self, generation: u64, snapshot: &Arc<BranchFileComparison>, index: usize) -> bool {
        index < snapshot.files.len() && self.valid_scope(generation, snapshot)
    }

    pub fn get_all(
        &self,
        generation: u64,
        snapshot: &Arc<BranchFileComparison>,
    ) -> Option<Arc<T>> {
        self.valid_scope(generation, snapshot)
            .then(|| self.all_preview.clone())
            .flatten()
    }

    pub fn insert_all(
        &mut self,
        generation: u64,
        snapshot: &Arc<BranchFileComparison>,
        value: Arc<T>,
    ) -> bool {
        if !self.valid_scope(generation, snapshot) {
            return false;
        }
        self.all_preview = Some(value);
        true
    }

    /// Read-only view of the exact immutable comparison's resident previews.
    /// Inspecting a Tab must not change LRU order or request a new preview.
    pub fn resident_previews(
        &self,
        generation: u64,
        snapshot: &Arc<BranchFileComparison>,
    ) -> Vec<(usize, &T)> {
        let mut entries: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| self.valid(generation, snapshot, entry.index))
            .map(|entry| (entry.index, entry.value.as_ref()))
            .collect();
        entries.sort_unstable_by_key(|(index, _)| *index);
        entries
    }

    pub fn get(
        &mut self,
        generation: u64,
        snapshot: &Arc<BranchFileComparison>,
        index: usize,
    ) -> Option<Arc<T>> {
        if !self.valid(generation, snapshot, index) {
            return None;
        }
        let position = self.entries.iter().position(|entry| entry.index == index)?;
        let entry = self.entries.remove(position)?;
        let value = entry.value.clone();
        self.entries.push_back(entry);
        Some(value)
    }

    /// Stale workers cannot rebind a cache; only a new foreground request
    /// may bind its current snapshot. Oversized values remain displayable
    /// but are not retained for subsequent visits.
    pub fn insert(
        &mut self,
        generation: u64,
        snapshot: &Arc<BranchFileComparison>,
        index: usize,
        value: Arc<T>,
        bytes: usize,
    ) -> bool {
        if !self.valid(generation, snapshot, index) || self.max_entries == 0 {
            return false;
        }
        if let Some(position) = self.entries.iter().position(|entry| entry.index == index) {
            if let Some(old) = self.entries.remove(position) {
                self.bytes -= old.bytes;
            }
        }
        let bytes = bytes.max(1);
        if bytes > self.max_bytes {
            return false;
        }
        while self.entries.len() >= self.max_entries || self.bytes > self.max_bytes - bytes {
            let Some(old) = self.entries.pop_front() else {
                return false;
            };
            self.bytes -= old.bytes;
        }
        self.bytes += bytes;
        self.entries.push_back(Entry {
            index,
            value,
            bytes,
        });
        true
    }
}

/// Project the pinned comparison's file inventory and only resident patch
/// previews. Selected text wins over the cache for that file; no Git command,
/// disk read, selection change, LRU touch or speculative preview is performed.
pub fn loaded_comparison_text<T, F>(
    snapshot: &Arc<BranchFileComparison>,
    generation: u64,
    cache: &CommittedPreviewCache<T>,
    selected: Option<(usize, &str)>,
    patch_text: F,
    max_bytes: usize,
) -> Option<String>
where
    F: for<'a> Fn(&'a T) -> &'a str,
{
    const OMITTED: &str = "[Snapshot size limit reached; some file names or previews omitted]\n";
    const HEADER: &str = "[Pinned comparison: file names and loaded patch previews only]\n";
    if max_bytes < HEADER.len() + OMITTED.len() {
        return None;
    }
    let budget = max_bytes - OMITTED.len();
    let mut text = String::from(HEADER);
    let mut omitted = false;
    let mut included = vec![false; snapshot.files.len()];
    // Reserve the selected preview before listing other files. An oversized
    // patch can still be found by name in the file inventory.
    let mut append_patch = |index: usize, patch: &str| {
        let Some(file) = snapshot.files.get(index) else {
            return;
        };
        let header = format!("\nFile: {}\n", file.display_path());
        if header.len().saturating_add(patch.len()).saturating_add(1)
            <= budget.saturating_sub(text.len())
        {
            text.push_str(&header);
            text.push_str(patch);
            text.push('\n');
            included[index] = true;
        } else {
            omitted = true;
        }
    };
    if let Some((index, patch)) = selected {
        append_patch(index, patch);
    }
    for (index, preview) in cache.resident_previews(generation, snapshot) {
        if selected.is_some_and(|(selected_index, _)| selected_index == index) {
            continue;
        }
        append_patch(index, patch_text(preview));
    }
    drop(append_patch);

    let inventory_header = "\nCompared files (names only for unloaded previews):\n";
    if inventory_header.len() <= budget.saturating_sub(text.len()) {
        text.push_str(inventory_header);
        for (index, file) in snapshot.files.iter().enumerate() {
            let line = format!(
                "{} {}{}\n",
                file.status,
                file.display_path(),
                if included[index] {
                    " [preview included]"
                } else {
                    " [preview not included]"
                }
            );
            if line.len() > budget.saturating_sub(text.len()) {
                omitted = true;
                break;
            }
            text.push_str(&line);
        }
    } else {
        omitted = true;
    }
    if omitted {
        text.push_str(OMITTED);
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_branch_compare::{CompareDirection, ComparedFile, ComparisonBasis};

    fn snapshot() -> Arc<BranchFileComparison> {
        Arc::new(BranchFileComparison {
            current_branch: "main".into(),
            selected_branch: "topic".into(),
            direction: CompareDirection::CurrentToSelected,
            basis: ComparisonBasis::BranchTips,
            merge_base_oid: "base".into(),
            source_oid: "source".into(),
            source_branch: "main".into(),
            target_oid: "target".into(),
            target_branch: "topic".into(),
            ahead: 1,
            behind: 0,
            files: (0..32)
                .map(|i| ComparedFile {
                    old_path: Some(format!("file-{i}").into()),
                    new_path: Some(format!("file-{i}").into()),
                    status: "M",
                })
                .collect(),
        })
    }

    #[test]
    fn repeated_file_reuses_exact_arc_and_promotes_lru() {
        let mut cache = CommittedPreviewCache::with_limits(2, 128);
        let snap = snapshot();
        cache.bind(1, &snap);
        let first = Arc::new("first");
        assert!(cache.insert(1, &snap, 0, first.clone(), 32));
        assert!(cache.insert(1, &snap, 1, Arc::new("second"), 32));
        assert!(Arc::ptr_eq(&cache.get(1, &snap, 0).unwrap(), &first));
        assert!(cache.insert(1, &snap, 2, Arc::new("third"), 32));
        assert!(cache.get(1, &snap, 1).is_none());
        assert!(Arc::ptr_eq(&cache.get(1, &snap, 0).unwrap(), &first));
        assert_eq!(cache.bytes, 64);
    }

    #[test]
    fn byte_budget_evicts_and_oversized_preview_is_not_retained() {
        let mut cache = CommittedPreviewCache::with_limits(16, 100);
        let snap = snapshot();
        cache.bind(1, &snap);
        assert!(cache.insert(1, &snap, 0, Arc::new("one"), 40));
        assert!(cache.insert(1, &snap, 1, Arc::new("two"), 40));
        assert!(cache.insert(1, &snap, 2, Arc::new("three"), 70));
        assert_eq!(cache.bytes, 70);
        assert_eq!(cache.entries.len(), 1);
        assert!(!cache.insert(1, &snap, 3, Arc::new("big"), 101));
        assert_eq!(cache.bytes, 70);
        assert!(cache.insert(1, &snap, 2, Arc::new("replace"), 20));
        assert_eq!(cache.bytes, 20);
        assert_eq!(*cache.get(1, &snap, 2).unwrap(), "replace");
    }

    #[test]
    fn refresh_generation_close_and_stale_worker_are_isolated() {
        let mut cache = CommittedPreviewCache::default();
        let snap = snapshot();
        let same_content_new_snapshot = Arc::new((*snap).clone());
        cache.bind(1, &snap);
        assert!(cache.insert(1, &snap, 0, Arc::new(1), 1));
        assert!(cache.get(2, &snap, 0).is_none());
        assert!(cache.get(1, &same_content_new_snapshot, 0).is_none());
        cache.bind(1, &snap);
        assert_eq!(*cache.get(1, &snap, 0).unwrap(), 1);
        cache.bind(1, &same_content_new_snapshot);
        assert_eq!(cache.bytes, 0);
        assert!(!cache.insert(1, &snap, 0, Arc::new(2), 1));
        assert!(cache.insert(1, &same_content_new_snapshot, 0, Arc::new(3), 1));
        cache.bind(2, &same_content_new_snapshot);
        assert!(cache.get(2, &same_content_new_snapshot, 0).is_none());
        assert!(!cache.insert(1, &same_content_new_snapshot, 0, Arc::new(4), 1));
        assert!(!cache.insert(2, &same_content_new_snapshot, 32, Arc::new(5), 1));
        cache.clear();
        assert!(!cache.insert(2, &same_content_new_snapshot, 0, Arc::new(6), 1));
    }

    #[test]
    fn default_cache_never_exceeds_entry_limit() {
        let mut cache = CommittedPreviewCache::default();
        let snap = snapshot();
        cache.bind(1, &snap);
        for i in 0..32 {
            assert!(cache.insert(1, &snap, i, Arc::new(i), 1024));
        }
        assert_eq!(cache.entries.len(), MAX_PREVIEWS);
        assert_eq!(cache.bytes, MAX_PREVIEWS * 1024);
        assert!(cache.get(1, &snap, 15).is_none());
        assert_eq!(*cache.get(1, &snap, 16).unwrap(), 16);
    }

    #[test]
    fn mcp_resident_diff_includes_selected_cached_and_unloaded_file_names() {
        let snap = snapshot();
        let mut cache = CommittedPreviewCache::with_limits(4, 1024);
        cache.bind(3, &snap);
        assert!(cache.insert(3, &snap, 2, Arc::new("older selected patch"), 50));
        assert!(cache.insert(3, &snap, 7, Arc::new("cached unique change"), 50));
        let before: Vec<_> = cache.entries.iter().map(|entry| entry.index).collect();
        let text = loaded_comparison_text(
            &snap,
            3,
            &cache,
            Some((2, "current selected patch")),
            |text| *text,
            16_384,
        )
        .unwrap();
        assert!(text.contains("current selected patch"));
        assert!(!text.contains("older selected patch"));
        assert!(text.contains("cached unique change"));
        assert!(text.contains("file-31 [preview not included]"));
        assert_eq!(
            before,
            cache
                .entries
                .iter()
                .map(|entry| entry.index)
                .collect::<Vec<_>>()
        );
        let other = Arc::new((*snap).clone());
        let stale = loaded_comparison_text(&other, 3, &cache, None, |text| *text, 16_384).unwrap();
        assert!(!stale.contains("cached unique change"));
        let old_generation =
            loaded_comparison_text(&snap, 4, &cache, None, |text| *text, 16_384).unwrap();
        assert!(!old_generation.contains("cached unique change"));
    }

    #[test]
    fn mcp_resident_diff_is_bounded_and_marks_omitted_previews() {
        let snap = snapshot();
        let mut cache = CommittedPreviewCache::<String>::default();
        cache.bind(1, &snap);
        assert!(cache.insert(1, &snap, 1, Arc::new("cached".into()), 10));
        let large = "編譯".repeat(1024);
        let text = loaded_comparison_text(&snap, 1, &cache, Some((0, &large)), String::as_str, 512)
            .unwrap();
        assert!(text.len() <= 512);
        assert!(text.contains("cached"));
        assert!(!text.contains(&large));
        assert!(text.contains("Snapshot size limit reached"));
    }
}
