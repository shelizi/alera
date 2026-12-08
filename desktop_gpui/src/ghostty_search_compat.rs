//! Alera's exact literal search policy over the real Ghostty grid.
//! Native Ghostty search only folds ASCII and includes concealed text.
//! This adapter deliberately uses the existing Unicode matcher and exposes
//! only visible text, without changing the viewport or reading PTY transcripts.
use crate::ghostty_vt::{GhosttyError, GhosttyVt};
use crate::vt_screen::{
    literal_match_ranges, TerminalSearchHit, TerminalSearchResults, TERMINAL_SEARCH_CHUNK_ROWS,
    TERMINAL_SEARCH_MAX_HITS,
};

// Grid lookups are more expensive than Alacritty's direct indexing. Limit
// both rows and physical cells per scheduling turn.
const MAX_CHUNK_CELLS: usize = 16_384;

pub struct GhosttyCompatibleSearch {
    query: String,
    folded: String,
    result: TerminalSearchResults,
}

impl GhosttyCompatibleSearch {
    pub fn new(vt: &GhosttyVt, query: &str) -> Result<Self, GhosttyError> {
        if query.len() > 512 {
            return Err(GhosttyError::InvalidSearchQuery);
        }
        let total_rows = vt.scrollback()?.available + usize::from(vt.dimensions().0);
        Ok(Self {
            query: query.to_owned(),
            folded: query.to_lowercase(),
            result: TerminalSearchResults {
                revision: vt.content_revision(),
                total_rows,
                ..Default::default()
            },
        })
    }

    pub fn results(&self) -> &TerminalSearchResults {
        &self.result
    }

    pub fn complete(&self) -> bool {
        self.query.is_empty() || self.result.scanned_rows == self.result.total_rows
    }

    fn validate(&self, vt: &GhosttyVt) -> Result<(), GhosttyError> {
        let total = vt.scrollback()?.available + usize::from(vt.dimensions().0);
        if vt.content_revision() != self.result.revision || total != self.result.total_rows {
            return Err(GhosttyError::SearchNotReady);
        }
        Ok(())
    }

    /// Visit newest-to-oldest rows, with chronological hit order and the
    /// same hit cap as the existing Alacritty search. No mixed revisions.
    pub fn advance(&mut self, vt: &GhosttyVt, max_rows: usize) -> Result<bool, GhosttyError> {
        self.validate(vt)?;
        if self.complete() || max_rows == 0 {
            return Ok(false);
        }
        let (rows, cols) = vt.dimensions();
        let count = (self.result.total_rows - self.result.scanned_rows)
            .min(max_rows)
            .min(TERMINAL_SEARCH_CHUNK_ROWS)
            .min((MAX_CHUNK_CELLS / usize::from(cols)).max(1));
        let end = i32::from(rows)
            - i32::try_from(self.result.scanned_rows).map_err(|_| GhosttyError::InvalidOutput)?;
        let start = end - count as i32;
        let mut older = Vec::new();
        let mut matches = 0usize;
        // Commit only after the entire batch succeeds.
        for line in (start..end).rev() {
            let text = vt
                .visible_search_row_text(line)?
                .ok_or(GhosttyError::InvalidOutput)?;
            for range in literal_match_ranges(&text, &self.query, &self.folded)
                .into_iter()
                .rev()
            {
                matches += 1;
                if self.result.hits.len() + older.len() < TERMINAL_SEARCH_MAX_HITS {
                    older.push(TerminalSearchHit { line, range });
                }
            }
        }
        self.result.scanned_rows += count;
        self.result.total_matches += matches;
        older.reverse();
        older.append(&mut self.result.hits);
        self.result.hits = older;
        Ok(true)
    }

    /// A stored hit is valid only for this exact screen revision.
    pub fn reveal_hit(&self, vt: &mut GhosttyVt, index: usize) -> Result<bool, GhosttyError> {
        self.validate(vt)?;
        let Some(hit) = self.result.hits.get(index) else {
            return Ok(false);
        };
        if !vt.alternate_screen()? {
            let desired = (i32::from(vt.dimensions().0) / 2 - hit.line).max(0) as usize;
            vt.scroll_to_offset(desired)?;
        }
        Ok(true)
    }

    pub fn visible_hit_row(
        &self,
        vt: &GhosttyVt,
        index: usize,
    ) -> Result<Option<usize>, GhosttyError> {
        self.validate(vt)?;
        let Some(hit) = self.result.hits.get(index) else {
            return Ok(None);
        };
        let offset =
            i32::try_from(vt.scrollback()?.offset).map_err(|_| GhosttyError::InvalidOutput)?;
        let row = hit.line + offset;
        Ok((0..i32::from(vt.dimensions().0))
            .contains(&row)
            .then_some(row as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt_screen::VtScreen;

    fn run(vt: &GhosttyVt, q: &str) -> GhosttyCompatibleSearch {
        let mut search = GhosttyCompatibleSearch::new(vt, q).unwrap();
        while !search.complete() {
            assert!(search.advance(vt, 2).unwrap());
        }
        search
    }

    #[test]
    fn ghostty_compatible_search_matches_alacritty_unicode_and_hidden_policy() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        let mut old = VtScreen::new(5, 40);
        let input = "Äbc 中文 İtem\x1b[8mHIDDEN_FIXTURE\x1b[0m\r\none\r\ntwo\r\nthree\r\nfour\r\nfive\r\nABC";
        vt.feed(input.as_bytes());
        old.feed(input);
        for query in ["äbc", "中文", "i", "abc", "HIDDEN_FIXTURE"] {
            let new = run(&vt, query);
            let expected = old.search_literal(query);
            assert_eq!(
                new.results().total_matches,
                expected.total_matches,
                "{query}"
            );
            assert_eq!(new.results().hits, expected.hits, "{query}");
        }
    }

    #[test]
    fn ghostty_compatible_search_reveals_history_and_invalidates_stale_results() {
        let mut vt = GhosttyVt::new(5, 40).unwrap();
        vt.feed(b"older needle\r\n");
        for _ in 0..20 {
            vt.feed(b"filler\r\n");
        }
        vt.feed(b"new needle");
        let revision = vt.content_revision();
        let search = run(&vt, "needle");
        assert_eq!(search.results().total_matches, 2);
        assert!(search.reveal_hit(&mut vt, 0).unwrap());
        assert_eq!(vt.content_revision(), revision);
        assert!(search.visible_hit_row(&vt, 0).unwrap().is_some());
        assert!(vt.scrollback().unwrap().offset > 0);
        vt.feed(b"\r\nmore");
        assert_eq!(
            search.reveal_hit(&mut vt, 0),
            Err(GhosttyError::SearchNotReady)
        );
    }

    #[test]
    fn ghostty_compatible_search_bounds_cells_per_chunk_and_invalidates_on_resize() {
        let mut vt = GhosttyVt::new(5, 512).unwrap();
        for _ in 0..100 {
            vt.feed(b"match\r\n");
        }
        let mut search = GhosttyCompatibleSearch::new(&vt, "match").unwrap();
        assert!(search.advance(&vt, usize::MAX).unwrap());
        assert!(search.results().scanned_rows <= MAX_CHUNK_CELLS / 512);
        assert!(!search.complete());
        vt.resize(6, 80, 8, 16).unwrap();
        assert_eq!(search.advance(&vt, 1), Err(GhosttyError::SearchNotReady));
    }
}
