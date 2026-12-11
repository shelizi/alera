//! Shared display-only character diff for Classic and GPUI.
//! Compare Unicode scalar values and retain a bounded DP budget. Classic uses
//! UTF-16 offsets; GPUI uses UTF-8 byte offsets into the same original text.
use std::ops::Range;

pub(crate) const MAX_MYERS_CHARS: usize = 8192;
pub(crate) const MAX_MYERS_WORK: usize = 32768;
const MAX_MYERS_EDITS: usize = 64;

/// Return the unchanged runs of a bounded shortest edit script. The small
/// frontier trace is quadratic in the edit cap, never in the line length.
/// A caller may share its remaining work budget across candidate pairs.
pub(crate) fn bounded_equal_runs(
    left_len: usize,
    right_len: usize,
    mut equal: impl FnMut(usize, usize) -> bool,
    remaining: &mut usize,
) -> Option<Vec<(usize, usize, usize)>> {
    if left_len.saturating_add(right_len) > MAX_MYERS_CHARS
        || left_len.abs_diff(right_len) > MAX_MYERS_EDITS
    {
        return None;
    }
    let mut local = MAX_MYERS_WORK;
    let mut spend = || {
        if local == 0 || *remaining == 0 {
            return false;
        }
        local -= 1;
        *remaining -= 1;
        true
    };
    let cap = (left_len + right_len).min(MAX_MYERS_EDITS);
    let offset = cap as isize + 1;
    let mut frontier = vec![0isize; 2 * cap + 3];
    let mut trace = Vec::with_capacity(cap + 1);
    for edits in 0..=cap {
        trace.push(frontier.clone());
        let depth = edits as isize;
        for diagonal in (-depth..=depth).step_by(2) {
            if !spend() {
                return None;
            }
            let index = (offset + diagonal) as usize;
            let down = diagonal == -depth
                || (diagonal != depth && frontier[index - 1] < frontier[index + 1]);
            let mut x = if down {
                frontier[index + 1]
            } else {
                frontier[index - 1] + 1
            };
            let mut y = x - diagonal;
            while x >= 0 && y >= 0 && x < left_len as isize && y < right_len as isize {
                if !spend() {
                    return None;
                }
                if !equal(x as usize, y as usize) {
                    break;
                }
                x += 1;
                y += 1;
            }
            frontier[index] = x;
            if x != left_len as isize || y != right_len as isize {
                continue;
            }
            let mut runs = Vec::new();
            for step in (1..=edits).rev() {
                let old = &trace[step];
                let k = x - y;
                let index = (offset + k) as usize;
                let d = step as isize;
                let previous_k = if k == -d || (k != d && old[index - 1] < old[index + 1]) {
                    k + 1
                } else {
                    k - 1
                };
                let previous_x = old[(offset + previous_k) as usize];
                let previous_y = previous_x - previous_k;
                let len = (x - previous_x).min(y - previous_y);
                if len > 0 {
                    runs.push(((x - len) as usize, (y - len) as usize, len as usize));
                }
                x = previous_x;
                y = previous_y;
            }
            if x > 0 {
                debug_assert_eq!(x, y);
                runs.push((0, 0, x as usize));
            }
            runs.reverse();
            return Some(runs);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utf16Range {
    pub start: u32,
    pub end: u32,
}
fn runes(text: &str) -> Vec<(char, u32, u32)> {
    let mut offset = 0u32;
    text.chars()
        .map(|c| {
            let start = offset;
            offset += c.len_utf16() as u32;
            (c, start, offset)
        })
        .collect()
}

fn changed_ranges(items: &[(char, u32, u32)], flags: &[bool]) -> Vec<Utf16Range> {
    let mut ranges = Vec::new();
    let mut current = None;
    for (index, &(_, start, _)) in items.iter().enumerate() {
        if flags[index] {
            if current.is_none() {
                current = Some(start);
            }
        } else if let Some(begin) = current.take() {
            ranges.push(Utf16Range {
                start: begin,
                end: items[index - 1].2,
            });
        }
    }
    if let Some(begin) = current {
        ranges.push(Utf16Range {
            start: begin,
            end: items.last().unwrap().2,
        });
    }
    ranges
}

pub fn paired_utf16_ranges(left: &str, right: &str) -> (Vec<Utf16Range>, Vec<Utf16Range>) {
    if left == right {
        return (vec![], vec![]);
    }
    let left = runes(left);
    let right = runes(right);
    if left.is_empty() || right.is_empty() {
        return (
            changed_ranges(&left, &vec![true; left.len()]),
            changed_ranges(&right, &vec![true; right.len()]),
        );
    }
    if left.len().saturating_mul(right.len()) > 65536 {
        let mut prefix = 0;
        while prefix < left.len() && prefix < right.len() && left[prefix].0 == right[prefix].0 {
            prefix += 1;
        }
        let mut l_end = left.len();
        let mut r_end = right.len();
        while l_end > prefix && r_end > prefix && left[l_end - 1].0 == right[r_end - 1].0 {
            l_end -= 1;
            r_end -= 1;
        }
        let mut budget = MAX_MYERS_WORK;
        if let Some(runs) = bounded_equal_runs(
            l_end - prefix,
            r_end - prefix,
            |i, j| left[prefix + i].0 == right[prefix + j].0,
            &mut budget,
        ) {
            let mut lc = vec![false; left.len()];
            let mut rc = vec![false; right.len()];
            lc[prefix..l_end].fill(true);
            rc[prefix..r_end].fill(true);
            for (i, j, len) in runs {
                lc[prefix + i..prefix + i + len].fill(false);
                rc[prefix + j..prefix + j + len].fill(false);
            }
            return (changed_ranges(&left, &lc), changed_ranges(&right, &rc));
        }
        let range = |items: &[(char, u32, u32)], end: usize| {
            if end == prefix {
                vec![]
            } else {
                vec![Utf16Range {
                    start: items[prefix].1,
                    end: items[end - 1].2,
                }]
            }
        };
        return (range(&left, l_end), range(&right, r_end));
    }
    let width = right.len() + 1;
    let mut lcs = vec![0u32; (left.len() + 1) * width];
    for i in (0..left.len()).rev() {
        for j in (0..right.len()).rev() {
            lcs[i * width + j] = if left[i].0 == right[j].0 {
                1 + lcs[(i + 1) * width + j + 1]
            } else {
                lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
            };
        }
    }
    let mut lc = vec![true; left.len()];
    let mut rc = vec![true; right.len()];
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if left[i].0 == right[j].0 {
            lc[i] = false;
            rc[j] = false;
            i += 1;
            j += 1;
        } else if lcs[(i + 1) * width + j] >= lcs[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    (changed_ranges(&left, &lc), changed_ranges(&right, &rc))
}

/// Convert sorted, scalar-boundary UTF-16 ranges to UTF-8 byte ranges in
/// one pass. The input ranges come from paired_utf16_ranges, never from a
/// different text revision or an arbitrary external index.
fn byte_ranges(text: &str, ranges: &[Utf16Range]) -> Vec<Range<usize>> {
    if ranges.is_empty() {
        return Vec::new();
    }
    // ASCII is the common source-code case: both coordinate systems agree.
    if text.is_ascii() {
        return ranges
            .iter()
            .map(|r| r.start as usize..r.end as usize)
            .collect();
    }
    let mut chars = text.chars();
    let mut units = 0u32;
    let mut bytes = 0usize;
    let mut advance_to = |target: u32| {
        while units < target {
            let c = chars.next().expect("valid intraline range");
            units += c.len_utf16() as u32;
            bytes += c.len_utf8();
        }
        debug_assert_eq!(units, target);
        bytes
    };
    ranges
        .iter()
        .map(|r| {
            let start = advance_to(r.start);
            let end = advance_to(r.end);
            start..end
        })
        .collect()
}

/// GPUI's StyledText accepts byte ranges, never UTF-16 or scalar offsets.
pub fn paired_byte_ranges(left: &str, right: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (old, new) = paired_utf16_ranges(left, right);
    (byte_ranges(left, &old), byte_ranges(right, &new))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_lines_have_no_highlights() {
        assert_eq!(paired_byte_ranges("same", "same"), (vec![], vec![]));
        assert_eq!(paired_utf16_ranges("", ""), (vec![], vec![]));
    }

    #[test]
    fn unicode_byte_and_utf16_offsets_select_the_same_text() {
        let old = "\t\u{4e2d}\u{1f600} value=1;";
        let new = "\t\u{4e2d}\u{1f601} value=2;";
        let (l, r) = paired_byte_ranges(old, new);
        assert_eq!(
            l.iter().map(|r| &old[r.clone()]).collect::<Vec<_>>(),
            ["\u{1f600}", "1"]
        );
        assert_eq!(
            r.iter().map(|r| &new[r.clone()]).collect::<Vec<_>>(),
            ["\u{1f601}", "2"]
        );
        let (l, r) = paired_utf16_ranges(old, new);
        assert_eq!(
            l,
            [
                Utf16Range { start: 2, end: 4 },
                Utf16Range { start: 11, end: 12 }
            ]
        );
        assert_eq!(r, l);
    }

    #[test]
    fn insertion_and_deletion_keep_unmodified_characters_clear() {
        assert_eq!(
            paired_byte_ranges("alpha = 1;", "alpha = 10;"),
            (vec![], vec![9..10])
        );
        assert_eq!(
            paired_byte_ranges("alpha = 10;", "alpha = 1;"),
            (vec![9..10], vec![])
        );
        assert_eq!(
            paired_byte_ranges("", "\u{4e2d}\u{1f600}"),
            (vec![], vec![0..7])
        );
    }

    #[test]
    fn bounded_myers_runs_match_lcs_and_keep_unicode_offsets() {
        // Exhaustive tiny inputs exercise empty sides, insertions, deletions,
        // repeated characters and both frontier directions.
        let words: Vec<Vec<u8>> = (0..=5)
            .flat_map(|len| {
                (0..(1usize << len))
                    .map(move |bits| (0..len).map(|i| ((bits >> i) & 1) as u8).collect())
            })
            .collect();
        for a in &words {
            for b in &words {
                let mut budget = MAX_MYERS_WORK;
                let runs =
                    bounded_equal_runs(a.len(), b.len(), |i, j| a[i] == b[j], &mut budget).unwrap();
                let mut last = (0, 0);
                let mut count = 0;
                for (i, j, len) in runs {
                    assert!(i >= last.0 && j >= last.1 && len > 0);
                    assert_eq!(a[i..i + len], b[j..j + len]);
                    count += len;
                    last = (i + len, j + len);
                }
                let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
                for i in 0..a.len() {
                    for j in 0..b.len() {
                        table[i + 1][j + 1] = if a[i] == b[j] {
                            table[i][j] + 1
                        } else {
                            table[i][j + 1].max(table[i + 1][j])
                        };
                    }
                }
                assert_eq!(count, table[a.len()][b.len()]);
            }
        }
        let prefix = "prefix😀:".repeat(24);
        let middle = " shared 中間不變文字 😀 / ".repeat(28);
        let suffix = ":suffix".repeat(24);
        let old = format!("{prefix}QQ{middle}XX{suffix}");
        let new = format!("{prefix}VV{middle}YY{suffix}");
        let (l, r) = paired_byte_ranges(&old, &new);
        assert_eq!(
            l.iter().map(|r| &old[r.clone()]).collect::<Vec<_>>(),
            ["QQ", "XX"]
        );
        assert_eq!(
            r.iter().map(|r| &new[r.clone()]).collect::<Vec<_>>(),
            ["VV", "YY"]
        );
        let first = prefix.encode_utf16().count() as u32;
        let second = first + 2 + middle.encode_utf16().count() as u32;
        let expected = vec![
            Utf16Range {
                start: first,
                end: first + 2,
            },
            Utf16Range {
                start: second,
                end: second + 2,
            },
        ];
        assert_eq!(
            paired_utf16_ranges(&old, &new),
            (expected.clone(), expected)
        );
    }

    #[test]
    fn bounded_myers_falls_back_at_edit_size_and_work_limits() {
        let mut budget = MAX_MYERS_WORK;
        assert!(bounded_equal_runs(100, 0, |_, _| false, &mut budget).is_none());
        assert!(bounded_equal_runs(5000, 5000, |_, _| true, &mut budget).is_none());
        assert!(bounded_equal_runs(100, 100, |_, _| false, &mut budget).is_none());
        let mut budget = 1;
        assert!(bounded_equal_runs(20, 20, |_, _| true, &mut budget).is_none());
        assert_eq!(budget, 0);
    }

    #[test]
    fn long_line_fallback_retains_prefix_suffix_and_byte_boundaries() {
        let old = format!("\u{4e2d}{}z", "a".repeat(270));
        let new = format!("\u{4e2d}{}z", "b".repeat(270));
        assert_eq!(paired_byte_ranges(&old, &new), (vec![3..273], vec![3..273]));
        assert_eq!(
            paired_utf16_ranges(&old, &new).0,
            vec![Utf16Range { start: 1, end: 271 }]
        );
    }
}
