//! Decoded terminal transcript retention and UTF-8-safe history paging.

// Keep decoded text bounded independently from the raw Host ring and VT grid.
// 256 bytes per configured line matches Classic's restore-budget heuristic.
pub(super) const MIN_TRANSCRIPT_BYTES: usize = 48 * 1024;
pub(super) const MAX_TRANSCRIPT_BYTES: usize = 10_000_000;
pub const TRANSCRIPT_PAGE_BYTES: usize = 16 * 1024;

pub fn transcript_byte_budget(scrollback_lines: usize) -> usize {
    scrollback_lines.saturating_mul(256).clamp(MIN_TRANSCRIPT_BYTES, MAX_TRANSCRIPT_BYTES)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptPageMove { Older, Newer, Latest }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptPage {
    pub text: String,
    /// Byte offsets relative to the currently retained transcript.
    pub start: usize,
    pub end: usize,
    pub retained_bytes: usize,
    pub discarded_bytes: u64,
    pub following_latest: bool,
}

#[derive(Debug)]
pub(super) struct TranscriptHistory {
    byte_limit: usize,
    discarded_bytes: u64,
    /// Stable absolute decoded-byte offsets; separate from Host PTY cursors.
    pinned_range: Option<(u64, u64)>,
}

fn transcript_floor_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while !text.is_char_boundary(index) { index -= 1; }
    index
}

fn transcript_ceil_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while !text.is_char_boundary(index) { index += 1; }
    index
}

impl TranscriptHistory {
    #[cfg(test)]
    pub(super) fn byte_limit(&self) -> usize {
        self.byte_limit
    }

    pub(super) fn new(lines: usize) -> Self {
        Self { byte_limit: transcript_byte_budget(lines), discarded_bytes: 0, pinned_range: None }
    }

    pub(super) fn reset(&mut self) {
        self.discarded_bytes = 0;
        self.pinned_range = None;
    }

    pub(super) fn trim(&mut self, text: &mut String) {
        if text.len() <= self.byte_limit { return; }
        // Evict in small batches rather than moving the entire retained
        // multi-MiB String for every incoming keystroke at the cap.
        let reserve = (self.byte_limit / 16).min(32 * 1024);
        let remove = transcript_ceil_boundary(text, text.len() - self.byte_limit + reserve);
        text.drain(..remove);
        self.discarded_bytes = self.discarded_bytes.saturating_add(remove as u64);
    }

    pub(super) fn set_lines(&mut self, text: &mut String, lines: usize) {
        self.byte_limit = transcript_byte_budget(lines);
        self.trim(text);
    }

    fn range(&self, text: &str) -> std::ops::Range<usize> {
        let len = text.len();
        if let Some((start, end)) = self.pinned_range {
            let rel = |n: u64| n.saturating_sub(self.discarded_bytes).min(len as u64) as usize;
            let start = transcript_ceil_boundary(text, rel(start));
            let end = transcript_floor_boundary(text, rel(end));
            if start < end { return start..end; }
            // The selected page was evicted by live output: reveal the
            // earliest remaining bytes, never silently jump to live output.
            return 0..transcript_floor_boundary(text, len.min(TRANSCRIPT_PAGE_BYTES));
        }
        transcript_ceil_boundary(text, len.saturating_sub(TRANSCRIPT_PAGE_BYTES))..len
    }

    pub(super) fn page(&self, text: &str) -> TranscriptPage {
        let range = self.range(text);
        TranscriptPage {
            text: text[range.clone()].to_owned(),
            start: range.start, end: range.end, retained_bytes: text.len(),
            discarded_bytes: self.discarded_bytes, following_latest: self.pinned_range.is_none(),
        }
    }

    pub(super) fn navigate(&mut self, text: &str, direction: TranscriptPageMove) -> bool {
        let range = self.range(text);
        let absolute = |n: usize| self.discarded_bytes.saturating_add(n as u64);
        let next = match direction {
            TranscriptPageMove::Older if range.start > 0 => {
                let start = transcript_ceil_boundary(text, range.start.saturating_sub(TRANSCRIPT_PAGE_BYTES));
                Some((absolute(start), absolute(range.start)))
            }
            TranscriptPageMove::Newer if range.end < text.len() => {
                let end = transcript_floor_boundary(text, range.end.saturating_add(TRANSCRIPT_PAGE_BYTES).min(text.len()));
                // Keep exact adjacent pages; Latest is a separate action.
                Some((absolute(range.end), absolute(end)))
            }
            TranscriptPageMove::Latest => None,
            _ => return false,
        };
        if next == self.pinned_range { return false; }
        self.pinned_range = next;
        true
    }
}
