//! Read-only literal search of immutable comparison projections.
use crate::editor_search::EditorSearch;
use crate::git_file_split_diff::{
    GitDiffCell, GitDiffCellKind, GitSplitDiffRow, GitUnifiedPatchRow,
};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareFindLane {
    Left,
    Right,
    Both,
    Unified,
}

impl CompareFindLane {
    pub fn includes(self, lane: Self) -> bool {
        self == lane || (self == Self::Both && matches!(lane, Self::Left | Self::Right))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareFindHit {
    pub source: usize,
    pub lane: CompareFindLane,
    pub bytes: Range<usize>,
}

#[derive(Clone)]
pub enum CompareSearchDocument {
    Split(Arc<Vec<GitSplitDiffRow>>),
    Unified(Arc<Vec<GitDiffCell>>),
    Patch(Arc<Vec<GitUnifiedPatchRow>>),
}

impl CompareSearchDocument {
    /// Search both versions in visual source order. Identical context shared
    /// by two lanes counts once, but highlights both. Changed lanes are
    /// separate hits. Hunk headers and synthetic metadata are not code.
    pub fn matches(&self, search: &EditorSearch) -> Vec<CompareFindHit> {
        let mut hits = Vec::new();
        if search.query().is_empty() {
            return hits;
        }
        let mut add =
            |source, lane, cell: &GitDiffCell| {
                hits.extend(search.matches_text(&cell.text).into_iter().map(|bytes| {
                    CompareFindHit {
                        source,
                        lane,
                        bytes,
                    }
                }));
            };
        match self {
            Self::Split(rows) => {
                for (source, row) in rows.iter().enumerate() {
                    if let (Some(old), Some(new)) = (&row.old, &row.new) {
                        if old.kind == GitDiffCellKind::Context
                            && new.kind == GitDiffCellKind::Context
                            && old.text == new.text
                        {
                            add(source, CompareFindLane::Both, old);
                            continue;
                        }
                    }
                    if let Some(old) = &row.old {
                        add(source, CompareFindLane::Left, old);
                    }
                    if let Some(new) = &row.new {
                        add(source, CompareFindLane::Right, new);
                    }
                }
            }
            Self::Unified(rows) => {
                for (source, cell) in rows.iter().enumerate() {
                    if cell.line > 0 {
                        add(source, CompareFindLane::Unified, cell);
                    }
                }
            }
            Self::Patch(rows) => {
                for (source, row) in rows.iter().enumerate() {
                    if !row.metadata {
                        add(source, CompareFindLane::Unified, &row.cell);
                    }
                }
            }
        }
        hits
    }

    pub fn text_for(&self, hit: &CompareFindHit) -> Option<&str> {
        let cell = match self {
            Self::Split(rows) => {
                let row = rows.get(hit.source)?;
                match hit.lane {
                    CompareFindLane::Left | CompareFindLane::Both => row.old.as_ref()?,
                    CompareFindLane::Right => row.new.as_ref()?,
                    CompareFindLane::Unified => return None,
                }
            }
            Self::Unified(rows) => rows.get(hit.source)?,
            Self::Patch(rows) => &rows.get(hit.source)?.cell,
        };
        Some(&cell.text)
    }
}

/// Cache match offsets by immutable projection, term and case flag. The
/// visible row renderer uses a binary lookup instead of rescanning strings.
#[derive(Default)]
pub struct CompareSearch {
    query: String,
    case_sensitive: bool,
    hits: Vec<CompareFindHit>,
    current: Option<usize>,
}

impl CompareSearch {
    pub fn update(
        &mut self,
        doc: &CompareSearchDocument,
        query: &str,
        case_sensitive: bool,
    ) -> bool {
        if self.query == query && self.case_sensitive == case_sensitive {
            return false;
        }
        self.query = query.to_owned();
        self.case_sensitive = case_sensitive;
        self.hits = doc.matches(&EditorSearch::new(query, case_sensitive));
        self.current = (!self.hits.is_empty()).then_some(0);
        true
    }

    pub fn count(&self) -> usize {
        self.hits.len()
    }
    pub fn current(&self) -> Option<usize> {
        self.current
    }
    pub fn hit(&self) -> Option<&CompareFindHit> {
        self.hits.get(self.current?)
    }

    /// Select an exact visual-order match, or clear the active highlight
    /// while retaining all other ranges (for a match on a different page).
    pub fn select(&mut self, current: Option<usize>) -> bool {
        let current = current.filter(|&index| index < self.hits.len());
        if self.current == current {
            return false;
        }
        self.current = current;
        true
    }

    pub fn step(&mut self, previous: bool) -> bool {
        let len = self.hits.len();
        if len == 0 {
            return false;
        }
        self.current = Some(match self.current {
            Some(index) if previous => {
                if index == 0 {
                    len - 1
                } else {
                    index - 1
                }
            }
            Some(index) => (index + 1) % len,
            None if previous => len - 1,
            None => 0,
        });
        true
    }

    pub fn ranges(&self, source: usize, lane: CompareFindLane) -> Vec<(Range<usize>, bool)> {
        let begin = self.hits.partition_point(|hit| hit.source < source);
        let end = self.hits.partition_point(|hit| hit.source <= source);
        self.hits[begin..end]
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| {
                hit.lane
                    .includes(lane)
                    .then(|| (hit.bytes.clone(), self.current == Some(begin + index)))
            })
            .collect()
    }
}

/// Split overlapping diff/search highlights into sorted, non-overlapping
/// ranges. Search wins only over the intersecting characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareHighlight {
    Diff,
    Search,
    Current,
}

pub fn compare_highlights(
    diff: &[Range<usize>],
    search: &[(Range<usize>, bool)],
) -> Vec<(Range<usize>, CompareHighlight)> {
    if search.is_empty() {
        return diff
            .iter()
            .cloned()
            .map(|r| (r, CompareHighlight::Diff))
            .collect();
    }
    let mut edges: Vec<_> = diff
        .iter()
        .flat_map(|r| [r.start, r.end])
        .chain(search.iter().flat_map(|(r, _)| [r.start, r.end]))
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut out: Vec<(Range<usize>, CompareHighlight)> = Vec::new();
    for pair in edges.windows(2) {
        let start = pair[0];
        let end = pair[1];
        let si = search.partition_point(|(r, _)| r.end <= start);
        let di = diff.partition_point(|r| r.end <= start);
        let kind = if let Some((_, active)) = search.get(si).filter(|(r, _)| r.start <= start) {
            if *active {
                CompareHighlight::Current
            } else {
                CompareHighlight::Search
            }
        } else if diff.get(di).is_some_and(|r| r.start <= start) {
            CompareHighlight::Diff
        } else {
            continue;
        };
        if let Some((last, last_kind)) = out.last_mut() {
            if last.end == start && *last_kind == kind {
                last.end = end;
                continue;
            }
        }
        out.push((start..end, kind));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_file_split_diff::{
        align_git_file_patch, expand_git_patch_to_full_file, flatten_full_file_rows,
        project_unified_patch, split_context_folds, CompareContextProjection, CompareDisplayRow,
    };

    #[test]
    fn all_four_modes_search_both_sides_and_full_context() {
        let old: Vec<_> = (0..80).map(|i| format!("line {i}")).collect();
        let mut old = old;
        old[18] = "needle hidden".into();
        old[40] = "let needle = \"old \u{4e2d}\u{1f600}\";".into();
        let mut new = old.clone();
        new[40] = "let NEEDLE = \"new \u{4e2d}\u{1f601}\";".into();
        let patch = format!("@@ -41 +41 @@\n-{}\n+{}\n", old[40], new[40]);
        let diff = align_git_file_patch(&patch);
        let full = expand_git_patch_to_full_file(
            &patch,
            &(old.join("\n") + "\n"),
            &(new.join("\n") + "\n"),
        )
        .unwrap();
        let query = EditorSearch::new("needle", false);
        let docs = [
            (CompareSearchDocument::Split(Arc::new(diff.rows.clone())), 2),
            (
                CompareSearchDocument::Patch(Arc::new(
                    project_unified_patch(&patch, &diff.rows).unwrap(),
                )),
                2,
            ),
            (CompareSearchDocument::Split(Arc::new(full.rows.clone())), 3),
            (
                CompareSearchDocument::Unified(Arc::new(flatten_full_file_rows(&full))),
                3,
            ),
        ];
        for (doc, count) in docs {
            let hits = doc.matches(&query);
            assert_eq!(hits.len(), count);
            for hit in hits {
                assert_eq!(
                    &doc.text_for(&hit).unwrap()[hit.bytes].to_lowercase(),
                    "needle"
                );
            }
        }
        let doc = CompareSearchDocument::Split(Arc::new(full.rows.clone()));
        let hits = doc.matches(&query);
        assert_eq!(hits[0].source, 18);
        assert_eq!(hits[0].lane, CompareFindLane::Both);
        assert_eq!(hits[1].lane, CompareFindLane::Left);
        assert_eq!(hits[2].lane, CompareFindLane::Right);
        assert_eq!(doc.matches(&EditorSearch::new("needle", true)).len(), 2);
        assert_eq!(doc.matches(&EditorSearch::new("\u{1f601}", true)).len(), 1);
        let mut projection =
            CompareContextProjection::new(full.rows.len(), split_context_folds(&full.rows));
        assert!(matches!(
            projection.rows()[projection.display_for_source(18).unwrap()],
            CompareDisplayRow::Fold {
                expanded: false,
                ..
            }
        ));
        assert!(projection.reveal_source(18));
        assert_eq!(
            projection.rows()[projection.display_for_source(18).unwrap()],
            CompareDisplayRow::Source(18)
        );
        assert!(!projection.reveal_source(18));
    }

    #[test]
    fn query_cache_wrap_and_lane_lookup_preserve_utf8_ranges() {
        let view = align_git_file_patch("@@ -1 +1 @@\n-A \u{4e2d} A\n+a \u{4e2d} a\n");
        let doc = CompareSearchDocument::Split(Arc::new(view.rows));
        let mut search = CompareSearch::default();
        assert!(search.update(&doc, "a", false));
        assert_eq!(search.count(), 4);
        assert_eq!(search.current(), Some(0));
        assert!(!search.update(&doc, "a", false));
        assert!(search.step(true));
        assert_eq!(search.current(), Some(3));
        assert!(search.step(false));
        assert_eq!(search.current(), Some(0));
        let hit = search.hit().unwrap();
        assert!(search.ranges(hit.source, hit.lane)[0].1);
        assert!(search.update(&doc, "\u{4e2d}", true));
        assert_eq!(search.count(), 2);
        assert_eq!(
            &doc.text_for(search.hit().unwrap()).unwrap()[search.hit().unwrap().bytes.clone()],
            "\u{4e2d}"
        );
        assert!(search.update(&doc, "missing", false));
        assert_eq!(search.current(), None);
        assert!(!search.step(false));
    }

    #[test]
    fn overlapping_search_and_diff_styles_are_non_overlapping() {
        assert_eq!(
            compare_highlights(&[1..5, 9..10], &[(3..7, false), (8..10, true)]),
            vec![
                (1..3, CompareHighlight::Diff),
                (3..7, CompareHighlight::Search),
                (8..10, CompareHighlight::Current)
            ]
        );
        assert_eq!(
            compare_highlights(&[1..5], &[]),
            vec![(1..5, CompareHighlight::Diff)]
        );
    }
}
