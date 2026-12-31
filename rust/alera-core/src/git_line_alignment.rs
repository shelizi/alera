//! Shared display-only alignment of changed Git lines for both desktop editions.
//! Never changes patch semantics, line numbers, or the source documents.
//! Every input line is emitted exactly once and in source order.
// Match replacement lines by content rather than their position in a +/- hunk.
// One inserted line must not shift every subsequent character highlight.
const MAX_LINE_ALIGNMENT_CELLS: usize = 4096;
const MAX_LINE_SIMILARITY_CELLS: usize = 4096;
const MAX_LONG_LINE_WORK: usize = 4_194_304;

// Pre-decode UTF-8 exactly once per line, not once for every candidate pairing.
struct PreparedDiffLine<'a> {
    raw: &'a str,
    chars: Vec<char>,
}

impl<'a> PreparedDiffLine<'a> {
    fn new(raw: &'a str) -> Self {
        Self {
            raw,
            chars: raw.trim().chars().collect(),
        }
    }
}

// Reuse the dynamic-programming storage for all comparisons in one hunk.
struct SimilarityScratch {
    previous: Vec<usize>,
    current: Vec<usize>,
    long_line_work: usize,
}

impl Default for SimilarityScratch {
    fn default() -> Self {
        Self {
            previous: Vec::new(),
            current: Vec::new(),
            long_line_work: MAX_LONG_LINE_WORK,
        }
    }
}

impl SimilarityScratch {
    fn lcs(&mut self, a: &[char], b: &[char]) -> usize {
        if a.is_empty() || b.is_empty() {
            return 0;
        }
        // LCS is symmetric; use the shorter side as the DP row width.
        let (longer, shorter) = if a.len() >= b.len() { (a, b) } else { (b, a) };
        let width = shorter.len() + 1;
        self.previous.resize(width, 0);
        self.current.resize(width, 0);
        self.previous[..width].fill(0);
        for &ch in longer.iter().rev() {
            self.current[shorter.len()] = 0;
            for j in (0..shorter.len()).rev() {
                self.current[j] = if ch == shorter[j] {
                    1 + self.previous[j + 1]
                } else {
                    self.previous[j].max(self.current[j + 1])
                };
            }
            std::mem::swap(&mut self.current, &mut self.previous);
        }
        self.previous[0]
    }
}

fn line_similarity_score(
    left: &PreparedDiffLine<'_>,
    right: &PreparedDiffLine<'_>,
    scratch: &mut SimilarityScratch,
) -> i32 {
    if left.raw == right.raw {
        return 2000; // Preserve exact matches even in otherwise ambiguous hunks.
    }
    let left = left.chars.as_slice();
    let right = right.chars.as_slice();
    if left.is_empty() || right.is_empty() {
        return 0;
    }
    let mut prefix = 0;
    while prefix < left.len() && prefix < right.len() && left[prefix] == right[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < left.len() - prefix
        && suffix < right.len() - prefix
        && left[left.len() - suffix - 1] == right[right.len() - suffix - 1]
    {
        suffix += 1;
    }
    let anchored = prefix + suffix;
    // An optimal LCS can always include the common prefix and suffix.
    // Skip their DP cells, preserving the original similarity score exactly.
    let lcs = if left.len().saturating_mul(right.len()) <= MAX_LINE_SIMILARITY_CELLS {
        anchored
            + scratch.lcs(
                &left[prefix..left.len() - suffix],
                &right[prefix..right.len() - suffix],
            )
    } else if anchored >= 32
        && left.len().saturating_add(right.len()) <= crate::git_intraline::MAX_MYERS_CHARS
        && scratch.long_line_work > 0
    {
        anchored
            + crate::git_intraline::bounded_equal_runs(
                left.len() - prefix - suffix,
                right.len() - prefix - suffix,
                |i, j| left[prefix + i] == right[prefix + j],
                &mut scratch.long_line_work,
            )
            .map_or(0, |runs| runs.into_iter().map(|(_, _, len)| len).sum())
    } else {
        // Oversized or distant lines retain the previous cheap fallback.
        anchored
    };

    let score = (200 * (7 * lcs + 3 * anchored) / (left.len() + right.len())) as i32;
    if score >= 480 {
        score
    } else {
        0
    }
}

pub fn align_changed_lines(left: &[&str], right: &[&str]) -> Vec<(Option<usize>, Option<usize>)> {
    // A one-sided hunk needs neither Unicode decoding nor similarity DP.
    if left.is_empty() {
        return (0..right.len()).map(|index| (None, Some(index))).collect();
    }
    if right.is_empty() {
        return (0..left.len()).map(|index| (Some(index), None)).collect();
    }
    if left.len().saturating_mul(right.len()) > MAX_LINE_ALIGNMENT_CELLS {
        return align_large_change_block(left, right);
    }
    let height = left.len();
    let width = right.len();
    let stride = width + 1;
    let prepared_left: Vec<_> = left
        .iter()
        .map(|&text| PreparedDiffLine::new(text))
        .collect();
    let prepared_right: Vec<_> = right
        .iter()
        .map(|&text| PreparedDiffLine::new(text))
        .collect();
    let mut scratch = SimilarityScratch::default();
    let mut scores = vec![0i32; height * width];
    let mut best = vec![0i32; (height + 1) * stride];
    for i in (0..height).rev() {
        for j in (0..width).rev() {
            let score = line_similarity_score(&prepared_left[i], &prepared_right[j], &mut scratch);
            scores[i * width + j] = score;
            let pair = if score > 0 {
                score + best[(i + 1) * stride + j + 1]
            } else {
                0
            };
            best[i * stride + j] = pair
                .max(best[(i + 1) * stride + j])
                .max(best[i * stride + j + 1]);
        }
    }

    let mut result = Vec::with_capacity(height + width);
    let (mut i, mut j) = (0, 0);
    while i < height || j < width {
        if i == height {
            result.push((None, Some(j)));
            j += 1;
            continue;
        }
        if j == width {
            result.push((Some(i), None));
            i += 1;
            continue;
        }
        let score = scores[i * width + j];
        let skip_left = best[(i + 1) * stride + j];
        let skip_right = best[i * stride + j + 1];
        if score > 0 && score + best[(i + 1) * stride + j + 1] >= skip_left.max(skip_right) {
            result.push((Some(i), Some(j)));
            i += 1;
            j += 1;
        } else if skip_left >= skip_right {
            result.push((Some(i), None));
            i += 1;
        } else {
            result.push((None, Some(j)));
            j += 1;
        }
    }
    result
}

/// Whether a character comparison of two lines says anything useful.
pub fn lines_are_similar(left: &str, right: &str) -> bool {
    line_similarity_score(
        &PreparedDiffLine::new(left),
        &PreparedDiffLine::new(right),
        &mut SimilarityScratch::default(),
    ) > 0
}

/// One visual row of a changed block. Rows whose sides are not `similar` only
/// share a line on screen, so their characters must not be compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideBySideLine {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub similar: bool,
}

/// Letters and digits a pair must share to be worth one more gap on screen.
const SIDE_BY_SIDE_GAP_COST: i64 = 16;
/// Earlier runs considered for each run of pairs, which bounds large blocks.
const SIDE_BY_SIDE_LOOKBACK: usize = 64;

/// What a pair is worth: the letters and digits of its shorter line, weighted
/// by similarity. A lone `},` or `context,` is worth next to nothing.
fn pair_value(left: &str, right: &str) -> i64 {
    let count = |line: &str| line.chars().filter(|c| c.is_alphanumeric()).count();
    let shared = count(left).min(count(right)) as i64;
    if left.trim() == right.trim() {
        return shared;
    }
    let same = left
        .trim()
        .chars()
        .zip(right.trim().chars())
        .take_while(|(a, b)| a == b)
        .filter(|(a, _)| a.is_alphanumeric())
        .count() as i64;
    (shared + same) / 2
}

/// Rows for a side-by-side view. Pairs of similar lines are kept while they are
/// worth the gaps they need. All other lines start at the same row on both
/// sides instead of leaving a gap opposite each of them.
pub fn side_by_side_lines(left: &[&str], right: &[&str]) -> Vec<SideBySideLine> {
    /// Consecutive pairs with the same distance between their line indices.
    struct Run {
        shift: i64,
        value: i64,
        best: i64,
        previous: Option<usize>,
        pairs: Vec<(usize, usize)>,
    }
    let gap = |a: i64, b: i64| if a == b { 0 } else { SIDE_BY_SIDE_GAP_COST };
    let mut runs: Vec<Run> = Vec::new();
    for (old, new) in align_changed_lines(left, right) {
        let (Some(old), Some(new)) = (old, new) else {
            continue;
        };
        let shift = new as i64 - old as i64;
        if runs.last().is_none_or(|run| run.shift != shift) {
            runs.push(Run {
                shift,
                value: 0,
                best: 0,
                previous: None,
                pairs: Vec::new(),
            });
        }
        let run = runs.last_mut().expect("a run was just added");
        run.value += pair_value(left[old], right[new]);
        run.pairs.push((old, new));
    }
    for index in 0..runs.len() {
        let shift = runs[index].shift;
        let mut best = -gap(0, shift);
        let mut previous = None;
        let first = index.saturating_sub(SIDE_BY_SIDE_LOOKBACK);
        for (earlier, run) in runs[..index].iter().enumerate().skip(first) {
            let total = run.best - gap(run.shift, shift);
            if total >= best {
                (best, previous) = (total, Some(earlier));
            }
        }
        runs[index].best = best + runs[index].value;
        runs[index].previous = previous;
    }
    let end = right.len() as i64 - left.len() as i64;
    let mut best = -gap(0, end);
    let mut last = None;
    for (index, run) in runs.iter().enumerate() {
        let total = run.best - gap(run.shift, end);
        if total >= best {
            (best, last) = (total, Some(index));
        }
    }
    let mut kept = Vec::new();
    while let Some(index) = last {
        kept.extend(runs[index].pairs.iter().rev().copied());
        last = runs[index].previous;
    }
    kept.reverse();

    let mut rows = Vec::with_capacity(left.len().max(right.len()));
    let (mut old, mut new) = (0, 0);
    let mut fill = |rows: &mut Vec<SideBySideLine>, old_end: usize, new_end: usize| {
        while old < old_end || new < new_end {
            let row = (
                (old < old_end).then_some(old),
                (new < new_end).then_some(new),
            );
            rows.push(SideBySideLine {
                left: row.0,
                right: row.1,
                similar: matches!(row, (Some(old), Some(new)) if lines_are_similar(left[old], right[new])),
            });
            old = (old + 1).min(old_end);
            new = (new + 1).min(new_end);
        }
        (old, new) = (old_end + 1, new_end + 1);
    };
    for (old, new) in kept {
        fill(&mut rows, old, new);
        rows.push(SideBySideLine {
            left: Some(old),
            right: Some(new),
            similar: true,
        });
    }
    fill(&mut rows, left.len(), right.len());
    rows
}

// A bounded exact diff finds order-preserving anchors before fuzzy pairing.
// Above this deterministic work limit, use unique common lines and their LIS
// instead of sending a pathological all-different block through a quadratic diff.
const MAX_EXACT_ALIGNMENT_CELLS: usize = 1_048_576;
const MAX_FUZZY_CANDIDATES: usize = 32_768;
const MAX_FUZZY_SIDE: usize = 8_192;

type LinePair = (Option<usize>, Option<usize>);

fn exact_anchors(left: &[&str], right: &[&str]) -> Vec<(usize, usize)> {
    if left.len().saturating_mul(right.len()) <= MAX_EXACT_ALIGNMENT_CELLS {
        let mut anchors = Vec::new();
        for op in similar::capture_diff_slices(similar::Algorithm::Patience, left, right) {
            if let similar::DiffOp::Equal {
                old_index,
                new_index,
                len,
            } = op
            {
                anchors.extend((0..len).map(|i| (old_index + i, new_index + i)));
            }
        }
        return anchors;
    }

    // Unique anchors avoid matching a repeated blank/brace to an arbitrary
    // occurrence. Longest increasing subsequence preserves both source orders.
    use std::collections::HashMap;
    let mut old_positions = HashMap::new();
    let mut new_positions = HashMap::new();
    for (index, &text) in left.iter().enumerate() {
        old_positions
            .entry(text)
            .and_modify(|value: &mut Option<usize>| *value = None)
            .or_insert(Some(index));
    }
    for (index, &text) in right.iter().enumerate() {
        new_positions
            .entry(text)
            .and_modify(|value: &mut Option<usize>| *value = None)
            .or_insert(Some(index));
    }
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    let mut tails: Vec<usize> = Vec::new();
    let mut previous = Vec::new();
    for (i, &text) in left.iter().enumerate() {
        if old_positions.get(text) != Some(&Some(i)) {
            continue;
        }
        let Some(Some(j)) = new_positions.get(text).copied() else {
            continue;
        };
        let slot = tails.partition_point(|&index| candidates[index].1 < j);
        previous.push(slot.checked_sub(1).map(|k| tails[k]));
        let index = candidates.len();
        candidates.push((i, j));
        if slot == tails.len() {
            tails.push(index);
        } else {
            tails[slot] = index;
        }
    }
    let mut result = Vec::with_capacity(tails.len());
    let mut current = tails.last().copied();
    while let Some(index) = current {
        result.push(candidates[index]);
        current = previous[index];
    }
    result.reverse();
    result
}

#[derive(Clone, Copy)]
struct MatchNode {
    left: usize,
    right: usize,
    score: i32,
    previous: Option<usize>,
}

fn higher_score(a: Option<usize>, b: Option<usize>, nodes: &[MatchNode]) -> Option<usize> {
    match (a, b) {
        (None, _) => b,
        (_, None) => a,
        (Some(a), Some(b)) => Some(if nodes[b].score > nodes[a].score {
            b
        } else {
            a
        }),
    }
}

// Maximum-weight increasing chain of plausible matches. The Fenwick tree
// stores the best predecessor for a right-side prefix; matches from the same
// old line are published together so a source line cannot be matched twice.
fn fuzzy_anchors(left: &[&str], right: &[&str], budget: &mut usize) -> Vec<(usize, usize)> {
    if left.is_empty()
        || right.is_empty()
        || left.len().max(right.len()) > MAX_FUZZY_SIDE
        || *budget == 0
    {
        return Vec::new();
    }
    let height = left.len();
    let width = right.len();
    // Search around start-aligned, end-aligned and proportional diagonals.
    // This tolerates inserted/deleted runs without allocating the full matrix.
    let half = (*budget / height / 3).saturating_sub(1).min(8) / 2;
    let prepared_left: Vec<_> = left.iter().map(|&s| PreparedDiffLine::new(s)).collect();
    let prepared_right: Vec<_> = right.iter().map(|&s| PreparedDiffLine::new(s)).collect();
    let mut scratch = SimilarityScratch::default();
    let mut tree = vec![None; width + 1];
    let mut nodes = Vec::new();
    let mut candidates = Vec::with_capacity(3 * (2 * half + 1));
    for i in 0..height {
        if *budget == 0 {
            break;
        }
        candidates.clear();
        let proportional = i * width / height;
        let start = i.min(width - 1);
        let end = if width >= height {
            (i + width - height).min(width - 1)
        } else {
            i.saturating_sub(height - width).min(width - 1)
        };
        for center in [proportional, start, end] {
            candidates.extend(center.saturating_sub(half)..=(center + half).min(width - 1));
        }
        candidates.sort_unstable();
        candidates.dedup();
        let first_node = nodes.len();
        for &j in &candidates {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            let score = line_similarity_score(&prepared_left[i], &prepared_right[j], &mut scratch);
            if score == 0 {
                continue;
            }
            let mut p = j;
            let mut best = None;
            while p != 0 {
                best = higher_score(best, tree[p], &nodes);
                p &= p - 1;
            }
            nodes.push(MatchNode {
                left: i,
                right: j,
                score: score + best.map_or(0, |index| nodes[index].score),
                previous: best,
            });
        }
        for index in first_node..nodes.len() {
            let mut p = nodes[index].right + 1;
            while p <= width {
                tree[p] = higher_score(tree[p], Some(index), &nodes);
                p += p.isolate_lowest_one();
            }
        }
    }
    let mut p = width;
    let mut current = None;
    while p != 0 {
        current = higher_score(current, tree[p], &nodes);
        p &= p - 1;
    }
    let mut matches = Vec::new();
    while let Some(index) = current {
        let node = nodes[index];
        matches.push((node.left, node.right));
        current = node.previous;
    }
    matches.reverse();
    matches
}

fn append_gap(
    result: &mut Vec<LinePair>,
    left: &[&str],
    right: &[&str],
    old_offset: usize,
    new_offset: usize,
    budget: &mut usize,
) {
    let cells = left.len().saturating_mul(right.len());
    if cells <= MAX_LINE_ALIGNMENT_CELLS && cells <= *budget {
        *budget -= cells;
        result.extend(
            align_changed_lines(left, right)
                .into_iter()
                .map(|(i, j)| (i.map(|i| i + old_offset), j.map(|j| j + new_offset))),
        );
        return;
    }

    let mut old = 0;
    let mut new = 0;
    for (i, j) in fuzzy_anchors(left, right, budget) {
        result.extend((old..i).map(|i| (Some(i + old_offset), None)));
        result.extend((new..j).map(|j| (None, Some(j + new_offset))));
        result.push((Some(i + old_offset), Some(j + new_offset)));
        old = i + 1;
        new = j + 1;
    }
    result.extend((old..left.len()).map(|i| (Some(i + old_offset), None)));
    result.extend((new..right.len()).map(|j| (None, Some(j + new_offset))));
}

fn align_large_change_block(left: &[&str], right: &[&str]) -> Vec<LinePair> {
    let mut result = Vec::with_capacity(left.len().saturating_add(right.len()));
    let mut budget = MAX_FUZZY_CANDIDATES;
    let (mut old, mut new) = (0, 0);
    for (i, j) in exact_anchors(left, right) {
        append_gap(
            &mut result,
            &left[old..i],
            &right[new..j],
            old,
            new,
            &mut budget,
        );
        result.push((Some(i), Some(j)));
        old = i + 1;
        new = j + 1;
    }
    append_gap(
        &mut result,
        &left[old..],
        &right[new..],
        old,
        new,
        &mut budget,
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    // Guard the optimization against silently changing replacement pairing.
    // The reference deliberately retains the previous per-pair allocations.
    fn original_similarity_score(left: &str, right: &str) -> i32 {
        if left == right {
            return 2000;
        }
        let left: Vec<char> = left.trim().chars().collect();
        let right: Vec<char> = right.trim().chars().collect();
        if left.is_empty() || right.is_empty() {
            return 0;
        }
        let mut prefix = 0;
        while prefix < left.len() && prefix < right.len() && left[prefix] == right[prefix] {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix < left.len() - prefix
            && suffix < right.len() - prefix
            && left[left.len() - suffix - 1] == right[right.len() - suffix - 1]
        {
            suffix += 1;
        }
        let anchored = prefix + suffix;
        let lcs = if left.len().saturating_mul(right.len()) <= MAX_LINE_SIMILARITY_CELLS {
            let width = right.len() + 1;
            let mut below = vec![0usize; width];
            let mut row = vec![0usize; width];
            for i in (0..left.len()).rev() {
                row[right.len()] = 0;
                for j in (0..right.len()).rev() {
                    row[j] = if left[i] == right[j] {
                        1 + below[j + 1]
                    } else {
                        below[j].max(row[j + 1])
                    };
                }
                std::mem::swap(&mut row, &mut below);
            }
            below[0]
        } else {
            anchored
        };
        let score = (200 * (7 * lcs + 3 * anchored) / (left.len() + right.len())) as i32;
        if score >= 480 {
            score
        } else {
            0
        }
    }

    #[test]
    fn optimized_line_similarity_matches_previous_algorithm() {
        let mut samples: Vec<String> = [
            "",
            " ",
            "a",
            "aaa",
            "alpha = 1;",
            "alpha = 10;",
            "beta = 2;",
            "log();",
            "  alpha = 1;  ",
            "\talpha = 1;",
            "😊中文測試",
            "😊中文改動",
            "e\u{301}",
            "é",
            "a😀b",
            "a中b",
            "prefix_same_middle_changed_suffix",
            "prefix_same_middle_saved_suffix",
            "long unchanged part",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let alphabet = ['a', 'b', 'c', '(', ')', ' ', '😃', '中', '\u{0301}'];
        for length in [2usize, 11, 43, 67, 270] {
            for salt in 0..5 {
                let mut candidate = String::new();
                for n in 0..length {
                    candidate.push(alphabet[(n * 7 + salt * 3 + n / 5) % alphabet.len()]);
                }
                samples.push(candidate);
            }
        }
        let prepared: Vec<_> = samples.iter().map(|s| PreparedDiffLine::new(s)).collect();
        let mut scratch = SimilarityScratch::default();
        for (i, old) in samples.iter().enumerate() {
            for (j, new) in samples.iter().enumerate() {
                assert_eq!(
                    line_similarity_score(&prepared[i], &prepared[j], &mut scratch),
                    original_similarity_score(old, new),
                    "score changed for candidate pair {i} / {j}: {old:?} -> {new:?}"
                );
            }
        }
    }

    fn assert_complete(rows: &[LinePair], old: usize, new: usize) {
        assert!(rows.iter().all(|(a, b)| a.is_some() || b.is_some()));
        assert_eq!(
            rows.iter().filter_map(|row| row.0).collect::<Vec<_>>(),
            (0..old).collect::<Vec<_>>()
        );
        assert_eq!(
            rows.iter().filter_map(|row| row.1).collect::<Vec<_>>(),
            (0..new).collect::<Vec<_>>()
        );
    }

    #[test]
    fn long_replacement_lines_with_large_shared_interior_are_paired() {
        let prefix = "prefix😀:".repeat(24);
        let middle = " shared 中間不變文字 😀 / ".repeat(28);
        let suffix = ":suffix".repeat(24);
        let old = format!("{prefix}QQ{middle}XX{suffix}");
        let new = format!("{prefix}VV{middle}YY{suffix}");
        assert_eq!(original_similarity_score(&old, &new), 0);
        let mut scratch = SimilarityScratch::default();
        assert!(
            line_similarity_score(
                &PreparedDiffLine::new(&old),
                &PreparedDiffLine::new(&new),
                &mut scratch
            ) >= 480
        );
        assert_eq!(
            align_changed_lines(&[&old], &[&new]),
            vec![(Some(0), Some(0))]
        );
        scratch.long_line_work = 0;
        assert_eq!(
            line_similarity_score(
                &PreparedDiffLine::new(&old),
                &PreparedDiffLine::new(&new),
                &mut scratch
            ),
            0
        );
    }

    #[test]
    fn inserted_line_does_not_shift_replacement_pairs() {
        let left = ["alpha = 1;", "beta = 2;", "gamma = 3;"];
        let right = ["alpha = 10;", "log();", "beta = 20;", "gamma = 30;"];
        let rows = align_changed_lines(&left, &right);
        assert_eq!(
            rows,
            vec![
                (Some(0), Some(0)),
                (None, Some(1)),
                (Some(1), Some(2)),
                (Some(2), Some(3))
            ]
        );
        assert_complete(&rows, left.len(), right.len());
    }

    #[test]
    fn unrelated_and_unicode_lines_are_not_forced_into_position_pairs() {
        let old = ["abc", "設定名稱 = \"舊\";", "123"];
        let new = ["XYZ", "設定名稱 = \"新\";", "456"];
        let rows = align_changed_lines(&old, &new);
        assert_complete(&rows, old.len(), new.len());
        assert_eq!(
            rows.iter()
                .filter(|(a, b)| a.is_some() && b.is_some())
                .copied()
                .collect::<Vec<_>>(),
            vec![(Some(1), Some(1))]
        );
    }

    #[test]
    fn large_modified_hunk_keeps_fuzzy_matches_and_internal_insertions() {
        let old: Vec<_> = (0..120)
            .map(|i| format!("field_{i:03} = old_value;"))
            .collect();
        let mut new: Vec<_> = (0..120)
            .map(|i| format!("field_{i:03} = new_value;"))
            .collect();
        new.insert(49, "!!!!!!!!".to_owned());
        new.insert(50, "????????".to_owned());
        let l: Vec<_> = old.iter().map(String::as_str).collect();
        let r: Vec<_> = new.iter().map(String::as_str).collect();
        let rows = align_changed_lines(&l, &r);
        assert_complete(&rows, l.len(), r.len());
        for i in 0..120 {
            assert!(
                rows.contains(&(Some(i), Some(i + if i >= 49 { 2 } else { 0 }))),
                "line {i} paired incorrectly"
            );
        }
        assert!(rows.contains(&(None, Some(49))));
        assert!(rows.contains(&(None, Some(50))));
    }

    #[test]
    fn large_exact_anchors_respect_order_and_keep_all_lines() {
        let old: Vec<_> = (0..1100).map(|i| format!("anchor {i:04}")).collect();
        let mut new = old.clone();
        new.insert(500, "extra row".into());
        new.remove(801);
        let l: Vec<_> = old.iter().map(String::as_str).collect();
        let r: Vec<_> = new.iter().map(String::as_str).collect();
        let rows = align_changed_lines(&l, &r);
        assert_complete(&rows, l.len(), r.len());
        assert!(rows.contains(&(None, Some(500))));
        assert!(rows.contains(&(Some(800), None)));
        assert!(rows.contains(&(Some(999), Some(999))));
    }

    #[test]
    fn repeated_exact_lines_and_reordered_anchors_never_duplicate_rows() {
        let old = vec!["}", "alpha", "}", "beta", "}", "gamma"].repeat(25);
        let new = vec!["}", "gamma", "}", "alpha", "}", "new"].repeat(28);
        let rows = align_changed_lines(&old, &new);
        assert_complete(&rows, old.len(), new.len());
        assert_eq!(rows, align_changed_lines(&old, &new));
    }

    fn screen(left: &[&str], right: &[&str]) -> Vec<LinePair> {
        let rows: Vec<_> = side_by_side_lines(left, right)
            .iter()
            .map(|row| (row.left, row.right))
            .collect();
        assert_complete(&rows, left.len(), right.len());
        rows
    }

    #[test]
    fn unrelated_lines_share_rows_instead_of_leaving_steps() {
        let old = ["abc", "123", "setting_name = \"old value\";", "one();"];
        let new = ["XYZ", "%%%", "setting_name = \"new value\";", "[[[", "]]]"];
        assert_eq!(
            screen(&old, &new),
            [
                (Some(0), Some(0)),
                (Some(1), Some(1)),
                (Some(2), Some(2)),
                (Some(3), Some(3)),
                (None, Some(4))
            ]
        );
        let similar: Vec<_> = side_by_side_lines(&old, &new)
            .iter()
            .map(|row| row.similar)
            .collect();
        assert_eq!(similar, [false, false, true, false, false]);
    }

    #[test]
    fn a_line_without_content_does_not_pull_the_sides_apart() {
        let old = ["show(", "    context,", "first unrelated", "second one"];
        let new = ["{{{", "|||", "~~~", "    context,"];
        assert_eq!(
            screen(&old, &new),
            [
                (Some(0), Some(0)),
                (Some(1), Some(1)),
                (Some(2), Some(2)),
                (Some(3), Some(3))
            ]
        );
    }

    #[test]
    fn a_line_worth_reading_keeps_its_pair_across_an_insertion() {
        let old = ["let total = calculate_invoice_total(items);"];
        let new = [
            "log();",
            "log_again();",
            "let total = calculate_invoice_total(all_items);",
        ];
        assert_eq!(
            screen(&old, &new),
            [(None, Some(0)), (None, Some(1)), (Some(0), Some(2))]
        );
        assert_eq!(screen(&[], &["a"]), [(None, Some(0))]);
        assert_eq!(screen(&["a"], &[]), [(Some(0), None)]);
    }
}
