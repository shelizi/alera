//! Shared display-only character diff for Classic and GPUI.
//! Compare Unicode scalar values and retain a bounded DP budget. Classic uses
//! UTF-16 offsets; GPUI uses UTF-8 byte offsets into the same original text.
use std::ops::Range;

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
