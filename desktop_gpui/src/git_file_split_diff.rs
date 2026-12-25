//! Safe, bounded two-column projection of a single-file unified Git patch.
//! It never reads a worktree or changes the index: all input is a read-only
//! comparison already obtained by the caller.
use alera_core::{git_intraline::paired_byte_ranges, git_line_alignment::side_by_side_lines};
use std::mem;

const MAX_DIFF_BYTES: usize = 256 * 1024 + 160;
const MAX_ROWS: usize = 8192;
const MAX_CELL_CHARS: usize = 2048;
/// The same virtual-row ceiling applies to the full-file projection: if the
/// file will not fit, the caller must retain the bounded Diff-only preview.
pub const MAX_FULL_FILE_LINES: usize = MAX_ROWS;
/// A large committed file can be verified without materializing every row.
/// Keep a separate upper bound for line indexing and the visible page.
pub const MAX_PAGED_FULL_FILE_LINES: usize = 200_000;
pub const FULL_FILE_PAGE_ROWS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullFilePageInfo {
    pub page: usize,
    pub total_rows: usize,
    pub first_change_page: Option<usize>,
}

impl FullFilePageInfo {
    pub fn page_count(self) -> usize {
        self.total_rows.div_ceil(FULL_FILE_PAGE_ROWS).max(1)
    }

    pub fn visible_rows(self) -> std::ops::Range<usize> {
        let start = self.page.saturating_mul(FULL_FILE_PAGE_ROWS).min(self.total_rows);
        start..start.saturating_add(FULL_FILE_PAGE_ROWS).min(self.total_rows)
    }
}

#[derive(Debug)]
pub struct FullFilePreview {
    pub view: GitSplitDiffView,
    /// None means the complete file is projected in a single viewport.
    pub page: Option<FullFilePageInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffCellKind {
    Context,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDiffCell {
    pub line: usize,
    pub text: String,
    pub kind: GitDiffCellKind,
    /// UTF-8 byte ranges into text, computed only for paired replacements.
    pub highlights: Vec<std::ops::Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitSplitDiffRow {
    pub old: Option<GitDiffCell>,
    pub new: Option<GitDiffCell>,
    pub label: Option<String>,
}

impl GitSplitDiffRow {
    fn label(text: impl Into<String>) -> Self {
        Self {
            old: None,
            new: None,
            label: Some(text.into()),
        }
    }
    fn paired(old: Option<GitDiffCell>, new: Option<GitDiffCell>) -> Self {
        Self {
            old,
            new,
            label: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GitSplitDiffView {
    pub rows: Vec<GitSplitDiffRow>,
    pub additions: usize,
    pub deletions: usize,
    pub clipped: bool,
}

fn hunk_starts(line: &str) -> Option<(usize, usize)> {
    let text = line.strip_prefix("@@ ")?;
    let (ranges, _) = text.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    let number = |spec: &str, sign: char| {
        spec.strip_prefix(sign)?
            .split(',')
            .next()?
            .parse::<usize>()
            .ok()
    };
    Some((number(old, '-')?, number(new, '+')?))
}

fn clip_cell(input: &str, clipped: &mut bool) -> String {
    let mut chars = input.chars();
    let text: String = chars.by_ref().take(MAX_CELL_CHARS).collect();
    if chars.next().is_some() {
        *clipped = true;
        format!("{text} … [display line clipped]")
    } else {
        text
    }
}

fn flush_pair(
    out: &mut GitSplitDiffView,
    removed: &mut Vec<GitDiffCell>,
    added: &mut Vec<GitDiffCell>,
    pending_labels: &mut Vec<String>,
) {
    let mut old = mem::take(removed);
    let mut new = mem::take(added);
    let alignment = {
        let old_text: Vec<_> = old.iter().map(|cell| cell.text.as_str()).collect();
        let new_text: Vec<_> = new.iter().map(|cell| cell.text.as_str()).collect();
        side_by_side_lines(&old_text, &new_text)
    };
    let mut old = old.drain(..);
    let mut new = new.drain(..);
    for row in alignment {
        if out.rows.len() >= MAX_ROWS {
            out.clipped = true;
            pending_labels.clear();
            return;
        }
        let mut left = row.left.and_then(|_| old.next());
        let mut right = row.right.and_then(|_| new.next());
        if let (true, Some(left), Some(right)) = (row.similar, &mut left, &mut right) {
            // Never compare synthetic clipping annotations. The ordinary row
            // tint remains sufficient for unmatched or clipped source lines.
            let complete =
                |text: &str| text.len() <= MAX_CELL_CHARS || text.chars().count() <= MAX_CELL_CHARS;
            if complete(&left.text) && complete(&right.text) {
                (left.highlights, right.highlights) = paired_byte_ranges(&left.text, &right.text);
            }
        }
        out.rows.push(GitSplitDiffRow::paired(left, right));
    }
    // EOF metadata is not a line and must not split a replacement block.
    for label in pending_labels.drain(..) {
        if out.rows.len() >= MAX_ROWS {
            out.clipped = true;
            break;
        }
        out.rows.push(GitSplitDiffRow::label(label));
    }
}

/// Align consecutive '-'/ '+' change blocks within each hunk. Context
/// occupies both columns; removed-only and added-only rows keep an empty peer.
/// A changed line is counted once on its actual source side.
pub fn align_git_file_patch(patch: &str) -> GitSplitDiffView {
    let mut out = GitSplitDiffView::default();
    if patch.len() > MAX_DIFF_BYTES {
        out.rows.push(GitSplitDiffRow::label(
            "Comparison exceeded preview safety limit",
        ));
        out.clipped = true;
        return out;
    }
    let multi_file = patch.match_indices("diff --git ").take(2).count() > 1;
    let (mut old_number, mut new_number) = (None::<usize>, None::<usize>);
    let mut removed = Vec::new();
    let mut added = Vec::new();
    let mut pending_labels = Vec::new();
    let mut in_hunk = false;
    for line in patch.lines().map(|line| line.trim_end_matches('\r')) {
        if out.rows.len() >= MAX_ROWS {
            out.clipped = true;
            break;
        }
        if let Some((old, new)) = hunk_starts(line) {
            flush_pair(&mut out, &mut removed, &mut added, &mut pending_labels);
            out.rows.push(GitSplitDiffRow::label(line));
            old_number = Some(old);
            new_number = Some(new);
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            // Git metadata (paths, hashes and ---/+++ markers) is not a file
            // line and must never acquire a fake old/new line number.
            if (multi_file && line.starts_with("diff --git "))
                || line.starts_with("Binary files ")
                || line.starts_with("No differences ")
                || line.starts_with("… ")
                || line.starts_with("Diff unavailable")
            {
                out.rows.push(GitSplitDiffRow::label(line));
            }
            continue;
        }
        if let Some(text) = line.strip_prefix('-') {
            if let Some(number) = old_number {
                removed.push(GitDiffCell {
                    line: number,
                    text: clip_cell(text, &mut out.clipped),
                    kind: GitDiffCellKind::Removed,
                    highlights: Vec::new(),
                });
                old_number = number.checked_add(1);
                out.deletions += 1;
            }
        } else if let Some(text) = line.strip_prefix('+') {
            if let Some(number) = new_number {
                added.push(GitDiffCell {
                    line: number,
                    text: clip_cell(text, &mut out.clipped),
                    kind: GitDiffCellKind::Added,
                    highlights: Vec::new(),
                });
                new_number = number.checked_add(1);
                out.additions += 1;
            }
        } else if let Some(text) = line.strip_prefix(' ') {
            flush_pair(&mut out, &mut removed, &mut added, &mut pending_labels);
            if let (Some(old), Some(new)) = (old_number, new_number) {
                let content = clip_cell(text, &mut out.clipped);
                out.rows.push(GitSplitDiffRow::paired(
                    Some(GitDiffCell {
                        line: old,
                        text: content.clone(),
                        kind: GitDiffCellKind::Context,
                        highlights: Vec::new(),
                    }),
                    Some(GitDiffCell {
                        line: new,
                        text: content,
                        kind: GitDiffCellKind::Context,
                        highlights: Vec::new(),
                    }),
                ));
                old_number = old.checked_add(1);
                new_number = new.checked_add(1);
            }
        } else if line.starts_with("\\ No newline at end of file") {
            pending_labels.push(line.to_owned());
        } else if line.starts_with("… ") {
            flush_pair(&mut out, &mut removed, &mut added, &mut pending_labels);
            out.rows.push(GitSplitDiffRow::label(line));
            out.clipped = true;
            in_hunk = false;
        } else if line.starts_with("diff --git ") || line.starts_with("@@@ ") {
            // Never reinterpret combined-parent patches as two-parent rows.
            flush_pair(&mut out, &mut removed, &mut added, &mut pending_labels);
            if line.starts_with("@@@ ") {
                out.rows.push(GitSplitDiffRow::label(
                    "Combined-parent diff is not supported by this two-column viewer",
                ));
            } else if multi_file {
                out.rows.push(GitSplitDiffRow::label(line));
            }
            old_number = None;
            new_number = None;
            in_hunk = false;
        }
    }
    flush_pair(&mut out, &mut removed, &mut added, &mut pending_labels);
    if out.clipped {
        out.rows.push(GitSplitDiffRow::label(
            "Preview clipped · switch to Unified for the bounded original patch",
        ));
    } else if out.rows.is_empty() {
        out.rows
            .push(GitSplitDiffRow::label("No text changes to display"));
    }
    out
}

/// Parse a unified hunk's next *physical* old/new line. A zero-count range
/// represents an insertion/deletion boundary *after* the numbered line; its
/// next physical line is therefore start+1, including the -0,0 start case.
fn full_file_hunk_cursors(header: &str) -> Option<(usize, usize)> {
    let ranges = header.strip_prefix("@@ ")?.split_once(" @@")?.0;
    let (old, new) = ranges.split_once(' ')?;
    let parse = |range: &str, sign: char| {
        let range = range.strip_prefix(sign)?;
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        let start: usize = start.parse().ok()?;
        let count: usize = count.parse().ok()?;
        if count == 0 {
            start.checked_add(1)
        } else {
            Some(start)
        }
    };
    Some((parse(old, '-')?, parse(new, '+')?))
}

/// A verified full-file row index. Unchanged runs retain just source line
/// coordinates; only changed/hunk rows own display cells. The new committed
/// text is enough for unchanged runs because both blobs were checked first.
#[derive(Debug)]
enum FullIndexSpanKind {
    Context { old_start: usize, new_start: usize, len: usize },
    Row(Box<GitSplitDiffRow>),
}

#[derive(Debug)]
struct FullIndexSpan {
    start: usize,
    kind: FullIndexSpanKind,
}

impl FullIndexSpan {
    fn len(&self) -> usize {
        match &self.kind {
            FullIndexSpanKind::Context { len, .. } => *len,
            FullIndexSpanKind::Row(_) => 1,
        }
    }
}

pub struct PagedFullFileIndex {
    text: String,
    lines: Vec<std::ops::Range<u32>>,
    spans: Vec<FullIndexSpan>,
    change_pages: Vec<usize>,
    change_blocks: Vec<std::ops::Range<usize>>,
    total_rows: usize,
    retained_bytes: usize,
}

impl std::fmt::Debug for PagedFullFileIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PagedFullFileIndex")
            .field("total_rows", &self.total_rows)
            .field("spans", &self.spans.len())
            .field("retained_bytes", &self.retained_bytes)
            .finish()
    }
}

/// One cumulative count per page, not one allocation per match. Both full
/// layouts enumerate identical context once, then changed old/new lanes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagedSearchCounts {
    ends: Vec<usize>,
}

impl PagedSearchCounts {
    pub fn count(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }

    /// Translate a zero-based whole-file match into page and local match.
    pub fn target(&self, ordinal: usize) -> Option<(usize, usize)> {
        if ordinal >= self.count() {
            return None;
        }
        let page = self.ends.partition_point(|&end| end <= ordinal);
        let start = page.checked_sub(1).map_or(0, |p| self.ends[p]);
        Some((page, ordinal - start))
    }

    pub fn step(&self, current: Option<usize>, previous: bool) -> Option<usize> {
        let len = self.count();
        if len == 0 { return None; }
        Some(match current.filter(|&i| i < len) {
            Some(0) if previous => len - 1,
            Some(i) if previous => i - 1,
            Some(i) => (i + 1) % len,
            None if previous => len - 1,
            None => 0,
        })
    }
}

impl PagedFullFileIndex {
    /// Scan the verified index directly without materializing any display
    /// pages. Cancellation is checked per span and every 64 context lines.
    pub fn search_counts(
        &self, query: &str, case_sensitive: bool, check: impl Fn() -> Result<(), String>,
    ) -> Result<PagedSearchCounts, String> {
        use crate::editor_search::EditorSearch;
        let mut search = EditorSearch::new(query, case_sensitive).prepare();
        self.search_counts_with(query.is_empty(), |text| search.count_text(text), check)
    }

    fn search_counts_with(
        &self, empty: bool, mut count_text: impl FnMut(&str) -> usize,
        check: impl Fn() -> Result<(), String>,
    ) -> Result<PagedSearchCounts, String> {
        check()?;
        let pages = self.total_rows.div_ceil(FULL_FILE_PAGE_ROWS).max(1);
        let mut ends = vec![0usize; pages];
        if empty {
            return Ok(PagedSearchCounts { ends });
        }
        for span in &self.spans {
            check()?;
            match &span.kind {
                FullIndexSpanKind::Context { new_start, len, .. } => {
                    for offset in 0..*len {
                        if offset % 64 == 0 { check()?; }
                        let range = &self.lines[new_start + offset - 1];
                        let text = &self.text[range.start as usize..range.end as usize];
                        ends[(span.start + offset) / FULL_FILE_PAGE_ROWS] += count_text(text);
                    }
                }
                FullIndexSpanKind::Row(row) => {
                    let page = span.start / FULL_FILE_PAGE_ROWS;
                    // Same lane order and deduplication as CompareSearchDocument.
                    if let (Some(old), Some(new)) = (&row.old, &row.new) {
                        if old.kind == GitDiffCellKind::Context && new.kind == GitDiffCellKind::Context
                            && old.text == new.text {
                            ends[page] += count_text(&old.text);
                            continue;
                        }
                    }
                    for cell in [&row.old, &row.new].into_iter().flatten() {
                        ends[page] += count_text(&cell.text);
                    }
                }
            }
        }
        let mut total = 0;
        for count in &mut ends {
            total += *count;
            *count = total;
        }
        check()?;
        Ok(PagedSearchCounts { ends })
    }

    /// The weight is computed once off the UI thread, not on every page.
    pub fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    /// Global contiguous changed blocks, including runs that cross page boundaries.
    pub fn change_count(&self) -> usize {
        self.change_blocks.len()
    }

    /// Ordinals of all blocks visible on a page. A continued block retains
    /// its original ordinal instead of creating a synthetic page-local one.
    pub fn page_changes(&self, page: usize) -> std::ops::Range<usize> {
        let start = page.saturating_mul(FULL_FILE_PAGE_ROWS).min(self.total_rows);
        let end = start.saturating_add(FULL_FILE_PAGE_ROWS).min(self.total_rows);
        let first = self.change_blocks.partition_point(|block| block.end <= start);
        let last = self.change_blocks.partition_point(|block| block.start < end);
        first..last.max(first)
    }

    /// Resolve a global block to its true start page and local block ordinal.
    pub fn change_target(&self, ordinal: usize) -> Option<(usize, usize)> {
        let page = self.change_blocks.get(ordinal)?.start / FULL_FILE_PAGE_ROWS;
        Some((page, ordinal - self.page_changes(page).start))
    }

    pub fn adjacent_page_change(&self, page: usize, selected: Option<usize>, forward: bool) -> Option<usize> {
        if page >= self.total_rows.div_ceil(FULL_FILE_PAGE_ROWS).max(1) { return None; }
        let visible = self.page_changes(page);
        if let Some(local) = selected.filter(|&local| local < visible.len()) {
            return adjacent_change(Some(visible.start + local), self.change_count(), forward);
        }
        if forward {
            (visible.start < self.change_count()).then_some(visible.start)
        } else {
            visible.end.checked_sub(1)
        }
    }

    pub fn adjacent_change_page(&self, page: usize, forward: bool) -> Option<usize> {
        if forward {
            self.change_pages.get(self.change_pages.partition_point(|&p| p <= page)).copied()
        } else {
            self.change_pages.partition_point(|&p| p < page)
                .checked_sub(1).and_then(|i| self.change_pages.get(i).copied())
        }
    }

    pub fn page(&self, page: usize, check: impl Fn() -> Result<(), String>) -> Result<FullFilePreview, String> {
        check()?;
        let info = FullFilePageInfo {
            page, total_rows: self.total_rows, first_change_page: self.change_pages.first().copied(),
        };
        if page >= info.page_count() {
            return Err("Full-file page index is out of bounds".into());
        }
        let visible = info.visible_rows();
        let mut view = GitSplitDiffView {
            rows: Vec::with_capacity(visible.len()),
            ..GitSplitDiffView::default()
        };
        // No source scan, Git read, or re-alignment on repeat page loads.
        let first = self.spans.partition_point(|span| span.start + span.len() <= visible.start);
        for span in self.spans[first..].iter().take_while(|span| span.start < visible.end) {
            check()?;
            match &span.kind {
                FullIndexSpanKind::Context { old_start, new_start, len } => {
                    let from = visible.start.saturating_sub(span.start);
                    let until = (visible.end - span.start).min(*len);
                    for offset in from..until {
                        if offset % 64 == 0 { check()?; }
                        let range = &self.lines[new_start + offset - 1];
                        let text = &self.text[range.start as usize..range.end as usize];
                        view.rows.push(GitSplitDiffRow::paired(
                            Some(GitDiffCell { line: old_start + offset, text: text.to_owned(),
                                kind: GitDiffCellKind::Context, highlights: Vec::new() }),
                            Some(GitDiffCell { line: new_start + offset, text: text.to_owned(),
                                kind: GitDiffCellKind::Context, highlights: Vec::new() }),
                        ));
                    }
                }
                FullIndexSpanKind::Row(row) => {
                    view.additions += usize::from(row.new.as_ref().is_some_and(|c| c.kind == GitDiffCellKind::Added));
                    view.deletions += usize::from(row.old.as_ref().is_some_and(|c| c.kind == GitDiffCellKind::Removed));
                    view.rows.push((**row).clone());
                }
            }
        }
        check()?;
        if view.rows.len() != visible.len() {
            return Err("Full-file index did not cover the requested page".into());
        }
        Ok(FullFilePreview { view, page: Some(info) })
    }
}

pub fn build_paged_full_file_index(
    patch: &str, old_text: &str, new_text: String,
    check: impl Fn() -> Result<(), String>,
) -> Result<PagedFullFileIndex, String> {
    check()?;
    if new_text.len() > u32::MAX as usize {
        return Err("Full-file text exceeds index address space".into());
    }
    let mut window = FullFileWindow::new(Some(0))?;
    window.spans = Some(Vec::new());
    let mut window = verify_full_file_window(patch, old_text, &new_text, window, &check)?;
    if window.seen == 0 {
        window.push(GitSplitDiffRow::label("Both files are empty"))?;
    }
    let spans = window.spans.take().expect("index collector");
    let mut lines = Vec::new();
    let base = new_text.as_ptr() as usize;
    for (i, line) in new_text.lines().enumerate() {
        if i % 256 == 0 { check()?; }
        let start = line.as_ptr() as usize - base;
        lines.push(start as u32..(start + line.len()) as u32);
    }
    let mut change_pages = Vec::new();
    let mut change_blocks: Vec<std::ops::Range<usize>> = Vec::new();
    let mut retained_bytes = std::mem::size_of::<PagedFullFileIndex>() + new_text.capacity()
        + lines.capacity() * std::mem::size_of::<std::ops::Range<u32>>()
        + spans.capacity() * std::mem::size_of::<FullIndexSpan>();
    for span in &spans {
        check()?;
        if let FullIndexSpanKind::Row(row) = &span.kind {
            retained_bytes += std::mem::size_of::<GitSplitDiffRow>() + row.label.as_ref().map_or(0, String::capacity);
            let mut changed = false;
            for cell in [&row.old, &row.new].into_iter().flatten() {
                retained_bytes += cell.text.capacity() + cell.highlights.capacity() * std::mem::size_of::<std::ops::Range<usize>>();
                changed |= cell.kind != GitDiffCellKind::Context;
            }
            let page = span.start / FULL_FILE_PAGE_ROWS;
            if changed && row.label.is_none() {
                if change_pages.last().copied() != Some(page) {
                    change_pages.push(page);
                }
                if let Some(last) = change_blocks.last_mut().filter(|block| block.end == span.start) {
                    last.end += 1;
                } else {
                    change_blocks.push(span.start..span.start + 1);
                }
            }
        }
    }
    retained_bytes += change_pages.capacity() * std::mem::size_of::<usize>()
        + change_blocks.capacity() * std::mem::size_of::<std::ops::Range<usize>>() + 64;
    check()?;
    Ok(PagedFullFileIndex { text: new_text, lines, spans, change_pages, change_blocks, total_rows: window.seen, retained_bytes })
}

struct FullFileWindow {
    view: GitSplitDiffView,
    page: Option<usize>,
    seen: usize,
    first_change_page: Option<usize>,
    spans: Option<Vec<FullIndexSpan>>,
}

impl FullFileWindow {
    fn new(page: Option<usize>) -> Result<Self, String> {
        if page.is_some_and(|page| page >= (MAX_PAGED_FULL_FILE_LINES * 2).div_ceil(FULL_FILE_PAGE_ROWS)) {
            return Err("Full-file page index is out of bounds".into());
        }
        Ok(Self { view: GitSplitDiffView::default(), page, seen: 0, first_change_page: None, spans: None })
    }

    fn includes_next(&self) -> bool {
        self.page.is_none_or(|page| self.seen / FULL_FILE_PAGE_ROWS == page)
    }

    fn advance(&mut self) -> Result<(), String> {
        self.advance_by(1)
    }

    fn advance_by(&mut self, count: usize) -> Result<(), String> {
        let limit = if self.page.is_some() { MAX_PAGED_FULL_FILE_LINES * 2 } else { MAX_FULL_FILE_LINES };
        if count > limit.saturating_sub(self.seen) {
            return Err(if self.page.is_some() {
                "Full-file comparison exceeds paged row limit".into()
            } else {
                "Full-file comparison exceeds 8,192 rows; use Differences only".into()
            });
        }
        self.seen += count;
        Ok(())
    }

    fn push(&mut self, row: GitSplitDiffRow) -> Result<(), String> {
        let added = row.new.as_ref().is_some_and(|c| c.kind == GitDiffCellKind::Added);
        let removed = row.old.as_ref().is_some_and(|c| c.kind == GitDiffCellKind::Removed);
        if (added || removed) && self.first_change_page.is_none() {
            self.first_change_page = Some(self.seen / FULL_FILE_PAGE_ROWS);
        }
        if let Some(spans) = self.spans.as_mut() {
            spans.push(FullIndexSpan { start: self.seen, kind: FullIndexSpanKind::Row(Box::new(row)) });
        } else if self.includes_next() {
            self.view.additions += usize::from(added);
            self.view.deletions += usize::from(removed);
            self.view.rows.push(row);
        }
        self.advance()
    }

    fn finish(mut self) -> Result<FullFilePreview, String> {
        if self.view.clipped {
            return Err("Full-file preview contains clipped lines; use Differences only".into());
        }
        if self.seen == 0 {
            self.push(GitSplitDiffRow::label("Both files are empty"))?;
        }
        let page = self.page.map(|page| FullFilePageInfo {
            page, total_rows: self.seen, first_change_page: self.first_change_page,
        });
        if page.is_some_and(|info| info.page >= info.page_count()) {
            return Err("Full-file page index is out of bounds".into());
        }
        Ok(FullFilePreview { view: self.view, page })
    }
}

fn append_unchanged_gap(
    out: &mut FullFileWindow,
    old_lines: &[&str],
    new_lines: &[&str],
    old_cursor: &mut usize,
    new_cursor: &mut usize,
    old_until: usize,
    new_until: usize,
    check: &impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    if old_until < *old_cursor || new_until < *new_cursor {
        return Err("Git hunk cursor moved backwards".into());
    }
    let old_gap = old_until - *old_cursor;
    if old_gap != new_until - *new_cursor {
        return Err("Git full-file comparison has inconsistent hunk line positions".into());
    }
    let gap_start = (*old_cursor, *new_cursor);
    let indexing = out.spans.is_some();
    for offset in 0..old_gap {
        if offset % 256 == 0 {
            check()?;
        }
        let old_text = old_lines
            .get(*old_cursor - 1)
            .ok_or("Committed file changed while building the preview")?;
        let new_text = new_lines
            .get(*new_cursor - 1)
            .ok_or("Working file changed while building the preview")?;
        if old_text != new_text {
            return Err("Unchanged lines differ; reopen the Git comparison".into());
        }
        // Verify even off-page lines. Only create owned strings and cells
        // for the requested window; no full-file row vector is retained.
        if old_text.len() > MAX_CELL_CHARS
            && old_text.chars().take(MAX_CELL_CHARS + 1).count() > MAX_CELL_CHARS {
            return Err("Full-file preview contains clipped lines; use Differences only".into());
        }
        if indexing {
            // The entire verified unchanged run will become a single span.
        } else if out.includes_next() {
            let text = old_text.to_string();
            out.push(GitSplitDiffRow::paired(
                Some(GitDiffCell {
                    line: *old_cursor,
                    text: text.clone(),
                    kind: GitDiffCellKind::Context,
                    highlights: Vec::new(),
                }),
                Some(GitDiffCell {
                    line: *new_cursor,
                    text,
                    kind: GitDiffCellKind::Context,
                    highlights: Vec::new(),
                }),
            ))?;
        } else {
            out.advance()?;
        }
        *old_cursor += 1;
        *new_cursor += 1;
    }
    if old_gap > 0 && indexing {
        let start = out.seen;
        out.advance_by(old_gap)?;
        out.spans.as_mut().expect("index collector").push(FullIndexSpan {
            start,
            kind: FullIndexSpanKind::Context { old_start: gap_start.0, new_start: gap_start.1, len: old_gap },
        });
    }
    Ok(())
}

/// Expand a *complete* single-file Git patch back into an aligned full-file
/// projection. Identical regions outside hunks come from checked source
/// snapshots rather than being guessed from 3 context lines.
///
/// Fail closed on truncated/mismatched patches so "Full file" never silently
/// presents an incomplete or incorrect source document.
pub fn expand_git_patch_to_full_file(
    patch: &str,
    old_text: &str,
    new_text: &str,
) -> Result<GitSplitDiffView, String> {
    expand_git_patch_to_full_file_window(patch, old_text, new_text, None, || Ok(()))
        .map(|preview| preview.view)
}

/// Identical checked source semantics as the regular projection, but bounded
/// to a single window of aligned rows. Cancellation is cooperative.
pub fn expand_git_patch_to_full_file_page(
    patch: &str,
    old_text: &str,
    new_text: &str,
    page: usize,
    check: impl Fn() -> Result<(), String>,
) -> Result<FullFilePreview, String> {
    expand_git_patch_to_full_file_window(patch, old_text, new_text, Some(page), check)
}

pub(crate) fn expand_git_patch_to_full_file_window(
    patch: &str,
    old_text: &str,
    new_text: &str,
    page: Option<usize>,
    check: impl Fn() -> Result<(), String>,
) -> Result<FullFilePreview, String> {
    verify_full_file_window(patch, old_text, new_text, FullFileWindow::new(page)?, &check)?.finish()
}

fn verify_full_file_window(
    patch: &str, old_text: &str, new_text: &str, mut out: FullFileWindow,
    check: &impl Fn() -> Result<(), String>,
) -> Result<FullFileWindow, String> {
    check()?;
    let page = out.page;
    let limit = if page.is_some() { MAX_PAGED_FULL_FILE_LINES } else { MAX_FULL_FILE_LINES };
    // Bound line-index allocations even for a blob containing only newlines.
    let old_lines = old_text.lines().take(limit + 1).collect::<Vec<_>>();
    let new_lines = new_text.lines().take(limit + 1).collect::<Vec<_>>();
    if old_lines.len() > limit || new_lines.len() > limit {
        return Err(if page.is_some() {
            "Full-file preview exceeds 200,000 lines; use Differences only".into()
        } else {
            "Full-file preview exceeds 8,192 lines; use Differences only".into()
        });
    }
    check()?;
    let changes = align_git_file_patch(patch);
    if changes.clipped {
        return Err("Git patch was clipped; full-file alignment is unavailable".into());
    }
    check()?;
    let (mut old_cursor, mut new_cursor) = (1usize, 1usize);
    let mut had_hunk = false;
    for row in changes.rows {
        check()?;
        if let Some(header) = row.label {
            if let Some((old_start, new_start)) = full_file_hunk_cursors(&header) {
                had_hunk = true;
                append_unchanged_gap(
                    &mut out,
                    &old_lines,
                    &new_lines,
                    &mut old_cursor,
                    &mut new_cursor,
                    old_start,
                    new_start,
                    &check,
                )?;
            }
            // Hunk metadata and \No newline sentinels aren't file contents.
            continue;
        }
        for cell in [&row.old, &row.new].into_iter().flatten() {
            let (lines, cursor) = if cell.kind == GitDiffCellKind::Removed {
                (&old_lines, &mut old_cursor)
            } else if cell.kind == GitDiffCellKind::Added {
                (&new_lines, &mut new_cursor)
            } else {
                // Context pairs are validated separately below.
                continue;
            };
            if cell.line != *cursor || lines.get(*cursor - 1).is_none_or(|line| *line != cell.text)
            {
                return Err("Diff contents differ from full-file source; reopen comparison".into());
            }
            *cursor += 1;
        }
        // For context rows, both sides advance, and are verified against
        // their respective original snapshots including Unicode and CRLF.
        if row
            .old
            .as_ref()
            .is_some_and(|c| c.kind == GitDiffCellKind::Context)
        {
            for (cell, lines, cursor) in [
                (row.old.as_ref(), &old_lines, &mut old_cursor),
                (row.new.as_ref(), &new_lines, &mut new_cursor),
            ] {
                let cell = cell.ok_or("Missing peer context line in Git diff")?;
                if cell.kind != GitDiffCellKind::Context
                    || cell.line != *cursor
                    || lines.get(*cursor - 1).is_none_or(|text| *text != cell.text)
                {
                    return Err("Git context changed while building full-file preview".into());
                }
                *cursor += 1;
            }
        }
        out.push(row)?;
    }
    if !had_hunk && old_lines != new_lines {
        return Err("File contents differ but Git returned no complete text hunk".into());
    }
    append_unchanged_gap(
        &mut out,
        &old_lines,
        &new_lines,
        &mut old_cursor,
        &mut new_cursor,
        old_lines.len() + 1,
        new_lines.len() + 1,
        &check,
    )?;
    check()?;
    Ok(out)
}

/// A full-file unified viewport uses the same verified source rows, without
/// recreating or re-diffing files. Replacements become old then new lines.
pub fn flatten_full_file_rows(full: &GitSplitDiffView) -> Vec<GitDiffCell> {
    let mut out = Vec::with_capacity(full.rows.len());
    for row in &full.rows {
        match (&row.old, &row.new) {
            (Some(old), Some(new))
                if old.kind == GitDiffCellKind::Context && new.kind == GitDiffCellKind::Context =>
            {
                out.push(new.clone());
            }
            (old, new) => {
                if let Some(old) = old {
                    out.push(old.clone());
                }
                if let Some(new) = new {
                    out.push(new.clone());
                }
            }
        }
    }
    out
}

/// One target per contiguous changed block, never per line or hunk header.
/// Empty peers and equal context are already resolved in the row projection.
fn change_starts(changes: impl IntoIterator<Item = bool>) -> Vec<usize> {
    let mut previous = false;
    changes
        .into_iter()
        .enumerate()
        .filter_map(|(index, changed)| {
            let start = changed && !previous;
            previous = changed;
            start.then_some(index)
        })
        .collect()
}

pub fn split_change_starts(rows: &[GitSplitDiffRow]) -> Vec<usize> {
    change_starts(rows.iter().map(|row| {
        row.label.is_none()
            && [&row.old, &row.new]
                .into_iter()
                .flatten()
                .any(|cell| cell.kind != GitDiffCellKind::Context)
    }))
}

pub fn unified_change_starts(rows: &[GitDiffCell]) -> Vec<usize> {
    change_starts(
        rows.iter()
            .map(|cell| cell.kind != GitDiffCellKind::Context),
    )
}

/// Navigate without wrapping or manufacturing an invalid row at either end.
pub fn adjacent_change(selected: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match selected.filter(|&index| index < count) {
        Some(index) if forward => index.checked_add(1).filter(|&next| next < count),
        Some(index) => index.checked_sub(1),
        None if forward => Some(0),
        None => Some(count - 1),
    }
}

/// A virtual row either displays an original immutable row or a reversible
/// marker for a contiguous run of identical source lines. Fold ids are the
/// source start indexes and stay stable across all expand/collapse operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareDisplayRow {
    Source(usize),
    Fold {
        start: usize,
        len: usize,
        expanded: bool,
    },
}

impl CompareDisplayRow {
    pub fn source_anchor(self) -> usize {
        match self {
            Self::Source(index) => index,
            Self::Fold { start, .. } => start,
        }
    }
}

const FOLD_CONTEXT_LINES: usize = 3;
const MIN_HIDDEN_LINES: usize = 4;

fn unchanged_fold_ranges(
    context: impl IntoIterator<Item = bool>,
    has_changes: bool,
) -> Vec<std::ops::Range<usize>> {
    if !has_changes {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut start = None;
    for (index, unchanged) in context
        .into_iter()
        .chain(std::iter::once(false))
        .enumerate()
    {
        if unchanged {
            start.get_or_insert(index);
        } else if let Some(begin) = start.take() {
            if index - begin >= FOLD_CONTEXT_LINES * 2 + MIN_HIDDEN_LINES {
                ranges.push(begin + FOLD_CONTEXT_LINES..index - FOLD_CONTEXT_LINES);
            }
        }
    }
    ranges
}

pub fn split_context_folds(rows: &[GitSplitDiffRow]) -> Vec<std::ops::Range<usize>> {
    unchanged_fold_ranges(
        rows.iter().map(|row| {
            row.label.is_none()
                && row
                    .old
                    .as_ref()
                    .is_some_and(|cell| cell.kind == GitDiffCellKind::Context)
                && row
                    .new
                    .as_ref()
                    .is_some_and(|cell| cell.kind == GitDiffCellKind::Context)
        }),
        !split_change_starts(rows).is_empty(),
    )
}

pub fn unified_context_folds(rows: &[GitDiffCell]) -> Vec<std::ops::Range<usize>> {
    unchanged_fold_ranges(
        rows.iter()
            .map(|cell| cell.kind == GitDiffCellKind::Context),
        rows.iter()
            .any(|cell| cell.kind != GitDiffCellKind::Context),
    )
}

/// Source text and line identities are not copied or rewritten. Rebuild the
/// compact projection only when a fold changes, never during a scroll frame.
#[derive(Debug)]
pub struct CompareContextProjection {
    source_len: usize,
    folds: Vec<std::ops::Range<usize>>,
    expanded: std::collections::BTreeSet<usize>,
    rows: std::sync::Arc<Vec<CompareDisplayRow>>,
    source_to_display: Vec<usize>,
}

impl CompareContextProjection {
    pub fn new(source_len: usize, folds: Vec<std::ops::Range<usize>>) -> Self {
        debug_assert!(folds.iter().all(|r| r.start < r.end && r.end <= source_len));
        debug_assert!(folds.windows(2).all(|w| w[0].end <= w[1].start));
        let mut projection = Self {
            source_len,
            folds,
            expanded: Default::default(),
            rows: Default::default(),
            source_to_display: Vec::new(),
        };
        projection.rebuild();
        projection
    }

    pub fn rows(&self) -> std::sync::Arc<Vec<CompareDisplayRow>> {
        self.rows.clone()
    }

    pub fn display_for_source(&self, source: usize) -> Option<usize> {
        self.source_to_display.get(source).copied()
    }

    pub fn has_folds(&self) -> bool {
        !self.folds.is_empty()
    }

    pub fn all_expanded(&self) -> bool {
        self.expanded.len() == self.folds.len()
    }

    /// Open only the containing fold, preserving all other user choices.
    pub fn reveal_source(&mut self, source: usize) -> bool {
        let index = self.folds.partition_point(|range| range.end <= source);
        let Some(range) = self
            .folds
            .get(index)
            .filter(|range| range.contains(&source))
        else {
            return false;
        };
        if self.expanded.insert(range.start) {
            self.rebuild();
            true
        } else {
            false
        }
    }

    pub fn toggle(&mut self, start: usize) -> bool {
        if self
            .folds
            .binary_search_by_key(&start, |r| r.start)
            .is_err()
        {
            return false;
        }
        if !self.expanded.remove(&start) {
            self.expanded.insert(start);
        }
        self.rebuild();
        true
    }

    pub fn toggle_all(&mut self) -> bool {
        if !self.has_folds() {
            return false;
        }
        if self.all_expanded() {
            self.expanded.clear();
        } else {
            self.expanded = self.folds.iter().map(|range| range.start).collect();
        }
        self.rebuild();
        true
    }

    fn rebuild(&mut self) {
        let mut rows = Vec::with_capacity(self.source_len);
        let mut map = vec![0; self.source_len];
        let mut source = 0;
        for range in &self.folds {
            while source < range.start {
                map[source] = rows.len();
                rows.push(CompareDisplayRow::Source(source));
                source += 1;
            }
            let expanded = self.expanded.contains(&range.start);
            let marker = rows.len();
            rows.push(CompareDisplayRow::Fold {
                start: range.start,
                len: range.len(),
                expanded,
            });
            while source < range.end {
                if expanded {
                    map[source] = rows.len();
                    rows.push(CompareDisplayRow::Source(source));
                } else {
                    map[source] = marker;
                }
                source += 1;
            }
        }
        while source < self.source_len {
            map[source] = rows.len();
            rows.push(CompareDisplayRow::Source(source));
            source += 1;
        }
        self.rows = std::sync::Arc::new(rows);
        self.source_to_display = map;
    }
}

/// Two independent lanes retain both kinds of edits when several source rows
/// project to a single overview pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompareOverviewKind {
    pub removed: bool,
    pub added: bool,
}

impl CompareOverviewKind {
    fn include(&mut self, kind: GitDiffCellKind) {
        match kind {
            GitDiffCellKind::Removed => self.removed = true,
            GitDiffCellKind::Added => self.added = true,
            GitDiffCellKind::Context => {}
        }
    }

    fn changed(self) -> bool {
        self.removed || self.added
    }
}

pub fn split_overview_kinds(rows: &[GitSplitDiffRow]) -> Vec<CompareOverviewKind> {
    rows.iter()
        .map(|row| {
            let mut kind = CompareOverviewKind::default();
            for cell in [&row.old, &row.new].into_iter().flatten() {
                kind.include(cell.kind);
            }
            kind
        })
        .collect()
}

pub fn unified_overview_kinds(rows: &[GitDiffCell]) -> Vec<CompareOverviewKind> {
    rows.iter()
        .map(|cell| {
            let mut kind = CompareOverviewKind::default();
            kind.include(cell.kind);
            kind
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompareOverviewBucket {
    pub kind: CompareOverviewKind,
    /// An actual changed display row, not a rounded approximate line.
    pub target: Option<usize>,
}

pub const MAX_OVERVIEW_BUCKETS: usize = 1024;

/// Aggregate the projected rows into a bounded pixel-scale overview. Each
/// changed row occupies at least one bucket, including one-line changes in a
/// long file. Both lanes survive collisions, and clicks can resolve to a real
/// changed row even when several changes share one pixel.
pub fn compare_overview_buckets(
    rows: &[CompareDisplayRow],
    kinds: &[CompareOverviewKind],
    count: usize,
) -> Vec<CompareOverviewBucket> {
    let count = count.min(MAX_OVERVIEW_BUCKETS);
    let mut buckets = vec![CompareOverviewBucket::default(); count];
    if rows.is_empty() || count == 0 {
        return buckets;
    }
    for (display, row) in rows.iter().enumerate() {
        let CompareDisplayRow::Source(source) = *row else {
            continue;
        };
        let Some(kind) = kinds.get(source).copied().filter(|kind| kind.changed()) else {
            continue;
        };
        let first = display * count / rows.len();
        let end = ((display + 1) * count).div_ceil(rows.len()).min(count);
        for bucket in &mut buckets[first..end] {
            bucket.kind.removed |= kind.removed;
            bucket.kind.added |= kind.added;
            bucket.target.get_or_insert(display);
        }
    }
    buckets
}

pub fn overview_target(
    buckets: &[CompareOverviewBucket],
    row_count: usize,
    fraction: f32,
) -> Option<usize> {
    if row_count == 0 || !fraction.is_finite() {
        return None;
    }
    let fraction = fraction.clamp(0., 1.);
    if !buckets.is_empty() {
        let index = ((fraction * buckets.len() as f32) as usize).min(buckets.len() - 1);
        if let Some(target) = buckets[index].target.filter(|&target| target < row_count) {
            return Some(target);
        }
    }
    Some(((fraction * row_count as f32) as usize).min(row_count - 1))
}

/// Current viewport relative to the projected document, even when every row
/// fits and the native scrollbar is absent.
pub fn overview_viewport(row_count: usize, top_rows: f32, visible_rows: f32) -> (f32, f32) {
    if row_count == 0 || !top_rows.is_finite() || !visible_rows.is_finite() {
        return (0., 0.);
    }
    let total = row_count as f32;
    let visible = visible_rows.clamp(0., total);
    let top = top_rows.clamp(0., total - visible);
    (top / total, (top + visible) / total)
}

/// Preserve the original unified patch order, including file headers, binary
/// notices and EOF metadata. A metadata row is represented by line zero (not a
/// file line); it never contributes to navigation or the colored overview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitUnifiedPatchRow {
    pub cell: GitDiffCell,
    pub metadata: bool,
}

fn patch_range(header: &str) -> Option<((usize, usize), (usize, usize))> {
    let (ranges, _) = header.strip_prefix("@@ ")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    let parse = |range: &str, sign: char| {
        let range = range.strip_prefix(sign)?;
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        let start = start.parse::<usize>().ok()?;
        let count = count.parse::<usize>().ok()?;
        if (start == 0 && count != 0) || start.checked_add(count).is_none() {
            return None;
        }
        Some((start, count))
    };
    Some((parse(old, '-')?, parse(new, '+')?))
}

/// The raw patch remains the lossless fallback for exceptionally dense or
/// very long input. Do not clip lines or reorder replacements in Unified.
pub fn project_unified_patch(
    patch: &str,
    aligned: &[GitSplitDiffRow],
) -> Option<Vec<GitUnifiedPatchRow>> {
    const MAX_PATCH_ROWS: usize = MAX_ROWS * 2;
    const MAX_PATCH_LINE_BYTES: usize = MAX_CELL_CHARS * 4;
    if patch.len() > MAX_DIFF_BYTES {
        return None;
    }
    let mut highlights = std::collections::BTreeMap::new();
    for row in aligned {
        for cell in [&row.old, &row.new].into_iter().flatten() {
            if !cell.highlights.is_empty() {
                highlights.insert((cell.kind == GitDiffCellKind::Added, cell.line), cell);
            }
        }
    }
    let mut rows = Vec::new();
    let mut cursor = None;
    for line in patch.lines() {
        if rows.len() == MAX_PATCH_ROWS || line.len() > MAX_PATCH_LINE_BYTES {
            return None;
        }
        let mut cell = None;
        if line.starts_with("@@ ") {
            cursor = patch_range(line);
        } else if line.starts_with("diff --git ") || line.starts_with("@@@ ") {
            cursor = None;
        } else if let Some(((old, old_left), (new, new_left))) = cursor.as_mut() {
            let mut take = |prefix: char| -> Option<(usize, GitDiffCellKind)> {
                match prefix {
                    '-' if *old_left > 0 => {
                        let number = *old;
                        *old += 1;
                        *old_left -= 1;
                        Some((number, GitDiffCellKind::Removed))
                    }
                    '+' if *new_left > 0 => {
                        let number = *new;
                        *new += 1;
                        *new_left -= 1;
                        Some((number, GitDiffCellKind::Added))
                    }
                    ' ' if *old_left > 0 && *new_left > 0 => {
                        let number = *new;
                        *old += 1;
                        *old_left -= 1;
                        *new += 1;
                        *new_left -= 1;
                        Some((number, GitDiffCellKind::Context))
                    }
                    _ => None,
                }
            };
            if let Some(prefix) = line.chars().next() {
                if let Some((number, kind)) = take(prefix) {
                    let text = &line[1..];
                    let ranges = highlights
                        .get(&(kind == GitDiffCellKind::Added, number))
                        .filter(|previous| previous.kind == kind && previous.text == text)
                        .map(|previous| previous.highlights.clone())
                        .unwrap_or_default();
                    cell = Some(GitDiffCell {
                        line: number,
                        text: text.to_owned(),
                        kind,
                        highlights: ranges,
                    });
                } else if !line.starts_with("\\ No newline at end of file") {
                    cursor = None;
                }
            } else {
                cursor = None;
            }
        }
        rows.push(match cell {
            Some(cell) => GitUnifiedPatchRow {
                cell,
                metadata: false,
            },
            None => GitUnifiedPatchRow {
                cell: GitDiffCell {
                    line: 0,
                    text: line.to_owned(),
                    kind: GitDiffCellKind::Context,
                    highlights: Vec::new(),
                },
                metadata: true,
            },
        });
    }
    Some(rows)
}

pub fn patch_change_starts(rows: &[GitUnifiedPatchRow]) -> Vec<usize> {
    let mut previous = false;
    rows.iter()
        .enumerate()
        .filter_map(|(index, row)| {
            // Git can place the EOF notice between a removal and its addition.
            if row.metadata && row.cell.text.starts_with("\\ No newline at end of file") {
                return None;
            }
            let changed = !row.metadata && row.cell.kind != GitDiffCellKind::Context;
            let start = changed && !previous;
            previous = changed;
            start.then_some(index)
        })
        .collect()
}

pub fn patch_overview_kinds(rows: &[GitUnifiedPatchRow]) -> Vec<CompareOverviewKind> {
    rows.iter()
        .map(|row| {
            let mut kind = CompareOverviewKind::default();
            if !row.metadata {
                kind.include(row.cell.kind);
            }
            kind
        })
        .collect()
}

/// Find the nearest changed block to a display position in O(log changes),
/// with ties resolved to the previous block. Folding only changes the mapping.
pub fn nearest_change_index(
    changes: &[usize],
    position: usize,
    display: impl Fn(usize) -> Option<usize>,
) -> Option<usize> {
    let next = changes.partition_point(|&source| display(source).unwrap_or(usize::MAX) <= position);
    let previous = next.checked_sub(1);
    match (previous, (next < changes.len()).then_some(next)) {
        (Some(left), Some(right)) => {
            let left_distance = position.abs_diff(display(changes[left])?);
            let right_distance = position.abs_diff(display(changes[right])?);
            Some(if left_distance <= right_distance {
                left
            } else {
                right
            })
        }
        (Some(index), None) | (None, Some(index)) => Some(index),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_inspect::{read_file_diff_page_for_area, GitChangeArea, GitSnapshot};
    use std::{fs, path::Path};

    #[test]
    fn unified_patch_keeps_raw_order_headers_eof_and_highlights() {
        let patch = "diff --git a/a b/a\nindex 123..456\n--- a/a\n+++ b/a\n@@ -1,2 +1,3 @@\n-value = 10;\n-other = 30;\n\\ No newline at end of file\n+log();\n+value = 20;\n+other = 40;\n\\ No newline at end of file\n@@ -10 +11 @@\n-old\n+new\n";
        let split = align_git_file_patch(patch);
        let rows = project_unified_patch(patch, &split.rows).unwrap();
        let reconstructed = rows
            .iter()
            .map(|r| {
                if r.metadata {
                    r.cell.text.clone()
                } else {
                    let prefix = match r.cell.kind {
                        GitDiffCellKind::Context => ' ',
                        GitDiffCellKind::Removed => '-',
                        GitDiffCellKind::Added => '+',
                    };
                    format!("{prefix}{}", r.cell.text)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        assert_eq!(reconstructed, patch);
        assert_eq!(patch_change_starts(&rows), [5, 13]);
        assert_eq!(rows[9].cell.line, 2);
        assert_eq!(
            rows[9]
                .cell
                .highlights
                .iter()
                .map(|r| &rows[9].cell.text[r.clone()])
                .collect::<Vec<_>>(),
            ["2"]
        );
        assert!(patch_overview_kinds(&rows)[5].removed);
        assert!(patch_overview_kinds(&rows)[8].added);
        assert!(!patch_overview_kinds(&rows)[7].changed());
    }

    #[test]
    fn unified_patch_preserves_non_text_and_truncated_input_as_metadata() {
        let patch = "Binary files a/a and b/a differ\n@@@ -1 -1 +1 @@@\n++combined\n@@ -0,0 +1 @@\n+hello\n... clipped\n";
        let rows = project_unified_patch(patch, &[]).unwrap();
        assert_eq!(patch_change_starts(&rows), [4]);
        assert!(rows[0].metadata && rows[1].metadata && rows[2].metadata && rows[5].metadata);
        assert_eq!(rows[4].cell.line, 1);
        assert!(project_unified_patch(&"x".repeat(MAX_CELL_CHARS * 4 + 1), &[]).is_none());
        assert!(project_unified_patch(&"\n".repeat(MAX_ROWS * 2 + 1), &[]).is_none());
        let rows = project_unified_patch("@@ -1 +1 @@\n-a\n+b\n--- unrelated\n", &[]).unwrap();
        assert!(rows[3].metadata);
    }

    #[test]
    fn nearest_change_uses_mapped_positions_and_handles_bounds() {
        let changes = [10, 50, 99];
        let display = |source| Some(source / 2);
        assert_eq!(nearest_change_index(&changes, 0, display), Some(0));
        assert_eq!(nearest_change_index(&changes, 15, display), Some(0));
        assert_eq!(nearest_change_index(&changes, 16, display), Some(1));
        assert_eq!(nearest_change_index(&changes, 70, display), Some(2));
        assert_eq!(nearest_change_index(&[], 0, display), None);
    }

    #[test]
    fn overview_keeps_both_edit_kinds_and_exact_targets_when_pixels_collide() {
        let mut kinds = vec![CompareOverviewKind::default(); 8000];
        kinds[4000].removed = true;
        kinds[4001].added = true;
        kinds[7999].added = true;
        let rows: Vec<_> = (0..kinds.len()).map(CompareDisplayRow::Source).collect();
        let buckets = compare_overview_buckets(&rows, &kinds, 100);
        assert_eq!(
            buckets[50].kind,
            CompareOverviewKind {
                removed: true,
                added: true
            }
        );
        assert_eq!(buckets[50].target, Some(4000));
        assert_eq!(overview_target(&buckets, rows.len(), 0.505), Some(4000));
        assert_eq!(overview_target(&buckets, rows.len(), 1.), Some(7999));
        assert_eq!(overview_target(&buckets, rows.len(), 0.), Some(0));
        assert_eq!(overview_target(&buckets, 0, 0.5), None);
        assert_eq!(overview_target(&buckets, rows.len(), f32::NAN), None);
        assert_eq!(
            compare_overview_buckets(&rows, &kinds, usize::MAX).len(),
            MAX_OVERVIEW_BUCKETS
        );
    }

    #[test]
    fn overview_tracks_fold_projection_and_never_marks_fold_placeholders() {
        let patch = "@@ -41 +41 @@\n-line 40\n+changed 40\n";
        let old: Vec<_> = (0..90).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[40] = "changed 40".into();
        let full = expand_git_patch_to_full_file(
            patch,
            &(old.join("\n") + "\n"),
            &(new.join("\n") + "\n"),
        )
        .unwrap();
        let kinds = split_overview_kinds(&full.rows);
        let mut projection =
            CompareContextProjection::new(full.rows.len(), split_context_folds(&full.rows));
        let folded = projection.rows();
        let buckets = compare_overview_buckets(&folded, &kinds, folded.len());
        let changed = projection.display_for_source(40).unwrap();
        assert_eq!(
            buckets
                .iter()
                .filter(|bucket| bucket.target.is_some())
                .count(),
            1
        );
        assert_eq!(
            buckets[changed].kind,
            CompareOverviewKind {
                removed: true,
                added: true
            }
        );
        assert_eq!(buckets[changed].target, Some(changed));
        projection.toggle_all();
        let expanded = projection.rows();
        let changed_expanded = projection.display_for_source(40).unwrap();
        assert!(changed_expanded > changed);
        let buckets = compare_overview_buckets(&expanded, &kinds, expanded.len());
        assert_eq!(buckets[changed_expanded].target, Some(changed_expanded));
        let unified = flatten_full_file_rows(&full);
        let kinds = unified_overview_kinds(&unified);
        assert!(kinds[40].removed && !kinds[40].added);
        assert!(kinds[41].added && !kinds[41].removed);
        assert_eq!(overview_viewport(100, 30., 20.), (0.3, 0.5));
        assert_eq!(overview_viewport(10, 5., 20.), (0., 1.));
        assert_eq!(overview_viewport(100, 95., 20.), (0.8, 1.));
        assert_eq!(overview_viewport(0, 1., 2.), (0., 0.));
    }

    #[test]
    fn context_folds_keep_three_lines_and_never_hide_changed_rows() {
        let context = [true; 15]
            .into_iter()
            .chain([false, false])
            .chain([true; 9])
            .chain([false])
            .chain([true; 10]);
        let ranges = unchanged_fold_ranges(context, true);
        assert_eq!(ranges, [3..12, 30..34]);
        assert!(unchanged_fold_ranges([true; 100], false).is_empty());
        let mut projection = CompareContextProjection::new(37, ranges);
        assert_eq!(projection.rows().len(), 26);
        for index in [15, 16, 26] {
            assert_eq!(
                projection.rows()[projection.display_for_source(index).unwrap()],
                CompareDisplayRow::Source(index)
            );
        }
        let marker = projection.display_for_source(8).unwrap();
        assert_eq!(
            projection.rows()[marker],
            CompareDisplayRow::Fold {
                start: 3,
                len: 9,
                expanded: false
            }
        );
        assert!(projection.toggle(3));
        assert_eq!(projection.rows().len(), 35);
        assert_eq!(
            projection.rows()[projection.display_for_source(8).unwrap()],
            CompareDisplayRow::Source(8)
        );
        assert!(projection.toggle(3));
        assert_eq!(projection.rows().len(), 26);
        assert!(!projection.toggle(4));
        assert!(projection.toggle_all());
        assert!(projection.all_expanded());
        assert_eq!(projection.rows().len(), 39);
        assert_eq!(
            projection
                .rows()
                .iter()
                .filter_map(|row| match row {
                    CompareDisplayRow::Source(index) => Some(*index),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            (0..37).collect::<Vec<_>>()
        );
        assert!(projection.toggle_all());
        assert_eq!(projection.rows().len(), 26);
        assert_eq!(projection.display_for_source(37), None);
    }

    #[test]
    fn context_folds_follow_aligned_split_and_unified_source_rows() {
        let old: Vec<_> = (0..90).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[40] = "changed 40".into();
        let full = expand_git_patch_to_full_file(
            "@@ -41 +41 @@\n-line 40\n+changed 40\n",
            &(old.join("\n") + "\n"),
            &(new.join("\n") + "\n"),
        )
        .unwrap();
        assert_eq!(split_context_folds(&full.rows), [3..37, 44..87]);
        let unified = flatten_full_file_rows(&full);
        assert_eq!(unified_context_folds(&unified), [3..37, 45..88]);
        let projection =
            CompareContextProjection::new(unified.len(), unified_context_folds(&unified));
        for index in [40, 41] {
            assert_eq!(
                projection.rows()[projection.display_for_source(index).unwrap()],
                CompareDisplayRow::Source(index)
            );
        }
        let same =
            expand_git_patch_to_full_file("", &(old.join("\n") + "\n"), &(old.join("\n") + "\n"))
                .unwrap();
        assert!(split_context_folds(&same.rows).is_empty());
        assert!(unified_context_folds(&flatten_full_file_rows(&same)).is_empty());
    }

    #[test]
    fn navigation_targets_real_changes_in_both_layouts() {
        let patch = "@@ -2,3 +2,4 @@\n context\n-value = old;\n+log();\n+value = new;\n tail\n@@ -8,2 +9,2 @@\n context2\n-abc\n+XYZ\n";
        let split = align_git_file_patch(patch);
        assert_eq!(split_change_starts(&split.rows), [2, 7]);
        let unified = flatten_full_file_rows(&split);
        assert_eq!(unified_change_starts(&unified), [1, 6]);
        assert!(split_change_starts(&[]).is_empty());
        assert!(unified_change_starts(&[]).is_empty());
    }

    #[test]
    fn change_navigation_is_bounded_and_handles_empty_snapshots() {
        assert_eq!(adjacent_change(None, 0, true), None);
        assert_eq!(adjacent_change(None, 0, false), None);
        assert_eq!(adjacent_change(None, 3, true), Some(0));
        assert_eq!(adjacent_change(None, 3, false), Some(2));
        assert_eq!(adjacent_change(Some(0), 3, false), None);
        assert_eq!(adjacent_change(Some(0), 3, true), Some(1));
        assert_eq!(adjacent_change(Some(2), 3, true), None);
        assert_eq!(adjacent_change(Some(2), 3, false), Some(1));
        assert_eq!(adjacent_change(Some(usize::MAX), 3, true), Some(0));
    }

    #[test]
    fn paired_replacements_precompute_only_changed_utf8_ranges() {
        let old = "head\n\tlet \u{4e2d}\u{1f600} = 1;\nend\n";
        let new = "head\nlog();\n\tlet \u{4e2d}\u{1f601} = 2;\nend\n";
        let patch = "@@ -1,3 +1,4 @@\n head\n-\tlet \u{4e2d}\u{1f600} = 1;\n+log();\n+\tlet \u{4e2d}\u{1f601} = 2;\n end\n";
        let full = expand_git_patch_to_full_file(patch, old, new).unwrap();
        assert_eq!(full.rows.len(), 4);
        assert!(full.rows[0].old.as_ref().unwrap().highlights.is_empty());
        assert!(full.rows[1].old.is_none());
        assert!(full.rows[1].new.as_ref().unwrap().highlights.is_empty());
        let left = full.rows[2].old.as_ref().unwrap();
        let right = full.rows[2].new.as_ref().unwrap();
        assert_eq!((left.line, right.line), (2, 3));
        let highlighted = |cell: &GitDiffCell| {
            cell.highlights
                .iter()
                .map(|r| cell.text[r.clone()].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(highlighted(left), ["\u{1f600}", "1"]);
        assert_eq!(highlighted(right), ["\u{1f601}", "2"]);
        assert!(full.rows[3].new.as_ref().unwrap().highlights.is_empty());
        let unified = flatten_full_file_rows(&full);
        assert_eq!(
            unified.iter().filter(|c| !c.highlights.is_empty()).count(),
            2
        );
        let patch_view = align_git_file_patch(patch);
        assert_eq!(patch_view.rows[3].old.as_ref(), Some(left));
        assert_eq!(patch_view.rows[3].new.as_ref(), Some(right));
    }

    #[test]
    fn unrelated_and_clipped_lines_have_only_line_level_tint() {
        let view = align_git_file_patch("@@ -1 +1 @@\n-abc\n+XYZ\n");
        assert!(view
            .rows
            .iter()
            .flat_map(|r| [&r.old, &r.new])
            .flatten()
            .all(|c| c.highlights.is_empty()));
        let prefix = "x".repeat(MAX_CELL_CHARS);
        let patch = format!("@@ -1 +1 @@\n-{prefix}a\n+{prefix}b\n");
        let view = align_git_file_patch(&patch);
        assert!(view.clipped);
        assert!(view
            .rows
            .iter()
            .flat_map(|r| [&r.old, &r.new])
            .flatten()
            .all(|c| c.highlights.is_empty()));
    }

    #[test]
    fn inserted_replacement_and_eof_marker_preserve_real_line_alignment() {
        let patch = "@@ -1,2 +1,3 @@\n-alpha = 1;\n-beta = 2;\n\\ No newline at end of file\n+log();\n+alpha = 10;\n+beta = 20;\n\\ No newline at end of file\n";
        let view = align_git_file_patch(patch);
        assert_eq!((view.additions, view.deletions), (3, 2));
        let rows: Vec<_> = view
            .rows
            .iter()
            .filter(|r| r.label.is_none())
            .map(|r| {
                (
                    r.old.as_ref().map(|c| c.line),
                    r.new.as_ref().map(|c| c.line),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![(None, Some(1)), (Some(1), Some(2)), (Some(2), Some(3))]
        );
        let full = expand_git_patch_to_full_file(
            patch,
            "alpha = 1;\nbeta = 2;",
            "log();\nalpha = 10;\nbeta = 20;",
        )
        .unwrap();
        assert_eq!(full.rows.len(), 3);
        assert_eq!(full.rows[1].old.as_ref().unwrap().text, "alpha = 1;");
        assert_eq!(full.rows[1].new.as_ref().unwrap().text, "alpha = 10;");
    }

    #[test]
    fn unrelated_replacement_lines_share_a_row_without_character_marks() {
        let view = align_git_file_patch("@@ -1 +1 @@\n-abc\n+XYZ\n");
        assert_eq!(view.rows.len(), 2);
        let (old, new) = (view.rows[1].old.as_ref(), view.rows[1].new.as_ref());
        assert!(old.is_some_and(|cell| cell.text == "abc" && cell.highlights.is_empty()));
        assert!(new.is_some_and(|cell| cell.text == "XYZ" && cell.highlights.is_empty()));
    }
    #[test]
    fn replacement_and_context_have_aligned_numbers_and_colors() {
        let patch = "diff --git a/a b/a\nindex 111..222\n--- a/a\n+++ b/a\n@@ -8,3 +8,4 @@\n context\n-value A = old\n-value B = old\n+value A = new\n+value B = new\n+extra\n tail\n";
        let view = align_git_file_patch(patch);
        assert_eq!((view.additions, view.deletions), (3, 2));
        assert_eq!(view.rows[0].label.as_deref(), Some("@@ -8,3 +8,4 @@"));
        assert_eq!(
            (
                view.rows[1].old.as_ref().unwrap().line,
                view.rows[1].new.as_ref().unwrap().line
            ),
            (8, 8)
        );
        assert_eq!(
            (
                view.rows[2].old.as_ref().unwrap().line,
                view.rows[2].new.as_ref().unwrap().line
            ),
            (9, 9)
        );
        assert_eq!(
            view.rows[2].old.as_ref().unwrap().kind,
            GitDiffCellKind::Removed
        );
        assert_eq!(
            view.rows[2].new.as_ref().unwrap().kind,
            GitDiffCellKind::Added
        );
        assert!(view.rows[4].old.is_none());
        assert_eq!(view.rows[4].new.as_ref().unwrap().line, 11);
        assert_eq!(
            (
                view.rows[5].old.as_ref().unwrap().line,
                view.rows[5].new.as_ref().unwrap().line
            ),
            (11, 12)
        );
    }

    #[test]
    fn multi_hunk_deletion_empty_line_and_crlf_are_safe() {
        let patch = "@@ -1,2 +1,1 @@\r\n-first\r\n \r\n@@ -90,2 +89,3 @@ later\r\n last\r\n+\r\n+second\r\n\\ No newline at end of file\r\n";
        let v = align_git_file_patch(patch);
        assert_eq!((v.additions, v.deletions), (2, 1));
        assert!(v
            .rows
            .iter()
            .any(|r| r.old.as_ref().is_some_and(|cell| cell.line == 90)));
        assert!(v
            .rows
            .iter()
            .any(|r| r.new.as_ref().is_some_and(|cell| cell.text.is_empty())));
        assert!(v.rows.iter().any(|r| r
            .label
            .as_ref()
            .is_some_and(|text| text.contains("No newline"))));
    }

    #[test]
    fn no_diff_binary_and_malformed_hunks_have_safe_fallbacks() {
        let empty =
            align_git_file_patch("No differences between HEAD and the current working file.");
        assert_eq!(empty.rows.len(), 1);
        assert!(empty.rows[0].label.is_some());
        let binary = align_git_file_patch("Binary files a/x and b/x differ\n");
        assert!(binary.rows[0].label.as_ref().unwrap().contains("Binary"));
        let malformed = align_git_file_patch("@@ -not-a-number +3 @@\n+data\n");
        assert_eq!(malformed.additions, 0);
        assert_eq!(
            malformed.rows[0].label.as_deref(),
            Some("No text changes to display")
        );
    }

    #[test]
    fn oversized_patch_and_display_cells_clip_without_panicking() {
        assert!(align_git_file_patch(&"x".repeat(MAX_DIFF_BYTES + 1)).clipped);
        let patch = format!(
            "@@ -1 +1 @@\n-{}\n+value\n",
            "長".repeat(MAX_CELL_CHARS + 9)
        );
        let v = align_git_file_patch(&patch);
        assert!(v.clipped);
        assert!(v.rows.iter().any(|row| row
            .old
            .as_ref()
            .is_some_and(|cell| cell.text.contains("[display line clipped]"))));
    }

    #[test]
    fn full_file_includes_unmodified_prefix_suffix_and_middle() {
        let old = "start\nsame1\nvalue = was\nsame2\nsame3\nsame4\nend\n";
        let new = "start\nsame1\nvalue = now\nsame2\nsame3\nsame4\nend\n";
        let patch =
            "diff --git a/a b/a\n@@ -2,5 +2,5 @@\n same1\n-value = was\n+value = now\n same2\n same3\n same4\n";
        let full = expand_git_patch_to_full_file(patch, old, new).unwrap();
        assert_eq!(full.rows.len(), 7);
        assert_eq!((full.additions, full.deletions), (1, 1));
        assert_eq!(full.rows[0].old.as_ref().unwrap().text, "start");
        assert_eq!(full.rows[6].new.as_ref().unwrap().text, "end");
        assert_eq!(full.rows[2].old.as_ref().unwrap().text, "value = was");
        assert_eq!(full.rows[2].new.as_ref().unwrap().text, "value = now");
        assert!(full.rows.iter().all(|r| r.label.is_none()));
        let flat = flatten_full_file_rows(&full);
        assert_eq!(flat.len(), 8);
        assert_eq!(flat[2].kind, GitDiffCellKind::Removed);
        assert_eq!(flat[3].kind, GitDiffCellKind::Added);
        assert_eq!(flat[7].text, "end");
    }

    #[test]
    fn full_file_handles_far_apart_hunks_and_zero_count_boundaries() {
        let mut old = (1..=24).map(|i| format!("line {i}")).collect::<Vec<_>>();
        let mut new = old.clone();
        old[3] = "old fourth".into();
        new[3] = "new fourth".into();
        old[20] = "old twenty-one".into();
        new[20] = "new twenty-one".into();
        let old_text = format!("{}\n", old.join("\n"));
        let new_text = format!("{}\n", new.join("\n"));
        let patch = "@@ -3,3 +3,3 @@\n line 3\n-old fourth\n+new fourth\n line 5\n@@ -20,3 +20,3 @@\n line 20\n-old twenty-one\n+new twenty-one\n line 22\n";
        let full = expand_git_patch_to_full_file(patch, &old_text, &new_text).unwrap();
        assert_eq!(full.rows.len(), 24);
        assert_eq!((full.additions, full.deletions), (2, 2));
        assert_eq!(full.rows[11].old.as_ref().unwrap().text, "line 12");

        let old = "first\nthird\n";
        let new = "first\nsecond\nthird\n";
        let patch = "@@ -1,0 +2 @@\n+second\n";
        let full = expand_git_patch_to_full_file(patch, old, new).unwrap();
        assert_eq!(full.rows.len(), 3);
        assert!(full.rows[1].old.is_none());
        assert_eq!(full.rows[1].new.as_ref().unwrap().line, 2);
        let deleted = expand_git_patch_to_full_file("@@ -2 +1,0 @@\n-second\n", new, old).unwrap();
        assert_eq!(deleted.rows.len(), 3);
        assert!(deleted.rows[1].new.is_none());
    }

    #[test]
    fn unchanged_full_file_and_deleted_file_keep_every_line() {
        let text = "第一行\r\n第二行\r\n";
        let view = expand_git_patch_to_full_file(
            "No differences between HEAD and the current working file.",
            text,
            text,
        )
        .unwrap();
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[1].old.as_ref().unwrap().text, "第二行");
        assert_eq!((view.additions, view.deletions), (0, 0));
        let deleted = expand_git_patch_to_full_file(
            "@@ -1,2 +0,0 @@\n-第一行\n-第二行\n",
            "第一行\n第二行\n",
            "",
        )
        .unwrap();
        assert_eq!(deleted.rows.len(), 2);
        assert!(deleted.rows.iter().all(|row| row.new.is_none()));
    }

    #[test]
    fn full_file_refuses_partial_or_inconsistent_views() {
        assert!(expand_git_patch_to_full_file(
            "@@ -2 +2 @@\n-old\n+new\n",
            "first\nold\n",
            "first\nwrong\n"
        )
        .is_err());
        assert!(expand_git_patch_to_full_file(
            "@@ -1 +1 @@\n-old\n+new\n… Comparison truncated at 128 KiB. No files were modified.",
            "old\n",
            "new\n",
        )
        .is_err());
        assert!(expand_git_patch_to_full_file("", "alpha\n", "beta\n").is_err());
        assert!(expand_git_patch_to_full_file(
            "",
            &"hello\n".repeat(MAX_FULL_FILE_LINES + 1),
            &"hello\n".repeat(MAX_FULL_FILE_LINES + 1),
        )
        .is_err());
    }

    #[test]
    fn real_staged_unstaged_and_conflicted_git_areas_remain_isolated() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        let relative = Path::new("dual.txt");
        let path = temp.path().join(relative);
        fs::write(&path, "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        index.write().unwrap();
        let sig = git2::Signature::now("Diff QA", "qa@example.invalid").unwrap();
        let base_oid = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        drop(tree);
        fs::write(&path, "staged\n").unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        drop(index);
        fs::write(&path, "working\n").unwrap();
        let before_index = fs::read(repo.path().join("index")).unwrap();
        let before_head = repo.head().unwrap().target();
        let rows = GitSnapshot::load(temp.path()).unwrap().visible_rows("");
        assert_eq!(
            rows.iter().filter(|row| row.relative == relative).count(),
            2
        );
        assert!(rows.iter().any(|row| row.area == GitChangeArea::Staged));
        assert!(rows.iter().any(|row| row.area == GitChangeArea::Changes));
        let staged =
            read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Staged, 0).unwrap();
        let working =
            read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Changes, 0).unwrap();
        let staged_split = align_git_file_patch(&staged.text);
        let working_split = align_git_file_patch(&working.text);
        assert!(staged_split
            .rows
            .iter()
            .any(|row| row.new.as_ref().is_some_and(|cell| cell.text == "staged")));
        assert!(!staged_split
            .rows
            .iter()
            .any(|row| row.new.as_ref().is_some_and(|cell| cell.text == "working")));
        assert!(working_split
            .rows
            .iter()
            .any(|row| row.new.as_ref().is_some_and(|cell| cell.text == "working")));
        assert!(!working_split
            .rows
            .iter()
            .any(|row| row.new.as_ref().is_some_and(|cell| cell.text == "staged")));
        assert_eq!(fs::read(repo.path().join("index")).unwrap(), before_index);
        assert_eq!(repo.head().unwrap().target(), before_head);

        // Divergent, true two-parent merge conflicts in a disposable repo:
        // normal Staged/Changes viewers must refuse the unresolved file.
        fs::write(&path, "ours\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        index.write().unwrap();
        let base = repo.find_commit(base_oid).unwrap();
        let ours_oid = repo
            .commit(Some("HEAD"), &sig, &sig, "ours", &tree, &[&base])
            .unwrap();
        drop(tree);
        drop(index);
        let base_tree = base.tree().unwrap();
        let mut builder = repo.treebuilder(Some(&base_tree)).unwrap();
        let theirs_blob = repo.blob(b"theirs\n").unwrap();
        builder.insert("dual.txt", theirs_blob, 0o100644).unwrap();
        let theirs_tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let theirs_oid = repo
            .commit(None, &sig, &sig, "theirs", &theirs_tree, &[&base])
            .unwrap();
        assert_eq!(repo.head().unwrap().target(), Some(ours_oid));
        let annotated = repo.find_annotated_commit(theirs_oid).unwrap();
        repo.merge(&[&annotated], None, None).unwrap();
        assert!(repo.index().unwrap().has_conflicts());
        let conflicted = GitSnapshot::load(temp.path()).unwrap().visible_rows("");
        assert!(conflicted
            .iter()
            .any(|row| row.area == GitChangeArea::Conflicts));
        for area in [
            GitChangeArea::Conflicts,
            GitChangeArea::Staged,
            GitChangeArea::Changes,
        ] {
            assert!(read_file_diff_page_for_area(temp.path(), relative, area, 0).is_err());
        }
    }

    #[test]
    fn paged_full_rows_equal_regular_alignment_across_boundaries() {
        let before: Vec<_> = (1..=1537).map(|line| format!("line {line}")).collect();
        let mut after = before.clone();
        // Cross a 512-row boundary with insertion, deletion and replacement.
        after[511] = "changed at boundary".into();
        after.insert(512, "inserted after boundary".into());
        after.remove(1024);
        let old = before.join("\n") + "\n";
        let new = after.join("\n") + "\n";
        let patch = concat!(
            "@@ -512 +512,2 @@\n",
            "-line 512\n+changed at boundary\n+inserted after boundary\n",
            "@@ -1024 +1024,0 @@\n-line 1024\n"
        );
        let full = expand_git_patch_to_full_file(patch, &old, &new).unwrap();
        let mut joined = Vec::new();
        let mut added = 0;
        let mut deleted = 0;
        let first = expand_git_patch_to_full_file_page(patch, &old, &new, 0, || Ok(())).unwrap();
        let info = first.page.unwrap();
        assert_eq!(info.total_rows, full.rows.len());
        assert_eq!(info.first_change_page, Some(0));
        for page in 0..info.page_count() {
            let current = expand_git_patch_to_full_file_page(patch, &old, &new, page, || Ok(())).unwrap();
            assert_eq!(current.page.unwrap().visible_rows(), page * FULL_FILE_PAGE_ROWS..((page + 1) * FULL_FILE_PAGE_ROWS).min(full.rows.len()));
            assert!(current.view.rows.len() <= FULL_FILE_PAGE_ROWS);
            added += current.view.additions;
            deleted += current.view.deletions;
            joined.extend(current.view.rows);
        }
        assert_eq!(joined, full.rows);
        assert_eq!((added, deleted), (full.additions, full.deletions));
        assert!(expand_git_patch_to_full_file_page(patch, &old, &new, info.page_count(), || Ok(())).is_err());
        let bad = new.replace("line 1500\n", "unexpected stale content\n");
        assert!(expand_git_patch_to_full_file_page(patch, &old, &bad, 0, || Ok(())).is_err());
    }

    #[test]
    fn paged_full_projection_bounds_and_cancellation_check_off_page_lines() {
        use std::cell::Cell;
        let old = "unchanged\n".repeat(30_000);
        let new = old.clone();
        let page = expand_git_patch_to_full_file_page("", &old, &new, 40, || Ok(())).unwrap();
        assert_eq!(page.view.rows.len(), FULL_FILE_PAGE_ROWS);
        assert_eq!(page.view.rows[0].old.as_ref().unwrap().line, 40 * FULL_FILE_PAGE_ROWS + 1);
        assert_eq!(page.page.unwrap().total_rows, 30_000);
        let checks = Cell::new(0);
        let result = expand_git_patch_to_full_file_page("", &old, &new, 0, || {
            checks.set(checks.get() + 1);
            if checks.get() > 12 { Err("cancelled test".into()) } else { Ok(()) }
        });
        assert_eq!(result.unwrap_err(), "cancelled test");
        let excessive = "\n".repeat(MAX_PAGED_FULL_FILE_LINES + 1);
        assert!(expand_git_patch_to_full_file_page("", &excessive, &excessive, 0, || Ok(())).is_err());
        let long = format!("{}{}\n", old, "x".repeat(MAX_CELL_CHARS + 1));
        assert!(expand_git_patch_to_full_file_page("", &long, &long, 0, || Ok(())).is_err());
    }


    #[test]
    fn indexed_pages_match_verified_windows_for_unicode_crlf_and_boundary_edits() {
        let before: Vec<_> = (1..=2100).map(|line| format!("line {line} 測試🙂")).collect();
        let mut after = before.clone();
        after[511] = "changed at boundary".into();
        after.insert(512, "inserted after boundary".into());
        after.remove(1024);
        after[1700] = "another change".into();
        let old = before.join("\r\n") + "\r\n";
        let new = after.join("\r\n") + "\r\n";
        let patch = concat!(
            "@@ -512 +512,2 @@\n",
            "-line 512 測試🙂\n+changed at boundary\n+inserted after boundary\n",
            "@@ -1024 +1024,0 @@\n-line 1024 測試🙂\n",
            "@@ -1701 +1701 @@\n-line 1701 測試🙂\n+another change\n"
        );
        let index = build_paged_full_file_index(patch, &old, new.clone(), || Ok(())).unwrap();
        let info = index.page(0, || Ok(())).unwrap().page.unwrap();
        let reference = expand_git_patch_to_full_file(patch, &old, &new).unwrap();
        assert_eq!(info.total_rows, reference.rows.len());
        assert_eq!(info.first_change_page, Some(0));
        let mut change_pages = reference.rows.iter().enumerate().filter_map(|(i, row)| {
            [&row.old, &row.new].into_iter().flatten().any(|cell| cell.kind != GitDiffCellKind::Context)
                .then_some(i / FULL_FILE_PAGE_ROWS)
        }).collect::<Vec<_>>();
        change_pages.dedup();
        assert!(change_pages.len() >= 3);
        for page in 0..info.page_count() {
            assert_eq!(index.adjacent_change_page(page, false), change_pages.iter().rev().find(|&&p| p < page).copied());
            assert_eq!(index.adjacent_change_page(page, true), change_pages.iter().find(|&&p| p > page).copied());
        }
        for page in 0..info.page_count() {
            let expected = expand_git_patch_to_full_file_page(patch, &old, &new, page, || Ok(())).unwrap();
            let actual = index.page(page, || Ok(())).unwrap();
            assert_eq!(actual.page, expected.page);
            assert_eq!(actual.view.rows, expected.view.rows);
            assert_eq!((actual.view.additions, actual.view.deletions), (expected.view.additions, expected.view.deletions));
        }
        assert!(index.page(info.page_count(), || Ok(())).is_err());
        assert!(index.page(0, || Err("cancelled".into())).is_err());
        let invalid = new.replace("line 2000 測試🙂", "stale off-page");
        assert!(build_paged_full_file_index(patch, &old, invalid, || Ok(())).is_err());
    }

    #[test]
    fn indexed_change_navigation_matches_eager_blocks_across_page_boundaries() {
        let before: Vec<_> = (1..=2300).map(|n| format!("line {n:04} original content")).collect();
        let mut after = before.clone();
        for line in [510, 511, 512, 513, 1200, 1250, 2100] {
            after[line - 1] = format!("line {line:04} revised content");
        }
        let old = before.join("\n") + "\n";
        let new = after.join("\n") + "\n";
        let mut patch = String::new();
        for (start, len) in [(510, 4), (1200, 1), (1250, 1), (2100, 1)] {
            patch.push_str(&format!("@@ -{start},{len} +{start},{len} @@\n"));
            for row in &before[start - 1..start - 1 + len] {
                patch.push_str(&format!("-{row}\n"));
            }
            for row in &after[start - 1..start - 1 + len] {
                patch.push_str(&format!("+{row}\n"));
            }
        }
        let reference = expand_git_patch_to_full_file(&patch, &old, &new).unwrap();
        let index = build_paged_full_file_index(&patch, &old, new, || Ok(())).unwrap();
        let starts = split_change_starts(&reference.rows);
        assert_eq!(starts.len(), 4);
        assert_eq!(index.change_count(), starts.len());
        assert_eq!(index.page_changes(0), 0..1);
        assert_eq!(index.page_changes(1), 0..1); // same block, not a second change
        assert_eq!(index.page_changes(2), 1..3);
        assert_eq!(index.page_changes(3), 3..3);
        assert_eq!(index.page_changes(4), 3..4);
        assert_eq!(index.change_target(0), Some((0, 0)));
        assert_eq!(index.change_target(1), Some((2, 0)));
        assert_eq!(index.change_target(2), Some((2, 1)));
        assert_eq!(index.change_target(3), Some((4, 0)));
        assert_eq!(index.change_target(4), None);
        assert_eq!(index.adjacent_page_change(1, Some(0), true), Some(1));
        assert_eq!(index.adjacent_page_change(1, Some(0), false), None);
        assert_eq!(index.adjacent_page_change(3, None, true), Some(3));
        assert_eq!(index.adjacent_page_change(3, None, false), Some(2));
        assert_eq!(index.adjacent_page_change(4, Some(0), true), None);
        assert_eq!(index.adjacent_page_change(4, Some(0), false), Some(2));
        assert_eq!(index.adjacent_page_change(999, None, false), None);
        for page in 0..5 {
            let view = index.page(page, || Ok(())).unwrap().view;
            let local = split_change_starts(&view.rows);
            assert_eq!(local.len(), index.page_changes(page).len());
            assert_eq!(unified_change_starts(&flatten_full_file_rows(&view)).len(), local.len());
            for (offset, ordinal) in index.page_changes(page).enumerate() {
                assert_eq!(index.adjacent_page_change(page, Some(offset), true), adjacent_change(Some(ordinal), starts.len(), true));
                assert_eq!(index.adjacent_page_change(page, Some(offset), false), adjacent_change(Some(ordinal), starts.len(), false));
            }
        }
        let unchanged = build_paged_full_file_index("", &old, old.clone(), || Ok(())).unwrap();
        assert_eq!(unchanged.change_count(), 0);
        assert_eq!(unchanged.adjacent_page_change(0, None, true), None);
        assert_eq!(unchanged.adjacent_page_change(4, None, false), None);
    }

    #[test]
    fn index_matches_empty_add_delete_and_final_line_boundaries() {
        for (patch, old, new) in [
            ("", "", ""),
            ("@@ -0,0 +1,2 @@\n+hello\n+world\n", "", "hello\nworld"),
            ("@@ -1,2 +0,0 @@\n-hello\n-world\n", "hello\nworld", ""),
            ("", "a\r\n\r\n\nlast", "a\r\n\r\n\nlast"),
            ("", "a\n\n", "a\n\n"),
        ] {
            let expected = expand_git_patch_to_full_file_page(patch, old, new, 0, || Ok(())).unwrap();
            let index = build_paged_full_file_index(patch, old, new.to_owned(), || Ok(())).unwrap();
            let actual = index.page(0, || Ok(())).unwrap();
            assert_eq!(actual.page, expected.page);
            assert_eq!(actual.view.rows, expected.view.rows);
            assert_eq!((actual.view.additions, actual.view.deletions), (expected.view.additions, expected.view.deletions));
        }
    }


    #[test]
    fn indexed_full_search_counts_match_both_layouts_and_skip_empty_pages() {
        use crate::editor_search::EditorSearch;
        use crate::git_compare_search::{CompareSearchDocument, CompareSearch};
        use std::sync::Arc;
        let before: Vec<_> = (1..=2200).map(|line| {
            match line {
                6 => "needle NEEDLE".to_owned(),
                1537 => "前綴 測試🙂 needle needle".to_owned(),
                2200 => "needle at end".to_owned(),
                _ => format!("context {line}"),
            }
        }).collect();
        let mut after = before.clone();
        after[1536] = "前綴 測試🙂 NEEDLE new".into();
        let old = before.join("\r\n") + "\r\n";
        let new = after.join("\r\n") + "\r\n";
        let patch = "@@ -1537 +1537 @@\n-前綴 測試🙂 needle needle\n+前綴 測試🙂 NEEDLE new\n";
        let index = build_paged_full_file_index(patch, &old, new, || Ok(())).unwrap();
        let pages = index.page(0, || Ok(())).unwrap().page.unwrap().page_count();
        for (term, sensitive) in [("needle", false), ("needle", true), ("測試🙂", false), ("missing", false), ("", false)] {
            let counts = index.search_counts(term, sensitive, || Ok(())).unwrap();
            let mut ordinal = 0;
            for page in 0..pages {
                let view = index.page(page, || Ok(())).unwrap().view;
                let unified = CompareSearchDocument::Unified(Arc::new(flatten_full_file_rows(&view)));
                let split = CompareSearchDocument::Split(Arc::new(view.rows));
                let search = EditorSearch::new(term, sensitive);
                let split_hits = split.matches(&search);
                let unified_hits = unified.matches(&search);
                assert_eq!(split_hits.len(), unified_hits.len());
                for local in 0..split_hits.len() {
                    assert_eq!(counts.target(ordinal), Some((page, local)));
                    assert_eq!(split.text_for(&split_hits[local]), unified.text_for(&unified_hits[local]));
                    assert_eq!(split_hits[local].bytes, unified_hits[local].bytes);
                    for doc in [&split, &unified] {
                        let mut state = CompareSearch::default();
                        state.update(doc, term, sensitive);
                        state.select(Some(local));
                        assert_eq!(state.current(), Some(local));
                        state.select(None);
                        assert_eq!(state.current(), None);
                        assert_eq!(state.count(), split_hits.len());
                    }
                    ordinal += 1;
                }
            }
            assert_eq!(counts.count(), ordinal);
            assert_eq!(counts.target(ordinal), None);
            if ordinal > 0 {
                assert_eq!(counts.step(Some(ordinal - 1), false), Some(0));
                assert_eq!(counts.step(Some(0), true), Some(ordinal - 1));
            } else {
                assert_eq!(counts.step(None, false), None);
            }
        }
        let counts = index.search_counts("needle", false, || Ok(())).unwrap();
        assert_eq!(counts.count(), 6);
        assert_eq!(counts.target(2).unwrap().0, 3);
        let checks = std::cell::Cell::new(0);
        let cancelled = index.search_counts("needle", false, || {
            checks.set(checks.get() + 1);
            if checks.get() >= 5 { Err("cancelled".into()) } else { Ok(()) }
        });
        assert_eq!(cancelled.unwrap_err(), "cancelled");
    }


    #[test]
    #[ignore = "explicit performance benchmark"]
    fn benchmark_prepared_full_file_search_counts() {
        use crate::editor_search::EditorSearch;
        let old: String = (1..=60_000).map(|line| {
            if line % 1000 == 0 {
                format!("record {line:06} unicode 中🙂 İ NEEDLE\n")
            } else if line % 7 == 0 {
                format!("record {line:06} needle NEEDLE source\n")
            } else {
                format!("record {line:06} unchanged source line\n")
            }
        }).collect();
        let new = old.replace("record 030001 unchanged source line", "record 030001 updated source line");
        assert_ne!(new, old);
        let patch = "@@ -30001 +30001 @@\n-record 030001 unchanged source line\n+record 030001 updated source line\n";
        let index = build_paged_full_file_index(patch, &old, new, || Ok(())).unwrap();
        for (query, sensitive) in [("needle", false), ("source", true), ("missing", false), ("i\u{307}", false)] {
            let legacy = EditorSearch::new(query, sensitive);
            let cold = || index.search_counts_with(false, |text| legacy.legacy_matches_text(text).len(), || Ok(())).unwrap();
            let warm = || index.search_counts(query, sensitive, || Ok(())).unwrap();
            let mut before = Vec::new();
            let mut after = Vec::new();
            let mut count = 0;
            for round in 0..7 {
                let (expected, actual) = if round % 2 == 0 {
                    let start = std::time::Instant::now();
                    let expected = cold();
                    before.push(start.elapsed().as_secs_f64() * 1000.);
                    let start = std::time::Instant::now();
                    let actual = warm();
                    after.push(start.elapsed().as_secs_f64() * 1000.);
                    (expected, actual)
                } else {
                    let start = std::time::Instant::now();
                    let actual = warm();
                    after.push(start.elapsed().as_secs_f64() * 1000.);
                    let start = std::time::Instant::now();
                    let expected = cold();
                    before.push(start.elapsed().as_secs_f64() * 1000.);
                    (expected, actual)
                };
                assert_eq!(actual, expected);
                count = actual.count();
            }
            before.sort_by(f64::total_cmp);
            after.sort_by(f64::total_cmp);
            println!("PREPARED_SEARCH lines=60000 query={query:?} sensitive={sensitive} rounds=7 matches={count} before_ms={:.6} after_ms={:.6} speedup={:.2}x",
                before[3], after[3], before[3] / after[3]);
        }
    }

}
